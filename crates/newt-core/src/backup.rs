//! Backups and restore (spec 008).
//!
//! A backup file is a copy of the whole database, made with `VACUUM INTO`,
//! written under a temporary name and renamed into place so a crash never
//! leaves a half-written file under a backup's name. Restore replaces the
//! open database's contents with a backup's, after writing a safety copy of
//! what was there.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use chrono::{Datelike, NaiveDate, NaiveDateTime};
use rusqlite::{Connection, OpenFlags, OptionalExtension, params};

use crate::db::{Db, SCHEMA_VERSION};
use crate::error::{Error, Result};
use crate::store::Queries;

/// How many of the newest daily backups are kept.
pub const DAILY_KEEP: usize = 30;

/// `local_settings` keys this module uses.
pub const KEY_FOLDER: &str = "backup_folder";
pub const KEY_LAST_OK: &str = "backup_last_ok";
pub const KEY_LAST_ERROR: &str = "backup_last_error";

fn io_error(path: &Path) -> impl FnOnce(io::Error) -> Error + '_ {
    move |source| Error::Io {
        path: path.display().to_string(),
        source,
    }
}

fn path_text(path: &Path) -> Result<&str> {
    path.to_str()
        .ok_or_else(|| Error::invalid("path", "the path must be valid text"))
}

/// `path` with `suffix` added to the end of its file name.
fn with_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.as_os_str().to_os_string();
    name.push(suffix);
    PathBuf::from(name)
}

fn remove_if_present(path: &Path) {
    let _ = fs::remove_file(path);
}

/// Removes a SQLite file and any journal or log files beside it.
fn remove_database_files(path: &Path) {
    remove_if_present(path);
    remove_if_present(&with_suffix(path, "-wal"));
    remove_if_present(&with_suffix(path, "-shm"));
    remove_if_present(&with_suffix(path, "-journal"));
}

/// Writes a complete copy of `db` to `path`, replacing a file already there.
/// The parent folder must exist.
pub fn write_backup(db: &Db, path: &Path) -> Result<()> {
    refuse_database_files(db, path)?;
    write_file(db.conn(), path)
}

fn write_file(conn: &Connection, path: &Path) -> Result<()> {
    // A save waits while the database is being copied, so the copy is made
    // beside the database first, and only then sent to the chosen folder,
    // which may be a slow network or USB drive.
    let Some(live) = conn.path().filter(|p| !p.is_empty()) else {
        let partial = with_suffix(path, ".partial");
        remove_if_present(&partial);
        let result = write_partial(conn, &partial).and_then(|()| put_in_place(&partial, path));
        if result.is_err() {
            remove_if_present(&partial);
        }
        return result;
    };
    let staged = with_suffix(Path::new(live), &format!(".copy-{}", uuid::Uuid::now_v7()));
    let result = write_partial(conn, &staged).and_then(|()| copy_and_sync(&staged, path));
    remove_if_present(&staged);
    result
}

/// Renames a finished `.partial` file to `path`, replacing a file already there
/// (on macOS and Windows). A journal or log left beside the old file goes
/// first: SQLite would otherwise replay it into the new one.
fn put_in_place(partial: &Path, path: &Path) -> Result<()> {
    for suffix in ["-journal", "-wal", "-shm"] {
        remove_if_present(&with_suffix(path, suffix));
    }
    fs::rename(partial, path).map_err(io_error(path))
}

/// Refuses a target that is NeWT's own database file or one of the files
/// beside it: writing a backup or an export over them would corrupt the data
/// in use.
pub(crate) fn refuse_database_files(db: &Db, target: &Path) -> Result<()> {
    match db.path() {
        Some(live) => refuse_files_of(live, target),
        None => Ok(()),
    }
}

/// Like [`refuse_database_files`] for the database file at `live`, which need
/// not be the open one: NeWT's own file must not be written over while
/// another file is open either (spec 021).
pub fn refuse_files_of(live: &Path, target: &Path) -> Result<()> {
    let Ok(live) = fs::canonicalize(live) else {
        return Ok(());
    };
    let Some(name) = target.file_name() else {
        return Ok(());
    };
    let parent = match target.parent() {
        Some(p) if !p.as_os_str().is_empty() => p,
        _ => Path::new("."),
    };
    let Ok(parent) = fs::canonicalize(parent) else {
        return Ok(());
    };
    let wanted = parent.join(name).to_string_lossy().to_lowercase();
    for suffix in ["", "-wal", "-shm", "-journal", ".restoring"] {
        let own = with_suffix(&live, suffix).to_string_lossy().to_lowercase();
        if own == wanted {
            return Err(Error::invalid(
                "path",
                "choose a file other than NeWT's own database",
            ));
        }
    }
    Ok(())
}

fn write_partial(conn: &Connection, partial: &Path) -> Result<()> {
    conn.execute("VACUUM INTO ?1", [path_text(partial)?])?;
    {
        // The ordinary rollback journal, so the file never needs `-wal` or
        // `-shm` files beside it and can be read from a read-only drive.
        let copy = Connection::open(partial)?;
        copy.pragma_update(None, "journal_mode", "DELETE")?;
    }
    // Flushed to disk before the rename. Windows needs write access to flush.
    let file = fs::OpenOptions::new()
        .write(true)
        .open(partial)
        .map_err(io_error(partial))?;
    file.sync_all().map_err(io_error(partial))
}

/// `backups` beside the database file.
pub fn default_backup_folder(db_path: &Path) -> PathBuf {
    db_path
        .parent()
        .unwrap_or_else(|| Path::new(""))
        .join("backups")
}

/// The folder in use, and whether it is the default one.
fn resolve_folder(db: &Db) -> Result<(PathBuf, bool)> {
    if let Some(chosen) = db.local_setting(KEY_FOLDER)? {
        return Ok((PathBuf::from(chosen), false));
    }
    let path = db
        .path()
        .ok_or_else(|| Error::invalid("folder", "this database has no file to keep backups by"))?;
    Ok((default_backup_folder(path), true))
}

/// The backup folder: the one chosen on this device, else `backups` beside the
/// database file.
pub fn backup_folder(db: &Db) -> Result<PathBuf> {
    resolve_folder(db).map(|(folder, _)| folder)
}

/// True when no folder has been chosen on this device.
pub fn folder_is_default(db: &Db) -> Result<bool> {
    Ok(db.local_setting(KEY_FOLDER)?.is_none())
}

/// Chooses the backup folder for this device, or goes back to the default with
/// `None`. A chosen folder must be an existing folder that can be written.
pub fn set_backup_folder(db: &mut Db, folder: Option<&Path>) -> Result<()> {
    let Some(folder) = folder else {
        return db.write(|w| w.delete_local_setting(KEY_FOLDER));
    };
    if !folder.is_absolute() {
        return Err(Error::invalid("folder", "choose a full folder path"));
    }
    if !folder.is_dir() {
        return Err(Error::invalid("folder", "this folder doesn't exist"));
    }
    // A name no existing file has, so nothing of the user's is overwritten.
    let probe = folder.join(format!(".newt-write-test-{}", uuid::Uuid::now_v7()));
    let cannot =
        |e: io::Error| Error::invalid("folder", format!("NeWT can't write to this folder: {e}"));
    fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&probe)
        .map_err(cannot)?;
    fs::remove_file(&probe).map_err(cannot)?;
    let text = path_text(folder)?.to_string();
    db.write(|w| w.set_local_setting(KEY_FOLDER, &text))
}

/// Makes sure the backup folder exists. The default folder is created with all
/// its parents. A chosen folder is created only if its parent exists, so a
/// folder on a drive that isn't plugged in is never rebuilt on the main disk.
fn ensure_folder(folder: &Path, is_default: bool) -> Result<()> {
    if folder.is_dir() {
        return Ok(());
    }
    let made = if is_default {
        fs::create_dir_all(folder)
    } else {
        fs::create_dir(folder)
    };
    made.map_err(io_error(folder))
}

/// The file name stem a database's manual backups are named after: `Family`
/// for `Family.db`.
pub fn backup_stem(db_path: &Path) -> String {
    db_path
        .file_stem()
        .map(|stem| stem.to_string_lossy().into_owned())
        .filter(|stem| !stem.is_empty())
        .unwrap_or_else(|| "newt".to_string())
}

/// The key daily backups of a database are named with: its file stem plus
/// eight hex digits worked out from its full path, such as `Family-3fa9c1d2`.
/// Two databases that share a backup folder never share a key, even when
/// their file names are the same (spec 025).
pub fn daily_key(db_path: &Path) -> String {
    let full = fs::canonicalize(db_path).unwrap_or_else(|_| db_path.to_path_buf());
    // FNV-1a: stable across Rust versions, unlike the standard hasher.
    let mut hash: u32 = 0x811c_9dc5;
    for byte in full.to_string_lossy().to_lowercase().bytes() {
        hash ^= u32::from(byte);
        hash = hash.wrapping_mul(0x0100_0193);
    }
    format!("{}-{hash:08x}", backup_stem(db_path))
}

/// `Family-3fa9c1d2-daily-2026-12-20.sqlite` for the key `Family-3fa9c1d2`.
pub fn daily_name(stem: &str, date: NaiveDate) -> String {
    format!("{stem}-daily-{}.sqlite", date.format("%Y-%m-%d"))
}

/// The date in a daily backup's name for `stem`, or `None` for any other name.
fn parse_daily_name(name: &str, stem: &str) -> Option<NaiveDate> {
    let text = name
        .strip_prefix(stem)?
        .strip_prefix("-daily-")?
        .strip_suffix(".sqlite")?;
    // Exactly YYYY-MM-DD: `NaiveDate::parse_from_str` would also take `2026-1-5`.
    let bytes = text.as_bytes();
    let shaped = bytes.len() == 10
        && bytes.iter().enumerate().all(|(i, b)| match i {
            4 | 7 => *b == b'-',
            _ => b.is_ascii_digit(),
        });
    if !shaped {
        return None;
    }
    NaiveDate::parse_from_str(text, "%Y-%m-%d").ok()
}

/// Deletes old daily backups of the database named `stem` from `folder`: keeps
/// the `keep` newest and, of the older ones, the earliest of each calendar
/// month. Only files named exactly like that database's daily backups are ever
/// touched. Returns what was deleted.
pub fn prune(folder: &Path, stem: &str, keep: usize) -> Result<Vec<PathBuf>> {
    let mut daily: Vec<(NaiveDate, PathBuf)> = Vec::new();
    for entry in fs::read_dir(folder).map_err(io_error(folder))? {
        let entry = entry.map_err(io_error(folder))?;
        let name = entry.file_name();
        let Some(date) = name.to_str().and_then(|n| parse_daily_name(n, stem)) else {
            continue;
        };
        if entry.file_type().map_err(io_error(folder))?.is_file() {
            daily.push((date, entry.path()));
        }
    }
    daily.sort_by_key(|(date, _)| std::cmp::Reverse(*date));
    let mut older: Vec<(NaiveDate, PathBuf)> = daily.into_iter().skip(keep).collect();
    // Oldest first, so the first file seen in each month is its earliest.
    older.sort_by_key(|(date, _)| *date);
    let mut seen_months = std::collections::HashSet::new();
    let mut deleted = Vec::new();
    for (date, path) in older {
        if seen_months.insert((date.year(), date.month())) {
            continue;
        }
        fs::remove_file(&path).map_err(io_error(&path))?;
        deleted.push(path);
    }
    Ok(deleted)
}

/// What [`run_daily`] did.
#[derive(Debug, PartialEq, Eq)]
pub enum DailyOutcome {
    /// Today's backup was written to this path.
    Written(PathBuf),
    /// Today's backup was already there.
    AlreadyDone,
}

/// Writes today's daily backup unless it exists, prunes old ones, and records
/// the outcome in `local_settings`: `backup_last_ok` on success (clearing
/// `backup_last_error`), `backup_last_error` on failure.
pub fn run_daily(db: &mut Db, today: NaiveDate, now: NaiveDateTime) -> Result<DailyOutcome> {
    match daily_inner(db, today) {
        Ok(outcome) => {
            let written = matches!(outcome, DailyOutcome::Written(_));
            let had_error = db.local_setting(KEY_LAST_ERROR)?.is_some();
            if written || had_error {
                db.write(|w| {
                    if written {
                        w.set_local_setting(
                            KEY_LAST_OK,
                            &now.format("%Y-%m-%dT%H:%M:%S").to_string(),
                        )?;
                    }
                    w.delete_local_setting(KEY_LAST_ERROR)
                })?;
            }
            Ok(outcome)
        }
        Err(error) => {
            // Failing to record the failure must not hide the failure itself.
            let message = error.to_string();
            let _ = db.write(|w| w.set_local_setting(KEY_LAST_ERROR, &message));
            Err(error)
        }
    }
}

fn daily_inner(db: &Db, today: NaiveDate) -> Result<DailyOutcome> {
    let (folder, is_default) = resolve_folder(db)?;
    ensure_folder(&folder, is_default)?;
    let stem = db.path().map(daily_key).unwrap_or_else(|| "newt".into());
    let target = folder.join(daily_name(&stem, today));
    let outcome = if target.exists() {
        DailyOutcome::AlreadyDone
    } else {
        write_backup(db, &target)?;
        DailyOutcome::Written(target)
    };
    // Also when today's file was already there, so a pruning that failed
    // earlier is tried again.
    prune(&folder, &stem, DAILY_KEEP)?;
    Ok(outcome)
}

// ---------------------------------------------------------------------------
// Inspecting and restoring

/// What a database holds, for the restore screen.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BackupSummary {
    pub schema_version: i64,
    /// The date part of the newest change's time, if any.
    pub newest_change: Option<String>,
    pub accounts: u32,
    pub entries: u32,
    pub checkins: u32,
}

fn summarize(conn: &Connection) -> rusqlite::Result<BackupSummary> {
    let count = |sql: &str| conn.query_row(sql, [], |row| row.get::<_, u32>(0));
    let newest: Option<String> =
        conn.query_row("SELECT MAX(at) FROM changes", [], |row| row.get(0))?;
    Ok(BackupSummary {
        schema_version: conn.query_row(
            "SELECT COALESCE(MAX(version), 0) FROM schema_migrations",
            [],
            |row| row.get(0),
        )?,
        newest_change: newest.map(|at| at.chars().take(10).collect()),
        accounts: count("SELECT COUNT(*) FROM accounts WHERE deleted_at IS NULL")?,
        entries: count("SELECT COUNT(*) FROM entries WHERE deleted_at IS NULL")?,
        checkins: count("SELECT COUNT(*) FROM checkins WHERE deleted_at IS NULL")?,
    })
}

/// What the open database holds now, counted the same way as [`inspect`].
pub fn summary(db: &Db) -> Result<BackupSummary> {
    Ok(summarize(db.conn())?)
}

fn is_not_a_database(error: &rusqlite::Error) -> bool {
    matches!(
        error.sqlite_error_code(),
        Some(rusqlite::ErrorCode::NotADatabase)
    )
}

/// `otherwise`, unless the file was only locked by another program, which says
/// nothing about what is in it.
fn busy_or(error: rusqlite::Error, otherwise: Error) -> Error {
    match error.sqlite_error_code() {
        Some(rusqlite::ErrorCode::DatabaseBusy | rusqlite::ErrorCode::DatabaseLocked) => {
            Error::Sqlite(error)
        }
        _ => otherwise,
    }
}

/// True when `Db::open` failed because the file itself can't be used (not a
/// database, damaged, or from a newer version), so replacing it from a backup
/// is the way out. A busy, locked or unreadable file is not that: replacing
/// it could lose data another program is writing.
pub fn is_unusable_file(error: &Error) -> bool {
    match error {
        Error::SchemaTooNew { .. } | Error::Corrupt(_) => true,
        Error::Sqlite(e) => matches!(
            e.sqlite_error_code(),
            Some(rusqlite::ErrorCode::NotADatabase | rusqlite::ErrorCode::DatabaseCorrupt)
        ),
        _ => false,
    }
}

/// Opens `path` read-only and checks it is a sound NeWT database this version
/// can restore. Changes nothing (not even by migrating).
pub fn inspect(path: &Path) -> Result<BackupSummary> {
    if !path.is_file() {
        return Err(Error::NotABackup);
    }
    let conn = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .map_err(|_| Error::NotABackup)?;
    let tables: Vec<String> = conn
        .prepare("SELECT name FROM sqlite_master WHERE type = 'table'")
        .and_then(|mut stmt| stmt.query_map([], |row| row.get(0))?.collect())
        .map_err(|e| {
            if is_not_a_database(&e) {
                Error::NotABackup
            } else {
                busy_or(e, Error::BackupDamaged)
            }
        })?;
    let integrity: String = conn
        .query_row("PRAGMA integrity_check", [], |row| row.get(0))
        .map_err(|e| busy_or(e, Error::BackupDamaged))?;
    if integrity != "ok" {
        return Err(Error::BackupDamaged);
    }
    let has = |name: &str| tables.iter().any(|t| t == name);
    if !["schema_migrations", "changes", "accounts", "entries"]
        .into_iter()
        .all(has)
    {
        return Err(Error::NotABackup);
    }
    // An empty file would be seeded with starting lists by `Db::open`.
    let changes: i64 = conn
        .query_row("SELECT COUNT(*) FROM changes", [], |row| row.get(0))
        .map_err(|e| busy_or(e, Error::NotABackup))?;
    if changes == 0 {
        return Err(Error::NotABackup);
    }
    let found: i64 = conn
        .query_row(
            "SELECT COALESCE(MAX(version), 0) FROM schema_migrations",
            [],
            |row| row.get(0),
        )
        .map_err(|e| busy_or(e, Error::NotABackup))?;
    if found > SCHEMA_VERSION {
        return Err(Error::BackupTooNew {
            found,
            known: SCHEMA_VERSION,
        });
    }
    summarize(&conn).map_err(|e| busy_or(e, Error::NotABackup))
}

/// What a restore did.
#[derive(Debug)]
pub struct RestoreReport {
    /// Where the data that was replaced was saved.
    pub safety_copy: PathBuf,
    /// What the backup held.
    pub summary: BackupSummary,
}

/// Copies `backup` to `tmp`, brings it up to date with the migrations, and
/// replaces its `local_settings` with `settings`. That table belongs to one
/// device and is never logged, so it is written directly.
fn prepare(backup: &Path, tmp: &Path, settings: &[(String, String)]) -> Result<()> {
    remove_database_files(tmp);
    let result = prepare_inner(backup, tmp, settings);
    if result.is_err() {
        remove_database_files(tmp);
    }
    result
}

fn prepare_inner(backup: &Path, tmp: &Path, settings: &[(String, String)]) -> Result<()> {
    // `VACUUM INTO` reads through SQLite, so anything still in a write-ahead
    // log beside the backup comes along; a plain file copy would drop it.
    {
        let source = Connection::open_with_flags(backup, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        source.execute("VACUUM INTO ?1", [path_text(tmp)?])?;
    }
    // Runs any migrations the backup needs.
    drop(Db::open_copy(tmp)?);
    let mut conn = Connection::open(tmp)?;
    {
        let tx = conn.transaction()?;
        tx.execute("DELETE FROM local_settings", [])?;
        for (key, value) in settings {
            tx.execute(
                "INSERT INTO local_settings (key, value) VALUES (?1, ?2)",
                params![key, value],
            )?;
        }
        tx.commit()?;
    }
    Ok(())
}

/// Writes a copy of the data to the backup folder before a risky bulk change
/// (spec 018), named `newt-<what>-<timestamp>.sqlite`, and returns its path.
pub fn write_safety_copy(db: &Db, what: &str, now: NaiveDateTime) -> Result<PathBuf> {
    let (folder, is_default) = resolve_folder(db)?;
    ensure_folder(&folder, is_default)?;
    let path = free_name(
        &folder,
        &format!("newt-{what}-{}", now.format("%Y-%m-%d-%H%M%S")),
        "sqlite",
    );
    write_backup(db, &path)?;
    Ok(path)
}

/// Writes the safety backup that comes before converting the database at
/// `db_path` to holdings (spec 027): into the backup folder, or beside the
/// database when the chosen folder can't be written.
pub(crate) fn write_conversion_backup(
    conn: &Connection,
    db_path: &Path,
    now: NaiveDateTime,
) -> Result<PathBuf> {
    write_upgrade_backup(conn, db_path, "holdings-conversion", now)
}

/// The safety backup that comes before the old original plan becomes a series
/// (spec 033).
pub(crate) fn write_series_backup(
    conn: &Connection,
    db_path: &Path,
    now: NaiveDateTime,
) -> Result<PathBuf> {
    write_upgrade_backup(conn, db_path, "plan-to-series", now)
}

/// The safety backup that comes before income lines move into sections
/// (spec 036).
pub(crate) fn write_sections_backup(
    conn: &Connection,
    db_path: &Path,
    now: NaiveDateTime,
) -> Result<PathBuf> {
    write_upgrade_backup(conn, db_path, "income-sections", now)
}

fn write_upgrade_backup(
    conn: &Connection,
    db_path: &Path,
    what: &str,
    now: NaiveDateTime,
) -> Result<PathBuf> {
    let chosen: Option<String> = conn
        .query_row(
            "SELECT value FROM local_settings WHERE key = ?1",
            [KEY_FOLDER],
            |row| row.get(0),
        )
        .optional()?;
    let write = |folder: &Path, is_default: bool| -> Result<PathBuf> {
        ensure_folder(folder, is_default)?;
        let path = free_name(
            folder,
            &format!("newt-before-{what}-{}", now.format("%Y-%m-%d-%H%M%S")),
            "sqlite",
        );
        write_file(conn, &path)?;
        Ok(path)
    };
    if let Some(chosen) = chosen
        && let Ok(path) = write(Path::new(&chosen), false)
    {
        return Ok(path);
    }
    write(&default_backup_folder(db_path), true)
}

/// Replaces all data in the open database with `backup`'s, after writing a
/// safety copy of the current data to the backup folder. This device keeps its
/// own `local_settings`. If anything fails, the current data is unchanged.
pub fn restore(db: &mut Db, backup: &Path, now: NaiveDateTime) -> Result<RestoreReport> {
    let summary = inspect(backup)?;
    let (folder, is_default) = resolve_folder(db)?;
    ensure_folder(&folder, is_default)?;
    let safety_copy = free_name(
        &folder,
        &format!("newt-before-restore-{}", now.format("%Y-%m-%d-%H%M%S")),
        "sqlite",
    );
    write_backup(db, &safety_copy)?;

    let db_path = db
        .path()
        .ok_or_else(|| Error::invalid("path", "this database has no file"))?
        .to_path_buf();
    let tmp = with_suffix(&db_path, ".restoring");
    prepare(backup, &tmp, &db.local_settings()?)?;
    let copied = db
        .conn_mut()
        .restore("main", &tmp, rusqlite::backup::NO_PROGRESS)
        .map_err(Error::from)
        .and_then(|()| db.after_restore());
    remove_database_files(&tmp);
    copied?;
    Ok(RestoreReport {
        safety_copy,
        summary,
    })
}

/// Restores over a database file that `Db::open` refuses. The caller must hold
/// no connection to it. A plain copy of the broken file is kept in the default
/// backup folder first.
pub fn restore_unopenable(
    db_path: &Path,
    backup: &Path,
    now: NaiveDateTime,
) -> Result<RestoreReport> {
    let summary = inspect(backup)?;
    let folder = default_backup_folder(db_path);
    ensure_folder(&folder, true)?;
    let safety_copy = free_name(
        &folder,
        &format!(
            "newt-before-restore-{}-unreadable",
            now.format("%Y-%m-%d-%H%M%S")
        ),
        "sqlite",
    );
    if db_path.exists() {
        copy_and_sync(db_path, &safety_copy)?;
        for suffix in ["-wal", "-journal"] {
            let beside = with_suffix(db_path, suffix);
            if beside.exists() {
                copy_and_sync(&beside, &with_suffix(&safety_copy, suffix))?;
            }
        }
    }

    // Keep the broken file's device ID if it can still be read, else make one.
    let device_id =
        read_device_id(db_path).unwrap_or_else(|| uuid::Uuid::now_v7().hyphenated().to_string());
    let mut settings = read_local_settings(backup)?;
    settings.retain(|(key, _)| key != "device_id");
    settings.push(("device_id".to_string(), device_id));

    let tmp = with_suffix(db_path, ".restoring");
    prepare(backup, &tmp, &settings)?;
    // The old log or journal must not be replayed onto the restored file, but it stays
    // until the new file is in place: move it aside, and move it back if the
    // rename fails.
    let mut aside = Vec::new();
    for suffix in ["-wal", "-shm", "-journal"] {
        let original = with_suffix(db_path, suffix);
        let moved = with_suffix(&original, ".before-restore");
        match fs::rename(&original, &moved) {
            Ok(()) => aside.push((original, moved)),
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(source) => {
                undo_aside(&aside);
                remove_database_files(&tmp);
                return Err(io_error(&original)(source));
            }
        }
    }
    if let Err(source) = fs::rename(&tmp, db_path) {
        undo_aside(&aside);
        remove_database_files(&tmp);
        return Err(io_error(db_path)(source));
    }
    for (_, moved) in &aside {
        remove_if_present(moved);
    }
    Ok(RestoreReport {
        safety_copy,
        summary,
    })
}

/// Copies `from` to `to` through a `.partial` file, so a crash never leaves a
/// half-written file under the final name.
fn undo_aside(aside: &[(PathBuf, PathBuf)]) {
    for (original, moved) in aside {
        let _ = fs::rename(moved, original);
    }
}

fn copy_and_sync(from: &Path, to: &Path) -> Result<()> {
    let partial = with_suffix(to, ".partial");
    let copied = fs::copy(from, &partial)
        .map_err(io_error(&partial))
        .and_then(|_| {
            fs::OpenOptions::new()
                .write(true)
                .open(&partial)
                .and_then(|file| file.sync_all())
                .map_err(io_error(&partial))
        })
        .and_then(|()| put_in_place(&partial, to));
    if copied.is_err() {
        remove_if_present(&partial);
    }
    copied
}

/// `folder/<stem>.<extension>`, or with ` (2)`, ` (3)` after the stem when a
/// file of that name exists, so a safety copy never replaces an earlier one.
fn free_name(folder: &Path, stem: &str, extension: &str) -> PathBuf {
    let mut path = folder.join(format!("{stem}.{extension}"));
    let mut n = 2;
    while path.exists() {
        path = folder.join(format!("{stem} ({n}).{extension}"));
        n += 1;
    }
    path
}

fn read_device_id(db_path: &Path) -> Option<String> {
    let conn = Connection::open_with_flags(db_path, OpenFlags::SQLITE_OPEN_READ_ONLY).ok()?;
    conn.query_row(
        "SELECT value FROM local_settings WHERE key = 'device_id'",
        [],
        |row| row.get(0),
    )
    .optional()
    .ok()
    .flatten()
}

fn read_local_settings(path: &Path) -> Result<Vec<(String, String)>> {
    let conn = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    let mut stmt = conn.prepare("SELECT key, value FROM local_settings ORDER BY key")?;
    let rows = stmt
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
        .collect::<rusqlite::Result<Vec<(String, String)>>>()?;
    Ok(rows)
}

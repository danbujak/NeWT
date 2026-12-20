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

/// Removes a SQLite file and any `-wal` and `-shm` files beside it.
fn remove_database_files(path: &Path) {
    remove_if_present(path);
    remove_if_present(&with_suffix(path, "-wal"));
    remove_if_present(&with_suffix(path, "-shm"));
}

/// Writes a complete copy of `db` to `path`, replacing a file already there.
/// The parent folder must exist.
pub fn write_backup(db: &Db, path: &Path) -> Result<()> {
    let partial = with_suffix(path, ".partial");
    remove_if_present(&partial);
    let result = write_partial(db, &partial).and_then(|()| {
        // Replaces an existing file on macOS and Windows.
        fs::rename(&partial, path).map_err(io_error(path))
    });
    if result.is_err() {
        remove_if_present(&partial);
    }
    result
}

fn write_partial(db: &Db, partial: &Path) -> Result<()> {
    db.conn().execute("VACUUM INTO ?1", [path_text(partial)?])?;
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
    let probe = folder.join(".newt-write-test");
    fs::write(&probe, b"")
        .map_err(|e| Error::invalid("folder", format!("NeWT can't write to this folder: {e}")))?;
    fs::remove_file(&probe)
        .map_err(|e| Error::invalid("folder", format!("NeWT can't write to this folder: {e}")))?;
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

/// `newt-daily-2026-12-20.sqlite`.
pub fn daily_name(date: NaiveDate) -> String {
    format!("newt-daily-{}.sqlite", date.format("%Y-%m-%d"))
}

/// The date in a daily backup's name, or `None` for any other name.
fn parse_daily_name(name: &str) -> Option<NaiveDate> {
    let text = name.strip_prefix("newt-daily-")?.strip_suffix(".sqlite")?;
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

/// Deletes old daily backups from `folder`: keeps the `keep` newest and, of
/// the older ones, the earliest of each calendar month. Only files named
/// exactly like daily backups are ever touched. Returns what was deleted.
pub fn prune(folder: &Path, keep: usize) -> Result<Vec<PathBuf>> {
    let mut daily: Vec<(NaiveDate, PathBuf)> = Vec::new();
    for entry in fs::read_dir(folder).map_err(io_error(folder))? {
        let entry = entry.map_err(io_error(folder))?;
        let name = entry.file_name();
        let Some(date) = name.to_str().and_then(parse_daily_name) else {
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
        Ok(DailyOutcome::AlreadyDone) => Ok(DailyOutcome::AlreadyDone),
        Ok(written) => {
            db.write(|w| {
                w.set_local_setting(KEY_LAST_OK, &now.format("%Y-%m-%dT%H:%M:%S").to_string())?;
                w.delete_local_setting(KEY_LAST_ERROR)
            })?;
            Ok(written)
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
    let target = folder.join(daily_name(today));
    if target.exists() {
        return Ok(DailyOutcome::AlreadyDone);
    }
    write_backup(db, &target)?;
    prune(&folder, DAILY_KEEP)?;
    Ok(DailyOutcome::Written(target))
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
                Error::BackupDamaged
            }
        })?;
    let integrity: String = conn
        .query_row("PRAGMA integrity_check", [], |row| row.get(0))
        .map_err(|_| Error::BackupDamaged)?;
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
        .map_err(|_| Error::NotABackup)?;
    if changes == 0 {
        return Err(Error::NotABackup);
    }
    let found: i64 = conn
        .query_row(
            "SELECT COALESCE(MAX(version), 0) FROM schema_migrations",
            [],
            |row| row.get(0),
        )
        .map_err(|_| Error::NotABackup)?;
    if found > SCHEMA_VERSION {
        return Err(Error::BackupTooNew {
            found,
            known: SCHEMA_VERSION,
        });
    }
    summarize(&conn).map_err(|_| Error::NotABackup)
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
    fs::copy(backup, tmp).map_err(io_error(tmp))?;
    // Runs any migrations the backup needs.
    drop(Db::open(tmp)?);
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
    // Fold the write-ahead log into the file, so the copy is complete alone.
    conn.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()))?;
    Ok(())
}

/// Replaces all data in the open database with `backup`'s, after writing a
/// safety copy of the current data to the backup folder. This device keeps its
/// own `local_settings`. If anything fails, the current data is unchanged.
pub fn restore(db: &mut Db, backup: &Path, now: NaiveDateTime) -> Result<RestoreReport> {
    let summary = inspect(backup)?;
    let (folder, is_default) = resolve_folder(db)?;
    ensure_folder(&folder, is_default)?;
    let safety_copy = folder.join(format!(
        "newt-before-restore-{}.sqlite",
        now.format("%Y-%m-%d-%H%M%S")
    ));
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
    let safety_copy = folder.join(format!(
        "newt-before-restore-{}-unreadable.sqlite",
        now.format("%Y-%m-%d-%H%M%S")
    ));
    if db_path.exists() {
        copy_and_sync(db_path, &safety_copy)?;
        let wal = with_suffix(db_path, "-wal");
        if wal.exists() {
            copy_and_sync(&wal, &with_suffix(&safety_copy, "-wal"))?;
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
    remove_if_present(&with_suffix(db_path, "-wal"));
    remove_if_present(&with_suffix(db_path, "-shm"));
    if let Err(source) = fs::rename(&tmp, db_path) {
        remove_database_files(&tmp);
        return Err(io_error(db_path)(source));
    }
    Ok(RestoreReport {
        safety_copy,
        summary,
    })
}

fn copy_and_sync(from: &Path, to: &Path) -> Result<()> {
    fs::copy(from, to).map_err(io_error(to))?;
    fs::OpenOptions::new()
        .write(true)
        .open(to)
        .and_then(|file| file.sync_all())
        .map_err(io_error(to))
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

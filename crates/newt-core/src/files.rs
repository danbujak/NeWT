//! Opening, creating and saving database files the user picks (specs 021 and
//! 025). The app keeps one file open at a time; these functions check a file
//! before it is opened, so a file that isn't a NeWT database is never changed.

use std::path::Path;

use crate::backup;
use crate::db::Db;
use crate::error::{Error, Result};

/// The synced setting that holds a database's name (spec 025).
pub const NAME_SETTING: &str = "database_name";

/// A file's name without its extension: `Family` for `Family.db`.
pub fn file_stem_text(path: &Path) -> String {
    path.file_stem()
        .map(|stem| stem.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// The name stored in the database file at `path`, read without changing the
/// file (no migration, no journal change). `None` when none is stored or the
/// file can't be read.
pub fn peek_name(path: &Path) -> Option<String> {
    let conn =
        rusqlite::Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
            .ok()?;
    conn.query_row(
        "SELECT value FROM settings WHERE key = ?1",
        [NAME_SETTING],
        |row| row.get::<_, String>(0),
    )
    .ok()
    .filter(|name| !name.trim().is_empty())
}

/// The name to list for the file at `path`: its stored name, else its file
/// name without the extension.
pub fn name_of_file(path: &Path) -> String {
    peek_name(path).unwrap_or_else(|| file_stem_text(path))
}

/// Whether opening the file at `path` will first update it (spec 027's
/// conversion), which can take a while. Read without changing the file;
/// `false` when it can't be read.
pub fn needs_update(path: &Path) -> bool {
    rusqlite::Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
        .ok()
        .and_then(|conn| crate::convert::is_needed(&conn).ok())
        .unwrap_or(false)
}

/// A crash or power cut during a save leaves a `-journal` file, which SQLite
/// uses to undo the half-written save. Only a connection that can write does
/// that, so it happens here, before the read-only check. Failures are left for
/// the check to report.
fn finish_interrupted_write(path: &Path) {
    let mut journal = path.as_os_str().to_owned();
    journal.push("-journal");
    if !Path::new(&journal).exists() {
        return;
    }
    let flags = rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE;
    if let Ok(conn) = rusqlite::Connection::open_with_flags(path, flags) {
        let _ = conn.query_row("SELECT COUNT(*) FROM sqlite_master", [], |_| Ok(()));
    }
}

/// Opens an existing NeWT database. The file is checked first without
/// changing it (it must be a sound NeWT database from this version or older),
/// and then opened, which brings an older one up to date.
pub fn open_existing(path: &Path) -> Result<Db> {
    if !path.is_file() {
        return Err(Error::invalid(
            "file",
            format!("{} doesn't exist", path.display()),
        ));
    }
    finish_interrupted_write(path);
    match backup::inspect(path) {
        Ok(_) => Db::open(path),
        Err(Error::NotABackup) => Err(Error::invalid(
            "file",
            format!("{} isn't a NeWT database", path.display()),
        )),
        Err(other) => Err(other),
    }
}

/// Refuses a target that exists, or whose folder doesn't.
fn check_new_target(path: &Path) -> Result<()> {
    // Files a database left beside its name would be read into a new one
    // (SQLite replays a leftover log), so they stop a new file too. They are
    // never deleted: they may be all that is left of a database.
    for suffix in ["-wal", "-shm", "-journal"] {
        let mut name = path.as_os_str().to_owned();
        name.push(suffix);
        let side = std::path::PathBuf::from(name);
        if side.exists() {
            return Err(Error::invalid(
                "file",
                format!(
                    "{} is left over from another database. Choose a different name",
                    side.display()
                ),
            ));
        }
    }
    if path.exists() {
        return Err(Error::invalid(
            "file",
            format!(
                "{} already exists. Choose a new name, or use Open database to open it",
                path.display()
            ),
        ));
    }
    match path.parent() {
        Some(parent) if !parent.as_os_str().is_empty() && !parent.is_dir() => {
            return Err(Error::invalid(
                "file",
                format!("the folder {} doesn't exist", parent.display()),
            ));
        }
        _ => {}
    }
    Ok(())
}

/// Makes a new, empty database (with the starting lists) at `path`. A file
/// that is already there is never replaced.
pub fn create_new(path: &Path) -> Result<Db> {
    check_new_target(path)?;
    Db::open(path)
}

/// Saves the open database under a new file name (spec 025) and returns the
/// copy, opened. The copy is a consistent snapshot made with SQLite; the
/// original isn't changed. It keeps the name and this device's ID; the
/// last-backup status describes the original, so it is dropped from the copy.
pub fn save_as(db: &Db, target: &Path) -> Result<Db> {
    check_new_target(target)?;
    backup::refuse_database_files(db, target)?;
    backup::write_backup(db, target)?;
    let result = (|| {
        let mut copy = Db::open(target)?;
        copy.write(|w| {
            for key in [backup::KEY_LAST_OK, backup::KEY_LAST_ERROR] {
                w.delete_local_setting(key)?;
            }
            Ok(())
        })?;
        Ok(copy)
    })();
    if result.is_err() {
        for suffix in ["", "-wal", "-shm", "-journal"] {
            let mut name = target.as_os_str().to_owned();
            name.push(suffix);
            let _ = std::fs::remove_file(std::path::PathBuf::from(name));
        }
    }
    result
}

/// Whether two paths are the same file (the same after resolving links), or
/// the same text when either can't be resolved.
pub fn same_file(a: &Path, b: &Path) -> bool {
    match (a.canonicalize(), b.canonicalize()) {
        (Ok(a), Ok(b)) => a == b,
        _ => a == b,
    }
}

/// Where the file dialogs for a new database start: `file_name` (cleaned of
/// characters a file name can't hold) inside the `databases` folder of
/// `app_dir`, which is made when it is missing. `None` if it can't be made.
pub fn suggested_new_path(app_dir: &Path, file_name: &str) -> Option<std::path::PathBuf> {
    let cleaned: String = file_name
        .chars()
        .map(|c| match c {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '-',
            c if c.is_control() => '-',
            c => c,
        })
        .collect();
    let cleaned = cleaned.trim().trim_start_matches('.');
    let cleaned = if cleaned.is_empty() {
        "Untitled.db"
    } else {
        cleaned
    };
    let folder = app_dir.join("databases");
    std::fs::create_dir_all(&folder).ok()?;
    Some(folder.join(cleaned))
}

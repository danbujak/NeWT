//! Opening and creating database files the user picks (spec 021). The app
//! keeps one file open at a time; these functions check a file before it is
//! opened, so a file that isn't a NeWT database is never changed.

use std::path::Path;

use crate::backup;
use crate::db::Db;
use crate::error::{Error, Result};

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
    match backup::inspect(path) {
        Ok(_) => Db::open(path),
        Err(Error::NotABackup) => Err(Error::invalid(
            "file",
            format!("{} isn't a NeWT database", path.display()),
        )),
        Err(other) => Err(other),
    }
}

/// Makes a new, empty database (with the starting lists) at `path`. A file
/// that is already there is never replaced.
pub fn create_new(path: &Path) -> Result<Db> {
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
    Db::open(path)
}

/// Whether two paths are the same file (the same after resolving links), or
/// the same text when either can't be resolved.
pub fn same_file(a: &Path, b: &Path) -> bool {
    match (a.canonicalize(), b.canonicalize()) {
        (Ok(a), Ok(b)) => a == b,
        _ => a == b,
    }
}

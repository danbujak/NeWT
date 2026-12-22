//! The recently opened databases of this computer (spec 025).
//!
//! Paths belong to the computer, so the list lives in the app-data folder in
//! `recent-databases.json`, outside every database. It holds at most
//! [`MAX`] entries, newest first, and whether a database was open when the app
//! last quit. All functions take the folder the file lives in.

use std::fs;
use std::io;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};
use crate::files;

/// The file name inside the app-data folder.
pub const FILE: &str = "recent-databases.json";

/// The old file that remembered the last non-default database (spec 021).
pub const LEGACY_LAST_FILE: &str = "last-database.txt";

/// The file name NeWT's first versions used for the one database.
pub const LEGACY_DB_FILE: &str = "newt.db";

/// How many databases are remembered.
pub const MAX: usize = 10;

/// One remembered database, as the start screen shows it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct RecentEntry {
    /// The full path of the file.
    pub path: String,
    /// The database's name when it was last open.
    pub name: String,
    /// False when the file is no longer there. Worked out when read, never stored.
    pub exists: bool,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct Stored {
    #[serde(default)]
    entries: Vec<StoredEntry>,
    /// The database that was open when the app last quit, if any.
    #[serde(default)]
    open_path: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct StoredEntry {
    path: String,
    name: String,
}

fn io_error(path: &Path) -> impl FnOnce(io::Error) -> Error + '_ {
    move |source| Error::Io {
        path: path.display().to_string(),
        source,
    }
}

/// Reads the file; a missing or unreadable one is an empty list.
fn load(dir: &Path) -> Stored {
    fs::read_to_string(dir.join(FILE))
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

fn save(dir: &Path, stored: &Stored) -> Result<()> {
    fs::create_dir_all(dir).map_err(io_error(dir))?;
    let file = dir.join(FILE);
    let partial = dir.join(format!("{FILE}.partial"));
    let text = serde_json::to_string_pretty(stored)
        .map_err(|e| Error::invalid("recent", e.to_string()))?;
    fs::write(&partial, text).map_err(io_error(&partial))?;
    // Replaces an existing file on macOS and Windows.
    fs::rename(&partial, &file).map_err(io_error(&file))
}

fn matches(entry: &StoredEntry, path: &Path) -> bool {
    files::same_file(Path::new(&entry.path), path)
}

/// The remembered databases, newest first.
pub fn list(dir: &Path) -> Vec<RecentEntry> {
    load(dir)
        .entries
        .into_iter()
        .map(|entry| RecentEntry {
            exists: Path::new(&entry.path).is_file(),
            path: entry.path,
            name: entry.name,
        })
        .collect()
}

/// The database that was open at the last quit, if one was.
pub fn last_open(dir: &Path) -> Option<String> {
    load(dir).open_path
}

/// Adds `path` to the top (a repeated path moves up and takes the new name);
/// entries beyond [`MAX`] drop off the end.
pub fn push(dir: &Path, path: &Path, name: &str) -> Result<()> {
    let mut stored = load(dir);
    stored.entries.retain(|entry| !matches(entry, path));
    stored.entries.insert(
        0,
        StoredEntry {
            path: path.display().to_string(),
            name: name.to_string(),
        },
    );
    stored.entries.truncate(MAX);
    save(dir, &stored)
}

/// Updates the stored name of `path`, keeping its place. Does nothing when
/// the file isn't in the list.
pub fn rename(dir: &Path, path: &Path, name: &str) -> Result<()> {
    let mut stored = load(dir);
    for entry in stored.entries.iter_mut().filter(|e| matches(e, path)) {
        entry.name = name.to_string();
    }
    save(dir, &stored)
}

/// Forgets `path`. The file itself is never touched. Forgetting a missing file
/// that was the one open at quit also clears that, so the next start doesn't
/// try it again.
pub fn remove(dir: &Path, path: &Path) -> Result<()> {
    let mut stored = load(dir);
    stored.entries.retain(|entry| !matches(entry, path));
    if !path.exists()
        && stored
            .open_path
            .as_deref()
            .is_some_and(|open| files::same_file(Path::new(open), path))
    {
        stored.open_path = None;
    }
    save(dir, &stored)
}

/// Records which database is open (`None` for none), for the next start.
pub fn set_open(dir: &Path, open: Option<&Path>) -> Result<()> {
    let mut stored = load(dir);
    stored.open_path = open.map(|p| p.display().to_string());
    save(dir, &stored)
}

/// Makes the list the first time (no list file yet) from what the earlier
/// version left: the file in `last-database.txt` if there is one, then
/// `newt.db`. The old pointer file is deleted. The newest entry counts as open,
/// so people see their data as before. A fresh install gets an empty list.
pub fn seed(dir: &Path) -> Result<()> {
    if dir.join(FILE).exists() {
        return Ok(());
    }
    let mut stored = Stored::default();
    let pointer = dir.join(LEGACY_LAST_FILE);
    if let Ok(text) = fs::read_to_string(&pointer) {
        let text = text.trim();
        if !text.is_empty() {
            let path = Path::new(text);
            stored.entries.push(StoredEntry {
                path: text.to_string(),
                name: files::name_of_file(path),
            });
        }
    }
    let own = dir.join(LEGACY_DB_FILE);
    if own.is_file() && !stored.entries.iter().any(|e| matches(e, &own)) {
        stored.entries.push(StoredEntry {
            path: own.display().to_string(),
            name: files::name_of_file(&own),
        });
    }
    stored.open_path = stored.entries.first().map(|e| e.path.clone());
    save(dir, &stored)?;
    match fs::remove_file(&pointer) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(io_error(&pointer)(e)),
        _ => Ok(()),
    }
}

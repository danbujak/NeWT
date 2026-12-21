//! The Settings screen: backup folder, daily backup status, back up now,
//! restore and export (spec 008).

use std::path::{Path, PathBuf};

use chrono::{NaiveDate, NaiveDateTime};
use serde::Serialize;

use super::*;
use crate::backup::{self, BackupSummary};
use crate::db::Db;
use crate::export;
use crate::store::Queries;

/// What the Settings screen shows.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct SettingsScreen {
    /// The folder daily backups and safety copies go to.
    pub backup_folder: String,
    /// True when no folder has been chosen on this device.
    pub folder_is_default: bool,
    /// When the last daily backup succeeded: "20 Dec 2026, 9:30".
    pub last_backup: Option<String>,
    /// Why the last daily backup failed, until one succeeds.
    pub last_error: Option<String>,
}

/// Where the save dialogs should start.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct SuggestedPaths {
    /// The backup folder joined with `NeWT backup 2026-12-20.sqlite`.
    pub backup: String,
    /// `NeWT export 2026-12-20.json`.
    pub json: String,
}

/// What a database holds, for the restore preview.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct BackupSummaryView {
    /// The date of the newest change, `2026-12-20`.
    pub newest_change: Option<String>,
    pub accounts: u32,
    pub entries: u32,
    pub checkins: u32,
}

impl From<BackupSummary> for BackupSummaryView {
    fn from(summary: BackupSummary) -> Self {
        BackupSummaryView {
            newest_change: summary.newest_change,
            accounts: summary.accounts,
            entries: summary.entries,
            checkins: summary.checkins,
        }
    }
}

/// A picked backup next to the current data, shown before restoring.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct RestorePreview {
    pub backup: BackupSummaryView,
    pub current: BackupSummaryView,
    /// Where the safety copy of the current data will go.
    pub safety_folder: String,
}

fn path_text(path: &Path) -> String {
    path.display().to_string()
}

/// `2026-12-20T09:30:00` as `20 Dec 2026, 9:30`; anything else as stored.
fn display_time(stored: &str) -> String {
    NaiveDateTime::parse_from_str(stored, "%Y-%m-%dT%H:%M:%S")
        .map(|time| time.format("%-d %b %Y, %-H:%M").to_string())
        .unwrap_or_else(|_| stored.to_string())
}

pub fn settings_screen(db: &Db) -> ScreenResult<SettingsScreen> {
    Ok(SettingsScreen {
        backup_folder: path_text(&backup::backup_folder(db)?),
        folder_is_default: backup::folder_is_default(db)?,
        last_backup: db
            .local_setting(backup::KEY_LAST_OK)?
            .map(|stored| display_time(&stored)),
        last_error: db.local_setting(backup::KEY_LAST_ERROR)?,
    })
}

/// Chooses the backup folder, or `None` to go back to the default. A folder
/// that can't be used is refused on the `folder` field.
pub fn set_backup_folder(db: &mut Db, folder: Option<&str>) -> ScreenResult<()> {
    Ok(backup::set_backup_folder(db, folder.map(Path::new))?)
}

pub fn suggested_paths(db: &Db, today: NaiveDate) -> ScreenResult<SuggestedPaths> {
    let date = today.format("%Y-%m-%d");
    let folder = backup::backup_folder(db)?;
    Ok(SuggestedPaths {
        backup: path_text(&folder.join(format!("NeWT backup {date}.sqlite"))),
        json: format!("NeWT export {date}.json"),
    })
}

/// Writes a backup to `path` and returns the path written.
pub fn back_up_now(db: &Db, path: &str) -> ScreenResult<String> {
    backup::write_backup(db, Path::new(path))?;
    Ok(path.to_string())
}

/// Checks the picked file and shows what it holds next to the current data.
pub fn inspect_backup(db: &Db, path: &str) -> ScreenResult<RestorePreview> {
    let backup_summary = backup::inspect(Path::new(path))?;
    Ok(RestorePreview {
        backup: backup_summary.into(),
        current: backup::summary(db)?.into(),
        safety_folder: path_text(&backup::backup_folder(db)?),
    })
}

/// Like [`inspect_backup`], when the database couldn't be opened: there is no
/// current data to show, and the safety copy of the broken file goes to the
/// default folder.
pub fn inspect_backup_unopened(db_path: &Path, path: &str) -> ScreenResult<RestorePreview> {
    let backup_summary = backup::inspect(Path::new(path))?;
    Ok(RestorePreview {
        backup: backup_summary.into(),
        current: BackupSummaryView {
            newest_change: None,
            accounts: 0,
            entries: 0,
            checkins: 0,
        },
        safety_folder: path_text(&backup::default_backup_folder(db_path)),
    })
}

/// Restores the picked backup into the open database. Returns the safety copy.
pub fn restore_backup(db: &mut Db, path: &str, now: NaiveDateTime) -> ScreenResult<String> {
    let report = backup::restore(db, Path::new(path), now)?;
    Ok(path_text(&report.safety_copy))
}

/// Restores over a database file that couldn't be opened. Returns the safety
/// copy of the broken file.
pub fn restore_unopenable_backup(
    db_path: &Path,
    path: &str,
    now: NaiveDateTime,
) -> ScreenResult<String> {
    let report = backup::restore_unopenable(db_path, Path::new(path), now)?;
    Ok(path_text(&report.safety_copy))
}

/// Exports every live record to a JSON file. Returns the path written.
pub fn export_json(db: &Db, path: &str) -> ScreenResult<String> {
    export::write_json(db, Path::new(path), chrono::Utc::now())?;
    Ok(path.to_string())
}

/// Exports to a new folder inside `parent`. Returns the folder made.
pub fn export_csv(db: &Db, parent: &str, today: NaiveDate) -> ScreenResult<String> {
    let folder: PathBuf = export::write_csv(db, Path::new(parent), today)?;
    Ok(path_text(&folder))
}

/// Which database file is open (spec 021).
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct DatabaseInfo {
    /// The full path of the open file.
    pub path: String,
    /// The file's name, for the banner.
    pub name: String,
    /// `own` (the usual file), `other` (a file the user opened or made) or
    /// `sample` (the made-up data).
    pub kind: String,
    /// Where the sample database lives, the file "Open the sample" uses.
    pub sample_path: String,
    /// Why the remembered file wasn't opened at start, if it wasn't.
    pub notice: Option<String>,
}

impl DatabaseInfo {
    /// Describes the open file. `own` is the usual file in the app-data
    /// folder; any other file is `other`, or `sample` when it holds the
    /// made-up data.
    pub fn new(
        open: &std::path::Path,
        own: Option<&std::path::Path>,
        sample: bool,
        sample_path: &std::path::Path,
        notice: Option<String>,
    ) -> DatabaseInfo {
        let is_own = own.is_some_and(|own| crate::files::same_file(own, open));
        let kind = if is_own {
            "own"
        } else if sample {
            "sample"
        } else {
            "other"
        };
        DatabaseInfo {
            path: open.display().to_string(),
            name: open
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default(),
            kind: kind.to_string(),
            sample_path: sample_path.display().to_string(),
            notice,
        }
    }
}

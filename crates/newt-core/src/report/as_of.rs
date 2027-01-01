//! A throwaway copy of the database as it stood on a past date, for the PDF of
//! an old snapshot (spec 045). The screens then work that date out with their
//! own rules. Only the copy is changed, so nothing goes in the change log.

use std::path::Path;

use crate::db::Db;
use crate::error::{Error, Result};
use chrono::{Datelike, NaiveDate};

/// What came after the date, and the plan, which is only ever today's.
/// `?1` is the date and `?2` its year.
const TRIM: &[&str] = &[
    // Accounts that hadn't started: opened later, or first entry later.
    "UPDATE accounts SET deleted_at = ?1 WHERE deleted_at IS NULL
       AND NOT EXISTS (SELECT 1 FROM entries e WHERE e.account_id = accounts.id
                         AND e.deleted_at IS NULL AND e.date <= ?1)
       AND (opened_on > ?1
            OR EXISTS (SELECT 1 FROM entries e WHERE e.account_id = accounts.id
                         AND e.deleted_at IS NULL))",
    "UPDATE accounts SET closed_on = NULL WHERE closed_on > ?1",
    "DELETE FROM entry_parts WHERE entry_id IN (SELECT id FROM entries WHERE date > ?1)",
    "DELETE FROM entry_holdings WHERE entry_id IN (SELECT id FROM entries WHERE date > ?1)",
    "DELETE FROM entries WHERE date > ?1",
    "UPDATE entries SET checkin_id = NULL
       WHERE checkin_id IN (SELECT id FROM checkins WHERE date > ?1)",
    "DELETE FROM checkins WHERE date > ?1",
    "DELETE FROM fx_rates WHERE date > ?1",
    "DELETE FROM annotations WHERE date > ?1",
    "DELETE FROM assessments WHERE date > ?1",
    "DELETE FROM income_lines WHERE year > ?2 OR date > ?1",
    // A year's typed totals cover the whole year.
    "DELETE FROM income_years WHERE year > ?2 OR (year = ?2 AND ?1 < ?2 || '-12-31')",
    "DELETE FROM plan_steps",
    "DELETE FROM plan_holds",
];

/// Runs `work` on a copy of `db` as it stood on `date`. The copy is in a
/// private temporary folder, removed however `work` ends.
pub fn with_copy<T, E: From<Error>>(
    db: &Db,
    date: NaiveDate,
    today: NaiveDate,
    work: impl FnOnce(&Db) -> std::result::Result<T, E>,
) -> std::result::Result<T, E> {
    let folder = tempfile::Builder::new()
        .prefix("newt-pdf-")
        .tempdir()
        .map_err(|source| Error::Io {
            path: std::env::temp_dir().to_string_lossy().into_owned(),
            source,
        })?;
    // Dropped in this order: the database closes before its folder goes.
    let copy = copy(db, &folder.path().join("copy.db"), date, today)?;
    work(&copy)
}

fn copy(db: &Db, path: &Path, date: NaiveDate, today: NaiveDate) -> Result<Db> {
    let name = path.to_string_lossy();
    db.conn().execute("VACUUM INTO ?1", [name.as_ref()])?;
    let copy = Db::open_copy(path)?;
    let (day, year) = (date.to_string(), date.year());
    for sql in TRIM {
        let mut statement = copy.conn().prepare(sql)?;
        match statement.parameter_count() {
            0 => statement.execute([])?,
            1 => statement.execute([&day])?,
            _ => statement.execute(rusqlite::params![day, year])?,
        };
    }
    // The screens are asked for `date` as today, but it is still a past date
    // to the past asset mix (spec 040).
    copy.conn().execute(
        "INSERT OR REPLACE INTO local_settings (key, value) VALUES (?1, ?2)",
        [crate::calc::MIX_TODAY_KEY, &today.to_string()],
    )?;
    Ok(copy)
}

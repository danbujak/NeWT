//! Opening `newt.db`, running migrations, and the single write path.
//!
//! Every write to a synced table goes through [`Writer`], which saves the row
//! and its `changes` row in the same transaction. [`Db::write`] commits the
//! transaction only if the whole closure succeeds, so a failed write leaves
//! nothing behind.

use std::cell::Cell;
use std::path::{Path, PathBuf};

use chrono::{DateTime, SecondsFormat, TimeZone, Utc};
use rusqlite::types::Value;
use rusqlite::{
    Connection, OptionalExtension, Transaction, TransactionBehavior, params, params_from_iter,
};

use crate::error::{Error, Result};
use crate::ids::ChangeId;
use crate::model::ChangeOp;
use crate::store::Queries;

/// The numbered migrations, in order. Never edit one that has shipped: add a
/// new one at the end.
const MIGRATIONS: &[(i64, &str)] = &[
    (1, include_str!("../migrations/0001_initial.sql")),
    (2, include_str!("../migrations/0002_drop_checkin_draft.sql")),
    (3, include_str!("../migrations/0003_holdings.sql")),
    (4, include_str!("../migrations/0004_general_securities.sql")),
    (5, include_str!("../migrations/0005_goal_buckets.sql")),
    (6, include_str!("../migrations/0006_goal_targets.sql")),
    (7, include_str!("../migrations/0007_goal_dates.sql")),
    (8, include_str!("../migrations/0008_retirement.sql")),
    (9, include_str!("../migrations/0009_series.sql")),
    (10, include_str!("../migrations/0010_calculated_series.sql")),
    (11, include_str!("../migrations/0011_income.sql")),
    (12, include_str!("../migrations/0012_income_not_tax.sql")),
    (13, include_str!("../migrations/0013_assessments.sql")),
    (14, include_str!("../migrations/0014_class_sources.sql")),
    (15, include_str!("../migrations/0015_milestone_notes.sql")),
    (16, include_str!("../migrations/0016_milestone_classes.sql")),
    (17, include_str!("../migrations/0017_past_mix.sql")),
    (18, include_str!("../migrations/0018_beneficiaries.sql")),
    (
        19,
        include_str!("../migrations/0019_retirement_incomes.sql"),
    ),
    (20, include_str!("../migrations/0020_plan.sql")),
    (21, include_str!("../migrations/0021_income_blank_rows.sql")),
    (22, include_str!("../migrations/0022_income_sections.sql")),
    (23, include_str!("../migrations/0023_income_bank.sql")),
    (24, include_str!("../migrations/0024_holding_cost.sql")),
    (
        25,
        include_str!("../migrations/0025_retirement_simulation.sql"),
    ),
];

/// The newest schema version this code knows.
pub const SCHEMA_VERSION: i64 = MIGRATIONS[MIGRATIONS.len() - 1].0;

/// The first schema version with calculated series.
const CALCULATED_SERIES_VERSION: i64 = 10;

/// The first schema version with income sections.
const INCOME_SECTIONS_VERSION: i64 = 22;

/// An open NeWT database.
pub struct Db {
    conn: Connection,
    device_id: String,
    clock: Cell<Hlc>,
    path: Option<PathBuf>,
}

/// The last schema version whose balances are still in `entry_parts`.
const LAST_PARTS_VERSION: i64 = 3;

impl Db {
    /// Opens (or creates) the database file at `path` and brings its schema up
    /// to date. A new database is filled with the starting account types and
    /// tax treatments.
    pub fn open(path: &Path) -> Result<Db> {
        Db::from_connection(Connection::open(path)?, Some(path), true)
    }

    /// [`Db::open`] for a throwaway copy of a backup (spec 008): a conversion
    /// writes no safety backup, because the backup itself is one.
    pub(crate) fn open_copy(path: &Path) -> Result<Db> {
        Db::from_connection(Connection::open(path)?, Some(path), false)
    }

    /// A database that lives only in memory, for tests and previews.
    pub fn open_in_memory() -> Result<Db> {
        Db::from_connection(Connection::open_in_memory()?, None, false)
    }

    fn from_connection(mut conn: Connection, path: Option<&Path>, backup: bool) -> Result<Db> {
        conn.pragma_update(None, "foreign_keys", true)?;
        // The rollback journal, not the write-ahead log. SQLite's locks on macOS
        // and Linux are dropped when anything else in the process (a file
        // dialog reading file types) closes the same file. A write-ahead log is
        // shared state that another program then removes from under us; with a
        // rollback journal nothing is held between writes.
        conn.pragma_update(None, "journal_mode", "DELETE")?;
        // macOS only: make sure the journal is on the disk before the file is
        // changed, so a power cut can't leave a half-written save.
        conn.pragma_update(None, "fullfsync", true)?;
        // A database whose balances are still parts is converted (spec 027):
        // first a safety backup, then everything from here on in one write.
        let convert = crate::convert::is_needed(&conn)?;
        if convert
            && backup
            && let Some(path) = path
        {
            crate::backup::write_conversion_backup(
                &conn,
                path,
                chrono::Local::now().naive_local(),
            )?;
        }
        // The old original plan becomes a series (spec 033), so a safety backup
        // of the file as it was comes first. A conversion has made one already.
        if !convert
            && backup
            && let Some(path) = path
            && current_version(&conn).is_ok_and(|v| v < CALCULATED_SERIES_VERSION)
            && crate::series::has_old_plan(&conn)?
        {
            crate::backup::write_series_backup(&conn, path, chrono::Local::now().naive_local())?;
        } else if !convert
            && backup
            && let Some(path) = path
            && current_version(&conn).is_ok_and(|v| v < INCOME_SECTIONS_VERSION)
            && has_income_lines(&conn)
        {
            // Income lines are about to move into sections (spec 036).
            crate::backup::write_sections_backup(&conn, path, chrono::Local::now().naive_local())?;
        }
        migrate(
            &mut conn,
            if convert {
                LAST_PARTS_VERSION
            } else {
                SCHEMA_VERSION
            },
        )?;
        let device_id = device_id(&conn)?;
        let clock = Cell::new(Hlc::resume(&conn)?);
        let mut db = Db {
            conn,
            device_id,
            clock,
            path: path.map(Path::to_path_buf),
        };
        if convert {
            // If the check fails, none of this is kept, and an older NeWT can
            // still open the file.
            db.write(crate::convert::run)?;
        } else if is_empty(db.conn())? {
            db.write(crate::seed::seed_lists)?;
        } else if !db.has_ever_had_asset_class()? {
            // A database made before phase 2: add the starting classes once.
            db.write(crate::seed::seed_holdings)?;
        }
        crate::series::carry_old_plan(&mut db)?;
        crate::retirement_carry::carry_bucket_sources(&mut db)?;
        crate::income_sections::carry_lines(&mut db)?;
        crate::retirement_plans::carry_behaviours(&mut db)?;
        Ok(db)
    }

    /// The file this database was opened from; `None` for one in memory.
    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    /// This device's ID, made on first run and kept in `local_settings`.
    pub fn device_id(&self) -> &str {
        &self.device_id
    }

    /// The schema version recorded in the file.
    pub fn schema_version(&self) -> Result<i64> {
        current_version(&self.conn)
    }

    /// Runs `f` in one transaction. Everything it writes is saved together if
    /// it returns `Ok`, and nothing is saved if it returns `Err`.
    pub fn write<T>(&mut self, f: impl FnOnce(&mut Writer<'_>) -> Result<T>) -> Result<T> {
        // The write lock is taken at the start, so two writers queue up rather
        // than one of them failing part way. The commit also waits for readers.
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let clock_before = self.clock.get();
        let mut writer = Writer {
            tx,
            device_id: &self.device_id,
            clock: &self.clock,
        };
        match f(&mut writer) {
            Ok(value) => match writer.tx.commit() {
                Ok(()) => Ok(value),
                Err(error) => {
                    self.clock.set(clock_before);
                    Err(error.into())
                }
            },
            Err(error) => {
                // Dropping the transaction rolls it back.
                drop(writer);
                self.clock.set(clock_before);
                Err(error)
            }
        }
    }

    /// The connection, for reads.
    pub(crate) fn conn(&self) -> &Connection {
        &self.conn
    }

    /// The connection, for a restore (spec 008).
    pub(crate) fn conn_mut(&mut self) -> &mut Connection {
        &mut self.conn
    }

    /// Reads the change log's clock again after the database's contents were
    /// replaced by a restore, so new changes sort after every restored one.
    pub(crate) fn after_restore(&mut self) -> Result<()> {
        self.clock.set(Hlc::resume(&self.conn)?);
        Ok(())
    }
}

/// Whether there are income lines; false for a file from before they existed.
fn has_income_lines(conn: &Connection) -> bool {
    conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM income_lines WHERE deleted_at IS NULL)",
        [],
        |row| row.get(0),
    )
    .unwrap_or(false)
}

/// Brings the schema up to date, as far as version `upto`.
fn migrate(conn: &mut Connection, upto: i64) -> Result<()> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS schema_migrations (
             version    INTEGER PRIMARY KEY NOT NULL,
             applied_at TEXT NOT NULL
         ) STRICT;",
    )?;
    let found = current_version(conn)?;
    if found > SCHEMA_VERSION {
        return Err(Error::SchemaTooNew {
            found,
            known: SCHEMA_VERSION,
        });
    }
    for (version, sql) in MIGRATIONS.iter().filter(|(v, _)| *v > found && *v <= upto) {
        let tx = conn.transaction()?;
        apply(&tx, *version, sql)?;
        tx.commit()?;
    }
    Ok(())
}

fn apply(conn: &Connection, version: i64, sql: &str) -> Result<()> {
    conn.execute_batch(sql)?;
    conn.execute(
        "INSERT INTO schema_migrations (version, applied_at) VALUES (?1, ?2)",
        params![version, now_timestamp()],
    )?;
    Ok(())
}

/// Runs the migrations not yet applied inside the caller's transaction.
pub(crate) fn migrate_within(conn: &Connection) -> Result<()> {
    let found = current_version(conn)?;
    for (version, sql) in MIGRATIONS.iter().filter(|(v, _)| *v > found) {
        apply(conn, *version, sql)?;
    }
    Ok(())
}

/// True when nothing has ever been written: no change and no account type,
/// live or deleted. The starting lists are written then. Deciding from the
/// data, not from whether a migration just ran, means a first open that
/// stopped part way still gets its lists on the next open.
fn is_empty(conn: &Connection) -> Result<bool> {
    let rows: i64 = conn.query_row(
        "SELECT (SELECT COUNT(*) FROM changes) + (SELECT COUNT(*) FROM account_types)",
        [],
        |row| row.get(0),
    )?;
    Ok(rows == 0)
}

fn current_version(conn: &Connection) -> Result<i64> {
    Ok(conn.query_row(
        "SELECT COALESCE(MAX(version), 0) FROM schema_migrations",
        [],
        |row| row.get(0),
    )?)
}

/// Reads this device's ID from `local_settings`, making one on first run.
fn device_id(conn: &Connection) -> Result<String> {
    let existing: Option<String> = conn
        .query_row(
            "SELECT value FROM local_settings WHERE key = 'device_id'",
            [],
            |row| row.get(0),
        )
        .optional()?;
    match existing {
        Some(id) => Ok(id),
        None => {
            let id = uuid::Uuid::now_v7().hyphenated().to_string();
            conn.execute(
                "INSERT INTO local_settings (key, value) VALUES ('device_id', ?1)",
                [&id],
            )?;
            Ok(id)
        }
    }
}

/// The current time as stored in timestamp columns: UTC, RFC 3339, milliseconds.
pub(crate) fn now_timestamp() -> String {
    Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true)
}

/// The largest counter value: six digits, as written in `changes.at`.
const HLC_MAX_COUNTER: u32 = 999_999;

/// A hybrid logical clock: wall-clock milliseconds plus a counter, so every
/// change this device makes gets a later `at` than the one before, even if two
/// happen in the same millisecond or the system clock steps back.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Hlc {
    millis: i64,
    counter: u32,
}

impl Hlc {
    /// Picks up from the newest change already in the log.
    fn resume(conn: &Connection) -> Result<Hlc> {
        let latest: Option<String> = conn
            .query_row("SELECT MAX(at) FROM changes", [], |row| row.get(0))
            .optional()?
            .flatten();
        Ok(latest.and_then(|at| Hlc::parse(&at)).unwrap_or(Hlc {
            millis: 0,
            counter: 0,
        }))
    }

    /// The next reading, after `self`. When the counter would pass
    /// [`HLC_MAX_COUNTER`], the clock moves on by a millisecond instead, so the
    /// counter always fits its fixed width and the text keeps sorting in order.
    fn tick(self, wall_millis: i64) -> Hlc {
        if wall_millis > self.millis {
            Hlc {
                millis: wall_millis,
                counter: 0,
            }
        } else if self.counter < HLC_MAX_COUNTER {
            Hlc {
                millis: self.millis,
                counter: self.counter + 1,
            }
        } else {
            Hlc {
                millis: self.millis + 1,
                counter: 0,
            }
        }
    }

    /// `2026-12-20T09:30:00.000Z 000000 <device id>`: sorts as text in the order
    /// the changes happened.
    fn format(self, device_id: &str) -> String {
        let time: DateTime<Utc> = Utc
            .timestamp_millis_opt(self.millis)
            .single()
            .unwrap_or_default();
        format!(
            "{} {:06} {}",
            time.to_rfc3339_opts(SecondsFormat::Millis, true),
            self.counter,
            device_id
        )
    }

    fn parse(at: &str) -> Option<Hlc> {
        let mut parts = at.split(' ');
        let time = DateTime::parse_from_rfc3339(parts.next()?).ok()?;
        let counter = parts.next()?.parse().ok()?;
        Some(Hlc {
            millis: time.timestamp_millis(),
            counter,
        })
    }
}

/// A value for one column, as stored and as written to the change log.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Val {
    Null,
    Text(String),
    Int(i64),
}

impl Val {
    pub(crate) fn text(value: impl ToString) -> Val {
        Val::Text(value.to_string())
    }

    pub(crate) fn opt(value: Option<impl ToString>) -> Val {
        value.map_or(Val::Null, Val::text)
    }

    fn to_json(&self) -> serde_json::Value {
        match self {
            Val::Null => serde_json::Value::Null,
            Val::Text(text) => serde_json::Value::String(text.clone()),
            Val::Int(n) => serde_json::Value::from(*n),
        }
    }
}

impl Val {
    fn to_sql(&self) -> Value {
        match self {
            Val::Null => Value::Null,
            Val::Text(text) => Value::Text(text.clone()),
            Val::Int(n) => Value::Integer(*n),
        }
    }
}

pub(crate) type Columns = Vec<(&'static str, Val)>;

fn json_object(columns: &[(&'static str, Val)]) -> Result<String> {
    let map: serde_json::Map<String, serde_json::Value> = columns
        .iter()
        .map(|(name, value)| ((*name).to_string(), value.to_json()))
        .collect();
    Ok(serde_json::to_string(&map)?)
}

/// Writes rows inside one transaction, logging each write. Get one from
/// [`Db::write`].
pub struct Writer<'db> {
    tx: Transaction<'db>,
    device_id: &'db str,
    clock: &'db Cell<Hlc>,
}

impl Writer<'_> {
    /// The connection inside the transaction, for reads that must see this
    /// transaction's own writes.
    pub(crate) fn conn(&self) -> &Connection {
        &self.tx
    }

    /// Inserts a row and logs it. `columns` excludes `id` (or `key`).
    pub(crate) fn insert_row(
        &mut self,
        table: &'static str,
        key_column: &'static str,
        row_id: &str,
        columns: Columns,
    ) -> Result<()> {
        let taken: bool = self.tx.query_row(
            &format!("SELECT EXISTS (SELECT 1 FROM {table} WHERE {key_column} = ?1)"),
            [row_id],
            |row| row.get(0),
        )?;
        if taken {
            return Err(Error::invalid(
                "id",
                format!("{row_id} is already used in {table}, possibly by a deleted row"),
            ));
        }
        let names: Vec<&str> = std::iter::once(key_column)
            .chain(columns.iter().map(|(name, _)| *name))
            .collect();
        let placeholders: Vec<String> = (1..=names.len()).map(|i| format!("?{i}")).collect();
        let sql = format!(
            "INSERT INTO {table} ({}) VALUES ({})",
            names.join(", "),
            placeholders.join(", ")
        );
        let values = std::iter::once(Value::Text(row_id.to_string()))
            .chain(columns.iter().map(|(_, value)| value.to_sql()));
        self.tx.execute(&sql, params_from_iter(values))?;
        self.log(
            table,
            row_id,
            ChangeOp::Insert,
            None,
            &json_object(&columns)?,
        )
    }

    /// Updates the columns that differ between `old` and `new` and logs only
    /// those. Returns `false`, writing nothing, when nothing changed.
    pub(crate) fn update_row(
        &mut self,
        table: &'static str,
        key_column: &'static str,
        row_id: &str,
        old: &Columns,
        new: &Columns,
    ) -> Result<bool> {
        let mut before = Vec::new();
        let mut after = Vec::new();
        for ((name, old_value), (_, new_value)) in old.iter().zip(new) {
            if old_value != new_value {
                before.push((*name, old_value.clone()));
                after.push((*name, new_value.clone()));
            }
        }
        if after.is_empty() {
            return Ok(false);
        }
        let assignments: Vec<String> = after
            .iter()
            .enumerate()
            .map(|(i, (name, _))| format!("{name} = ?{}", i + 1))
            .collect();
        let sql = format!(
            "UPDATE {table} SET {} WHERE {key_column} = ?{}",
            assignments.join(", "),
            after.len() + 1
        );
        let values = after
            .iter()
            .map(|(_, value)| value.to_sql())
            .chain(std::iter::once(Value::Text(row_id.to_string())));
        self.tx.execute(&sql, params_from_iter(values))?;
        self.log(
            table,
            row_id,
            ChangeOp::Update,
            Some(json_object(&before)?),
            &json_object(&after)?,
        )?;
        Ok(true)
    }

    /// Soft deletes a live row by setting `deleted_at`, and logs it.
    pub(crate) fn soft_delete_row(&mut self, table: &'static str, row_id: &str) -> Result<()> {
        self.soft_delete_row_at(table, row_id, now_timestamp())
    }

    /// Like [`Self::soft_delete_row`], with the delete mark given, so rows
    /// deleted together share one mark and can be restored together.
    pub(crate) fn soft_delete_row_at(
        &mut self,
        table: &'static str,
        row_id: &str,
        now: String,
    ) -> Result<()> {
        let updated = self.tx.execute(
            &format!("UPDATE {table} SET deleted_at = ?1 WHERE id = ?2 AND deleted_at IS NULL"),
            params![now, row_id],
        )?;
        if updated == 0 {
            return Err(Error::not_found(table, row_id));
        }
        self.log(
            table,
            row_id,
            ChangeOp::Delete,
            Some(json_object(&[("deleted_at", Val::Null)])?),
            &json_object(&[("deleted_at", Val::Text(now))])?,
        )
    }

    /// Makes a soft deleted row live again by clearing `deleted_at`, and logs
    /// it. The mirror of [`Self::soft_delete_row`].
    pub(crate) fn restore_row(&mut self, table: &'static str, row_id: &str) -> Result<()> {
        let old: Option<String> = self
            .tx
            .query_row(
                &format!("SELECT deleted_at FROM {table} WHERE id = ?1 AND deleted_at IS NOT NULL"),
                params![row_id],
                |r| r.get(0),
            )
            .optional()?;
        let Some(old) = old else {
            return Err(Error::not_found(table, row_id));
        };
        self.tx.execute(
            &format!("UPDATE {table} SET deleted_at = NULL WHERE id = ?1"),
            params![row_id],
        )?;
        self.log(
            table,
            row_id,
            ChangeOp::Update,
            Some(json_object(&[("deleted_at", Val::Text(old))])?),
            &json_object(&[("deleted_at", Val::Null)])?,
        )
    }

    fn log(
        &mut self,
        table: &str,
        row_id: &str,
        op: ChangeOp,
        old_values: Option<String>,
        new_values: &str,
    ) -> Result<()> {
        let hlc = self.clock.get().tick(Utc::now().timestamp_millis());
        self.clock.set(hlc);
        self.tx.execute(
            "INSERT INTO changes (id, at, device_id, table_name, row_id, op, old_values, new_values)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                ChangeId::new().to_string(),
                hlc.format(self.device_id),
                self.device_id,
                table,
                row_id,
                op.as_str(),
                old_values,
                new_values
            ],
        )?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A file at schema 9 holding the old original plan.
    fn with_old_plan(path: &Path, settings: &str) {
        let mut conn = Connection::open(path).unwrap();
        migrate(&mut conn, 9).unwrap();
        conn.execute_batch(&format!(
            "INSERT INTO settings (key, value) VALUES {settings};"
        ))
        .unwrap();
    }

    #[test]
    fn the_old_plan_becomes_a_series_after_a_backup() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("newt.db");
        with_old_plan(
            &path,
            "('projection_plan_year', '2020'), ('projection_plan_amount', '1000'),
             ('projection_plan_saving', 'USD 50'), ('projection_plan_growth', '0.05')",
        );
        let db = Db::open(&path).unwrap();
        let series = crate::series::all_series(&db).unwrap();
        assert_eq!(series.len(), 1);
        assert_eq!(series[0].name, "Original plan");
        let plan = series[0].plan.clone().unwrap();
        assert_eq!(plan.start.to_string(), "2020-01-01");
        assert_eq!(plan.amount.amount.to_string(), "1000");
        assert_eq!(plan.amount.currency, crate::Currency::CAD);
        assert_eq!(plan.saving.currency, crate::Currency::USD);
        assert_eq!(plan.growth.to_string(), "0.05");
        assert_eq!(db.setting("projection_plan_year").unwrap().unwrap(), "");

        let backups = || {
            std::fs::read_dir(crate::backup::default_backup_folder(&path))
                .unwrap()
                .count()
        };
        assert_eq!(backups(), 1);
        drop(db);
        // Opening again changes nothing.
        let db = Db::open(&path).unwrap();
        assert_eq!(crate::series::all_series(&db).unwrap().len(), 1);
        assert_eq!(backups(), 1);
    }

    #[test]
    fn an_unreadable_plan_does_not_stop_the_database_opening() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("newt.db");
        with_old_plan(
            &path,
            "('projection_plan_year', '2020'), ('projection_plan_amount', 'lots')",
        );
        let db = Db::open(&path).unwrap();
        assert!(crate::series::all_series(&db).unwrap().is_empty());
        assert_eq!(
            db.setting("projection_plan_amount").unwrap().unwrap(),
            "lots"
        );
    }

    #[test]
    fn a_plan_that_was_never_drawn_is_left_alone() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("newt.db");
        with_old_plan(&path, "('projection_plan_year', '2020')");
        let db = Db::open(&path).unwrap();
        assert!(crate::series::all_series(&db).unwrap().is_empty());
        assert!(!crate::backup::default_backup_folder(&path).exists());
    }

    #[test]
    fn goal_years_become_sets_dated_at_the_years_end() {
        let mut conn = Connection::open_in_memory().unwrap();
        migrate(&mut conn, 6).unwrap();
        conn.execute_batch(
            "INSERT INTO goal_buckets (id, name, group_name, sort_order, income)
             VALUES ('b', 'Bonds', '', 1, 'none');
             INSERT INTO goal_years (id, year, rent_target, rent_actual)
             VALUES ('y1', 2025, '1', '2'),
                    ('y2', CAST(strftime('%Y', 'now', 'localtime') AS INTEGER), '3', '4');
             INSERT INTO goal_amounts (id, year, bucket_id, target) VALUES ('a', 2030, 'b', '5');",
        )
        .unwrap();
        migrate(&mut conn, SCHEMA_VERSION).unwrap();
        let text = |sql: &str| -> String { conn.query_row(sql, [], |r| r.get(0)).unwrap() };
        assert_eq!(
            text("SELECT date FROM goal_years WHERE id = 'y1'"),
            "2025-12-31"
        );
        assert_eq!(text("SELECT date FROM goal_amounts"), "2030-12-31");
        assert_eq!(text("SELECT target FROM goal_amounts"), "5");
        assert_eq!(
            text("SELECT value FROM settings WHERE key = 'goals_rent_now'"),
            "4"
        );
    }

    #[test]
    fn placed_buckets_ask_to_be_carried_to_classes() {
        let flag = |placing: &str| {
            let mut conn = Connection::open_in_memory().unwrap();
            migrate(&mut conn, 13).unwrap();
            conn.execute_batch(&format!(
                "INSERT INTO retirement_sources (id, name, kind, total_rate, cash_rate)
                 VALUES ('s', 'Stocks', 'investment', '0.04', '0.02');
                 INSERT INTO goal_buckets (id, name, source_id) VALUES ('b', 'Bonds', {placing});"
            ))
            .unwrap();
            migrate(&mut conn, SCHEMA_VERSION).unwrap();
            conn.query_row(
                "SELECT COUNT(*) FROM local_settings WHERE key = 'carry_bucket_sources'",
                [],
                |r| r.get::<_, i64>(0),
            )
            .unwrap()
        };
        assert_eq!(flag("'s'"), 1);
        assert_eq!(flag("NULL"), 0);
    }

    #[test]
    fn clock_always_moves_forward() {
        let start = Hlc {
            millis: 1_000,
            counter: 3,
        };
        assert_eq!(
            start.tick(2_000),
            Hlc {
                millis: 2_000,
                counter: 0
            }
        );
        // Same millisecond, or the wall clock stepped back: the counter moves on.
        assert_eq!(
            start.tick(1_000),
            Hlc {
                millis: 1_000,
                counter: 4
            }
        );
        assert_eq!(
            start.tick(500),
            Hlc {
                millis: 1_000,
                counter: 4
            }
        );
    }

    #[test]
    fn a_full_counter_moves_the_clock_on_instead_of_overflowing() {
        let full = Hlc {
            millis: 1_000,
            counter: HLC_MAX_COUNTER,
        };
        let next = full.tick(1_000);
        assert_eq!(
            next,
            Hlc {
                millis: 1_001,
                counter: 0
            }
        );
        assert!(full.format("d") < next.format("d"));
    }

    #[test]
    fn clock_text_sorts_in_order_and_parses_back() {
        let a = Hlc {
            millis: 1_766_000_000_000,
            counter: 9,
        };
        let b = a.tick(a.millis);
        let c = b.tick(a.millis + 1);
        let (ta, tb, tc) = (a.format("dev"), b.format("dev"), c.format("dev"));
        assert!(ta < tb && tb < tc);
        assert_eq!(Hlc::parse(&tb), Some(b));
    }
}

//! Export to JSON and CSV (spec 008): everything the data says now, to read in
//! a spreadsheet or another tool. Exports hold live rows only; a backup file is
//! the complete record.

use std::collections::HashMap;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use chrono::{DateTime, NaiveDate, SecondsFormat, Utc};
use rusqlite::types::Value;
use serde::ser::{Serialize, SerializeMap, Serializer};

use crate::db::Db;
use crate::error::{Error, Result};
use crate::model::EntryPart;
use crate::store::Queries;

/// The tables exported, in order. `changes` and `local_settings` are left out.
pub const TABLES: [&str; 35] = [
    "account_types",
    "tax_treatments",
    "account_groups",
    "retirement_levels",
    "retirement_sources",
    "retirement_incomes",
    "retirement_plans",
    "retirement_runs",
    "series",
    "series_points",
    "income_categories",
    "income_years",
    "income_sections",
    "income_lines",
    "income_rates",
    "goal_buckets",
    "goal_years",
    "goal_amounts",
    "goal_classes",
    "past_mix",
    "accounts",
    "checkins",
    "entries",
    "assessments",
    "beneficiaries",
    "asset_classes",
    "securities",
    "entry_holdings",
    "allocation_targets",
    "allocation_target_lines",
    "fx_rates",
    "plan_steps",
    "plan_holds",
    "annotations",
    "settings",
];

/// The layout of the JSON export. 2 has no `entry_parts`: balances are in
/// `entry_holdings` and `securities` (spec 027). 3 adds `goal_buckets` and the
/// `bucket_id` of accounts and securities. 4 adds `goal_years` and
/// `goal_amounts` (spec 029). 5 gives those two a `date` in place of `year`.
/// 6 adds `retirement_levels`, `retirement_sources`, the `source_id` of a
/// bucket and `is_home` of an account (spec 031). 7 adds `series` and
/// `series_points` (spec 033). 8 gives a series `start_date`, `start_amount`,
/// `saving`, `growth` and `saving_raise`. 9 adds `income_categories`,
/// `income_years`, `income_lines` and `income_rates` (spec 036). 10 adds the
/// `not_tax` of an income category. 11 adds `assessments` (spec 038). 12 adds the
/// `source_id` of an asset class (spec 037). 13 adds the `notes` of a row of
/// `goal_years` (spec 037). 14 adds `goal_classes` (spec 037).
/// 15 adds `past_mix` (spec 040). 16 adds `beneficiaries` (spec 042). 17 adds
/// `retirement_incomes` (spec 043). 18 adds `plan_steps` and `plan_holds`
/// (spec 044). 19 adds the `blank` of an income line (spec 036).
/// 20 adds `income_sections` and the `section_id` of an income line. 21 adds
/// the bank change and refund typed for a section. 22 adds the `cost` of a
/// holding (spec 047). 23 adds `retirement_plans`, `retirement_runs` and the
/// `behaves_like` of an asset class (spec 048).
const FORMAT_VERSION: u32 = 23;

/// A UTF-8 byte order mark, so Excel reads accented names correctly.
const BOM: &[u8] = "\u{FEFF}".as_bytes();

struct TableData {
    columns: Vec<String>,
    rows: Vec<Vec<Value>>,
}

fn read_table(db: &Db, table: &str) -> Result<TableData> {
    let conn = db.conn();
    let mut columns: Vec<String> = conn
        .prepare(&format!("SELECT name FROM pragma_table_info('{table}')"))?
        .query_map([], |row| row.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    let soft_deleted = columns.iter().any(|c| c == "deleted_at");
    columns.retain(|c| c != "deleted_at");
    let order = if columns.iter().any(|c| c == "id") {
        "id"
    } else {
        "key"
    };
    let filter = if soft_deleted {
        " WHERE deleted_at IS NULL"
    } else {
        ""
    };
    let sql = format!(
        "SELECT {} FROM {table}{filter} ORDER BY {order}",
        columns.join(", ")
    );
    let mut stmt = conn.prepare(&sql)?;
    let width = columns.len();
    let rows = stmt
        .query_map([], |row| {
            (0..width)
                .map(|i| row.get::<_, Value>(i))
                .collect::<rusqlite::Result<Vec<Value>>>()
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    for value in rows.iter().flatten() {
        // Money, rates and ownership are text; nothing is stored as a
        // floating-point number, and an export never converts one.
        if matches!(value, Value::Real(_) | Value::Blob(_)) {
            return Err(Error::Corrupt(format!(
                "{table} holds a value that is neither text nor a whole number"
            )));
        }
    }
    Ok(TableData { columns, rows })
}

/// A JSON object that keeps its keys in the order they were added.
struct Ordered<'a>(&'a [(String, serde_json::Value)]);

impl Serialize for Ordered<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(Some(self.0.len()))?;
        for (key, value) in self.0 {
            map.serialize_entry(key, value)?;
        }
        map.end()
    }
}

struct Table<'a>(&'a TableData);

impl Serialize for Table<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error> {
        let objects: Vec<Vec<(String, serde_json::Value)>> = self
            .0
            .rows
            .iter()
            .map(|row| {
                self.0
                    .columns
                    .iter()
                    .cloned()
                    .zip(row.iter().map(json_value))
                    .collect()
            })
            .collect();
        serializer.collect_seq(objects.iter().map(|object| Ordered(object)))
    }
}

fn json_value(value: &Value) -> serde_json::Value {
    match value {
        Value::Integer(n) => serde_json::Value::from(*n),
        Value::Text(text) => serde_json::Value::String(text.clone()),
        _ => serde_json::Value::Null,
    }
}

struct Document {
    header: Vec<(String, serde_json::Value)>,
    tables: Vec<(&'static str, TableData)>,
}

impl Serialize for Document {
    fn serialize<S: Serializer>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(Some(self.header.len() + self.tables.len()))?;
        for (key, value) in &self.header {
            map.serialize_entry(key, value)?;
        }
        for (name, data) in &self.tables {
            map.serialize_entry(name, &Table(data))?;
        }
        map.end()
    }
}

fn io_error(path: &Path) -> impl FnOnce(std::io::Error) -> Error + '_ {
    move |source| Error::Io {
        path: path.display().to_string(),
        source,
    }
}

/// Writes every live record to one pretty-printed JSON file.
pub fn write_json(db: &Db, path: &Path, now: DateTime<Utc>) -> Result<()> {
    crate::backup::refuse_database_files(db, path)?;
    let mut tables = Vec::new();
    for table in TABLES {
        tables.push((table, read_table(db, table)?));
    }
    let document = Document {
        header: vec![
            ("format".into(), "newt-export".into()),
            ("format_version".into(), FORMAT_VERSION.into()),
            ("schema_version".into(), db.schema_version()?.into()),
            (
                "exported_at".into(),
                now.to_rfc3339_opts(SecondsFormat::Secs, true).into(),
            ),
        ],
        tables,
    };
    let mut partial = path.as_os_str().to_os_string();
    partial.push(".partial");
    let partial = PathBuf::from(partial);
    let written = (|| -> Result<()> {
        let mut text = serde_json::to_string_pretty(&document)?;
        text.push('\n');
        let mut file = fs::File::create(&partial).map_err(io_error(&partial))?;
        file.write_all(text.as_bytes())
            .map_err(io_error(&partial))?;
        file.sync_all().map_err(io_error(&partial))?;
        drop(file);
        fs::rename(&partial, path).map_err(io_error(path))
    })();
    if written.is_err() {
        let _ = fs::remove_file(&partial);
    }
    written
}

fn csv_cell(value: &Value) -> String {
    match value {
        Value::Integer(n) => n.to_string(),
        Value::Text(text) => text.clone(),
        _ => String::new(),
    }
}

fn csv_writer(path: &Path) -> Result<csv::Writer<fs::File>> {
    let mut file = fs::File::create(path).map_err(io_error(path))?;
    file.write_all(BOM).map_err(io_error(path))?;
    Ok(csv::WriterBuilder::new()
        .terminator(csv::Terminator::CRLF)
        .from_writer(file))
}

fn csv_error(path: &Path) -> impl FnOnce(csv::Error) -> Error + '_ {
    move |e| Error::Io {
        path: path.display().to_string(),
        source: std::io::Error::other(e.to_string()),
    }
}

/// One row per live entry of a live account; `balances.csv` has one row for
/// each kind and currency in each of them.
const BALANCES_SQL: &str = "SELECT e.id, e.date, a.name, a.institution, t.name, x.name,
        e.ownership
    FROM entries e
    JOIN accounts a ON a.id = e.account_id AND a.deleted_at IS NULL
    JOIN account_types t ON t.id = a.type_id
    LEFT JOIN tax_treatments x ON x.id = a.tax_treatment_id
    WHERE e.deleted_at IS NULL
    ORDER BY e.date, a.name, e.account_id";

const BALANCES_HEADER: [&str; 9] = [
    "date",
    "account",
    "institution",
    "type",
    "tax_treatment",
    "kind",
    "currency",
    "amount",
    "ownership",
];

fn write_csv_files(db: &Db, folder: &Path) -> Result<()> {
    for table in TABLES {
        let data = read_table(db, table)?;
        let path = folder.join(format!("{table}.csv"));
        let mut writer = csv_writer(&path)?;
        writer
            .write_record(&data.columns)
            .map_err(csv_error(&path))?;
        for row in &data.rows {
            writer
                .write_record(row.iter().map(csv_cell))
                .map_err(csv_error(&path))?;
        }
        writer.flush().map_err(io_error(&path))?;
    }
    let path = folder.join("balances.csv");
    let mut writer = csv_writer(&path)?;
    writer
        .write_record(BALANCES_HEADER)
        .map_err(csv_error(&path))?;
    let parts: HashMap<String, Vec<EntryPart>> = db
        .entries()?
        .into_iter()
        .map(|e| (e.id.to_string(), e.parts))
        .collect();
    let mut stmt = db.conn().prepare(BALANCES_SQL)?;
    let mut rows = stmt.query([])?;
    while let Some(row) = rows.next()? {
        let id: String = row.get(0)?;
        let cells = (1..7)
            .map(|i| row.get::<_, Value>(i).map(|v| csv_cell(&v)))
            .collect::<rusqlite::Result<Vec<String>>>()?;
        for part in parts.get(&id).into_iter().flatten() {
            let (kind, currency, amount) = (
                part.kind.to_string(),
                part.value.currency.to_string(),
                part.value.amount.to_string(),
            );
            let [date, account, institution, account_type, tax, ownership] = &cells[..] else {
                continue;
            };
            writer
                .write_record([
                    date,
                    account,
                    institution,
                    account_type,
                    tax,
                    &kind,
                    &currency,
                    &amount,
                    ownership,
                ])
                .map_err(csv_error(&path))?;
        }
    }
    writer.flush().map_err(io_error(&path))
}

/// Writes one CSV file per table plus `balances.csv` into a new folder named
/// `NeWT export <date>` inside `parent` (with ` (2)`, ` (3)` if taken). If any
/// file fails, the new folder is removed. Returns the folder.
pub fn write_csv(db: &Db, parent: &Path, today: NaiveDate) -> Result<PathBuf> {
    let base = format!("NeWT export {}", today.format("%Y-%m-%d"));
    let mut folder = parent.join(&base);
    let mut n = 2;
    while folder.exists() {
        folder = parent.join(format!("{base} ({n})"));
        n += 1;
    }
    fs::create_dir(&folder).map_err(io_error(&folder))?;
    match write_csv_files(db, &folder) {
        Ok(()) => Ok(folder),
        Err(error) => {
            let _ = fs::remove_dir_all(&folder);
            Err(error)
        }
    }
}

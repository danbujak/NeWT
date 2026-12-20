//! Reading the spreadsheet: its snapshots (Archive and year tabs) and its
//! History tab. Nothing here touches the database.
//!
//! An xlsx file stores every number as a binary floating-point value. Each
//! one is turned into an exact `Decimal` through its shortest decimal text,
//! which gives back the number as it was typed or calculated in the sheet. No
//! arithmetic is ever done before that conversion.

use std::path::Path;

use calamine::{Data, DataType, Reader, open_workbook_auto};
use chrono::NaiveDate;
use rust_decimal::Decimal;

use crate::error::{Error, Result};
use crate::money::{Currency, parse_decimal};

/// The spreadsheet's Type column.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum RowType {
    /// Amount is the book or purchase value; Balance is the loan against it.
    Asset,
    /// Amount is the market value above book, for an asset with the same name.
    Appreciation,
    Cash,
    Investment,
    /// Amount is the credit limit; Balance is what is owed (negative) or owed
    /// to you (positive).
    Credit,
}

impl RowType {
    fn parse(text: &str) -> Option<RowType> {
        match text.trim() {
            "Asset" => Some(RowType::Asset),
            "Appreciation" => Some(RowType::Appreciation),
            "Cash" => Some(RowType::Cash),
            "Investment" => Some(RowType::Investment),
            "Credit" => Some(RowType::Credit),
            _ => None,
        }
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            RowType::Asset => "Asset",
            RowType::Appreciation => "Appreciation",
            RowType::Cash => "Cash",
            RowType::Investment => "Investment",
            RowType::Credit => "Credit",
        }
    }
}

/// One account line in one snapshot.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SheetRow {
    pub name: String,
    pub row_type: RowType,
    pub sub_type: Option<String>,
    pub institution: Option<String>,
    /// In `currency`.
    pub amount: Decimal,
    /// The Currency column, or CAD in older snapshots that have none (their
    /// values are already in CAD).
    pub currency: Currency,
    /// Always CAD (the sheet's "Balance (CAD)" column).
    pub balance: Decimal,
    pub ownership: Decimal,
}

/// One recorded snapshot: a block in a year tab or the Archive tab.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Snapshot {
    pub sheet: String,
    pub date: NaiveDate,
    /// The USD to CAD "Conversion Rate", in snapshots that have one.
    pub usd_cad: Option<Decimal>,
    pub rows: Vec<SheetRow>,
}

/// One row of the History tab.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HistoryLine {
    pub date: NaiveDate,
    pub net_worth: Decimal,
    pub notes: Option<String>,
}

/// Everything the import reads from a workbook.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Workbook {
    /// Oldest first.
    pub snapshots: Vec<Snapshot>,
    /// Oldest first. Empty if the workbook has no History tab.
    pub history: Vec<HistoryLine>,
    /// Things that were skipped or assumed, to show the person importing.
    pub warnings: Vec<String>,
}

/// Sheets that hold snapshots: the Archive tab and tabs named by a year.
fn is_snapshot_sheet(name: &str) -> bool {
    name == "Archive" || (name.len() == 4 && name.chars().all(|c| c.is_ascii_digit()))
}

fn bad(sheet: &str, row: usize, message: impl std::fmt::Display) -> Error {
    Error::Import(format!("{sheet}, row {}: {message}", row + 1))
}

fn text(cell: Option<&Data>) -> Option<String> {
    match cell? {
        Data::String(s) => {
            let t = s.trim();
            (!t.is_empty()).then(|| t.to_string())
        }
        _ => None,
    }
}

fn number(cell: Option<&Data>) -> std::result::Result<Option<Decimal>, String> {
    match cell {
        None | Some(Data::Empty) => Ok(None),
        Some(Data::Int(i)) => Ok(Some(Decimal::from(*i))),
        Some(Data::Float(x)) => parse_decimal("number", &x.to_string())
            .map(Some)
            .map_err(|_| format!("{x} is not a usable number")),
        Some(Data::String(s)) if s.trim().is_empty() => Ok(None),
        Some(Data::String(s)) => parse_decimal("number", &s.trim().replace(',', ""))
            .map(Some)
            .map_err(|_| format!("\"{s}\" is not a number")),
        Some(other) => Err(format!("{other:?} is not a number")),
    }
}

fn date(cell: Option<&Data>) -> Option<NaiveDate> {
    match cell? {
        Data::String(s) => s.trim().parse().ok(),
        other => other.as_date(),
    }
}

/// If `row` starts a snapshot, its date and conversion rate.
fn snapshot_start(row: &[Data]) -> Option<(NaiveDate, Option<Decimal>)> {
    let first = row.first()?;
    let found = match first {
        Data::String(s) if s.trim_start().starts_with("Date:") => {
            let rest = s.trim_start().trim_start_matches("Date:").trim();
            if rest.is_empty() {
                date(row.get(1))
            } else {
                rest.parse().ok()
            }
        }
        Data::DateTime(_) | Data::DateTimeIso(_) => date(Some(first)),
        _ => None,
    }?;
    let rate = row
        .iter()
        .position(|c| text(Some(c)).as_deref() == Some("Conversion Rate"))
        .and_then(|i| {
            row[i + 1..]
                .iter()
                .find(|c| !matches!(c, Data::Empty))
                .and_then(|c| number(Some(c)).ok().flatten())
        });
    Some((found, rate))
}

/// Where each column is, from a header row.
struct Columns {
    name: usize,
    row_type: usize,
    sub_type: Option<usize>,
    institution: Option<usize>,
    amount: usize,
    currency: Option<usize>,
    balance: usize,
    ownership: usize,
}

impl Columns {
    fn from_header(row: &[Data]) -> Option<Columns> {
        let find = |names: &[&str]| {
            row.iter()
                .position(|c| text(Some(c)).is_some_and(|t| names.contains(&t.as_str())))
        };
        if text(row.first()).as_deref() != Some("Name") {
            return None;
        }
        Some(Columns {
            name: 0,
            row_type: find(&["Type"])?,
            sub_type: find(&["Sub type", "Subtype", "Sub Type"]),
            institution: find(&["Institution"]),
            amount: find(&["Amount", "Value", "Value (CAD)"])?,
            currency: find(&["Currency"]),
            balance: find(&["Balance (CAD)", "Balance"])?,
            ownership: find(&["Ownership"])?,
        })
    }
}

/// Reads the snapshots and the History tab from the workbook at `path`.
pub fn read_workbook(path: &Path) -> Result<Workbook> {
    let mut book = open_workbook_auto(path)
        .map_err(|e| Error::Import(format!("can't open {}: {e}", path.display())))?;
    let mut out = Workbook::default();
    for sheet in book.sheet_names() {
        if !is_snapshot_sheet(&sheet) {
            continue;
        }
        let range = book
            .worksheet_range(&sheet)
            .map_err(|e| Error::Import(format!("can't read sheet {sheet}: {e}")))?;
        read_snapshots(&sheet, range.rows(), &mut out)?;
    }
    if book.sheet_names().iter().any(|s| s == "History") {
        let range = book
            .worksheet_range("History")
            .map_err(|e| Error::Import(format!("can't read sheet History: {e}")))?;
        out.history = read_history(range.rows())?;
    }
    out.snapshots.sort_by_key(|s| s.date);
    for pair in out.snapshots.windows(2) {
        if pair[0].date == pair[1].date {
            return Err(Error::Import(format!(
                "two snapshots are dated {} ({} and {})",
                pair[0].date, pair[0].sheet, pair[1].sheet
            )));
        }
    }
    Ok(out)
}

fn read_snapshots<'a>(
    sheet: &str,
    rows: impl Iterator<Item = &'a [Data]>,
    out: &mut Workbook,
) -> Result<()> {
    let mut pending: Option<(NaiveDate, Option<Decimal>)> = None;
    let mut current: Option<(Snapshot, Columns)> = None;
    for (i, row) in rows.enumerate() {
        if let Some(start) = snapshot_start(row) {
            if let Some((snapshot, _)) = current.take() {
                out.snapshots.push(snapshot);
            }
            pending = Some(start);
            continue;
        }
        if let Some(columns) = Columns::from_header(row) {
            let Some((date, usd_cad)) = pending.take() else {
                return Err(bad(sheet, i, "a header row with no \"Date:\" row above it"));
            };
            current = Some((
                Snapshot {
                    sheet: sheet.to_string(),
                    date,
                    usd_cad,
                    rows: Vec::new(),
                },
                columns,
            ));
            continue;
        }
        let Some((snapshot, cols)) = current.as_mut() else {
            continue;
        };
        let Some(name) = text(row.get(cols.name)) else {
            continue;
        };
        let Some(type_text) = text(row.get(cols.row_type)) else {
            out.warnings.push(format!(
                "{sheet}, row {}: \"{name}\" has no Type and was skipped",
                i + 1
            ));
            continue;
        };
        let row_type = RowType::parse(&type_text)
            .ok_or_else(|| bad(sheet, i, format!("unknown Type \"{type_text}\"")))?;
        let num = |col: usize, what: &str| -> Result<Decimal> {
            number(row.get(col))
                .map(|n| n.unwrap_or(Decimal::ZERO))
                .map_err(|e| bad(sheet, i, format!("{what}: {e}")))
        };
        let currency = match cols.currency.and_then(|c| text(row.get(c))) {
            Some(code) => Currency::new(&code).map_err(|e| bad(sheet, i, e))?,
            None => Currency::CAD,
        };
        let ownership = match number(row.get(cols.ownership)) {
            Ok(Some(o)) => o,
            Ok(None) => {
                out.warnings.push(format!(
                    "{sheet}, row {}: \"{name}\" has no Ownership; taken as 1",
                    i + 1
                ));
                Decimal::ONE
            }
            Err(e) => return Err(bad(sheet, i, format!("Ownership: {e}"))),
        };
        if ownership.is_zero() {
            out.warnings.push(format!(
                "{sheet}, row {}: \"{name}\" has an ownership of 0 and was skipped",
                i + 1
            ));
            continue;
        }
        snapshot.rows.push(SheetRow {
            name,
            row_type,
            sub_type: cols.sub_type.and_then(|c| text(row.get(c))),
            institution: cols
                .institution
                .and_then(|c| text(row.get(c)))
                .filter(|t| t != "N/A"),
            amount: num(cols.amount, "Amount")?,
            currency,
            balance: num(cols.balance, "Balance")?,
            ownership,
        });
    }
    if let Some((snapshot, _)) = current {
        out.snapshots.push(snapshot);
    }
    Ok(())
}

fn read_history<'a>(mut rows: impl Iterator<Item = &'a [Data]>) -> Result<Vec<HistoryLine>> {
    let Some(header) = rows.next() else {
        return Ok(Vec::new());
    };
    let find = |name: &str| {
        header
            .iter()
            .position(|c| text(Some(c)).is_some_and(|t| t.eq_ignore_ascii_case(name)))
    };
    let (Some(date_col), Some(worth_col)) = (find("DATE"), find("NET WORTH")) else {
        return Err(Error::Import(
            "the History tab has no DATE or NET WORTH column".into(),
        ));
    };
    let notes_col = find("NOTES");
    let mut lines = Vec::new();
    for (i, row) in rows.enumerate() {
        let Some(d) = date(row.get(date_col)) else {
            continue;
        };
        let Some(worth) = number(row.get(worth_col))
            .map_err(|e| bad("History", i + 1, format!("NET WORTH: {e}")))?
        else {
            continue;
        };
        lines.push(HistoryLine {
            date: d,
            net_worth: worth,
            notes: notes_col.and_then(|c| text(row.get(c))),
        });
    }
    lines.sort_by_key(|l| l.date);
    Ok(lines)
}

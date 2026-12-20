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
    pub(crate) fn parse(text: &str) -> Option<RowType> {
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
    /// The sheet's "Amount (CAD)" column, in snapshots that have one. Only
    /// used to check the conversion rate; NeWT converts `amount` itself.
    pub amount_cad: Option<Decimal>,
    /// Always CAD (the sheet's "Balance (CAD)" column).
    pub balance: Decimal,
    pub ownership: Decimal,
}

/// One recorded snapshot: a block in a year tab or the Archive tab.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Snapshot {
    pub sheet: String,
    pub date: NaiveDate,
    /// The USD to CAD rate the snapshot's rows use: the "Conversion Rate"
    /// cell, unless the rows' "Amount (CAD)" values agree on another rate
    /// (see [`settle_rate`]).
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
    amount_cad: Option<usize>,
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
            amount_cad: find(&["Currency"]).and(find(&["Amount (CAD)"])),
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
            if let Some((mut snapshot, _)) = current.take() {
                settle_rate(&mut snapshot, &mut out.warnings);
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
            amount_cad: match cols.amount_cad {
                Some(c) => {
                    number(row.get(c)).map_err(|e| bad(sheet, i, format!("Amount (CAD): {e}")))?
                }
                None => None,
            },
            currency,
            balance: num(cols.balance, "Balance")?,
            ownership,
        });
    }
    if let Some((mut snapshot, _)) = current {
        settle_rate(&mut snapshot, &mut out.warnings);
        out.snapshots.push(snapshot);
    }
    Ok(())
}

/// How far a row's "Amount (CAD)" may be from Amount × rate and still count
/// as using that rate: some snapshots round their CAD values to the dollar.
const RATE_FIT: Decimal = Decimal::from_parts(5, 0, 0, false, 1);

/// Settles the USD to CAD rate of a snapshot and reports rows whose CAD
/// value doesn't follow from their Amount.
///
/// The "Conversion Rate" cell can be refreshed after the rows were filled
/// in, so the rows may use another rate. The rate implied by the USD row
/// with the largest Amount, to 6 decimal places, replaces the cell's rate
/// when more than half of the USD rows fit it within [`RATE_FIT`]. Rows that
/// fit neither are kept as their Amount says, with a warning, as are CAD
/// rows whose CAD value differs from their Amount.
pub(crate) fn settle_rate(snapshot: &mut Snapshot, warnings: &mut Vec<String>) {
    let usd: Vec<(&SheetRow, Decimal)> = snapshot
        .rows
        .iter()
        .filter(|r| r.currency == Currency::USD)
        .filter(|r| !r.amount.is_zero())
        .filter_map(|r| r.amount_cad.map(|cad| (r, cad)))
        .collect();
    let fits = |rate: Decimal, row: &SheetRow, cad: Decimal| {
        row.amount
            .checked_mul(rate)
            .is_some_and(|v| (v - cad).abs() <= RATE_FIT)
    };
    let implied = usd
        .iter()
        .max_by_key(|(r, _)| r.amount.abs())
        .and_then(|(r, cad)| cad.checked_div(r.amount))
        .map(|rate| rate.round_dp(6));
    if let Some(rate) = implied {
        let fitting = usd.iter().filter(|(r, cad)| fits(rate, r, *cad)).count();
        let header_fits = snapshot
            .usd_cad
            .is_some_and(|h| usd.iter().all(|(r, cad)| fits(h, r, *cad)));
        if fitting * 2 > usd.len() && !header_fits && snapshot.usd_cad != Some(rate) {
            warnings.push(format!(
                "{} ({}): the rows use a USD to CAD rate of {rate}, not the Conversion Rate {}; {rate} was used",
                snapshot.sheet,
                snapshot.date,
                snapshot
                    .usd_cad
                    .map_or("(none)".to_string(), |h| h.to_string())
            ));
            snapshot.usd_cad = Some(rate);
        }
    }
    for row in &snapshot.rows {
        let Some(cad) = row.amount_cad else { continue };
        let expected = if row.currency == Currency::CAD {
            Some(row.amount)
        } else if row.currency == Currency::USD {
            snapshot
                .usd_cad
                .and_then(|rate| row.amount.checked_mul(rate))
        } else {
            None
        };
        if let Some(expected) = expected
            && (expected - cad).abs() > RATE_FIT
        {
            warnings.push(format!(
                    "{} ({}), \"{}\": Amount (CAD) is {cad} but the Amount {} {} converts to {}; NeWT keeps the Amount",
                    snapshot.sheet,
                    snapshot.date,
                    row.name,
                    row.amount,
                    row.currency,
                    expected.round_dp(2)
                ));
        }
    }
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

#[cfg(test)]
mod tests {
    use super::*;
    use rust_decimal::dec;

    fn row(name: &str, currency: Currency, amount: Decimal, cad: Decimal) -> SheetRow {
        SheetRow {
            name: name.into(),
            row_type: RowType::Cash,
            sub_type: None,
            institution: None,
            amount,
            amount_cad: Some(cad),
            currency,
            balance: Decimal::ZERO,
            ownership: Decimal::ONE,
        }
    }

    fn snapshot(rate: Decimal, rows: Vec<SheetRow>) -> Snapshot {
        Snapshot {
            sheet: "2026".into(),
            date: NaiveDate::from_ymd_opt(2026, 1, 1).unwrap(),
            usd_cad: Some(rate),
            rows,
        }
    }

    #[test]
    fn the_rows_rate_replaces_a_refreshed_conversion_rate() {
        let mut s = snapshot(
            dec!(1.4),
            vec![
                row("A", Currency::USD, dec!(1000), dec!(1350)),
                row("B", Currency::USD, dec!(100), dec!(135)),
            ],
        );
        let mut warnings = Vec::new();
        settle_rate(&mut s, &mut warnings);
        assert_eq!(s.usd_cad, Some(dec!(1.35)));
        assert_eq!(warnings.len(), 1, "{warnings:?}");
    }

    #[test]
    fn a_conversion_rate_the_rows_follow_is_kept_without_a_warning() {
        // Rounded to the dollar, but within half a dollar of 1.3456.
        let mut s = snapshot(
            dec!(1.3456),
            vec![
                row("A", Currency::USD, dec!(1001), dec!(1347)),
                row("B", Currency::USD, dec!(10), dec!(13)),
                row("C", Currency::CAD, dec!(5), dec!(5)),
            ],
        );
        let mut warnings = Vec::new();
        settle_rate(&mut s, &mut warnings);
        assert_eq!(s.usd_cad, Some(dec!(1.3456)));
        assert!(warnings.is_empty(), "{warnings:?}");
    }

    #[test]
    fn a_row_whose_cad_value_doesnt_follow_is_reported() {
        let mut s = snapshot(
            dec!(1.3),
            vec![
                row("A", Currency::USD, dec!(1000), dec!(1300)),
                row("B", Currency::USD, dec!(500), dec!(650)),
                row("Odd", Currency::USD, dec!(100), dec!(7)),
                row("Cad", Currency::CAD, dec!(500), dec!(510)),
            ],
        );
        let mut warnings = Vec::new();
        settle_rate(&mut s, &mut warnings);
        assert_eq!(s.usd_cad, Some(dec!(1.3)));
        assert_eq!(warnings.len(), 2, "{warnings:?}");
        assert!(warnings[0].contains("\"Odd\"") && warnings[1].contains("\"Cad\""));
    }
}

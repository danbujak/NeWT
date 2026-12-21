//! Importing the spreadsheet's history (spec 006).
//!
//! 1. [`read_workbook`] reads the snapshots and the History tab.
//! 2. [`propose_map`] drafts the map of spreadsheet names to accounts, which
//!    the person importing checks and edits.
//! 3. [`import_workbook`] writes accounts, check-ins, entries, FX rates and
//!    annotations in one transaction.
//! 4. [`compare_with_history`] checks NeWT's totals against the History tab.

mod apply;
mod map;
mod workbook;

pub use apply::{ImportReport, import_is_blocked, import_workbook};
pub use map::{AcceptedDifference, Correction, DatedNote, ImportMap, MappedAccount, propose_map};
pub use workbook::{HistoryLine, RowType, SheetRow, Snapshot, Workbook, read_workbook};

use chrono::NaiveDate;
use rust_decimal::Decimal;

use crate::calc::Ledger;
use crate::error::Result;
use crate::money::Currency;

/// How far apart a History row's date and a snapshot's date may be and still
/// be matched: the History tab rounds snapshot dates to the month.
pub const HISTORY_MATCH_DAYS: i64 = 45;

/// The most NeWT's total may differ from the History tab's and still match:
/// the spreadsheet adds floating-point numbers, so its totals can be off in
/// the last decimal places.
pub const HISTORY_TOLERANCE: Decimal = Decimal::from_parts(1, 0, 0, false, 2);

/// One History row next to NeWT's net worth for the matching check-in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Comparison {
    pub history_date: NaiveDate,
    pub history_net_worth: Decimal,
    /// The check-in date matched to it, if one is close enough.
    pub checkin_date: Option<NaiveDate>,
    /// NeWT's net worth in CAD on `checkin_date`.
    pub newt_net_worth: Option<Decimal>,
}

impl Comparison {
    /// NeWT minus the History tab, when matched.
    pub fn difference(&self) -> Option<Decimal> {
        self.newt_net_worth.map(|n| n - self.history_net_worth)
    }

    /// Matched, and within [`HISTORY_TOLERANCE`].
    pub fn matches(&self) -> bool {
        self.difference()
            .is_some_and(|d| d.abs() <= HISTORY_TOLERANCE)
    }
}

/// Matches each History row to the nearest check-in date within
/// [`HISTORY_MATCH_DAYS`] (each check-in used at most once, earliest rows
/// first) and puts NeWT's CAD net worth beside it.
pub fn compare_with_history(ledger: &Ledger, history: &[HistoryLine]) -> Result<Vec<Comparison>> {
    let matched = match_history(ledger.checkin_dates(), history);
    let mut out = Vec::with_capacity(history.len());
    for (line, checkin_date) in history.iter().zip(matched) {
        let newt_net_worth = match checkin_date {
            Some(date) => Some(ledger.net_worth(date, Currency::CAD)?.net_worth.amount),
            None => None,
        };
        out.push(Comparison {
            history_date: line.date,
            history_net_worth: line.net_worth,
            checkin_date,
            newt_net_worth,
        });
    }
    Ok(out)
}

/// For each History row, the nearest of `dates` within
/// [`HISTORY_MATCH_DAYS`], each date used at most once, earliest rows first.
pub(crate) fn match_history(
    dates: &[NaiveDate],
    history: &[HistoryLine],
) -> Vec<Option<NaiveDate>> {
    let mut dates = dates.to_vec();
    history
        .iter()
        .map(|line| {
            dates
                .iter()
                .enumerate()
                .map(|(i, d)| (i, (*d - line.date).num_days().abs()))
                .filter(|(_, gap)| *gap <= HISTORY_MATCH_DAYS)
                .min_by_key(|(_, gap)| *gap)
                .map(|(i, _)| dates.remove(i))
        })
        .collect()
}

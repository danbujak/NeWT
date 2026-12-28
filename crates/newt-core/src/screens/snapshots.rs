//! The Snapshots list screen (spec 014): every snapshot with its net worth and
//! change, edited in place or deleted. Recording a snapshot is in
//! [`snapshot`](super::snapshot) (spec 010).

use std::collections::{BTreeSet, HashMap};

use chrono::{Datelike, Days, NaiveDate};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};

use super::dashboard::rollups_of;
use super::dashboard_charts::percent_text;
use super::update_all::parse_screen_date;
use super::*;
use crate::calc::{Ledger, RollupKey, Valuation};
use crate::db::Db;
use crate::error::Error;
use crate::ids::{AccountTypeId, CheckinId};
use crate::model::Category;
use crate::store::Queries;

/// The Snapshots screen.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct SnapshotsScreen {
    pub display_currency: String,
    pub today: String,
    /// The columns of each row's `category_changes`: each asset type with a
    /// value at some snapshot, in list order, then all liabilities together.
    pub categories: Vec<String>,
    /// Newest first.
    pub rows: Vec<SnapshotRow>,
    /// Pairs missing for any row, each once.
    pub missing_rates: Vec<String>,
}

/// One snapshot.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct SnapshotRow {
    pub id: String,
    pub date: String,
    pub notes: Option<String>,
    /// `None` when an FX rate is missing on that date.
    pub net_worth: Option<Amount>,
    /// Net worth minus the next older row's; `None` for the oldest row or when
    /// either net worth is missing.
    pub change: Option<Amount>,
    /// What each of `SnapshotsScreen::categories` added to `change`. Empty
    /// when there is no `change`.
    pub category_changes: Vec<Amount>,
    /// Live entries whose `checkin_id` is this snapshot.
    pub linked_balances: u32,
    /// `linked_balances > 0`: the date can't change.
    pub date_locked: bool,
    /// The snapshot that closes its year, highlighted to compare year with year.
    pub year_end: bool,
    pub growth: SnapshotGrowth,
    /// The History notes on this date.
    pub history_notes: Vec<String>,
}

/// A snapshot's growth figures (spec 005). Each is `None` when there isn't
/// enough history for it or a rate it needs is missing.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct SnapshotGrowth {
    /// Change since the first snapshot, per 30 days.
    pub avg_monthly: Option<Amount>,
    /// Net worth now minus a year earlier.
    pub yoy_change: Option<Amount>,
    /// Year-over-year change as a share of net worth a year earlier.
    pub yoy: Option<Percent>,
    /// Change over two years, per 30 days.
    pub avg_monthly_2y: Option<Amount>,
    /// Change since the snapshot before, per 30 days.
    pub current_monthly: Option<Amount>,
}

/// A percentage, worded for display.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct Percent {
    /// The number to one decimal, for the chart: `"12.5"`.
    pub value: String,
    /// As shown: `"+12.5%"`.
    pub text: String,
}

/// The edit form's fields, as typed.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct SnapshotInput {
    pub id: String,
    pub date: String,
    /// Empty for none.
    pub notes: String,
}

/// A snapshot's net worth and its totals by account type.
type Totals = (Money, Vec<(RollupKey, Money)>);

/// The one column every kind of debt is counted in.
const DEBT_COLUMN: &str = "Loans & cards";

/// Every live snapshot, newest first.
pub fn snapshots_screen(
    db: &Db,
    today: NaiveDate,
    display_currency: &str,
) -> ScreenResult<SnapshotsScreen> {
    let display = parse_currency("display_currency", display_currency)?;
    let ledger = Ledger::load(db)?;
    let mut missing: BTreeSet<(Currency, Currency)> = BTreeSet::new();
    let checkins = db.checkins()?;
    let history_notes = history_notes(db)?;
    let mut valued: Vec<Option<(NaiveDate, Valuation)>> = Vec::new();
    for checkin in &checkins {
        match ledger.net_worth(checkin.date, display) {
            Ok(v) => valued.push(Some((checkin.date, v))),
            Err(Error::MissingFxRates { pairs, .. }) => {
                missing.extend(pairs);
                valued.push(None);
            }
            Err(other) => return Err(other.into()),
        }
    }
    // By type, counted as What it's made of counts them: cash in a brokerage
    // account is Cash.
    let points: Vec<(NaiveDate, Valuation)> = valued.iter().flatten().cloned().collect();
    let mut rollups = rollups_of(&ledger, &points).into_iter();
    let totals: Vec<Option<Totals>> = valued
        .iter()
        .map(|v| {
            let (_, v) = v.as_ref()?;
            Some((v.net_worth, rollups.next()?))
        })
        .collect();

    let mut types = db.account_types()?;
    types.sort_by(|a, b| (a.sort_order, &a.name).cmp(&(b.sort_order, &b.name)));
    let has_value = |ids: &[AccountTypeId]| {
        totals
            .iter()
            .flatten()
            .any(|(_, rollup)| !total_of(rollup, ids).is_zero())
    };
    let mut categories: Vec<String> = Vec::new();
    let mut columns: Vec<Vec<AccountTypeId>> = Vec::new();
    for t in types.iter().filter(|t| t.category == Category::Asset) {
        if has_value(&[t.id]) {
            categories.push(t.name.clone());
            columns.push(vec![t.id]);
        }
    }
    let debts: Vec<AccountTypeId> = types
        .iter()
        .filter(|t| t.category == Category::Liability)
        .map(|t| t.id)
        .collect();
    if has_value(&debts) {
        categories.push(DEBT_COLUMN.to_string());
        columns.push(debts);
    }

    let checkins_dates: Vec<NaiveDate> = checkins.iter().map(|c| c.date).collect();
    let worth_on: HashMap<NaiveDate, Money> = valued
        .iter()
        .flatten()
        .map(|(date, v)| (*date, v.net_worth))
        .collect();
    let mut rows: Vec<SnapshotRow> = Vec::new();
    let mut previous: Option<&Totals> = None;
    for (checkin, now) in checkins.into_iter().zip(&totals) {
        let linked = db.entries_for_checkin(checkin.id)?.len() as u32;
        let now = now.as_ref();
        let (change, category_changes) = match (now, previous) {
            (Some((worth, rollup)), Some((worth_before, rollup_before))) => (
                Some(signed_amount(*worth - *worth_before)),
                columns
                    .iter()
                    .map(|ids| {
                        let amount = total_of(rollup, ids) - total_of(rollup_before, ids);
                        signed_amount(Money::new(amount, display))
                    })
                    .collect(),
            ),
            _ => (None, Vec::new()),
        };
        previous = now;
        let dates = ledger.checkin_dates();
        let date_before = dates
            .partition_point(|d| *d < checkin.date)
            .checked_sub(1)
            .map(|at| dates[at]);
        let growth = ledger.growth_from(checkin.date, date_before, |d| worth_on.get(&d).copied());
        rows.push(SnapshotRow {
            id: checkin.id.to_string(),
            date: checkin.date.to_string(),
            notes: checkin.notes,
            net_worth: now.map(|(worth, _)| Amount::new(*worth)),
            change,
            category_changes,
            linked_balances: linked,
            date_locked: linked > 0,
            year_end: false,
            growth: SnapshotGrowth {
                avg_monthly: growth.avg_monthly_since_start.map(signed_amount),
                yoy_change: growth.yoy_change.map(signed_amount),
                yoy: growth.yoy_percent.map(|fraction| {
                    let (value, text) = percent_text(fraction);
                    Percent { value, text }
                }),
                avg_monthly_2y: growth.avg_monthly_2y.map(signed_amount),
                current_monthly: growth.current_monthly.map(signed_amount),
            },
            history_notes: history_notes
                .get(&checkin.date)
                .cloned()
                .unwrap_or_default(),
        });
    }
    for at in year_ends(&checkins_dates, today) {
        rows[at].year_end = true;
    }
    rows.reverse();
    Ok(SnapshotsScreen {
        display_currency: display.to_string(),
        today: today.to_string(),
        categories,
        rows,
        missing_rates: pair_texts(&missing.into_iter().collect::<Vec<_>>()),
    })
}

/// A year-end check-in is often recorded in the first days of January.
const JANUARY_GRACE_DAYS: u64 = 7;

/// Which of `dates` (oldest first) close a year: the last one dated in each
/// year, where the first week of January counts as the year before. The year
/// still running has one only once it has a snapshot in December.
fn year_ends(dates: &[NaiveDate], today: NaiveDate) -> Vec<usize> {
    let year_of = |date: NaiveDate| {
        date.checked_sub_days(Days::new(JANUARY_GRACE_DAYS))
            .unwrap_or(date)
            .year()
    };
    dates
        .iter()
        .enumerate()
        .filter(|&(at, &date)| {
            let year = year_of(date);
            let last = dates.get(at + 1).is_none_or(|&next| year_of(next) != year);
            last && (year < today.year() || date.month() == 12)
        })
        .map(|(at, _)| at)
        .collect()
}

/// What the types in `ids` add to net worth (negative for debts).
fn total_of(rollup: &[(RollupKey, Money)], ids: &[AccountTypeId]) -> Decimal {
    rollup
        .iter()
        .filter(|(key, _)| matches!(key, RollupKey::AccountType(id) if ids.contains(id)))
        .map(|(_, m)| m.amount)
        .sum()
}

fn load(db: &Db, id: &str) -> ScreenResult<crate::model::Checkin> {
    let id: CheckinId = id
        .trim()
        .parse()
        .map_err(|_| ScreenError::general("this snapshot no longer exists"))?;
    db.checkin(id).map_err(|e| match e {
        Error::NotFound { .. } => ScreenError::general("this snapshot no longer exists"),
        other => other.into(),
    })
}

/// Changes a snapshot's notes, and its date when no balances are linked to it.
pub fn update_snapshot(
    db: &mut Db,
    input: &SnapshotInput,
    today: NaiveDate,
    display_currency: &str,
) -> ScreenResult<SnapshotsScreen> {
    let mut checkin = load(db, &input.id)?;
    if input.date.trim().is_empty() {
        return Err(ScreenError::field("date", "enter a date"));
    }
    let date = match NaiveDate::parse_from_str(input.date.trim(), "%Y-%m-%d") {
        Ok(d) if d == checkin.date => d,
        _ => parse_screen_date(&input.date, today)?,
    };
    if date != checkin.date {
        if !db.entries_for_checkin(checkin.id)?.is_empty() {
            return Err(ScreenError::field(
                "date",
                "This snapshot came with balances from the import, so its date can't change. \
                 Delete it and record a new one instead.",
            ));
        }
        if db
            .checkins()?
            .iter()
            .any(|c| c.id != checkin.id && c.date == date)
        {
            return Err(ScreenError::field(
                "date",
                format!("A snapshot is already recorded on {date}"),
            ));
        }
        checkin.date = date;
    }
    let notes = input.notes.trim();
    checkin.notes = (!notes.is_empty()).then(|| notes.to_string());
    db.write(|w| w.update_checkin(&checkin))?;
    snapshots_screen(db, today, display_currency)
}

/// Deletes a snapshot. Balances linked to it are kept and unlinked first.
pub fn delete_snapshot(
    db: &mut Db,
    id: &str,
    today: NaiveDate,
    display_currency: &str,
) -> ScreenResult<SnapshotsScreen> {
    let checkin = load(db, id)?;
    db.write(|w| {
        for mut entry in w.entries_for_checkin(checkin.id)? {
            entry.checkin_id = None;
            w.save_entry(&entry)?;
        }
        w.delete_checkin(checkin.id)
    })?;
    snapshots_screen(db, today, display_currency)
}

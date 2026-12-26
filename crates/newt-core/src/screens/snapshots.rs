//! The Snapshots list screen (spec 014): every snapshot with its net worth and
//! change, edited in place or deleted. Recording a snapshot is in
//! [`snapshot`](super::snapshot) (spec 010).

use std::collections::BTreeSet;

use chrono::NaiveDate;
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};

use super::dashboard::rollups_of;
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
        rows.push(SnapshotRow {
            id: checkin.id.to_string(),
            date: checkin.date.to_string(),
            notes: checkin.notes,
            net_worth: now.map(|(worth, _)| Amount::new(*worth)),
            change,
            category_changes,
            linked_balances: linked,
            date_locked: linked > 0,
        });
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

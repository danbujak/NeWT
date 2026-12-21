//! The Snapshots list screen (spec 014): every snapshot with its net worth and
//! change, edited in place or deleted. Recording a snapshot is in
//! [`snapshot`](super::snapshot) (spec 010).

use std::collections::BTreeSet;

use chrono::NaiveDate;
use serde::{Deserialize, Serialize};

use super::update_all::parse_screen_date;
use super::*;
use crate::calc::Ledger;
use crate::db::Db;
use crate::error::Error;
use crate::ids::CheckinId;
use crate::store::Queries;

/// The Snapshots screen.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct SnapshotsScreen {
    pub display_currency: String,
    pub today: String,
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

/// Every live snapshot, newest first.
pub fn snapshots_screen(
    db: &Db,
    today: NaiveDate,
    display_currency: &str,
) -> ScreenResult<SnapshotsScreen> {
    let display = parse_currency("display_currency", display_currency)?;
    let ledger = Ledger::load(db)?;
    let mut missing: BTreeSet<(Currency, Currency)> = BTreeSet::new();
    let mut rows: Vec<SnapshotRow> = Vec::new();
    let mut previous: Option<Money> = None;
    for checkin in db.checkins()? {
        let linked = db.entries_for_checkin(checkin.id)?.len() as u32;
        let worth = match ledger.net_worth(checkin.date, display) {
            Ok(v) => Some(v.net_worth),
            Err(Error::MissingFxRates { pairs, .. }) => {
                missing.extend(pairs);
                None
            }
            Err(other) => return Err(other.into()),
        };
        let change = match (worth, previous) {
            (Some(now), Some(before)) => Some(signed_amount(now - before)),
            _ => None,
        };
        previous = worth;
        rows.push(SnapshotRow {
            id: checkin.id.to_string(),
            date: checkin.date.to_string(),
            notes: checkin.notes,
            net_worth: worth.map(Amount::new),
            change,
            linked_balances: linked,
            date_locked: linked > 0,
        });
    }
    rows.reverse();
    Ok(SnapshotsScreen {
        display_currency: display.to_string(),
        today: today.to_string(),
        rows,
        missing_rates: pair_texts(&missing.into_iter().collect::<Vec<_>>()),
    })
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

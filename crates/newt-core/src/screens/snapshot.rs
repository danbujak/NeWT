//! Record snapshot (spec 010): a check-in is only a date. Net worth at a
//! snapshot is worked out from each account's latest entry on or before it,
//! so nothing is copied into it.

use chrono::NaiveDate;
use serde::Serialize;

use super::update_all::{Context, RateBox, parse_screen_date, typed_rate};
use super::*;
use crate::calc::Ledger;
use crate::db::Db;
use crate::error::Error;
use crate::ids::CheckinId;
use crate::model::{Checkin, FxRate, FxSource};
use crate::store::Queries;

/// An account that hasn't been updated since the last snapshot.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct StaleAccount {
    pub id: String,
    pub name: String,
    /// Last 4 digits of the account number.
    pub number_hint: Option<String>,
    pub institution: Option<String>,
    /// The date of its latest entry on or before the snapshot date.
    pub last_on: Option<String>,
}

/// What recording a snapshot on a date would do.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct SnapshotCheck {
    pub date: String,
    /// A snapshot is already recorded on this date.
    pub existing: bool,
    /// In screen order.
    pub stale: Vec<StaleAccount>,
    /// `None` when an FX rate is missing.
    pub net_worth: Option<Amount>,
    pub missing_rates: Vec<String>,
    /// The latest snapshot dated before `date`.
    pub last_snapshot: Option<String>,
    pub change: Option<Amount>,
}

/// What recording did.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct SnapshotRecorded {
    pub checkin_id: String,
    pub date: String,
    /// False when a snapshot was already there and nothing was written.
    pub created: bool,
    pub net_worth: Option<Amount>,
}

/// A snapshot's date is always given: unlike the Update all screen, an empty
/// date doesn't mean today.
fn require_date(date: &str) -> ScreenResult<()> {
    if date.trim().is_empty() {
        return Err(ScreenError::field("date", "enter a date"));
    }
    Ok(())
}

/// Which accounts are stale on `date`, and the net worth it would record.
pub fn snapshot_check(
    db: &Db,
    date: &str,
    today: NaiveDate,
    display_currency: &str,
) -> ScreenResult<SnapshotCheck> {
    require_date(date)?;
    let context = Context::load(db, date, today, display_currency)?;
    let valuation = context.valuation()?;
    let stale = context
        .accounts
        .iter()
        .filter(|a| context.stale(a))
        .map(|a| StaleAccount {
            id: a.account.id.to_string(),
            name: a.account.name.clone(),
            number_hint: a.account.number_hint.clone(),
            institution: a.account.institution.clone(),
            last_on: a.latest.as_ref().map(|e| e.date.to_string()),
        })
        .collect();
    Ok(SnapshotCheck {
        date: context.date.to_string(),
        existing: context.ledger.checkin_dates().contains(&context.date),
        stale,
        net_worth: valuation.net_worth,
        missing_rates: valuation.missing_rates,
        last_snapshot: context.last_snapshot.map(|d| d.to_string()),
        change: valuation.change,
    })
}

/// Records a snapshot on `date`. A snapshot already there is returned
/// untouched. A missing USD to CAD rate can be filled by `rate` when it was
/// typed for this date; it is saved as `manual`.
pub fn record_snapshot(
    db: &mut Db,
    date: &str,
    rate: &RateBox,
    today: NaiveDate,
    display_currency: &str,
) -> ScreenResult<SnapshotRecorded> {
    require_date(date)?;
    let day = parse_screen_date(date, today)?;
    let display = parse_currency("display_currency", display_currency)?;
    let ledger = Ledger::load(db)?;

    if let Some(existing) = db.checkins()?.into_iter().find(|c| c.date == day) {
        return Ok(SnapshotRecorded {
            checkin_id: existing.id.to_string(),
            date: day.to_string(),
            created: false,
            net_worth: net_worth_or_none(&ledger, day, display)?,
        });
    }

    let mut save_rate = None;
    match ledger.net_worth(day, display) {
        Ok(_) => {}
        Err(Error::MissingFxRates { pairs, .. }) => {
            let only_usd_cad = pairs.iter().all(|(a, b)| {
                (*a, *b) == (Currency::USD, Currency::CAD)
                    || (*a, *b) == (Currency::CAD, Currency::USD)
            });
            let typed = typed_rate(rate, day).filter(|_| only_usd_cad);
            let filled = typed.is_some_and(|r| {
                let fx = FxRate::new(day, Currency::USD, Currency::CAD, r, FxSource::Manual);
                ledger
                    .clone()
                    .with_unsaved(Vec::new(), &[fx])
                    .net_worth(day, display)
                    .is_ok()
            });
            if filled {
                save_rate = typed;
            } else {
                let names = pair_texts(&pairs).join(", ");
                return Err(ScreenError::general(format!(
                    "no {names} rate on or before {day}: fetch or type it first"
                )));
            }
        }
        Err(other) => return Err(other.into()),
    }

    let checkin_id = db.write(|w| {
        if let Some(rate) = save_rate {
            w.save_fx_rate(&FxRate::new(
                day,
                Currency::USD,
                Currency::CAD,
                rate,
                FxSource::Manual,
            ))?;
        }
        w.create_checkin(&Checkin::new(day))
    })?;
    let ledger = Ledger::load(db)?;
    Ok(SnapshotRecorded {
        checkin_id: checkin_id.to_string(),
        date: day.to_string(),
        created: true,
        net_worth: net_worth_or_none(&ledger, day, display)?,
    })
}

fn net_worth_or_none(
    ledger: &Ledger,
    date: NaiveDate,
    display: Currency,
) -> ScreenResult<Option<Amount>> {
    match ledger.net_worth(date, display) {
        Ok(v) => Ok(Some(Amount::new(v.net_worth))),
        Err(Error::MissingFxRates { .. }) => Ok(None),
        Err(other) => Err(other.into()),
    }
}

/// Deletes a snapshot just recorded.
pub fn undo_snapshot(db: &mut Db, checkin_id: &str) -> ScreenResult<()> {
    let id: CheckinId = parse_id("checkin_id", checkin_id)?;
    db.write(|w| w.delete_checkin(id))?;
    Ok(())
}

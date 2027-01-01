//! Record snapshot (spec 010): a check-in is only a date. Net worth at a
//! snapshot is worked out from each account's latest entry on or before it,
//! so nothing is copied into it.

use chrono::NaiveDate;
use serde::Serialize;

use super::update_all::{
    Context, RateBox, parse_screen_date, row_write_error, typed_rate, unchanged_copy,
};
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
    /// It has a latest entry, so Balance unchanged can save it.
    pub has_balance: bool,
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
    /// Stale accounts with a balance that aren't in `skip`.
    pub unchanged_count: u32,
}

/// What Mark the rest unchanged did.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct MarkedUnchanged {
    /// The entries it saved.
    pub entry_ids: Vec<String>,
    /// Their accounts, in screen order.
    pub account_ids: Vec<String>,
    pub check: SnapshotCheck,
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
/// Accounts in `skip` aren't counted in `unchanged_count` (they stay listed).
pub fn snapshot_check(
    db: &Db,
    date: &str,
    skip: &[String],
    today: NaiveDate,
    display_currency: &str,
) -> ScreenResult<SnapshotCheck> {
    require_date(date)?;
    let context = Context::load(db, date, today, display_currency)?;
    check(&context, skip)
}

fn check(context: &Context, skip: &[String]) -> ScreenResult<SnapshotCheck> {
    let valuation = context.valuation()?;
    let stale: Vec<StaleAccount> = context
        .accounts
        .iter()
        .filter(|a| context.stale(a))
        .map(|a| StaleAccount {
            id: a.account.id.to_string(),
            name: a.account.name.clone(),
            number_hint: a.account.number_hint.clone(),
            institution: a.account.institution.clone(),
            last_on: a.latest.as_ref().map(|e| e.date.to_string()),
            has_balance: a.latest.is_some(),
        })
        .collect();
    let unchanged_count = stale
        .iter()
        .filter(|a| a.has_balance && !skip.contains(&a.id))
        .count() as u32;
    Ok(SnapshotCheck {
        date: context.date.to_string(),
        existing: context.ledger.checkin_dates().contains(&context.date),
        stale,
        net_worth: valuation.net_worth,
        missing_rates: valuation.missing_rates,
        last_snapshot: context.last_snapshot.map(|d| d.to_string()),
        change: valuation.change,
        unchanged_count,
    })
}

/// Marks every stale account with a balance (except those in `skip`) as
/// Balance unchanged on `date`, in one write.
pub fn mark_unchanged(
    db: &mut Db,
    date: &str,
    skip: &[String],
    today: NaiveDate,
    display_currency: &str,
) -> ScreenResult<MarkedUnchanged> {
    require_date(date)?;
    let context = Context::load(db, date, today, display_currency)?;
    let mut account_ids = Vec::new();
    let mut entries = Vec::new();
    for a in context.accounts.iter().filter(|a| context.stale(a)) {
        let id = a.account.id.to_string();
        if skip.contains(&id) {
            continue;
        }
        if let Some(entry) = unchanged_copy(a, context.date) {
            account_ids.push(id);
            entries.push(entry);
        }
    }
    if entries.is_empty() {
        return Err(ScreenError::general("no accounts to mark unchanged"));
    }
    let ids = db
        .write(|w| {
            entries
                .iter()
                .map(|e| w.save_entry(e))
                .collect::<Result<Vec<_>, _>>()
        })
        .map_err(row_write_error)?;
    let context = Context::load(db, date, today, display_currency)?;
    Ok(MarkedUnchanged {
        entry_ids: ids.iter().map(|i| i.to_string()).collect(),
        account_ids,
        check: check(&context, skip)?,
    })
}

/// Deletes the entries `mark_unchanged` saved that are still there, in one
/// write.
pub fn undo_mark_unchanged(
    db: &mut Db,
    date: &str,
    entry_ids: &[String],
    skip: &[String],
    today: NaiveDate,
    display_currency: &str,
) -> ScreenResult<SnapshotCheck> {
    require_date(date)?;
    let mut live = Vec::new();
    for raw in entry_ids {
        let id = super::accounts::entry_id(raw)?;
        match db.entry(id) {
            Ok(entry) => {
                // Leave an entry alone once it no longer matches the balance
                // it copied: a balance saved over it since is the owner's.
                let earlier = db
                    .entries_for_account(entry.account_id)?
                    .into_iter()
                    .filter(|e| e.date < entry.date)
                    .max_by_key(|e| e.date);
                // What each security holds, units and cost included.
                let holdings = |e: &crate::model::Entry| {
                    let mut list: Vec<_> = e
                        .holdings
                        .iter()
                        .map(|h| (h.security_id, h.value, h.quantity, h.cost))
                        .collect();
                    list.sort();
                    list
                };
                let same = |a: &crate::model::Entry, b: &crate::model::Entry| {
                    a.ownership == b.ownership
                        && a.book_value == b.book_value
                        && a.notes == b.notes
                        && a.parts.len() == b.parts.len()
                        && a.parts
                            .iter()
                            .zip(&b.parts)
                            .all(|(p, q)| p.kind == q.kind && p.value == q.value)
                        && holdings(a) == holdings(b)
                };
                if earlier.is_some_and(|e| !same(&entry, &e)) {
                    continue;
                }
                live.push(id);
            }
            Err(Error::NotFound { .. }) => {}
            Err(other) => return Err(other.into()),
        }
    }
    db.write(|w| {
        for id in &live {
            w.delete_entry(*id)?;
        }
        Ok(())
    })?;
    snapshot_check(db, date, skip, today, display_currency)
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

    // Always checked in CAD, so the currency on view never decides whether a
    // snapshot can be recorded (spec 032).
    let mut save_rate = None;
    match ledger.net_worth(day, Currency::CAD) {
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
                    .net_worth(day, Currency::CAD)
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

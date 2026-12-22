//! What Update, Record snapshot and the rate box share (specs 010 and 026).
//!
//! The Accounts list saves one balance at a time ([`super::save_inline_balance`]),
//! or carries the latest balance forward ([`save_unchanged_row`]); a save can be
//! put back ([`undo_update_row`]). Nothing is kept between calls. Everything
//! shown (net worth, which accounts are stale) is worked out here, so the UI
//! does no arithmetic.

use std::collections::{BTreeSet, HashMap};

use chrono::NaiveDate;
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};

use super::entries::EntryInput;
use super::*;
use crate::calc::Ledger;
use crate::db::Db;
use crate::error::Error;
use crate::fx::{self, RateSource};
use crate::ids::HoldingId;
use crate::model::Holding;
use crate::model::{Account, AccountType, Entry, EntryPart, FxSource};
use crate::store::Queries;

/// The "1 USD in CAD" box as the screen holds it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct RateBox {
    /// 1 USD in CAD, as typed or fetched; empty for none.
    pub rate: String,
    /// True once the owner typed over it.
    pub typed: bool,
    /// Where a rate that wasn't typed came from (`bank_of_canada`, `manual`
    /// or `import`); empty for none.
    pub source: String,
    /// The date of that stored rate.
    pub rate_date: String,
    /// The screen date the rate is for, whether fetched or typed.
    pub for_date: String,
}

/// What it takes to put a saved row back.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct RowUndo {
    pub entry_id: String,
    /// The same-day entry as it was before the save; `None` when the save
    /// created the entry.
    pub previous: Option<EntryInput>,
}

/// The rate box, as the core keeps it, with what to show beside it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct RateView {
    pub rate: RateBox,
    /// "Typed by you", or the rate's source and date: "Bank of Canada, 2026-12-18".
    pub tag: Option<String>,
    /// The rate wasn't typed and the box has none for this date: fetch it.
    pub needs_fetch: bool,
    pub error: Option<ScreenError>,
}

/// A rate fetched for the screen, waiting to be stored. Stays in Rust: the
/// app fetches on a background thread, then applies it under the database
/// lock.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FetchedRate {
    pub asked_for: NaiveDate,
    pub published: NaiveDate,
    pub rate: Decimal,
}

// ---------------------------------------------------------------------------
// The accounts a screen date covers.

/// An open account with what its row needs.
pub(super) struct RowAccount {
    pub(super) account: Account,
    pub(super) account_type: AccountType,
    /// The latest entry on or before the screen date.
    pub(super) latest: Option<Entry>,
}

/// Every account open on `date`, in screen order: type list order, then
/// institution (A to Z, none last), then sort order, then name.
fn row_accounts(db: &Db, ledger: &Ledger, date: NaiveDate) -> ScreenResult<Vec<RowAccount>> {
    let types: HashMap<_, _> = db.account_types()?.into_iter().map(|t| (t.id, t)).collect();
    let mut list = Vec::new();
    for account in db.accounts()? {
        if account.closed_on.is_some_and(|c| c <= date) {
            continue;
        }
        let account_type = types
            .get(&account.type_id)
            .cloned()
            .ok_or_else(|| Error::Corrupt(format!("account {} has an unknown type", account.id)))?;
        let latest = ledger.latest_entry(account.id, date).cloned();
        list.push(RowAccount {
            account,
            account_type,
            latest,
        });
    }
    list.sort_by_cached_key(|r| {
        (
            r.account_type.sort_order,
            r.account_type.name.clone(),
            r.account.institution.is_none(),
            r.account
                .institution
                .as_deref()
                .unwrap_or_default()
                .to_lowercase(),
            r.account.sort_order,
            r.account.name.to_lowercase(),
            r.account.id,
        )
    });
    Ok(list)
}

/// The latest snapshot dated before `date`.
pub(super) fn last_snapshot(ledger: &Ledger, date: NaiveDate) -> Option<NaiveDate> {
    ledger
        .checkin_dates()
        .iter()
        .rev()
        .find(|d| **d < date)
        .copied()
}

/// An account is updated when its latest entry (on or before the screen
/// date) is after the last snapshot, or there is no snapshot.
pub(super) fn is_updated(latest: Option<&Entry>, last_snapshot: Option<NaiveDate>) -> bool {
    match (latest, last_snapshot) {
        (None, _) => false,
        (Some(_), None) => true,
        (Some(e), Some(snapshot)) => e.date > snapshot,
    }
}

/// Today's date or earlier, as a date. An empty date means today, so the
/// screen can open without asking the browser what day it is.
pub(super) fn parse_screen_date(date: &str, today: NaiveDate) -> ScreenResult<NaiveDate> {
    if date.trim().is_empty() {
        return Ok(today);
    }
    let date = parse_date("date", date)?;
    if date > today {
        return Err(ScreenError::field("date", "the date can't be after today"));
    }
    Ok(date)
}

/// Everything a call needs about a date.
pub(super) struct Context {
    pub(super) ledger: Ledger,
    pub(super) accounts: Vec<RowAccount>,
    pub(super) display: Currency,
    pub(super) date: NaiveDate,
    pub(super) last_snapshot: Option<NaiveDate>,
}

/// Net worth on a date and its change since the last snapshot.
pub(super) struct Valuation {
    pub(super) net_worth: Option<Amount>,
    pub(super) missing_rates: Vec<String>,
    pub(super) change: Option<Amount>,
}

impl Context {
    pub(super) fn load(
        db: &Db,
        date: &str,
        today: NaiveDate,
        display_currency: &str,
    ) -> ScreenResult<Context> {
        let date = parse_screen_date(date, today)?;
        let display = parse_currency("display_currency", display_currency)?;
        let ledger = Ledger::load(db)?;
        let accounts = row_accounts(db, &ledger, date)?;
        let last_snapshot = last_snapshot(&ledger, date);
        Ok(Context {
            ledger,
            accounts,
            display,
            date,
            last_snapshot,
        })
    }

    pub(super) fn stale(&self, account: &RowAccount) -> bool {
        !is_updated(account.latest.as_ref(), self.last_snapshot)
    }

    pub(super) fn valuation(&self) -> ScreenResult<Valuation> {
        let mut missing: BTreeSet<(Currency, Currency)> = BTreeSet::new();
        let mut net_worth = None;
        let mut change = None;
        match self.ledger.net_worth(self.date, self.display) {
            Ok(v) => net_worth = Some(v.net_worth),
            Err(Error::MissingFxRates { pairs, .. }) => missing.extend(pairs),
            Err(other) => return Err(other.into()),
        }
        if let (Some(now), Some(last)) = (net_worth, self.last_snapshot) {
            change = match self.ledger.net_worth(last, self.display) {
                Ok(v) => Some(signed_amount(now - v.net_worth)),
                Err(Error::MissingFxRates { .. }) => None,
                Err(other) => return Err(other.into()),
            };
        }
        Ok(Valuation {
            net_worth: net_worth.map(Amount::new),
            missing_rates: pair_texts(&missing.into_iter().collect::<Vec<_>>()),
            change,
        })
    }

    pub(super) fn account(&self, account_id: &str) -> ScreenResult<&RowAccount> {
        self.accounts
            .iter()
            .find(|a| a.account.id.to_string() == account_id)
            .ok_or_else(|| {
                ScreenError::general(format!(
                    "this account isn't open on {}: reload the page",
                    self.date
                ))
            })
    }
}

/// Reads the rate box for `date`. A rate whose `for_date` isn't `date` is
/// cleared, typed or not. Returns the box as it stays, the rate if it reads,
/// and an error on `rate` if it doesn't.
fn read_rate(rate: &RateBox, date: NaiveDate) -> (RateBox, Option<Decimal>, Option<ScreenError>) {
    if rate.for_date != date.to_string() {
        return (RateBox::default(), None, None);
    }
    let kept = rate.clone();
    if kept.rate.trim().is_empty() {
        return (kept, None, None);
    }
    match parse_amount("rate", &kept.rate) {
        Ok(r) if r > Decimal::ZERO => (kept, Some(r), None),
        Ok(_) => (
            kept,
            None,
            Some(ScreenError::field("rate", "must be more than 0")),
        ),
        Err(e) => (kept, None, Some(e)),
    }
}

/// The typed rate to save as `manual` for `date`: only when it is typed, for
/// this date and reads. `None` when there is nothing to save.
pub(super) fn typed_rate(rate: &RateBox, date: NaiveDate) -> Option<Decimal> {
    let (kept, value, _) = read_rate(rate, date);
    if kept.typed { value } else { None }
}

/// Maps a failed row write to what the screen shows.
pub(super) fn row_write_error(e: Error) -> ScreenError {
    match e {
        Error::Invalid { field, message }
            if matches!(field, "parts" | "book_value" | "ownership" | "holdings") =>
        {
            ScreenError::field(field, message)
        }
        Error::Invalid { message, .. } => ScreenError::general(message),
        other => other.into(),
    }
}

/// The entry Balance unchanged saves: a copy of the account's latest entry's
/// parts (new part IDs), ownership and book value dated `date`, with no notes
/// and no check-in. `None` when the account has no entry.
pub(super) fn unchanged_copy(account: &RowAccount, date: NaiveDate) -> Option<Entry> {
    let latest = account.latest.as_ref()?;
    // With holdings, the core writes the parts from the copied holdings.
    let parts = if latest.holdings.is_empty() {
        latest
            .parts
            .iter()
            .map(|p| EntryPart::new(p.kind, p.value))
            .collect()
    } else {
        Vec::new()
    };
    let mut entry = Entry::new(&account.account, date, parts);
    entry.holdings = latest
        .holdings
        .iter()
        .map(|h| Holding {
            id: HoldingId::new(),
            ..h.clone()
        })
        .collect();
    entry.ownership = latest.ownership;
    entry.book_value = latest.book_value;
    Some(entry)
}

/// Saves a copy of the account's latest entry dated `today` (Balance
/// unchanged), for a stale account. No check-in, no notes, no rate.
pub fn save_unchanged_row(
    db: &mut Db,
    account_id: &str,
    today: NaiveDate,
    display_currency: &str,
) -> ScreenResult<RowUndo> {
    let context = Context::load(db, "", today, display_currency)?;
    let account = context.account(account_id)?;
    if account.latest.is_none() {
        return Err(ScreenError::general(
            "nothing to carry forward: this account has no balance yet",
        ));
    }
    if !context.stale(account) {
        return Err(ScreenError::general(
            "already updated since the last snapshot",
        ));
    }
    let entry = unchanged_copy(account, context.date).ok_or_else(|| {
        ScreenError::general("nothing to carry forward: this account has no balance yet")
    })?;
    let entry_id = db
        .write(|w| w.save_entry(&entry))
        .map_err(row_write_error)?;
    Ok(RowUndo {
        entry_id: entry_id.to_string(),
        previous: None,
    })
}

/// Puts a row saved in this visit back: deletes the entry the save created, or
/// restores the same-day entry it changed. A saved rate stays.
pub fn undo_update_row(db: &mut Db, undo: &RowUndo) -> ScreenResult<()> {
    match &undo.previous {
        Some(previous) => {
            // A same-day entry that had no holdings before this visit but has
            // some now: delete them and put the parts back in one write.
            let now = db.entry(super::accounts::entry_id(&undo.entry_id)?)?;
            if previous.holdings.is_empty() && !now.holdings.is_empty() {
                let entry = super::entries::build_entry(db, previous)?;
                db.write(|w| {
                    for h in &now.holdings {
                        w.soft_delete_row("entry_holdings", &h.id.to_string())?;
                    }
                    w.save_entry(&entry)
                })
                .map_err(row_write_error)?;
            } else {
                super::entries::save_entry(db, previous)?;
            }
        }
        None => super::entries::delete_entry(db, &undo.entry_id)?,
    }
    Ok(())
}

/// The rate box as the core keeps it for `date`, with its tag.
pub fn rate_view(date: &str, rate: &RateBox) -> ScreenResult<RateView> {
    let date = parse_date("date", date)?;
    let (rate, _, error) = read_rate(rate, date);
    let tag = if rate.rate.trim().is_empty() {
        None
    } else if rate.typed {
        Some("Typed by you".to_string())
    } else {
        FxSource::parse(&rate.source)
            .ok()
            .map(|s| format!("{}, {}", s.label(), rate.rate_date))
    };
    let needs_fetch = !rate.typed && rate.rate.trim().is_empty();
    Ok(RateView {
        rate,
        tag,
        needs_fetch,
        error,
    })
}

/// Asks the Bank of Canada for the USD to CAD rate on `date`. Only the
/// network: nothing is read or written, so the app can run it without holding
/// the database.
pub fn fetch_update_rate(source: &impl RateSource, date: &str) -> ScreenResult<FetchedRate> {
    let asked_for = parse_date("date", date)?;
    let (published, rate) = fx::bank_rate_for(source, asked_for)
        .map_err(|e| ScreenError::field("rate", e.to_string()))?;
    Ok(FetchedRate {
        asked_for,
        published,
        rate,
    })
}

/// Stores a fetched rate with spec 009's rules and returns the box: the rate
/// in force on `date` with its source and date, or `current` unchanged when
/// it is typed. A fetch for another date than `date` is ignored.
pub fn apply_update_rate(
    db: &mut Db,
    date: &str,
    current: &RateBox,
    fetched: &FetchedRate,
) -> ScreenResult<RateView> {
    let day = parse_date("date", date)?;
    if fetched.asked_for != day {
        return rate_view(date, current);
    }
    let stored = fx::store_bank_rate(db, day, fetched.published, fetched.rate)?;
    let view = rate_view(date, current)?;
    if view.rate.typed {
        return Ok(view);
    }
    let in_force = stored.in_force;
    rate_view(
        date,
        &RateBox {
            rate: in_force.rate.normalize().to_string(),
            typed: false,
            source: in_force.source.to_string(),
            rate_date: in_force.date.to_string(),
            for_date: day.to_string(),
        },
    )
}
/// Stores a USD to CAD rate typed by the owner for `date`, as `manual`
/// (spec 026: the Accounts list's missing-rate note). A rate already stored for
/// that date is replaced by spec 009's rules.
pub fn save_manual_rate(db: &mut Db, date: &str, rate: &str) -> ScreenResult<()> {
    let day = parse_date("date", date)?;
    let value = parse_amount("rate", rate)?;
    if value <= Decimal::ZERO {
        return Err(ScreenError::field("rate", "must be more than 0"));
    }
    db.write(|w| {
        w.save_fx_rate(&crate::model::FxRate::new(
            day,
            Currency::USD,
            Currency::CAD,
            value,
            FxSource::Manual,
        ))
    })?;
    Ok(())
}

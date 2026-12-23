//! Restating old balances as USD (spec 034). The spreadsheet's oldest layout
//! had no currency column, so its USD figures were imported as CAD. This
//! keeps each number and changes its currency, in one write, for accounts
//! that are in USD.

use std::collections::BTreeSet;

use chrono::NaiveDate;
use rust_decimal::Decimal;

use crate::calc::Ledger;
use crate::db::{Db, Writer};
use crate::error::{Error, Result};
use crate::model::{Account, Category, Entry, EntryPart, FxRate, FxSource, PartKind};
use crate::money::{Currency, Money};
use crate::store::Queries;

/// Which entries to restate.
#[derive(Clone, Debug)]
pub struct Selection {
    /// The last entry date to restate.
    pub through: NaiveDate,
    /// Only the accounts with these names; every USD asset account when empty.
    /// What is owed is changed only for an account named here, because the
    /// spreadsheet kept balances in CAD.
    pub accounts: Vec<String>,
}

/// A Bank of Canada USD to CAD rate and the day it was published.
pub type PublishedRate = (NaiveDate, Decimal);

/// One figure whose currency changes from CAD to USD.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Restated {
    pub date: NaiveDate,
    pub account: String,
    pub kind: PartKind,
    pub amount: Decimal,
    /// True when the number also became the entry's cost basis.
    pub sets_cost_basis: bool,
}

/// CAD net worth on a date, before and after. `None` when a rate is missing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DateTotal {
    pub date: NaiveDate,
    pub before: Option<Decimal>,
    pub after: Option<Decimal>,
}

/// What a restatement did (or, for a preview, would do).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RestateReport {
    pub figures: Vec<Restated>,
    pub totals: Vec<DateTotal>,
}

/// The entries the selection changes, with their accounts, oldest first.
fn selected(q: &impl Queries, selection: &Selection) -> Result<Vec<(Account, Entry)>> {
    let accounts = q.accounts()?;
    for name in &selection.accounts {
        if !accounts
            .iter()
            .any(|a| a.name == *name && a.currency == Currency::USD)
        {
            return Err(Error::invalid(
                "account",
                format!("no USD account is named \"{name}\""),
            ));
        }
    }
    let mut found = Vec::new();
    for account in accounts {
        let wanted = if selection.accounts.is_empty() {
            q.account_type(account.type_id)?.category == Category::Asset
        } else {
            selection.accounts.contains(&account.name)
        };
        if account.currency != Currency::USD || !wanted {
            continue;
        }
        for entry in q.entries_for_account(account.id)? {
            let in_cad = entry
                .parts
                .iter()
                .any(|p| p.value.currency == Currency::CAD && !p.value.amount.is_zero());
            if entry.date > selection.through || !in_cad {
                continue;
            }
            if !entry.holdings.is_empty() {
                return Err(Error::invalid(
                    "holdings",
                    format!(
                        "\"{}\" has holdings on {}, so it can't be restated",
                        account.name, entry.date
                    ),
                ));
            }
            // The old layout had only CAD, so another currency on the same
            // entry means its CAD figure was meant as CAD.
            if entry
                .parts
                .iter()
                .any(|p| p.value.currency != Currency::CAD && !p.value.amount.is_zero())
            {
                return Err(Error::invalid(
                    "currency",
                    format!(
                        "\"{}\" also holds another currency on {}, so it can't be restated",
                        account.name, entry.date
                    ),
                ));
            }
            found.push((account.clone(), entry));
        }
    }
    found.sort_by(|a, b| (a.1.date, &a.0.name).cmp(&(b.1.date, &b.0.name)));
    Ok(found)
}

/// The dates that need a rate before the selection can be restated.
pub fn dates_to_restate(q: &impl Queries, selection: &Selection) -> Result<BTreeSet<NaiveDate>> {
    Ok(selected(q, selection)?
        .iter()
        .map(|(_, e)| e.date)
        .collect())
}

/// Runs [`restate`] and throws the write away, so nothing is saved.
pub fn preview_restate(
    db: &mut Db,
    selection: &Selection,
    rates: &[PublishedRate],
) -> Result<RestateReport> {
    let mut kept = None;
    let outcome = db.write(|w| {
        kept = Some(restate(w, selection, rates)?);
        Err::<(), _>(Error::invalid("dry_run", "nothing was saved"))
    });
    match (kept, outcome) {
        (Some(report), _) => Ok(report),
        (None, Err(e)) => Err(e),
        (None, Ok(())) => Err(Error::invalid("dry_run", "the restatement did not run")),
    }
}

/// Restates the selected CAD figures as USD and saves `rates` for the days
/// that have none. A rate already stored for a day is kept.
pub fn restate(
    w: &mut Writer<'_>,
    selection: &Selection,
    rates: &[PublishedRate],
) -> Result<RestateReport> {
    let entries = selected(w, selection)?;
    let dates: BTreeSet<NaiveDate> = entries.iter().map(|(_, e)| e.date).collect();
    let mut shown = dates.clone();
    if let Some(&first) = dates.first() {
        shown.extend(
            w.checkins()?
                .into_iter()
                .map(|c| c.date)
                .filter(|&d| d >= first),
        );
    }
    let before = totals(&Ledger::load(&*w)?, &shown)?;

    for &(published, rate) in rates {
        if w.fx_rate_on(published, Currency::USD, Currency::CAD)?
            .is_none()
        {
            w.save_fx_rate(&FxRate::new(
                published,
                Currency::USD,
                Currency::CAD,
                rate,
                FxSource::BankOfCanada,
            ))?;
        }
    }

    let mut report = RestateReport::default();
    for (account, mut entry) in entries {
        let asset = w.account_type(account.type_id)?.category == Category::Asset;
        // The import left the cost basis out when the currencies differed.
        let has_cost_basis = w
            .entries_for_account(account.id)?
            .iter()
            .any(|e| e.book_value.is_some());
        let mut parts = Vec::new();
        for part in &entry.parts {
            if part.value.amount.is_zero() {
                continue;
            }
            let sets_cost_basis = asset
                && has_cost_basis
                && part.kind == PartKind::Other
                && entry.book_value.is_none();
            if sets_cost_basis {
                entry.book_value = Some(part.value.amount);
            }
            report.figures.push(Restated {
                date: entry.date,
                account: account.name.clone(),
                kind: part.kind,
                amount: part.value.amount,
                sets_cost_basis,
            });
            parts.push(EntryPart::new(
                part.kind,
                Money::new(part.value.amount, Currency::USD),
            ));
        }
        entry.parts = parts;
        w.save_entry(&entry)?;
    }

    let after = totals(&Ledger::load(&*w)?, &shown)?;
    report.totals = before
        .into_iter()
        .zip(after)
        .map(|((date, before), (_, after))| DateTotal {
            date,
            before,
            after,
        })
        .filter(|t| t.before != t.after || dates.contains(&t.date))
        .collect();
    Ok(report)
}

/// CAD net worth on each date.
fn totals(
    ledger: &Ledger,
    dates: &BTreeSet<NaiveDate>,
) -> Result<Vec<(NaiveDate, Option<Decimal>)>> {
    dates
        .iter()
        .map(|&date| match ledger.net_worth(date, Currency::CAD) {
            Ok(v) => Ok((date, Some(v.net_worth.amount))),
            Err(Error::MissingFxRates { .. }) => Ok((date, None)),
            Err(e) => Err(e),
        })
        .collect()
}

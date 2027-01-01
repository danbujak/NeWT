//! How much of net worth has not been taxed yet (spec 047): pre-tax accounts,
//! and the gains on taxable holdings that have not been sold.

use std::collections::HashMap;

use rust_decimal::Decimal;
use serde::Serialize;

use super::*;
use crate::calc::{Ledger, Line, Valuation};
use crate::db::Db;
use crate::ids::AccountId;
use crate::model::{Category, Entry, PartKind, SecurityKind, TaxClass};
use crate::store::Queries;

/// The dashboard's Untaxed card.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct Untaxed {
    pub total: Amount,
    /// Net worth, when it is above zero.
    pub net_worth: Option<Amount>,
    /// `total` as a part of `net_worth`, such as "42%".
    pub share: Option<String>,
    pub pre_tax: Amount,
    /// Value less cost in taxable accounts; losses lower it.
    pub gains: Amount,
    /// The accounts that add to `total`, largest first.
    pub rows: Vec<UntaxedRow>,
    /// Accounts holding something whose cost isn't known.
    pub unknown: Vec<UntaxedRow>,
    /// "Cost missing for 2 accounts.", or empty.
    pub note: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct UntaxedRow {
    pub account_id: String,
    pub account_name: String,
    /// `pre_tax`, `gains` or `unknown`.
    pub kind: String,
    /// What it adds, or for `unknown` the value left out.
    pub amount: Amount,
}

/// What one account adds.
#[derive(Default)]
struct Share {
    pre_tax: Option<Decimal>,
    gains: Option<Decimal>,
    unknown: Decimal,
}

/// The untaxed part of the net worth `v`, or `None` when there is nothing to
/// show.
pub(super) fn untaxed(db: &Db, ledger: &Ledger, v: &Valuation) -> ScreenResult<Option<Untaxed>> {
    let mut lines: HashMap<AccountId, Vec<&Line>> = HashMap::new();
    for line in v.lines.iter().filter(|l| l.category == Category::Asset) {
        lines.entry(line.account_id).or_default().push(line);
    }
    let general = db.general_securities()?;
    let money = |amount| Amount::new(Money::new(amount, v.currency));

    let mut rows = Vec::new();
    let mut unknown = Vec::new();
    let (mut pre_tax, mut gains) = (Decimal::ZERO, Decimal::ZERO);
    for account in db.accounts()? {
        let Some(lines) = lines.get(&account.id) else {
            continue;
        };
        let Some(entry) = ledger.latest_entry(account.id, v.date) else {
            continue;
        };
        let share = match lines[0].tax_class {
            Some(TaxClass::TaxDeferred) => Share {
                pre_tax: Some(lines.iter().map(|l| l.value.amount).sum()),
                ..Share::default()
            },
            Some(TaxClass::TaxFree) => continue,
            Some(TaxClass::Taxable) | None => {
                // A rate is missing: show nothing rather than a wrong figure.
                let Some(share) = taxable(ledger, v, &general, &account, entry, lines) else {
                    return Ok(None);
                };
                share
            }
        };
        let row = |kind: &str, amount| UntaxedRow {
            account_id: account.id.to_string(),
            account_name: account.name.clone(),
            kind: kind.to_string(),
            amount: money(amount),
        };
        if let Some(amount) = share.pre_tax.filter(|a| !a.is_zero()) {
            pre_tax += amount;
            rows.push((amount, row("pre_tax", amount)));
        }
        if let Some(amount) = share.gains.filter(|a| !a.is_zero()) {
            gains += amount;
            rows.push((amount, row("gains", amount)));
        }
        if !share.unknown.is_zero() {
            unknown.push((share.unknown, row("unknown", share.unknown)));
        }
    }
    if rows.is_empty() && unknown.is_empty() {
        return Ok(None);
    }
    let largest = |list: &mut Vec<(Decimal, UntaxedRow)>| {
        list.sort_by(|a, b| (b.0, &a.1.account_name).cmp(&(a.0, &b.1.account_name)));
        list.drain(..).map(|(_, row)| row).collect::<Vec<_>>()
    };
    let total = pre_tax + gains;
    let net_worth = v.net_worth.amount;
    let positive = net_worth > Decimal::ZERO;
    let note = match unknown.len() {
        0 => String::new(),
        1 => "Cost missing for 1 account.".to_string(),
        n => format!("Cost missing for {n} accounts."),
    };
    Ok(Some(Untaxed {
        total: money(total),
        net_worth: positive.then(|| money(net_worth)),
        share: (positive && total >= Decimal::ZERO)
            .then(|| super::whole_percent(total / net_worth)),
        pre_tax: money(pre_tax),
        gains: money(gains),
        rows: largest(&mut rows),
        unknown: largest(&mut unknown),
        note,
    }))
}

/// The unsold gains of a taxable account (or one with no tax treatment).
fn taxable(
    ledger: &Ledger,
    v: &Valuation,
    general: &HashMap<crate::ids::SecurityId, (PartKind, Currency)>,
    account: &crate::model::Account,
    entry: &Entry,
    lines: &[&Line],
) -> Option<Share> {
    let ownership = entry.ownership.value();
    // Converted at the rate the valuation used.
    let mine = |amount: Decimal, currency: Currency| {
        ledger
            .convert(v.date, Money::new(amount, currency), v.currency)
            .map(|m| m.amount * ownership)
    };
    let not_cash: Decimal = lines
        .iter()
        .filter(|l| l.kind != PartKind::Cash)
        .map(|l| l.value.amount)
        .sum();
    if entry.holdings.iter().any(|h| h.cost.is_some()) {
        let mut share = Share::default();
        let mut gains = Decimal::ZERO;
        for h in &entry.holdings {
            if let Some((kind, currency)) = general.get(&h.security_id) {
                if *kind != PartKind::Cash {
                    share.unknown += mine(h.value, *currency)?;
                }
                continue;
            }
            let Some(security) = ledger.security(h.security_id) else {
                continue;
            };
            match h.cost {
                Some(cost) => gains += mine(h.value - cost, security.currency)?,
                None if security.kind == SecurityKind::Invested => {
                    share.unknown += mine(h.value, security.currency)?;
                }
                None => {}
            }
        }
        share.gains = Some(gains);
        return Some(share);
    }
    Some(match entry.book_value {
        Some(book) if !not_cash.is_zero() => Share {
            gains: Some(not_cash - mine(book, account.currency)?),
            ..Share::default()
        },
        _ => Share {
            unknown: not_cash,
            ..Share::default()
        },
    })
}

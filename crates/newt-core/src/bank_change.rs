//! How much the checking and credit card balances improved over one income
//! section's period (spec 036, "Change in bank balance").

use std::collections::BTreeMap;

use chrono::{Days, NaiveDate};
use rust_decimal::Decimal;

use crate::calc::Ledger;
use crate::db::{Db, Val, Writer};
use crate::error::Result;
use crate::ids::IncomeSectionId;
use crate::model::{Account, Category, Entry};
use crate::money::{Currency, Money};
use crate::store::rows;

/// A balance this many days after a boundary can stand for it.
const LATE_DAYS: u64 = 31;
/// With nothing on or before a boundary, how long after it a first balance
/// still stands for it.
const FIRST_DAYS: u64 = 92;

/// What is typed for a section. `None` means not typed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Typed {
    /// How much the balances improved; negative when they fell.
    pub change: Option<Money>,
    /// Last year's tax refund received in the period; negative for tax paid.
    pub refund: Option<Money>,
}

/// One account's balance at the start and end. A card's is what is owed, as a
/// negative figure.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AccountChange {
    pub name: String,
    pub start: NaiveDate,
    pub end: NaiveDate,
    pub from: BTreeMap<Currency, Decimal>,
    pub to: BTreeMap<Currency, Decimal>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Found {
    Accounts(Vec<AccountChange>),
    /// No account is a checking account or a credit card.
    NoAccounts,
    /// These have no balance near the start or end of the period.
    Missing(Vec<String>),
    /// Nothing was recorded between the start and the end.
    NothingRecorded,
}

impl Found {
    /// The change in each currency, without converting, so that exchange rate
    /// moves don't count.
    pub fn change(&self) -> Option<BTreeMap<Currency, Decimal>> {
        let Found::Accounts(accounts) = self else {
            return None;
        };
        let mut total: BTreeMap<Currency, Decimal> = BTreeMap::new();
        for account in accounts {
            for (&currency, &value) in &account.to {
                *total.entry(currency).or_default() += value;
            }
            for (&currency, &value) in &account.from {
                *total.entry(currency).or_default() -= value;
            }
        }
        Some(total)
    }
}

/// Whether an account's balance counts: its name or type says checking, or its
/// type is a credit card.
fn counts(account: &Account, type_name: &str, category: Category) -> bool {
    let says = |text: &str, word: &str| text.to_lowercase().contains(word);
    match category {
        Category::Asset => ["checking", "chequing"]
            .iter()
            .any(|word| says(&account.name, word) || says(type_name, word)),
        Category::Liability => says(type_name, "credit card"),
    }
}

enum At<'a> {
    Entry(&'a Entry),
    /// Closed, or not yet opened.
    Nothing(NaiveDate),
    Missing,
}

/// The balance that stands for `boundary`: the last one on or before it, or a
/// closer one shortly after.
fn at<'a>(account: &Account, entries: &'a [Entry], boundary: NaiveDate) -> At<'a> {
    if let Some(closed) = account.closed_on.filter(|&closed| closed <= boundary) {
        return At::Nothing(closed);
    }
    let split = entries.partition_point(|e| e.date <= boundary);
    let before = split.checked_sub(1).map(|i| &entries[i]);
    let after = entries.get(split);
    let within = |e: &Entry, days: u64| {
        boundary
            .checked_add_days(Days::new(days))
            .is_some_and(|last| e.date <= last)
    };
    match (before, after) {
        (Some(b), Some(a)) if within(a, LATE_DAYS) && a.date - boundary < boundary - b.date => {
            At::Entry(a)
        }
        (Some(b), _) => At::Entry(b),
        (None, after) => match (account.opened_on, after) {
            (Some(opened), _) if opened > boundary => At::Nothing(opened),
            (_, Some(a)) if within(a, FIRST_DAYS) => At::Entry(a),
            _ => At::Missing,
        },
    }
}

impl At<'_> {
    fn read(&self, sign: Decimal) -> Option<(NaiveDate, BTreeMap<Currency, Decimal>)> {
        match self {
            At::Entry(entry) => {
                let mut values: BTreeMap<Currency, Decimal> = BTreeMap::new();
                for part in &entry.parts {
                    *values.entry(part.value.currency).or_default() +=
                        (part.value.amount * entry.ownership.value() * sign).round_dp(2);
                }
                Some((entry.date, values))
            }
            At::Nothing(date) => Some((*date, BTreeMap::new())),
            At::Missing => None,
        }
    }
}

/// The checking and card balances over `from` to `to`, as recorded up to
/// `today`.
pub fn balances(ledger: &Ledger, from: NaiveDate, to: NaiveDate, today: NaiveDate) -> Found {
    let start = from.pred_opt().unwrap_or(from);
    let end = to.min(today);
    let mut found = Vec::new();
    let mut missing = Vec::new();
    let mut any = false;
    for (account, type_name, category, entries) in ledger.accounts_with_entries() {
        if !counts(account, type_name, category) {
            continue;
        }
        // Closed before the period, or only begun after it.
        let late = end.checked_add_days(Days::new(LATE_DAYS));
        if account.closed_on.is_some_and(|closed| closed <= start)
            || account.opened_on.is_some_and(|opened| opened > end)
            || entries.first().is_none_or(|e| Some(e.date) > late)
        {
            continue;
        }
        any = true;
        let sign = match category {
            Category::Asset => Decimal::ONE,
            Category::Liability => Decimal::NEGATIVE_ONE,
        };
        let first = at(account, entries, start).read(sign);
        let last = at(account, entries, end).read(sign);
        match first.zip(last) {
            Some(((start, from), (end, to))) => found.push(AccountChange {
                name: account.name.clone(),
                start,
                end,
                from,
                to,
            }),
            None => missing.push(account.name.clone()),
        }
    }
    if !any {
        Found::NoAccounts
    } else if !missing.is_empty() {
        Found::Missing(missing)
    } else if found.iter().all(|a| a.end <= a.start) {
        Found::NothingRecorded
    } else {
        Found::Accounts(found)
    }
}

/// The years whose bank figures may need converting from USD: every one of
/// `line_years` when a counted account holds USD, else those with a figure
/// typed in USD.
pub fn usd_years(db: &Db, line_years: &[i32]) -> Result<Vec<i32>> {
    let ledger = Ledger::load(db)?;
    let holds_usd = ledger
        .accounts_with_entries()
        .filter(|(account, type_name, category, _)| counts(account, type_name, *category))
        .any(|(.., entries)| {
            entries
                .iter()
                .flat_map(|e| &e.parts)
                .any(|p| p.value.currency == Currency::USD)
        });
    if holds_usd {
        return Ok(line_years.to_vec());
    }
    let typed = typed(db)?;
    Ok(crate::income_sections::sections(db)?
        .into_iter()
        .filter(|s| {
            typed.get(&s.id).is_some_and(|t| {
                [t.change, t.refund]
                    .iter()
                    .flatten()
                    .any(|m| m.currency == Currency::USD)
            })
        })
        .map(|s| s.year())
        .collect())
}

/// What is typed for each section that has something typed.
pub fn typed(db: &Db) -> Result<BTreeMap<IncomeSectionId, Typed>> {
    let found = rows(
        db.conn(),
        "SELECT id, bank_change, bank_change_currency, refund_received, refund_currency
         FROM income_sections WHERE deleted_at IS NULL",
        [],
    )?;
    let mut typed = BTreeMap::new();
    for row in &found {
        let money = |at: usize| -> Result<Option<Money>> {
            Ok(row
                .opt_decimal(at)?
                .zip(row.opt_parse::<Currency>(at + 1)?)
                .map(|(amount, currency)| Money::new(amount, currency)))
        };
        let figures = Typed {
            change: money(1)?,
            refund: money(3)?,
        };
        if figures != Typed::default() {
            typed.insert(row.parse(0)?, figures);
        }
    }
    Ok(typed)
}

fn columns(typed: &Typed) -> Vec<(&'static str, Val)> {
    vec![
        ("bank_change", Val::opt(typed.change.map(|m| m.amount))),
        (
            "bank_change_currency",
            Val::opt(typed.change.map(|m| m.currency)),
        ),
        ("refund_received", Val::opt(typed.refund.map(|m| m.amount))),
        (
            "refund_currency",
            Val::opt(typed.refund.map(|m| m.currency)),
        ),
    ]
}

impl Writer<'_> {
    /// Changes what is typed for a section's bank balances.
    pub fn save_income_bank(
        &mut self,
        section: IncomeSectionId,
        old: &Typed,
        new: &Typed,
    ) -> Result<()> {
        self.update_row(
            "income_sections",
            "id",
            &section.to_string(),
            &columns(old),
            &columns(new),
        )?;
        Ok(())
    }
}

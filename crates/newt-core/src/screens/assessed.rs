//! The "Assessed value" card on a property's account screen (spec 038).

use std::collections::BTreeSet;

use chrono::NaiveDate;
use rust_decimal::Decimal;
use serde::Serialize;

use super::accounts::entry_total;
use super::*;
use crate::assessments::{Assessment, all_assessments};
use crate::calc::Ledger;
use crate::db::Db;
use crate::ids::{AccountId, AssessmentId};
use crate::model::{Account, Category, Entry};
use crate::store::Queries;

/// The `settings` key of the target, a percent.
const TARGET: &str = "assessed_target";

/// The asset class that makes an account a property.
const PROPERTY_CLASS: &str = "Real estate";

/// What the card shows. `books`, `loan`, `equity` and `assessed` are for the
/// whole property, in the account's currency.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct AssessedCard {
    /// The latest entry's value. `None` with no entry or a missing rate.
    pub books: Option<Amount>,
    /// What is owed by the open liabilities in the account's group. `None`
    /// when there are none, or one can't be converted.
    pub loan: Option<Amount>,
    /// `books` less `loan`.
    pub equity: Option<Amount>,
    pub assessed: Option<Amount>,
    pub assessed_on: Option<String>,
    pub compared: Option<Comparison>,
    /// The target percent as typed, empty when none is set.
    pub target: String,
    /// Every assessed value, newest first.
    pub history: Vec<AssessedRow>,
    /// All assessed properties together at your share, when there are two or
    /// more.
    pub all: Option<AssessedTotals>,
}

/// The value on the books as a share of the assessed value.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct Comparison {
    /// One decimal place: "90" or "83.8".
    pub percent: String,
    /// "On target" or "10 points under target"; `None` with no target.
    pub against_target: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct AssessedRow {
    pub id: String,
    pub date: String,
    pub value: Amount,
}

/// In the display currency, at today's rate.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct AssessedTotals {
    pub books: Amount,
    pub loan: Amount,
    pub equity: Amount,
    pub assessed: Amount,
    pub compared: Comparison,
}

fn one_place(value: Decimal) -> String {
    value.round_dp(1).normalize().to_string()
}

fn compare(books: Decimal, assessed: Decimal, target: Option<Decimal>) -> Option<Comparison> {
    let percent = books
        .checked_mul(Decimal::ONE_HUNDRED)?
        .checked_div(assessed)?
        .round_dp(1);
    let against_target = target.map(|target| {
        let gap = percent - target;
        let points = one_place(gap.abs());
        let plural = if points == "1" { "point" } else { "points" };
        match gap.round_dp(1) {
            g if g.is_zero() => "On target".to_string(),
            g if g < Decimal::ZERO => format!("{points} {plural} under target"),
            _ => format!("{points} {plural} over target"),
        }
    });
    Some(Comparison {
        percent: one_place(percent),
        against_target,
    })
}

struct Properties<'a> {
    accounts: Vec<Account>,
    ledger: Ledger,
    today: NaiveDate,
    db: &'a Db,
}

impl Properties<'_> {
    /// The latest entry on or before today.
    fn latest(&self, account: AccountId) -> ScreenResult<Option<Entry>> {
        Ok(self
            .db
            .entries_for_account(account)?
            .into_iter()
            .filter(|e| e.date <= self.today)
            .max_by_key(|e| e.date))
    }

    /// The open liabilities grouped with `account`, each with its latest entry.
    fn loans(&self, account: &Account) -> ScreenResult<Vec<Entry>> {
        let Some(group) = account.group_id else {
            return Ok(Vec::new());
        };
        let mut found = Vec::new();
        for other in &self.accounts {
            if other.group_id == Some(group)
                && other.closed_on.is_none_or(|c| c > self.today)
                && self.db.account_type(other.type_id)?.category == Category::Liability
            {
                found.extend(self.latest(other.id)?);
            }
        }
        Ok(found)
    }

    /// An entry's value today in `to`, times its ownership when `shared`.
    fn value(&self, entry: &Entry, to: Currency, shared: bool) -> Option<Decimal> {
        let factor = if shared {
            entry.ownership.value()
        } else {
            Decimal::ONE
        };
        entry_total(
            &self.ledger,
            entry,
            self.today,
            factor,
            to,
            &mut BTreeSet::new(),
        )
        .map(|m| m.amount)
    }

    fn converted(&self, value: Money, to: Currency) -> Option<Decimal> {
        self.ledger.convert(self.today, value, to).map(|m| m.amount)
    }

    /// Books, loan and assessed totals at your share. A property with no
    /// entry or a figure with no rate leaves the totals out.
    fn totals(
        &self,
        values: &[Assessment],
        to: Currency,
        target: Option<Decimal>,
    ) -> ScreenResult<Option<AssessedTotals>> {
        let (mut books, mut loan, mut assessed) = (Decimal::ZERO, Decimal::ZERO, Decimal::ZERO);
        let mut counted = 0;
        let mut loans_counted = BTreeSet::new();
        for account in self
            .accounts
            .iter()
            .filter(|a| a.closed_on.is_none_or(|c| c > self.today))
        {
            // Newest first, so the first is the current one.
            let Some(current) = values.iter().find(|v| v.account_id == account.id) else {
                continue;
            };
            let Some(entry) = self.latest(account.id)? else {
                return Ok(None);
            };
            let (Some(own), Some(value)) = (
                self.value(&entry, to, true),
                self.converted(current.value, to),
            ) else {
                return Ok(None);
            };
            books += own;
            assessed += value * entry.ownership.value();
            for owed in self.loans(account)? {
                // Two properties in one group share its loans.
                if loans_counted.insert(owed.account_id) {
                    let Some(amount) = self.value(&owed, to, true) else {
                        return Ok(None);
                    };
                    loan += amount;
                }
            }
            counted += 1;
        }
        let money = |v| Amount::new(Money::new(v, to));
        Ok(compare(books, assessed, target)
            .filter(|_| counted > 1)
            .map(|compared| AssessedTotals {
                books: money(books),
                loan: money(loan),
                equity: money(books - loan),
                assessed: money(assessed),
                compared,
            }))
    }
}

/// The card for `account`, or `None` when it isn't a property: an asset in
/// the Real estate class, or one that already has an assessed value.
pub(super) fn assessed_card(
    db: &Db,
    account: &Account,
    display: Currency,
    today: NaiveDate,
) -> ScreenResult<Option<AssessedCard>> {
    let account_type = db.account_type(account.type_id)?;
    if account_type.category != Category::Asset {
        return Ok(None);
    }
    let values = all_assessments(db)?;
    let class = account
        .asset_class_id
        .or(account_type.default_asset_class_id);
    let is_property = db
        .asset_classes()?
        .into_iter()
        .any(|c| Some(c.id) == class && c.name == PROPERTY_CLASS);
    let mine: Vec<&Assessment> = values
        .iter()
        .filter(|v| v.account_id == account.id)
        .collect();
    if !is_property && mine.is_empty() {
        return Ok(None);
    }
    let found = Properties {
        accounts: db.accounts()?,
        ledger: Ledger::load(db)?,
        today,
        db,
    };
    let currency = account.currency;
    let money = |v| Amount::new(Money::new(v, currency));
    let books = found
        .latest(account.id)?
        .and_then(|e| found.value(&e, currency, false));
    let loans = found.loans(account)?;
    let loan = if loans.is_empty() {
        None
    } else {
        loans
            .iter()
            .map(|e| found.value(e, currency, false))
            .sum::<Option<Decimal>>()
    };
    let equity = match (books, loan) {
        (Some(books), Some(loan)) => Some(books - loan),
        (books, None) if loans.is_empty() => books,
        _ => None,
    };
    let current = mine.first();
    let assessed = current.and_then(|v| found.converted(v.value, currency));
    let target_text = db.setting(TARGET)?.unwrap_or_default();
    let target = target_text.parse::<Decimal>().ok();
    Ok(Some(AssessedCard {
        books: books.map(money),
        loan: loan.map(money),
        equity: equity.map(money),
        // With no rate it is shown in the currency it was typed in.
        assessed: current.map(|v| assessed.map_or_else(|| Amount::new(v.value), money)),
        assessed_on: current.map(|v| v.date.to_string()),
        compared: books.zip(assessed).and_then(|(b, a)| compare(b, a, target)),
        all: found.totals(&values, display, target)?,
        target: target_text,
        history: mine
            .iter()
            .map(|v| AssessedRow {
                id: v.id.to_string(),
                date: v.date.to_string(),
                value: Amount::new(v.value),
            })
            .collect(),
    }))
}

/// Records the assessed value typed for a property, in its account's currency.
pub fn save_assessment(
    db: &mut Db,
    account_id: &str,
    date: &str,
    value: &str,
    today: NaiveDate,
) -> ScreenResult<()> {
    let id: AccountId = parse_id("id", account_id)?;
    let date = parse_date("date", date)?;
    if date > today {
        return Err(ScreenError::field("date", "the date can't be after today"));
    }
    let amount = parse_amount("value", value.trim().trim_start_matches('$'))?;
    if amount <= Decimal::ZERO {
        return Err(ScreenError::field("value", "must be more than zero"));
    }
    let currency = db.account(id)?.currency;
    db.write(|w| w.save_assessment(id, date, Money::new(amount, currency)))?;
    Ok(())
}

pub fn delete_assessment(db: &mut Db, id: &str) -> ScreenResult<()> {
    let id: AssessmentId = parse_id("id", id)?;
    db.write(|w| w.delete_assessment(id))?;
    Ok(())
}

/// Sets the target percent for all properties. Empty clears it.
pub fn set_assessed_target(db: &mut Db, percent: &str) -> ScreenResult<()> {
    let text = percent.trim().trim_end_matches('%');
    let stored = match optional_amount("target", text)? {
        None => String::new(),
        Some(p) if p > Decimal::ZERO && p <= Decimal::from(1000) => p.normalize().to_string(),
        Some(_) => {
            return Err(ScreenError::field(
                "target",
                "enter a percentage above 0, for example 90",
            ));
        }
    };
    db.write(|w| w.set_setting(TARGET, &stored))?;
    Ok(())
}

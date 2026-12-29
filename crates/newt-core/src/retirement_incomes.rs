//! Pensions and other retirement income (spec 043): a yearly amount from an
//! age, added to what the sources of money pay (spec 031).

use rusqlite::OptionalExtension;
use rust_decimal::Decimal;

use crate::db::{Columns, Db, Val, Writer};
use crate::error::{Error, Result};
use crate::goals::{figure_text, in_range, parse_figure};
use crate::ids::RetirementIncomeId;
use crate::money::{Currency, Money, parse_decimal};
use crate::store::{Queries, rows};

/// The `settings` row holding inflation a year, as a fraction.
const INFLATION: &str = "retirement_inflation";

/// The highest age an income starts or ends at.
pub const MOST_AGE: u32 = 120;

/// Inflation a year when none is saved: 2%.
pub fn default_inflation() -> Decimal {
    Decimal::new(2, 2)
}

/// A pension or other income, a year before tax.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Income {
    pub id: RetirementIncomeId,
    pub name: String,
    pub amount: Money,
    pub start_age: u32,
    /// The age it stops at, such as a bridge benefit's.
    pub end_age: Option<u32>,
    /// Rises with inflation, so the amount is in today's money.
    pub indexed: bool,
}

impl Income {
    /// Whether it is being paid at `age`: from its start up to, not
    /// including, its end.
    pub fn paid_at(&self, age: u32) -> bool {
        age >= self.start_age && self.end_age.is_none_or(|end| age < end)
    }

    /// What `amount` of it (already in the wanted currency) is worth in
    /// today's money `years` from now, unrounded. Only an income that doesn't
    /// rise loses value.
    pub fn todays_value(&self, amount: Decimal, years: u32, inflation: Decimal) -> Decimal {
        let mut value = amount;
        if !self.indexed {
            for _ in 0..years.min(MOST_AGE) {
                value /= Decimal::ONE + inflation;
            }
        }
        value
    }
}

/// Every live income, earliest start first.
pub fn incomes(db: &Db) -> Result<Vec<Income>> {
    let mut found: Vec<Income> = rows(
        db.conn(),
        "SELECT id, name, amount, start_age, CAST(end_age AS TEXT), indexed
         FROM retirement_incomes WHERE deleted_at IS NULL",
        [],
    )?
    .iter()
    .map(|r| {
        let age =
            |n: i64| u32::try_from(n).map_err(|_| Error::Corrupt(format!("{n} is not an age")));
        Ok(Income {
            id: r.parse(0)?,
            name: r.text(1)?,
            amount: parse_figure(&r.text(2)?)?,
            start_age: age(r.int(3)?)?,
            end_age: r
                .opt_text(4)?
                .map(|t| {
                    t.parse()
                        .map_err(|_| Error::Corrupt(format!("{t} is not an age")))
                })
                .transpose()?,
            indexed: r.int(5)? != 0,
        })
    })
    .collect::<Result<_>>()?;
    found.sort_by(|a, b| (a.start_age, &a.name).cmp(&(b.start_age, &b.name)));
    Ok(found)
}

/// Inflation a year, as a fraction.
pub fn inflation(db: &Db) -> Result<Decimal> {
    db.setting(INFLATION)?
        .filter(|t| !t.is_empty())
        .map_or_else(|| Ok(default_inflation()), |t| parse_decimal("rate", &t))
}

fn columns(i: &Income) -> Columns {
    vec![
        ("name", Val::text(i.name.trim())),
        (
            "amount",
            Val::text(figure_text(
                i.amount.amount.normalize(),
                i.amount.currency == Currency::USD,
            )),
        ),
        ("start_age", Val::Int(i.start_age.into())),
        (
            "end_age",
            i.end_age.map_or(Val::Null, |a| Val::Int(a.into())),
        ),
        ("indexed", Val::Int(i.indexed.into())),
    ]
}

impl Writer<'_> {
    /// Adds an income, or replaces the one with its ID.
    pub fn save_retirement_income(&mut self, income: &Income) -> Result<()> {
        if income.name.trim().is_empty() {
            return Err(Error::invalid("name", "must not be empty"));
        }
        if income.amount.amount <= Decimal::ZERO || !in_range(income.amount.amount) {
            return Err(Error::invalid("amount", "use an amount above zero"));
        }
        if income.start_age > MOST_AGE {
            return Err(Error::invalid("start_age", "use an age up to 120"));
        }
        if income
            .end_age
            .is_some_and(|end| end <= income.start_age || end > MOST_AGE)
        {
            return Err(Error::invalid(
                "end_age",
                "use an age after the start, or leave it empty",
            ));
        }
        let id = income.id.to_string();
        let old: Option<Columns> = self
            .conn()
            .query_row(
                "SELECT name, amount, start_age, end_age, indexed
                 FROM retirement_incomes WHERE id = ?1 AND deleted_at IS NULL",
                [&id],
                |r| {
                    Ok(vec![
                        ("name", Val::text(r.get::<_, String>(0)?)),
                        ("amount", Val::text(r.get::<_, String>(1)?)),
                        ("start_age", Val::Int(r.get(2)?)),
                        (
                            "end_age",
                            r.get::<_, Option<i64>>(3)?.map_or(Val::Null, Val::Int),
                        ),
                        ("indexed", Val::Int(r.get(4)?)),
                    ])
                },
            )
            .optional()?;
        match old {
            Some(before) => {
                self.update_row("retirement_incomes", "id", &id, &before, &columns(income))?;
                Ok(())
            }
            None => self.insert_row("retirement_incomes", "id", &id, columns(income)),
        }
    }

    pub fn delete_retirement_income(&mut self, id: RetirementIncomeId) -> Result<()> {
        self.soft_delete_row("retirement_incomes", &id.to_string())
    }

    pub fn set_retirement_inflation(&mut self, rate: Decimal) -> Result<()> {
        if rate < Decimal::ZERO || rate > Decimal::new(20, 2) {
            return Err(Error::invalid("inflation", "use a percent from 0 to 20"));
        }
        let text = rate.normalize().to_string();
        let saved = self.setting(INFLATION)?;
        // Nothing is stored for the default until another rate is typed.
        if saved.as_deref() != Some(&text) && (saved.is_some() || rate != default_inflation()) {
            self.set_setting(INFLATION, &text)?;
        }
        Ok(())
    }
}

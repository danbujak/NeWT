//! Bringing yearly income figures in from a file (spec 036, "Bringing figures
//! in"). [`plan_income`] reads the file against the database and says what
//! would change; [`Writer::import_income`] saves that plan.

use std::collections::{BTreeMap, BTreeSet};

use rust_decimal::Decimal;
use serde::Deserialize;

use crate::db::{Db, Writer};
use crate::error::{Error, Result};
use crate::goals::in_range;
use crate::income::{Figure, IncomeYear, income_years};
use crate::money::parse_decimal;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    #[serde(default, rename = "year")]
    years: Vec<FileYear>,
}

#[derive(Deserialize)]
struct FileYear {
    year: i32,
    usd_rate: Option<String>,
    // The figures. Amounts are strings, so TOML can't read one as floating
    // point.
    #[serde(flatten)]
    figures: BTreeMap<String, String>,
}

/// One figure or rate that would be added, replaced or removed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Change {
    pub year: i32,
    /// A figure's name, or `usd_rate`.
    pub what: &'static str,
    pub old: Option<Decimal>,
    pub new: Option<Decimal>,
}

/// What an import would do.
#[derive(Clone, Debug, Default)]
pub struct IncomePlan {
    pub changes: Vec<Change>,
    /// The year records that change, as they would be stored.
    years: Vec<IncomeYear>,
    /// The same records as they were when the plan was made.
    was: Vec<Option<IncomeYear>>,
}

impl IncomePlan {
    /// Whether saving it would write nothing.
    pub fn is_empty(&self) -> bool {
        self.years.is_empty()
    }
}

fn bad(message: impl Into<String>) -> Error {
    Error::Import(format!("the income file: {}", message.into()))
}

fn number(year: i32, what: &str, text: &str) -> Result<Decimal> {
    let value = parse_decimal("amount", text.trim())
        .map_err(|_| bad(format!("{year} {what}: \"{text}\" is not an amount")))?;
    if !in_range(value) {
        return Err(bad(format!("{year} {what}: that amount is too large")));
    }
    Ok(value)
}

/// Reads `text` against the database, writing nothing.
pub fn plan_income(db: &Db, text: &str) -> Result<IncomePlan> {
    let file: File = toml::from_str(text).map_err(|e| bad(e.to_string()))?;
    let stored = income_years(db)?;
    let mut plan = IncomePlan::default();
    let mut listed = BTreeSet::new();
    for entry in file.years {
        let year = entry.year;
        if !(1900..=2200).contains(&year) {
            return Err(bad(format!("{year} is not a year")));
        }
        if !listed.insert(year) {
            return Err(bad(format!("{year} is listed twice")));
        }
        let old = stored.iter().find(|y| y.year == year);
        let mut new = IncomeYear::new(year);
        if let Some(old) = old {
            new.id = old.id;
        }
        if let Some(rate) = &entry.usd_rate {
            let rate = number(year, "usd_rate", rate)?;
            if rate <= Decimal::ZERO {
                return Err(bad(format!("{year}: a rate must be more than 0")));
            }
            new.usd_rate = Some(rate);
        }
        for (name, text) in &entry.figures {
            let figure = Figure::ALL
                .into_iter()
                .find(|f| f.name() == name)
                .ok_or_else(|| bad(format!("{year}: there is no figure called {name}")))?;
            new.figures.insert(figure, number(year, name, text)?);
        }
        let before = plan.changes.len();
        let mut compare = |what, old: Option<Decimal>, new: Option<Decimal>| {
            if old != new {
                plan.changes.push(Change {
                    year,
                    what,
                    old,
                    new,
                });
            }
        };
        compare("usd_rate", old.and_then(|y| y.usd_rate), new.usd_rate);
        for figure in Figure::ALL {
            compare(
                figure.name(),
                old.and_then(|y| y.figures.get(&figure).copied()),
                new.figures.get(&figure).copied(),
            );
        }
        if plan.changes.len() > before {
            plan.was.push(old.cloned());
            plan.years.push(new);
        }
    }
    Ok(plan)
}

impl Writer<'_> {
    /// Saves a plan made by [`plan_income`], refused if the years it changes
    /// were saved since.
    pub fn import_income(&mut self, plan: &IncomePlan) -> Result<()> {
        for (year, was) in plan.years.iter().zip(&plan.was) {
            if self.income_year(year.year)? != *was {
                return Err(Error::Import(
                    "the income figures changed while this was running: run it again".into(),
                ));
            }
            self.save_income_year(year)?;
        }
        Ok(())
    }
}

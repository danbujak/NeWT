//! Yearly income (spec 036): the figures typed for past years, the average
//! USD to CAD rate of each year, and the table of years worked out from them.

use std::collections::{BTreeMap, BTreeSet};

use chrono::{Datelike, NaiveDate};
use rust_decimal::Decimal;

use crate::calc::Ledger;
use crate::db::{Columns, Db, Val, Writer};
use crate::error::{Error, Result};
use crate::fx::FIRST_AVERAGE_YEAR;
use crate::goals::in_range;
use crate::ids::{IncomeRateId, IncomeYearId};
use crate::money::Currency;
use crate::store::rows;

/// A year figure that can be typed. All are in CAD.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Figure {
    Salary,
    GrossRent,
    Interest,
    Gross,
    NetSalary,
    NetRental,
    NetInterest,
    Net,
    TotalTax,
    TakeHome,
    CapitalGains,
    AtClose,
    SavingsGrowth,
}

impl Figure {
    pub const ALL: [Figure; 13] = [
        Figure::Salary,
        Figure::GrossRent,
        Figure::Interest,
        Figure::Gross,
        Figure::NetSalary,
        Figure::NetRental,
        Figure::NetInterest,
        Figure::Net,
        Figure::TotalTax,
        Figure::TakeHome,
        Figure::CapitalGains,
        Figure::AtClose,
        Figure::SavingsGrowth,
    ];

    /// Its column, which is also its name in forms and import files.
    pub fn name(self) -> &'static str {
        match self {
            Figure::Salary => "salary",
            Figure::GrossRent => "gross_rent",
            Figure::Interest => "interest",
            Figure::Gross => "gross",
            Figure::NetSalary => "net_salary",
            Figure::NetRental => "net_rental",
            Figure::NetInterest => "net_interest",
            Figure::Net => "net",
            Figure::TotalTax => "total_tax",
            Figure::TakeHome => "take_home",
            Figure::CapitalGains => "capital_gains",
            Figure::AtClose => "at_close",
            Figure::SavingsGrowth => "savings_growth",
        }
    }
}

/// The record of one year. It is typed when it has any figure.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IncomeYear {
    pub id: IncomeYearId,
    pub year: i32,
    /// The typed USD to CAD rate, overriding the year's average.
    pub usd_rate: Option<Decimal>,
    pub figures: BTreeMap<Figure, Decimal>,
}

impl IncomeYear {
    pub fn new(year: i32) -> IncomeYear {
        IncomeYear {
            id: IncomeYearId::new(),
            year,
            usd_rate: None,
            figures: BTreeMap::new(),
        }
    }

    pub fn is_typed(&self) -> bool {
        !self.figures.is_empty()
    }

    /// Whether there is nothing to keep.
    pub fn is_blank(&self) -> bool {
        self.figures.is_empty() && self.usd_rate.is_none()
    }
}

/// A year's average USD to CAD rate, from the Bank of Canada.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AverageRate {
    pub year: i32,
    pub rate: Decimal,
    /// The last day it covers.
    pub through: NaiveDate,
}

fn year_of(value: i64) -> Result<i32> {
    i32::try_from(value).map_err(|_| Error::Corrupt(format!("{value} is not a year")))
}

/// Every live year record, oldest first.
pub fn income_years(q: &Db) -> Result<Vec<IncomeYear>> {
    read_years(q.conn())
}

fn read_years(conn: &rusqlite::Connection) -> Result<Vec<IncomeYear>> {
    let columns: Vec<&str> = Figure::ALL.iter().map(|f| f.name()).collect();
    let sql = format!(
        "SELECT id, year, usd_rate, {} FROM income_years
         WHERE deleted_at IS NULL ORDER BY year",
        columns.join(", ")
    );
    rows(conn, &sql, [])?
        .iter()
        .map(|r| {
            let mut figures = BTreeMap::new();
            for (i, figure) in Figure::ALL.into_iter().enumerate() {
                if let Some(value) = r.opt_decimal(3 + i)? {
                    figures.insert(figure, value);
                }
            }
            Ok(IncomeYear {
                id: r.parse(0)?,
                year: year_of(r.int(1)?)?,
                usd_rate: r.opt_decimal(2)?,
                figures,
            })
        })
        .collect()
}

/// The stored average rates, by year.
pub fn average_rates(db: &Db) -> Result<BTreeMap<i32, AverageRate>> {
    rows(
        db.conn(),
        "SELECT year, rate, through FROM income_rates WHERE deleted_at IS NULL",
        [],
    )?
    .iter()
    .map(|r| {
        let year = year_of(r.int(0)?)?;
        let average = AverageRate {
            year,
            rate: r.decimal(1)?,
            through: r.parse(2)?,
        };
        Ok((year, average))
    })
    .collect()
}

/// The years shown whose average is to be fetched: those with no typed rate
/// and no stored average, or one that stops short of the year's end (or, this
/// year, more than four days back).
pub fn years_needing_average(db: &Db, today: NaiveDate) -> Result<Vec<i32>> {
    let averages = average_rates(db)?;
    Ok(income_years(db)?
        .into_iter()
        .filter(|y| y.is_typed() && y.usd_rate.is_none())
        .map(|y| y.year)
        .filter(|year| (FIRST_AVERAGE_YEAR..=today.year()).contains(year))
        .filter(|year| match averages.get(year) {
            None => true,
            Some(found) => {
                // The last business day of a year is 24 December at the earliest.
                let full = NaiveDate::from_ymd_opt(*year, 12, 24);
                let wanted = today
                    .checked_sub_days(chrono::Days::new(4))
                    .into_iter()
                    .chain(full)
                    .min();
                wanted.is_some_and(|wanted| found.through < wanted)
            }
        })
        .collect())
}

/// The totals added up from the first year shown.
pub const RUNNING: [Figure; 4] = [Figure::Salary, Figure::Gross, Figure::Net, Figure::TakeHome];

/// One year of the table, in the currency asked for.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct YearFigures {
    pub year: i32,
    pub typed_rate: Option<Decimal>,
    pub average_rate: Option<Decimal>,
    pub values: BTreeMap<Figure, Decimal>,
    pub growth: Option<Decimal>,
    /// Growth over the year before's close, as a fraction.
    pub growth_fraction: Option<Decimal>,
    pub investment_growth: Option<Decimal>,
    /// In the order of [`RUNNING`].
    pub running: [Option<Decimal>; 4],
    /// There is no rate to show this year in the currency.
    pub unconverted: bool,
}

/// Net worth at the last snapshot of `year`; `None` without one, or without a
/// rate to convert it.
fn snapshot_close(ledger: &Ledger, year: i32, currency: Currency) -> Result<Option<Decimal>> {
    let Some(&date) = ledger
        .checkin_dates()
        .iter()
        .rfind(|date| date.year() == year)
    else {
        return Ok(None);
    };
    match ledger.net_worth(date, currency) {
        Ok(found) => Ok(Some(found.net_worth.amount)),
        Err(Error::MissingFxRates { .. }) => Ok(None),
        Err(error) => Err(error),
    }
}

/// What a typed CAD figure of one year is divided by, to show it in USD.
struct Divisors {
    /// For amounts that built up over the year.
    flow: Option<Decimal>,
    /// For net worth at the close, which is a balance.
    close: Option<Decimal>,
}

fn divisors(ledger: &Ledger, year: &IncomeYear, average: Option<Decimal>) -> Divisors {
    let closing = NaiveDate::from_ymd_opt(year.year, 12, 31)
        .and_then(|date| ledger.fx().rate(date, Currency::USD, Currency::CAD))
        .map(|quote| quote.rate);
    Divisors {
        flow: year.usd_rate.or(average).or(closing),
        close: year.usd_rate.or(closing).or(average),
    }
}

/// The years shown, oldest first: the typed ones.
pub fn year_table(db: &Db, currency: Currency) -> Result<Vec<YearFigures>> {
    let ledger = Ledger::load(db)?;
    let averages = average_rates(db)?;
    let typed: Vec<IncomeYear> = income_years(db)?
        .into_iter()
        .filter(IncomeYear::is_typed)
        .collect();
    let mut table: Vec<YearFigures> = Vec::with_capacity(typed.len());
    let mut running: [Option<Decimal>; 4] = [None; 4];
    let mut broken = false;
    let mut closes: BTreeMap<i32, Option<Decimal>> = BTreeMap::new();
    let listed: BTreeSet<i32> = typed.iter().map(|y| y.year).collect();
    for year in &typed {
        let average = averages.get(&year.year).map(|a| a.rate);
        let mut found = YearFigures {
            year: year.year,
            typed_rate: year.usd_rate,
            average_rate: average,
            ..YearFigures::default()
        };
        let by = divisors(&ledger, year, average);
        for (&figure, &value) in &year.figures {
            let shown = if currency == Currency::CAD {
                Some(value)
            } else {
                let rate = if figure == Figure::AtClose {
                    by.close
                } else {
                    by.flow
                };
                rate.and_then(|rate| value.checked_div(rate))
                    .map(|v| v.round_dp(2))
            };
            match shown {
                Some(shown) => {
                    found.values.insert(figure, shown);
                }
                None => found.unconverted = true,
            }
        }
        let close = found.values.get(&Figure::AtClose).copied();
        closes.insert(year.year, close);
        let before = match year.year - 1 {
            previous if listed.contains(&previous) => closes.get(&previous).copied().flatten(),
            previous => snapshot_close(&ledger, previous, currency)?,
        };
        if let (Some(now), Some(before)) = (close, before)
            && !(now.is_zero() && before.is_zero())
        {
            let growth = now - before;
            found.growth = Some(growth);
            found.growth_fraction = growth.checked_div(before);
            found.investment_growth = found
                .values
                .get(&Figure::SavingsGrowth)
                .map(|saved| growth - saved);
        }
        // A year that can't be shown would be silently left out of a total.
        broken |= found.unconverted;
        if !broken {
            for (total, figure) in running.iter_mut().zip(RUNNING) {
                if let Some(value) = found.values.get(&figure) {
                    *total = Some(total.unwrap_or_default() + value);
                }
            }
            found.running = running;
        }
        table.push(found);
    }
    Ok(table)
}

fn year_columns(y: &IncomeYear) -> Columns {
    let text = |d: Option<&Decimal>| Val::opt(d.map(|d| d.normalize()));
    let mut columns: Columns = vec![
        ("year", Val::Int(y.year.into())),
        ("usd_rate", text(y.usd_rate.as_ref())),
    ];
    for figure in Figure::ALL {
        columns.push((figure.name(), text(y.figures.get(&figure))));
    }
    columns
}

impl Writer<'_> {
    /// The live record of `year`.
    pub(crate) fn income_year(&self, year: i32) -> Result<Option<IncomeYear>> {
        Ok(read_years(self.conn())?
            .into_iter()
            .find(|y| y.year == year))
    }

    /// Saves the record of `year.year`, keeping the ID of the one there. A
    /// blank one is deleted.
    pub fn save_income_year(&mut self, year: &IncomeYear) -> Result<()> {
        if !(1900..=2200).contains(&year.year) {
            return Err(Error::invalid("year", "that is not a year"));
        }
        if year
            .usd_rate
            .is_some_and(|r| r <= Decimal::ZERO || !in_range(r))
        {
            return Err(Error::invalid("usd_rate", "a rate must be more than 0"));
        }
        if year.figures.values().any(|v| !in_range(*v)) {
            return Err(Error::invalid("amount", "that amount is too large"));
        }
        match self.income_year(year.year)? {
            Some(old) if year.is_blank() => {
                self.soft_delete_row("income_years", &old.id.to_string())
            }
            Some(old) => {
                self.update_row(
                    "income_years",
                    "id",
                    &old.id.to_string(),
                    &year_columns(&old),
                    &year_columns(year),
                )?;
                Ok(())
            }
            None if year.is_blank() => Ok(()),
            None => self.insert_row(
                "income_years",
                "id",
                &year.id.to_string(),
                year_columns(year),
            ),
        }
    }

    /// Saves a year's average rate, replacing the one there.
    pub fn save_average_rate(&mut self, average: &AverageRate) -> Result<()> {
        if average.rate <= Decimal::ZERO {
            return Err(Error::invalid("rate", "a rate must be more than 0"));
        }
        let columns = |rate: Decimal, through: NaiveDate| -> Columns {
            vec![
                ("year", Val::Int(average.year.into())),
                ("rate", Val::text(rate.normalize())),
                ("through", Val::text(through)),
            ]
        };
        let new = columns(average.rate, average.through);
        let old = rows(
            self.conn(),
            "SELECT id, rate, through FROM income_rates
             WHERE year = ?1 AND deleted_at IS NULL",
            [average.year],
        )?;
        match old.first() {
            Some(r) => {
                let before = columns(r.decimal(1)?, r.parse(2)?);
                self.update_row("income_rates", "id", &r.text(0)?, &before, &new)?;
                Ok(())
            }
            None => self.insert_row("income_rates", "id", &IncomeRateId::new().to_string(), new),
        }
    }
}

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
use crate::ids::{IncomeCategoryId, IncomeRateId, IncomeSectionId, IncomeYearId};
use crate::income_lines::{Category, CategoryType, Converter, CountsAs, Line, categories, lines};
use crate::income_sections::sections;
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
    /// The day it was asked for. Once that is after the year, it is final.
    pub fetched_on: NaiveDate,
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
        "SELECT year, rate, through, fetched_on FROM income_rates WHERE deleted_at IS NULL",
        [],
    )?
    .iter()
    .map(|r| {
        let year = year_of(r.int(0)?)?;
        let average = AverageRate {
            year,
            rate: r.decimal(1)?,
            through: r.parse(2)?,
            fetched_on: r.parse(3)?,
        };
        Ok((year, average))
    })
    .collect()
}

/// The years shown whose average is to be fetched: those with no typed rate
/// and no stored average, or one asked for before the year was over. The
/// latter is asked for at most once a day. In the CAD view only a year with a
/// USD line or USD bank figures uses its average.
pub fn years_needing_average(db: &Db, today: NaiveDate, currency: Currency) -> Result<Vec<i32>> {
    let averages = average_rates(db)?;
    let records = income_years(db)?;
    let lines = lines(db)?;
    let shown: BTreeSet<i32> = if currency == Currency::USD {
        records
            .iter()
            .filter(|y| y.is_typed())
            .map(|y| y.year)
            .chain(lines.iter().map(|l| l.year))
            .collect()
    } else {
        let line_years: Vec<i32> = lines.iter().map(|l| l.year).collect();
        lines
            .iter()
            .filter(|l| l.currency == Currency::USD)
            .map(|l| l.year)
            .chain(crate::bank_change::usd_years(db, &line_years)?)
            .collect()
    };
    Ok(shown
        .into_iter()
        .filter(|year| {
            !records
                .iter()
                .any(|r| r.year == *year && r.usd_rate.is_some())
        })
        .filter(|year| (FIRST_AVERAGE_YEAR..=today.year()).contains(year))
        .filter(|year| {
            averages
                .get(year)
                .is_none_or(|a| a.fetched_on.year() <= *year && a.fetched_on < today)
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

/// Net worth at the last snapshot of `year`; `None` without one. `unconverted`
/// is set when there is one but no rate to convert it.
fn snapshot_close(
    ledger: &Ledger,
    year: i32,
    currency: Currency,
    unconverted: &mut bool,
) -> Result<Option<Decimal>> {
    let Some(&date) = ledger
        .checkin_dates()
        .iter()
        .rfind(|date| date.year() == year)
    else {
        return Ok(None);
    };
    match ledger.net_worth(date, currency) {
        Ok(found) => Ok(Some(found.net_worth.amount)),
        Err(Error::MissingFxRates { .. }) => {
            *unconverted = true;
            Ok(None)
        }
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

/// The converter for lines: each year's rate is its typed one, else its
/// average.
pub fn line_converter<'a>(
    db: &Db,
    ledger: &'a Ledger,
    currency: Currency,
) -> Result<Converter<'a>> {
    let mut year_rates: BTreeMap<i32, Decimal> = average_rates(db)?
        .into_iter()
        .map(|(year, average)| (year, average.rate))
        .collect();
    year_rates.extend(
        income_years(db)?
            .into_iter()
            .filter_map(|y| y.usd_rate.map(|rate| (y.year, rate))),
    );
    Ok(Converter {
        ledger,
        currency,
        year_rates,
    })
}

/// A sum of converted lines.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Sum {
    /// No lines behind it.
    Blank,
    /// A line behind it has no rate.
    Unconverted,
    Of(Decimal),
}

impl Sum {
    fn add(self, other: Sum) -> Sum {
        match (self, other) {
            (Sum::Unconverted, _) | (_, Sum::Unconverted) => Sum::Unconverted,
            (Sum::Blank, x) | (x, Sum::Blank) => x,
            (Sum::Of(a), Sum::Of(b)) => Sum::Of(a + b),
        }
    }

    fn negated(self) -> Sum {
        match self {
            Sum::Of(value) => Sum::Of(-value),
            other => other,
        }
    }
}

/// One line of a year, converted, with what it counts towards.
struct Counted {
    kind: CategoryType,
    counts_as: CountsAs,
    amount: Option<Decimal>,
}

fn counted_lines(
    lines: &[Line],
    kinds: &BTreeMap<IncomeCategoryId, Category>,
    converter: &Converter,
) -> Vec<Counted> {
    lines
        .iter()
        .filter_map(|line| {
            let category = kinds.get(&line.category_id)?;
            Some(Counted {
                kind: category.kind,
                counts_as: category.counts_as,
                amount: converter.convert(line),
            })
        })
        .collect()
}

/// The figures of one section, worked out from its own lines. Net worth and
/// what follows from it belong to whole years, so they aren't here.
pub fn section_figures(
    db: &Db,
    currency: Currency,
    section: IncomeSectionId,
) -> Result<BTreeMap<Figure, Decimal>> {
    let ledger = Ledger::load(db)?;
    let converter = line_converter(db, &ledger, currency)?;
    let kinds: BTreeMap<_, _> = categories(db)?.into_iter().map(|c| (c.id, c)).collect();
    let own: Vec<Line> = lines(db)?
        .into_iter()
        .filter(|l| l.section_id == Some(section))
        .collect();
    Ok(worked_out(&counted_lines(&own, &kinds, &converter))
        .into_iter()
        .filter_map(|(figure, sum)| match sum {
            Sum::Of(value) => Some((figure, value.round_dp(2))),
            Sum::Blank | Sum::Unconverted => None,
        })
        .collect())
}

/// The figures of a year worked out from its lines, leaving out net worth.
fn worked_out(lines: &[Counted]) -> [(Figure, Sum); 12] {
    let sum = |pick: &dyn Fn(&Counted) -> bool| {
        lines
            .iter()
            .filter(|l| pick(l))
            .fold(Sum::Blank, |total, line| {
                total.add(line.amount.map_or(Sum::Unconverted, Sum::Of))
            })
    };
    let counts = |what: CountsAs| sum(&|l| l.counts_as == what);
    let salary = counts(CountsAs::Salary);
    let gross_rent = counts(CountsAs::Rent);
    let interest = counts(CountsAs::Interest);
    // Before tax: rental tax is part of total tax.
    let net_rental = gross_rent.add(counts(CountsAs::RentalCost));
    let gross = salary.add(gross_rent).add(interest);
    let net = salary.add(net_rental).add(interest);
    let total_tax = sum(&|l| {
        (l.kind == CategoryType::Deductions && l.counts_as != CountsAs::NotTax)
            || l.counts_as == CountsAs::RentalTax
    })
    .negated();
    [
        (Figure::Salary, salary),
        (Figure::GrossRent, gross_rent),
        (Figure::Interest, interest),
        (Figure::Gross, gross),
        (Figure::NetSalary, salary),
        (Figure::NetRental, net_rental),
        (Figure::NetInterest, interest),
        (Figure::Net, net),
        (Figure::TotalTax, total_tax),
        (Figure::TakeHome, net.add(total_tax.negated())),
        (Figure::CapitalGains, counts(CountsAs::CapitalGains)),
        (
            Figure::SavingsGrowth,
            sum(&|l| l.kind == CategoryType::Saving).negated(),
        ),
    ]
}

/// The years shown, oldest first: the typed ones, and those with lines.
pub fn year_table(db: &Db, currency: Currency) -> Result<Vec<YearFigures>> {
    let ledger = Ledger::load(db)?;
    let averages = average_rates(db)?;
    let records = income_years(db)?;
    let converter = line_converter(db, &ledger, currency)?;
    let kinds: BTreeMap<_, _> = categories(db)?.into_iter().map(|c| (c.id, c)).collect();
    let mut by_year: BTreeMap<i32, Vec<Line>> = BTreeMap::new();
    let uncounted: BTreeSet<_> = sections(db)?
        .into_iter()
        .filter(|s| !s.counted())
        .map(|s| s.id)
        .collect();
    for line in lines(db)? {
        if line.section_id.is_some_and(|id| uncounted.contains(&id)) {
            continue;
        }
        by_year.entry(line.year).or_default().push(line);
    }
    let listed: BTreeSet<i32> = records
        .iter()
        .filter(|y| y.is_typed())
        .map(|y| y.year)
        .chain(by_year.keys().copied())
        .collect();
    let mut table: Vec<YearFigures> = Vec::with_capacity(listed.len());
    let mut running: [Option<Decimal>; 4] = [None; 4];
    let mut broken = [false; 4];
    let mut closes: BTreeMap<i32, Option<Decimal>> = BTreeMap::new();
    for &number in &listed {
        let record = records.iter().find(|y| y.year == number);
        let average = averages.get(&number).map(|a| a.rate);
        let mut found = YearFigures {
            year: number,
            typed_rate: record.and_then(|y| y.usd_rate),
            average_rate: average,
            ..YearFigures::default()
        };
        // The running totals this year can't be added to.
        let mut lacking = [false; 4];
        match record.filter(|y| y.is_typed()) {
            Some(year) => {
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
                // A year that can't be shown would be silently left out of a
                // total.
                lacking = [found.unconverted; 4];
            }
            None => {
                let counted = counted_lines(
                    by_year.get(&number).map_or(&[][..], Vec::as_slice),
                    &kinds,
                    &converter,
                );
                found.unconverted = counted.iter().any(|l| l.amount.is_none());
                for (figure, sum) in worked_out(&counted) {
                    match sum {
                        Sum::Of(value) => {
                            found.values.insert(figure, value.round_dp(2));
                        }
                        Sum::Unconverted => {
                            if let Some(i) = RUNNING.iter().position(|&f| f == figure) {
                                lacking[i] = true;
                            }
                        }
                        Sum::Blank => {}
                    }
                }
                let missing = &mut found.unconverted;
                if let Some(close) = snapshot_close(&ledger, number, currency, missing)? {
                    found.values.insert(Figure::AtClose, close);
                }
            }
        }
        let close = found.values.get(&Figure::AtClose).copied();
        closes.insert(number, close);
        let before = match number - 1 {
            previous if listed.contains(&previous) => closes.get(&previous).copied().flatten(),
            previous => snapshot_close(&ledger, previous, currency, &mut found.unconverted)?,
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
        for (i, figure) in RUNNING.into_iter().enumerate() {
            broken[i] |= lacking[i];
            if broken[i] {
                running[i] = None;
            } else if let Some(value) = found.values.get(&figure) {
                running[i] = Some(running[i].unwrap_or_default() + value);
            }
        }
        found.running = running;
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
        let columns = |rate: Decimal, through: NaiveDate, fetched: NaiveDate| -> Columns {
            vec![
                ("year", Val::Int(average.year.into())),
                ("rate", Val::text(rate.normalize())),
                ("through", Val::text(through)),
                ("fetched_on", Val::text(fetched)),
            ]
        };
        let new = columns(average.rate, average.through, average.fetched_on);
        let old = rows(
            self.conn(),
            "SELECT id, rate, through, fetched_on FROM income_rates
             WHERE year = ?1 AND deleted_at IS NULL",
            [average.year],
        )?;
        match old.first() {
            Some(r) => {
                let before = columns(r.decimal(1)?, r.parse(2)?, r.parse(3)?);
                self.update_row("income_rates", "id", &r.text(0)?, &before, &new)?;
                Ok(())
            }
            None => self.insert_row("income_rates", "id", &IncomeRateId::new().to_string(), new),
        }
    }
}

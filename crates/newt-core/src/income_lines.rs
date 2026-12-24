//! Yearly lines (spec 036): categories, the lines filed under them, their
//! conversion between CAD and USD, and the categories a new list starts with.

use std::collections::{BTreeMap, BTreeSet};

use chrono::NaiveDate;
use rust_decimal::Decimal;

use crate::calc::Ledger;
use crate::db::{Columns, Db, Val, Writer};
use crate::error::{Error, Result};
use crate::fx::LOOKBACK_DAYS;
use crate::goals::in_range;
use crate::ids::{IncomeCategoryId, IncomeLineId};
use crate::money::Currency;
use crate::store::{Queries, rows};

/// What a category is filed under.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum CategoryType {
    Income,
    Deductions,
    Saving,
    Spending,
    Rental,
}

impl CategoryType {
    pub const ALL: [CategoryType; 5] = [
        CategoryType::Income,
        CategoryType::Deductions,
        CategoryType::Saving,
        CategoryType::Spending,
        CategoryType::Rental,
    ];

    pub fn name(self) -> &'static str {
        match self {
            CategoryType::Income => "income",
            CategoryType::Deductions => "deductions",
            CategoryType::Saving => "saving",
            CategoryType::Spending => "spending",
            CategoryType::Rental => "rental",
        }
    }

    pub fn parse(text: &str) -> Option<CategoryType> {
        Self::ALL.into_iter().find(|t| t.name() == text)
    }

    /// What a category of this type can count as, `None` always among them.
    pub fn counts_as_choices(self) -> &'static [CountsAs] {
        use CountsAs::{CapitalGains, Interest, Nothing, Rent, RentalCost, RentalTax, Salary};
        match self {
            CategoryType::Income => &[Salary, Interest, CapitalGains, Nothing],
            CategoryType::Rental => &[Rent, RentalCost, RentalTax, Nothing],
            _ => &[Nothing],
        }
    }
}

/// The table figure a category feeds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CountsAs {
    Salary,
    Interest,
    CapitalGains,
    Rent,
    RentalCost,
    RentalTax,
    Nothing,
}

impl CountsAs {
    pub const ALL: [CountsAs; 7] = [
        CountsAs::Salary,
        CountsAs::Interest,
        CountsAs::CapitalGains,
        CountsAs::Rent,
        CountsAs::RentalCost,
        CountsAs::RentalTax,
        CountsAs::Nothing,
    ];

    pub fn name(self) -> &'static str {
        match self {
            CountsAs::Salary => "salary",
            CountsAs::Interest => "interest",
            CountsAs::CapitalGains => "capital_gains",
            CountsAs::Rent => "rent",
            CountsAs::RentalCost => "rental_cost",
            CountsAs::RentalTax => "rental_tax",
            CountsAs::Nothing => "none",
        }
    }

    pub fn parse(text: &str) -> Option<CountsAs> {
        Self::ALL.into_iter().find(|c| c.name() == text)
    }
}

/// The way money usually goes for a category.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction {
    In,
    Out,
}

impl Direction {
    pub fn name(self) -> &'static str {
        match self {
            Direction::In => "in",
            Direction::Out => "out",
        }
    }

    pub fn parse(text: &str) -> Option<Direction> {
        [Direction::In, Direction::Out]
            .into_iter()
            .find(|d| d.name() == text)
    }

    /// Turns a signed amount into one shown in this direction, and back.
    pub fn apply(self, amount: Decimal) -> Decimal {
        match self {
            Direction::In => amount,
            Direction::Out => -amount,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Category {
    pub id: IncomeCategoryId,
    pub name: String,
    pub kind: CategoryType,
    pub counts_as: CountsAs,
    pub direction: Direction,
    pub sort_order: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    pub id: IncomeLineId,
    /// The year it counts in, which can differ from its date's.
    pub year: i32,
    pub date: NaiveDate,
    pub category_id: IncomeCategoryId,
    /// Money in is positive, money out negative.
    pub amount: Decimal,
    /// CAD or USD.
    pub currency: Currency,
    /// A USD to CAD rate for this line alone.
    pub rate: Option<Decimal>,
    pub source: Option<String>,
    pub note: Option<String>,
    /// A total for the whole year, rather than a payment on its date.
    pub whole_year: bool,
}

/// Every live category, in type then list order.
pub fn categories(db: &Db) -> Result<Vec<Category>> {
    read_categories(db.conn())
}

fn read_categories(conn: &rusqlite::Connection) -> Result<Vec<Category>> {
    let mut found = rows(
        conn,
        "SELECT id, name, type, counts_as, direction, sort_order FROM income_categories
         WHERE deleted_at IS NULL",
        [],
    )?
    .iter()
    .map(|r| {
        let bad = |what: &str| Error::Corrupt(format!("unknown income category {what}"));
        Ok(Category {
            id: r.parse(0)?,
            name: r.text(1)?,
            kind: CategoryType::parse(&r.text(2)?).ok_or_else(|| bad("type"))?,
            counts_as: CountsAs::parse(&r.text(3)?).ok_or_else(|| bad("counts_as"))?,
            direction: Direction::parse(&r.text(4)?).ok_or_else(|| bad("direction"))?,
            sort_order: r.int(5)?,
        })
    })
    .collect::<Result<Vec<_>>>()?;
    found.sort_by_key(|c| (c.kind, c.sort_order, c.id));
    Ok(found)
}

/// Every live line, oldest first by ID, so the last is the last added.
pub fn lines(db: &Db) -> Result<Vec<Line>> {
    read_lines(db.conn())
}

fn read_lines(conn: &rusqlite::Connection) -> Result<Vec<Line>> {
    rows(
        conn,
        "SELECT id, year, date, category_id, amount, currency, rate, source, note, whole_year
         FROM income_lines WHERE deleted_at IS NULL ORDER BY id",
        [],
    )?
    .iter()
    .map(|r| {
        let year = r.int(1)?;
        Ok(Line {
            id: r.parse(0)?,
            year: i32::try_from(year)
                .map_err(|_| Error::Corrupt(format!("{year} is not a year")))?,
            date: r.parse(2)?,
            category_id: r.parse(3)?,
            amount: r.decimal(4)?,
            currency: r.parse(5)?,
            rate: r.opt_decimal(6)?,
            source: r.opt_text(7)?,
            note: r.opt_text(8)?,
            whole_year: r.int(9)? != 0,
        })
    })
    .collect()
}

fn category_columns(c: &Category) -> Columns {
    vec![
        ("name", Val::text(&c.name)),
        ("type", Val::text(c.kind.name())),
        ("counts_as", Val::text(c.counts_as.name())),
        ("direction", Val::text(c.direction.name())),
        ("sort_order", Val::Int(c.sort_order)),
    ]
}

fn line_columns(l: &Line) -> Columns {
    vec![
        ("year", Val::Int(l.year.into())),
        ("date", Val::text(l.date)),
        ("category_id", Val::text(l.category_id)),
        ("amount", Val::text(l.amount.normalize())),
        ("currency", Val::text(l.currency)),
        ("rate", Val::opt(l.rate.map(|r| r.normalize()))),
        ("source", Val::opt(l.source.as_deref())),
        ("note", Val::opt(l.note.as_deref())),
        ("whole_year", Val::Int(l.whole_year.into())),
    ]
}

/// The categories a list with none is given.
const STARTERS: &[(CategoryType, &str, CountsAs, Direction)] = {
    use CategoryType::{Deductions, Income, Rental, Saving, Spending};
    use CountsAs::{CapitalGains, Interest, Nothing, Rent, RentalCost, RentalTax, Salary};
    use Direction::{In, Out};
    &[
        (Income, "Salary", Salary, In),
        (Income, "Bonus", Salary, In),
        (Income, "Interest and dividends", Interest, In),
        (Income, "Capital gains", CapitalGains, In),
        (Income, "Employer match", Nothing, In),
        (Income, "Other income", Nothing, In),
        (Deductions, "Income tax", Nothing, Out),
        (Deductions, "Payroll tax", Nothing, Out),
        (Deductions, "Benefits", Nothing, Out),
        (Saving, "Investments", Nothing, Out),
        (Saving, "Retirement savings", Nothing, Out),
        (Saving, "Cash savings", Nothing, Out),
        (Spending, "Housing", Nothing, Out),
        (Spending, "Food", Nothing, Out),
        (Spending, "Transport", Nothing, Out),
        (Spending, "Other spending", Nothing, Out),
        (Rental, "Rent", Rent, In),
        (Rental, "Rental expenses", RentalCost, Out),
        (Rental, "Rental tax", RentalTax, Out),
        (Rental, "Mortgage prepayment", Nothing, Out),
    ]
};

impl Writer<'_> {
    fn category(&self, id: IncomeCategoryId) -> Result<Option<Category>> {
        Ok(read_categories(self.conn())?
            .into_iter()
            .find(|c| c.id == id))
    }

    /// Adds or changes a category. A new one goes last in its type, and so
    /// does one whose type changes, which lines forbid.
    pub fn save_income_category(&mut self, category: &Category) -> Result<()> {
        let mut new = category.clone();
        new.name = new.name.trim().to_string();
        if new.name.is_empty() {
            return Err(Error::invalid("name", "enter a name"));
        }
        if !new.kind.counts_as_choices().contains(&new.counts_as) {
            return Err(Error::invalid(
                "counts_as",
                "that doesn't go with this type",
            ));
        }
        let all = read_categories(self.conn())?;
        if all.iter().any(|c| {
            c.id != new.id && c.kind == new.kind && c.name.to_lowercase() == new.name.to_lowercase()
        }) {
            return Err(Error::invalid(
                "name",
                "there is already one with that name",
            ));
        }
        let old = all.iter().find(|c| c.id == new.id);
        if old.is_none_or(|o| o.kind != new.kind) {
            if old.is_some() && self.category_has_lines(new.id)? {
                return Err(Error::invalid(
                    "type",
                    "a category with lines keeps its type",
                ));
            }
            new.sort_order = 1 + all
                .iter()
                .filter(|c| c.kind == new.kind)
                .map(|c| c.sort_order)
                .max()
                .unwrap_or(0);
        }
        match old {
            Some(old) => {
                self.update_row(
                    "income_categories",
                    "id",
                    &new.id.to_string(),
                    &category_columns(old),
                    &category_columns(&new),
                )?;
                Ok(())
            }
            None => self.insert_row(
                "income_categories",
                "id",
                &new.id.to_string(),
                category_columns(&new),
            ),
        }
    }

    fn category_has_lines(&self, id: IncomeCategoryId) -> Result<bool> {
        Ok(read_lines(self.conn())?.iter().any(|l| l.category_id == id))
    }

    /// Moves a category one place up or down within its type.
    pub fn move_income_category(&mut self, id: IncomeCategoryId, up: bool) -> Result<()> {
        let all = read_categories(self.conn())?;
        let Some(found) = all.iter().find(|c| c.id == id) else {
            return Err(Error::not_found("income_categories", id.to_string()));
        };
        let mut kin: Vec<&Category> = all.iter().filter(|c| c.kind == found.kind).collect();
        let Some(at) = kin.iter().position(|c| c.id == id) else {
            return Ok(());
        };
        let to = if up {
            at.checked_sub(1)
        } else {
            Some(at + 1).filter(|to| *to < kin.len())
        };
        let Some(to) = to else { return Ok(()) };
        kin.swap(at, to);
        for (place, category) in (1i64..).zip(kin) {
            let mut new = category.clone();
            new.sort_order = place;
            self.update_row(
                "income_categories",
                "id",
                &new.id.to_string(),
                &category_columns(category),
                &category_columns(&new),
            )?;
        }
        Ok(())
    }

    /// Deletes a category that has no lines.
    pub fn delete_income_category(&mut self, id: IncomeCategoryId) -> Result<()> {
        if self.category_has_lines(id)? {
            return Err(Error::invalid(
                "category",
                "a category with lines can't be deleted",
            ));
        }
        self.soft_delete_row("income_categories", &id.to_string())
    }

    /// Creates the starting categories if there are none.
    pub fn add_starter_categories(&mut self) -> Result<()> {
        if !read_categories(self.conn())?.is_empty() {
            return Ok(());
        }
        let mut place = BTreeMap::new();
        for &(kind, name, counts_as, direction) in STARTERS {
            let next: &mut i64 = place.entry(kind).or_insert(0);
            *next += 1;
            let category = Category {
                id: IncomeCategoryId::new(),
                name: name.to_string(),
                kind,
                counts_as,
                direction,
                sort_order: *next,
            };
            self.insert_row(
                "income_categories",
                "id",
                &category.id.to_string(),
                category_columns(&category),
            )?;
        }
        Ok(())
    }

    /// The live lines that count in `year`, in the order added.
    pub(crate) fn income_lines_of(&self, year: i32) -> Result<Vec<Line>> {
        let mut found = read_lines(self.conn())?;
        found.retain(|l| l.year == year);
        Ok(found)
    }

    /// Adds or changes a line.
    pub fn save_income_line(&mut self, line: &Line) -> Result<()> {
        if !(1900..=2200).contains(&line.year) {
            return Err(Error::invalid("year", "that is not a year"));
        }
        if !in_range(line.amount) {
            return Err(Error::invalid("amount", "that amount is too large"));
        }
        if line.currency != Currency::CAD && line.currency != Currency::USD {
            return Err(Error::invalid("currency", "choose CAD or USD"));
        }
        if line
            .rate
            .is_some_and(|r| r <= Decimal::ZERO || !in_range(r))
        {
            return Err(Error::invalid("rate", "a rate must be more than 0"));
        }
        if self.category(line.category_id)?.is_none() {
            return Err(Error::invalid("category_id", "choose a category"));
        }
        let old = read_lines(self.conn())?
            .into_iter()
            .find(|l| l.id == line.id);
        match old {
            Some(old) => {
                self.update_row(
                    "income_lines",
                    "id",
                    &line.id.to_string(),
                    &line_columns(&old),
                    &line_columns(line),
                )?;
                Ok(())
            }
            None => self.insert_row(
                "income_lines",
                "id",
                &line.id.to_string(),
                line_columns(line),
            ),
        }
    }

    pub fn delete_income_line(&mut self, id: IncomeLineId) -> Result<()> {
        self.soft_delete_row("income_lines", &id.to_string())
    }
}

/// An amount in the currency asked for, and the rate that got it there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Converted {
    /// Signed like the line; `None` when there is no rate.
    pub amount: Option<Decimal>,
    /// `None` when nothing was converted, or there is no rate.
    pub rate: Option<Decimal>,
}

/// Converts lines into one currency (spec 036, "Converting currencies").
pub struct Converter<'a> {
    pub ledger: &'a Ledger,
    pub currency: Currency,
    /// The typed rate of each year that has one, else its average.
    pub year_rates: BTreeMap<i32, Decimal>,
}

impl Converter<'_> {
    /// The line's own rate; else, for a whole-year total, its year's rate;
    /// else the latest stored on or before its date.
    fn rate(&self, line: &Line) -> Option<Decimal> {
        line.rate
            .or_else(|| {
                line.whole_year
                    .then(|| self.year_rates.get(&line.year).copied())
                    .flatten()
            })
            .or_else(|| {
                self.ledger
                    .fx()
                    .rate(line.date, Currency::USD, Currency::CAD)
                    .map(|quote| quote.rate)
            })
    }

    pub fn convert(&self, line: &Line) -> Converted {
        if line.currency == self.currency {
            return Converted {
                amount: Some(line.amount),
                rate: None,
            };
        }
        let rate = self.rate(line);
        let amount = rate.and_then(|rate| {
            if self.currency == Currency::CAD {
                line.amount.checked_mul(rate)
            } else {
                line.amount.checked_div(rate)
            }
        });
        Converted {
            amount,
            rate: amount.and(rate),
        }
    }
}

/// The dates of USD payments with no rate of their own and none stored from
/// the [`LOOKBACK_DAYS`] up to them: the Bank's rate is to be fetched. A date
/// after `today` has no rate yet.
pub fn payment_dates_without_rate(db: &Db, today: NaiveDate) -> Result<BTreeSet<NaiveDate>> {
    let mut missing = BTreeSet::new();
    for line in lines(db)? {
        if line.currency != Currency::USD
            || line.whole_year
            || line.rate.is_some()
            || line.date > today
        {
            continue;
        }
        let recent = db
            .fx_rate_in_force(line.date, Currency::USD, Currency::CAD)?
            .is_some_and(|r| (line.date - r.date).num_days() <= LOOKBACK_DAYS as i64);
        if !recent {
            missing.insert(line.date);
        }
    }
    Ok(missing)
}

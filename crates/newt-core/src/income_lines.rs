//! Yearly lines (spec 036): categories, the lines filed under them, their
//! conversion between CAD and USD, and the categories a new list starts with.

use std::collections::BTreeMap;

use chrono::{Datelike, NaiveDate};
use rust_decimal::Decimal;

use crate::calc::Ledger;
use crate::db::{Columns, Db, Val, Writer};
use crate::error::{Error, Result};
use crate::goals::in_range;
use crate::ids::{IncomeCategoryId, IncomeLineId, IncomeSectionId};
use crate::money::{Currency, Money};
use crate::store::rows;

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

    /// What a category of this type can count as, `Nothing` always among them.
    /// For deductions, `Nothing` is a tax.
    pub fn counts_as_choices(self) -> &'static [CountsAs] {
        use CountsAs::{
            CapitalGains, Interest, NotTax, Nothing, Rent, RentalCost, RentalTax, Salary,
        };
        match self {
            CategoryType::Income => &[Salary, Interest, CapitalGains, Nothing],
            CategoryType::Rental => &[Rent, RentalCost, RentalTax, Nothing],
            CategoryType::Deductions => &[Nothing, NotTax],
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
    /// A deduction, such as insurance, that isn't part of total tax.
    NotTax,
    Nothing,
}

impl CountsAs {
    pub const ALL: [CountsAs; 8] = [
        CountsAs::Salary,
        CountsAs::Interest,
        CountsAs::CapitalGains,
        CountsAs::Rent,
        CountsAs::RentalCost,
        CountsAs::RentalTax,
        CountsAs::NotTax,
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
            CountsAs::NotTax => "not_tax",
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
    /// The last day it covers.
    pub date: NaiveDate,
    /// The first day it covers.
    pub from: NaiveDate,
    pub category_id: IncomeCategoryId,
    /// Money in is positive, money out negative.
    pub amount: Decimal,
    /// CAD or USD.
    pub currency: Currency,
    pub source: Option<String>,
    pub note: Option<String>,
    /// A total for the whole year, rather than a payment on its date.
    pub whole_year: bool,
    /// A row still to be filled in: its amount is 0 and nothing adds it up.
    pub blank: bool,
    /// The section it is in. Saved without one, it goes in its year's.
    pub section_id: Option<IncomeSectionId>,
}

/// Every live category, in type then list order.
pub fn categories(db: &Db) -> Result<Vec<Category>> {
    read_categories(db.conn())
}

fn read_categories(conn: &rusqlite::Connection) -> Result<Vec<Category>> {
    let mut found = rows(
        conn,
        "SELECT id, name, type, counts_as, direction, sort_order, not_tax
         FROM income_categories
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
            counts_as: if r.int(6)? != 0 {
                CountsAs::NotTax
            } else {
                CountsAs::parse(&r.text(3)?).ok_or_else(|| bad("counts_as"))?
            },
            direction: Direction::parse(&r.text(4)?).ok_or_else(|| bad("direction"))?,
            sort_order: r.int(5)?,
        })
    })
    .collect::<Result<Vec<_>>>()?;
    found.sort_by_key(|c| (c.kind, c.sort_order, c.id));
    Ok(found)
}

/// Every live line with an amount, oldest first by ID, so the last is the last
/// added.
pub fn lines(db: &Db) -> Result<Vec<Line>> {
    let mut found = read_lines(db.conn())?;
    found.retain(|l| !l.blank);
    Ok(found)
}

/// Every live line, the rows still to be filled in among them.
pub fn rows_of_lines(db: &Db) -> Result<Vec<Line>> {
    read_lines(db.conn())
}

fn read_lines(conn: &rusqlite::Connection) -> Result<Vec<Line>> {
    rows(
        conn,
        "SELECT id, year, date, category_id, amount, currency, source, note, whole_year, blank, from_date, section_id
         FROM income_lines WHERE deleted_at IS NULL ORDER BY id",
        [],
    )?
    .iter()
    .map(|r| {
        let year = r.int(1)?;
        let date: NaiveDate = r.parse(2)?;
        let whole_year = r.int(8)? != 0;
        let from = match r.opt_text(10)? {
            Some(_) => r.parse(10)?,
            None => first_day(date, whole_year),
        };
        Ok(Line {
            id: r.parse(0)?,
            year: i32::try_from(year)
                .map_err(|_| Error::Corrupt(format!("{year} is not a year")))?,
            date,
            from,
            category_id: r.parse(3)?,
            amount: r.decimal(4)?,
            currency: r.parse(5)?,
            source: r.opt_text(6)?,
            note: r.opt_text(7)?,
            whole_year,
            blank: r.int(9)? != 0,
            section_id: r.opt_text(11)?.map(|_| r.parse(11)).transpose()?,
        })
    })
    .collect()
}

/// The first day of a line that says only its last.
pub(crate) fn first_day(date: NaiveDate, whole_year: bool) -> NaiveDate {
    whole_year
        .then(|| NaiveDate::from_ymd_opt(date.year(), 1, 1))
        .flatten()
        .unwrap_or(date)
}

fn category_columns(c: &Category) -> Columns {
    vec![
        ("name", Val::text(&c.name)),
        ("type", Val::text(c.kind.name())),
        // The column's allowed values predate `not_tax`, which has its own.
        (
            "counts_as",
            Val::text(match c.counts_as {
                CountsAs::NotTax => CountsAs::Nothing.name(),
                other => other.name(),
            }),
        ),
        (
            "not_tax",
            Val::Int((c.counts_as == CountsAs::NotTax).into()),
        ),
        ("direction", Val::text(c.direction.name())),
        ("sort_order", Val::Int(c.sort_order)),
    ]
}

fn line_columns(l: &Line) -> Columns {
    vec![
        ("year", Val::Int(l.year.into())),
        ("date", Val::text(l.date)),
        ("from_date", Val::text(l.from)),
        ("category_id", Val::text(l.category_id)),
        ("amount", Val::text(l.amount.normalize())),
        ("currency", Val::text(l.currency)),
        ("source", Val::opt(l.source.as_deref())),
        ("note", Val::opt(l.note.as_deref())),
        ("whole_year", Val::Int(l.whole_year.into())),
        ("blank", Val::Int(l.blank.into())),
        ("section_id", Val::opt(l.section_id)),
    ]
}

/// The categories a list with none is given.
const STARTERS: &[(CategoryType, &str, CountsAs, Direction)] = {
    use CategoryType::{Deductions, Income, Rental, Saving, Spending};
    use CountsAs::{CapitalGains, Interest, NotTax, Nothing, Rent, RentalCost, RentalTax, Salary};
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
        (Deductions, "Benefits", NotTax, Out),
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
    pub(crate) fn category(&self, id: IncomeCategoryId) -> Result<Option<Category>> {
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

    /// The live lines with an amount in `section`, in the order added.
    pub(crate) fn income_lines_with_amounts(&self, section: IncomeSectionId) -> Result<Vec<Line>> {
        let mut found = self.income_lines_in(section)?;
        found.retain(|l| !l.blank);
        Ok(found)
    }

    /// Every live line of `section`, in the order added.
    pub(crate) fn income_lines_in(&self, section: IncomeSectionId) -> Result<Vec<Line>> {
        let mut found = read_lines(self.conn())?;
        found.retain(|l| l.section_id == Some(section));
        Ok(found)
    }

    /// Puts every line without a section in its year's.
    pub(crate) fn file_income_lines(&mut self) -> Result<()> {
        for line in read_lines(self.conn())? {
            if line.section_id.is_none() {
                let section = self.year_section(line.year)?;
                // Nothing else of the line changes, and none is checked, so
                // that this can't stop the file opening.
                self.update_row(
                    "income_lines",
                    "id",
                    &line.id.to_string(),
                    &vec![("section_id", Val::opt(None::<String>))],
                    &vec![("section_id", Val::text(section))],
                )?;
            }
        }
        Ok(())
    }

    /// A line's columns as stored. One from before lines had a first day has
    /// none, and saving it must write one even if it is the day worked out.
    fn stored_line_columns(&self, line: &Line) -> Result<Columns> {
        let unset: bool = self.conn().query_row(
            "SELECT from_date IS NULL FROM income_lines WHERE id = ?1",
            [line.id.to_string()],
            |r| r.get(0),
        )?;
        let mut columns = line_columns(line);
        if unset {
            for (name, value) in &mut columns {
                if *name == "from_date" {
                    *value = Val::opt(None::<String>);
                }
            }
        }
        Ok(columns)
    }

    /// Adds or changes a line.
    pub fn save_income_line(&mut self, line: &Line) -> Result<()> {
        let mut line = line.clone();
        if line.section_id.is_none() {
            line.section_id = Some(self.year_section(line.year)?);
        }
        let line = &line;
        if !(1900..=2200).contains(&line.year) {
            return Err(Error::invalid("year", "that is not a year"));
        }
        if !in_range(line.amount) {
            return Err(Error::invalid("amount", "that amount is too large"));
        }
        if line.currency != Currency::CAD && line.currency != Currency::USD {
            return Err(Error::invalid("currency", "choose CAD or USD"));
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
                    &self.stored_line_columns(&old)?,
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

/// Converts lines into one currency (spec 036, "Converting currencies").
pub struct Converter<'a> {
    pub ledger: &'a Ledger,
    pub currency: Currency,
    /// The typed rate of each year that has one, else its average.
    pub year_rates: BTreeMap<i32, Decimal>,
}

impl Converter<'_> {
    /// The line's year's rate, so every line of a year converts alike. Until
    /// that is known, the latest stored rate on or before its date.
    fn rate(&self, line: &Line) -> Option<Decimal> {
        self.year_rates.get(&line.year).copied().or_else(|| {
            self.ledger
                .fx()
                .rate(line.date, Currency::USD, Currency::CAD)
                .map(|quote| quote.rate)
        })
    }

    /// An amount of `year` that isn't a line, at that year's rate, else the
    /// latest one on or before `date`.
    pub fn convert_money(&self, year: i32, date: NaiveDate, amount: Money) -> Option<Decimal> {
        if amount.currency == self.currency {
            return Some(amount.amount);
        }
        let rate = self.year_rates.get(&year).copied().or_else(|| {
            self.ledger
                .fx()
                .rate(date, Currency::USD, Currency::CAD)
                .map(|quote| quote.rate)
        })?;
        if self.currency == Currency::CAD {
            amount.amount.checked_mul(rate)
        } else {
            amount.amount.checked_div(rate)
        }
    }

    /// Signed like the line; `None` when there is no rate.
    pub fn convert(&self, line: &Line) -> Option<Decimal> {
        if line.currency == self.currency {
            return Some(line.amount);
        }
        let rate = self.rate(line)?;
        if self.currency == Currency::CAD {
            line.amount.checked_mul(rate)
        } else {
            line.amount.checked_div(rate)
        }
    }
}

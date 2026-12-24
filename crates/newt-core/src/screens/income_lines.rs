//! The Money flow view of the Income screen (spec 036): the lines of one year,
//! the line form and the categories.

use std::collections::BTreeSet;

use chrono::{Datelike, NaiveDate};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};

use super::income::shown;
use super::*;
use crate::calc::Ledger;
use crate::db::Db;
use crate::ids::{IncomeCategoryId, IncomeLineId};
use crate::income::line_converter;
use crate::income_flow::{Flow, FlowTone, main_flow, rental_flow};
use crate::income_lines::{Category, CategoryType, CountsAs, Direction, Line, categories, lines};

/// The line form. The amount is positive; the category says which way the
/// money goes, unless `reversed`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct IncomeLineInput {
    /// Empty for a new line.
    pub id: String,
    pub year: String,
    pub date: String,
    pub category_id: String,
    pub amount: String,
    pub currency: String,
    pub rate: String,
    pub source: String,
    pub note: String,
    pub whole_year: bool,
    pub reversed: bool,
}

/// The category form.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct IncomeCategoryInput {
    /// Empty for a new category.
    pub id: String,
    pub name: String,
    pub kind: String,
    pub counts_as: String,
    pub direction: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct IncomeLineRow {
    pub category: String,
    pub type_label: String,
    /// In the category's usual direction, as are the converted amounts.
    pub amount: String,
    pub negative: bool,
    pub currency: String,
    /// The rate the line was converted with, or its own.
    pub rate: String,
    /// The rate isn't the line's own.
    pub rate_muted: bool,
    /// Empty when there is no rate.
    pub converted: String,
    pub date: String,
    pub source: String,
    pub note: String,
    pub form: IncomeLineInput,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct IncomeCategoryRow {
    pub form: IncomeCategoryInput,
    pub type_label: String,
    pub counts_as_label: String,
    /// The label of the box that reverses a line's direction.
    pub reverse_label: String,
    pub first: bool,
    pub last: bool,
    pub has_lines: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct IncomeChoice {
    pub value: String,
    pub label: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct IncomeTypeChoice {
    pub value: String,
    pub label: String,
    /// What a category of this type can count as.
    pub counts_as: Vec<IncomeChoice>,
}

/// One box of a money-flow diagram.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct IncomeBox {
    /// Unique within its diagram.
    pub id: String,
    pub name: String,
    /// From the left, starting at 0.
    pub column: u32,
    /// `source`, `deductions`, `saving`, `spending` or `balance`.
    pub tone: String,
    pub value: String,
    pub text: String,
}

/// A band between two boxes, as wide as its value.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct IncomeBand {
    pub from: String,
    pub to: String,
    pub tone: String,
    pub value: String,
    pub text: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct IncomeDiagram {
    pub boxes: Vec<IncomeBox>,
    pub bands: Vec<IncomeBand>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct IncomeLinesScreen {
    pub currency: String,
    /// The years that have lines, newest first.
    pub years: Vec<i32>,
    /// The year shown.
    pub year: Option<i32>,
    /// By type, then category, then date.
    pub rows: Vec<IncomeLineRow>,
    pub categories: Vec<IncomeCategoryRow>,
    pub types: Vec<IncomeTypeChoice>,
    /// The year's money flow without rental; `None` when there is nothing to
    /// draw or a line of it can't be converted.
    pub flow: Option<IncomeDiagram>,
    /// The same for rental alone.
    pub rental: Option<IncomeDiagram>,
    /// The form of a new line.
    pub blank: IncomeLineInput,
    /// One line when a line can't be converted.
    pub note: Option<String>,
}

fn type_label(kind: CategoryType) -> &'static str {
    match kind {
        CategoryType::Income => "Income",
        CategoryType::Deductions => "Deductions",
        CategoryType::Saving => "Saving",
        CategoryType::Spending => "Spending",
        CategoryType::Rental => "Rental",
    }
}

fn counts_as_label(counts_as: CountsAs) -> &'static str {
    match counts_as {
        CountsAs::Salary => "Salary",
        CountsAs::Interest => "Interest and dividends",
        CountsAs::CapitalGains => "Capital gains",
        CountsAs::Rent => "Rent",
        CountsAs::RentalCost => "Rental costs",
        CountsAs::RentalTax => "Rental tax",
        CountsAs::Nothing => "Nothing",
    }
}

fn category_form(c: &Category) -> IncomeCategoryInput {
    IncomeCategoryInput {
        id: c.id.to_string(),
        name: c.name.clone(),
        kind: c.kind.name().to_string(),
        counts_as: c.counts_as.name().to_string(),
        direction: c.direction.name().to_string(),
    }
}

fn line_form(line: &Line, category: &Category) -> IncomeLineInput {
    let usual = category.direction.apply(line.amount);
    IncomeLineInput {
        id: line.id.to_string(),
        year: line.year.to_string(),
        date: line.date.to_string(),
        category_id: line.category_id.to_string(),
        amount: usual.abs().normalize().to_string(),
        currency: line.currency.to_string(),
        rate: line
            .rate
            .map(|r| r.normalize().to_string())
            .unwrap_or_default(),
        source: line.source.clone().unwrap_or_default(),
        note: line.note.clone().unwrap_or_default(),
        whole_year: line.whole_year,
        reversed: usual < Decimal::ZERO,
    }
}

/// `exact` says nothing in it was converted, so cents are shown.
fn diagram(flow: Flow, exact: bool) -> IncomeDiagram {
    let tone = |tone: FlowTone| {
        match tone {
            FlowTone::Source => "source",
            FlowTone::Deductions => "deductions",
            FlowTone::Saving => "saving",
            FlowTone::Spending => "spending",
            FlowTone::Balance => "balance",
        }
        .to_string()
    };
    IncomeDiagram {
        boxes: flow
            .boxes
            .into_iter()
            .map(|b| IncomeBox {
                id: b.id,
                name: b.name,
                column: b.column,
                tone: tone(b.tone),
                value: b.value.normalize().to_string(),
                text: shown(b.value, exact),
            })
            .collect(),
        bands: flow
            .bands
            .into_iter()
            .map(|b| IncomeBand {
                from: b.from,
                to: b.to,
                tone: tone(b.tone),
                value: b.value.normalize().to_string(),
                text: shown(b.value, exact),
            })
            .collect(),
    }
}

/// The Money flow view: the lines of `year`, else of the newest year.
pub fn income_lines_screen(
    db: &Db,
    year: Option<i32>,
    today: NaiveDate,
) -> ScreenResult<IncomeLinesScreen> {
    let currency = dashboard_currency_code("display_currency", &dashboard_currency(db)?)?;
    let all_categories = categories(db)?;
    let all_lines = lines(db)?;
    let years: BTreeSet<i32> = all_lines.iter().map(|l| l.year).collect();
    let year = year
        .filter(|y| years.contains(y))
        .or_else(|| years.last().copied());
    let ledger = Ledger::load(db)?;
    let converter = line_converter(db, &ledger, currency)?;

    let mut found: Vec<(usize, &Line, &Category)> = all_lines
        .iter()
        .filter(|l| Some(l.year) == year)
        .filter_map(|line| {
            let at = all_categories
                .iter()
                .position(|c| c.id == line.category_id)?;
            Some((at, line, &all_categories[at]))
        })
        .collect();
    found.sort_by_key(|(at, line, _)| (*at, line.date, line.id));
    let mut unconverted = false;
    // The diagrams' amounts, without rental and rental alone: whether each can
    // be drawn, and whether any of it was converted.
    let mut amounts = Vec::new();
    let mut lacking = [false; 2];
    let mut exact = [true; 2];
    let rows = found
        .into_iter()
        .map(|(_, line, category)| {
            let usual = category.direction.apply(line.amount);
            let converted = converter.convert(line);
            unconverted |= converted.amount.is_none();
            let part = usize::from(category.kind == CategoryType::Rental);
            exact[part] &= line.currency == currency;
            match converted.amount {
                Some(amount) => amounts.push((category.id, amount)),
                None => lacking[part] = true,
            }
            IncomeLineRow {
                category: category.name.clone(),
                type_label: type_label(category.kind).to_string(),
                amount: shown(usual, true),
                negative: usual < Decimal::ZERO,
                currency: line.currency.to_string(),
                rate: line
                    .rate
                    .or(converted.rate)
                    .map(|r| r.normalize().to_string())
                    .unwrap_or_default(),
                rate_muted: line.rate.is_none(),
                converted: converted
                    .amount
                    .map(|v| shown(category.direction.apply(v), line.currency == currency))
                    .unwrap_or_default(),
                date: line.date.to_string(),
                source: line.source.clone().unwrap_or_default(),
                note: line.note.clone().unwrap_or_default(),
                form: line_form(line, category),
            }
        })
        .collect();
    let flow = main_flow(&all_categories, &amounts)
        .filter(|_| !lacking[0])
        .map(|f| diagram(f, exact[0]));
    let rental = rental_flow(&all_categories, &amounts)
        .filter(|_| !lacking[1])
        .map(|f| diagram(f, exact[1]));

    let category_rows = all_categories
        .iter()
        .map(|c| {
            let kin = || all_categories.iter().filter(|o| o.kind == c.kind);
            IncomeCategoryRow {
                form: category_form(c),
                type_label: type_label(c.kind).to_string(),
                counts_as_label: counts_as_label(c.counts_as).to_string(),
                reverse_label: match c.direction {
                    Direction::In => "Money out",
                    Direction::Out => "Money back",
                }
                .to_string(),
                first: kin().next().is_some_and(|o| o.id == c.id),
                last: kin().next_back().is_some_and(|o| o.id == c.id),
                has_lines: all_lines.iter().any(|l| l.category_id == c.id),
            }
        })
        .collect();
    let types = CategoryType::ALL
        .into_iter()
        .map(|kind| IncomeTypeChoice {
            value: kind.name().to_string(),
            label: type_label(kind).to_string(),
            counts_as: kind
                .counts_as_choices()
                .iter()
                .map(|&c| IncomeChoice {
                    value: c.name().to_string(),
                    label: counts_as_label(c).to_string(),
                })
                .collect(),
        })
        .collect();

    // A new line starts in the year and on the date of the last one added.
    let last = all_lines.last();
    let blank = IncomeLineInput {
        year: last.map_or(today.year(), |l| l.year).to_string(),
        date: last.map_or(today, |l| l.date).to_string(),
        currency: "CAD".to_string(),
        ..IncomeLineInput::default()
    };
    Ok(IncomeLinesScreen {
        currency: currency.to_string(),
        years: years.into_iter().rev().collect(),
        year,
        rows,
        categories: category_rows,
        types,
        flow,
        rental,
        blank,
        note: year
            .filter(|_| unconverted)
            .map(|year| format!("No USD to CAD rate for some lines of {year}.")),
    })
}

/// Creates the starting categories, when the first line is about to be added
/// to a list with none.
pub fn add_starter_categories(db: &mut Db) -> ScreenResult<()> {
    db.write(|w| w.add_starter_categories())?;
    Ok(())
}

fn optional_text(text: &str) -> Option<String> {
    Some(text.trim())
        .filter(|t| !t.is_empty())
        .map(str::to_string)
}

fn stale(what: &str) -> ScreenError {
    ScreenError::general(format!(
        "that {what} changed since you opened it: cancel and edit again"
    ))
}

/// Saves the line form. `shown` is the form as it was when editing started.
/// Returns the year the line counts in.
pub fn save_income_line(
    db: &mut Db,
    input: &IncomeLineInput,
    shown: Option<&IncomeLineInput>,
    today: NaiveDate,
) -> ScreenResult<i32> {
    let id: Option<IncomeLineId> = optional_id("id", &input.id)?;
    let all_categories = categories(db)?;
    if let Some(id) = id {
        let now = lines(db)?.into_iter().find(|l| l.id == id).and_then(|l| {
            let category = all_categories.iter().find(|c| c.id == l.category_id)?;
            Some(line_form(&l, category))
        });
        if now.is_none() || now.as_ref() != shown {
            return Err(stale("line"));
        }
    }
    let year: i32 = input
        .year
        .trim()
        .parse()
        .ok()
        .filter(|y| (1900..=today.year()).contains(y))
        .ok_or_else(|| ScreenError::field("year", "enter a year up to this one"))?;
    let date = if input.whole_year {
        NaiveDate::from_ymd_opt(year, 12, 31)
            .ok_or_else(|| ScreenError::field("year", "that is not a year"))?
    } else {
        parse_date("date", &input.date)?
    };
    let category_id: IncomeCategoryId = parse_id("category_id", &input.category_id)?;
    let category = all_categories
        .iter()
        .find(|c| c.id == category_id)
        .ok_or_else(|| ScreenError::field("category_id", "choose one from the list"))?;
    let amount = parse_amount("amount", &input.amount)?;
    if amount <= Decimal::ZERO {
        return Err(ScreenError::field("amount", "enter more than 0"));
    }
    if !crate::goals::in_range(amount) {
        return Err(ScreenError::field("amount", "that amount is too large"));
    }
    let amount = category.direction.apply(amount);
    let currency = dashboard_currency_code("currency", &input.currency)?;
    let rate = optional_amount("rate", &input.rate)?;
    if rate.is_some_and(|r| r <= Decimal::ZERO || !crate::goals::in_range(r)) {
        return Err(ScreenError::field("rate", "a rate must be more than 0"));
    }
    let line = Line {
        id: id.unwrap_or_default(),
        year,
        date,
        category_id,
        amount: if input.reversed { -amount } else { amount },
        currency,
        rate,
        source: optional_text(&input.source),
        note: optional_text(&input.note),
        whole_year: input.whole_year,
    };
    db.write(|w| w.save_income_line(&line))?;
    Ok(year)
}

pub fn delete_income_line(db: &mut Db, id: &str) -> ScreenResult<()> {
    let id: IncomeLineId = parse_id("id", id)?;
    db.write(|w| w.delete_income_line(id))?;
    Ok(())
}

/// Saves the category form. `shown` is the form as it was when editing
/// started.
pub fn save_income_category(
    db: &mut Db,
    input: &IncomeCategoryInput,
    shown: Option<&IncomeCategoryInput>,
) -> ScreenResult<()> {
    let id: Option<IncomeCategoryId> = optional_id("id", &input.id)?;
    let old = id.and_then(|id| categories(db).ok()?.into_iter().find(|c| c.id == id));
    if id.is_some() && (old.is_none() || old.as_ref().map(category_form).as_ref() != shown) {
        return Err(stale("category"));
    }
    let choose = |field: &str| ScreenError::field(field, "choose one from the list");
    let category = Category {
        id: id.unwrap_or_default(),
        name: input.name.clone(),
        kind: CategoryType::parse(&input.kind).ok_or_else(|| choose("kind"))?,
        counts_as: CountsAs::parse(&input.counts_as).ok_or_else(|| choose("counts_as"))?,
        direction: Direction::parse(&input.direction).ok_or_else(|| choose("direction"))?,
        sort_order: old.map_or(0, |c| c.sort_order),
    };
    db.write(|w| w.save_income_category(&category))?;
    Ok(())
}

pub fn move_income_category(db: &mut Db, id: &str, up: bool) -> ScreenResult<()> {
    let id: IncomeCategoryId = parse_id("id", id)?;
    db.write(|w| w.move_income_category(id, up))?;
    Ok(())
}

pub fn delete_income_category(db: &mut Db, id: &str) -> ScreenResult<()> {
    let id: IncomeCategoryId = parse_id("id", id)?;
    db.write(|w| w.delete_income_category(id))?;
    Ok(())
}

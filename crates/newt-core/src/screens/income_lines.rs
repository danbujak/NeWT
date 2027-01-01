//! The lines behind the Income screen (spec 036): the money-flow diagrams, the
//! one-page editor of a year's lines, and the categories.

use std::collections::BTreeSet;

use chrono::{Datelike, NaiveDate};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};

use super::income::shown;
use super::*;
use crate::calc::Ledger;
use crate::db::Db;
use crate::ids::{IncomeCategoryId, IncomeLineId};
use crate::income::{income_years, line_converter};
use crate::income_flow::{Flow, FlowTone, main_flow, rental_flow};
use crate::income_lines::{
    Category, CategoryType, CountsAs, Direction, Line, categories, lines, rows_of_lines,
};

/// One line as the year editor shows and sends it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct IncomeLineInput {
    /// Empty for a new line.
    pub id: String,
    /// The first day it covers; empty means the one day of `date`. Not read
    /// for a whole year.
    pub from: String,
    /// The last day it covers. Not read for a whole year, which is 1 January
    /// to 31 December.
    pub date: String,
    pub category_id: String,
    /// In the category's usual direction, so a minus is money going the other
    /// way. Empty keeps a row that has a source or note, to fill in later,
    /// and removes any other.
    pub amount: String,
    pub currency: String,
    pub source: String,
    pub note: String,
    pub whole_year: bool,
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
pub struct IncomeCategoryRow {
    pub form: IncomeCategoryInput,
    pub type_label: String,
    pub counts_as_label: String,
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

/// The Money flow view.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct IncomeLinesScreen {
    pub currency: String,
    /// The years that have lines, newest first.
    pub years: Vec<i32>,
    /// The year shown.
    pub year: Option<i32>,
    /// The year's money flow without rental; `None` when there is nothing to
    /// draw or a line of it can't be converted.
    pub flow: Option<IncomeDiagram>,
    /// The same for rental alone.
    pub rental: Option<IncomeDiagram>,
    /// One line when a line can't be converted.
    pub note: Option<String>,
}

/// What the year before had in one category.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct IncomePrevious {
    pub category_id: String,
    /// Such as `1,000 CAD`, or one amount per currency joined by `+`.
    pub text: String,
    /// The currency a new line of this category starts in.
    pub currency: String,
}

/// The total of one type's lines, in the display currency.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct IncomeSectionTotal {
    pub kind: String,
    /// Empty when there are no lines or one can't be converted.
    pub text: String,
}

/// The one-page editor of a year's lines.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct IncomeEditor {
    pub year: i32,
    pub so_far: bool,
    /// The Years table shows the year's typed figures, not these lines.
    pub typed: bool,
    /// By category, then date.
    pub lines: Vec<IncomeLineInput>,
    /// For each of `lines`, what to show of the year before beside it.
    pub before: Vec<String>,
    /// The year before's rows with no amounts, offered to a year with none.
    pub copy: Vec<IncomeLineInput>,
    /// For each of `copy`, what to show of the year before beside it.
    pub copy_before: Vec<String>,
    pub previous_year: i32,
    pub previous: Vec<IncomePrevious>,
    pub categories: Vec<IncomeCategoryRow>,
    pub types: Vec<IncomeTypeChoice>,
    pub totals: Vec<IncomeSectionTotal>,
    /// The date a new payment starts on.
    pub payment_date: String,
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
        CountsAs::NotTax => "Not tax",
        CountsAs::Nothing => "Nothing",
    }
}

/// A deduction that counts as nothing else is a tax.
fn choice_label(kind: CategoryType, counts_as: CountsAs) -> &'static str {
    match (kind, counts_as) {
        (CategoryType::Deductions, CountsAs::Nothing) => "Tax",
        _ => counts_as_label(counts_as),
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

/// Grouped like other figures, but never rounded.
fn typed_amount(amount: Decimal) -> String {
    if amount.normalize().scale() > 2 {
        amount.normalize().to_string()
    } else {
        shown(amount, true)
    }
}

fn line_form(line: &Line, category: &Category) -> IncomeLineInput {
    IncomeLineInput {
        id: line.id.to_string(),
        from: line.from.to_string(),
        date: line.date.to_string(),
        category_id: line.category_id.to_string(),
        amount: if line.blank {
            String::new()
        } else if line.amount.is_zero() {
            "0".to_string()
        } else {
            typed_amount(category.direction.apply(line.amount))
        },
        currency: line.currency.to_string(),
        source: line.source.clone().unwrap_or_default(),
        note: line.note.clone().unwrap_or_default(),
        whole_year: line.whole_year,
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

/// The Money flow view: the diagrams of `year`, else of the newest year.
pub fn income_lines_screen(db: &Db, year: Option<i32>) -> ScreenResult<IncomeLinesScreen> {
    let currency = dashboard_currency_code("display_currency", &dashboard_currency(db)?)?;
    let all_categories = categories(db)?;
    let all_lines = lines(db)?;
    let years: BTreeSet<i32> = all_lines.iter().map(|l| l.year).collect();
    let year = year
        .filter(|y| years.contains(y))
        .or_else(|| years.last().copied());
    let ledger = Ledger::load(db)?;
    let converter = line_converter(db, &ledger, currency)?;

    let mut unconverted = false;
    // The diagrams' amounts, without rental and rental alone: whether each can
    // be drawn, and whether any of it was converted.
    let mut amounts = Vec::new();
    let mut lacking = [false; 2];
    let mut exact = [true; 2];
    for line in all_lines.iter().filter(|l| Some(l.year) == year) {
        let Some(category) = all_categories.iter().find(|c| c.id == line.category_id) else {
            continue;
        };
        let converted = converter.convert(line);
        unconverted |= converted.is_none();
        let part = usize::from(category.kind == CategoryType::Rental);
        exact[part] &= line.currency == currency;
        match converted {
            Some(amount) => amounts.push((category.id, amount)),
            None => lacking[part] = true,
        }
    }
    let flow = main_flow(&all_categories, &amounts)
        .filter(|_| !lacking[0])
        .map(|f| diagram(f, exact[0]));
    let rental = rental_flow(&all_categories, &amounts)
        .filter(|_| !lacking[1])
        .map(|f| diagram(f, exact[1]));

    Ok(IncomeLinesScreen {
        currency: currency.to_string(),
        years: years.into_iter().rev().collect(),
        year,
        flow,
        rental,
        note: year
            .filter(|_| unconverted)
            .map(|year| format!("No USD to CAD rate for some lines of {year}.")),
    })
}

fn category_rows(all_categories: &[Category], all_lines: &[Line]) -> Vec<IncomeCategoryRow> {
    all_categories
        .iter()
        .map(|c| {
            let kin = || all_categories.iter().filter(|o| o.kind == c.kind);
            IncomeCategoryRow {
                form: category_form(c),
                type_label: type_label(c.kind).to_string(),
                counts_as_label: choice_label(c.kind, c.counts_as).to_string(),
                first: kin().next().is_some_and(|o| o.id == c.id),
                last: kin().next_back().is_some_and(|o| o.id == c.id),
                has_lines: all_lines.iter().any(|l| l.category_id == c.id),
            }
        })
        .collect()
}

fn type_choices() -> Vec<IncomeTypeChoice> {
    CategoryType::ALL
        .into_iter()
        .map(|kind| IncomeTypeChoice {
            value: kind.name().to_string(),
            label: type_label(kind).to_string(),
            counts_as: kind
                .counts_as_choices()
                .iter()
                .map(|&c| IncomeChoice {
                    value: c.name().to_string(),
                    label: choice_label(kind, c).to_string(),
                })
                .collect(),
        })
        .collect()
}

/// Such as `1,000 CAD`, or one amount per currency joined by `+`.
fn summed<'a>(category: &Category, found: impl Iterator<Item = &'a Line>) -> Option<String> {
    let mut sums: Vec<(Currency, Decimal)> = Vec::new();
    for line in found {
        let amount = if line.amount.is_zero() {
            Decimal::ZERO
        } else {
            category.direction.apply(line.amount)
        };
        match sums.iter_mut().find(|(c, _)| *c == line.currency) {
            Some((_, sum)) => *sum += amount,
            None => sums.push((line.currency, amount)),
        }
    }
    let text: Vec<String> = sums
        .into_iter()
        .map(|(currency, sum)| format!("{} {currency}", shown(sum, true)))
        .collect();
    (!text.is_empty()).then(|| text.join(" + "))
}

/// What `year` had in each category.
fn previous(all_categories: &[Category], all_lines: &[Line], year: i32) -> Vec<IncomePrevious> {
    all_categories
        .iter()
        .filter_map(|category| {
            let found = || {
                all_lines
                    .iter()
                    .filter(|l| l.year == year && l.category_id == category.id)
            };
            Some(IncomePrevious {
                category_id: category.id.to_string(),
                text: summed(category, found())?,
                currency: found().next()?.currency.to_string(),
            })
        })
        .collect()
}

/// `text` with each whole number in it that is `from` or the year after moved on
/// by `by`, or dropped when `by` is `None`.
fn with_years(text: &str, from: i32, by: Option<i32>) -> String {
    let mut out = String::new();
    let mut rest = text;
    while !rest.is_empty() {
        let digits = rest.starts_with(|c: char| c.is_ascii_digit());
        let end = rest
            .find(|c: char| c.is_ascii_digit() != digits)
            .unwrap_or(rest.len());
        let (run, after) = rest.split_at(end);
        match run.parse::<i32>() {
            Ok(year) if digits && run.len() == 4 && (year == from || year == from + 1) => {
                if let Some(by) = by {
                    out.push_str(&(year + by).to_string());
                }
            }
            _ => out.push_str(run),
        }
        rest = after;
    }
    out
}

/// What a row of `year` is for, so that it can be found in another year: its
/// own year and the next, such as a tax return's, don't count.
fn described(source: Option<&str>, note: Option<&str>, year: i32) -> (String, String) {
    let plain =
        |text: Option<&str>| with_years(&text.unwrap_or_default().to_lowercase(), year, None);
    (plain(source), plain(note))
}

fn key_of(line: &Line) -> (String, String) {
    described(line.source.as_deref(), line.note.as_deref(), line.year)
}

/// Beside each row of a year, the year before's amount for the same thing. A
/// category whose earlier amounts don't all match a row shows its total on its
/// first row instead.
fn before(
    all_categories: &[Category],
    all_lines: &[Line],
    rows: &[(&Line, &Category)],
    year: i32,
) -> Vec<String> {
    let mut found = vec![String::new(); rows.len()];
    for category in all_categories {
        let earlier: Vec<&Line> = all_lines
            .iter()
            .filter(|l| !l.blank && l.year == year && l.category_id == category.id)
            .collect();
        let here: Vec<usize> = (0..rows.len())
            .filter(|&at| rows[at].1.id == category.id)
            .collect();
        let matched = earlier
            .iter()
            .all(|l| here.iter().any(|&at| key_of(rows[at].0) == key_of(l)));
        if !matched {
            if let Some(&first) = here.first() {
                found[first] = summed(category, earlier.iter().copied()).unwrap_or_default();
            }
            continue;
        }
        let mut seen = BTreeSet::new();
        for &at in &here {
            let key = key_of(rows[at].0);
            if seen.insert(key.clone()) {
                let same = earlier.iter().copied().filter(|l| key_of(l) == key);
                found[at] = summed(category, same).unwrap_or_default();
            }
        }
    }
    found
}

/// The year before's described rows, with no amounts, for a year with none, and
/// what to show beside each.
fn copied(
    all_categories: &[Category],
    every_row: &[Line],
    all_lines: &[Line],
    year: i32,
) -> (Vec<IncomeLineInput>, Vec<String>) {
    let mut from = ordered(all_categories, every_row, year - 1);
    from.retain(|(line, _)| line.source.is_some() || line.note.is_some());
    let beside = before(all_categories, all_lines, &from, year - 1);
    let rows = from
        .into_iter()
        .map(|(line, category)| {
            // The same day a year on; 29 February becomes the 28th.
            let later = |d: NaiveDate| d.checked_add_months(chrono::Months::new(12)).unwrap_or(d);
            let form = line_form(line, category);
            IncomeLineInput {
                id: String::new(),
                from: later(line.from).to_string(),
                date: later(line.date).to_string(),
                amount: String::new(),
                // "2030 tax return" becomes "2031 tax return".
                note: with_years(&form.note, year - 1, Some(1)),
                ..form
            }
        })
        .collect();
    (rows, beside)
}

/// The rows of one year in the editor's order.
fn ordered<'a>(
    all_categories: &'a [Category],
    all_lines: &'a [Line],
    year: i32,
) -> Vec<(&'a Line, &'a Category)> {
    let mut found: Vec<(usize, &Line, &Category)> = all_lines
        .iter()
        .filter(|l| l.year == year)
        .filter_map(|line| {
            let at = all_categories
                .iter()
                .position(|c| c.id == line.category_id)?;
            Some((at, line, &all_categories[at]))
        })
        .collect();
    found.sort_by_key(|(at, line, _)| (*at, line.date, line.id));
    found.into_iter().map(|(_, l, c)| (l, c)).collect()
}

/// The lines of one year as the editor shows them.
fn year_forms(all_categories: &[Category], all_lines: &[Line], year: i32) -> Vec<IncomeLineInput> {
    ordered(all_categories, all_lines, year)
        .into_iter()
        .map(|(line, category)| line_form(line, category))
        .collect()
}

/// The totals by type of lines being typed. A line that is empty or can't be
/// read is left out. Rental has none, as its lines aren't alike.
pub fn income_year_totals(
    db: &Db,
    year: i32,
    inputs: &[IncomeLineInput],
) -> ScreenResult<Vec<IncomeSectionTotal>> {
    let currency = dashboard_currency_code("display_currency", &dashboard_currency(db)?)?;
    let all_categories = categories(db)?;
    let ledger = Ledger::load(db)?;
    let converter = line_converter(db, &ledger, currency)?;
    let read: Vec<(Line, &Category)> = inputs
        .iter()
        .filter_map(|input| {
            let line = checked_line(input, year, &all_categories).ok()??;
            if line.blank {
                return None;
            }
            let category = all_categories.iter().find(|c| c.id == line.category_id)?;
            Some((line, category))
        })
        .collect();
    Ok(CategoryType::ALL
        .into_iter()
        .filter(|&kind| kind != CategoryType::Rental)
        .map(|kind| {
            let mut sum = None;
            let mut lacking = false;
            let mut exact = true;
            for (line, _) in read.iter().filter(|(_, c)| c.kind == kind) {
                exact &= line.currency == currency;
                match converter.convert(line) {
                    Some(amount) => {
                        // Money in is positive; the other types are money out.
                        let amount = if kind == CategoryType::Income {
                            amount
                        } else {
                            -amount
                        };
                        sum = Some(sum.unwrap_or(Decimal::ZERO) + amount);
                    }
                    None => lacking = true,
                }
            }
            IncomeSectionTotal {
                kind: kind.name().to_string(),
                text: sum
                    .filter(|_| !lacking)
                    .map(|v| format!("{} {currency}", shown(v, exact)))
                    .unwrap_or_default(),
            }
        })
        .collect())
}

/// The editor of the lines of `year`.
pub fn income_year_editor(db: &Db, year: i32, today: NaiveDate) -> ScreenResult<IncomeEditor> {
    check_year(year, today)?;
    let all_categories = categories(db)?;
    let every_row = rows_of_lines(db)?;
    let all_lines = lines(db)?;
    let forms = year_forms(&all_categories, &every_row, year);
    let beside = before(
        &all_categories,
        &all_lines,
        &ordered(&all_categories, &every_row, year),
        year - 1,
    );
    let (copy, copy_before) = if forms.is_empty() {
        copied(&all_categories, &every_row, &all_lines, year)
    } else {
        Default::default()
    };
    Ok(IncomeEditor {
        year,
        so_far: year == today.year(),
        typed: income_years(db)?
            .iter()
            .any(|y| y.year == year && y.is_typed()),
        totals: income_year_totals(db, year, &forms)?,
        lines: forms,
        before: beside,
        copy,
        copy_before,
        previous_year: year - 1,
        previous: previous(&all_categories, &all_lines, year - 1),
        categories: category_rows(&all_categories, &every_row),
        types: type_choices(),
        payment_date: if year == today.year() {
            today.to_string()
        } else {
            format!("{year}-12-31")
        },
    })
}

fn check_year(year: i32, today: NaiveDate) -> ScreenResult<()> {
    if (1900..=today.year()).contains(&year) {
        Ok(())
    } else {
        Err(ScreenError::field("year", "enter a year up to this one"))
    }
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

/// Reads one line of the editor. With an empty amount it is a row to fill in
/// later if it says what it is for, else `None`.
fn checked_line(
    input: &IncomeLineInput,
    year: i32,
    all_categories: &[Category],
) -> ScreenResult<Option<Line>> {
    let blank = input.amount.trim().is_empty();
    if blank && input.source.trim().is_empty() && input.note.trim().is_empty() {
        return Ok(None);
    }
    let id: Option<IncomeLineId> = optional_id("id", &input.id)?;
    let (from, date) = if input.whole_year {
        let day = |month, day| {
            NaiveDate::from_ymd_opt(year, month, day)
                .ok_or_else(|| ScreenError::field("year", "that is not a year"))
        };
        (day(1, 1)?, day(12, 31)?)
    } else {
        let date = parse_date("date", &input.date)?;
        let from = if input.from.trim().is_empty() {
            date
        } else {
            parse_date("from", &input.from)?
        };
        if from > date {
            return Err(ScreenError::field("from", "starts after it ends"));
        }
        (from, date)
    };
    let category_id: IncomeCategoryId = parse_id("category_id", &input.category_id)?;
    let category = all_categories
        .iter()
        .find(|c| c.id == category_id)
        .ok_or_else(|| ScreenError::field("category_id", "choose one from the list"))?;
    // 0 says there was nothing, unlike a row not filled in yet.
    let amount = if blank {
        Decimal::ZERO
    } else {
        parse_amount("amount", &input.amount)?
    };
    if !crate::goals::in_range(amount) {
        return Err(ScreenError::field("amount", "that amount is too large"));
    }
    let currency = dashboard_currency_code("currency", &input.currency)?;
    Ok(Some(Line {
        id: id.unwrap_or_default(),
        year,
        date,
        from,
        category_id,
        amount: if amount.is_zero() {
            Decimal::ZERO
        } else {
            category.direction.apply(amount)
        },
        currency,
        source: optional_text(&input.source),
        note: optional_text(&input.note),
        whole_year: input.whole_year,
        blank,
    }))
}

/// Saves the editor in one write. `shown` is the lines as they were when it
/// was opened; a line left as shown isn't written, and one emptied is deleted.
/// An error names the line by its place in `inputs`, such as `2.amount`.
pub fn save_income_year_lines(
    db: &mut Db,
    year: i32,
    inputs: &[IncomeLineInput],
    shown: &[IncomeLineInput],
    today: NaiveDate,
) -> ScreenResult<()> {
    check_year(year, today)?;
    let all_categories = categories(db)?;
    let now = year_forms(&all_categories, &rows_of_lines(db)?, year);
    let by_id = |forms: &[IncomeLineInput]| {
        forms
            .iter()
            .filter(|f| !f.id.is_empty())
            .map(|f| (f.id.clone(), f.clone()))
            .collect::<std::collections::BTreeMap<_, _>>()
    };
    if by_id(&now) != by_id(shown) {
        return Err(stale("year"));
    }
    if inputs
        .iter()
        .any(|i| !i.id.is_empty() && shown.iter().all(|s| s.id != i.id))
    {
        return Err(stale("year"));
    }
    let mut changed = Vec::new();
    let mut deleted = Vec::new();
    for (at, input) in inputs.iter().enumerate() {
        if !input.id.is_empty() && shown.contains(input) {
            continue;
        }
        let line = checked_line(input, year, &all_categories).map_err(|mut e| {
            e.field = e.field.map(|field| format!("{at}.{field}"));
            e
        })?;
        match line {
            Some(line) => changed.push(line),
            None => {
                if let Some(id) = optional_id::<IncomeLineId>("id", &input.id)? {
                    deleted.push(id);
                }
            }
        }
    }
    db.write(|w| {
        changed.iter().try_for_each(|l| w.save_income_line(l))?;
        deleted.iter().try_for_each(|&id| w.delete_income_line(id))
    })?;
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

//! The lines behind the Income screen (spec 036): the money-flow diagrams, the
//! one-page editor of a year's lines, and the categories.

use chrono::{Datelike, NaiveDate};
use rust_decimal::{Decimal, RoundingStrategy};
use serde::{Deserialize, Serialize};

use super::income::shown;
use super::*;
use crate::bank_change::{self, Found, Typed, balances};
use crate::calc::Ledger;
use crate::db::Db;
use crate::ids::{IncomeCategoryId, IncomeLineId, IncomeSectionId};
use crate::income::{income_years, line_converter};
use crate::income_flow::{Flow, FlowTone, left_over, main_flow, rental_flow};
use crate::income_lines::{
    Category, CategoryType, Converter, CountsAs, Direction, Line, categories, lines, rows_of_lines,
};
use crate::income_sections::{Section, counted_over, moved, sections, year_period};

/// A section's name and period, as its form shows and sends them.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct IncomeSectionInput {
    /// Empty for a new section.
    pub id: String,
    pub name: String,
    pub from: String,
    pub to: String,
    /// Whether the Years table and charts add it up.
    pub counted: bool,
}

/// One line as the section editor shows and sends it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct IncomeLineInput {
    /// Empty for a new line.
    pub id: String,
    /// The first day it covers; empty means the one day of `date`. Not read
    /// for a whole period.
    pub from: String,
    /// The last day it covers. Not read for a whole period, which is the
    /// section's.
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
    /// Its share of the middle box (all that came in), such as `12.5%`.
    pub percent: String,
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
    /// Its share of the middle box (all that came in), such as `12.5%`.
    pub percent: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct IncomeDiagram {
    pub boxes: Vec<IncomeBox>,
    pub bands: Vec<IncomeBand>,
}

/// What is typed about a section's bank balances, as its form shows and sends
/// it. An empty amount means not typed.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct IncomeBankInput {
    pub change: String,
    pub change_currency: String,
    pub refund: String,
    pub refund_currency: String,
}

/// One figure of the bank change's working, in the display currency.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct IncomeBankRow {
    pub label: String,
    pub text: String,
    /// Of the Income box, as on the diagram.
    pub percent: String,
}

/// The balances used for one account, in its own currency.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct IncomeBankAccount {
    pub name: String,
    pub start: String,
    pub start_text: String,
    pub end: String,
    pub end_text: String,
}

/// "Change in bank balance" under the money flow.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct IncomeBank {
    pub form: IncomeBankInput,
    /// Empty when the change isn't known, so nothing is split out.
    pub rows: Vec<IncomeBankRow>,
    /// One line saying why the change isn't known.
    pub note: Option<String>,
    /// Where the change came from: typed, or balances of these dates.
    pub basis: Option<String>,
    /// The accounts the balances came from; empty when the change is typed.
    pub accounts: Vec<IncomeBankAccount>,
}

/// The Money flow view.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct IncomeLinesScreen {
    pub currency: String,
    /// The sections that have amounts, the latest first.
    pub sections: Vec<IncomeChoice>,
    /// The ID of the section shown.
    pub section: Option<String>,
    /// Its name.
    pub name: Option<String>,
    /// The section's money flow without rental; `None` when there is nothing to
    /// draw or a line of it can't be converted.
    pub flow: Option<IncomeDiagram>,
    /// The same for rental alone.
    pub rental: Option<IncomeDiagram>,
    /// Present with `flow`.
    pub bank: Option<IncomeBank>,
    /// One line when a line can't be converted.
    pub note: Option<String>,
}

/// The currency an earlier section used in one category, for its new rows.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct IncomePrevious {
    pub category_id: String,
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

/// The one-page editor of a section's lines.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct IncomeEditor {
    /// Every section, the latest first.
    pub sections: Vec<IncomeChoice>,
    /// The one shown; `None` before the first is made.
    pub section: Option<IncomeSectionInput>,
    /// The year its lines count in.
    pub year: i32,
    /// Whether it covers 1 January to 31 December.
    pub whole_year: bool,
    /// The counted section that has some of the same days, when this one
    /// isn't counted.
    pub counted_by: Option<String>,
    /// The Years table shows the year's typed figures, not these lines.
    pub typed: bool,
    /// By category, then date.
    pub lines: Vec<IncomeLineInput>,
    pub previous: Vec<IncomePrevious>,
    pub categories: Vec<IncomeCategoryRow>,
    pub types: Vec<IncomeTypeChoice>,
    pub totals: Vec<IncomeSectionTotal>,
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

/// `value` as a share of `whole`, to one decimal.
fn share(value: Decimal, whole: Decimal) -> String {
    let percent = value
        .checked_div(whole)
        .unwrap_or_default()
        .saturating_mul(Decimal::ONE_HUNDRED)
        .round_dp_with_strategy(1, RoundingStrategy::MidpointAwayFromZero)
        .normalize();
    if percent.is_zero() && !value.is_zero() {
        "<0.1%".to_string()
    } else {
        format!("{percent}%")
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
    // The Income or Rental income box, alone in column 1.
    let whole = flow
        .boxes
        .iter()
        .find(|b| b.column == 1)
        .map_or(Decimal::ZERO, |b| b.value);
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
                percent: share(b.value, whole),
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
                percent: share(b.value, whole),
            })
            .collect(),
    }
}

/// The Money flow view: the diagrams of `section`, else of the latest one with
/// amounts. Every section is listed, as in the editor, so that the switch is
/// the same on both.
pub fn income_lines_screen(
    db: &Db,
    section: Option<&str>,
    today: NaiveDate,
) -> ScreenResult<IncomeLinesScreen> {
    let currency = dashboard_currency_code("display_currency", &dashboard_currency(db)?)?;
    let all_categories = categories(db)?;
    let all_lines = lines(db)?;
    let all = sections(db)?;
    let has_lines = |s: &&Section| all_lines.iter().any(|l| l.section_id == Some(s.id));
    let shown = all
        .iter()
        .find(|s| Some(s.id.to_string().as_str()) == section)
        .or_else(|| all.iter().find(has_lines))
        .or_else(|| all.first());
    let ledger = Ledger::load(db)?;
    let converter = line_converter(db, &ledger, currency)?;

    let mut unconverted = false;
    // The diagrams' amounts, without rental and rental alone: whether each can
    // be drawn, and whether any of it was converted.
    let mut amounts = Vec::new();
    let mut lacking = [false; 2];
    let mut exact = [true; 2];
    for line in all_lines
        .iter()
        .filter(|l| shown.is_some_and(|s| l.section_id == Some(s.id)))
    {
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
    let typed = bank_change::typed(db)?;
    // Rent and rental costs go through the bank too, and have their own
    // diagram.
    let rental_cash = (!lacking[1]).then(|| {
        amounts
            .iter()
            .filter(|(id, _)| {
                all_categories
                    .iter()
                    .any(|c| c.id == *id && c.kind == CategoryType::Rental)
            })
            .fold(Decimal::ZERO, |sum, (_, v)| sum.saturating_add(*v))
    });
    let bank = shown
        .filter(|_| !lacking[0])
        .zip(left_over(&all_categories, &amounts))
        .map(|(section, left)| {
            let typed = typed.get(&section.id).copied().unwrap_or_default();
            bank_view(
                &ledger,
                &converter,
                section,
                typed,
                left,
                rental_cash,
                today,
            )
        });
    let kept = bank.as_ref().and_then(|b| b.kept);
    // Cents are shown only when nothing was converted.
    exact[0] &= bank
        .as_ref()
        .is_none_or(|b| b.kept.is_none() || !b.converted);
    let flow = main_flow(&all_categories, &amounts, kept)
        .filter(|_| !lacking[0])
        .map(|f| diagram(f, exact[0]));
    // The working's percentages are of the Income box, as the diagram's are.
    let income = flow
        .as_ref()
        .and_then(|f| f.boxes.iter().find(|b| b.column == 1))
        .and_then(|b| b.value.parse::<Decimal>().ok())
        .unwrap_or_default();
    let bank = bank.map(|mut bank| {
        for (row, &value) in bank.view.rows.iter_mut().zip(&bank.values) {
            row.percent = share(value, income);
        }
        bank
    });
    let rental = rental_flow(&all_categories, &amounts)
        .filter(|_| !lacking[1])
        .map(|f| diagram(f, exact[1]));

    Ok(IncomeLinesScreen {
        currency: currency.to_string(),
        section: shown.map(|s| s.id.to_string()),
        name: shown.map(|s| s.name.clone()),
        bank: bank.filter(|_| flow.is_some()).map(|b| b.view),
        flow,
        rental,
        note: shown
            .filter(|_| unconverted)
            .map(|s| format!("No USD to CAD rate for some lines of {}.", s.name)),
        sections: choices(&all),
    })
}

struct BankView {
    view: IncomeBank,
    /// The figure behind each of the view's rows.
    values: Vec<Decimal>,
    /// How much of what is left over the bank accounts for.
    kept: Option<Decimal>,
    converted: bool,
}

fn bank_form(typed: Typed, currency: Currency) -> IncomeBankInput {
    let amount = |m: Option<Money>| m.map(|m| typed_amount(m.amount)).unwrap_or_default();
    let code = |m: Option<Money>| m.map_or(currency, |m| m.currency).to_string();
    IncomeBankInput {
        change: amount(typed.change),
        change_currency: code(typed.change),
        refund: amount(typed.refund),
        refund_currency: code(typed.refund),
    }
}

/// The working under the diagram: the change typed, else worked out from the
/// accounts, less the refund typed.
fn bank_view(
    ledger: &Ledger,
    converter: &Converter<'_>,
    section: &Section,
    typed: Typed,
    left: Decimal,
    rental_cash: Option<Decimal>,
    today: NaiveDate,
) -> BankView {
    let mut note;
    let mut basis = None;
    let mut accounts = Vec::new();
    let mut converted = false;
    let mut convert = |amount: Money| {
        converted |= amount.currency != converter.currency;
        converter.convert_money(section.year(), section.to, amount)
    };
    let no_rate = "No USD to CAD rate to convert the bank balances.";
    let change = match typed.change {
        Some(change) => {
            basis = Some("Typed by you.".to_string());
            let change = convert(change);
            note = change.is_none().then(|| no_rate.to_string());
            change
        }
        None => {
            let found = balances(ledger, section.from, section.to, today);
            note = match &found {
                Found::Accounts(_) => None,
                Found::NoAccounts => Some(
                    "No checking or credit card account to work the bank change out from."
                        .to_string(),
                ),
                Found::Missing(names) => Some(format!(
                    "No balance near the start or end of {} for {}.",
                    section.name,
                    names.join(", ")
                )),
                Found::NothingRecorded => Some(format!(
                    "No balances recorded during {} to work the bank change out from.",
                    section.name
                )),
            };
            let total = found.change().and_then(|by_currency| {
                by_currency
                    .into_iter()
                    .try_fold(Decimal::ZERO, |sum, (currency, value)| {
                        sum.checked_add(convert(Money::new(value, currency))?)
                    })
            });
            if let Found::Accounts(found) = found {
                note = total.is_none().then(|| no_rate.to_string());
                let first = found.iter().map(|a| a.start).min();
                let last = found.iter().map(|a| a.end).max();
                basis = first
                    .zip(last)
                    .map(|(first, last)| format!("From balances dated {first} to {last}."));
                accounts = found.into_iter().map(bank_account).collect();
            }
            total
        }
    };
    let refund = typed.refund.and_then(&mut convert);
    if typed.refund.is_some() && refund.is_none() {
        note = Some(no_rate.to_string());
    }
    // A refund that can't be converted would leave the split wrong.
    let change = change.filter(|_| typed.refund.is_none() || refund.is_some());
    if rental_cash.is_none() {
        note = Some("No USD to CAD rate for some rental lines.".to_string());
    }
    let change = change.filter(|_| rental_cash.is_some());
    let rental = rental_cash
        .unwrap_or_default()
        .round_dp_with_strategy(2, RoundingStrategy::MidpointAwayFromZero);
    let kept = change.map(|change| change - refund.unwrap_or_default() - rental);
    let mut rows = Vec::new();
    let mut values = Vec::new();
    if let Some((change, kept)) = change.zip(kept) {
        let cents =
            |v: Decimal| v.round_dp_with_strategy(2, RoundingStrategy::MidpointAwayFromZero);
        let mut row = |label: String, value: Decimal| {
            values.push(value);
            rows.push(IncomeBankRow {
                label,
                text: shown(cents(value), !converted),
                percent: String::new(),
            });
        };
        let moved = if change < Decimal::ZERO { "down" } else { "up" };
        row(format!("Bank and card balances went {moved}"), change);
        if let Some(refund) = refund {
            if refund < Decimal::ZERO {
                row("Add back last year's tax, paid this year".into(), -refund);
            } else {
                row(
                    "Less last year's refund, received this year".into(),
                    -refund,
                );
            }
        }
        if rental > Decimal::ZERO {
            row("Less rental cash, counted under Rental".into(), -rental);
        } else if rental < Decimal::ZERO {
            row("Add back the rental shortfall".into(), -rental);
        }
        if refund.is_some() || !rental.is_zero() {
            let label = if kept < Decimal::ZERO {
                format!("Taken from the bank in {}", section.name)
            } else {
                format!("Kept from {} income", section.name)
            };
            row(label, kept);
        }
        row("Small differences".into(), cents(left) - cents(kept));
        row("Total left over".into(), left);
    }
    BankView {
        view: IncomeBank {
            form: bank_form(typed, converter.currency),
            rows,
            note,
            basis,
            accounts,
        },
        values,
        kept,
        converted,
    }
}

fn bank_account(account: bank_change::AccountChange) -> IncomeBankAccount {
    // A card with money owed is negative inside; shown as it is owed or held.
    let text = |values: &std::collections::BTreeMap<Currency, Decimal>| {
        if values.is_empty() {
            return "0".to_string();
        }
        values
            .iter()
            .map(|(currency, value)| format!("{} {currency}", shown(*value, true)))
            .collect::<Vec<_>>()
            .join(", ")
    };
    IncomeBankAccount {
        name: account.name,
        start: account.start.to_string(),
        start_text: text(&account.from),
        end: account.end.to_string(),
        end_text: text(&account.to),
    }
}

fn read_bank(input: &IncomeBankInput) -> ScreenResult<Typed> {
    let money = |field: &str, amount: &str, currency: &str| -> ScreenResult<Option<Money>> {
        let Some(amount) = optional_amount(field, amount)? else {
            return Ok(None);
        };
        if !crate::goals::in_range(amount) {
            return Err(ScreenError::field(field, "that amount is too large"));
        }
        let currency = dashboard_currency_code(&format!("{field}_currency"), currency)?;
        Ok(Some(Money::new(amount, currency)))
    };
    Ok(Typed {
        change: money("change", &input.change, &input.change_currency)?,
        refund: money("refund", &input.refund, &input.refund_currency)?,
    })
}

/// Saves what is typed about a section's bank balances. `shown` is the form as
/// it was when opened.
pub fn save_income_bank(
    db: &mut Db,
    section: &str,
    input: &IncomeBankInput,
    shown: &IncomeBankInput,
) -> ScreenResult<()> {
    let id = sections(db)?
        .into_iter()
        .find(|s| s.id.to_string() == section)
        .ok_or_else(|| stale("section"))?
        .id;
    let old = bank_change::typed(db)?
        .get(&id)
        .copied()
        .unwrap_or_default();
    if read_bank(shown)? != old {
        return Err(stale("bank figure"));
    }
    let new = read_bank(input)?;
    db.write(|w| w.save_income_bank(id, &old, &new))?;
    Ok(())
}

fn choices(all: &[Section]) -> Vec<IncomeChoice> {
    all.iter()
        .map(|s| IncomeChoice {
            value: s.id.to_string(),
            label: s.name.clone(),
        })
        .collect()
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

/// The currency a section used first in each category.
fn previous(all_categories: &[Category], earlier: &[&Line]) -> Vec<IncomePrevious> {
    all_categories
        .iter()
        .filter_map(|category| {
            let first = earlier.iter().find(|l| l.category_id == category.id)?;
            Some(IncomePrevious {
                category_id: category.id.to_string(),
                currency: first.currency.to_string(),
            })
        })
        .collect()
}

/// `text` with each whole number in it that is `from` or the year after moved on
/// by `by`.
fn with_years(text: &str, from: i32, by: i32) -> String {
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
                out.push_str(&(year + by).to_string());
            }
            _ => out.push_str(run),
        }
        rest = after;
    }
    out
}

/// The section whose currencies new rows of `section` start in: the one with
/// the same days a year earlier, else the one that ended last before it started.
fn prior<'a>(all: &'a [Section], section: &Section) -> Option<&'a Section> {
    let year_ago = |d: NaiveDate| d.checked_sub_months(chrono::Months::new(12));
    all.iter()
        .find(|s| Some(s.from) == year_ago(section.from) && Some(s.to) == year_ago(section.to))
        .or_else(|| all.iter().find(|s| s.to < section.from))
}

/// The rows of `source` with no amounts, for the new section `to`.
fn copied(
    all_categories: &[Category],
    every_row: &[Line],
    source: &Section,
    to: &Section,
) -> Vec<Line> {
    ordered(all_categories, every_row, source.id)
        .into_iter()
        .map(|(line, _)| {
            // A dated row keeps its place in the period where it still fits.
            let from = moved(line.from, source.from, to.from);
            let date = moved(line.date, source.from, to.from);
            let dated = !line.whole_year && from >= to.from && date <= to.to;
            let note = line.note.as_deref().map(|note| {
                if source.year() == to.year() {
                    note.to_string()
                } else {
                    // "2030 tax return" becomes "2031 tax return".
                    with_years(note, source.year(), to.year() - source.year())
                }
            });
            Line {
                id: IncomeLineId::new(),
                year: to.year(),
                from: if dated { from } else { to.from },
                date: if dated { date } else { to.to },
                whole_year: !dated,
                amount: Decimal::ZERO,
                blank: true,
                note,
                section_id: Some(to.id),
                ..line.clone()
            }
        })
        .collect()
}

/// The rows of one section in the editor's order.
fn ordered<'a>(
    all_categories: &'a [Category],
    all_lines: &'a [Line],
    section: IncomeSectionId,
) -> Vec<(&'a Line, &'a Category)> {
    let mut found: Vec<(usize, &Line, &Category)> = all_lines
        .iter()
        .filter(|l| l.section_id == Some(section))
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

/// The lines of one section as the editor shows them.
fn section_forms(
    all_categories: &[Category],
    all_lines: &[Line],
    section: IncomeSectionId,
) -> Vec<IncomeLineInput> {
    ordered(all_categories, all_lines, section)
        .into_iter()
        .map(|(line, category)| line_form(line, category))
        .collect()
}

fn section_form(section: &Section) -> IncomeSectionInput {
    IncomeSectionInput {
        id: section.id.to_string(),
        name: section.name.clone(),
        from: section.from.to_string(),
        to: section.to.to_string(),
        counted: section.counted,
    }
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
            let line = checked_line(input, year, None, &all_categories).ok()??;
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

/// The editor of `section`, else of the latest one.
pub fn income_section_editor(
    db: &Db,
    section: Option<&str>,
    today: NaiveDate,
) -> ScreenResult<IncomeEditor> {
    let all = sections(db)?;
    let all_categories = categories(db)?;
    let every_row = rows_of_lines(db)?;
    let all_lines = lines(db)?;
    let shown = all
        .iter()
        .find(|s| Some(s.id.to_string().as_str()) == section)
        .or_else(|| all.first());
    let year = shown.map_or(today.year(), Section::year);
    let earlier = shown.and_then(|s| prior(&all, s));
    let earlier_lines: Vec<&Line> = all_lines
        .iter()
        .filter(|l| earlier.is_some_and(|s| l.section_id == Some(s.id)))
        .collect();
    let forms = shown.map_or_else(Vec::new, |s| {
        section_forms(&all_categories, &every_row, s.id)
    });
    Ok(IncomeEditor {
        sections: choices(&all),
        section: shown.map(section_form),
        year,
        whole_year: shown.is_none_or(Section::is_whole_year),
        counted_by: shown
            .filter(|s| !s.counted)
            .and_then(|s| counted_over(&all, s))
            .map(|s| s.name.clone()),
        typed: income_years(db)?
            .iter()
            .any(|y| y.year == year && y.is_typed()),
        totals: income_year_totals(db, year, &forms)?,
        lines: forms,
        previous: previous(&all_categories, &earlier_lines),
        categories: category_rows(&all_categories, &every_row),
        types: type_choices(),
    })
}

/// Reads a section's form, keeping `counted` as it says.
fn checked_section(input: &IncomeSectionInput, today: NaiveDate) -> ScreenResult<Section> {
    let id: Option<IncomeSectionId> = optional_id("id", &input.id)?;
    let from = parse_date("from", &input.from)?;
    let to = parse_date("to", &input.to)?;
    if to.year() > today.year() {
        return Err(ScreenError::field("to", "enter a year up to this one"));
    }
    Ok(Section {
        id: id.unwrap_or_default(),
        name: input.name.trim().to_string(),
        from,
        to,
        counted: input.counted,
    })
}

/// Makes a section, with the rows of `copy_from` and no amounts. It is counted
/// unless a counted section already has some of its days. Returns its ID.
pub fn new_income_section(
    db: &mut Db,
    input: &IncomeSectionInput,
    copy_from: Option<&str>,
    today: NaiveDate,
) -> ScreenResult<String> {
    // A first section needs categories to have rows under.
    db.write(|w| w.add_starter_categories())?;
    let all = sections(db)?;
    let mut section = checked_section(input, today)?;
    section.id = IncomeSectionId::new();
    section.counted = counted_over(&all, &section).is_none();
    let source = match copy_from {
        Some(id) => Some(
            all.iter()
                .find(|s| s.id.to_string() == id)
                .ok_or_else(|| stale("section"))?,
        ),
        None => None,
    };
    let rows = match source {
        Some(source) => copied(&categories(db)?, &rows_of_lines(db)?, source, &section),
        None => Vec::new(),
    };
    db.write(|w| {
        w.save_income_section(&section)?;
        rows.iter().try_for_each(|l| w.save_income_line(l))
    })?;
    Ok(section.id.to_string())
}

/// Deletes a section and its rows.
pub fn delete_income_section(db: &mut Db, id: &str) -> ScreenResult<()> {
    let id: IncomeSectionId = parse_id("id", id)?;
    db.write(|w| w.delete_income_section(id))?;
    Ok(())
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
/// later if it says what it is for, else `None`. A whole-period line covers
/// `period`, or the calendar year without one.
fn checked_line(
    input: &IncomeLineInput,
    year: i32,
    period: Option<(NaiveDate, NaiveDate)>,
    all_categories: &[Category],
) -> ScreenResult<Option<Line>> {
    let blank = input.amount.trim().is_empty();
    if blank && input.source.trim().is_empty() && input.note.trim().is_empty() {
        return Ok(None);
    }
    read_line(input, year, period, all_categories).map(Some)
}

/// A line of the editor as it is, whether or not it says anything.
fn read_line(
    input: &IncomeLineInput,
    year: i32,
    period: Option<(NaiveDate, NaiveDate)>,
    all_categories: &[Category],
) -> ScreenResult<Line> {
    let blank = input.amount.trim().is_empty();
    let id: Option<IncomeLineId> = optional_id("id", &input.id)?;
    let (from, date) = if input.whole_year {
        match period {
            Some(period) => period,
            None => year_period(year)?,
        }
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
    Ok(Line {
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
        section_id: None,
    })
}

/// Saves the editor in one write: the section's name and period, and its
/// lines. `shown_section` and `shown` are as they were when it was opened. A
/// line left as shown isn't written; one removed or emptied is deleted. An
/// error names a line by its place in `inputs`, such as `2.amount`.
pub fn save_income_section_lines(
    db: &mut Db,
    form: &IncomeSectionInput,
    shown_section: &IncomeSectionInput,
    inputs: &[IncomeLineInput],
    shown: &[IncomeLineInput],
    today: NaiveDate,
) -> ScreenResult<()> {
    let all_categories = categories(db)?;
    let old = sections(db)?
        .into_iter()
        .find(|s| s.id.to_string() == form.id)
        .ok_or_else(|| stale("section"))?;
    if section_form(&old) != *shown_section {
        return Err(stale("section"));
    }
    let section = checked_section(form, today)?;
    let now = section_forms(&all_categories, &rows_of_lines(db)?, old.id);
    let by_id = |forms: &[IncomeLineInput]| {
        forms
            .iter()
            .filter(|f| !f.id.is_empty())
            .map(|f| (f.id.clone(), f.clone()))
            .collect::<std::collections::BTreeMap<_, _>>()
    };
    if by_id(&now) != by_id(shown)
        || inputs
            .iter()
            .any(|i| !i.id.is_empty() && shown.iter().all(|s| s.id != i.id))
    {
        return Err(stale("section"));
    }
    let mut changed = Vec::new();
    let mut deleted = Vec::new();
    for removed in shown.iter().filter(|s| inputs.iter().all(|i| i.id != s.id)) {
        deleted.push(parse_id::<IncomeLineId>("id", &removed.id)?);
    }
    let period = Some((section.from, section.to));
    for (at, input) in inputs.iter().enumerate() {
        if !input.id.is_empty() && shown.contains(input) {
            continue;
        }
        let place = |mut e: ScreenError| {
            e.field = e.field.map(|field| format!("{at}.{field}"));
            e
        };
        // A copied row that never had an amount or words stays.
        let was_empty = shown.iter().any(|s| {
            !s.id.is_empty()
                && s.id == input.id
                && [&s.amount, &s.source, &s.note]
                    .iter()
                    .all(|text| text.trim().is_empty())
        });
        let line = if was_empty && input.amount.trim().is_empty() {
            Some(read_line(input, section.year(), period, &all_categories).map_err(place)?)
        } else {
            checked_line(input, section.year(), period, &all_categories).map_err(place)?
        };
        match line {
            Some(mut line) => {
                line.section_id = Some(section.id);
                changed.push(line);
            }
            None => {
                if let Some(id) = optional_id::<IncomeLineId>("id", &input.id)? {
                    deleted.push(id);
                }
            }
        }
    }
    db.write(|w| {
        // Deleted first, so that a new period doesn't move rows that are going.
        deleted
            .iter()
            .try_for_each(|&id| w.delete_income_line(id))?;
        changed.iter().try_for_each(|l| w.save_income_line(l))?;
        // Last, so that it moves the rows that weren't rewritten, too.
        w.save_income_section(&section)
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_share_too_small_to_round_is_still_shown() {
        let whole = Decimal::from(10_000);
        assert_eq!(share(Decimal::ONE, whole), "<0.1%");
        assert_eq!(share(Decimal::from(5), whole), "0.1%");
        assert_eq!(share(Decimal::from(2_500), whole), "25%");
    }
}

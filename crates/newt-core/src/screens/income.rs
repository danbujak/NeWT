//! The Income screen (spec 036): the table of years and the typed figures.
//! The lines behind worked-out years are in `income_lines`.

use std::collections::BTreeMap;

use chrono::{Datelike, NaiveDate};
use rust_decimal::{Decimal, RoundingStrategy};
use serde::{Deserialize, Serialize};

use super::*;
use crate::db::Db;
use crate::error::Error;
use crate::fx::{FetchError, RateSource, year_average};
use crate::income::{
    AverageRate, Figure, IncomeYear, RUNNING, YearFigures, income_years, year_table,
    years_needing_average,
};
use crate::income_lines::lines;
use crate::income_sections::{sections, year_section};

/// The typed fields of one year. An empty field is blank.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct IncomeYearInput {
    pub year: String,
    pub usd_rate: String,
    /// By field name, such as `salary`; in CAD.
    pub figures: BTreeMap<String, String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct IncomeColumn {
    pub year: i32,
    /// This year, which isn't over.
    pub so_far: bool,
    /// Whether its figures are typed; else they are worked out from lines and
    /// only its rate can be typed.
    pub typed: bool,
    /// The values for the edit form.
    pub form: IncomeYearInput,
    /// The section its heading's button opens; `None` before the year has one.
    pub section: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct IncomeTableCell {
    pub text: String,
    pub negative: bool,
    /// Worked out rather than typed, for the rate row.
    pub muted: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "lowercase")]
pub enum IncomeTableRowKind {
    Heading,
    Plain,
    Total,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct IncomeTableRow {
    pub kind: IncomeTableRowKind,
    pub label: String,
    /// The form field that edits this row; `None` for worked-out rows.
    pub field: Option<String>,
    /// One per column; empty for a heading.
    pub cells: Vec<IncomeTableCell>,
}

/// One year in the charts; a blank figure is `None`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct IncomeChartYear {
    pub year: i32,
    pub so_far: bool,
    pub gross: Option<Amount>,
    /// Gross salary.
    pub salary: Option<Amount>,
    pub net: Option<Amount>,
    pub take_home: Option<Amount>,
    pub capital_gains: Option<Amount>,
    pub savings_growth: Option<Amount>,
    pub investment_growth: Option<Amount>,
    /// Each part's share of what grew net worth that year, such as "60%". A
    /// negative part has none and the other is "100%". Both are `None` unless
    /// both parts are known and one is above zero.
    pub savings_share: Option<String>,
    pub investment_share: Option<String>,
}

/// The summary card and both charts.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct IncomeCharts {
    /// The year the summary card opens on: the latest finished one with any
    /// of its figures, else the latest with any.
    pub summary_year: Option<i32>,
    /// Oldest first.
    pub years: Vec<IncomeChartYear>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct IncomeScreen {
    pub currency: String,
    /// Newest first.
    pub columns: Vec<IncomeColumn>,
    pub rows: Vec<IncomeTableRow>,
    pub charts: IncomeCharts,
    /// One line naming the years that lack a rate.
    pub note: Option<String>,
}

/// What fetching the average rates did.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct IncomeRates {
    /// The screen should load again.
    pub saved: bool,
    pub error: Option<String>,
}

/// A figure as shown: exactly as typed in CAD, whole dollars when converted.
pub(super) fn shown(value: Decimal, exact: bool) -> String {
    let value = if exact {
        value
    } else {
        value.round_dp_with_strategy(0, RoundingStrategy::MidpointAwayFromZero)
    };
    let text = money_text(value);
    match text.strip_suffix(".00") {
        Some(whole) => whole.to_string(),
        None => text,
    }
}

fn cell(value: Option<Decimal>, exact: bool) -> IncomeTableCell {
    IncomeTableCell {
        text: value.map(|v| shown(v, exact)).unwrap_or_default(),
        negative: value.is_some_and(|v| v < Decimal::ZERO && !shown(v, exact).eq("0")),
        muted: false,
    }
}

fn row(
    table: &[YearFigures],
    kind: IncomeTableRowKind,
    label: &str,
    field: Option<&str>,
    value: impl Fn(&YearFigures) -> IncomeTableCell,
) -> IncomeTableRow {
    IncomeTableRow {
        kind,
        label: label.to_string(),
        field: field.map(str::to_string),
        cells: table.iter().map(value).collect(),
    }
}

fn heading(label: &str) -> IncomeTableRow {
    IncomeTableRow {
        kind: IncomeTableRowKind::Heading,
        label: label.to_string(),
        field: None,
        cells: Vec::new(),
    }
}

/// `table` is newest first here.
fn table_rows(table: &[YearFigures], exact: bool) -> Vec<IncomeTableRow> {
    use IncomeTableRowKind::{Plain, Total};
    let typed = |kind, label, figure: Figure| {
        row(table, kind, label, Some(figure.name()), |y| {
            cell(y.values.get(&figure).copied(), exact)
        })
    };
    let worked = |label, value: fn(&YearFigures) -> Option<Decimal>| {
        row(table, Plain, label, None, |y| cell(value(y), false))
    };
    let mut rows = vec![
        row(table, Plain, "USD to CAD rate", Some("usd_rate"), |y| {
            IncomeTableCell {
                text: y
                    .typed_rate
                    .or(y.average_rate)
                    .map(|r| r.normalize().to_string())
                    .unwrap_or_default(),
                negative: false,
                muted: y.typed_rate.is_none(),
            }
        }),
        heading("Gross income"),
        typed(Plain, "Salary", Figure::Salary),
        typed(Plain, "Rental (gross)", Figure::GrossRent),
        typed(Plain, "Interest + dividends", Figure::Interest),
        typed(Total, "Gross", Figure::Gross),
        heading("Net income"),
        typed(Plain, "Salary", Figure::NetSalary),
        typed(Plain, "Rental", Figure::NetRental),
        typed(Plain, "Interest + dividends", Figure::NetInterest),
        typed(Total, "Net", Figure::Net),
        typed(Plain, "Total tax", Figure::TotalTax),
        typed(Total, "Take home", Figure::TakeHome),
        typed(Plain, "Capital gains", Figure::CapitalGains),
        heading("Net worth"),
        typed(Total, "At close", Figure::AtClose),
        worked("Growth", |y| y.growth),
        row(table, Plain, "% growth", None, |y| IncomeTableCell {
            text: y.growth_fraction.map(whole_percent).unwrap_or_default(),
            negative: y
                .growth_fraction
                .is_some_and(|f| whole_percent(f).starts_with('-')),
            muted: false,
        }),
        typed(Plain, "Savings growth", Figure::SavingsGrowth),
        worked("Investment growth", |y| y.investment_growth),
        heading("Added up over all years shown"),
    ];
    for (i, figure) in RUNNING.into_iter().enumerate() {
        let label = match figure {
            Figure::Salary => "Salary",
            Figure::Gross => "Gross",
            Figure::Net => "Net",
            _ => "Take home",
        };
        rows.push(row(table, Plain, label, None, |y| {
            cell(y.running[i], exact)
        }));
    }
    rows
}

/// `table` is newest first here. Figures read as they do in the table.
fn charts(table: &[YearFigures], currency: Currency, today: NaiveDate) -> IncomeCharts {
    let amount = |value: Option<Decimal>, exact: bool| {
        value.map(|v| Amount {
            amount: v.normalize().to_string(),
            currency: currency.to_string(),
            text: shown(v, exact),
        })
    };
    let exact = currency == Currency::CAD;
    let years: Vec<IncomeChartYear> = table
        .iter()
        .rev()
        .map(|y| {
            let figure = |f| amount(y.values.get(&f).copied(), exact);
            let shares = growth_shares(
                y.values.get(&Figure::SavingsGrowth).copied(),
                y.investment_growth,
            );
            IncomeChartYear {
                savings_share: shares.0,
                investment_share: shares.1,
                year: y.year,
                so_far: y.year == today.year(),
                gross: figure(Figure::Gross),
                salary: figure(Figure::Salary),
                net: figure(Figure::Net),
                take_home: figure(Figure::TakeHome),
                capital_gains: figure(Figure::CapitalGains),
                savings_growth: figure(Figure::SavingsGrowth),
                investment_growth: amount(y.investment_growth, false),
            }
        })
        .collect();
    let summarised = |y: &&IncomeChartYear| {
        [
            &y.gross,
            &y.take_home,
            &y.savings_growth,
            &y.investment_growth,
        ]
        .iter()
        .any(|value| value.is_some())
    };
    let summary_year = years
        .iter()
        .rev()
        .filter(|y| y.year < today.year())
        .find(summarised)
        .or_else(|| years.iter().rev().find(summarised))
        .map(|y| y.year);
    IncomeCharts {
        summary_year,
        years,
    }
}

/// The two parts of a year's growth as whole percentages of what grew it,
/// adding up to 100. A part that took away counts as nothing and has none.
fn growth_shares(
    savings: Option<Decimal>,
    investment: Option<Decimal>,
) -> (Option<String>, Option<String>) {
    let (Some(savings), Some(investment)) = (savings, investment) else {
        return (None, None);
    };
    let grew = savings.max(Decimal::ZERO) + investment.max(Decimal::ZERO);
    if grew.is_zero() {
        return (None, None);
    }
    let first = (savings.max(Decimal::ZERO) * Decimal::ONE_HUNDRED / grew)
        .round_dp_with_strategy(0, RoundingStrategy::MidpointAwayFromZero);
    let text = |part: Decimal, share: Decimal| {
        (part >= Decimal::ZERO).then(|| format!("{}%", share.normalize()))
    };
    (
        text(savings, first),
        text(investment, Decimal::ONE_HUNDRED - first),
    )
}

fn form(year: &IncomeYear) -> IncomeYearInput {
    IncomeYearInput {
        year: year.year.to_string(),
        usd_rate: year
            .usd_rate
            .map(|r| r.normalize().to_string())
            .unwrap_or_default(),
        figures: Figure::ALL
            .into_iter()
            .map(|f| {
                let value = year.figures.get(&f);
                let text = value.map(|v| v.normalize().to_string());
                (f.name().to_string(), text.unwrap_or_default())
            })
            .collect(),
    }
}

/// The form of a year with no record.
fn blank_form(year: i32) -> IncomeYearInput {
    form(&IncomeYear::new(year))
}

/// The Income screen as of `today`.
pub fn income_screen(db: &Db, today: NaiveDate) -> ScreenResult<IncomeScreen> {
    let currency = dashboard_currency_code("display_currency", &dashboard_currency(db)?)?;
    let mut table = year_table(db, currency)?;
    table.reverse();
    let years = income_years(db)?;
    let all_sections = sections(db)?;
    let columns = table
        .iter()
        .map(|t| {
            let record = years.iter().find(|y| y.year == t.year);
            IncomeColumn {
                year: t.year,
                so_far: t.year == today.year(),
                typed: record.is_some_and(IncomeYear::is_typed),
                form: record.map_or_else(|| blank_form(t.year), form),
                // The whole year's, else a counted part of it, else any.
                section: year_section(&all_sections, t.year)
                    .or_else(|| {
                        all_sections
                            .iter()
                            .filter(|s| s.year() == t.year)
                            .max_by_key(|s| s.counted)
                    })
                    .map(|s| s.id.to_string()),
            }
        })
        .collect();
    let lacking: Vec<String> = table
        .iter()
        .rev()
        .filter(|y| y.unconverted)
        .map(|y| y.year.to_string())
        .collect();
    Ok(IncomeScreen {
        currency: currency.to_string(),
        rows: table_rows(&table, currency == Currency::CAD),
        charts: charts(&table, currency, today),
        columns,
        note: (!lacking.is_empty())
            .then(|| format!("No USD to CAD rate for {}.", lacking.join(", "))),
    })
}

/// What the Bank of Canada is to be asked for.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct IncomeRatesWanted {
    /// Years with no average rate.
    pub years: Vec<i32>,
}

impl IncomeRatesWanted {
    pub fn is_empty(&self) -> bool {
        self.years.is_empty()
    }
}

/// The fetched rates, not yet saved.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FetchedIncomeRates {
    pub averages: Vec<AverageRate>,
}

impl FetchedIncomeRates {
    pub fn is_empty(&self) -> bool {
        self.averages.is_empty()
    }
}

pub fn income_rates_wanted(db: &Db, today: NaiveDate) -> ScreenResult<IncomeRatesWanted> {
    let currency = dashboard_currency_code("display_currency", &dashboard_currency(db)?)?;
    Ok(IncomeRatesWanted {
        years: years_needing_average(db, today, currency)?,
    })
}

/// Fetches those rates, touching no database. One that fails is left out;
/// without a connection the rest aren't tried.
pub fn fetch_income_rates(
    source: &impl RateSource,
    wanted: &IncomeRatesWanted,
    today: NaiveDate,
) -> (FetchedIncomeRates, Option<String>) {
    let mut found = FetchedIncomeRates::default();
    let mut failed = None;
    for &year in &wanted.years {
        match year_average(source, year, today) {
            Ok((through, rate)) => found.averages.push(AverageRate {
                year,
                rate,
                through,
                fetched_on: today,
            }),
            Err(Error::Fetch(FetchError::NotPublished { .. })) => {}
            Err(e) => {
                failed = Some("Couldn't get the year's average rate.".to_string());
                if matches!(e, Error::Fetch(FetchError::Unreachable(_))) {
                    break;
                }
            }
        }
    }
    (found, failed)
}

/// Saves what was fetched.
pub fn save_income_rates(db: &mut Db, rates: &FetchedIncomeRates) -> ScreenResult<()> {
    if !rates.averages.is_empty() {
        db.write(|w| {
            rates
                .averages
                .iter()
                .try_for_each(|r| w.save_average_rate(r))
        })?;
    }
    Ok(())
}

/// One year's form as a record, over the one stored.
fn parsed(
    input: &IncomeYearInput,
    year: i32,
    stored: Option<&IncomeYear>,
) -> ScreenResult<IncomeYear> {
    let mut record = stored.cloned().unwrap_or_else(|| IncomeYear::new(year));
    let at = |field: &str| format!("{year}.{field}");
    let too_large = |field: &str, value: Decimal| {
        if crate::goals::in_range(value) {
            Ok(value)
        } else {
            Err(ScreenError::field(at(field), "that amount is too large"))
        }
    };
    record.usd_rate = optional_amount(&at("usd_rate"), &input.usd_rate)?;
    if record.usd_rate.is_some_and(|r| r <= Decimal::ZERO) {
        return Err(ScreenError::field(
            at("usd_rate"),
            "a rate must be more than 0",
        ));
    }
    record.figures.clear();
    for figure in Figure::ALL {
        let text = input.figures.get(figure.name()).map_or("", String::as_str);
        if let Some(value) = optional_amount(&at(figure.name()), text)? {
            record
                .figures
                .insert(figure, too_large(figure.name(), value)?);
        }
    }
    Ok(record)
}

/// Saves the years whose form differs from how it was `shown`. A year not
/// shown before is added.
pub fn save_income_years(
    db: &mut Db,
    inputs: &[IncomeYearInput],
    shown: &[IncomeYearInput],
    today: NaiveDate,
) -> ScreenResult<()> {
    let stored = income_years(db)?;
    let lines = lines(db)?;
    let mut changed = Vec::new();
    for input in inputs {
        let before = shown.iter().find(|s| s.year == input.year);
        if before == Some(input) {
            continue;
        }
        let year: i32 = input
            .year
            .trim()
            .parse()
            .ok()
            .filter(|y| (1900..=today.year()).contains(y))
            .ok_or_else(|| {
                let message = format!("{} is not a past year", input.year.trim());
                ScreenError::field("year", message)
            })?;
        let old = stored.iter().find(|y| y.year == year);
        // Saved elsewhere since the form was opened.
        if before.is_some_and(|b| old.map_or_else(|| blank_form(year), form) != *b) {
            return Err(ScreenError::general(format!(
                "{year} changed since you opened it: cancel and edit again"
            )));
        }
        let mut record = parsed(input, year, old)?;
        let has_lines = lines.iter().any(|l| l.year == year);
        // A year with lines and no typed figures takes only a rate.
        let worked_out = before.is_some() && !old.is_some_and(IncomeYear::is_typed);
        if worked_out && !record.figures.is_empty() {
            return Err(ScreenError::field(
                "year",
                format!("{year} is worked out from its lines"),
            ));
        }
        if before.is_some() && !worked_out && record.figures.is_empty() {
            return Err(ScreenError::field(
                "year",
                format!("use Delete to remove {year}'s figures"),
            ));
        }
        if before.is_none() {
            if old.is_some_and(IncomeYear::is_typed) || has_lines {
                return Err(ScreenError::field(
                    "year",
                    format!("{year} is already there"),
                ));
            }
            if record.figures.is_empty() {
                return Err(ScreenError::field("year", format!("{year} has no figures")));
            }
            // A rate kept from figures deleted earlier.
            record.usd_rate = record.usd_rate.or_else(|| old.and_then(|y| y.usd_rate));
        }
        changed.push(record);
    }
    db.write(|w| changed.iter().try_for_each(|y| w.save_income_year(y)))?;
    Ok(())
}

/// Deletes a year's typed figures, keeping its rate.
pub fn delete_income_figures(db: &mut Db, year: i32) -> ScreenResult<()> {
    let Some(mut record) = income_years(db)?.into_iter().find(|y| y.year == year) else {
        return Ok(());
    };
    record.figures.clear();
    db.write(|w| w.save_income_year(&record))?;
    Ok(())
}

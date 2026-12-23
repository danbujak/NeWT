//! The series on the Targets screen (spec 033): their forms and tables, and
//! the lines the Charts screen draws.

use chrono::{Datelike, NaiveDate};
use serde::{Deserialize, Serialize};

use super::*;
use crate::calc::Ledger;
use crate::db::Db;
use crate::goals::{figure_in, in_range};
use crate::ids::{SeriesId, SeriesPointId};
use crate::series::{Plan, Point, Series, all_series};
use crate::store::Queries;

/// The chart lines switched off, on this computer: series IDs and the keys in
/// [`BUILT_IN_LINES`], comma-separated.
const HIDDEN: &str = "projection_hidden_series";

/// The chart's own lines, which can be switched off like a series.
pub(super) const BUILT_IN_LINES: [&str; 5] = ["actual", "saving", "coast", "goals", "target"];

/// The account type colours the lines take, leaving out the chart's own.
const COLORS: [u8; 7] = [4, 7, 9, 8, 12, 10, 11];

/// How far past today a calculated series is worked out: beyond the widest
/// chart.
const DRAWN_YEARS: i32 = 21;

/// How far past today a calculated series' table goes.
const LISTED_YEARS: i32 = 10;

/// One point as typed. An empty ID adds a point.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct PointInput {
    pub id: String,
    pub date: String,
    pub value: String,
}

/// What a calculated series is worked out from, as typed. Rates are percents.
/// An empty saving or growth is zero; an empty `raise` keeps the saving steady.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct PlanInput {
    pub start: String,
    pub amount: String,
    pub saving: String,
    pub growth: String,
    pub raise: String,
}

/// A series as typed. An empty ID adds a series. A calculated series has a
/// `plan` and no points.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct SeriesInput {
    pub id: String,
    pub name: String,
    pub points: Vec<PointInput>,
    pub plan: Option<PlanInput>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct SeriesRow {
    pub date: String,
    /// In the display currency; `None` without a rate.
    pub value: Option<Amount>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct SeriesCard {
    pub id: String,
    pub name: String,
    /// One line saying what the series is.
    pub summary: String,
    /// The number of its `--s-type-` colour.
    pub color: u8,
    /// Newest first. A calculated series lists a value a year.
    pub rows: Vec<SeriesRow>,
    /// The values for the form, points oldest first.
    pub form: SeriesInput,
}

/// Every series, for the Targets screen.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct SeriesScreen {
    pub display_currency: String,
    pub series: Vec<SeriesCard>,
    pub note: Option<String>,
}

/// A series as a line, in the display currency.
pub(super) struct ChartSeries {
    pub key: String,
    pub name: String,
    pub color: u8,
    pub points: Vec<(NaiveDate, Decimal)>,
    /// The points were typed, so each gets a dot.
    pub typed: bool,
    /// A figure was left out for want of a rate.
    pub missing: bool,
}

pub(super) fn hidden_lines(db: &Db) -> ScreenResult<Vec<String>> {
    Ok(db
        .local_setting(HIDDEN)?
        .unwrap_or_default()
        .split(',')
        .filter(|id| !id.is_empty())
        .map(str::to_string)
        .collect())
}

fn dollars(value: Decimal) -> String {
    let sign = if value < Decimal::ZERO { "-" } else { "" };
    format!("{sign}${}", grouped(value.abs()))
}

fn percent(fraction: Decimal) -> String {
    (fraction * Decimal::ONE_HUNDRED).normalize().to_string()
}

/// A calculated series in `currency`: its line, form and summary. The starting
/// amount and saving convert at the latest rate, and the line is carried
/// forward from them.
fn calculated(
    plan: &Plan,
    ledger: &Ledger,
    currency: Currency,
    today: NaiveDate,
) -> (Vec<(NaiveDate, Decimal)>, PlanInput, String, bool) {
    let amount = figure_in(ledger, plan.amount, currency, today, today);
    let saving = figure_in(ledger, plan.saving, currency, today, today);
    let years = (today.year() + DRAWN_YEARS - plan.start.year()).max(0);
    let points = match amount.zip(saving) {
        Some((amount, saving)) => carried(
            amount,
            saving,
            plan.growth,
            plan.raise.unwrap_or_default(),
            plan.start,
            years,
        ),
        None => Vec::new(),
    };
    let missing = amount.is_none() || saving.is_none();
    // A figure with no rate is shown in its own currency, and says which.
    let worded = |value: Option<Decimal>, stored: Money| match value {
        Some(value) => dollars(value),
        None => format!("{} {}", stored.currency, dollars(stored.amount)),
    };
    let amount_text = worded(amount, plan.amount);
    let saving_text = worded(saving, plan.saving);
    let amount = amount.unwrap_or(plan.amount.amount);
    let saving = saving.unwrap_or(plan.saving.amount);
    let form = PlanInput {
        start: plan.start.to_string(),
        amount: grouped(amount),
        saving: grouped(saving),
        growth: percent(plan.growth),
        raise: plan.raise.map_or_else(String::new, percent),
    };
    let raise = plan
        .raise
        .map_or_else(String::new, |r| format!(", up {}% yearly", percent(r)));
    let summary = format!(
        "From {} with {} · {} a year{raise} · {}% growth",
        plan.start,
        amount_text,
        saving_text,
        percent(plan.growth),
    );
    (points, form, summary, missing)
}

/// Every series as the Targets screen lists it, and as a line.
fn read_series(
    db: &Db,
    ledger: &Ledger,
    currency: Currency,
    today: NaiveDate,
) -> ScreenResult<Vec<(SeriesCard, ChartSeries)>> {
    let mut found = Vec::new();
    for (n, series) in all_series(db)?.into_iter().enumerate() {
        let id = series.id.to_string();
        let color = COLORS[n % COLORS.len()];
        let row = |date: NaiveDate, value: Option<Decimal>| SeriesRow {
            date: date.to_string(),
            value: value.map(|v| Amount::new(Money::new(v, currency))),
        };
        let mut rows = Vec::new();
        let mut form = SeriesInput {
            id: id.clone(),
            name: series.name.clone(),
            points: Vec::new(),
            plan: None,
        };
        let mut drawn = Vec::new();
        let mut missing = false;
        let summary = match &series.plan {
            Some(plan) => {
                let (points, typed, summary, short) = calculated(plan, ledger, currency, today);
                let last = years_after(today, LISTED_YEARS).unwrap_or(today);
                rows.extend(
                    points
                        .iter()
                        .enumerate()
                        .filter(|(n, (date, _))| *n == 0 || *date <= last)
                        .map(|(_, (date, value))| row(*date, Some(value.round_dp(2)))),
                );
                form.plan = Some(typed);
                drawn = points;
                missing = short;
                summary
            }
            None => {
                for p in &series.points {
                    // A past value uses that date's rate, like net worth then.
                    let value = figure_in(ledger, p.value, currency, p.date.min(today), today);
                    match value {
                        Some(v) => drawn.push((p.date, v)),
                        None => missing = true,
                    }
                    rows.push(row(p.date, value));
                    form.points.push(PointInput {
                        id: p.id.to_string(),
                        date: p.date.to_string(),
                        value: grouped(value.unwrap_or(p.value.amount)),
                    });
                }
                match series.points.len() {
                    1 => "1 typed point".to_string(),
                    n => format!("{n} typed points"),
                }
            }
        };
        rows.reverse();
        found.push((
            SeriesCard {
                id: id.clone(),
                name: series.name.clone(),
                summary,
                color,
                rows,
                form,
            },
            ChartSeries {
                key: id,
                name: series.name,
                color,
                points: drawn,
                typed: series.plan.is_none(),
                missing,
            },
        ));
    }
    Ok(found)
}

/// Every series as a line, whether switched on or not.
pub(super) fn chart_series(
    db: &Db,
    ledger: &Ledger,
    currency: Currency,
    today: NaiveDate,
) -> ScreenResult<Vec<ChartSeries>> {
    Ok(read_series(db, ledger, currency, today)?
        .into_iter()
        .map(|(_, line)| line)
        .collect())
}

pub fn series_screen(db: &Db, today: NaiveDate) -> ScreenResult<SeriesScreen> {
    let currency = dashboard_currency_code("display_currency", &dashboard_currency(db)?)?;
    let ledger = Ledger::load(db)?;
    let (series, lines): (Vec<_>, Vec<_>) = read_series(db, &ledger, currency, today)?
        .into_iter()
        .unzip();
    let note = lines
        .iter()
        .any(|l| l.missing)
        .then(|| "Some series figures are missing: no exchange rate.".to_string());
    Ok(SeriesScreen {
        display_currency: currency.to_string(),
        series,
        note,
    })
}

/// A calculated series' fields, read. `shown` is the form as it was opened:
/// an amount left unchanged from it is stored as before.
fn read_plan(
    typed: &PlanInput,
    shown: Option<&PlanInput>,
    stored: Option<&Plan>,
    currency: Currency,
) -> ScreenResult<Plan> {
    let start = parse_date("plan.start", &typed.start)?;
    if !(1900..=2200).contains(&start.year()) {
        return Err(ScreenError::field(
            "plan.start",
            "use a year from 1900 to 2200",
        ));
    }
    let amount = |field: &str, text: &str| -> ScreenResult<Option<Decimal>> {
        let amount = money_field(field, text)?;
        if amount.is_some_and(|a| !in_range(a)) {
            return Err(ScreenError::field(field, "that amount is too large"));
        }
        Ok(amount)
    };
    let rate = |field: &str, text: &str| -> ScreenResult<Option<Decimal>> {
        let text = text.trim();
        let Some(percent) = optional_amount(field, text.strip_suffix('%').unwrap_or(text))? else {
            return Ok(None);
        };
        if percent < Decimal::from(-50) || percent > Decimal::ONE_HUNDRED {
            return Err(ScreenError::field(field, "use a percent from -50 to 100"));
        }
        Ok(Some(percent / Decimal::ONE_HUNDRED))
    };
    let start_amount = amount("plan.amount", &typed.amount)?
        .ok_or_else(|| ScreenError::field("plan.amount", "enter an amount"))?;
    let saving = amount("plan.saving", &typed.saving)?.unwrap_or_default();
    let before = |text: Option<&String>| -> ScreenResult<Option<Decimal>> {
        text.map_or(Ok(None), |t| money_field("shown", t))
    };
    let money = |value: Decimal, before: Option<Decimal>, stored: Option<Money>| {
        kept(Some(value), before, stored, currency).unwrap_or_else(|| Money::new(value, currency))
    };
    Ok(Plan {
        start,
        amount: money(
            start_amount,
            before(shown.map(|p| &p.amount))?,
            stored.map(|p| p.amount),
        ),
        saving: money(
            saving,
            before(shown.map(|p| &p.saving))?,
            stored.map(|p| p.saving),
        ),
        growth: rate("plan.growth", &typed.growth)?.unwrap_or_default(),
        raise: rate("plan.raise", &typed.raise)?,
    })
}

/// Saves a series typed in `currency`. `shown` is the form as it was opened: a
/// value left unchanged from it is stored as before.
pub fn save_series(
    db: &mut Db,
    input: &SeriesInput,
    shown: &SeriesInput,
    currency: &str,
) -> ScreenResult<()> {
    let currency = dashboard_currency_code("currency", currency)?;
    let id: Option<SeriesId> = optional_id("id", &input.id)?;
    let old = all_series(db)?.into_iter().find(|s| Some(s.id) == id);
    if input.name.trim().is_empty() {
        return Err(ScreenError::field("name", "enter a name"));
    }
    let plan = match &input.plan {
        Some(typed) => Some(read_plan(
            typed,
            shown.plan.as_ref(),
            old.as_ref().and_then(|s| s.plan.as_ref()),
            currency,
        )?),
        None => None,
    };
    let typed_points = if plan.is_some() {
        &[][..]
    } else {
        &input.points[..]
    };
    let mut points: Vec<Point> = Vec::new();
    for (i, typed) in typed_points.iter().enumerate() {
        let date_field = format!("points.{i}.date");
        let value_field = format!("points.{i}.value");
        // A row with nothing in it adds nothing.
        if typed.id.is_empty() && typed.date.trim().is_empty() && typed.value.trim().is_empty() {
            continue;
        }
        let date = parse_date(&date_field, &typed.date)?;
        if !(1900..=2200).contains(&date.year()) {
            return Err(ScreenError::field(
                date_field,
                "use a year from 1900 to 2200",
            ));
        }
        if points.iter().any(|p| p.date == date) {
            return Err(ScreenError::field(date_field, "that date is already used"));
        }
        let amount = money_field(&value_field, &typed.value)?
            .ok_or_else(|| ScreenError::field(value_field.clone(), "enter an amount"))?;
        if !in_range(amount) {
            return Err(ScreenError::field(value_field, "that amount is too large"));
        }
        let point: Option<SeriesPointId> = optional_id("id", &typed.id)?;
        let stored = old
            .as_ref()
            .and_then(|s| s.points.iter().find(|p| Some(p.id) == point))
            .map(|p| p.value);
        let before = shown.points.iter().find(|p| p.id == typed.id);
        let before = match before {
            Some(p) => money_field(&value_field, &p.value)?,
            None => None,
        };
        let value = kept(Some(amount), before, stored, currency)
            .unwrap_or_else(|| Money::new(amount, currency));
        points.push(Point {
            id: point.unwrap_or_default(),
            date,
            value,
        });
    }
    let series = Series {
        id: id.unwrap_or_default(),
        name: input.name.trim().to_string(),
        points,
        plan,
    };
    db.write(|w| w.save_series(&series))?;
    Ok(())
}

pub fn delete_series(db: &mut Db, id: &str) -> ScreenResult<()> {
    let id: SeriesId = parse_id("id", id)?;
    db.write(|w| w.delete_series(id))?;
    Ok(())
}

/// Switches a chart line on or off on this computer: a series by its ID, or
/// one of the chart's own lines by its key.
pub fn show_line(db: &mut Db, key: &str, shown: bool) -> ScreenResult<()> {
    let key = if BUILT_IN_LINES.contains(&key) {
        key.to_string()
    } else {
        parse_id::<SeriesId>("key", key)?.to_string()
    };
    let mut off = hidden_lines(db)?;
    off.retain(|other| *other != key);
    if !shown {
        off.push(key);
    }
    db.write(|w| w.set_local_setting(HIDDEN, &off.join(",")))?;
    Ok(())
}

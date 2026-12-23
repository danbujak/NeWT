//! The series on the Projection screen (spec 033): the form, the table under
//! the chart, and which lines are showing.

use chrono::{Datelike, NaiveDate};
use serde::{Deserialize, Serialize};

use super::*;
use crate::calc::Ledger;
use crate::db::Db;
use crate::goals::{figure_in, in_range};
use crate::ids::{SeriesId, SeriesPointId};
use crate::series::{Point, Series, all_series};
use crate::store::Queries;

/// The series switched off, as comma-separated IDs, on this computer.
const HIDDEN: &str = "projection_hidden_series";

/// The account type colours the lines take, leaving out the chart's own.
const COLORS: [u8; 7] = [4, 7, 9, 8, 12, 10, 11];

/// One point as typed. An empty ID adds a point.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct PointInput {
    pub id: String,
    pub date: String,
    pub value: String,
}

/// A series as typed. An empty ID adds a series.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct SeriesInput {
    pub id: String,
    pub name: String,
    pub points: Vec<PointInput>,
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
    pub shown: bool,
    /// The number of its `--s-type-` colour.
    pub color: u8,
    /// Newest first.
    pub rows: Vec<SeriesRow>,
    /// The values for the form, oldest first.
    pub form: SeriesInput,
}

/// A series that is switched on, in the display currency.
pub(super) struct ShownLine {
    pub name: String,
    pub color: u8,
    pub points: Vec<(NaiveDate, Decimal)>,
    /// A point was left out for want of a rate.
    pub missing: bool,
}

fn hidden(db: &Db) -> ScreenResult<Vec<String>> {
    Ok(db
        .local_setting(HIDDEN)?
        .unwrap_or_default()
        .split(',')
        .filter(|id| !id.is_empty())
        .map(str::to_string)
        .collect())
}

/// Every series as the screen lists it, and the lines to draw.
pub(super) fn series_cards(
    db: &Db,
    ledger: &Ledger,
    currency: Currency,
    today: NaiveDate,
) -> ScreenResult<(Vec<SeriesCard>, Vec<ShownLine>)> {
    let off = hidden(db)?;
    let mut cards = Vec::new();
    let mut lines = Vec::new();
    for (n, series) in all_series(db)?.into_iter().enumerate() {
        let id = series.id.to_string();
        let color = COLORS[n % COLORS.len()];
        let shown = !off.contains(&id);
        let mut rows = Vec::new();
        let mut form = SeriesInput {
            id: id.clone(),
            name: series.name.clone(),
            points: Vec::new(),
        };
        let mut drawn = Vec::new();
        let mut missing = false;
        for p in &series.points {
            // A past value uses that date's rate, like net worth then.
            let value = figure_in(ledger, p.value, currency, p.date.min(today), today);
            match value {
                Some(v) => drawn.push((p.date, v)),
                None => missing = true,
            }
            rows.push(SeriesRow {
                date: p.date.to_string(),
                value: value.map(|v| Amount::new(Money::new(v, currency))),
            });
            form.points.push(PointInput {
                id: p.id.to_string(),
                date: p.date.to_string(),
                value: grouped(value.unwrap_or(p.value.amount)),
            });
        }
        rows.reverse();
        if shown {
            lines.push(ShownLine {
                name: series.name.clone(),
                color,
                points: drawn,
                missing,
            });
        }
        cards.push(SeriesCard {
            id,
            name: series.name,
            shown,
            color,
            rows,
            form,
        });
    }
    Ok((cards, lines))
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
    let mut points: Vec<Point> = Vec::new();
    for (i, typed) in input.points.iter().enumerate() {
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
    };
    db.write(|w| w.save_series(&series))?;
    Ok(())
}

pub fn delete_series(db: &mut Db, id: &str) -> ScreenResult<()> {
    let id: SeriesId = parse_id("id", id)?;
    db.write(|w| w.delete_series(id))?;
    Ok(())
}

/// Switches a series' line on or off on this computer.
pub fn show_series(db: &mut Db, id: &str, shown: bool) -> ScreenResult<()> {
    let id = parse_id::<SeriesId>("id", id)?.to_string();
    let mut off = hidden(db)?;
    off.retain(|other| *other != id);
    if !shown {
        off.push(id);
    }
    db.write(|w| w.set_local_setting(HIDDEN, &off.join(",")))?;
    Ok(())
}

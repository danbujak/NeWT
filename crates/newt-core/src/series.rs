//! Series (spec 033): named lines plotted beside net worth, either dated values
//! typed by hand or worked out from a plan. They are not part of net worth.

use std::collections::HashSet;

use chrono::NaiveDate;
use rusqlite::OptionalExtension;
use rust_decimal::Decimal;

use crate::db::{Columns, Db, Val, Writer};
use crate::error::{Error, Result};
use crate::goals::{figure_text, in_range, parse_figure};
use crate::ids::{SeriesId, SeriesPointId};
use crate::money::{Currency, Money, parse_decimal};
use crate::store::{Queries, rows};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Point {
    pub id: SeriesPointId,
    pub date: NaiveDate,
    /// In the currency it was typed in.
    pub value: Money,
}

/// What a calculated series is worked out from. A year on, the value is
/// `previous × (1 + growth) + saving`; with a `raise`, the saving then grows
/// by that fraction.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Plan {
    pub start: NaiveDate,
    /// In the currency it was typed in.
    pub amount: Money,
    pub saving: Money,
    /// A fraction, not a percent.
    pub growth: Decimal,
    pub raise: Option<Decimal>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Series {
    pub id: SeriesId,
    pub name: String,
    /// By date. Empty for a calculated series.
    pub points: Vec<Point>,
    /// `None` for a series typed point by point.
    pub plan: Option<Plan>,
}

/// Every live series with its live points, oldest series first.
pub fn all_series(db: &Db) -> Result<Vec<Series>> {
    let mut found: Vec<Series> = rows(
        db.conn(),
        "SELECT id, name, start_date, start_amount, saving, growth, saving_raise
         FROM series WHERE deleted_at IS NULL ORDER BY id",
        [],
    )?
    .iter()
    .map(|r| {
        let plan = match r.opt_text(2)? {
            None => None,
            Some(_) => Some(Plan {
                start: r.parse(2)?,
                amount: parse_figure(&r.text(3)?)?,
                saving: parse_figure(&r.text(4)?)?,
                growth: parse_decimal("growth", &r.text(5)?)?,
                raise: r
                    .opt_text(6)?
                    .map(|t| parse_decimal("raise", &t))
                    .transpose()?,
            }),
        };
        Ok(Series {
            id: r.parse(0)?,
            name: r.text(1)?,
            points: Vec::new(),
            plan,
        })
    })
    .collect::<Result<_>>()?;
    for r in rows(
        db.conn(),
        "SELECT id, series_id, date, value FROM series_points
         WHERE deleted_at IS NULL ORDER BY date, id",
        [],
    )? {
        let series: SeriesId = r.parse(1)?;
        if let Some(s) = found.iter_mut().find(|s| s.id == series) {
            s.points.push(Point {
                id: r.parse(0)?,
                date: r.parse(2)?,
                value: parse_figure(&r.text(3)?)?,
            });
        }
    }
    Ok(found)
}

/// A series' own columns, its name first.
fn series_columns(name: &str, plan: Option<&Plan>) -> Columns {
    let figure = |m: Money| figure_text(m.amount.normalize(), m.currency == Currency::USD);
    let rate = |r: Decimal| r.normalize().to_string();
    vec![
        ("name", Val::text(name)),
        ("start_date", Val::opt(plan.map(|p| p.start))),
        ("start_amount", Val::opt(plan.map(|p| figure(p.amount)))),
        ("saving", Val::opt(plan.map(|p| figure(p.saving)))),
        ("growth", Val::opt(plan.map(|p| rate(p.growth)))),
        (
            "saving_raise",
            Val::opt(plan.and_then(|p| p.raise).map(rate)),
        ),
    ]
}

/// The settings that held the one "original plan" before series could be
/// calculated: start year, starting amount, saving and growth.
const OLD_PLAN: [&str; 4] = [
    "projection_plan_year",
    "projection_plan_amount",
    "projection_plan_saving",
    "projection_plan_growth",
];

/// What that plan is called as a series.
pub const OLD_PLAN_NAME: &str = "Original plan";

/// The old plan as a series, if it was set up far enough to be drawn. A value
/// that can't be read leaves the settings as they are, rather than stopping the
/// database from opening.
fn old_plan(value: impl Fn(&str) -> Result<Option<String>>) -> Result<Option<Plan>> {
    let mut text = [const { String::new() }; 4];
    for (found, key) in text.iter_mut().zip(OLD_PLAN) {
        *found = value(key)?.unwrap_or_default();
    }
    Ok(read_old_plan(&text))
}

fn read_old_plan([year, amount, saving, growth]: &[String; 4]) -> Option<Plan> {
    let start = NaiveDate::from_ymd_opt(year.parse().ok()?, 1, 1)?;
    let amount = parse_figure(amount).ok()?;
    Some(Plan {
        start,
        amount,
        saving: match saving.as_str() {
            "" => Money::new(Decimal::ZERO, amount.currency),
            text => parse_figure(text).ok()?,
        },
        growth: match growth.as_str() {
            "" => Decimal::ZERO,
            text => parse_decimal("growth", text).ok()?,
        },
        raise: None,
    })
}

/// True when [`carry_old_plan`] has something to do, read before the database
/// is brought up to date.
pub(crate) fn has_old_plan(conn: &rusqlite::Connection) -> Result<bool> {
    let settings: bool = conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'settings')",
        [],
        |r| r.get(0),
    )?;
    if !settings {
        return Ok(false);
    }
    let plan = old_plan(|key| {
        Ok(conn
            .query_row("SELECT value FROM settings WHERE key = ?1", [key], |r| {
                r.get(0)
            })
            .optional()?)
    })?;
    Ok(plan.is_some())
}

/// Turns the old original plan into a calculated series and empties its
/// settings, in one write. Does nothing once that is done.
pub(crate) fn carry_old_plan(db: &mut Db) -> Result<()> {
    let Some(plan) = old_plan(|key| db.setting(key))? else {
        return Ok(());
    };
    let series = Series {
        id: SeriesId::new(),
        name: OLD_PLAN_NAME.to_string(),
        points: Vec::new(),
        plan: Some(plan),
    };
    db.write(|w| {
        w.save_series(&series)?;
        OLD_PLAN.iter().try_for_each(|key| w.set_setting(key, ""))
    })
}

fn point_columns(series: SeriesId, p: &Point) -> Columns {
    let usd = p.value.currency == Currency::USD;
    vec![
        ("series_id", Val::text(series)),
        ("date", Val::text(p.date)),
        (
            "value",
            Val::text(figure_text(p.value.amount.normalize(), usd)),
        ),
    ]
}

impl Writer<'_> {
    /// Adds a series, or replaces everything in the one with its ID.
    pub fn save_series(&mut self, series: &Series) -> Result<()> {
        let name = series.name.trim();
        if name.is_empty() {
            return Err(Error::invalid("name", "must not be empty"));
        }
        if let Some(plan) = &series.plan {
            if !series.points.is_empty() {
                return Err(Error::invalid("points", "a calculated series has none"));
            }
            if !in_range(plan.amount.amount) || !in_range(plan.saving.amount) {
                return Err(Error::invalid("amount", "that amount is too large"));
            }
        }
        let mut dates = HashSet::new();
        for p in &series.points {
            if !dates.insert(p.date) {
                return Err(Error::invalid("date", "two points have the same date"));
            }
            if !in_range(p.value.amount) {
                return Err(Error::invalid("value", "that amount is too large"));
            }
        }
        let id = series.id.to_string();
        let old: Option<Vec<Option<String>>> = self
            .conn()
            .query_row(
                "SELECT name, start_date, start_amount, saving, growth, saving_raise
                 FROM series WHERE id = ?1 AND deleted_at IS NULL",
                [&id],
                |r| (0..6).map(|i| r.get(i)).collect(),
            )
            .optional()?;
        let after = series_columns(name, series.plan.as_ref());
        match old {
            Some(old) => {
                let before = after
                    .iter()
                    .zip(old)
                    .map(|((column, _), value)| (*column, Val::opt(value)))
                    .collect();
                self.update_row("series", "id", &id, &before, &after)?;
            }
            None => self.insert_row("series", "id", &id, after)?,
        }
        let stored: Vec<(String, Columns)> = rows(
            self.conn(),
            "SELECT id, date, value FROM series_points
             WHERE series_id = ?1 AND deleted_at IS NULL ORDER BY id",
            [&id],
        )?
        .iter()
        .map(|r| {
            let columns = vec![
                ("series_id", Val::text(&id)),
                ("date", Val::text(r.text(1)?)),
                ("value", Val::text(r.text(2)?)),
            ];
            Ok((r.text(0)?, columns))
        })
        .collect::<Result<_>>()?;
        for (point, _) in &stored {
            if !series.points.iter().any(|p| p.id.to_string() == *point) {
                self.soft_delete_row("series_points", point)?;
            }
        }
        for p in &series.points {
            let row = p.id.to_string();
            match stored.iter().find(|(point, _)| *point == row) {
                Some((_, before)) => {
                    let after = point_columns(series.id, p);
                    self.update_row("series_points", "id", &row, before, &after)?;
                }
                None => {
                    self.insert_row("series_points", "id", &row, point_columns(series.id, p))?
                }
            }
        }
        Ok(())
    }

    /// Deletes a series and its points.
    pub fn delete_series(&mut self, id: SeriesId) -> Result<()> {
        let points: Vec<String> = rows(
            self.conn(),
            "SELECT id FROM series_points WHERE series_id = ?1 AND deleted_at IS NULL",
            [id.to_string()],
        )?
        .iter()
        .map(|r| r.text(0))
        .collect::<Result<_>>()?;
        for point in points {
            self.soft_delete_row("series_points", &point)?;
        }
        self.soft_delete_row("series", &id.to_string())
    }
}

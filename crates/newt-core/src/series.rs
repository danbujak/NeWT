//! Series (spec 033): named lines of dated values typed by hand, plotted
//! beside net worth. They are not part of net worth.

use std::collections::HashSet;

use chrono::NaiveDate;
use rusqlite::OptionalExtension;

use crate::db::{Columns, Db, Val, Writer};
use crate::error::{Error, Result};
use crate::goals::{figure_text, in_range, parse_figure};
use crate::ids::{SeriesId, SeriesPointId};
use crate::money::{Currency, Money};
use crate::store::rows;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Point {
    pub id: SeriesPointId,
    pub date: NaiveDate,
    /// In the currency it was typed in.
    pub value: Money,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Series {
    pub id: SeriesId,
    pub name: String,
    /// By date.
    pub points: Vec<Point>,
}

/// Every live series with its live points, oldest series first.
pub fn all_series(db: &Db) -> Result<Vec<Series>> {
    let mut found: Vec<Series> = rows(
        db.conn(),
        "SELECT id, name FROM series WHERE deleted_at IS NULL ORDER BY id",
        [],
    )?
    .iter()
    .map(|r| {
        Ok(Series {
            id: r.parse(0)?,
            name: r.text(1)?,
            points: Vec::new(),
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
    /// Adds a series, or replaces the name and points of the one with its ID.
    pub fn save_series(&mut self, series: &Series) -> Result<()> {
        let name = series.name.trim();
        if name.is_empty() {
            return Err(Error::invalid("name", "must not be empty"));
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
        let old: Option<String> = self
            .conn()
            .query_row(
                "SELECT name FROM series WHERE id = ?1 AND deleted_at IS NULL",
                [&id],
                |r| r.get(0),
            )
            .optional()?;
        let after = vec![("name", Val::text(name))];
        match old {
            Some(old) => {
                let before = vec![("name", Val::text(old))];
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

//! Setting up a year's rows to fill in from a private file (spec 036). No
//! amount is ever written or changed.

use chrono::NaiveDate;
use rust_decimal::Decimal;
use serde::Deserialize;

use crate::db::Db;
use crate::error::{Error, Result};
use crate::ids::IncomeLineId;
use crate::income_lines::{Category, CategoryType, Line, categories, first_day, rows_of_lines};
use crate::income_sections::{not_counted, sections, year_section};
use crate::money::Currency;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    #[serde(default, rename = "row")]
    rows: Vec<Entry>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Entry {
    year: i32,
    #[serde(rename = "type")]
    kind: String,
    category: String,
    currency: String,
    #[serde(default)]
    source: String,
    #[serde(default)]
    note: String,
    /// A dated payment; without it the row is a whole year's total.
    date: Option<String>,
}

/// What happens to one row of the file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RowOutcome {
    /// A new blank row.
    Added,
    /// An entry with no source or note is given the row's.
    Described,
    /// Already there.
    Kept,
}

#[derive(Debug)]
pub struct PlannedRow {
    pub outcome: RowOutcome,
    /// Such as `2030  saving "Investments"  Bank: new money`.
    pub label: String,
    /// The amount of the entry it matched, as stored.
    pub amount: Option<String>,
}

#[derive(Debug, Default)]
pub struct RowPlan {
    pub rows: Vec<PlannedRow>,
    /// Entries of the file's years and categories that match no row.
    pub unmatched: Vec<String>,
    save: Vec<Line>,
}

impl RowPlan {
    pub fn is_empty(&self) -> bool {
        self.save.is_empty()
    }
}

fn text(value: &str) -> Option<String> {
    Some(value.trim())
        .filter(|t| !t.is_empty())
        .map(str::to_string)
}

fn same_words(a: Option<&str>, b: Option<&str>) -> bool {
    a.unwrap_or_default().to_lowercase() == b.unwrap_or_default().to_lowercase()
}

fn label(year: i32, category: &Category, source: Option<&str>, note: Option<&str>) -> String {
    format!(
        "{year}  {} \"{}\"  {}: {}",
        category.kind.name(),
        category.name,
        source.unwrap_or("-"),
        note.unwrap_or("-")
    )
}

fn amount_of(line: &Line) -> Option<String> {
    (!line.blank).then(|| format!("{} {}", line.amount.normalize(), line.currency))
}

/// Reads the file and says what would be added. Each row takes at most one
/// existing entry in its currency: one saying the same, else one with no source
/// or note.
pub fn plan_rows(db: &Db, file: &str) -> Result<RowPlan> {
    let file: File = toml::from_str(file).map_err(|e| Error::invalid("file", e.to_string()))?;
    let all = categories(db)?;
    let stored = rows_of_lines(db)?;

    let mut wanted = Vec::new();
    for entry in &file.rows {
        let category = CategoryType::parse(&entry.kind)
            .and_then(|kind| {
                all.iter().find(|c| {
                    c.kind == kind && c.name.to_lowercase() == entry.category.to_lowercase()
                })
            })
            .ok_or_else(|| {
                Error::invalid(
                    "category",
                    format!("there is no {} category {:?}", entry.kind, entry.category),
                )
            })?;
        let currency = match entry.currency.as_str() {
            "CAD" => Currency::CAD,
            "USD" => Currency::USD,
            _ => return Err(Error::invalid("currency", "choose CAD or USD")),
        };
        let date = match &entry.date {
            Some(date) => date
                .parse::<NaiveDate>()
                .map_err(|_| Error::invalid("date", format!("{date:?} is not a date")))?,
            None => NaiveDate::from_ymd_opt(entry.year, 12, 31)
                .ok_or_else(|| Error::invalid("year", "that is not a year"))?,
        };
        let line = Line {
            id: IncomeLineId::new(),
            year: entry.year,
            date,
            from: first_day(date, entry.date.is_none()),
            category_id: category.id,
            amount: Decimal::ZERO,
            currency,
            source: text(&entry.source),
            note: text(&entry.note),
            whole_year: entry.date.is_none(),
            blank: true,
            section_id: None,
        };
        if line.source.is_none() && line.note.is_none() {
            return Err(Error::invalid("note", "a row needs a source or a note"));
        }
        wanted.push((line, category));
    }
    // Rows go in, and are matched with, each year's whole-year section.
    let all_sections = sections(db)?;
    for (line, _) in &mut wanted {
        if let Some(why) = not_counted(&all_sections, line.year) {
            return Err(Error::invalid("year", why));
        }
        line.section_id = year_section(&all_sections, line.year).map(|s| s.id);
    }

    let mut taken = vec![false; stored.len()];
    let mut matched: Vec<Option<usize>> = vec![None; wanted.len()];
    // Rows said the same first, so that an undescribed entry isn't taken from
    // them; within each, the same date first.
    for (described, same_date) in [(true, true), (true, false), (false, true), (false, false)] {
        for (at, (row, _)) in wanted.iter().enumerate() {
            if matched[at].is_some() {
                continue;
            }
            let found = (0..stored.len()).find(|&i| {
                let have = &stored[i];
                !taken[i]
                    && row.section_id.is_some()
                    && have.section_id == row.section_id
                    && have.category_id == row.category_id
                    && have.currency == row.currency
                    && (!same_date || have.date == row.date)
                    && if described {
                        same_words(have.source.as_deref(), row.source.as_deref())
                            && same_words(have.note.as_deref(), row.note.as_deref())
                    } else {
                        have.source.is_none() && have.note.is_none()
                    }
            });
            if let Some(i) = found {
                taken[i] = true;
                matched[at] = Some(i);
            }
        }
    }

    let mut plan = RowPlan::default();
    for ((row, category), found) in wanted.iter().zip(&matched) {
        let said = label(
            row.year,
            category,
            row.source.as_deref(),
            row.note.as_deref(),
        );
        let (outcome, amount) = match found.map(|i| &stored[i]) {
            None => {
                plan.save.push(row.clone());
                (RowOutcome::Added, None)
            }
            Some(have) if have.source.is_none() && have.note.is_none() => {
                plan.save.push(Line {
                    source: row.source.clone(),
                    note: row.note.clone(),
                    ..have.clone()
                });
                (RowOutcome::Described, amount_of(have))
            }
            Some(have) => (RowOutcome::Kept, amount_of(have)),
        };
        plan.rows.push(PlannedRow {
            outcome,
            label: said,
            amount,
        });
    }
    for (i, have) in stored.iter().enumerate() {
        let listed = wanted.iter().find(|(row, _)| {
            row.section_id.is_some()
                && row.section_id == have.section_id
                && row.category_id == have.category_id
        });
        if let (false, Some((_, category))) = (taken[i], listed) {
            let said = label(
                have.year,
                category,
                have.source.as_deref(),
                have.note.as_deref(),
            );
            plan.unmatched.push(format!(
                "{said}  {}",
                amount_of(have).unwrap_or_else(|| "blank".to_string())
            ));
        }
    }
    Ok(plan)
}

impl crate::db::Writer<'_> {
    pub fn add_income_rows(&mut self, plan: &RowPlan) -> Result<()> {
        plan.save.iter().try_for_each(|l| self.save_income_line(l))
    }
}

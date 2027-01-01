//! Named income sections (spec 036): each holds the lines of one period within
//! a year, such as a whole year or a quarter.

use std::collections::BTreeSet;

use chrono::{Datelike, Months, NaiveDate};

use crate::db::{Columns, Db, Val, Writer};
use crate::error::{Error, Result};
use crate::ids::{IncomeLineId, IncomeSectionId};
use crate::store::rows;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Section {
    pub id: IncomeSectionId,
    pub name: String,
    /// The first and last day it covers, both in one year.
    pub from: NaiveDate,
    pub to: NaiveDate,
    /// Whether the Years table and charts add up its lines. No two counted
    /// sections share a day.
    pub counted: bool,
}

impl Section {
    /// The year its lines count in.
    pub fn year(&self) -> i32 {
        self.to.year()
    }

    pub fn is_whole_year(&self) -> bool {
        (self.from.month(), self.from.day()) == (1, 1)
            && (self.to.month(), self.to.day()) == (12, 31)
    }

    fn overlaps(&self, other: &Section) -> bool {
        self.from <= other.to && other.from <= self.to
    }
}

/// 1 January and 31 December of `year`.
pub fn year_period(year: i32) -> Result<(NaiveDate, NaiveDate)> {
    NaiveDate::from_ymd_opt(year, 1, 1)
        .zip(NaiveDate::from_ymd_opt(year, 12, 31))
        .ok_or_else(|| Error::invalid("year", "that is not a year"))
}

/// Every live section, the latest period first.
pub fn sections(db: &Db) -> Result<Vec<Section>> {
    read_sections(db.conn())
}

fn read_sections(conn: &rusqlite::Connection) -> Result<Vec<Section>> {
    let mut found = rows(
        conn,
        "SELECT id, name, from_date, to_date, counted
         FROM income_sections WHERE deleted_at IS NULL ORDER BY id",
        [],
    )?
    .iter()
    .map(|r| {
        Ok(Section {
            id: r.parse(0)?,
            name: r.text(1)?,
            from: r.parse(2)?,
            to: r.parse(3)?,
            counted: r.int(4)? != 0,
        })
    })
    .collect::<Result<Vec<_>>>()?;
    // A whole year goes before the parts of it that end with it.
    found.sort_by_key(|s| (std::cmp::Reverse(s.to), s.from, s.id));
    Ok(found)
}

/// The counted section whose days `section` would share.
pub fn counted_over<'a>(all: &'a [Section], section: &Section) -> Option<&'a Section> {
    all.iter()
        .find(|o| o.id != section.id && o.counted && o.overlaps(section))
}

/// The section that stands for the whole of `year`: a whole-year one, the
/// counted one if there are several.
pub fn year_section(all: &[Section], year: i32) -> Option<&Section> {
    let whole = || all.iter().filter(|s| s.year() == year && s.is_whole_year());
    whole().find(|s| s.counted).or_else(|| whole().next())
}

/// Why a file's lines or rows for `year` wouldn't be added into the Years
/// table, if they wouldn't: they go in its whole-year section, which isn't
/// counted, or would be made beside a counted part of the year.
pub(crate) fn not_counted(all: &[Section], year: i32) -> Option<String> {
    let blocking = match year_section(all, year) {
        Some(found) if found.counted => return None,
        Some(found) => all
            .iter()
            .find(|s| s.counted && s.overlaps(found))
            .unwrap_or(found),
        None => all.iter().find(|s| s.counted && s.year() == year)?,
    };
    Some(format!(
        "{year}: the lines would not be counted in Years, because of the section {}. \
         In Sections, make the whole of {year} the counted one first",
        blocking.name
    ))
}

/// `name`, or `name (2)` and so on if it is taken.
fn free_name(all: &[Section], name: &str) -> String {
    let taken: BTreeSet<String> = all.iter().map(|s| s.name.to_lowercase()).collect();
    let mut found = name.to_string();
    let mut n = 2;
    while taken.contains(&found.to_lowercase()) {
        found = format!("{name} ({n})");
        n += 1;
    }
    found
}

/// The same day as `date`, moved by as far as `to` is from `from`.
pub(crate) fn moved(date: NaiveDate, from: NaiveDate, to: NaiveDate) -> NaiveDate {
    let months = (to.year() - from.year()) * 12 + to.month() as i32 - from.month() as i32;
    let by = Months::new(months.unsigned_abs());
    if months < 0 {
        date.checked_sub_months(by)
    } else {
        date.checked_add_months(by)
    }
    .unwrap_or(date)
}

fn section_columns(s: &Section) -> Columns {
    vec![
        ("name", Val::text(&s.name)),
        ("from_date", Val::text(s.from)),
        ("to_date", Val::text(s.to)),
        ("counted", Val::Int(s.counted.into())),
    ]
}

impl Writer<'_> {
    pub(crate) fn income_sections(&self) -> Result<Vec<Section>> {
        read_sections(self.conn())
    }

    /// Adds or changes a section. Its lines count in its year, and those that
    /// cover the whole section move with its period.
    pub fn save_income_section(&mut self, section: &Section) -> Result<()> {
        let mut new = section.clone();
        new.name = new.name.trim().to_string();
        if new.name.is_empty() {
            return Err(Error::invalid("name", "enter a name"));
        }
        if new.from > new.to {
            return Err(Error::invalid("from", "starts after it ends"));
        }
        if new.from.year() != new.to.year() {
            return Err(Error::invalid("to", "keep the period within one year"));
        }
        if !(1900..=2200).contains(&new.year()) {
            return Err(Error::invalid("to", "that is not a year"));
        }
        let all = self.income_sections()?;
        if all
            .iter()
            .any(|s| s.id != new.id && s.name.to_lowercase() == new.name.to_lowercase())
        {
            return Err(Error::invalid(
                "name",
                "there is already one with that name",
            ));
        }
        if new.counted
            && let Some(other) = counted_over(&all, &new)
        {
            return Err(Error::invalid(
                "counted",
                format!(
                    "{} already counts these dates: untick it there first",
                    other.name
                ),
            ));
        }
        match all.iter().find(|s| s.id == new.id) {
            Some(old) => {
                self.update_row(
                    "income_sections",
                    "id",
                    &new.id.to_string(),
                    &section_columns(old),
                    &section_columns(&new),
                )?;
                self.move_lines(old, &new)
            }
            None => self.insert_row(
                "income_sections",
                "id",
                &new.id.to_string(),
                section_columns(&new),
            ),
        }
    }

    fn move_lines(&mut self, old: &Section, new: &Section) -> Result<()> {
        if (old.from, old.to) == (new.from, new.to) {
            return Ok(());
        }
        for mut line in self.income_lines_in(new.id)? {
            line.year = new.year();
            if line.whole_year {
                (line.from, line.date) = (new.from, new.to);
            }
            self.save_income_line(&line)?;
        }
        Ok(())
    }

    /// Deletes a section and its lines.
    pub fn delete_income_section(&mut self, id: IncomeSectionId) -> Result<()> {
        let lines: Vec<IncomeLineId> = self.income_lines_in(id)?.iter().map(|l| l.id).collect();
        for line in lines {
            self.delete_income_line(line)?;
        }
        self.soft_delete_row("income_sections", &id.to_string())
    }

    /// The section a line of `year` with none goes in, made if there is no
    /// whole-year one. It is named after the year.
    pub(crate) fn year_section(&mut self, year: i32) -> Result<IncomeSectionId> {
        let all = self.income_sections()?;
        if let Some(found) = year_section(&all, year) {
            return Ok(found.id);
        }
        let (from, to) = year_period(year)?;
        let mut section = Section {
            id: IncomeSectionId::new(),
            name: free_name(&all, &year.to_string()),
            from,
            to,
            counted: true,
        };
        section.counted = counted_over(&all, &section).is_none();
        self.save_income_section(&section)?;
        Ok(section.id)
    }
}

/// Puts the lines of a file from before sections into one section per year.
pub(crate) fn carry_lines(db: &mut Db) -> Result<()> {
    if crate::income_lines::rows_of_lines(db)?
        .iter()
        .all(|l| l.section_id.is_some())
    {
        return Ok(());
    }
    db.write(|w| w.file_income_lines())
}

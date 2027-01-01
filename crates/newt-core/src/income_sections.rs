//! Named income sections (spec 036): each holds the lines of one period within
//! a year, such as a whole year or a quarter.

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

    /// Whether it is named after its year, such as 2030. That one is the year
    /// in the Years table and charts; any other only draws its own money flow.
    /// Names are unique, so nothing is added up twice.
    pub fn counted(&self) -> bool {
        self.name.trim() == self.year().to_string()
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
        "SELECT id, name, from_date, to_date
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
        })
    })
    .collect::<Result<Vec<_>>>()?;
    // A whole year goes before the parts of it that end with it.
    found.sort_by_key(|s| (std::cmp::Reverse(s.to), s.from, s.id));
    Ok(found)
}

/// The section that is `year` in the Years table: the one named after it.
pub fn year_section(all: &[Section], year: i32) -> Option<&Section> {
    all.iter().find(|s| s.year() == year && s.counted())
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
        ("counted", Val::Int(s.counted().into())),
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
        if new.name.len() == 4
            && new
                .name
                .parse::<i32>()
                .is_ok_and(|named| named != new.year())
        {
            return Err(Error::invalid(
                "to",
                format!("an entry named {} needs dates in {}", new.name, new.name),
            ));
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

    /// The section a line of `year` with none goes in: the one named after the
    /// year, made if there is none.
    pub(crate) fn year_section(&mut self, year: i32) -> Result<IncomeSectionId> {
        let all = self.income_sections()?;
        if let Some(found) = year_section(&all, year) {
            return Ok(found.id);
        }
        let (from, to) = year_period(year)?;
        let section = Section {
            id: IncomeSectionId::new(),
            name: year.to_string(),
            from,
            to,
        };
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

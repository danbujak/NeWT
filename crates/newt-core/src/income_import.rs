//! Bringing yearly income figures and lines in from a file (spec 036,
//! "Bringing figures in"). [`plan_income`] reads the file against the database
//! and says what would change; [`Writer::import_income`] saves that plan.
//!
//! A line's sign is never changed unless the file answers `sign = "opposite"`.

use std::collections::{BTreeMap, BTreeSet};

use chrono::{Datelike, NaiveDate};
use rust_decimal::Decimal;
use serde::Deserialize;

use crate::db::{Db, Writer};
use crate::error::{Error, Result};
use crate::goals::in_range;
use crate::ids::{IncomeCategoryId, IncomeLineId, IncomeSectionId};
use crate::income::{Figure, IncomeYear, income_years};
use crate::income_lines::{
    Category, CategoryType, CountsAs, Direction, Line, categories, first_day, lines,
};
use crate::income_sections::{not_counted, sections, year_section};
use crate::money::{Currency, parse_decimal};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    #[serde(default, rename = "year")]
    years: Vec<FileYear>,
    #[serde(default, rename = "category")]
    categories: Vec<FileCategory>,
    #[serde(default, rename = "line")]
    lines: Vec<FileLine>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FileCategory {
    #[serde(rename = "type")]
    kind: String,
    name: String,
    counts_as: Option<String>,
    direction: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FileLine {
    year: i32,
    date: String,
    #[serde(rename = "type")]
    kind: String,
    category: String,
    amount: String,
    currency: String,
    source: Option<String>,
    note: Option<String>,
    #[serde(default)]
    whole_year: bool,
    sign: Option<String>,
}

#[derive(Deserialize)]
struct FileYear {
    year: i32,
    usd_rate: Option<String>,
    // The figures. Amounts are strings, so TOML can't read one as floating
    // point.
    #[serde(flatten)]
    figures: BTreeMap<String, String>,
}

/// One figure or rate that would be added, replaced or removed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Change {
    pub year: i32,
    /// A figure's name, or `usd_rate`.
    pub what: &'static str,
    pub old: Option<Decimal>,
    pub new: Option<Decimal>,
}

/// The answer to a line that goes against its category's usual direction.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sign {
    /// Store it as written.
    AsTyped,
    /// Store it negated.
    Opposite,
}

/// A year's total of one type in one currency, signed as stored.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TypeTotal {
    pub kind: CategoryType,
    pub currency: Currency,
    pub total: Decimal,
}

/// Why a line is worth a second look.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Against {
    /// A refund in deductions, stored as written.
    MoneyBack,
    /// Against the usual direction, with the file's answer.
    Answered(Sign),
    /// Against the usual direction with no answer: the type's total for the
    /// year with the line each way. Nothing can be imported.
    NeedsAnswer {
        as_typed: Decimal,
        opposite: Decimal,
    },
}

/// One line of the file, as read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlannedLine {
    pub year: i32,
    pub date: NaiveDate,
    pub kind: CategoryType,
    pub category: String,
    /// With the sign it has in the file.
    pub typed: Decimal,
    pub currency: Currency,
    pub whole_year: bool,
    pub against: Option<Against>,
}

/// The lines of one year the file has lines for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LineYear {
    pub year: i32,
    /// Totals of the file's lines. One without an answer counts as typed.
    pub totals: Vec<TypeTotal>,
    /// Stored lines the file doesn't have, which would be removed.
    pub removed: usize,
    /// Lines that would be added.
    pub added: usize,
}

/// What an import would do.
#[derive(Clone, Debug, Default)]
pub struct IncomePlan {
    pub changes: Vec<Change>,
    /// Categories the file names that are there already.
    pub matched: Vec<(CategoryType, String)>,
    /// Categories the file would create.
    pub created: Vec<(CategoryType, String)>,
    /// Categories already there whose "counts as" the file changes.
    pub recounted: Vec<(CategoryType, String, CountsAs)>,
    /// The same, as they were and as they would be.
    changed_categories: Vec<(Category, Category)>,
    /// Every line of the file, in its order.
    pub lines: Vec<PlannedLine>,
    pub line_years: Vec<LineYear>,
    /// The stored lines that would be removed, amounts as stored.
    pub removed: Vec<PlannedLine>,
    new_categories: Vec<Category>,
    add: Vec<Line>,
    remove: Vec<IncomeLineId>,
    /// The stored lines of each listed year's section when the plan was made.
    lines_were: Vec<(IncomeSectionId, Vec<Line>)>,
    /// The year records that change, as they would be stored.
    years: Vec<IncomeYear>,
    /// The same records as they were when the plan was made.
    was: Vec<Option<IncomeYear>>,
}

impl IncomePlan {
    /// Whether saving it would write nothing.
    pub fn is_empty(&self) -> bool {
        self.years.is_empty()
            && self.new_categories.is_empty()
            && self.changed_categories.is_empty()
            && self.add.is_empty()
            && self.remove.is_empty()
    }

    /// How many lines need a `sign` answer before anything can be imported.
    pub fn unanswered(&self) -> usize {
        self.lines
            .iter()
            .filter(|l| matches!(l.against, Some(Against::NeedsAnswer { .. })))
            .count()
    }
}

fn bad(message: impl Into<String>) -> Error {
    Error::Import(format!("the income file: {}", message.into()))
}

fn number(year: i32, what: &str, text: &str) -> Result<Decimal> {
    let value = parse_decimal("amount", text.trim())
        .map_err(|_| bad(format!("{year} {what}: \"{text}\" is not an amount")))?;
    if !in_range(value) {
        return Err(bad(format!("{year} {what}: that amount is too large")));
    }
    Ok(value)
}

fn kind_of(text: &str, what: &str) -> Result<CategoryType> {
    CategoryType::parse(text).ok_or_else(|| {
        bad(format!(
            "{what}: \"{text}\" is not a type (income, deductions, saving, spending or rental)"
        ))
    })
}

fn key(kind: CategoryType, name: &str) -> (CategoryType, String) {
    (kind, name.trim().to_lowercase())
}

/// Matches the file's categories to the stored ones by type and name, and
/// makes the ones that aren't there. Returns every category a line can name.
fn plan_categories(
    db: &Db,
    listed: &[FileCategory],
    plan: &mut IncomePlan,
) -> Result<BTreeMap<(CategoryType, String), Category>> {
    let mut found: BTreeMap<_, _> = categories(db)?
        .into_iter()
        .map(|c| (key(c.kind, &c.name), c))
        .collect();
    let mut seen = BTreeSet::new();
    for entry in listed {
        let name = entry.name.trim();
        let what = format!("category \"{name}\"");
        if name.is_empty() {
            return Err(bad("a category has no name"));
        }
        let kind = kind_of(&entry.kind, &what)?;
        let counts_as = match &entry.counts_as {
            None => CountsAs::Nothing,
            Some(text) => CountsAs::parse(text)
                .filter(|c| kind.counts_as_choices().contains(c))
                .ok_or_else(|| {
                    bad(format!(
                        "{what}: counts_as \"{text}\" doesn't go with {}",
                        kind.name()
                    ))
                })?,
        };
        let direction = match &entry.direction {
            None if kind == CategoryType::Income => Direction::In,
            None => Direction::Out,
            Some(text) => Direction::parse(text)
                .ok_or_else(|| bad(format!("{what}: direction is \"in\" or \"out\"")))?,
        };
        if !seen.insert(key(kind, name)) {
            return Err(bad(format!("{what} is listed twice")));
        }
        if let Some(old) = found.get(&key(kind, name)) {
            plan.matched.push((kind, old.name.clone()));
            if entry.counts_as.is_some() && old.counts_as != counts_as {
                let mut new = old.clone();
                new.counts_as = counts_as;
                plan.recounted.push((kind, new.name.clone(), counts_as));
                plan.changed_categories.push((old.clone(), new.clone()));
                found.insert(key(kind, name), new);
            }
            continue;
        }
        let new = Category {
            id: IncomeCategoryId::new(),
            name: name.to_string(),
            kind,
            counts_as,
            direction,
            // Set when saved: last in its type.
            sort_order: 0,
        };
        plan.created.push((kind, new.name.clone()));
        plan.new_categories.push(new.clone());
        found.insert(key(kind, name), new);
    }
    Ok(found)
}

fn optional_text(text: Option<&str>) -> Option<String> {
    text.map(str::trim)
        .filter(|t| !t.is_empty())
        .map(str::to_string)
}

/// The `n`th line of the file, checked, with what is to be stored.
fn plan_line(
    entry: &FileLine,
    n: usize,
    categories: &BTreeMap<(CategoryType, String), Category>,
) -> Result<(Line, PlannedLine)> {
    let year = entry.year;
    let what = format!("line {n} ({year}, {})", entry.category.trim());
    if !(1900..=2200).contains(&year) {
        return Err(bad(format!("{what}: {year} is not a year")));
    }
    let date: NaiveDate = entry.date.trim().parse().map_err(|_| {
        bad(format!(
            "{what}: \"{}\" is not a date (YYYY-MM-DD)",
            entry.date
        ))
    })?;
    if entry.whole_year && (date.year(), date.month(), date.day()) != (year, 12, 31) {
        return Err(bad(format!(
            "{what}: a whole-year total is dated {year}-12-31"
        )));
    }
    let kind = kind_of(&entry.kind, &what)?;
    let category = categories.get(&key(kind, &entry.category)).ok_or_else(|| {
        bad(format!(
            "{what}: there is no {} category of that name, in NeWT or in the file",
            kind.name()
        ))
    })?;
    let typed = number(year, "amount", &entry.amount)?;
    if typed.is_zero() {
        return Err(bad(format!("{what}: leave out a line with no amount")));
    }
    let currency = match entry.currency.trim() {
        "CAD" => Currency::CAD,
        "USD" => Currency::USD,
        _ => return Err(bad(format!("{what}: currency is \"CAD\" or \"USD\""))),
    };
    let sign = match entry.sign.as_deref() {
        None => None,
        Some("as-typed") => Some(Sign::AsTyped),
        Some("opposite") => Some(Sign::Opposite),
        Some(_) => {
            return Err(bad(format!("{what}: sign is \"as-typed\" or \"opposite\"")));
        }
    };
    let is_against = category.direction.apply(typed) < Decimal::ZERO;
    let needs_answer = is_against && kind != CategoryType::Deductions;
    if sign == Some(Sign::Opposite) && !needs_answer {
        return Err(bad(format!(
            "{what}: this line is stored as written, so take out sign = \"opposite\""
        )));
    }
    let mut amount = typed;
    let mut note = optional_text(entry.note.as_deref());
    let against = match sign {
        _ if !is_against => None,
        _ if !needs_answer => Some(Against::MoneyBack),
        Some(answer) => {
            if answer == Sign::Opposite {
                amount = -typed;
                let was = format!("Typed as {} in the spreadsheet", typed.normalize());
                note = Some(match note {
                    Some(note) => format!("{note}; {was}"),
                    None => was,
                });
            }
            Some(Against::Answered(answer))
        }
        // The totals are filled in once every line is read.
        None => Some(Against::NeedsAnswer {
            as_typed: Decimal::ZERO,
            opposite: Decimal::ZERO,
        }),
    };
    let line = Line {
        id: IncomeLineId::new(),
        year,
        date,
        from: first_day(date, entry.whole_year),
        category_id: category.id,
        amount,
        currency,
        source: optional_text(entry.source.as_deref()),
        note,
        whole_year: entry.whole_year,
        blank: false,
        section_id: None,
    };
    let planned = PlannedLine {
        year,
        date,
        kind,
        category: category.name.clone(),
        typed,
        currency,
        whole_year: entry.whole_year,
        against,
    };
    Ok((line, planned))
}

/// Whether two lines say the same thing, whatever their IDs.
fn same_line(a: &Line, b: &Line) -> bool {
    let id = IncomeLineId::default();
    // A file says no first day or section, so those set here don't count.
    let (from, section_id) = (a.from, a.section_id);
    Line { id, ..a.clone() }
        == Line {
            id,
            from,
            section_id,
            ..b.clone()
        }
}

/// Reads the categories and lines of the file into the plan. Each year with
/// lines has its stored lines replaced by them; one that is already stored
/// just as the file has it is left alone.
fn plan_lines(db: &Db, file: &File, plan: &mut IncomePlan) -> Result<()> {
    let known = plan_categories(db, &file.categories, plan)?;
    let mut new_lines: BTreeMap<i32, Vec<Line>> = BTreeMap::new();
    let mut totals: BTreeMap<(i32, CategoryType, Currency), Decimal> = BTreeMap::new();
    for (n, entry) in (1..).zip(&file.lines) {
        let (line, planned) = plan_line(entry, n, &known)?;
        // A category only a line names, which is there already.
        let named = (planned.kind, planned.category.clone());
        if !plan.matched.contains(&named) && !plan.created.contains(&named) {
            plan.matched.push(named);
        }
        *totals
            .entry((line.year, planned.kind, line.currency))
            .or_default() += line.amount;
        new_lines.entry(line.year).or_default().push(line);
        plan.lines.push(planned);
    }
    for line in &mut plan.lines {
        if let Some(Against::NeedsAnswer { as_typed, opposite }) = &mut line.against {
            *as_typed = totals[&(line.year, line.kind, line.currency)];
            *opposite = *as_typed - line.typed - line.typed;
        }
    }
    let stored = lines(db)?;
    let all_sections = sections(db)?;
    for (year, mut new) in new_lines {
        if let Some(why) = not_counted(&all_sections, year) {
            return Err(bad(why));
        }
        // A file's lines replace those of the year's whole-year section.
        let section = year_section(&all_sections, year).map(|s| s.id);
        for line in &mut new {
            line.section_id = section;
        }
        let were: Vec<Line> = stored
            .iter()
            .filter(|l| section.is_some() && l.section_id == section)
            .cloned()
            .collect();
        let mut unmatched: Vec<&Line> = were.iter().collect();
        let before = plan.add.len();
        for line in new {
            match unmatched.iter().position(|old| same_line(old, &line)) {
                Some(at) => {
                    unmatched.swap_remove(at);
                }
                None => plan.add.push(line),
            }
        }
        plan.line_years.push(LineYear {
            year,
            totals: totals
                .iter()
                .filter(|((y, ..), _)| *y == year)
                .map(|(&(_, kind, currency), &total)| TypeTotal {
                    kind,
                    currency,
                    total,
                })
                .collect(),
            removed: unmatched.len(),
            added: plan.add.len() - before,
        });
        plan.remove.extend(unmatched.iter().map(|l| l.id));
        for old in unmatched {
            if let Some(c) = known.values().find(|c| c.id == old.category_id) {
                plan.removed.push(PlannedLine {
                    year,
                    date: old.date,
                    kind: c.kind,
                    category: c.name.clone(),
                    typed: old.amount,
                    currency: old.currency,
                    whole_year: old.whole_year,
                    against: None,
                });
            }
        }
        if let Some(section) = section {
            plan.lines_were.push((section, were));
        }
    }
    Ok(())
}

/// Reads `text` against the database, writing nothing.
pub fn plan_income(db: &Db, text: &str) -> Result<IncomePlan> {
    let file: File = toml::from_str(text).map_err(|e| bad(e.to_string()))?;
    let stored = income_years(db)?;
    let mut plan = IncomePlan::default();
    plan_lines(db, &file, &mut plan)?;
    let mut listed = BTreeSet::new();
    for entry in file.years {
        let year = entry.year;
        if !(1900..=2200).contains(&year) {
            return Err(bad(format!("{year} is not a year")));
        }
        if !listed.insert(year) {
            return Err(bad(format!("{year} is listed twice")));
        }
        let old = stored.iter().find(|y| y.year == year);
        let mut new = IncomeYear::new(year);
        if let Some(old) = old {
            new.id = old.id;
        }
        if let Some(rate) = &entry.usd_rate {
            let rate = number(year, "usd_rate", rate)?;
            if rate <= Decimal::ZERO {
                return Err(bad(format!("{year}: a rate must be more than 0")));
            }
            new.usd_rate = Some(rate);
        }
        for (name, text) in &entry.figures {
            let figure = Figure::ALL
                .into_iter()
                .find(|f| f.name() == name)
                .ok_or_else(|| bad(format!("{year}: there is no figure called {name}")))?;
            new.figures.insert(figure, number(year, name, text)?);
        }
        let before = plan.changes.len();
        let mut compare = |what, old: Option<Decimal>, new: Option<Decimal>| {
            if old != new {
                plan.changes.push(Change {
                    year,
                    what,
                    old,
                    new,
                });
            }
        };
        compare("usd_rate", old.and_then(|y| y.usd_rate), new.usd_rate);
        for figure in Figure::ALL {
            compare(
                figure.name(),
                old.and_then(|y| y.figures.get(&figure).copied()),
                new.figures.get(&figure).copied(),
            );
        }
        if plan.changes.len() > before {
            plan.was.push(old.cloned());
            plan.years.push(new);
        }
    }
    Ok(plan)
}

impl Writer<'_> {
    /// Saves a plan made by [`plan_income`], refused while a line needs an
    /// answer, or if the years it changes were saved since.
    pub fn import_income(&mut self, plan: &IncomePlan) -> Result<()> {
        let unanswered = plan.unanswered();
        if unanswered > 0 {
            return Err(Error::Import(format!(
                "{unanswered} line(s) need a sign answer: add sign = \"as-typed\" or \"opposite\""
            )));
        }
        let changed = || {
            Error::Import("the income figures changed while this was running: run it again".into())
        };
        for (year, was) in plan.years.iter().zip(&plan.was) {
            if self.income_year(year.year)? != *was {
                return Err(changed());
            }
            self.save_income_year(year)?;
        }
        for (section, were) in &plan.lines_were {
            if self.income_lines_with_amounts(*section)? != *were {
                return Err(changed());
            }
        }
        for (was, new) in &plan.changed_categories {
            if self.category(was.id)?.as_ref() != Some(was) {
                return Err(changed());
            }
            self.save_income_category(new)?;
        }
        for category in &plan.new_categories {
            self.save_income_category(category)?;
        }
        for &id in &plan.remove {
            self.delete_income_line(id)?;
        }
        for line in &plan.add {
            self.save_income_line(line)?;
        }
        Ok(())
    }
}

//! Retirement (spec 031): the income levels, the sources of money with their
//! yearly rates, and what today's money pays a year, counted four ways.

use std::collections::{HashMap, HashSet};

use chrono::NaiveDate;
use rusqlite::OptionalExtension;
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};

use crate::calc::{Ledger, Valuation};
use crate::db::{Columns, Db, Val, Writer};
use crate::error::{Error, Result};
use crate::goals::{figure_text, in_range, parse_figure};
use crate::ids::{AccountId, AssetClassId, RetirementLevelId, RetirementSourceId};
use crate::model::AssetClass;
use crate::money::{Currency, Money, parse_decimal};
use crate::store::{Queries, rows};

const DESIRED_INCOME: &str = "retirement_desired_income";
/// The classes whose money counts differently since sources are made of
/// classes, one to a line, until the sources are saved.
pub(crate) const MOVED_CLASSES: &str = "retirement_moved_classes";

/// What a source is made of, and which ways of counting include it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum SourceKind {
    Investment,
    RealEstate,
    /// The home: the accounts marked as it.
    Residence,
}

impl SourceKind {
    fn as_str(self) -> &'static str {
        match self {
            SourceKind::Investment => "investment",
            SourceKind::RealEstate => "real_estate",
            SourceKind::Residence => "residence",
        }
    }

    // The column's CHECK allows no other text.
    fn from_text(text: &str) -> Self {
        match text {
            "real_estate" => SourceKind::RealEstate,
            "residence" => SourceKind::Residence,
            _ => SourceKind::Investment,
        }
    }
}

/// The ways of counting, each shown as a running total on the one before.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Way {
    CashIncome,
    Investments,
    RealEstate,
    Residence,
}

impl Way {
    pub const ALL: [Way; 4] = [
        Way::CashIncome,
        Way::Investments,
        Way::RealEstate,
        Way::Residence,
    ];

    /// Whether a source of `kind` counts.
    pub fn counts(self, kind: SourceKind) -> bool {
        match self {
            Way::CashIncome => kind != SourceKind::Residence,
            Way::Investments => kind == SourceKind::Investment,
            Way::RealEstate => kind != SourceKind::Residence,
            Way::Residence => true,
        }
    }
}

/// An income to live on, a year, in the currency it was typed in (spec 032).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Level {
    pub id: RetirementLevelId,
    pub name: String,
    pub income: Money,
    /// What that is a month after tax, as typed.
    pub monthly: Option<Money>,
}

/// A source of money. Rates are fractions.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Source {
    pub id: RetirementSourceId,
    pub name: String,
    pub note: Option<String>,
    pub kind: SourceKind,
    pub total_rate: Decimal,
    pub cash_rate: Decimal,
    pub sort_order: i64,
}

impl Source {
    /// What `value` in this source pays a year, counted `way`.
    pub fn pays(&self, value: Decimal, way: Way) -> Decimal {
        if !way.counts(self.kind) || value <= Decimal::ZERO {
            return Decimal::ZERO;
        }
        let rate = match way {
            Way::CashIncome => self.cash_rate,
            _ => self.total_rate,
        };
        value * rate
    }
}

/// Every live level, lowest income first.
pub fn levels(db: &Db) -> Result<Vec<Level>> {
    let mut found: Vec<Level> = rows(
        db.conn(),
        "SELECT id, name, income, monthly FROM retirement_levels WHERE deleted_at IS NULL",
        [],
    )?
    .iter()
    .map(|r| {
        Ok(Level {
            id: r.parse(0)?,
            name: r.text(1)?,
            income: parse_figure(&r.text(2)?)?,
            monthly: r.opt_text(3)?.map(|t| parse_figure(&t)).transpose()?,
        })
    })
    .collect::<Result<_>>()?;
    found.sort_by(|a, b| (a.income.amount, &a.name).cmp(&(b.income.amount, &b.name)));
    Ok(found)
}

/// Every live source, in order.
pub fn sources(db: &Db) -> Result<Vec<Source>> {
    rows(
        db.conn(),
        "SELECT id, name, note, kind, total_rate, cash_rate, sort_order
         FROM retirement_sources WHERE deleted_at IS NULL ORDER BY sort_order, name",
        [],
    )?
    .iter()
    .map(|r| {
        Ok(Source {
            id: r.parse(0)?,
            name: r.text(1)?,
            note: r.opt_text(2)?,
            kind: SourceKind::from_text(&r.text(3)?),
            total_rate: parse_decimal("rate", &r.text(4)?)?,
            cash_rate: parse_decimal("rate", &r.text(5)?)?,
            sort_order: r.int(6)?,
        })
    })
    .collect()
}

/// The source of every class that is put in one. A second-level class that
/// isn't counts with its parent: see [`source_of`].
pub fn class_sources(db: &Db) -> Result<HashMap<AssetClassId, RetirementSourceId>> {
    rows(
        db.conn(),
        "SELECT c.id, c.source_id FROM asset_classes c
         JOIN retirement_sources s ON s.id = c.source_id AND s.deleted_at IS NULL
         WHERE c.deleted_at IS NULL",
        [],
    )?
    .iter()
    .map(|r| Ok((r.parse(0)?, r.parse(1)?)))
    .collect()
}

/// The source `class` counts in: its own, else its parent's.
pub fn source_of(
    classes: &[AssetClass],
    placed: &HashMap<AssetClassId, RetirementSourceId>,
    class: AssetClassId,
) -> Option<RetirementSourceId> {
    let class = classes.iter().find(|c| c.id == class)?;
    placed
        .get(&class.id)
        .or_else(|| placed.get(&class.parent_id?))
        .copied()
}

/// The classes to check since sources are made of classes (spec 037).
pub fn moved_classes(db: &Db) -> Result<Vec<String>> {
    Ok(db
        .setting(MOVED_CLASSES)?
        .unwrap_or_default()
        .lines()
        .map(str::to_string)
        .collect())
}

/// The accounts that make up the home.
pub fn home_accounts(db: &Db) -> Result<HashSet<AccountId>> {
    rows(
        db.conn(),
        "SELECT id FROM accounts WHERE is_home = 1 AND deleted_at IS NULL",
        [],
    )?
    .iter()
    .map(|r| r.parse(0))
    .collect()
}

/// The yearly income aimed for.
pub fn desired_income(db: &Db) -> Result<Option<Money>> {
    db.setting(DESIRED_INCOME)?
        .filter(|t| !t.is_empty())
        .map(|t| parse_figure(&t))
        .transpose()
}

/// What there is on a date, by source, in one currency.
#[derive(Clone, Debug)]
pub struct Standing {
    pub valuation: Valuation,
    /// The home accounts together.
    pub home: Decimal,
    /// Each source's value; the residence's is `home`.
    pub values: HashMap<RetirementSourceId, Decimal>,
    /// Net worth that is in no source and not the home.
    pub unplaced: Decimal,
    /// Pensions and other income paid on top of the sources, a year
    /// (spec 043). Every way of counting includes it.
    pub extra: Decimal,
}

/// Net worth on `date` split into the sources.
pub fn standing(
    db: &Db,
    ledger: &Ledger,
    sources: &[Source],
    date: NaiveDate,
    currency: Currency,
) -> Result<Standing> {
    let valuation = ledger.net_worth(date, currency)?;
    let classes = db.asset_classes()?;
    let placed = class_sources(db)?;
    let residence: Option<RetirementSourceId> = sources
        .iter()
        .find(|s| s.kind == SourceKind::Residence)
        .map(|s| s.id);
    // Without a residence source the marks are kept but take nothing out of
    // their classes.
    let at_home = match residence {
        Some(_) => home_accounts(db)?,
        None => Default::default(),
    };
    let mut home = Decimal::ZERO;
    let mut unplaced = Decimal::ZERO;
    let mut values: HashMap<RetirementSourceId, Decimal> = HashMap::new();
    for line in &valuation.lines {
        if at_home.contains(&line.account_id) {
            home += line.net.amount;
            continue;
        }
        // Placed as Allocation places it (spec 017).
        for (class, _, amount) in ledger.place_line(line, date)? {
            let source = class
                .and_then(|c| source_of(&classes, &placed, c))
                .filter(|id| Some(*id) != residence);
            match source {
                Some(id) => *values.entry(id).or_default() += amount,
                None => unplaced += amount,
            }
        }
    }
    if let Some(id) = residence {
        values.insert(id, home);
    }
    Ok(Standing {
        valuation,
        home,
        values,
        unplaced,
        extra: Decimal::ZERO,
    })
}

impl Standing {
    pub fn value(&self, id: RetirementSourceId) -> Decimal {
        self.values.get(&id).copied().unwrap_or_default()
    }

    /// What the sources pay a year, to cents.
    pub fn from_sources(&self, sources: &[Source], way: Way) -> Decimal {
        self.unrounded(sources, way).round_dp(2)
    }

    /// The sources and the other income together. Rounded once, to cents, so
    /// a level that is met in one currency is met in the other.
    pub fn pays(&self, sources: &[Source], way: Way) -> Decimal {
        (self.unrounded(sources, way) + self.extra).round_dp(2)
    }

    fn unrounded(&self, sources: &[Source], way: Way) -> Decimal {
        sources.iter().map(|s| s.pays(self.value(s.id), way)).sum()
    }

    /// The net worth at which `way` would pay `income`, with money split as it
    /// is now. The home stays as it is unless `way` counts it, and only what
    /// the other income doesn't cover has to come from the money. `None` when
    /// the sources are needed and pay nothing, or there is nothing to scale.
    pub fn required(&self, sources: &[Source], way: Way, income: Decimal) -> Option<Decimal> {
        let fixed = match way {
            Way::Residence => Decimal::ZERO,
            _ => self.home,
        };
        let needed = income - self.extra;
        if needed <= Decimal::ZERO {
            return Some(fixed.max(Decimal::ZERO));
        }
        let pays = self.from_sources(sources, way);
        if pays <= Decimal::ZERO {
            return None;
        }
        let scaled = self.valuation.net_worth.amount - fixed;
        if scaled <= Decimal::ZERO {
            return None;
        }
        scaled
            .checked_mul(needed)
            .and_then(|v| v.checked_div(pays))
            .map(|v| v + fixed)
            .filter(|v| in_range(*v))
    }

    /// The first way that pays `income`.
    pub fn covers(&self, sources: &[Source], income: Decimal) -> Option<Way> {
        Way::ALL
            .into_iter()
            .find(|way| self.pays(sources, *way) >= income)
    }
}

fn level_columns(l: &Level) -> Columns {
    vec![
        ("name", Val::text(l.name.trim())),
        ("income", Val::text(stored(l.income))),
        ("monthly", Val::opt(l.monthly.map(stored))),
    ]
}

fn stored(figure: Money) -> String {
    figure_text(figure.amount.normalize(), figure.currency == Currency::USD)
}

fn source_columns(s: &Source) -> Columns {
    vec![
        ("name", Val::text(s.name.trim())),
        ("note", Val::opt(s.note.as_ref())),
        ("kind", Val::text(s.kind.as_str())),
        ("total_rate", Val::text(s.total_rate.normalize())),
        ("cash_rate", Val::text(s.cash_rate.normalize())),
        ("sort_order", Val::Int(s.sort_order)),
    ]
}

impl Writer<'_> {
    /// Adds a level, or replaces the one with its ID.
    pub fn save_level(&mut self, level: &Level) -> Result<()> {
        if level.name.trim().is_empty() {
            return Err(Error::invalid("name", "must not be empty"));
        }
        if level.income.amount <= Decimal::ZERO || !in_range(level.income.amount) {
            return Err(Error::invalid("income", "use an amount above zero"));
        }
        if level
            .monthly
            .is_some_and(|m| m.amount < Decimal::ZERO || !in_range(m.amount))
        {
            return Err(Error::invalid(
                "monthly",
                "use an amount, or leave it empty",
            ));
        }
        let id = level.id.to_string();
        let old: Option<(String, String, Option<String>)> = self
            .conn()
            .query_row(
                "SELECT name, income, monthly FROM retirement_levels
                 WHERE id = ?1 AND deleted_at IS NULL",
                [&id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()?;
        match old {
            Some((name, income, monthly)) => {
                let before = vec![
                    ("name", Val::text(name)),
                    ("income", Val::text(income)),
                    ("monthly", Val::opt(monthly)),
                ];
                self.update_row(
                    "retirement_levels",
                    "id",
                    &id,
                    &before,
                    &level_columns(level),
                )?;
                Ok(())
            }
            None => self.insert_row("retirement_levels", "id", &id, level_columns(level)),
        }
    }

    pub fn delete_level(&mut self, id: RetirementLevelId) -> Result<()> {
        self.soft_delete_row("retirement_levels", &id.to_string())
    }

    /// Adds a source, or replaces the one with its ID.
    pub fn save_source(&mut self, source: &Source) -> Result<()> {
        if source.name.trim().is_empty() {
            return Err(Error::invalid("name", "every source needs a name"));
        }
        let rate = Decimal::ZERO..=Decimal::ONE;
        if !rate.contains(&source.total_rate) || !rate.contains(&source.cash_rate) {
            return Err(Error::invalid("rate", "a rate is from 0% to 100%"));
        }
        if source.total_rate.normalize().scale() > 4 || source.cash_rate.normalize().scale() > 4 {
            return Err(Error::invalid(
                "rate",
                "a rate has at most two decimals as a percent",
            ));
        }
        let id = source.id.to_string();
        if source.kind == SourceKind::Residence {
            let other: Option<String> = self
                .conn()
                .query_row(
                    "SELECT id FROM retirement_sources
                     WHERE kind = 'residence' AND deleted_at IS NULL AND id != ?1",
                    [&id],
                    |r| r.get(0),
                )
                .optional()?;
            if other.is_some() {
                return Err(Error::invalid("kind", "only one source can be the home"));
            }
        }
        let old: Option<Columns> = self
            .conn()
            .query_row(
                "SELECT name, note, kind, total_rate, cash_rate, sort_order
                 FROM retirement_sources WHERE id = ?1 AND deleted_at IS NULL",
                [&id],
                |r| {
                    Ok(vec![
                        ("name", Val::text(r.get::<_, String>(0)?)),
                        ("note", Val::opt(r.get::<_, Option<String>>(1)?)),
                        ("kind", Val::text(r.get::<_, String>(2)?)),
                        ("total_rate", Val::text(r.get::<_, String>(3)?)),
                        ("cash_rate", Val::text(r.get::<_, String>(4)?)),
                        ("sort_order", Val::Int(r.get(5)?)),
                    ])
                },
            )
            .optional()?;
        match old {
            Some(before) => {
                self.update_row(
                    "retirement_sources",
                    "id",
                    &id,
                    &before,
                    &source_columns(source),
                )?;
                Ok(())
            }
            None => self.insert_row("retirement_sources", "id", &id, source_columns(source)),
        }
    }

    /// Deletes a source. Its classes are in no source afterwards.
    pub fn delete_source(&mut self, id: RetirementSourceId) -> Result<()> {
        let classes: Vec<AssetClassId> = rows(
            self.conn(),
            "SELECT id FROM asset_classes WHERE source_id = ?1 ORDER BY id",
            [id.to_string()],
        )?
        .iter()
        .map(|r| r.parse(0))
        .collect::<Result<_>>()?;
        for class in classes {
            self.set_class_source(class, None)?;
        }
        self.soft_delete_row("retirement_sources", &id.to_string())
    }

    /// Puts an asset class in a source, or in none.
    pub fn set_class_source(
        &mut self,
        class: AssetClassId,
        source: Option<RetirementSourceId>,
    ) -> Result<()> {
        let row = class.to_string();
        let old: Option<String> = self
            .conn()
            .query_row(
                "SELECT source_id FROM asset_classes WHERE id = ?1",
                [&row],
                |r| r.get(0),
            )
            .optional()?
            .ok_or_else(|| Error::not_found("asset_classes", class))?;
        if old != source.map(|s| s.to_string()) {
            self.update_row(
                "asset_classes",
                "id",
                &row,
                &vec![("source_id", Val::opt(old))],
                &vec![("source_id", Val::opt(source))],
            )?;
        }
        Ok(())
    }

    /// The sources have been looked at: the note about moved money goes.
    pub(crate) fn clear_moved_classes(&mut self) -> Result<()> {
        if !self.setting(MOVED_CLASSES)?.unwrap_or_default().is_empty() {
            self.set_setting(MOVED_CLASSES, "")?;
        }
        Ok(())
    }

    /// Makes exactly `accounts` the home.
    pub fn set_home(&mut self, accounts: &HashSet<AccountId>) -> Result<()> {
        for account in accounts {
            self.account(*account)?;
        }
        let all: Vec<(AccountId, i64)> = rows(
            self.conn(),
            "SELECT id, is_home FROM accounts WHERE deleted_at IS NULL ORDER BY id",
            [],
        )?
        .iter()
        .map(|r| Ok((r.parse(0)?, r.int(1)?)))
        .collect::<Result<_>>()?;
        for (id, was) in all {
            let now = i64::from(accounts.contains(&id));
            if was != now {
                self.update_row(
                    "accounts",
                    "id",
                    &id.to_string(),
                    &vec![("is_home", Val::Int(was))],
                    &vec![("is_home", Val::Int(now))],
                )?;
            }
        }
        Ok(())
    }

    pub fn set_desired_income(&mut self, income: Option<Money>) -> Result<()> {
        if income.is_some_and(|i| i.amount <= Decimal::ZERO || !in_range(i.amount)) {
            return Err(Error::invalid("desired_income", "use an amount above zero"));
        }
        let text = income.map(stored).unwrap_or_default();
        if self.setting(DESIRED_INCOME)?.unwrap_or_default() != text {
            self.set_setting(DESIRED_INCOME, &text)?;
        }
        Ok(())
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    desired_income: Option<String>,
    #[serde(default)]
    home: Vec<String>,
    #[serde(default, rename = "level")]
    levels: Vec<FileLevel>,
    #[serde(default, rename = "source")]
    sources: Vec<FileSource>,
}

// Amounts and rates are strings, so TOML can't read one as floating point.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FileLevel {
    name: String,
    income: String,
    monthly: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FileSource {
    name: String,
    note: Option<String>,
    kind: SourceKind,
    total_rate: String,
    cash_rate: String,
    #[serde(default)]
    classes: Vec<String>,
}

/// Everything a retirement file sets, checked against the database.
#[derive(Clone, Debug)]
pub struct RetirementFile {
    pub desired_income: Option<Money>,
    pub levels: Vec<Level>,
    pub sources: Vec<Source>,
    pub classes: Vec<(AssetClassId, RetirementSourceId)>,
    pub home: HashSet<AccountId>,
}

/// Reads a retirement file (spec 031, "Command line"). Classes and accounts
/// are matched by name, ignoring case; one that isn't there refuses the file.
pub fn read_file(db: &Db, text: &str) -> Result<RetirementFile> {
    let file: File = toml::from_str(text).map_err(|e| Error::invalid("file", e.to_string()))?;
    let number = |text: &str| parse_decimal("amount", text);
    // The file's amounts are CAD.
    let cad = |text: &str| number(text).map(|n| Money::new(n, Currency::CAD));
    let rate = |text: &str| -> Result<Decimal> { Ok(number(text)? / Decimal::ONE_HUNDRED) };
    let class_list = db.asset_classes()?;
    let account_list = db.accounts()?;
    let mut read = RetirementFile {
        desired_income: file.desired_income.as_deref().map(cad).transpose()?,
        levels: Vec::new(),
        sources: Vec::new(),
        classes: Vec::new(),
        home: HashSet::new(),
    };
    for l in file.levels {
        read.levels.push(Level {
            id: RetirementLevelId::new(),
            name: l.name,
            income: cad(&l.income)?,
            monthly: l.monthly.as_deref().map(cad).transpose()?,
        });
    }
    for (order, s) in (1..).zip(file.sources) {
        let source = Source {
            id: RetirementSourceId::new(),
            name: s.name,
            note: s.note,
            kind: s.kind,
            total_rate: rate(&s.total_rate)?,
            cash_rate: rate(&s.cash_rate)?,
            sort_order: order,
        };
        if source.kind == SourceKind::Residence && !s.classes.is_empty() {
            return Err(Error::invalid(
                "class",
                "the home takes accounts, not asset classes",
            ));
        }
        for name in s.classes {
            let class = class_list
                .iter()
                .find(|c| c.name.to_lowercase() == name.to_lowercase())
                .ok_or_else(|| {
                    Error::invalid("class", format!("no asset class called \"{name}\""))
                })?;
            if read.classes.iter().any(|(c, _)| *c == class.id) {
                return Err(Error::invalid(
                    "class",
                    format!("\"{name}\" is in two sources"),
                ));
            }
            read.classes.push((class.id, source.id));
        }
        read.sources.push(source);
    }
    for name in file.home {
        let found: Vec<_> = account_list
            .iter()
            .filter(|a| a.name.to_lowercase() == name.to_lowercase())
            .collect();
        let [account] = found.as_slice() else {
            return Err(Error::invalid(
                "home",
                format!("{} accounts are called \"{name}\"", found.len()),
            ));
        };
        read.home.insert(account.id);
    }
    Ok(read)
}

impl Writer<'_> {
    /// Replaces the levels, sources, class placing, home and desired income
    /// with a file's.
    pub fn replace_retirement(&mut self, file: &RetirementFile) -> Result<()> {
        let ids = |w: &Writer, table: &str| -> Result<Vec<String>> {
            rows(
                w.conn(),
                &format!("SELECT id FROM {table} WHERE deleted_at IS NULL ORDER BY id"),
                [],
            )?
            .iter()
            .map(|r| r.text(0))
            .collect()
        };
        for id in ids(self, "retirement_levels")? {
            self.soft_delete_row("retirement_levels", &id)?;
        }
        for id in ids(self, "retirement_sources")? {
            let id = id
                .parse()
                .map_err(|_| Error::Corrupt(format!("\"{id}\" is not an ID")))?;
            self.delete_source(id)?;
        }
        file.levels.iter().try_for_each(|l| self.save_level(l))?;
        file.sources.iter().try_for_each(|s| self.save_source(s))?;
        for (class, source) in &file.classes {
            self.set_class_source(*class, Some(*source))?;
        }
        self.clear_moved_classes()?;
        self.set_home(&file.home)?;
        self.set_desired_income(file.desired_income)
    }
}

/// Whether the file could replace what there is: the whole replace in a write
/// that is always rolled back.
pub fn check_replace(db: &mut Db, file: &RetirementFile) -> Result<()> {
    let mut passed = false;
    let outcome = db.write(|w| {
        w.replace_retirement(file)?;
        passed = true;
        Err::<(), _>(Error::invalid("dry_run", "nothing was saved"))
    });
    match outcome {
        Err(_) if passed => Ok(()),
        other => other,
    }
}

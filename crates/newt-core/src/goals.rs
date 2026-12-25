//! Net worth milestones (spec 037), stored as goal sets, and the goal buckets
//! they replaced (spec 029). Nothing about buckets is shown to be edited any
//! more; their figures are kept, read and exported.
//!
//! A bucket is set with [`Writer::set_bucket`], never through the account or
//! security writes, so saving those forms can't clear it.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use chrono::{Datelike, NaiveDate};
use rusqlite::{Connection, OptionalExtension};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};

use crate::calc::{Ledger, Line, Valuation};
use crate::db::{Columns, Db, Val, Writer};
use crate::error::{Error, Result};
use crate::ids::{
    AccountId, AssetClassId, BucketId, GoalAmountId, GoalClassId, GoalYearId, SecurityId,
};
use crate::model::SecurityKind;
use crate::money::{Currency, Money, parse_decimal};
use crate::store::{Queries, rows};

/// How a bucket counts toward retirement income.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum Income {
    /// Not at all.
    #[default]
    None,
    /// At the income rate.
    Income,
    /// At the withdrawal rate.
    Withdrawal,
}

impl Income {
    fn as_str(self) -> &'static str {
        match self {
            Income::None => "none",
            Income::Income => "income",
            Income::Withdrawal => "withdrawal",
        }
    }

    // The column's CHECK allows no other text.
    fn from_text(text: &str) -> Self {
        match text {
            "income" => Income::Income,
            "withdrawal" => Income::Withdrawal,
            _ => Income::None,
        }
    }
}

const RENT_NOW: &str = "goals_rent_now";

/// Marks a stored figure that was typed in USD (spec 032). One without it is
/// in CAD.
const USD_MARK: &str = "USD ";

/// A stored figure as the number and the currency it was typed in.
pub(crate) fn parse_figure(text: &str) -> Result<Money> {
    let (number, currency) = match text.strip_prefix(USD_MARK) {
        Some(number) => (number, Currency::USD),
        None => (text, Currency::CAD),
    };
    Ok(Money::new(parse_decimal("amount", number)?, currency))
}

/// How a figure typed in USD (or else CAD) is stored.
pub(crate) fn figure_text(amount: Decimal, usd: bool) -> String {
    let mark = if usd { USD_MARK } else { "" };
    format!("{mark}{amount}")
}

/// A typed figure in `to`: exactly as typed in its own currency, otherwise
/// converted at the rate for `date`, or failing that for `today`, to cents.
/// `None` when there is no rate.
pub(crate) fn figure_in(
    ledger: &Ledger,
    figure: Money,
    to: Currency,
    date: NaiveDate,
    today: NaiveDate,
) -> Option<Decimal> {
    if figure.currency == to {
        return Some(figure.amount);
    }
    ledger
        .convert(date, figure, to)
        .or_else(|| ledger.convert(today, figure, to))
        .map(|m| m.amount.round_dp(2).normalize())
}

/// Today's net rental income for a year, as typed on the Goals screen.
pub fn rent_now(db: &Db) -> Result<Option<Money>> {
    db.setting(RENT_NOW)?
        .filter(|t| !t.is_empty())
        .map(|t| parse_figure(&t))
        .transpose()
}

/// A bucket, such as "Bonds".
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Bucket {
    pub id: BucketId,
    pub name: String,
    /// The heading it sits under, such as "Investments". Empty for none.
    pub group: String,
    /// A few words on what belongs in it.
    pub description: Option<String>,
    pub income: Income,
    pub sort_order: i64,
}

impl Bucket {
    pub fn new(name: impl Into<String>, group: impl Into<String>) -> Self {
        Bucket {
            id: BucketId::new(),
            name: name.into(),
            group: group.into(),
            description: None,
            income: Income::None,
            sort_order: 0,
        }
    }
}

/// Which figure of a goal set.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Slot {
    NetWorth,
    RentTarget,
    RentActual,
    Target(BucketId),
    Actual(BucketId),
    ClassTarget(AssetClassId),
    ClassActual(AssetClassId),
}

/// What a passed milestone recorded for one asset class.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ClassFigures {
    pub target: Option<Decimal>,
    pub actual: Option<Decimal>,
    /// Worked out from figures that didn't have this class on its own.
    pub estimated: bool,
}

impl ClassFigures {
    fn is_empty(&self) -> bool {
        self.target.is_none() && self.actual.is_none()
    }
}

/// One bucket's figures in a goal set.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct BucketFigures {
    pub target: Option<Decimal>,
    /// A stored actual, for a date that has passed.
    pub actual: Option<Decimal>,
}

/// A milestone: everything typed for one date. Each figure is in CAD unless
/// `usd` names it, so convert with [`GoalSet::in_currency`] before adding up.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GoalSet {
    pub date: NaiveDate,
    /// Wins over the sum of any bucket targets.
    pub net_worth_target: Option<Decimal>,
    pub rent_target: Option<Decimal>,
    pub rent_actual: Option<Decimal>,
    pub buckets: BTreeMap<BucketId, BucketFigures>,
    /// Figures by asset class. A passed milestone that has any shows them
    /// instead of working them out.
    pub classes: BTreeMap<AssetClassId, ClassFigures>,
    /// The figures typed in USD.
    pub usd: BTreeSet<Slot>,
    pub notes: Option<String>,
}

impl GoalSet {
    pub fn new(date: NaiveDate) -> Self {
        GoalSet {
            date,
            net_worth_target: None,
            rent_target: None,
            rent_actual: None,
            buckets: BTreeMap::new(),
            classes: BTreeMap::new(),
            usd: BTreeSet::new(),
            notes: None,
        }
    }

    pub fn get(&self, slot: Slot) -> Option<Decimal> {
        match slot {
            Slot::NetWorth => self.net_worth_target,
            Slot::RentTarget => self.rent_target,
            Slot::RentActual => self.rent_actual,
            Slot::Target(id) => self.buckets.get(&id)?.target,
            Slot::Actual(id) => self.buckets.get(&id)?.actual,
            Slot::ClassTarget(id) => self.classes.get(&id)?.target,
            Slot::ClassActual(id) => self.classes.get(&id)?.actual,
        }
    }

    /// Sets or clears a figure, noting the currency it was typed in.
    pub fn set(&mut self, slot: Slot, value: Option<Decimal>, usd: bool) {
        match slot {
            Slot::NetWorth => self.net_worth_target = value,
            Slot::RentTarget => self.rent_target = value,
            Slot::RentActual => self.rent_actual = value,
            Slot::Target(id) => self.buckets.entry(id).or_default().target = value,
            Slot::Actual(id) => self.buckets.entry(id).or_default().actual = value,
            Slot::ClassTarget(id) => self.classes.entry(id).or_default().target = value,
            Slot::ClassActual(id) => self.classes.entry(id).or_default().actual = value,
        }
        if usd && value.is_some() {
            self.usd.insert(slot);
        } else {
            self.usd.remove(&slot);
        }
    }

    fn text(&self, slot: Slot) -> Option<String> {
        self.get(slot)
            .map(|v| figure_text(v, self.usd.contains(&slot)))
    }

    /// The set with every figure in `to`: targets at today's rate, actuals at
    /// the rate for the set's date. `None` when a rate is missing.
    pub(crate) fn in_currency(
        &self,
        ledger: &Ledger,
        to: Currency,
        today: NaiveDate,
    ) -> Option<GoalSet> {
        let mut slots = vec![Slot::NetWorth, Slot::RentTarget, Slot::RentActual];
        for id in self.buckets.keys() {
            slots.extend([Slot::Target(*id), Slot::Actual(*id)]);
        }
        for id in self.classes.keys() {
            slots.extend([Slot::ClassTarget(*id), Slot::ClassActual(*id)]);
        }
        let mut shown = self.clone();
        for slot in slots {
            let Some(amount) = self.get(slot) else {
                continue;
            };
            let from = if self.usd.contains(&slot) {
                Currency::USD
            } else {
                Currency::CAD
            };
            let date = match slot {
                Slot::RentActual | Slot::Actual(_) | Slot::ClassActual(_) => self.date.min(today),
                _ => today,
            };
            let value = figure_in(ledger, Money::new(amount, from), to, date, today)?;
            shown.set(slot, Some(value), false);
        }
        Some(shown)
    }

    /// Whether it holds no figure and no note.
    pub fn is_blank(&self) -> bool {
        self.net_worth_target.is_none()
            && self.notes.is_none()
            && self.rent_target.is_none()
            && self.rent_actual.is_none()
            && self
                .buckets
                .values()
                .all(|f| *f == BucketFigures::default())
            && self.classes.values().all(ClassFigures::is_empty)
    }

    /// The net worth target: the typed one, or else the sum of its bucket
    /// targets.
    pub fn net_worth_goal(&self) -> Option<Decimal> {
        self.net_worth_target.or_else(|| self.bucket_target_sum())
    }

    /// The sum of its bucket targets, when it has any.
    pub fn bucket_target_sum(&self) -> Option<Decimal> {
        sum_of(self.buckets.values().filter_map(|b| b.target))
    }
}

/// Far above any real figure, and low enough that adding figures up can't
/// overflow.
const LIMIT: i64 = 1_000_000_000_000_000;

/// Whether a figure is small enough to store.
pub(crate) fn in_range(amount: Decimal) -> bool {
    amount.abs() < Decimal::from(LIMIT)
}

/// The sum, or `None` when there is nothing to add.
pub(crate) fn sum_of(amounts: impl Iterator<Item = Decimal>) -> Option<Decimal> {
    amounts.reduce(|a, b| a + b)
}

/// Something that can be in a bucket.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Item {
    /// A security, in every account that holds it.
    Security(SecurityId),
    /// Everything in an account that isn't a security: its cash, or, without
    /// holdings, its whole balance.
    Account(AccountId),
}

impl Item {
    fn table(&self) -> &'static str {
        match self {
            Item::Security(_) => "securities",
            Item::Account(_) => "accounts",
        }
    }

    fn id_text(&self) -> String {
        match self {
            Item::Security(id) => id.to_string(),
            Item::Account(id) => id.to_string(),
        }
    }
}

fn check_date(date: NaiveDate) -> Result<()> {
    if !(1900..=2200).contains(&date.year()) {
        return Err(Error::invalid("date", "enter a date such as 2027-12-31"));
    }
    Ok(())
}

fn columns(b: &Bucket) -> Columns {
    vec![
        ("name", Val::text(b.name.trim())),
        ("group_name", Val::text(b.group.trim())),
        ("description", Val::opt(b.description.as_ref())),
        ("income", Val::text(b.income.as_str())),
        ("sort_order", Val::Int(b.sort_order)),
    ]
}

/// Every live bucket, in order. Each group's buckets stand together, groups in
/// the order of their first bucket. A bucket without a group stands alone.
pub fn buckets(db: &Db) -> Result<Vec<Bucket>> {
    let mut found: Vec<Bucket> = rows(
        db.conn(),
        "SELECT id, name, group_name, description, sort_order, income FROM goal_buckets
         WHERE deleted_at IS NULL ORDER BY sort_order, name",
        [],
    )?
    .iter()
    .map(|r| {
        Ok(Bucket {
            id: r.parse(0)?,
            name: r.text(1)?,
            group: r.text(2)?,
            description: r.opt_text(3)?,
            sort_order: r.int(4)?,
            income: Income::from_text(&r.text(5)?),
        })
    })
    .collect::<Result<_>>()?;
    let mut first: HashMap<String, usize> = HashMap::new();
    let mut placed: Vec<(usize, Bucket)> = Vec::new();
    for (i, b) in found.drain(..).enumerate() {
        let place = if b.group.is_empty() {
            i
        } else {
            *first.entry(b.group.to_lowercase()).or_insert(i)
        };
        placed.push((place, b));
    }
    placed.sort_by_key(|(place, _)| *place);
    Ok(placed.into_iter().map(|(_, b)| b).collect())
}

fn read_slot(set: &mut GoalSet, slot: Slot, text: Option<String>) -> Result<()> {
    if let Some(text) = text {
        let figure = parse_figure(&text)?;
        set.set(slot, Some(figure.amount), figure.currency == Currency::USD);
    }
    Ok(())
}

fn date_of(text: String) -> Result<NaiveDate> {
    text.parse()
        .map_err(|_| Error::Corrupt(format!("\"{text}\" is not a date")))
}

/// Every goal set, oldest first. Figures of deleted buckets are left out.
pub fn goal_sets(db: &Db) -> Result<Vec<GoalSet>> {
    read_goal_sets(db.conn())
}

/// [`goal_sets`] on any connection, so a write can read them too.
pub(crate) fn read_goal_sets(conn: &Connection) -> Result<Vec<GoalSet>> {
    let mut sets: BTreeMap<NaiveDate, GoalSet> = BTreeMap::new();
    for r in rows(
        conn,
        "SELECT date, net_worth_target, rent_target, rent_actual, notes FROM goal_years
         WHERE deleted_at IS NULL",
        [],
    )? {
        let date = date_of(r.text(0)?)?;
        let entry = sets.entry(date).or_insert_with(|| GoalSet::new(date));
        read_slot(entry, Slot::NetWorth, r.opt_text(1)?)?;
        read_slot(entry, Slot::RentTarget, r.opt_text(2)?)?;
        read_slot(entry, Slot::RentActual, r.opt_text(3)?)?;
        entry.notes = r.opt_text(4)?;
    }
    for r in rows(
        conn,
        "SELECT a.date, a.bucket_id, a.target, a.actual FROM goal_amounts a
         JOIN goal_buckets b ON b.id = a.bucket_id AND b.deleted_at IS NULL
         WHERE a.deleted_at IS NULL",
        [],
    )? {
        let date = date_of(r.text(0)?)?;
        let id: BucketId = r.parse(1)?;
        let set = sets.entry(date).or_insert_with(|| GoalSet::new(date));
        set.buckets.entry(id).or_default();
        read_slot(set, Slot::Target(id), r.opt_text(2)?)?;
        read_slot(set, Slot::Actual(id), r.opt_text(3)?)?;
    }
    for r in rows(
        conn,
        "SELECT g.date, g.asset_class_id, g.target, g.actual, g.estimated FROM goal_classes g
         JOIN asset_classes c ON c.id = g.asset_class_id AND c.deleted_at IS NULL
         WHERE g.deleted_at IS NULL",
        [],
    )? {
        let date = date_of(r.text(0)?)?;
        let id: AssetClassId = r.parse(1)?;
        let set = sets.entry(date).or_insert_with(|| GoalSet::new(date));
        set.classes.entry(id).or_default().estimated = r.int(4)? != 0;
        read_slot(set, Slot::ClassTarget(id), r.opt_text(2)?)?;
        read_slot(set, Slot::ClassActual(id), r.opt_text(3)?)?;
    }
    Ok(sets.into_values().collect())
}

/// The bucket of every item that has one.
pub fn assignments(db: &Db) -> Result<HashMap<Item, BucketId>> {
    let mut found = HashMap::new();
    for table in ["securities", "accounts"] {
        let sql = format!(
            "SELECT t.id, t.bucket_id FROM {table} t
             JOIN goal_buckets b ON b.id = t.bucket_id AND b.deleted_at IS NULL
             WHERE t.deleted_at IS NULL"
        );
        for r in rows(db.conn(), &sql, [])? {
            let item = match table {
                "securities" => Item::Security(r.parse(0)?),
                _ => Item::Account(r.parse(0)?),
            };
            found.insert(item, r.parse(1)?);
        }
    }
    Ok(found)
}

impl Writer<'_> {
    pub fn create_bucket(&mut self, b: &Bucket) -> Result<BucketId> {
        self.check_bucket(b)?;
        self.insert_row("goal_buckets", "id", &b.id.to_string(), columns(b))?;
        Ok(b.id)
    }

    pub fn update_bucket(&mut self, b: &Bucket) -> Result<()> {
        let old = self.bucket(b.id)?;
        self.check_bucket(b)?;
        self.update_row(
            "goal_buckets",
            "id",
            &b.id.to_string(),
            &columns(&old),
            &columns(b),
        )?;
        Ok(())
    }

    /// Deletes a bucket. Whatever was in it is in no bucket afterwards. Refused
    /// while any goal set has a target or stored actual for it.
    pub fn delete_bucket(&mut self, id: BucketId) -> Result<()> {
        let bucket = self.bucket(id)?;
        let dates: Vec<String> = rows(
            self.conn(),
            "SELECT date FROM goal_amounts
             WHERE bucket_id = ?1 AND deleted_at IS NULL ORDER BY date",
            [id.to_string()],
        )?
        .iter()
        .map(|r| r.text(0))
        .collect::<Result<_>>()?;
        if !dates.is_empty() {
            return Err(Error::invalid(
                "bucket",
                format!(
                    "\"{}\" has figures for {}. Rename it, or clear those first.",
                    bucket.name,
                    dates.join(", ")
                ),
            ));
        }
        for table in ["securities", "accounts"] {
            let found: Vec<String> = rows(
                self.conn(),
                &format!("SELECT id FROM {table} WHERE bucket_id = ?1"),
                [id.to_string()],
            )?
            .iter()
            .map(|r| r.text(0))
            .collect::<Result<_>>()?;
            for row in found {
                self.update_row(
                    table,
                    "id",
                    &row,
                    &vec![("bucket_id", Val::text(id))],
                    &vec![("bucket_id", Val::Null)],
                )?;
            }
        }
        self.soft_delete_row("goal_buckets", &id.to_string())
    }

    /// Replaces one goal set's figures with those given, adding the set if it
    /// is new. A figure left out is removed.
    pub fn save_goal_set(&mut self, goal: &GoalSet) -> Result<()> {
        check_date(goal.date)?;
        let year_figures = [goal.net_worth_target, goal.rent_target, goal.rent_actual];
        let bucket_figures = goal.buckets.values().flat_map(|b| [b.target, b.actual]);
        let class_figures = goal.classes.values().flat_map(|c| [c.target, c.actual]);
        if !year_figures
            .into_iter()
            .chain(bucket_figures)
            .chain(class_figures)
            .flatten()
            .all(in_range)
        {
            return Err(Error::invalid("amount", "that amount is too large"));
        }
        self.save_set_row(goal)?;
        self.save_set_classes(goal)?;
        // Each bucket's row ID, target and actual, as stored.
        type Old = (GoalAmountId, [Option<String>; 2]);
        let old: HashMap<BucketId, Old> = rows(
            self.conn(),
            "SELECT bucket_id, id, target, actual FROM goal_amounts
             WHERE date = ?1 AND deleted_at IS NULL",
            [goal.date.to_string()],
        )?
        .iter()
        .map(|r| Ok((r.parse(0)?, (r.parse(1)?, [r.opt_text(2)?, r.opt_text(3)?]))))
        .collect::<Result<_>>()?;
        let stored = |target: Option<String>, actual: Option<String>| -> Columns {
            vec![("target", Val::opt(target)), ("actual", Val::opt(actual))]
        };
        for (bucket, figures) in &goal.buckets {
            if *figures == BucketFigures::default() {
                continue;
            }
            self.bucket(*bucket)?;
            let new = stored(
                goal.text(Slot::Target(*bucket)),
                goal.text(Slot::Actual(*bucket)),
            );
            match old.get(bucket) {
                Some((id, [target, actual])) => {
                    self.update_row(
                        "goal_amounts",
                        "id",
                        &id.to_string(),
                        &stored(target.clone(), actual.clone()),
                        &new,
                    )?;
                }
                None => {
                    let mut all = vec![
                        ("date", Val::text(goal.date)),
                        ("bucket_id", Val::text(bucket)),
                    ];
                    all.extend(new);
                    let id = GoalAmountId::new().to_string();
                    self.insert_row("goal_amounts", "id", &id, all)?;
                }
            }
        }
        // In the order of their IDs, so the change log is the same each time.
        let mut gone: Vec<GoalAmountId> = old
            .iter()
            .filter(|(bucket, _)| {
                goal.buckets
                    .get(bucket)
                    .is_none_or(|f| *f == BucketFigures::default())
            })
            .map(|(_, (id, _))| *id)
            .collect();
        gone.sort();
        for id in gone {
            self.soft_delete_row("goal_amounts", &id.to_string())?;
        }
        Ok(())
    }

    /// Replaces one goal set's figures by asset class.
    fn save_set_classes(&mut self, goal: &GoalSet) -> Result<()> {
        // Each class's row ID, target, actual and estimate mark, as stored.
        type Old = (GoalClassId, Option<String>, Option<String>, i64);
        let old: BTreeMap<AssetClassId, Old> = rows(
            self.conn(),
            "SELECT asset_class_id, id, target, actual, estimated FROM goal_classes
             WHERE date = ?1 AND deleted_at IS NULL",
            [goal.date.to_string()],
        )?
        .iter()
        .map(|r| {
            Ok((
                r.parse(0)?,
                (r.parse(1)?, r.opt_text(2)?, r.opt_text(3)?, r.int(4)?),
            ))
        })
        .collect::<Result<_>>()?;
        let stored = |target: Option<String>, actual: Option<String>, estimated: i64| -> Columns {
            vec![
                ("target", Val::opt(target)),
                ("actual", Val::opt(actual)),
                ("estimated", Val::Int(estimated)),
            ]
        };
        for (class, figures) in &goal.classes {
            if figures.is_empty() {
                continue;
            }
            self.asset_class(*class)?;
            let new = stored(
                goal.text(Slot::ClassTarget(*class)),
                goal.text(Slot::ClassActual(*class)),
                i64::from(figures.estimated),
            );
            match old.get(class) {
                Some((id, target, actual, estimated)) => {
                    let was = stored(target.clone(), actual.clone(), *estimated);
                    self.update_row("goal_classes", "id", &id.to_string(), &was, &new)?;
                }
                None => {
                    let mut all = vec![
                        ("date", Val::text(goal.date)),
                        ("asset_class_id", Val::text(class)),
                    ];
                    all.extend(new);
                    let id = GoalClassId::new().to_string();
                    self.insert_row("goal_classes", "id", &id, all)?;
                }
            }
        }
        for (class, (id, ..)) in &old {
            if goal.classes.get(class).is_none_or(ClassFigures::is_empty) {
                self.soft_delete_row("goal_classes", &id.to_string())?;
            }
        }
        Ok(())
    }

    fn save_set_row(&mut self, goal: &GoalSet) -> Result<()> {
        const COLUMNS: [&str; 4] = ["net_worth_target", "rent_target", "rent_actual", "notes"];
        let columns = |values: [Option<String>; 4]| -> Columns {
            COLUMNS.into_iter().zip(values.map(Val::opt)).collect()
        };
        let new = columns([
            goal.text(Slot::NetWorth),
            goal.text(Slot::RentTarget),
            goal.text(Slot::RentActual),
            goal.notes.clone(),
        ]);
        // The row's ID and its four values, as stored.
        let old: Option<(String, [Option<String>; 4])> = self
            .conn()
            .query_row(
                "SELECT id, net_worth_target, rent_target, rent_actual, notes FROM goal_years
                 WHERE date = ?1 AND deleted_at IS NULL",
                [goal.date.to_string()],
                |r| Ok((r.get(0)?, [r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?])),
            )
            .optional()?;
        match old {
            Some((id, values)) => {
                self.update_row("goal_years", "id", &id, &columns(values), &new)?;
                Ok(())
            }
            None => {
                let mut all = vec![("date", Val::text(goal.date))];
                all.extend(new);
                let id = GoalYearId::new().to_string();
                self.insert_row("goal_years", "id", &id, all)
            }
        }
    }

    /// The rows of the goal set on `date`: its own and its bucket figures.
    fn goal_set_rows(&self, date: NaiveDate) -> Result<[(&'static str, Vec<String>); 3]> {
        let ids = |table: &str| -> Result<Vec<String>> {
            rows(
                self.conn(),
                &format!(
                    "SELECT id FROM {table} WHERE date = ?1 AND deleted_at IS NULL ORDER BY id"
                ),
                [date.to_string()],
            )?
            .iter()
            .map(|r| r.text(0))
            .collect()
        };
        Ok([
            ("goal_years", ids("goal_years")?),
            ("goal_amounts", ids("goal_amounts")?),
            ("goal_classes", ids("goal_classes")?),
        ])
    }

    /// Removes the goal set on `date`, if there is one.
    pub fn delete_goal_set(&mut self, date: NaiveDate) -> Result<()> {
        for (table, ids) in self.goal_set_rows(date)? {
            for id in ids {
                self.soft_delete_row(table, &id)?;
            }
        }
        Ok(())
    }

    /// Gives a goal set another date. Refused when that date has a set.
    pub fn move_goal_set(&mut self, from: NaiveDate, to: NaiveDate) -> Result<()> {
        if from == to {
            return Ok(());
        }
        check_date(to)?;
        if self
            .goal_set_rows(to)?
            .iter()
            .any(|(_, ids)| !ids.is_empty())
        {
            return Err(Error::invalid(
                "date",
                format!("there is already a milestone for {to}"),
            ));
        }
        for (table, ids) in self.goal_set_rows(from)? {
            for id in ids {
                self.update_row(
                    table,
                    "id",
                    &id,
                    &vec![("date", Val::text(from))],
                    &vec![("date", Val::text(to))],
                )?;
            }
        }
        Ok(())
    }

    /// Stores today's net rental income, or clears it.
    pub fn set_rent_now(&mut self, rent: Option<Money>) -> Result<()> {
        if rent.is_some_and(|r| !in_range(r.amount)) {
            return Err(Error::invalid("amount", "that amount is too large"));
        }
        let text = rent
            .map(|r| figure_text(r.amount, r.currency == Currency::USD))
            .unwrap_or_default();
        if self.setting(RENT_NOW)?.unwrap_or_default() != text {
            self.set_setting(RENT_NOW, &text)?;
        }
        Ok(())
    }

    /// Puts an item in a bucket, or in none.
    pub fn set_bucket(&mut self, item: Item, bucket: Option<BucketId>) -> Result<()> {
        match item {
            Item::Security(id) => {
                let security = self.security(id)?;
                if security.kind == SecurityKind::Currency {
                    return Err(Error::invalid(
                        "item",
                        "cash is sorted with the account it is in",
                    ));
                }
            }
            Item::Account(id) => {
                self.account(id)?;
            }
        }
        if let Some(bucket) = bucket {
            self.bucket(bucket)?;
        }
        let table = item.table();
        let row = item.id_text();
        let old: Option<String> = self.conn().query_row(
            &format!("SELECT bucket_id FROM {table} WHERE id = ?1"),
            [&row],
            |r| r.get(0),
        )?;
        self.update_row(
            table,
            "id",
            &row,
            &vec![("bucket_id", Val::opt(old))],
            &vec![("bucket_id", Val::opt(bucket))],
        )?;
        Ok(())
    }

    fn bucket(&self, id: BucketId) -> Result<Bucket> {
        self.conn()
            .query_row(
                "SELECT name, group_name, description, sort_order, income FROM goal_buckets
                 WHERE id = ?1 AND deleted_at IS NULL",
                [id.to_string()],
                |r| {
                    Ok(Bucket {
                        id,
                        name: r.get(0)?,
                        group: r.get(1)?,
                        description: r.get(2)?,
                        sort_order: r.get(3)?,
                        income: Income::from_text(&r.get::<_, String>(4)?),
                    })
                },
            )
            .optional()?
            .ok_or_else(|| Error::not_found("goal_buckets", id))
    }

    fn check_bucket(&self, b: &Bucket) -> Result<()> {
        if b.name.trim().is_empty() {
            return Err(Error::invalid("name", "must not be empty"));
        }
        let clash: Option<String> = self
            .conn()
            .query_row(
                "SELECT id FROM goal_buckets
                 WHERE lower(name) = lower(?1) AND deleted_at IS NULL AND id != ?2",
                [b.name.trim().to_string(), b.id.to_string()],
                |r| r.get(0),
            )
            .optional()?;
        match clash {
            Some(_) => Err(Error::invalid(
                "name",
                format!("there is already a bucket called \"{}\"", b.name.trim()),
            )),
            None => Ok(()),
        }
    }
}

/// Net worth on a date, split by item. Items are in the order first met.
#[derive(Clone, Debug)]
pub struct ItemSplit {
    pub valuation: Valuation,
    /// Signed values in the split's currency; debts are negative. They add up
    /// to `valuation.net_worth` exactly. Items worth nothing are left out.
    pub values: BTreeMap<Item, Decimal>,
}

impl Ledger {
    /// [`Ledger::net_worth`] split by item (spec 029): each real security in
    /// a line goes to the security, the rest of the line to the account.
    pub fn split_by_item(&self, date: NaiveDate, currency: Currency) -> Result<ItemSplit> {
        let valuation = self.net_worth(date, currency)?;
        let mut values: BTreeMap<Item, Decimal> = BTreeMap::new();
        for line in &valuation.lines {
            for (item, amount) in self.split_line(line, date) {
                *values.entry(item).or_default() += amount;
            }
        }
        values.retain(|_, v| !v.is_zero());
        Ok(ItemSplit { valuation, values })
    }

    /// Pieces that add up to `line.net` exactly.
    pub(crate) fn split_line(&self, line: &Line, date: NaiveDate) -> Vec<(Item, Decimal)> {
        let pieces = self.holding_pieces(line, date);
        let account = Item::Account(line.account_id);
        if pieces.is_empty() {
            return vec![(account, line.net.amount)];
        }
        let mut split: Vec<(Item, Decimal)> = pieces
            .into_iter()
            .map(|(security, value)| match security.kind {
                SecurityKind::Currency => (account, value),
                _ => (Item::Security(security.id), value),
            })
            .collect();
        let sum: Decimal = split.iter().map(|(_, v)| *v).sum();
        // A general balance beside the securities is the account's. Otherwise
        // any rounding residue goes to the line's last piece.
        if self.has_general(line, date) {
            split.push((account, line.net.amount - sum));
        } else if let Some(last) = split.last_mut() {
            last.1 += line.net.amount - sum;
        }
        split
    }
}

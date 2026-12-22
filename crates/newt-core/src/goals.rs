//! Goal buckets (spec 029): the groups the owner sets targets for, which
//! securities and accounts are in them, what each holds on a date, and each
//! year's targets.
//!
//! A bucket is set with [`Writer::set_bucket`], never through the account or
//! security writes, so saving those forms can't clear it.

use std::collections::{BTreeMap, HashMap};

use chrono::NaiveDate;
use rusqlite::{Connection, OptionalExtension};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};

use crate::calc::{Ledger, Line, Valuation};
use crate::db::{Columns, Db, Val, Writer};
use crate::error::{Error, Result};
use crate::ids::{AccountId, BucketId, GoalAmountId, GoalYearId, SecurityId};
use crate::model::SecurityKind;
use crate::money::{Currency, parse_decimal};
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

/// The yearly rates, as fractions.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rates {
    pub income: Decimal,
    pub withdrawal: Decimal,
}

impl Default for Rates {
    /// 6% and 4%.
    fn default() -> Self {
        Rates {
            income: Decimal::new(6, 2),
            withdrawal: Decimal::new(4, 2),
        }
    }
}

const INCOME_RATE: &str = "goals_income_rate";
const WITHDRAWAL_RATE: &str = "goals_withdrawal_rate";

/// The rates in use: the stored ones, else the starting ones.
pub fn rates(db: &Db) -> Result<Rates> {
    let stored = |key: &str, or: Decimal| -> Result<Decimal> {
        db.setting(key)?
            .map_or(Ok(or), |text| parse_decimal("rate", &text))
    };
    let start = Rates::default();
    Ok(Rates {
        income: stored(INCOME_RATE, start.income)?,
        withdrawal: stored(WITHDRAWAL_RATE, start.withdrawal)?,
    })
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

/// One bucket's figures for a year, in CAD.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct BucketFigures {
    pub target: Option<Decimal>,
    /// A stored actual, for a finished year.
    pub actual: Option<Decimal>,
}

/// Everything typed for one year, in CAD.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GoalYear {
    pub year: i32,
    /// Counts only while no bucket has a target.
    pub net_worth_target: Option<Decimal>,
    pub rent_target: Option<Decimal>,
    pub rent_actual: Option<Decimal>,
    pub buckets: BTreeMap<BucketId, BucketFigures>,
}

impl GoalYear {
    pub fn new(year: i32) -> Self {
        GoalYear {
            year,
            ..Default::default()
        }
    }

    /// The year's net worth target: the sum of its bucket targets, or the
    /// typed total when there are none.
    pub fn net_worth_goal(&self) -> Option<Decimal> {
        sum_of(self.buckets.values().filter_map(|b| b.target)).or(self.net_worth_target)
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

fn amount(text: Option<String>) -> Result<Option<Decimal>> {
    text.map(|t| parse_decimal("amount", &t)).transpose()
}

/// Every year with a figure, oldest first. Figures of deleted buckets are left
/// out.
pub fn goal_years(db: &Db) -> Result<Vec<GoalYear>> {
    read_goal_years(db.conn())
}

/// [`goal_years`] on any connection, so a write can read them too.
pub(crate) fn read_goal_years(conn: &Connection) -> Result<Vec<GoalYear>> {
    let mut years: BTreeMap<i32, GoalYear> = BTreeMap::new();
    for r in rows(
        conn,
        "SELECT year, net_worth_target, rent_target, rent_actual FROM goal_years
         WHERE deleted_at IS NULL",
        [],
    )? {
        let year = r.int(0)? as i32;
        let entry = years.entry(year).or_insert_with(|| GoalYear::new(year));
        entry.net_worth_target = amount(r.opt_text(1)?)?;
        entry.rent_target = amount(r.opt_text(2)?)?;
        entry.rent_actual = amount(r.opt_text(3)?)?;
    }
    for r in rows(
        conn,
        "SELECT a.year, a.bucket_id, a.target, a.actual FROM goal_amounts a
         JOIN goal_buckets b ON b.id = a.bucket_id AND b.deleted_at IS NULL
         WHERE a.deleted_at IS NULL",
        [],
    )? {
        let year = r.int(0)? as i32;
        let figures = BucketFigures {
            target: amount(r.opt_text(2)?)?,
            actual: amount(r.opt_text(3)?)?,
        };
        years
            .entry(year)
            .or_insert_with(|| GoalYear::new(year))
            .buckets
            .insert(r.parse(1)?, figures);
    }
    Ok(years.into_values().collect())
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
    /// while any year has a target or stored actual for it.
    pub fn delete_bucket(&mut self, id: BucketId) -> Result<()> {
        let bucket = self.bucket(id)?;
        let years: Vec<String> = rows(
            self.conn(),
            "SELECT year FROM goal_amounts
             WHERE bucket_id = ?1 AND deleted_at IS NULL ORDER BY year",
            [id.to_string()],
        )?
        .iter()
        .map(|r| r.int(0).map(|y| y.to_string()))
        .collect::<Result<_>>()?;
        if !years.is_empty() {
            return Err(Error::invalid(
                "bucket",
                format!(
                    "\"{}\" has figures for {}. Rename it, or clear those first.",
                    bucket.name,
                    years.join(", ")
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

    /// Replaces one year's figures with those given. A figure left out is
    /// removed.
    pub fn save_goal_year(&mut self, goal: &GoalYear) -> Result<()> {
        if !(1900..=2200).contains(&goal.year) {
            return Err(Error::invalid("year", "enter a year such as 2027"));
        }
        let year_figures = [goal.net_worth_target, goal.rent_target, goal.rent_actual];
        let bucket_figures = goal.buckets.values().flat_map(|b| [b.target, b.actual]);
        if !year_figures
            .into_iter()
            .chain(bucket_figures)
            .flatten()
            .all(in_range)
        {
            return Err(Error::invalid("amount", "that amount is too large"));
        }
        self.save_year_row(goal)?;
        let old: HashMap<BucketId, (GoalAmountId, BucketFigures)> = rows(
            self.conn(),
            "SELECT bucket_id, id, target, actual FROM goal_amounts
             WHERE year = ?1 AND deleted_at IS NULL",
            [goal.year],
        )?
        .iter()
        .map(|r| {
            let figures = BucketFigures {
                target: amount(r.opt_text(2)?)?,
                actual: amount(r.opt_text(3)?)?,
            };
            Ok((r.parse(0)?, (r.parse(1)?, figures)))
        })
        .collect::<Result<_>>()?;
        let stored = |f: &BucketFigures| -> Columns {
            vec![
                ("target", Val::opt(f.target)),
                ("actual", Val::opt(f.actual)),
            ]
        };
        for (bucket, figures) in &goal.buckets {
            if *figures == BucketFigures::default() {
                continue;
            }
            self.bucket(*bucket)?;
            match old.get(bucket) {
                Some((id, before)) => {
                    self.update_row(
                        "goal_amounts",
                        "id",
                        &id.to_string(),
                        &stored(before),
                        &stored(figures),
                    )?;
                }
                None => {
                    let mut all = vec![
                        ("year", Val::Int(goal.year.into())),
                        ("bucket_id", Val::text(bucket)),
                    ];
                    all.extend(stored(figures));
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

    fn save_year_row(&mut self, goal: &GoalYear) -> Result<()> {
        let columns = |net: Option<Decimal>, rent: Option<Decimal>, got: Option<Decimal>| {
            vec![
                ("net_worth_target", Val::opt(net)),
                ("rent_target", Val::opt(rent)),
                ("rent_actual", Val::opt(got)),
            ]
        };
        let new = columns(goal.net_worth_target, goal.rent_target, goal.rent_actual);
        let empty = new.iter().all(|(_, v)| *v == Val::Null);
        // The row's ID and its three figures, as stored.
        let old: Option<(String, [Option<String>; 3])> = self
            .conn()
            .query_row(
                "SELECT id, net_worth_target, rent_target, rent_actual FROM goal_years
                 WHERE year = ?1 AND deleted_at IS NULL",
                [goal.year],
                |r| Ok((r.get(0)?, [r.get(1)?, r.get(2)?, r.get(3)?])),
            )
            .optional()?;
        match old {
            Some((id, _)) if empty => self.soft_delete_row("goal_years", &id),
            Some((id, [net, rent, got])) => {
                let before = columns(amount(net)?, amount(rent)?, amount(got)?);
                self.update_row("goal_years", "id", &id, &before, &new)?;
                Ok(())
            }
            None if empty => Ok(()),
            None => {
                let mut all = vec![("year", Val::Int(goal.year.into()))];
                all.extend(new);
                let id = GoalYearId::new().to_string();
                self.insert_row("goal_years", "id", &id, all)
            }
        }
    }

    pub fn set_rates(&mut self, rates: Rates) -> Result<()> {
        let all = [
            (INCOME_RATE, rates.income),
            (WITHDRAWAL_RATE, rates.withdrawal),
        ];
        if !all
            .iter()
            .all(|(_, r)| (Decimal::ZERO..=Decimal::ONE).contains(r))
        {
            return Err(Error::invalid("rate", "a rate is from 0% to 100%"));
        }
        for (key, rate) in all {
            self.set_setting(key, &rate.normalize().to_string())?;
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
    fn split_line(&self, line: &Line, date: NaiveDate) -> Vec<(Item, Decimal)> {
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

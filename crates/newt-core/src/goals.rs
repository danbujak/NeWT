//! Goal buckets (spec 029): the groups the owner sets targets for, which
//! securities and accounts are in them, and what each holds on a date.
//!
//! A bucket is set with [`Writer::set_bucket`], never through the account or
//! security writes, so saving those forms can't clear it.

use std::collections::{BTreeMap, HashMap};

use chrono::NaiveDate;
use rusqlite::OptionalExtension;
use rust_decimal::Decimal;

use crate::calc::{Ledger, Line, Valuation};
use crate::db::{Columns, Db, Val, Writer};
use crate::error::{Error, Result};
use crate::ids::{AccountId, BucketId, SecurityId};
use crate::model::SecurityKind;
use crate::money::Currency;
use crate::store::{Queries, rows};

/// A bucket, such as "Bonds".
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Bucket {
    pub id: BucketId,
    pub name: String,
    /// The heading it sits under, such as "Investments". Empty for none.
    pub group: String,
    /// A few words on what belongs in it.
    pub description: Option<String>,
    pub sort_order: i64,
}

impl Bucket {
    pub fn new(name: impl Into<String>, group: impl Into<String>) -> Self {
        Bucket {
            id: BucketId::new(),
            name: name.into(),
            group: group.into(),
            description: None,
            sort_order: 0,
        }
    }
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
        ("sort_order", Val::Int(b.sort_order)),
    ]
}

/// Every live bucket, in order. Each group's buckets stand together, groups in
/// the order of their first bucket. A bucket without a group stands alone.
pub fn buckets(db: &Db) -> Result<Vec<Bucket>> {
    let mut found: Vec<Bucket> = rows(
        db.conn(),
        "SELECT id, name, group_name, description, sort_order FROM goal_buckets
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
        let mut all = columns(b);
        all.push(("income", Val::text("none")));
        self.insert_row("goal_buckets", "id", &b.id.to_string(), all)?;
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

    /// Deletes a bucket. Whatever was in it is in no bucket afterwards.
    pub fn delete_bucket(&mut self, id: BucketId) -> Result<()> {
        self.bucket(id)?;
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
                "SELECT name, group_name, description, sort_order FROM goal_buckets
                 WHERE id = ?1 AND deleted_at IS NULL",
                [id.to_string()],
                |r| {
                    Ok(Bucket {
                        id,
                        name: r.get(0)?,
                        group: r.get(1)?,
                        description: r.get(2)?,
                        sort_order: r.get(3)?,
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
        // Any rounding residue goes to the line's last piece.
        if let Some(last) = split.last_mut() {
            last.1 += line.net.amount - sum;
        }
        split
    }
}

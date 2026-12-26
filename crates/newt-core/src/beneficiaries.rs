//! Who each account goes to (spec 042). They are kept for the estate summary
//! and play no part in any calculation.

use std::collections::HashMap;

use rust_decimal::Decimal;

use crate::db::{Columns, Db, Val, Writer};
use crate::error::{Error, Result};
use crate::ids::{AccountId, BeneficiaryId};
use crate::money::parse_decimal;
use crate::store::{Queries, rows};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Beneficiary {
    pub name: String,
    pub relationship: String,
    /// Out of 100.
    pub percent: Decimal,
}

struct Stored {
    id: String,
    account_id: AccountId,
    position: i64,
    beneficiary: Beneficiary,
}

fn read(conn: &rusqlite::Connection) -> Result<Vec<Stored>> {
    rows(
        conn,
        "SELECT id, account_id, position, name, relationship, percent FROM beneficiaries
         WHERE deleted_at IS NULL ORDER BY account_id, position, id",
        [],
    )?
    .iter()
    .map(|r| {
        Ok(Stored {
            id: r.text(0)?,
            account_id: r.parse(1)?,
            position: r.int(2)?,
            beneficiary: Beneficiary {
                name: r.text(3)?,
                relationship: r.text(4)?,
                percent: parse_decimal("percent", &r.text(5)?)?,
            },
        })
    })
    .collect()
}

/// The beneficiaries of every account that has any, each in the order typed.
pub fn all_beneficiaries(db: &Db) -> Result<HashMap<AccountId, Vec<Beneficiary>>> {
    let mut all: HashMap<AccountId, Vec<Beneficiary>> = HashMap::new();
    for row in read(db.conn())? {
        all.entry(row.account_id).or_default().push(row.beneficiary);
    }
    Ok(all)
}

fn columns(account: AccountId, position: i64, b: &Beneficiary) -> Columns {
    vec![
        ("account_id", Val::text(account)),
        ("position", Val::Int(position)),
        ("name", Val::text(&b.name)),
        ("relationship", Val::text(&b.relationship)),
        ("percent", Val::text(b.percent.normalize())),
    ]
}

fn check(list: &[Beneficiary]) -> Result<()> {
    let invalid = |message: &str| Err(Error::invalid("beneficiaries", message));
    let mut total = Decimal::ZERO;
    for b in list {
        if b.name.trim().is_empty() {
            return invalid("each beneficiary needs a name");
        }
        if b.relationship.trim().is_empty() {
            return invalid("each beneficiary needs a relationship");
        }
        if b.percent <= Decimal::ZERO || b.percent > Decimal::ONE_HUNDRED {
            return invalid("each percentage must be more than 0 and at most 100");
        }
        total += b.percent;
    }
    if total > Decimal::ONE_HUNDRED {
        return invalid("the percentages add up to more than 100");
    }
    Ok(())
}

impl Writer<'_> {
    /// Makes `list` the beneficiaries of `account`. Rows are kept by position,
    /// so only what changed is written.
    pub fn set_beneficiaries(&mut self, account: AccountId, list: &[Beneficiary]) -> Result<()> {
        self.account(account)?;
        check(list)?;
        let mut old = read(self.conn())?
            .into_iter()
            .filter(|s| s.account_id == account);
        for (position, b) in list.iter().enumerate() {
            let position = position as i64;
            let new = columns(account, position, b);
            match old.next() {
                Some(s) => {
                    let was = columns(account, s.position, &s.beneficiary);
                    self.update_row("beneficiaries", "id", &s.id, &was, &new)?;
                }
                None => {
                    let id = BeneficiaryId::new().to_string();
                    self.insert_row("beneficiaries", "id", &id, new)?;
                }
            }
        }
        for s in old {
            self.soft_delete_row("beneficiaries", &s.id)?;
        }
        Ok(())
    }

    /// Deletes every beneficiary of `account`.
    pub(crate) fn delete_beneficiaries_of(&mut self, account: AccountId) -> Result<()> {
        for s in read(self.conn())? {
            if s.account_id == account {
                self.soft_delete_row("beneficiaries", &s.id)?;
            }
        }
        Ok(())
    }

    /// For a merge of accounts: `source`'s beneficiaries move to `target` when
    /// `target` has none, and are deleted otherwise.
    pub(crate) fn move_beneficiaries(
        &mut self,
        source: AccountId,
        target: AccountId,
    ) -> Result<()> {
        let mut from = Vec::new();
        let mut has_own = false;
        for s in read(self.conn())? {
            if s.account_id == source {
                from.push(s.beneficiary);
            } else if s.account_id == target {
                has_own = true;
            }
        }
        self.delete_beneficiaries_of(source)?;
        if !has_own && !from.is_empty() {
            self.set_beneficiaries(target, &from)?;
        }
        Ok(())
    }
}

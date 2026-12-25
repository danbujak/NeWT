//! Assessed values of property (spec 038): what an authority says a property
//! is worth, by date. They are compared with the value on the books and are
//! not part of net worth.

use chrono::NaiveDate;
use rust_decimal::Decimal;

use crate::db::{Columns, Db, Val, Writer};
use crate::error::{Error, Result};
use crate::goals::in_range;
use crate::ids::{AccountId, AssessmentId};
use crate::money::{Currency, Money, parse_decimal};
use crate::store::rows;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Assessment {
    pub id: AssessmentId,
    pub account_id: AccountId,
    pub date: NaiveDate,
    /// For the whole property, in the currency it was typed in.
    pub value: Money,
}

/// Every live assessed value, newest first.
pub fn all_assessments(db: &Db) -> Result<Vec<Assessment>> {
    read(db.conn())
}

fn read(conn: &rusqlite::Connection) -> Result<Vec<Assessment>> {
    rows(
        conn,
        "SELECT id, account_id, date, value, currency FROM assessments
         WHERE deleted_at IS NULL ORDER BY date DESC, id",
        [],
    )?
    .iter()
    .map(|r| {
        Ok(Assessment {
            id: r.parse(0)?,
            account_id: r.parse(1)?,
            date: r.parse(2)?,
            value: Money::new(
                parse_decimal("value", &r.text(3)?)?,
                r.parse::<Currency>(4)?,
            ),
        })
    })
    .collect()
}

fn columns(a: &Assessment) -> Columns {
    vec![
        ("account_id", Val::text(a.account_id)),
        ("date", Val::text(a.date)),
        ("value", Val::text(a.value.amount.normalize())),
        ("currency", Val::text(a.value.currency)),
    ]
}

impl Writer<'_> {
    /// Records an assessed value. One already on that date is replaced.
    pub fn save_assessment(
        &mut self,
        account: AccountId,
        date: NaiveDate,
        value: Money,
    ) -> Result<()> {
        if value.amount <= Decimal::ZERO {
            return Err(Error::invalid("value", "must be more than zero"));
        }
        if !in_range(value.amount) {
            return Err(Error::invalid("value", "that amount is too large"));
        }
        let old = read(self.conn())?
            .into_iter()
            .find(|a| a.account_id == account && a.date == date);
        let new = Assessment {
            id: old.as_ref().map_or_else(AssessmentId::new, |a| a.id),
            account_id: account,
            date,
            value,
        };
        let id = new.id.to_string();
        match old {
            Some(old) => {
                self.update_row("assessments", "id", &id, &columns(&old), &columns(&new))?;
            }
            None => self.insert_row("assessments", "id", &id, columns(&new))?,
        }
        Ok(())
    }

    pub fn delete_assessment(&mut self, id: AssessmentId) -> Result<()> {
        self.soft_delete_row("assessments", &id.to_string())
    }

    /// Deletes every assessed value of `account`.
    pub(crate) fn delete_assessments_of(&mut self, account: AccountId) -> Result<()> {
        for a in read(self.conn())? {
            if a.account_id == account {
                self.delete_assessment(a.id)?;
            }
        }
        Ok(())
    }

    /// For a merge of accounts: `source`'s values move to `target`, except on
    /// a date `target` already has one.
    pub(crate) fn move_assessments(&mut self, source: AccountId, target: AccountId) -> Result<()> {
        let all = read(self.conn())?;
        for a in all.iter().filter(|a| a.account_id == source) {
            self.delete_assessment(a.id)?;
            if !all
                .iter()
                .any(|t| t.account_id == target && t.date == a.date)
            {
                self.save_assessment(target, a.date, a.value)?;
            }
        }
        Ok(())
    }
}

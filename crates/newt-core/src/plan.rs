//! The plan (spec 044): steps to tick off, things not to buy until a date, and
//! free notes. It only records what the owner means to do: no balance or
//! holding changes when a step is done.

use chrono::NaiveDate;

use crate::db::{Columns, Db, Val, Writer};
use crate::error::{Error, Result};
use crate::ids::{AccountId, PlanHoldId, PlanStepId};
use crate::store::{Queries, rows};

/// The `settings` row holding the notes.
const NOTES: &str = "plan_notes";

/// One thing to do, such as a trade.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Step {
    pub id: PlanStepId,
    pub due_on: Option<NaiveDate>,
    /// Any day from `due_on` will do, so it is never overdue.
    pub or_later: bool,
    pub account: Option<AccountId>,
    pub what: String,
    /// As typed; may be empty.
    pub amount: String,
    pub done_on: Option<NaiveDate>,
}

/// Something not to buy for now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hold {
    pub id: PlanHoldId,
    pub what: String,
    /// The first day it may be bought again.
    pub until: NaiveDate,
    /// `None` for any account.
    pub account: Option<AccountId>,
    /// May be empty.
    pub reason: String,
}

/// Every live step: those to do by date (undated last), then those done, the
/// latest first.
pub fn steps(db: &Db) -> Result<Vec<Step>> {
    let mut found: Vec<Step> = rows(
        db.conn(),
        "SELECT id, due_on, or_later, account_id, what, amount, done_on
         FROM plan_steps WHERE deleted_at IS NULL ORDER BY id",
        [],
    )?
    .iter()
    .map(|r| {
        Ok(Step {
            id: r.parse(0)?,
            due_on: r.opt_parse(1)?,
            or_later: r.int(2)? != 0,
            account: r.opt_parse(3)?,
            what: r.text(4)?,
            amount: r.text(5)?,
            done_on: r.opt_parse(6)?,
        })
    })
    .collect::<Result<_>>()?;
    // Stable: equal dates stay in the order they were added.
    found.sort_by_key(|s| {
        (
            s.done_on.is_some(),
            s.done_on.map(std::cmp::Reverse),
            s.due_on.is_none(),
            s.due_on,
        )
    });
    Ok(found)
}

/// Every live hold, the one ending soonest first.
pub fn holds(db: &Db) -> Result<Vec<Hold>> {
    let mut found: Vec<Hold> = rows(
        db.conn(),
        "SELECT id, what, until, account_id, reason
         FROM plan_holds WHERE deleted_at IS NULL ORDER BY id",
        [],
    )?
    .iter()
    .map(|r| {
        Ok(Hold {
            id: r.parse(0)?,
            what: r.text(1)?,
            until: r.parse(2)?,
            account: r.opt_parse(3)?,
            reason: r.text(4)?,
        })
    })
    .collect::<Result<_>>()?;
    found.sort_by_key(|h| h.until);
    Ok(found)
}

pub fn notes(db: &Db) -> Result<String> {
    Ok(db.setting(NOTES)?.unwrap_or_default())
}

fn step_columns(s: &Step) -> Columns {
    vec![
        ("due_on", Val::opt(s.due_on)),
        (
            "or_later",
            Val::Int((s.or_later && s.due_on.is_some()).into()),
        ),
        ("account_id", Val::opt(s.account)),
        ("what", Val::text(s.what.trim())),
        ("amount", Val::text(s.amount.trim())),
        ("done_on", Val::opt(s.done_on)),
    ]
}

fn hold_columns(h: &Hold) -> Columns {
    vec![
        ("what", Val::text(h.what.trim())),
        ("until", Val::text(h.until)),
        ("account_id", Val::opt(h.account)),
        ("reason", Val::text(h.reason.trim())),
    ]
}

impl Writer<'_> {
    /// The live steps as stored columns, read inside this write.
    fn plan_step(&self, id: PlanStepId) -> Result<Option<Step>> {
        let found = rows(
            self.conn(),
            "SELECT due_on, or_later, account_id, what, amount, done_on
             FROM plan_steps WHERE id = ?1 AND deleted_at IS NULL",
            [id.to_string()],
        )?;
        found
            .first()
            .map(|r| {
                Ok(Step {
                    id,
                    due_on: r.opt_parse(0)?,
                    or_later: r.int(1)? != 0,
                    account: r.opt_parse(2)?,
                    what: r.text(3)?,
                    amount: r.text(4)?,
                    done_on: r.opt_parse(5)?,
                })
            })
            .transpose()
    }

    fn plan_hold(&self, id: PlanHoldId) -> Result<Option<Hold>> {
        let found = rows(
            self.conn(),
            "SELECT what, until, account_id, reason
             FROM plan_holds WHERE id = ?1 AND deleted_at IS NULL",
            [id.to_string()],
        )?;
        found
            .first()
            .map(|r| {
                Ok(Hold {
                    id,
                    what: r.text(0)?,
                    until: r.parse(1)?,
                    account: r.opt_parse(2)?,
                    reason: r.text(3)?,
                })
            })
            .transpose()
    }

    fn check_plan_account(&self, account: Option<AccountId>) -> Result<()> {
        if let Some(id) = account {
            self.account(id)
                .map_err(|_| Error::invalid("account", "the account doesn't exist"))?;
        }
        Ok(())
    }

    /// Adds a step, or replaces what was typed for the one with its ID.
    /// Whether it is done is kept: [`Self::set_plan_step_done`] changes that.
    pub fn save_plan_step(&mut self, step: &Step) -> Result<()> {
        if step.what.trim().is_empty() {
            return Err(Error::invalid("what", "say what to do"));
        }
        self.check_plan_account(step.account)?;
        let id = step.id.to_string();
        match self.plan_step(step.id)? {
            Some(before) => {
                let after = Step {
                    done_on: before.done_on,
                    ..step.clone()
                };
                self.update_row(
                    "plan_steps",
                    "id",
                    &id,
                    &step_columns(&before),
                    &step_columns(&after),
                )?;
                Ok(())
            }
            None => self.insert_row("plan_steps", "id", &id, step_columns(step)),
        }
    }

    /// Ticks a step off on a day, or (`None`) puts it back.
    pub fn set_plan_step_done(&mut self, id: PlanStepId, on: Option<NaiveDate>) -> Result<()> {
        let before = self
            .plan_step(id)?
            .ok_or_else(|| Error::not_found("plan_steps", id.to_string()))?;
        let after = Step {
            done_on: on,
            ..before.clone()
        };
        self.update_row(
            "plan_steps",
            "id",
            &id.to_string(),
            &step_columns(&before),
            &step_columns(&after),
        )?;
        Ok(())
    }

    pub fn delete_plan_step(&mut self, id: PlanStepId) -> Result<()> {
        self.soft_delete_row("plan_steps", &id.to_string())
    }

    /// Adds a hold, or replaces the one with its ID.
    pub fn save_plan_hold(&mut self, hold: &Hold) -> Result<()> {
        if hold.what.trim().is_empty() {
            return Err(Error::invalid("what", "say what not to buy"));
        }
        self.check_plan_account(hold.account)?;
        let id = hold.id.to_string();
        match self.plan_hold(hold.id)? {
            Some(before) => {
                self.update_row(
                    "plan_holds",
                    "id",
                    &id,
                    &hold_columns(&before),
                    &hold_columns(hold),
                )?;
                Ok(())
            }
            None => self.insert_row("plan_holds", "id", &id, hold_columns(hold)),
        }
    }

    pub fn delete_plan_hold(&mut self, id: PlanHoldId) -> Result<()> {
        self.soft_delete_row("plan_holds", &id.to_string())
    }

    pub fn set_plan_notes(&mut self, text: &str) -> Result<()> {
        let saved = self.setting(NOTES)?;
        if saved.as_deref().unwrap_or_default() != text {
            self.set_setting(NOTES, text)?;
        }
        Ok(())
    }

    /// Moves the plan's mentions of `account` to `to`, or to no account.
    pub(crate) fn move_plan_account(
        &mut self,
        account: AccountId,
        to: Option<AccountId>,
    ) -> Result<()> {
        for table in ["plan_steps", "plan_holds"] {
            let ids = rows(
                self.conn(),
                &format!("SELECT id FROM {table} WHERE account_id = ?1 AND deleted_at IS NULL"),
                [account.to_string()],
            )?;
            for row in ids {
                self.update_row(
                    table,
                    "id",
                    &row.text(0)?,
                    &vec![("account_id", Val::text(account))],
                    &vec![("account_id", Val::opt(to))],
                )?;
            }
        }
        Ok(())
    }
}

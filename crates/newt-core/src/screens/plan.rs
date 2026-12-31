//! The Plan screen (spec 044), which the Dashboard and Allocation also read for
//! what is due next.

use chrono::{Datelike, NaiveDate};
use serde::{Deserialize, Serialize};

use super::*;
use crate::db::Db;
use crate::ids::{AccountId, PlanHoldId, PlanStepId};
use crate::plan::{Hold, Step, holds, notes, steps};
use crate::store::Queries;

/// A step's fields, as typed. An empty ID adds one.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct PlanStepInput {
    pub id: String,
    /// Empty for no date.
    pub due_on: String,
    pub or_later: bool,
    /// Empty for no account.
    pub account_id: String,
    pub what: String,
    pub amount: String,
}

/// A hold's fields, as typed. An empty ID adds one.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct PlanHoldInput {
    pub id: String,
    pub what: String,
    pub until: String,
    /// Empty for any account.
    pub account_id: String,
    pub reason: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct PlanStepRow {
    /// "Today", "Jan 8", "Feb 16 or later", "Overdue · Jan 8", "Now" or empty.
    pub when: String,
    /// It can be done today, so `when` stands out.
    pub due: bool,
    /// The account's name, or empty.
    pub account: String,
    pub what: String,
    pub amount: String,
    /// The day it was ticked off.
    pub done_on: Option<String>,
    pub form: PlanStepInput,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct PlanHoldRow {
    pub what: String,
    /// "Feb 16".
    pub until: String,
    /// The account's name, or "any account".
    pub account: String,
    pub reason: String,
    /// "49 days left"; empty once ended.
    pub left: String,
    pub form: PlanHoldInput,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct PlanAccount {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct PlanScreen {
    /// Still in force, the one ending soonest first.
    pub holds: Vec<PlanHoldRow>,
    pub ended_holds: Vec<PlanHoldRow>,
    /// By date, undated last.
    pub to_do: Vec<PlanStepRow>,
    /// The latest first.
    pub done: Vec<PlanStepRow>,
    pub notes: String,
    /// The open accounts and any the plan names, for the forms.
    pub accounts: Vec<PlanAccount>,
}

/// "Jan 8", with the year when the date is far enough off to be mistaken.
fn day(date: NaiveDate, today: NaiveDate) -> String {
    if (date - today).num_days().abs() > 300 {
        format!("{} {}, {}", date.format("%b"), date.day(), date.year())
    } else {
        format!("{} {}", date.format("%b"), date.day())
    }
}

fn step_row(s: &Step, names: &BTreeMap<AccountId, String>, today: NaiveDate) -> PlanStepRow {
    let (when, due) = match s.due_on {
        None => (String::new(), false),
        Some(d) if d > today && s.or_later => (format!("{} or later", day(d, today)), false),
        Some(d) if d > today => (day(d, today), false),
        Some(d) if d == today => ("Today".to_string(), true),
        Some(_) if s.or_later => ("Now".to_string(), true),
        Some(d) => (format!("Overdue · {}", day(d, today)), true),
    };
    let done = s.done_on.is_some();
    PlanStepRow {
        when: match s.due_on {
            Some(d) if done => day(d, today),
            _ => when,
        },
        due: due && !done,
        account: s
            .account
            .and_then(|a| names.get(&a).cloned())
            .unwrap_or_default(),
        what: s.what.clone(),
        amount: s.amount.clone(),
        done_on: s.done_on.map(|d| day(d, today)),
        form: PlanStepInput {
            id: s.id.to_string(),
            due_on: s.due_on.map(|d| d.to_string()).unwrap_or_default(),
            or_later: s.or_later,
            account_id: s.account.map(|a| a.to_string()).unwrap_or_default(),
            what: s.what.clone(),
            amount: s.amount.clone(),
        },
    }
}

fn hold_row(h: &Hold, names: &BTreeMap<AccountId, String>, today: NaiveDate) -> PlanHoldRow {
    let days = (h.until - today).num_days();
    PlanHoldRow {
        what: h.what.clone(),
        until: day(h.until, today),
        account: h
            .account
            .and_then(|a| names.get(&a).cloned())
            .unwrap_or_else(|| "any account".to_string()),
        reason: h.reason.clone(),
        left: match days {
            ..=0 => String::new(),
            1 => "1 day left".to_string(),
            _ => format!("{days} days left"),
        },
        form: PlanHoldInput {
            id: h.id.to_string(),
            what: h.what.clone(),
            until: h.until.to_string(),
            account_id: h.account.map(|a| a.to_string()).unwrap_or_default(),
            reason: h.reason.clone(),
        },
    }
}

/// The Plan screen as of `today`.
pub fn plan_screen(db: &Db, today: NaiveDate) -> ScreenResult<PlanScreen> {
    let all = db.accounts()?;
    let names: BTreeMap<AccountId, String> = all.iter().map(|a| (a.id, a.name.clone())).collect();
    let (all_steps, all_holds) = (steps(db)?, holds(db)?);
    // A closed account stays on offer while the plan names it.
    let named: Vec<AccountId> = all_steps
        .iter()
        .filter_map(|s| s.account)
        .chain(all_holds.iter().filter_map(|h| h.account))
        .collect();
    let mut accounts: Vec<PlanAccount> = all
        .iter()
        .filter(|a| a.closed_on.is_none_or(|c| c > today) || named.contains(&a.id))
        .map(|a| PlanAccount {
            id: a.id.to_string(),
            name: a.name.clone(),
        })
        .collect();
    accounts.sort_by_key(|a| a.name.to_lowercase());

    let (done, to_do): (Vec<Step>, Vec<Step>) =
        all_steps.into_iter().partition(|s| s.done_on.is_some());
    let (live, ended): (Vec<Hold>, Vec<Hold>) =
        all_holds.into_iter().partition(|h| h.until > today);
    Ok(PlanScreen {
        holds: live.iter().map(|h| hold_row(h, &names, today)).collect(),
        ended_holds: ended.iter().map(|h| hold_row(h, &names, today)).collect(),
        to_do: to_do.iter().map(|s| step_row(s, &names, today)).collect(),
        done: done.iter().map(|s| step_row(s, &names, today)).collect(),
        notes: notes(db)?,
        accounts,
    })
}

/// Adds or changes a step.
pub fn save_plan_step(db: &mut Db, input: &PlanStepInput) -> ScreenResult<()> {
    let id: Option<PlanStepId> = optional_id("id", &input.id)?;
    let step = Step {
        id: id.unwrap_or_default(),
        due_on: optional_date("due_on", &input.due_on)?,
        or_later: input.or_later,
        account: optional_id("account", &input.account_id)?,
        what: input.what.clone(),
        amount: input.amount.clone(),
        done_on: None,
    };
    db.write(|w| w.save_plan_step(&step))?;
    Ok(())
}

/// Ticks a step off today, or puts it back.
pub fn set_plan_step_done(db: &mut Db, id: &str, done: bool, today: NaiveDate) -> ScreenResult<()> {
    let id: PlanStepId = parse_id("id", id)?;
    db.write(|w| w.set_plan_step_done(id, done.then_some(today)))?;
    Ok(())
}

pub fn delete_plan_step(db: &mut Db, id: &str) -> ScreenResult<()> {
    let id: PlanStepId = parse_id("id", id)?;
    db.write(|w| w.delete_plan_step(id))?;
    Ok(())
}

/// Adds or changes a hold.
pub fn save_plan_hold(db: &mut Db, input: &PlanHoldInput) -> ScreenResult<()> {
    let id: Option<PlanHoldId> = optional_id("id", &input.id)?;
    let hold = Hold {
        id: id.unwrap_or_default(),
        what: input.what.clone(),
        until: parse_date("until", &input.until)?,
        account: optional_id("account", &input.account_id)?,
        reason: input.reason.clone(),
    };
    db.write(|w| w.save_plan_hold(&hold))?;
    Ok(())
}

pub fn delete_plan_hold(db: &mut Db, id: &str) -> ScreenResult<()> {
    let id: PlanHoldId = parse_id("id", id)?;
    db.write(|w| w.delete_plan_hold(id))?;
    Ok(())
}

pub fn save_plan_notes(db: &mut Db, notes: &str) -> ScreenResult<()> {
    db.write(|w| w.set_plan_notes(notes))?;
    Ok(())
}

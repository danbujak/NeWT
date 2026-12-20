//! The entry form: one balance for one account on one date, added or edited
//! on its own, outside a check-in.

use serde::{Deserialize, Serialize};

use super::*;
use crate::db::Db;
use crate::ids::AccountId;
use crate::model::{Category, Entry, EntryPart, PartKind};
use crate::store::Queries;

/// The entry form's fields, as typed.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct EntryInput {
    /// Empty for a new entry.
    pub id: String,
    pub account_id: String,
    pub date: String,
    /// A percentage: `100`, `50`.
    pub ownership: String,
    /// Asset accounts only; empty for none.
    pub book_value: String,
    pub notes: String,
    /// At least one.
    pub parts: Vec<PartInput>,
}

/// One part row of the entry form.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct PartInput {
    /// `cash`, `invested` or `other`.
    pub kind: String,
    pub currency: String,
    pub amount: String,
}

/// The entry form, filled in, and what it should show.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct EntryForm {
    pub input: EntryInput,
    /// Book value is shown for asset accounts only.
    pub book_value_allowed: bool,
    pub account_name: String,
    pub account_currency: String,
}

/// An entry as the entry form's fields, for editing it or putting it back
/// as it was.
pub fn entry_input(e: &Entry) -> EntryInput {
    EntryInput {
        id: e.id.to_string(),
        account_id: e.account_id.to_string(),
        date: e.date.to_string(),
        ownership: percent_text(e.ownership.value()),
        book_value: e.book_value.map(|b| b.to_string()).unwrap_or_default(),
        notes: e.notes.clone().unwrap_or_default(),
        parts: e
            .parts
            .iter()
            .map(|p| PartInput {
                kind: p.kind.to_string(),
                currency: p.value.currency.to_string(),
                amount: p.value.amount.to_string(),
            })
            .collect(),
    }
}

/// The entry form for account `account_id`: filled with entry `entry_id`, or
/// for a new entry dated `today`, with the kinds and currencies of the
/// account's latest entry and empty amounts (so an old balance can't be
/// saved again by accident).
pub fn entry_form(
    db: &Db,
    account_id: &str,
    entry_id: Option<&str>,
    today: chrono::NaiveDate,
) -> ScreenResult<EntryForm> {
    let account = db.account(parse_id::<AccountId>("account_id", account_id)?)?;
    let account_type = db.account_type(account.type_id)?;
    let input = match entry_id {
        Some(id) => {
            let e = db.entry(super::accounts::entry_id(id)?)?;
            if e.account_id != account.id {
                return Err(ScreenError::general(
                    "that entry belongs to another account",
                ));
            }
            entry_input(&e)
        }
        None => {
            let latest = db
                .entries_for_account(account.id)?
                .into_iter()
                .max_by_key(|e| e.date);
            let parts = match &latest {
                Some(e) => e
                    .parts
                    .iter()
                    .map(|p| PartInput {
                        kind: p.kind.to_string(),
                        currency: p.value.currency.to_string(),
                        amount: String::new(),
                    })
                    .collect(),
                None => vec![PartInput {
                    kind: account_type.default_part_kind.to_string(),
                    currency: account.currency.to_string(),
                    amount: String::new(),
                }],
            };
            EntryInput {
                id: String::new(),
                account_id: account.id.to_string(),
                date: today.to_string(),
                ownership: percent_text(account.default_ownership.value()),
                book_value: String::new(),
                notes: String::new(),
                parts,
            }
        }
    };
    Ok(EntryForm {
        input,
        book_value_allowed: account_type.category == Category::Asset,
        account_name: account.name,
        account_currency: account.currency.to_string(),
    })
}

/// Saves the entry form and returns the entry's ID. A new entry has no
/// check-in; an edited one keeps its check-in and ID. Unlike the core's
/// `save_entry`, a new entry on a date that already has one is refused
/// rather than merged into it.
pub fn save_entry(db: &mut Db, input: &EntryInput) -> ScreenResult<String> {
    let account = db.account(parse_id::<AccountId>("account_id", &input.account_id)?)?;
    let date = parse_date("date", &input.date)?;
    let ownership = parse_percent("ownership", &input.ownership)?;
    let book_value = optional_amount("book_value", &input.book_value)?;
    if input.parts.is_empty() {
        return Err(ScreenError::field(
            "parts",
            "an entry needs at least one part",
        ));
    }
    let mut parts = Vec::with_capacity(input.parts.len());
    for (i, p) in input.parts.iter().enumerate() {
        let kind = PartKind::parse(p.kind.trim()).map_err(|_| {
            ScreenError::field(format!("parts.{i}.kind"), "choose cash, invested or other")
        })?;
        let currency = parse_currency(&format!("parts.{i}.currency"), &p.currency)?;
        let amount = parse_amount(&format!("parts.{i}.amount"), &p.amount)?;
        parts.push(EntryPart::new(kind, Money::new(amount, currency)));
    }

    let same_day = db.entry_on(account.id, date)?;
    let existing: Option<crate::ids::EntryId> = optional_id("id", &input.id)?;
    let entry = match existing {
        None => {
            if same_day.is_some() {
                return Err(ScreenError::field(
                    "date",
                    format!("this account already has an entry on {date}: edit that one instead"),
                ));
            }
            let mut e = Entry::new(&account, date, parts);
            e.ownership = ownership;
            e
        }
        Some(id) => {
            let old = db.entry(id)?;
            if old.account_id != account.id {
                return Err(ScreenError::general(
                    "that entry belongs to another account",
                ));
            }
            if same_day.is_some_and(|other| other.id != old.id) {
                return Err(ScreenError::field(
                    "date",
                    format!(
                        "this account already has an entry on {date}: edit or delete that one first"
                    ),
                ));
            }
            Entry {
                date,
                ownership,
                parts,
                ..old
            }
        }
    };
    let entry = Entry {
        book_value,
        notes: optional_text(&input.notes),
        ..entry
    };
    let id = db.write(|w| w.save_entry(&entry))?;
    Ok(id.to_string())
}

/// Deletes entry `id` and its parts.
pub fn delete_entry(db: &mut Db, id: &str) -> ScreenResult<()> {
    let id = super::accounts::entry_id(id)?;
    db.write(|w| w.delete_entry(id))?;
    Ok(())
}

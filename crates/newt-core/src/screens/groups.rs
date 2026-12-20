//! Managing account groups (for example a property and its mortgage).

use serde::{Deserialize, Serialize};

use super::*;
use crate::db::Db;
use crate::ids::AccountGroupId;
use crate::model::AccountGroup;
use crate::store::Queries;

/// One group on the groups screen.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct GroupRow {
    pub id: String,
    pub name: String,
    pub notes: Option<String>,
    /// Accounts in the group, open or closed.
    pub account_count: u32,
}

/// The group form's fields, as typed.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct GroupInput {
    /// Empty for a new group.
    pub id: String,
    pub name: String,
    pub notes: String,
}

/// Every group, A to Z, with how many accounts are in it.
pub fn groups_list(db: &Db) -> ScreenResult<Vec<GroupRow>> {
    let accounts = db.accounts()?;
    let mut groups = db.groups()?;
    groups.sort_by_key(|g| g.name.to_lowercase());
    Ok(groups
        .into_iter()
        .map(|g| GroupRow {
            id: g.id.to_string(),
            account_count: accounts.iter().filter(|a| a.group_id == Some(g.id)).count() as u32,
            name: g.name,
            notes: g.notes,
        })
        .collect())
}

/// Adds or renames a group and returns its ID.
pub fn save_group(db: &mut Db, input: &GroupInput) -> ScreenResult<String> {
    let id: Option<AccountGroupId> = optional_id("id", &input.id)?;
    let name = input.name.trim().to_string();
    let duplicate = db
        .groups()?
        .into_iter()
        .any(|g| Some(g.id) != id && g.name.to_lowercase() == name.to_lowercase());
    if duplicate {
        return Err(ScreenError::field(
            "name",
            format!("there is already a group called \"{name}\""),
        ));
    }
    let group = AccountGroup {
        id: id.unwrap_or_default(),
        name,
        notes: optional_text(&input.notes),
    };
    db.write(|w| match id {
        Some(_) => w.update_group(&group),
        None => w.create_group(&group).map(|_| ()),
    })?;
    Ok(group.id.to_string())
}

/// Deletes a group. Refused while any account is still in it.
pub fn delete_group(db: &mut Db, id: &str) -> ScreenResult<()> {
    let id: AccountGroupId = parse_id("id", id)?;
    let users = db
        .accounts()?
        .iter()
        .filter(|a| a.group_id == Some(id))
        .count();
    if users > 0 {
        let accounts = if users == 1 {
            "account is"
        } else {
            "accounts are"
        };
        return Err(ScreenError::general(format!(
            "{users} {accounts} still in this group: move them out of it first"
        )));
    }
    db.write(|w| w.delete_group(id))?;
    Ok(())
}

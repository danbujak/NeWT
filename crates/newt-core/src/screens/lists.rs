//! Editing the account type and tax treatment lists (spec 013).

use serde::{Deserialize, Serialize};

use super::*;
use crate::db::Db;
use crate::error::{Error, Result};
use crate::ids::{AccountTypeId, TaxTreatmentId};
use crate::model::{AccountType, Category, PartKind, TaxClass, TaxTreatment};
use crate::store::Queries;

/// Both lists, with the choices their forms need.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct ListsScreen {
    pub types: Vec<TypeRow>,
    pub tax_treatments: Vec<TaxTreatmentRow>,
    pub categories: Vec<ListChoice>,
    pub part_kinds: Vec<ListChoice>,
    pub tax_classes: Vec<ListChoice>,
    /// Every live asset class, for the type's default class (spec 019).
    pub class_choices: Vec<ListChoice>,
}

/// One choice in a select: the stored text and what the user reads.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct ListChoice {
    pub value: String,
    pub label: String,
}

/// How many colours the UI has for account types.
pub const TYPE_COLOURS: usize = 12;

/// The colour of one account type, as a place in the UI's palette.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct TypeColour {
    pub name: String,
    /// From 0 to [`TYPE_COLOURS`] - 1.
    pub colour: u8,
}

/// The colour of every live account type (spec 013). It follows the order the
/// types were created in, so renaming, moving or deleting a type leaves every
/// other colour, and its own, as it was.
pub fn type_colours(db: &Db) -> ScreenResult<Vec<TypeColour>> {
    Ok((0..)
        .zip(db.account_type_names_by_creation()?)
        .filter_map(|(place, name): (usize, _)| {
            name.map(|name| TypeColour {
                name,
                colour: (place % TYPE_COLOURS) as u8,
            })
        })
        .collect())
}

/// One account type on the Lists screen.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct TypeRow {
    pub id: String,
    pub name: String,
    pub category: String,
    pub default_part_kind: String,
    /// Empty when the type has no default class.
    pub default_class_id: String,
    pub default_class_label: String,
    /// Live accounts (open or closed) with this type.
    pub account_count: u32,
    pub first: bool,
    pub last: bool,
}

/// One tax treatment on the Lists screen.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct TaxTreatmentRow {
    pub id: String,
    pub name: String,
    pub tax_class: String,
    pub account_count: u32,
    pub first: bool,
    pub last: bool,
}

/// The type form's fields, as typed.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct TypeInput {
    /// Empty for a new type.
    pub id: String,
    pub name: String,
    pub category: String,
    pub default_part_kind: String,
    /// Empty for none.
    pub default_class_id: String,
}

/// The tax treatment form's fields, as typed.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct TaxTreatmentInput {
    /// Empty for a new tax treatment.
    pub id: String,
    pub name: String,
    pub tax_class: String,
}

fn label(value: &str) -> String {
    match value {
        "asset" => "Asset",
        "liability" => "Liability",
        "cash" => "Cash",
        "invested" => "Invested",
        "other" => "Other",
        "tax_free" => "Tax free",
        "tax_deferred" => "Tax deferred",
        "taxable" => "Taxable",
        other => other,
    }
    .to_string()
}

fn choice(value: &str) -> ListChoice {
    ListChoice {
        value: value.to_string(),
        label: label(value),
    }
}

/// Both lists in order, with how many accounts use each item.
pub fn lists_screen(db: &Db) -> ScreenResult<ListsScreen> {
    let accounts = db.accounts()?;
    let types = db.account_types()?;
    let treatments = db.tax_treatments()?;
    let (n_types, n_treatments) = (types.len(), treatments.len());
    let classes = db.asset_classes()?;
    Ok(ListsScreen {
        types: types
            .into_iter()
            .enumerate()
            .map(|(i, t)| TypeRow {
                id: t.id.to_string(),
                account_count: accounts.iter().filter(|a| a.type_id == t.id).count() as u32,
                name: t.name,
                category: t.category.as_str().into(),
                default_part_kind: t.default_part_kind.as_str().into(),
                default_class_id: t
                    .default_asset_class_id
                    .map(|c| c.to_string())
                    .unwrap_or_default(),
                default_class_label: t
                    .default_asset_class_id
                    .map(|c| class_label(&classes, c))
                    .unwrap_or_default(),
                first: i == 0,
                last: i + 1 == n_types,
            })
            .collect(),
        tax_treatments: treatments
            .into_iter()
            .enumerate()
            .map(|(i, t)| TaxTreatmentRow {
                id: t.id.to_string(),
                account_count: accounts
                    .iter()
                    .filter(|a| a.tax_treatment_id == Some(t.id))
                    .count() as u32,
                name: t.name,
                tax_class: t.tax_class.as_str().into(),
                first: i == 0,
                last: i + 1 == n_treatments,
            })
            .collect(),
        categories: Category::ALL.iter().map(|c| choice(c.as_str())).collect(),
        part_kinds: PartKind::ALL.iter().map(|c| choice(c.as_str())).collect(),
        tax_classes: TaxClass::ALL.iter().map(|c| choice(c.as_str())).collect(),
        class_choices: class_choices(&classes),
    })
}

fn clean_name(text: &str) -> ScreenResult<String> {
    let name = text.trim();
    if name.is_empty() {
        return Err(ScreenError::field("name", "Enter a name."));
    }
    Ok(name.to_string())
}

fn parse_choice<T>(field: &str, text: &str, parse: fn(&str) -> Result<T>) -> ScreenResult<T> {
    parse(text.trim()).map_err(|_| ScreenError::field(field, "Pick one of the choices."))
}

fn duplicate_error(name: &str, what: &str) -> ScreenError {
    ScreenError::field(
        "name",
        format!("there is already a {what} called \"{name}\""),
    )
}

fn count_phrase(n: usize) -> String {
    if n == 1 {
        "1 account uses".to_string()
    } else {
        format!("{n} accounts use")
    }
}

fn position(found: Option<usize>) -> ScreenResult<usize> {
    found.ok_or_else(|| ScreenError::general("That item no longer exists."))
}

/// Which position an item at `index` swaps with, or why it can't move.
fn swap_target(len: usize, index: usize, direction: &str) -> ScreenResult<usize> {
    match direction {
        "up" if index == 0 => Err(ScreenError::general("This is already first.")),
        "up" => Ok(index - 1),
        "down" if index + 1 >= len => Err(ScreenError::general("This is already last.")),
        "down" => Ok(index + 1),
        _ => Err(ScreenError::general("Move up or down.")),
    }
}

/// The core's refusal of a missing default class, shown beside that field.
fn default_class_error(error: Error) -> ScreenError {
    match ScreenError::from(error) {
        ScreenError {
            field: Some(f),
            message,
        } if f == "default_asset_class_id" => ScreenError::field("default_class_id", message),
        other => other,
    }
}

/// Adds or edits an account type and returns its ID.
pub fn save_account_type(db: &mut Db, input: &TypeInput) -> ScreenResult<String> {
    let id: Option<AccountTypeId> = optional_id("id", &input.id)?;
    let name = clean_name(&input.name)?;
    let category = parse_choice("category", &input.category, Category::parse)?;
    let kind = parse_choice(
        "default_part_kind",
        &input.default_part_kind,
        PartKind::parse,
    )?;
    let default_class: Option<crate::ids::AssetClassId> =
        optional_id("default_class_id", &input.default_class_id)?;
    let existing = db.account_types()?;
    if existing
        .iter()
        .any(|t| Some(t.id) != id && t.name.to_lowercase() == name.to_lowercase())
    {
        return Err(duplicate_error(&name, "type"));
    }
    match id {
        Some(id) => {
            let old = db.account_type(id)?;
            if category != old.category {
                let users = db.accounts()?.iter().filter(|a| a.type_id == id).count();
                if users > 0 {
                    return Err(ScreenError::field(
                        "category",
                        format!(
                            "{} this type. Changing it between asset and liability would change the sign of their balances in net worth: move them to another type first.",
                            count_phrase(users)
                        ),
                    ));
                }
            }
            let t = AccountType {
                id,
                name,
                category,
                default_part_kind: kind,
                sort_order: old.sort_order,
                default_asset_class_id: default_class,
            };
            db.write(|w| w.update_account_type(&t))
                .map_err(default_class_error)?;
            Ok(id.to_string())
        }
        None => {
            let t = AccountType {
                id: AccountTypeId::default(),
                name,
                category,
                default_part_kind: kind,
                sort_order: existing.iter().map(|t| t.sort_order).max().unwrap_or(0) + 1,
                default_asset_class_id: default_class,
            };
            db.write(|w| w.create_account_type(&t))
                .map_err(default_class_error)?;
            Ok(t.id.to_string())
        }
    }
}

/// Adds or edits a tax treatment and returns its ID.
pub fn save_tax_treatment(db: &mut Db, input: &TaxTreatmentInput) -> ScreenResult<String> {
    let id: Option<TaxTreatmentId> = optional_id("id", &input.id)?;
    let name = clean_name(&input.name)?;
    let tax_class = parse_choice("tax_class", &input.tax_class, TaxClass::parse)?;
    let existing = db.tax_treatments()?;
    if existing
        .iter()
        .any(|t| Some(t.id) != id && t.name.to_lowercase() == name.to_lowercase())
    {
        return Err(duplicate_error(&name, "tax treatment"));
    }
    match id {
        Some(id) => {
            let old = db.tax_treatment(id)?;
            let t = TaxTreatment {
                id,
                name,
                tax_class,
                sort_order: old.sort_order,
            };
            db.write(|w| w.update_tax_treatment(&t))?;
            Ok(id.to_string())
        }
        None => {
            let t = TaxTreatment {
                id: TaxTreatmentId::default(),
                name,
                tax_class,
                sort_order: existing.iter().map(|t| t.sort_order).max().unwrap_or(0) + 1,
            };
            db.write(|w| w.create_tax_treatment(&t))?;
            Ok(t.id.to_string())
        }
    }
}

/// Deletes an account type no account uses. The last type stays.
pub fn delete_account_type(db: &mut Db, id: &str) -> ScreenResult<()> {
    let id: AccountTypeId = parse_id("id", id)?;
    db.account_type(id)?;
    let users = db.accounts()?.iter().filter(|a| a.type_id == id).count();
    if users > 0 {
        return Err(ScreenError::general(format!(
            "{} this type (closed accounts count too): change their type first.",
            count_phrase(users)
        )));
    }
    if db.account_types()?.len() == 1 {
        return Err(ScreenError::general(
            "Keep at least one account type: every account needs one.",
        ));
    }
    db.write(|w| w.delete_account_type(id))?;
    Ok(())
}

/// Deletes a tax treatment no account uses.
pub fn delete_tax_treatment(db: &mut Db, id: &str) -> ScreenResult<()> {
    let id: TaxTreatmentId = parse_id("id", id)?;
    db.tax_treatment(id)?;
    let users = db
        .accounts()?
        .iter()
        .filter(|a| a.tax_treatment_id == Some(id))
        .count();
    if users > 0 {
        return Err(ScreenError::general(format!(
            "{} this tax treatment (closed accounts count too): change their tax treatment first.",
            count_phrase(users)
        )));
    }
    db.write(|w| w.delete_tax_treatment(id))?;
    Ok(())
}

/// Moves a type one place `up` or `down`, renumbering the list `1..n`.
pub fn move_account_type(db: &mut Db, id: &str, direction: &str) -> ScreenResult<()> {
    let id: AccountTypeId = parse_id("id", id)?;
    let mut list = db.account_types()?;
    let i = position(list.iter().position(|t| t.id == id))?;
    let j = swap_target(list.len(), i, direction)?;
    list.swap(i, j);
    db.write(|w| {
        for (n, t) in (1..).zip(list.iter()) {
            if t.sort_order != n {
                w.update_account_type(&AccountType {
                    sort_order: n,
                    ..t.clone()
                })?;
            }
        }
        Ok(())
    })?;
    Ok(())
}

/// Moves a tax treatment one place `up` or `down`, renumbering the list `1..n`.
pub fn move_tax_treatment(db: &mut Db, id: &str, direction: &str) -> ScreenResult<()> {
    let id: TaxTreatmentId = parse_id("id", id)?;
    let mut list = db.tax_treatments()?;
    let i = position(list.iter().position(|t| t.id == id))?;
    let j = swap_target(list.len(), i, direction)?;
    list.swap(i, j);
    db.write(|w| {
        for (n, t) in (1..).zip(list.iter()) {
            if t.sort_order != n {
                w.update_tax_treatment(&TaxTreatment {
                    sort_order: n,
                    ..t.clone()
                })?;
            }
        }
        Ok(())
    })?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn swap_target_rules() {
        assert_eq!(swap_target(3, 1, "up").unwrap(), 0);
        assert_eq!(swap_target(3, 1, "down").unwrap(), 2);
        assert!(swap_target(3, 0, "up").is_err());
        assert!(swap_target(3, 2, "down").is_err());
        assert!(swap_target(3, 1, "left").is_err());
    }
}

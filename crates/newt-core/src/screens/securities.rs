//! The Securities and asset classes screen (spec 019): reading both lists and
//! the forms that add, edit, move and delete their rows.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};

use super::*;
use crate::db::Db;
use crate::error::Result;
use crate::goals::goal_sets;
use crate::ids::{AssetClassId, SecurityId};
use crate::model::{AssetClass, Security, SecurityKind};
use crate::past_mix::past_mix;
use crate::store::Queries;

/// Everything the screen shows, with the choices its forms need.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct SecuritiesScreen {
    /// Live classes as a tree: each top-level class, then its children.
    pub classes: Vec<ClassRow>,
    pub securities: Vec<SecurityRow>,
    /// The security kinds, in the order the form offers them.
    pub kinds: Vec<ListChoice>,
    /// Every live class, labelled "Equities / US equity".
    pub class_choices: Vec<ListChoice>,
    /// The top-level classes, for the **Under** choice.
    pub parent_choices: Vec<ListChoice>,
    /// The class a Cash or Cash-like security starts on: the top-level class
    /// named Cash, or empty when there is none.
    pub cash_class_id: String,
}

/// One asset class on the screen.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct ClassRow {
    pub id: String,
    pub name: String,
    /// Empty for a top-level class.
    pub parent_id: String,
    /// 0 for a top-level class, 1 for a child.
    pub depth: u32,
    /// "2 securities, 1 account", or "Nothing".
    pub used_by: String,
    /// First and last among siblings, for the Up and Down buttons.
    pub first: bool,
    pub last: bool,
    pub has_children: bool,
}

/// One security on the screen.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct SecurityRow {
    pub id: String,
    pub symbol: String,
    pub exchange: String,
    pub name: String,
    pub kind: String,
    pub kind_label: String,
    pub currency: String,
    pub class_id: String,
    pub class_label: String,
    pub notes: String,
    /// Live holdings of live entries that use it.
    pub holding_count: u32,
    /// True while a live holding uses it: kind and currency can't change.
    pub locked: bool,
    /// "Used by 4 holdings; kind and currency can't change." when locked,
    /// otherwise empty.
    pub locked_note: String,
}

/// The class form's fields, as typed.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct ClassInput {
    /// Empty for a new class.
    pub id: String,
    pub name: String,
    /// Empty for a top-level class.
    pub parent_id: String,
}

/// The security form's fields, as typed.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct SecurityInput {
    /// Empty for a new security.
    pub id: String,
    pub kind: String,
    pub symbol: String,
    pub exchange: String,
    pub name: String,
    pub currency: String,
    pub class_id: String,
    pub notes: String,
}

pub(super) fn security_kind_label(kind: SecurityKind) -> &'static str {
    match kind {
        SecurityKind::Invested => "Investment",
        SecurityKind::CashLike => "Cash-like (counts as cash)",
        SecurityKind::Currency => "Cash",
        // Only general securities are of this kind, and they are never listed.
        SecurityKind::Other => "Other",
    }
}

fn plural(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

/// Live classes as a tree: top-level classes in order, each followed by its
/// children in order.
fn class_tree(classes: &[AssetClass]) -> Vec<(&AssetClass, u32)> {
    let mut out = Vec::new();
    for top in classes.iter().filter(|c| c.parent_id.is_none()) {
        out.push((top, 0));
        for child in classes.iter().filter(|c| c.parent_id == Some(top.id)) {
            out.push((child, 1));
        }
    }
    out
}

/// How many things use each class, by what they are.
struct ClassUse {
    securities: usize,
    accounts: usize,
    types: usize,
    in_targets: bool,
    in_milestones: bool,
    in_past_mix: bool,
    children: usize,
}

fn class_use(db: &Db, classes: &[AssetClass], id: AssetClassId) -> Result<ClassUse> {
    Ok(ClassUse {
        securities: db
            .securities()?
            .iter()
            .filter(|s| s.asset_class_id == id)
            .count(),
        accounts: db
            .accounts()?
            .iter()
            .filter(|a| a.asset_class_id == Some(id))
            .count(),
        types: db
            .account_types()?
            .iter()
            .filter(|t| t.default_asset_class_id == Some(id))
            .count(),
        in_targets: db
            .target_sets()?
            .iter()
            .any(|t| t.lines.iter().any(|l| l.asset_class_id == id)),
        in_milestones: goal_sets(db)?.iter().any(|g| g.classes.contains_key(&id)),
        in_past_mix: past_mix(db)?
            .iter()
            .any(|p| p.shares.iter().any(|(class, _)| *class == id)),
        children: classes.iter().filter(|c| c.parent_id == Some(id)).count(),
    })
}

impl ClassUse {
    fn text(&self) -> String {
        let mut parts = Vec::new();
        if self.securities > 0 {
            parts.push(plural(self.securities, "security", "securities"));
        }
        if self.accounts > 0 {
            parts.push(plural(self.accounts, "account", "accounts"));
        }
        if self.types > 0 {
            parts.push(plural(self.types, "account type", "account types"));
        }
        if self.in_targets {
            parts.push("in your targets".to_string());
        }
        if self.in_milestones {
            parts.push("in your milestones".to_string());
        }
        if self.in_past_mix {
            parts.push("in the past mix".to_string());
        }
        if parts.is_empty() {
            "Nothing".to_string()
        } else {
            parts.join(", ")
        }
    }

    /// Why the class can't be deleted, or `None` when nothing uses it.
    fn refusal(&self, name: &str) -> Option<String> {
        let mut reasons = Vec::new();
        if self.children > 0 {
            reasons.push(format!(
                "{} below it: delete or move them first",
                plural(self.children, "class is", "classes are")
            ));
        }
        let total = self.securities + self.accounts + self.types;
        if total > 0 {
            let mut users = Vec::new();
            if self.securities > 0 {
                users.push(plural(self.securities, "security", "securities"));
            }
            if self.accounts > 0 {
                users.push(plural(self.accounts, "account", "accounts"));
            }
            if self.types > 0 {
                users.push(plural(self.types, "account type", "account types"));
            }
            let (verb, it) = if total == 1 {
                ("uses", "it")
            } else {
                ("use", "them")
            };
            reasons.push(format!(
                "{} {verb} this class: move {it} to another class first",
                users.join(", ")
            ));
        }
        if self.in_targets {
            reasons.push("a target set has a line for it".to_string());
        }
        if self.in_milestones {
            reasons.push("a net worth milestone has figures for it".to_string());
        }
        if self.in_past_mix {
            reasons.push("the past mix names it".to_string());
        }
        if reasons.is_empty() {
            None
        } else {
            Some(format!("Can't delete {name}: {}.", reasons.join("; ")))
        }
    }
}

/// How many live holdings of live entries use each security.
fn holding_counts(db: &Db) -> Result<HashMap<SecurityId, usize>> {
    let mut counts = HashMap::new();
    for entry in db.entries()? {
        for h in &entry.holdings {
            *counts.entry(h.security_id).or_insert(0) += 1;
        }
    }
    Ok(counts)
}

/// The screen: classes as a tree, securities by class, and the form choices.
pub fn securities_screen(db: &Db) -> ScreenResult<SecuritiesScreen> {
    let classes = db.asset_classes()?;
    let tree = class_tree(&classes);
    let class_rows = tree
        .iter()
        .map(|(c, depth)| {
            let siblings: Vec<&AssetClass> = classes
                .iter()
                .filter(|o| o.parent_id == c.parent_id)
                .collect();
            Ok(ClassRow {
                id: c.id.to_string(),
                name: c.name.clone(),
                parent_id: c.parent_id.map(|p| p.to_string()).unwrap_or_default(),
                depth: *depth,
                used_by: class_use(db, &classes, c.id)?.text(),
                first: siblings.first().is_some_and(|s| s.id == c.id),
                last: siblings.last().is_some_and(|s| s.id == c.id),
                has_children: classes.iter().any(|o| o.parent_id == Some(c.id)),
            })
        })
        .collect::<Result<Vec<_>>>()?;

    let counts = holding_counts(db)?;
    let order: HashMap<AssetClassId, usize> = tree
        .iter()
        .enumerate()
        .map(|(i, (c, _))| (c.id, i))
        .collect();
    let mut securities = db.securities()?;
    securities.sort_by_cached_key(|s| {
        (
            order.get(&s.asset_class_id).copied().unwrap_or(usize::MAX),
            s.symbol.clone().unwrap_or_default().to_lowercase(),
            s.name.to_lowercase(),
        )
    });
    let security_rows = securities
        .into_iter()
        .map(|s| {
            let n = counts.get(&s.id).copied().unwrap_or(0);
            SecurityRow {
                id: s.id.to_string(),
                symbol: s.symbol.unwrap_or_default(),
                exchange: s.exchange.unwrap_or_default(),
                kind: s.kind.as_str().into(),
                kind_label: security_kind_label(s.kind).into(),
                currency: s.currency.to_string(),
                class_label: class_label(&classes, s.asset_class_id),
                class_id: s.asset_class_id.to_string(),
                notes: s.notes.unwrap_or_default(),
                holding_count: n as u32,
                locked: n > 0,
                locked_note: if n > 0 {
                    format!(
                        "Used by {}; kind and currency can't change.",
                        plural(n, "holding", "holdings")
                    )
                } else {
                    String::new()
                },
                name: s.name,
            }
        })
        .collect();

    Ok(SecuritiesScreen {
        classes: class_rows,
        securities: security_rows,
        kinds: [
            SecurityKind::Invested,
            SecurityKind::CashLike,
            SecurityKind::Currency,
        ]
        .iter()
        .map(|k| ListChoice {
            value: k.as_str().into(),
            label: security_kind_label(*k).into(),
        })
        .collect(),
        class_choices: class_choices(&classes),
        cash_class_id: classes
            .iter()
            .find(|c| c.parent_id.is_none() && c.name.eq_ignore_ascii_case("cash"))
            .map(|c| c.id.to_string())
            .unwrap_or_default(),
        parent_choices: classes
            .iter()
            .filter(|c| c.parent_id.is_none())
            .map(|c| ListChoice {
                value: c.id.to_string(),
                label: c.name.clone(),
            })
            .collect(),
    })
}

/// A core refusal as a screen error, with the core's field names changed to
/// the form's (`asset_class_id` is `class`, `parent_id` is `parent`).
fn form_error(error: crate::error::Error) -> ScreenError {
    let mut e = ScreenError::from(error);
    e.field = match e.field.as_deref() {
        Some("asset_class_id") => Some("class".to_string()),
        Some("parent_id") => Some("parent".to_string()),
        Some("id") => None,
        _ => e.field,
    };
    e
}

fn clean_name(text: &str) -> ScreenResult<String> {
    let name = text.trim();
    if name.is_empty() {
        return Err(ScreenError::field("name", "Enter a name."));
    }
    Ok(name.to_string())
}

fn siblings(classes: &[AssetClass], parent: Option<AssetClassId>) -> Vec<AssetClass> {
    classes
        .iter()
        .filter(|c| c.parent_id == parent)
        .cloned()
        .collect()
}

/// Adds or edits an asset class and returns its ID. A new class, or one moved
/// to another parent, goes last among its new siblings.
pub fn save_asset_class(db: &mut Db, input: &ClassInput) -> ScreenResult<String> {
    let id: Option<AssetClassId> = optional_id("id", &input.id)?;
    let name = clean_name(&input.name)?;
    let parent: Option<AssetClassId> = optional_id("parent", &input.parent_id)?;
    let classes = db.asset_classes()?;
    let last = |parent| {
        siblings(&classes, parent)
            .iter()
            .map(|c| c.sort_order)
            .max()
            .unwrap_or(0)
            + 1
    };
    match id {
        Some(id) => {
            let old = db.asset_class(id)?;
            let sort_order = if old.parent_id == parent {
                old.sort_order
            } else {
                last(parent)
            };
            let c = AssetClass {
                id,
                name,
                parent_id: parent,
                sort_order,
            };
            db.write(|w| w.update_asset_class(&c)).map_err(form_error)?;
            Ok(id.to_string())
        }
        None => {
            let c = AssetClass::new(name, parent, last(parent));
            db.write(|w| w.create_asset_class(&c)).map_err(form_error)?;
            Ok(c.id.to_string())
        }
    }
}

/// Deletes a class nothing uses and that has no classes below it.
pub fn delete_asset_class(db: &mut Db, id: &str) -> ScreenResult<()> {
    let id: AssetClassId = parse_id("id", id)?;
    let class = db.asset_class(id)?;
    let classes = db.asset_classes()?;
    if let Some(message) = class_use(db, &classes, id)?.refusal(&class.name) {
        return Err(ScreenError::general(message));
    }
    db.write(|w| w.delete_asset_class(id)).map_err(form_error)?;
    Ok(())
}

/// Moves a class one place `up` or `down` among its siblings, renumbering them
/// `1..n` and writing only the rows whose order changed.
pub fn move_asset_class(db: &mut Db, id: &str, direction: &str) -> ScreenResult<()> {
    let id: AssetClassId = parse_id("id", id)?;
    let class = db.asset_class(id)?;
    let mut list = siblings(&db.asset_classes()?, class.parent_id);
    let i = list
        .iter()
        .position(|c| c.id == id)
        .ok_or_else(|| ScreenError::general("That class no longer exists."))?;
    let j = match direction {
        "up" if i == 0 => return Err(ScreenError::general("This is already first.")),
        "up" => i - 1,
        "down" if i + 1 >= list.len() => {
            return Err(ScreenError::general("This is already last."));
        }
        "down" => i + 1,
        _ => return Err(ScreenError::general("Move up or down.")),
    };
    list.swap(i, j);
    db.write(|w| {
        for (n, c) in (1..).zip(list.iter()) {
            if c.sort_order != n {
                w.update_asset_class(&AssetClass {
                    sort_order: n,
                    ..c.clone()
                })?;
            }
        }
        Ok(())
    })
    .map_err(form_error)?;
    Ok(())
}

/// Adds or edits a security and returns its ID. Cash fills in its name
/// ("CAD cash") when left empty and has no symbol or exchange.
pub fn save_security(db: &mut Db, input: &SecurityInput) -> ScreenResult<String> {
    let id: Option<SecurityId> = optional_id("id", &input.id)?;
    let kind = SecurityKind::parse(input.kind.trim())
        .map_err(|_| ScreenError::field("kind", "Pick one of the choices."))?;
    let currency = parse_currency("currency", &input.currency)?;
    if input.class_id.trim().is_empty() {
        return Err(ScreenError::field("class", "Pick a class."));
    }
    let class_id: AssetClassId = parse_id("class", &input.class_id)?;
    let (symbol, exchange) = if kind == SecurityKind::Currency {
        (None, None)
    } else {
        (optional_text(&input.symbol), optional_text(&input.exchange))
    };
    let name = match optional_text(&input.name) {
        Some(name) => name,
        None if kind == SecurityKind::Currency => format!("{currency} cash"),
        None => return Err(ScreenError::field("name", "Enter a name.")),
    };
    let mut s = Security {
        id: id.unwrap_or_default(),
        kind,
        symbol,
        exchange,
        name,
        currency,
        asset_class_id: class_id,
        notes: optional_text(&input.notes),
    };
    match id {
        Some(id) => {
            let old = db.security(id)?;
            if kind != old.kind || currency != old.currency {
                let n = holding_counts(db)?.get(&id).copied().unwrap_or(0);
                if n > 0 {
                    return Err(ScreenError::field(
                        "kind",
                        format!(
                            "Used by {}; kind and currency can't change.",
                            plural(n, "holding", "holdings")
                        ),
                    ));
                }
            }
            db.write(|w| w.update_security(&s)).map_err(form_error)?;
            Ok(id.to_string())
        }
        None => {
            s.id = SecurityId::new();
            db.write(|w| w.create_security(&s)).map_err(form_error)?;
            Ok(s.id.to_string())
        }
    }
}

/// Deletes a security no live holding uses.
pub fn delete_security(db: &mut Db, id: &str) -> ScreenResult<()> {
    let id: SecurityId = parse_id("id", id)?;
    db.security(id)?;
    let n = holding_counts(db)?.get(&id).copied().unwrap_or(0);
    if n > 0 {
        return Err(ScreenError::general(format!(
            "Used by {}: remove it from those entries first.",
            plural(n, "holding", "holdings")
        )));
    }
    db.write(|w| w.delete_security(id)).map_err(form_error)?;
    Ok(())
}

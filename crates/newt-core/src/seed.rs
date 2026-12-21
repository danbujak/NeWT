//! The starting account types and tax treatments a new database is filled
//! with (spec 001, open question 7). Both lists can be edited afterwards.

use std::collections::HashMap;

use crate::db::Writer;
use crate::error::Result;
use crate::ids::{AccountTypeId, AssetClassId, TaxTreatmentId};
use crate::model::{AccountType, AssetClass, Category, PartKind, TaxClass, TaxTreatment};
use crate::store::Queries;

/// Name, category and default part kind of each starting account type.
pub const STARTING_ACCOUNT_TYPES: &[(&str, Category, PartKind)] = &[
    ("Cash", Category::Asset, PartKind::Cash),
    ("Investment", Category::Asset, PartKind::Invested),
    ("Property", Category::Asset, PartKind::Other),
    ("Vehicle", Category::Asset, PartKind::Other),
    ("Other asset", Category::Asset, PartKind::Other),
    ("Mortgage", Category::Liability, PartKind::Other),
    ("Loan", Category::Liability, PartKind::Other),
    ("Line of credit", Category::Liability, PartKind::Other),
    ("Credit card", Category::Liability, PartKind::Other),
];

/// The starting asset classes (spec 017): each top-level class with the
/// classes below it, in order.
pub const STARTING_ASSET_CLASSES: &[(&str, &[&str])] = &[
    (
        "Equities",
        &["Canadian equity", "US equity", "International equity"],
    ),
    ("Fixed income", &[]),
    ("Real estate", &[]),
    ("Cash", &[]),
    ("Other", &[]),
];

/// The class each starting account type is in by default (spec 017). Types
/// not listed (Investment) are split by their holdings.
pub const STARTING_TYPE_CLASSES: &[(&str, &str)] = &[
    ("Cash", "Cash"),
    ("Property", "Real estate"),
    ("Mortgage", "Real estate"),
    ("Vehicle", "Other"),
    ("Loan", "Other"),
    ("Other asset", "Other"),
    ("Credit card", "Cash"),
    ("Line of credit", "Cash"),
];

/// Name and tax class of each starting tax treatment.
pub const STARTING_TAX_TREATMENTS: &[(&str, TaxClass)] = &[
    ("TFSA", TaxClass::TaxFree),
    ("RRSP", TaxClass::TaxDeferred),
    ("Unregistered", TaxClass::Taxable),
    ("401k", TaxClass::TaxDeferred),
    ("IRA", TaxClass::TaxDeferred),
];

/// Writes the starting lists through the normal write path, so they are in
/// the change log like any other row.
pub(crate) fn seed_lists(w: &mut Writer<'_>) -> Result<()> {
    let classes = seed_classes(w)?;
    for (order, (name, category, kind)) in (1..).zip(STARTING_ACCOUNT_TYPES) {
        w.create_account_type(&AccountType {
            id: AccountTypeId::new(),
            name: (*name).to_string(),
            category: *category,
            default_part_kind: *kind,
            sort_order: order,
            default_asset_class_id: type_class(name, &classes),
        })?;
    }
    for (order, (name, tax_class)) in (1..).zip(STARTING_TAX_TREATMENTS) {
        w.create_tax_treatment(&TaxTreatment {
            id: TaxTreatmentId::new(),
            name: (*name).to_string(),
            tax_class: *tax_class,
            sort_order: order,
        })?;
    }
    Ok(())
}

fn type_class(type_name: &str, classes: &HashMap<String, AssetClassId>) -> Option<AssetClassId> {
    STARTING_TYPE_CLASSES
        .iter()
        .find(|(t, _)| t.eq_ignore_ascii_case(type_name))
        .and_then(|(_, class)| classes.get(&class.to_lowercase()).copied())
}

/// Writes the starting asset classes and returns their IDs by lowercase name.
fn seed_classes(w: &mut Writer<'_>) -> Result<HashMap<String, AssetClassId>> {
    let mut ids = HashMap::new();
    for (order, (top, children)) in (1..).zip(STARTING_ASSET_CLASSES) {
        let parent = AssetClass::new(*top, None, order);
        w.create_asset_class(&parent)?;
        ids.insert(top.to_lowercase(), parent.id);
        for (child_order, child) in (1..).zip(*children) {
            let class = AssetClass::new(*child, Some(parent.id), child_order);
            w.create_asset_class(&class)?;
            ids.insert(child.to_lowercase(), class.id);
        }
    }
    Ok(ids)
}

/// Brings a database made before phase 2 up to date (spec 018): the starting
/// classes, the default class of the starting types (matched by name, ignoring
/// case, where none is set), and a cash security for each currency in use.
pub(crate) fn seed_holdings(w: &mut Writer<'_>) -> Result<()> {
    let classes = seed_classes(w)?;
    for t in w.account_types()? {
        if t.default_asset_class_id.is_none()
            && let Some(class) = type_class(&t.name, &classes)
        {
            w.update_account_type(&AccountType {
                default_asset_class_id: Some(class),
                ..t
            })?;
        }
    }
    let currencies: Vec<String> = {
        let mut stmt = w.conn().prepare(
            "SELECT DISTINCT p.currency FROM entry_parts p
             JOIN entries e ON e.id = p.entry_id
             WHERE p.deleted_at IS NULL AND e.deleted_at IS NULL ORDER BY p.currency",
        )?;
        stmt.query_map([], |row| row.get::<_, String>(0))?
            .collect::<rusqlite::Result<_>>()?
    };
    for code in currencies {
        w.ensure_currency_security(crate::money::Currency::new(&code)?)?;
    }
    Ok(())
}

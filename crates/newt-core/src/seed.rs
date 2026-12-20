//! The starting account types and tax treatments a new database is filled
//! with (spec 001, open question 7). Both lists can be edited afterwards.

use crate::db::Writer;
use crate::error::Result;
use crate::ids::{AccountTypeId, TaxTreatmentId};
use crate::model::{AccountType, Category, PartKind, TaxClass, TaxTreatment};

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
    for (order, (name, category, kind)) in (1..).zip(STARTING_ACCOUNT_TYPES) {
        w.create_account_type(&AccountType {
            id: AccountTypeId::new(),
            name: (*name).to_string(),
            category: *category,
            default_part_kind: *kind,
            sort_order: order,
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

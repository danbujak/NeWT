//! Helpers for the holdings, allocation and merge tests. All data is made up.
#![allow(dead_code)]

use newt_core::model::*;
use newt_core::{Currency, Db, Error, Queries, Writer};
use rust_decimal::Decimal;

pub fn class(q: &impl Queries, name: &str) -> AssetClass {
    q.asset_classes()
        .unwrap()
        .into_iter()
        .find(|c| c.name == name)
        .unwrap_or_else(|| panic!("no class {name}"))
}

pub fn cash_sec(q: &impl Queries, currency: Currency) -> Security {
    q.currency_security(currency)
        .unwrap()
        .unwrap_or_else(|| panic!("no {currency} cash security"))
}

/// Makes a security in a class named `class_name` and returns it.
pub fn make_security(
    db: &mut Db,
    kind: SecurityKind,
    symbol: &str,
    currency: Currency,
    class_name: &str,
) -> Security {
    let c = class(db, class_name);
    let s = Security::new(
        kind,
        Some(symbol),
        format!("Example {symbol}"),
        currency,
        c.id,
    );
    db.write(|w| w.create_security(&s)).unwrap();
    s
}

/// A cash security in `currency`, made by saving a first holding if needed.
pub fn ensure_cash(db: &mut Db, currency: Currency) -> Security {
    if db.currency_security(currency).unwrap().is_none() {
        let c = class(db, "Cash");
        let s = Security::new(
            SecurityKind::Currency,
            None,
            format!("{currency} cash"),
            currency,
            c.id,
        );
        db.write(|w| w.create_security(&s)).unwrap();
    }
    cash_sec(db, currency)
}

pub fn holding(security: &Security, value: Decimal) -> Holding {
    Holding::new(security.id, value)
}

pub fn changes_len(db: &Db) -> usize {
    db.changes().unwrap().len()
}

/// The write must fail with a validation error on `field` and save nothing.
pub fn rejected<T: std::fmt::Debug>(
    db: &mut Db,
    field: &str,
    write: impl FnOnce(&mut Writer<'_>) -> newt_core::Result<T>,
) -> String {
    let before = changes_len(db);
    let message = match db.write(write) {
        Err(Error::Invalid { field: f, message }) => {
            assert_eq!(f, field, "rejected on the wrong field: {message}");
            message
        }
        other => panic!("expected a validation error on {field}, got {other:?}"),
    };
    assert_eq!(changes_len(db), before, "a rejected write saved something");
    message
}

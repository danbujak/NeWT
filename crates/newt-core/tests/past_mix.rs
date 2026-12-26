//! Storing the past asset mix and bringing it in from a file (spec 040). All
//! data is made up.

mod support;

use newt_core::past_mix::{PastMixPeriod, past_mix};
use newt_core::past_mix_import::plan_past_mix;
use newt_core::screens::{delete_asset_class, securities_screen};
use newt_core::{Db, Error, Queries};
use rust_decimal::dec;
use support::fixture::{d, fixture};
use support::holdings::{changes_len, class, rejected};

const FILE: &str = r#"
[[period]]
from = "2020-07-01"
to = "2020-12-31"

[period.shares]
"US equity" = "33.3"
"Cash" = "66.5"

[[period]]
from = "2020-01-01"
to = "2020-06-30"

[period.shares]
"us EQUITY" = "30"
"International equity" = "20"
"Fixed income" = "15"
"Real estate" = "20"
"Cash" = "15"
"#;

/// Plans `text` and saves it.
fn import(db: &mut Db, text: &str) {
    let plan = plan_past_mix(db, text).unwrap();
    db.write(|w| w.replace_past_mix(&plan.periods)).unwrap();
}

#[test]
fn a_file_is_read_stored_replaced_and_cleared() {
    let mut db = fixture().db;
    let before = changes_len(&db);
    let plan = plan_past_mix(&db, FILE).unwrap();
    // Planning writes nothing.
    assert_eq!(changes_len(&db), before);
    assert_eq!((plan.stored, plan.unchanged), (0, false));

    import(&mut db, FILE);
    let stored = past_mix(&db).unwrap();
    assert_eq!(stored, plan.periods);
    assert_eq!(stored[0].from, d("2020-01-01"));
    let us = class(&db, "US equity").id;
    assert!(stored[0].shares.contains(&(us, dec!(0.3))));
    assert_eq!(changes_len(&db), before + 7);

    // The same file again changes nothing.
    assert!(plan_past_mix(&db, FILE).unwrap().unchanged);
    import(&mut db, FILE);
    assert_eq!(changes_len(&db), before + 7);

    // One share changes, one class and one range go.
    let less = r#"
[[period]]
from = "2020-01-01"
to = "2020-06-30"
[period.shares]
"US equity" = "35"
"International equity" = "20"
"Fixed income" = "15"
"Real estate" = "30"
"#;
    import(&mut db, less);
    assert_eq!(
        past_mix(&db).unwrap(),
        plan_past_mix(&db, less).unwrap().periods
    );
    // Two updates, one class and the other range's two rows deleted.
    assert_eq!(changes_len(&db), before + 7 + 5);

    // A file with no period removes the mix.
    let empty = plan_past_mix(&db, "").unwrap();
    assert_eq!((empty.stored, empty.unchanged), (1, false));
    import(&mut db, "");
    assert!(past_mix(&db).unwrap().is_empty());
}

/// A file with one range holding `shares`.
fn one(from: &str, to: &str, shares: &str) -> String {
    format!("[[period]]\nfrom = \"{from}\"\nto = \"{to}\"\n[period.shares]\n{shares}\n")
}

#[test]
fn every_refusal_writes_nothing() {
    let db = fixture().db;
    let before = changes_len(&db);
    let whole = "\"Cash\" = \"100\"";
    let year = |shares: &str| one("2020-01-01", "2020-12-31", shares);
    let cases = [
        (year("\"Gold bars\" = \"100\""), "no asset class called"),
        (
            year(whole) + &one("2020-12-31", "2021-06-30", whole),
            "overlap",
        ),
        (one("2020-02-01", "2020-01-01", whole), "ends before"),
        (
            year("\"Cash\" = \"110\"\n\"Fixed income\" = \"-10\""),
            "negative",
        ),
        (
            year("\"Equities\" = \"50\"\n\"US equity\" = \"50\""),
            "which is below it",
        ),
        (year("\"Cash\" = \"96.9\""), "add up to 96.9"),
        (year("\"Cash\" = \"103.1\""), "add up to 103.1"),
        (year(""), "add up to 0"),
        (year("\"Cash\" = \"50\"\n\"cash\" = \"50\""), "named twice"),
        (year("\"Cash\" = \"lots\""), "not a percent"),
        (one("2020", "2020-12-31", whole), "not a date"),
        ("[[periods]]\n".to_string(), "unknown field"),
    ];
    for (text, says) in cases {
        match plan_past_mix(&db, &text) {
            Err(Error::Import(message)) => assert!(message.contains(says), "{message}"),
            other => panic!("expected a refusal saying {says}, got {other:?}"),
        }
    }
    // Both ends of the allowed total, and ranges that touch without overlapping.
    let fine = one("2020-01-01", "2020-06-30", "\"Cash\" = \"97\"")
        + &one("2020-07-01", "2020-07-01", "\"Cash\" = \"103\"");
    assert_eq!(plan_past_mix(&db, &fine).unwrap().periods.len(), 2);
    assert_eq!(changes_len(&db), before);
}

#[test]
fn the_write_path_checks_too() {
    let mut db = fixture().db;
    let cash = class(&db, "Cash").id;
    let period = PastMixPeriod {
        from: d("2020-01-01"),
        to: d("2020-06-30"),
        shares: vec![(cash, dec!(0.5))],
    };
    rejected(&mut db, "past_mix", |w| w.replace_past_mix(&[period]));
}

#[test]
fn a_class_the_mix_names_cant_be_deleted_or_moved() {
    let mut db = fixture().db;
    let mut gold = newt_core::model::AssetClass::new("Gold bars", None, 90);
    db.write(|w| w.create_asset_class(&gold)).unwrap();
    let shares = "\"Gold bars\" = \"10\"\n\"Cash\" = \"90\"";
    import(&mut db, &one("2020-01-01", "2020-06-30", shares));

    rejected(&mut db, "id", |w| w.delete_asset_class(gold.id));
    let screen = securities_screen(&db).unwrap();
    let row = screen
        .classes
        .iter()
        .find(|c| c.name == "Gold bars")
        .unwrap();
    assert_eq!(row.used_by, "in the past mix");
    let refused = delete_asset_class(&mut db, &row.id).unwrap_err();
    assert_eq!(
        refused.message,
        "Can't delete Gold bars: the past mix names it."
    );
    gold.parent_id = Some(class(&db, "Equities").id);
    rejected(&mut db, "parent_id", |w| w.update_asset_class(&gold));

    import(&mut db, "");
    db.write(|w| w.delete_asset_class(gold.id)).unwrap();
    assert!(db.asset_classes().unwrap().iter().all(|c| c.id != gold.id));
}

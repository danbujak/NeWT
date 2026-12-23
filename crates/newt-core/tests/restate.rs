//! Spec 034: restating old CAD figures of USD accounts as USD. All data is
//! made up.

mod support;

use newt_core::calc::Ledger;
use newt_core::model::*;
use newt_core::restate::{Selection, dates_to_restate, preview_restate, restate};
use newt_core::{Currency, Db, Money, Queries};
use rust_decimal::{Decimal, dec};
use support::fixture::{d, type_id};

fn account(db: &mut Db, name: &str, type_name: &str, currency: Currency) -> Account {
    let a = Account::new(name, type_id(db, type_name), currency);
    db.write(|w| w.create_account(&a)).unwrap();
    a
}

fn put(db: &mut Db, a: &Account, date: &str, kind: PartKind, amount: Decimal, c: Currency) {
    let e = Entry::new(
        a,
        d(date),
        vec![EntryPart::new(kind, Money::new(amount, c))],
    );
    db.write(|w| w.save_entry(&e)).unwrap();
}

fn entry(db: &Db, a: &Account, date: &str) -> Entry {
    db.entry_on(a.id, d(date)).unwrap().unwrap()
}

fn setup() -> (Db, Account, Account) {
    let mut db = Db::open_in_memory().unwrap();
    let usd = account(&mut db, "Example USD", "Cash", Currency::USD);
    let cad = account(&mut db, "Example CAD", "Cash", Currency::CAD);
    put(
        &mut db,
        &usd,
        "2020-01-01",
        PartKind::Cash,
        dec!(1000),
        Currency::CAD,
    );
    put(
        &mut db,
        &usd,
        "2020-06-01",
        PartKind::Cash,
        dec!(2000),
        Currency::CAD,
    );
    put(
        &mut db,
        &cad,
        "2020-01-01",
        PartKind::Cash,
        dec!(500),
        Currency::CAD,
    );
    (db, usd, cad)
}

fn all(through: &str) -> Selection {
    Selection {
        from: None,
        kinds: Vec::new(),
        through: d(through),
        accounts: Vec::new(),
    }
}

fn worth(db: &Db, date: &str) -> Decimal {
    Ledger::load(db)
        .unwrap()
        .net_worth(d(date), Currency::CAD)
        .unwrap()
        .net_worth
        .amount
}

#[test]
fn restates_usd_accounts_through_the_date_only() {
    let (mut db, usd, cad) = setup();
    let rates = [(d("2019-12-31"), dec!(1.30))];
    let report = db
        .write(|w| restate(w, &all("2020-01-01"), &rates))
        .unwrap();

    assert_eq!(report.figures.len(), 1);
    assert_eq!(report.totals[0].before, Some(dec!(1500)));
    assert_eq!(report.totals[0].after, Some(dec!(1800)));
    assert_eq!(
        entry(&db, &usd, "2020-01-01").parts[0].value.currency,
        Currency::USD
    );
    assert_eq!(
        entry(&db, &usd, "2020-06-01").parts[0].value.currency,
        Currency::CAD
    );
    assert_eq!(
        entry(&db, &cad, "2020-01-01").parts[0].value.currency,
        Currency::CAD
    );
    assert_eq!(worth(&db, "2020-01-01"), dec!(1800));

    // Running it again changes nothing.
    assert!(
        dates_to_restate(&db, &all("2020-01-01"))
            .unwrap()
            .is_empty()
    );
}

#[test]
fn a_preview_saves_nothing() {
    let (mut db, _, _) = setup();
    let rates = [(d("2019-12-31"), dec!(1.30))];
    let report = preview_restate(&mut db, &all("2020-06-01"), &rates).unwrap();
    assert_eq!(report.figures.len(), 2);
    assert_eq!(worth(&db, "2020-01-01"), dec!(1500));
    assert!(db.fx_rates().unwrap().is_empty());
}

#[test]
fn a_stored_rate_is_kept() {
    let (mut db, _, _) = setup();
    let typed = FxRate::new(
        d("2019-12-31"),
        Currency::USD,
        Currency::CAD,
        dec!(1.40),
        FxSource::Manual,
    );
    db.write(|w| w.save_fx_rate(&typed)).unwrap();
    db.write(|w| restate(w, &all("2020-01-01"), &[(d("2019-12-31"), dec!(1.30))]))
        .unwrap();
    assert_eq!(worth(&db, "2020-01-01"), dec!(1900));
}

#[test]
fn a_cost_basis_left_out_by_the_import_is_filled_in() {
    let mut db = Db::open_in_memory().unwrap();
    let car = account(&mut db, "Example car", "Vehicle", Currency::USD);
    put(
        &mut db,
        &car,
        "2020-01-01",
        PartKind::Other,
        dec!(9000),
        Currency::CAD,
    );
    let mut later = Entry::new(
        &car,
        d("2021-01-01"),
        vec![EntryPart::new(
            PartKind::Other,
            Money::new(dec!(8000), Currency::USD),
        )],
    );
    later.book_value = Some(dec!(8000));
    db.write(|w| w.save_entry(&later)).unwrap();

    db.write(|w| restate(w, &all("2020-12-31"), &[(d("2019-12-31"), dec!(1.30))]))
        .unwrap();
    assert_eq!(entry(&db, &car, "2020-01-01").book_value, Some(dec!(9000)));
}

#[test]
fn naming_an_account_limits_the_change() {
    let (mut db, _, _) = setup();
    let other = account(&mut db, "Example USD 2", "Cash", Currency::USD);
    put(
        &mut db,
        &other,
        "2020-01-01",
        PartKind::Cash,
        dec!(100),
        Currency::CAD,
    );
    let only = Selection {
        from: None,
        kinds: Vec::new(),
        through: d("2020-01-01"),
        accounts: vec!["Example USD 2".into()],
    };
    let report = preview_restate(&mut db, &only, &[(d("2019-12-31"), dec!(1.30))]).unwrap();
    assert_eq!(report.figures.len(), 1);

    let wrong = Selection {
        accounts: vec!["Example CAD".into()],
        ..only
    };
    assert!(dates_to_restate(&db, &wrong).is_err());
}

#[test]
fn a_debt_changes_only_when_its_account_is_named() {
    let mut db = Db::open_in_memory().unwrap();
    let card = account(&mut db, "Example card", "Credit card", Currency::USD);
    put(
        &mut db,
        &card,
        "2020-01-01",
        PartKind::Other,
        dec!(100),
        Currency::CAD,
    );
    assert!(
        dates_to_restate(&db, &all("2020-01-01"))
            .unwrap()
            .is_empty()
    );
    let named = Selection {
        from: None,
        kinds: Vec::new(),
        through: d("2020-01-01"),
        accounts: vec!["Example card".into()],
    };
    assert_eq!(dates_to_restate(&db, &named).unwrap().len(), 1);
}

#[test]
fn one_kind_can_be_restated_and_the_other_left() {
    let mut db = Db::open_in_memory().unwrap();
    let a = account(&mut db, "Example USD", "Investment", Currency::USD);
    let e = Entry::new(
        &a,
        d("2020-01-01"),
        vec![
            EntryPart::new(PartKind::Cash, Money::new(dec!(500), Currency::CAD)),
            EntryPart::new(PartKind::Invested, Money::new(dec!(900), Currency::CAD)),
        ],
    );
    db.write(|w| w.save_entry(&e)).unwrap();
    let mut cash = all("2020-01-01");
    cash.kinds = vec![PartKind::Cash];
    db.write(|w| restate(w, &cash, &[(d("2019-12-31"), dec!(1.30))]))
        .unwrap();
    assert_eq!(worth(&db, "2020-01-01"), dec!(1550));
    assert!(dates_to_restate(&db, &cash).unwrap().is_empty());
}

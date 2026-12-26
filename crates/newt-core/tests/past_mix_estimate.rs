//! Spec 040: filling a past date's Unclassified money from the past mix.
//! All data is made up.

mod support;

use newt_core::calc::{Allocation, AllocationClass, Ledger};
use newt_core::model::*;
use newt_core::past_mix::PastMixPeriod;
use newt_core::screens::{AllocationScreen, allocation_screen};
use newt_core::{Currency, Db, Money};
use rust_decimal::{Decimal, dec};
use support::fixture::*;
use support::holdings::*;

const DATE: &str = "2024-03-31";

fn account(db: &mut Db, name: &str, type_name: &str, class_name: Option<&str>) -> Account {
    let mut a = Account::new(name, type_id(db, type_name), Currency::CAD);
    a.asset_class_id = class_name.map(|n| class(db, n).id);
    db.write(|w| w.create_account(&a)).unwrap();
    a
}

fn balance(db: &mut Db, a: &Account, date: &str, kind: PartKind, amount: Decimal) {
    let e = Entry::new(
        a,
        d(date),
        vec![EntryPart::new(kind, Money::new(amount, Currency::CAD))],
    );
    db.write(|w| w.save_entry(&e)).unwrap();
}

fn snapshot(db: &mut Db, date: &str) {
    db.write(|w| w.create_checkin(&Checkin::new(d(date))))
        .unwrap();
}

fn mix(db: &mut Db, shares: &[(&str, Decimal)]) {
    let period = PastMixPeriod {
        from: d("2024-01-01"),
        to: d("2024-06-30"),
        shares: shares
            .iter()
            .map(|(name, share)| (class(db, name).id, *share))
            .collect(),
    };
    db.write(|w| w.replace_past_mix(&[period])).unwrap();
}

const EXAMPLE: [(&str, Decimal); 5] = [
    ("US equity", dec!(0.30)),
    ("International equity", dec!(0.20)),
    ("Fixed income", dec!(0.15)),
    ("Real estate", dec!(0.20)),
    ("Cash", dec!(0.15)),
];

/// The spec's example: property and cash NeWT can place, the rest unknown.
fn example(property: Decimal, cash: Decimal, unknown: Decimal) -> Db {
    let mut db = Db::open_in_memory().unwrap();
    let home = account(&mut db, "12 Main St.", "Property", None);
    let bank = account(&mut db, "Example Bank", "Cash", None);
    let broker = account(&mut db, "Brokerage", "Investment", None);
    balance(&mut db, &home, DATE, PartKind::Other, property);
    balance(&mut db, &bank, DATE, PartKind::Cash, cash);
    balance(&mut db, &broker, DATE, PartKind::Invested, unknown);
    snapshot(&mut db, DATE);
    mix(&mut db, &EXAMPLE);
    db
}

fn estimate_on(db: &Db, date: &str, today: &str) -> Allocation {
    Ledger::load(db)
        .unwrap()
        .allocation_with_past_mix(d(date), Currency::CAD, d(today))
        .unwrap()
}

fn estimate(db: &Db) -> Allocation {
    estimate_on(db, DATE, TODAY)
}

/// A class's amount and whether it is estimated; Unclassified by that name.
fn of(db: &Db, a: &Allocation, name: &str) -> (Decimal, bool) {
    let wanted = match name {
        "Unclassified" => AllocationClass::Unclassified,
        _ => AllocationClass::Class(class(db, name).id),
    };
    a.rows
        .iter()
        .flat_map(|r| std::iter::once(&r.top).chain(&r.children))
        .find(|c| c.class == wanted)
        .map_or((Decimal::ZERO, false), |c| (c.amount.amount, c.estimated))
}

/// The rows add up to net worth, children to their parent, and the sources to
/// each class.
fn assert_adds_up(a: &Allocation) {
    let tops: Decimal = a.rows.iter().map(|r| r.top.amount.amount).sum();
    assert_eq!(tops, a.net_worth.amount);
    let sources: Decimal = a.sources.iter().map(|s| s.amount.amount).sum();
    assert_eq!(sources, a.net_worth.amount);
    for row in &a.rows {
        if !row.children.is_empty() {
            let kids: Decimal = row.children.iter().map(|c| c.amount.amount).sum();
            assert_eq!(kids, row.top.amount.amount);
        }
        for c in row
            .children
            .iter()
            .chain(row.children.is_empty().then_some(&row.top))
        {
            let on = match c.class {
                AllocationClass::NotSplit(id) => AllocationClass::Class(id),
                other => other,
            };
            let listed: Decimal = a
                .sources
                .iter()
                .filter(|s| s.class == on)
                .map(|s| s.amount.amount)
                .sum();
            assert_eq!(listed, c.amount.amount, "sources of {:?}", c.class);
        }
    }
}

#[test]
fn the_unknown_money_makes_up_the_mix_exactly() {
    let db = example(dec!(150000), dec!(100000), dec!(750000));
    let a = estimate(&db);
    assert_eq!(of(&db, &a, "US equity"), (dec!(300000), true));
    assert_eq!(of(&db, &a, "International equity"), (dec!(200000), true));
    assert_eq!(of(&db, &a, "Equities"), (dec!(500000), true));
    assert_eq!(of(&db, &a, "Fixed income"), (dec!(150000), true));
    assert_eq!(of(&db, &a, "Real estate"), (dec!(200000), true));
    assert_eq!(of(&db, &a, "Cash"), (dec!(150000), true));
    assert_eq!(of(&db, &a, "Unclassified"), (Decimal::ZERO, false));
    assert_eq!(a.net_worth.amount, dec!(1000000));
    assert_adds_up(&a);
}

#[test]
fn a_class_already_past_its_share_is_left_alone() {
    let db = example(dec!(100000), dec!(250000), dec!(650000));
    let a = estimate(&db);
    assert_eq!(of(&db, &a, "Cash"), (dec!(250000), false));
    assert_eq!(of(&db, &a, "US equity"), (dec!(260000), true));
    assert_eq!(
        of(&db, &a, "International equity").0.round_dp(2),
        dec!(173333.33)
    );
    assert_eq!(of(&db, &a, "Fixed income"), (dec!(130000), true));
    assert_eq!(of(&db, &a, "Real estate").0.round_dp(2), dec!(186666.67));
    assert_adds_up(&a);
}

#[test]
fn money_on_a_parent_comes_off_the_classes_below_it() {
    let mut db = Db::open_in_memory().unwrap();
    let fund = account(&mut db, "Index fund", "Investment", Some("Equities"));
    let broker = account(&mut db, "Brokerage", "Investment", None);
    balance(&mut db, &fund, DATE, PartKind::Invested, dec!(300));
    balance(&mut db, &broker, DATE, PartKind::Invested, dec!(700));
    mix(
        &mut db,
        &[
            ("US equity", dec!(0.4)),
            ("International equity", dec!(0.2)),
            ("Fixed income", dec!(0.4)),
        ],
    );
    let a = estimate(&db);
    // Gaps 400, 200 and 400; the 300 on Equities halves the first two.
    assert_eq!(of(&db, &a, "US equity"), (dec!(200), true));
    assert_eq!(of(&db, &a, "International equity"), (dec!(100), true));
    assert_eq!(of(&db, &a, "Fixed income"), (dec!(400), true));
    assert_eq!(of(&db, &a, "Equities"), (dec!(600), true));
    let equities = a
        .rows
        .iter()
        .find(|r| r.top.class == AllocationClass::Class(class(&db, "Equities").id))
        .unwrap();
    let not_split = equities.children.last().unwrap();
    assert!(matches!(not_split.class, AllocationClass::NotSplit(_)));
    assert_eq!(
        (not_split.amount.amount, not_split.estimated),
        (dec!(300), false)
    );
    assert_adds_up(&a);
}

#[test]
fn several_accounts_and_a_debt_still_add_up_to_the_last_digit() {
    let mut db = Db::open_in_memory().unwrap();
    let one = account(&mut db, "Brokerage", "Investment", None);
    let two = account(&mut db, "Pension", "Investment", None);
    let debt = account(&mut db, "Example Loan", "Loan", None);
    balance(&mut db, &one, DATE, PartKind::Invested, dec!(1000.01));
    balance(&mut db, &two, DATE, PartKind::Invested, dec!(333.33));
    balance(&mut db, &debt, DATE, PartKind::Other, dec!(100.07));
    mix(
        &mut db,
        &[
            ("US equity", dec!(0.33)),
            ("Fixed income", dec!(0.33)),
            ("Cash", dec!(0.33)),
        ],
    );
    let a = estimate(&db);
    assert_adds_up(&a);
    assert_eq!(of(&db, &a, "Unclassified").0, Decimal::ZERO);
    // Each account's part is split in the same proportions.
    for (id, total) in [(one.id, dec!(1000.01)), (two.id, dec!(333.33))] {
        let listed: Decimal = a
            .sources
            .iter()
            .filter(|s| s.account_id == id)
            .map(|s| s.amount.amount)
            .sum();
        assert_eq!(listed, total);
    }
    let plain = Ledger::load(&db)
        .unwrap()
        .allocation(d(DATE), Currency::CAD)
        .unwrap();
    assert_eq!(a.net_worth, plain.net_worth);
}

#[test]
fn holdings_today_and_uncovered_dates_are_unchanged() {
    let mut db = Db::open_in_memory().unwrap();
    let broker = account(&mut db, "Brokerage", "Investment", None);
    for date in ["2023-12-31", "2024-07-01"] {
        balance(&mut db, &broker, date, PartKind::Invested, dec!(500));
    }
    let fund = make_security(
        &mut db,
        SecurityKind::Invested,
        "EXA",
        Currency::CAD,
        "US equity",
    );
    let held = account(&mut db, "Held", "Investment", None);
    let mut e = Entry::new(&held, d(DATE), Vec::new());
    e.holdings = vec![holding(&fund, dec!(900))];
    db.write(|w| w.save_entry(&e)).unwrap();
    mix(&mut db, &EXAMPLE);
    let ledger = Ledger::load(&db).unwrap();
    let same = |date: &str, today: &str| {
        let a = ledger
            .allocation_with_past_mix(d(date), Currency::CAD, d(today))
            .unwrap();
        assert_eq!(
            a,
            ledger.allocation(d(date), Currency::CAD).unwrap(),
            "{date}"
        );
    };
    // Outside the range on either side, and on the day itself.
    same("2023-12-31", TODAY);
    same("2024-07-01", TODAY);
    same("2024-06-30", "2024-06-30");

    // Every invested dollar is a holding: nothing to fill.
    let mut db = Db::open_in_memory().unwrap();
    let held = account(&mut db, "Held", "Investment", None);
    let fund = make_security(
        &mut db,
        SecurityKind::Invested,
        "EXA",
        Currency::CAD,
        "US equity",
    );
    let mut e = Entry::new(&held, d(DATE), Vec::new());
    e.holdings = vec![holding(&fund, dec!(900))];
    db.write(|w| w.save_entry(&e)).unwrap();
    mix(&mut db, &EXAMPLE);
    let ledger = Ledger::load(&db).unwrap();
    assert_eq!(
        ledger
            .allocation_with_past_mix(d(DATE), Currency::CAD, d(TODAY))
            .unwrap(),
        ledger.allocation(d(DATE), Currency::CAD).unwrap()
    );
}

#[test]
fn the_allocation_screen_marks_a_past_date_only() {
    let mut db = example(dec!(100000), dec!(250000), dec!(650000));
    let read =
        |db: &Db, date| -> AllocationScreen { allocation_screen(db, date, CAD, d(TODAY)).unwrap() };
    let past = read(&db, Some(DATE));
    let row = |s: &AllocationScreen, label: &str| {
        let line = s.rows.iter().find(|l| l.label == label).unwrap();
        (line.estimated, line.parts.clone())
    };
    let (estimated, parts) = row(&past, "US equity");
    assert!(estimated);
    assert!(
        parts
            .iter()
            .all(|p| p.estimated && p.account == "Brokerage")
    );
    assert!(!row(&past, "Cash").0);
    assert!(past.rows.iter().all(|l| l.label != "Unclassified"));
    assert!(!past.has_unclassified);
    assert_eq!(past.net_worth.as_ref().unwrap().amount, "1000000");

    let now = read(&db, None);
    assert!(now.rows.iter().all(|l| !l.estimated));
    assert!(now.has_unclassified);
    mix(&mut db, &[("Cash", dec!(1))]);
    assert_eq!(read(&db, None), now);
}

#[test]
fn a_debt_in_a_class_the_mix_does_not_name_pushes_the_others_past_their_share() {
    let mut db = Db::open_in_memory().unwrap();
    let broker = account(&mut db, "Brokerage", "Investment", None);
    let loan = account(&mut db, "Example Loan", "Loan", Some("Real estate"));
    balance(&mut db, &broker, DATE, PartKind::Invested, dec!(1200));
    balance(&mut db, &loan, DATE, PartKind::Other, dec!(200));
    mix(
        &mut db,
        &[("US equity", dec!(0.5)), ("Fixed income", dec!(0.5))],
    );
    let a = estimate(&db);
    assert_eq!(of(&db, &a, "US equity"), (dec!(600), true));
    assert_eq!(of(&db, &a, "Fixed income"), (dec!(600), true));
    assert_eq!(of(&db, &a, "Real estate"), (dec!(-200), false));
    assert_eq!(a.net_worth.amount, dec!(1000));
    assert_adds_up(&a);
}

#[test]
fn net_worth_is_the_same_in_each_currency_with_foreign_accounts() {
    let mut db = example(dec!(100000), dec!(250000), dec!(650000));
    let investment = type_id(&db, "Investment");
    let usd = Account::new("US Brokerage", investment, Currency::USD);
    let value = Money::new(dec!(1234.57), Currency::USD);
    let e = Entry::new(
        &usd,
        d(DATE),
        vec![EntryPart::new(PartKind::Invested, value)],
    );
    db.write(|w| {
        w.create_account(&usd)?;
        w.save_entry(&e)?;
        w.save_fx_rate(&FxRate::new(
            d(DATE),
            Currency::USD,
            Currency::CAD,
            dec!(1.3579),
            FxSource::Manual,
        ))
    })
    .unwrap();
    let ledger = Ledger::load(&db).unwrap();
    for currency in [Currency::CAD, Currency::USD] {
        let plain = ledger.allocation(d(DATE), currency).unwrap();
        let filled = ledger
            .allocation_with_past_mix(d(DATE), currency, d(TODAY))
            .unwrap();
        assert_eq!(filled.net_worth, plain.net_worth);
        assert_adds_up(&filled);
    }
}

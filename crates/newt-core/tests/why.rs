//! Spec 041: why net worth changed. All data is made up.

mod support;

use newt_core::model::*;
use newt_core::screens::*;
use newt_core::{Currency, Db, Ownership};
use rust_decimal::{Decimal, dec};
use support::fixture::*;
use support::holdings::*;

fn rate(db: &mut Db, date: &str, value: Decimal) {
    db.write(|w| {
        w.save_fx_rate(&FxRate::new(
            d(date),
            Currency::USD,
            Currency::CAD,
            value,
            FxSource::Import,
        ))
    })
    .unwrap();
}

fn why(f: &Fixture) -> WhyScreen {
    why_screen(&f.db, today_date(), None, None, CAD).unwrap()
}

fn texts(screen: &WhyScreen) -> Vec<(&str, &str)> {
    screen
        .causes
        .iter()
        .map(|c| (c.label.as_str(), c.amount.text.as_str()))
        .collect()
}

/// Chequing goes from 1,000 to 1,500.
fn save_chequing(f: &mut Fixture) {
    let chequing = f.chequing.clone();
    f.db.write(|w| {
        w.save_entry(&Entry::new(
            &chequing,
            d("2026-12-01"),
            vec![EntryPart::new(PartKind::Cash, cad(dec!(1500)))],
        ))
    })
    .unwrap();
}

#[test]
fn prices_rate_and_money_are_told_apart_when_units_are_known() {
    let mut f = fixture();
    let usd_cash = ensure_cash(&mut f.db, Currency::USD);
    let fund = make_security(
        &mut f.db,
        SecurityKind::Invested,
        "EXA",
        Currency::USD,
        "US equity",
    );
    let held = |units: Decimal, value: Decimal| {
        let mut h = holding(&fund, value);
        h.quantity = Some(units);
        h
    };
    let broker = f.broker.clone();
    // 9 units at 100 and 100 cash, then 10 units at 90 and 10 cash: one unit
    // bought with the cash, and the price down by 10.
    for (date, holdings) in [
        (
            "2026-09-30",
            vec![held(dec!(9), dec!(900)), holding(&usd_cash, dec!(100))],
        ),
        (
            "2026-12-01",
            vec![held(dec!(10), dec!(900)), holding(&usd_cash, dec!(10))],
        ),
    ] {
        let mut e = Entry::new(&broker, d(date), Vec::new());
        e.holdings = holdings;
        f.db.write(|w| w.save_entry(&e)).unwrap();
    }
    rate(&mut f.db, "2026-12-01", dec!(1.40));
    save_chequing(&mut f);

    let s = why(&f);
    assert_eq!(s.from.as_deref(), Some("2026-09-30"));
    assert_eq!(s.to, TODAY);
    assert_eq!(s.change.as_ref().unwrap().text, "+474.00");
    assert_eq!(
        texts(&s),
        [
            ("Market prices", "-126.00"),
            ("Exchange rate", "+100.00"),
            ("Money in and out", "+500.00"),
        ]
    );
    assert!(s.causes[0].estimated);
    assert_eq!(s.causes[1].detail, "USD to CAD 1.30 → 1.40");
    assert_eq!(s.causes[0].accounts[0].name, "Brokerage");
}

#[test]
fn investments_without_units_are_listed_apart() {
    let mut f = fixture();
    let broker = f.broker.clone();
    f.db.write(|w| {
        w.save_entry(&Entry::new(
            &broker,
            d("2026-12-01"),
            vec![
                EntryPart::new(PartKind::Cash, usd(dec!(50))),
                EntryPart::new(PartKind::Invested, usd(dec!(1000))),
            ],
        ))
    })
    .unwrap();
    rate(&mut f.db, "2026-12-01", dec!(1.40));
    let s = why(&f);
    assert_eq!(
        texts(&s),
        [
            ("Exchange rate", "+100.00"),
            ("Money in and out", "-70.00"),
            ("Investments without units", "+140.00"),
        ]
    );
}

#[test]
fn a_sold_property_takes_its_loan_with_it() {
    let mut f = fixture();
    let mortgage = Account::new("Mortgage", type_id(&f.db, "Mortgage"), Currency::CAD);
    let mut house = f.house.clone();
    let mut paid = mortgage.clone();
    f.db.write(|w| {
        w.create_account(&mortgage)?;
        w.save_entry(&Entry::new(
            &mortgage,
            d("2026-09-30"),
            vec![EntryPart::new(PartKind::Other, cad(dec!(100000)))],
        ))?;
        house.closed_on = Some(d("2026-12-01"));
        paid.closed_on = Some(d("2026-12-01"));
        w.update_account(&house)?;
        w.update_account(&paid)
    })
    .unwrap();
    // The house's share is half; what was left over arrives in chequing.
    f.house.default_ownership = Ownership::FULL;
    save_chequing(&mut f);
    let s = why(&f);
    assert_eq!(
        texts(&s),
        [
            ("Sold or removed", "-200,000.00"),
            ("Money in and out", "+500.00"),
        ]
    );
    assert_eq!(s.causes[0].accounts.len(), 2);
    // Bars: zero is at the right end of a fall, and each starts where the
    // one above ended.
    let ticks: Vec<&str> = s.ticks.iter().map(|t| t.label.as_str()).collect();
    assert_eq!(ticks, ["$0", "$50k", "$100k", "$150k", "$200k", "$250k"]);
    // 202,300 down to 2,300, then up to 2,800, on a 0 to 250k scale.
    assert_eq!(s.start_at, "80.92");
    assert_eq!(s.end_at, "1.12");
    assert_eq!(s.causes[0].bar_from, s.start_at);
    assert_eq!(s.causes[0].bar_to, "0.92");
    assert_eq!(s.causes[0].bar_width, "80");
    assert_eq!(s.causes[1].bar_from, s.causes[0].bar_to);
    assert_eq!(s.causes[1].bar_to, s.end_at);
}

#[test]
fn dates_are_chosen_and_checked() {
    let f = fixture();
    let s = why(&f);
    assert_eq!(s.from_choices, ["2026-09-30"]);
    assert_eq!(s.to_choices, [TODAY, "2026-09-30"]);
    assert!(s.causes.is_empty());
    let error = why_screen(&f.db, today_date(), Some(TODAY), None, CAD).unwrap_err();
    assert_eq!(error.field.as_deref(), Some("from"));
    let none = why_screen(&f.db, today_date(), None, Some("2026-09-30"), CAD).unwrap();
    assert_eq!(none.from, None);
    assert_eq!(
        none.note.as_deref(),
        Some("No earlier snapshot to compare with.")
    );
}

#[test]
fn a_missing_rate_is_named() {
    let mut f = fixture();
    let broker = f.broker.clone();
    f.db.write(|w| {
        w.save_entry(&Entry::new(
            &broker,
            d("2026-06-01"),
            vec![EntryPart::new(PartKind::Cash, usd(dec!(10)))],
        ))
    })
    .unwrap();
    let s = why_screen(&f.db, today_date(), Some("2026-06-30"), None, CAD).unwrap();
    assert_eq!(
        s.note.as_deref(),
        Some("No USD to CAD rate on or before 2026-06-30.")
    );
    assert_eq!(s.change, None);
}

#[test]
fn selling_something_held_in_units_is_money_not_a_loss() {
    let mut f = fixture();
    let usd_cash = ensure_cash(&mut f.db, Currency::USD);
    let a = make_security(
        &mut f.db,
        SecurityKind::Invested,
        "EXA",
        Currency::USD,
        "US equity",
    );
    let b = make_security(
        &mut f.db,
        SecurityKind::Invested,
        "EXB",
        Currency::USD,
        "US equity",
    );
    let mut units = holding(&a, dec!(1000));
    units.quantity = Some(dec!(10));
    let broker = f.broker.clone();
    for (date, holdings) in [
        ("2026-09-30", vec![units, holding(&b, dec!(500))]),
        (
            "2026-12-01",
            vec![holding(&b, dec!(500)), holding(&usd_cash, dec!(1000))],
        ),
    ] {
        let mut e = Entry::new(&broker, d(date), Vec::new());
        e.holdings = holdings;
        f.db.write(|w| w.save_entry(&e)).unwrap();
    }
    let s = why(&f);
    assert_eq!(texts(&s), []);
    assert_eq!(s.change.unwrap().text, "0.00");
}

#[test]
fn only_the_other_part_of_a_mixed_account_is_removed() {
    let mut f = fixture();
    let broker = f.broker.clone();
    let save = |f: &mut Fixture, date: &str, parts: Vec<EntryPart>| {
        f.db.write(|w| w.save_entry(&Entry::new(&broker, d(date), parts)))
            .unwrap();
    };
    save(
        &mut f,
        "2026-09-30",
        vec![
            EntryPart::new(PartKind::Invested, usd(dec!(900))),
            EntryPart::new(PartKind::Other, usd(dec!(100))),
        ],
    );
    save(
        &mut f,
        "2026-12-01",
        vec![EntryPart::new(PartKind::Invested, usd(dec!(1500)))],
    );
    assert_eq!(
        texts(&why(&f)),
        [
            ("Sold or removed", "-130.00"),
            ("Investments without units", "+780.00"),
        ]
    );
}

//! Spec 022: the allocation tab's read. All data is made up.
//!
//! Today is 2027-06-30 in these tests; 1 USD = 1.40 CAD from 2027-03-31.

mod support;

use newt_core::model::*;
use newt_core::screens::*;
use newt_core::{Currency, Db, Money, Queries};
use rust_decimal::{Decimal, dec};
use support::fixture::*;
use support::holdings::*;

const TODAY: &str = "2027-06-30";

fn account(db: &mut Db, name: &str, type_name: &str, currency: Currency) -> Account {
    let a = Account::new(name, type_id(db, type_name), currency);
    db.write(|w| w.create_account(&a)).unwrap();
    a
}

fn rate(db: &mut Db) {
    db.write(|w| {
        w.save_fx_rate(&FxRate::new(
            d("2027-03-31"),
            Currency::USD,
            Currency::CAD,
            dec!(1.4),
            FxSource::Manual,
        ))
    })
    .unwrap();
}

fn checkin(db: &mut Db, date: &str) {
    db.write(|w| w.create_checkin(&Checkin::new(d(date))))
        .unwrap();
}

fn holdings(db: &mut Db, a: &Account, date: &str, holdings: Vec<Holding>) {
    let mut e = Entry::new(a, d(date), Vec::new());
    e.holdings = holdings;
    db.write(|w| w.save_entry(&e)).unwrap();
}

fn plain(db: &mut Db, a: &Account, date: &str, kind: PartKind, money: Money) {
    let e = Entry::new(a, d(date), vec![EntryPart::new(kind, money)]);
    db.write(|w| w.save_entry(&e)).unwrap();
}

fn screen(db: &Db, date: Option<&str>, currency: &str) -> ScreenResult<AllocationScreen> {
    allocation_screen(db, date, currency, d(TODAY))
}

fn amount_of(s: &AllocationScreen, label: &str) -> Decimal {
    s.rows
        .iter()
        .find(|l| l.label == label)
        .unwrap_or_else(|| panic!("no row {label}"))
        .amount
        .amount
        .parse()
        .unwrap()
}

fn assert_adds_up(s: &AllocationScreen) {
    let net: Decimal = s.net_worth.as_ref().unwrap().amount.parse().unwrap();
    let mut tops = Decimal::ZERO;
    let mut kids = Decimal::ZERO;
    let mut parent: Option<Decimal> = None;
    let check_kids = |parent: Option<Decimal>, kids: Decimal| {
        if let Some(p) = parent
            && !kids.is_zero()
        {
            assert_eq!(kids, p, "children add up to their parent");
        }
    };
    for l in &s.rows {
        let v: Decimal = l.amount.amount.parse().unwrap();
        if l.depth == 0 {
            check_kids(parent, kids);
            tops += v;
            kids = Decimal::ZERO;
            parent = Some(v);
        } else {
            kids += v;
        }
    }
    check_kids(parent, kids);
    assert_eq!(tops, net, "top-level rows add up to net worth");
}

/// A brokerage holding two securities and cash, from spec 017's example.
fn brokerage() -> Db {
    let mut db = Db::open_in_memory().unwrap();
    let a = account(&mut db, "Brokerage TFSA", "Investment", Currency::CAD);
    let exc = make_security(
        &mut db,
        SecurityKind::Invested,
        "EXC",
        Currency::CAD,
        "Canadian equity",
    );
    let exa = make_security(
        &mut db,
        SecurityKind::Invested,
        "EXA",
        Currency::USD,
        "US equity",
    );
    let cash_cad = ensure_cash(&mut db, Currency::CAD);
    let cash_usd = ensure_cash(&mut db, Currency::USD);
    rate(&mut db);
    holdings(
        &mut db,
        &a,
        "2027-03-31",
        vec![
            holding(&exc, dec!(4000)),
            holding(&exa, dec!(10000)),
            holding(&cash_cad, dec!(1000)),
            holding(&cash_usd, dec!(500)),
        ],
    );
    db
}

#[test]
fn rows_flatten_with_amounts_and_rounded_shares() {
    let db = brokerage();
    let s = screen(&db, None, "CAD").unwrap();
    assert!(s.is_today);
    assert_eq!(s.date, TODAY);
    assert_eq!(s.net_worth.as_ref().unwrap().amount, "19700");
    assert_eq!(amount_of(&s, "Equities"), dec!(18000));
    assert_eq!(amount_of(&s, "Cash"), dec!(1700));
    assert_eq!(amount_of(&s, "Canadian equity"), dec!(4000));
    assert_eq!(amount_of(&s, "US equity"), dec!(14000));
    assert_adds_up(&s);
    assert!(!s.has_unclassified);

    let text = |label: &str| {
        s.rows
            .iter()
            .find(|l| l.label == label)
            .unwrap()
            .share_text
            .clone()
    };
    // Top level is of net worth, second level of the parent.
    assert_eq!(text("Equities").as_deref(), Some("91.4%"));
    assert_eq!(text("Cash").as_deref(), Some("8.6%"));
    assert_eq!(text("Canadian equity").as_deref(), Some("22.2%"));
    assert_eq!(text("US equity").as_deref(), Some("77.8%"));

    let us = s.rows.iter().find(|l| l.label == "US equity").unwrap();
    assert_eq!(us.depth, 1);
    assert_eq!(us.parent_label.as_deref(), Some("Equities"));
    assert!(us.share.is_some());
    let eq = s.rows.iter().find(|l| l.label == "Equities").unwrap();
    assert_eq!(eq.depth, 0);
    assert_eq!(eq.parent_label, None);
    // Each child follows its parent.
    let pos = |label: &str| s.rows.iter().position(|l| l.label == label).unwrap();
    assert!(pos("Equities") < pos("Canadian equity"));
    assert!(pos("Equities") < pos("US equity"));
}

#[test]
fn the_currency_switch_changes_the_amounts() {
    let db = brokerage();
    let s = screen(&db, None, "usd").unwrap();
    assert_eq!(s.currency, "USD");
    assert_adds_up(&s);
    assert_ne!(s.net_worth.as_ref().unwrap().amount, "19700");
}

#[test]
fn money_market_and_real_estate_follow_the_spec_examples() {
    let mut db = brokerage();
    let a = db.accounts().unwrap().remove(0);
    let mm = make_security(
        &mut db,
        SecurityKind::CashLike,
        "EXMM",
        Currency::CAD,
        "Cash",
    );
    let mut e = db.entry_on(a.id, d("2027-03-31")).unwrap().unwrap();
    e.holdings.push(holding(&mm, dec!(2000)));
    e.parts.clear();
    db.write(|w| w.save_entry(&e)).unwrap();
    let s = screen(&db, None, "CAD").unwrap();
    assert_eq!(amount_of(&s, "Cash"), dec!(3700));
    assert_adds_up(&s);

    let mut db = Db::open_in_memory().unwrap();
    let house = account(&mut db, "12 Main St.", "Property", Currency::CAD);
    let mortgage = account(&mut db, "Mortgage", "Mortgage", Currency::CAD);
    for (acct, value) in [(&house, dec!(800000)), (&mortgage, dec!(300000))] {
        let mut e = Entry::new(
            acct,
            d("2027-03-31"),
            vec![EntryPart::new(PartKind::Other, cad(value))],
        );
        e.ownership = newt_core::Ownership::new(dec!(0.5)).unwrap();
        db.write(|w| w.save_entry(&e)).unwrap();
    }
    let s = screen(&db, None, "CAD").unwrap();
    assert_eq!(amount_of(&s, "Real estate"), dec!(250000));
    assert_eq!(s.net_worth.as_ref().unwrap().amount, "250000");
    assert_adds_up(&s);
}

#[test]
fn unclassified_comes_last_with_the_hint_flag() {
    let mut db = Db::open_in_memory().unwrap();
    let a = account(&mut db, "Brokerage RRSP", "Investment", Currency::CAD);
    ensure_cash(&mut db, Currency::CAD);
    let e = Entry::new(
        &a,
        d("2027-03-31"),
        vec![
            EntryPart::new(PartKind::Cash, cad(dec!(2000))),
            EntryPart::new(PartKind::Invested, cad(dec!(3000))),
        ],
    );
    db.write(|w| w.save_entry(&e)).unwrap();
    let s = screen(&db, None, "CAD").unwrap();
    assert!(s.has_unclassified);
    assert_eq!(s.rows.last().unwrap().label, "Unclassified");
    assert_eq!(amount_of(&s, "Unclassified"), dec!(3000));
    assert_eq!(amount_of(&s, "Cash"), dec!(2000));
    assert_adds_up(&s);
}

#[test]
fn zero_or_negative_net_worth_shows_no_shares() {
    let mut db = Db::open_in_memory().unwrap();
    let mortgage = account(&mut db, "Mortgage", "Mortgage", Currency::CAD);
    plain(
        &mut db,
        &mortgage,
        "2027-03-31",
        PartKind::Other,
        cad(dec!(1000)),
    );
    let s = screen(&db, None, "CAD").unwrap();
    assert_eq!(s.net_worth.as_ref().unwrap().amount, "-1000");
    assert!(!s.rows.is_empty());
    for l in &s.rows {
        assert_eq!(l.share, None);
        assert_eq!(l.share_text, None);
    }
    assert_adds_up(&s);
}

#[test]
fn a_past_snapshot_shows_that_dates_allocation() {
    let mut db = Db::open_in_memory().unwrap();
    let a = account(&mut db, "Brokerage TFSA", "Investment", Currency::CAD);
    let exc = make_security(
        &mut db,
        SecurityKind::Invested,
        "EXC",
        Currency::CAD,
        "Canadian equity",
    );
    let exa = make_security(
        &mut db,
        SecurityKind::Invested,
        "EXA",
        Currency::CAD,
        "US equity",
    );
    holdings(&mut db, &a, "2026-12-31", vec![holding(&exc, dec!(5000))]);
    holdings(&mut db, &a, "2027-03-31", vec![holding(&exa, dec!(6000))]);
    checkin(&mut db, "2026-12-31");
    let past = screen(&db, Some("2026-12-31"), "CAD").unwrap();
    assert!(!past.is_today);
    assert_eq!(past.date, "2026-12-31");
    assert_eq!(amount_of(&past, "Canadian equity"), dec!(5000));
    assert!(past.rows.iter().all(|l| l.label != "US equity"));
    let now = screen(&db, None, "CAD").unwrap();
    assert_eq!(amount_of(&now, "US equity"), dec!(6000));
    assert!(now.rows.iter().all(|l| l.label != "Canadian equity"));
}

#[test]
fn dates_are_today_then_snapshots_newest_first_and_never_future() {
    let mut db = Db::open_in_memory().unwrap();
    for date in ["2026-12-31", "2028-01-01", "2027-03-31"] {
        checkin(&mut db, date);
    }
    let s = screen(&db, None, "CAD").unwrap();
    let got: Vec<(&str, &str)> = s
        .dates
        .iter()
        .map(|c| (c.value.as_str(), c.label.as_str()))
        .collect();
    assert_eq!(
        got,
        vec![
            ("", "Today"),
            ("2027-03-31", "2027-03-31"),
            ("2026-12-31", "2026-12-31")
        ]
    );
}

#[test]
fn a_future_or_malformed_date_is_a_field_error() {
    let db = Db::open_in_memory().unwrap();
    for bad in ["2027-07-01", "yesterday"] {
        let e = screen(&db, Some(bad), "CAD").unwrap_err();
        assert_eq!(e.field.as_deref(), Some("date"));
    }
    let e = screen(&db, None, "EUR").unwrap_err();
    assert_eq!(e.field.as_deref(), Some("display_currency"));
}

#[test]
fn a_missing_rate_gives_the_dashboards_wording_and_no_rows_but_keeps_the_dates() {
    let mut db = Db::open_in_memory().unwrap();
    let cash = account(&mut db, "Chequing", "Cash", Currency::CAD);
    let us = account(&mut db, "US Chequing", "Cash", Currency::USD);
    plain(&mut db, &cash, "2026-12-31", PartKind::Cash, cad(dec!(500)));
    checkin(&mut db, "2026-12-31");
    plain(&mut db, &us, "2027-03-31", PartKind::Cash, usd(dec!(100)));
    let s = screen(&db, None, "CAD").unwrap();
    assert_eq!(
        s.missing_rate.as_deref(),
        Some("No USD to CAD rate on or before 2027-06-30.")
    );
    assert!(s.rows.is_empty());
    assert!(s.net_worth.is_none());
    // The snapshot from before the USD account can still be picked.
    assert_eq!(s.dates.len(), 2);
    let past = screen(&db, Some("2026-12-31"), "CAD").unwrap();
    assert_eq!(past.missing_rate, None);
    assert_eq!(amount_of(&past, "Cash"), dec!(500));
}

#[test]
fn not_split_shows_only_beside_a_class_below() {
    let mut db = Db::open_in_memory().unwrap();
    let mut a = Account::new("Brokerage RRSP", type_id(&db, "Investment"), Currency::CAD);
    a.asset_class_id = Some(class(&db, "Equities").id);
    db.write(|w| w.create_account(&a)).unwrap();
    let e = Entry::new(
        &a,
        d("2027-03-31"),
        vec![
            EntryPart::new(PartKind::Cash, cad(dec!(2000))),
            EntryPart::new(PartKind::Invested, cad(dec!(48000))),
        ],
    );
    db.write(|w| w.save_entry(&e)).unwrap();
    let s = screen(&db, None, "CAD").unwrap();
    assert_eq!(amount_of(&s, "Equities"), dec!(48000));
    assert_eq!(amount_of(&s, "Cash"), dec!(2000));
    // Alone, it would only repeat Equities, so it is left out.
    assert!(s.rows.iter().all(|l| l.depth == 0));
    assert_eq!(
        parts_of(&s, "Equities"),
        vec![("Brokerage RRSP".to_string(), dec!(48000))]
    );
    assert_adds_up(&s);
    let mut us = Account::new("US fund", type_id(&db, "Investment"), Currency::CAD);
    us.asset_class_id = Some(class(&db, "US equity").id);
    db.write(|w| w.create_account(&us)).unwrap();
    plain(
        &mut db,
        &us,
        "2027-03-31",
        PartKind::Invested,
        cad(dec!(12000)),
    );
    let s = screen(&db, None, "CAD").unwrap();
    let child = s.rows.iter().find(|l| l.label == "(not split)").unwrap();
    assert_eq!(child.depth, 1);
    assert_eq!(child.parent_label.as_deref(), Some("Equities"));
    assert_eq!(child.amount.amount, "48000");
    assert_eq!(child.share_text.as_deref(), Some("80.0%"));
    assert!(!s.has_unclassified);
    assert_adds_up(&s);
}

#[test]
fn a_negative_class_has_a_negative_share_and_its_children_none() {
    let mut db = Db::open_in_memory().unwrap();
    let cash = account(&mut db, "Chequing", "Cash", Currency::CAD);
    let house = account(&mut db, "12 Main St.", "Property", Currency::CAD);
    let mortgage = account(&mut db, "Mortgage", "Mortgage", Currency::CAD);
    plain(
        &mut db,
        &cash,
        "2027-03-31",
        PartKind::Cash,
        cad(dec!(1000)),
    );
    plain(
        &mut db,
        &house,
        "2027-03-31",
        PartKind::Other,
        cad(dec!(100)),
    );
    plain(
        &mut db,
        &mortgage,
        "2027-03-31",
        PartKind::Other,
        cad(dec!(400)),
    );
    let s = screen(&db, None, "CAD").unwrap();
    assert_eq!(s.net_worth.as_ref().unwrap().amount, "700");
    let re = s.rows.iter().find(|l| l.label == "Real estate").unwrap();
    assert_eq!(re.amount.amount, "-300");
    assert_eq!(re.share_text.as_deref(), Some("-42.9%"));
    // With a zero or negative parent, a second-level share is not shown.
    for l in s
        .rows
        .iter()
        .filter(|l| l.parent_label.as_deref() == Some("Real estate"))
    {
        assert_eq!(l.share, None);
    }
    assert_adds_up(&s);
}

#[test]
fn an_empty_database_has_no_rows() {
    let db = Db::open_in_memory().unwrap();
    let s = screen(&db, None, "CAD").unwrap();
    assert!(s.rows.is_empty());
    assert_eq!(s.net_worth.as_ref().unwrap().amount, "0");
    assert!(!s.has_unclassified);
}

/// The parts of a line as "account/holding amount", in the order shown.
fn parts_of(s: &AllocationScreen, label: &str) -> Vec<(String, Decimal)> {
    let line = s
        .rows
        .iter()
        .find(|l| l.label == label)
        .unwrap_or_else(|| panic!("no row {label}"));
    line.parts
        .iter()
        .map(|p| {
            let name = match &p.holding {
                Some(h) => format!("{}/{h}", p.account),
                None => p.account.clone(),
            };
            (name, p.amount.amount.parse().unwrap())
        })
        .collect()
}

fn assert_parts_add_up(s: &AllocationScreen) {
    for line in &s.rows {
        let sum: Decimal = line
            .parts
            .iter()
            .map(|p| p.amount.amount.parse::<Decimal>().unwrap())
            .sum();
        assert_eq!(sum.to_string(), line.amount.amount, "{}", line.label);
    }
}

#[test]
fn each_line_lists_the_accounts_and_holdings_behind_it() {
    let db = brokerage();
    let s = screen(&db, None, "CAD").unwrap();
    assert_eq!(
        parts_of(&s, "US equity"),
        vec![("Brokerage TFSA/EXA".to_string(), dec!(14000))]
    );
    // A top-level class counts the classes below it.
    assert_eq!(
        parts_of(&s, "Equities"),
        vec![
            ("Brokerage TFSA/EXA".to_string(), dec!(14000)),
            ("Brokerage TFSA/EXC".to_string(), dec!(4000)),
        ]
    );
    assert_eq!(
        parts_of(&s, "Cash"),
        vec![
            ("Brokerage TFSA/CAD cash".to_string(), dec!(1000)),
            ("Brokerage TFSA/USD cash".to_string(), dec!(700)),
        ]
    );
    assert_parts_add_up(&s);
}

#[test]
fn unclassified_and_not_split_list_their_own_accounts() {
    let mut db = brokerage();
    let loose = account(&mut db, "Loose", "Investment", Currency::CAD);
    plain(
        &mut db,
        &loose,
        "2027-03-31",
        PartKind::Invested,
        Money::new(dec!(300), Currency::CAD),
    );
    let mut direct = Account::new("Direct", type_id(&db, "Investment"), Currency::CAD);
    direct.asset_class_id = Some(class(&db, "Equities").id);
    db.write(|w| w.create_account(&direct)).unwrap();
    plain(
        &mut db,
        &direct,
        "2027-03-31",
        PartKind::Invested,
        Money::new(dec!(200), Currency::CAD),
    );
    let mut small = Account::new("alpha", type_id(&db, "Investment"), Currency::CAD);
    small.asset_class_id = direct.asset_class_id;
    db.write(|w| w.create_account(&small)).unwrap();
    plain(
        &mut db,
        &small,
        "2027-03-31",
        PartKind::Invested,
        Money::new(dec!(50), Currency::CAD),
    );
    let s = screen(&db, None, "CAD").unwrap();
    assert_eq!(
        parts_of(&s, "Unclassified"),
        vec![("Loose".to_string(), dec!(300))]
    );
    assert_eq!(
        parts_of(&s, "(not split)"),
        vec![
            ("alpha".to_string(), dec!(50)),
            ("Direct".to_string(), dec!(200)),
        ]
    );
    // By account name, then largest first within an account.
    assert_eq!(
        parts_of(&s, "Equities"),
        vec![
            ("alpha".to_string(), dec!(50)),
            ("Brokerage TFSA/EXA".to_string(), dec!(14000)),
            ("Brokerage TFSA/EXC".to_string(), dec!(4000)),
            ("Direct".to_string(), dec!(200)),
        ]
    );
    assert_parts_add_up(&s);
}

#[test]
fn an_accounts_parts_are_ordered_by_value_not_by_ticker() {
    let mut db = brokerage();
    let other = account(&mut db, "Aardvark", "Investment", Currency::CAD);
    let small = make_security(
        &mut db,
        SecurityKind::Invested,
        "AAA",
        Currency::CAD,
        "Canadian equity",
    );
    let large = make_security(
        &mut db,
        SecurityKind::Invested,
        "ZZZ",
        Currency::CAD,
        "Canadian equity",
    );
    holdings(
        &mut db,
        &other,
        "2027-03-31",
        vec![holding(&small, dec!(10)), holding(&large, dec!(20))],
    );
    let s = screen(&db, None, "CAD").unwrap();
    assert_eq!(
        parts_of(&s, "Canadian equity"),
        vec![
            ("Aardvark/ZZZ".to_string(), dec!(20)),
            ("Aardvark/AAA".to_string(), dec!(10)),
            ("Brokerage TFSA/EXC".to_string(), dec!(4000)),
        ]
    );
}

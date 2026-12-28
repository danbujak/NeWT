//! Spec 018: allocation as of a date, and the comparison with targets.
//! All data is made up.

mod support;

use newt_core::calc::{
    Allocation, AllocationClass, Ledger, TargetComparison, compare_with_targets,
};
use newt_core::model::*;
use newt_core::{Currency, Db, Error, Money, Ownership, Queries};
use rust_decimal::{Decimal, dec};
use support::fixture::*;
use support::holdings::*;

fn cad(amount: Decimal) -> Money {
    Money::new(amount, Currency::CAD)
}

fn account(db: &mut Db, name: &str, type_name: &str, currency: Currency) -> Account {
    let a = Account::new(name, type_id(db, type_name), currency);
    db.write(|w| w.create_account(&a)).unwrap();
    a
}

fn plain(db: &mut Db, a: &Account, date: &str, parts: Vec<(PartKind, Money)>) {
    let e = Entry::new(
        a,
        d(date),
        parts
            .into_iter()
            .map(|(k, m)| EntryPart::new(k, m))
            .collect(),
    );
    db.write(|w| w.save_entry(&e)).unwrap();
}

fn with_holdings(db: &mut Db, a: &Account, date: &str, holdings: Vec<Holding>) {
    let mut e = Entry::new(a, d(date), Vec::new());
    e.holdings = holdings;
    db.write(|w| w.save_entry(&e)).unwrap();
}

fn rate(db: &mut Db, date: &str, r: Decimal) {
    db.write(|w| {
        w.save_fx_rate(&FxRate::new(
            d(date),
            Currency::USD,
            Currency::CAD,
            r,
            FxSource::Manual,
        ))
    })
    .unwrap();
}

fn allocation(db: &Db, date: &str) -> Allocation {
    Ledger::load(db)
        .unwrap()
        .allocation(d(date), Currency::CAD)
        .unwrap()
}

fn name_of(db: &Db, c: AllocationClass) -> String {
    match c {
        AllocationClass::Class(id) => {
            db.asset_classes()
                .unwrap()
                .into_iter()
                .find(|x| x.id == id)
                .unwrap()
                .name
        }
        AllocationClass::NotSplit(id) => {
            format!("{} (not split)", name_of(db, AllocationClass::Class(id)))
        }
        AllocationClass::Unclassified => "Unclassified".into(),
    }
}

/// Every class amount, top level and second level, by name.
fn amounts(db: &Db, a: &Allocation) -> Vec<(String, Decimal)> {
    let mut out = Vec::new();
    for row in &a.rows {
        out.push((name_of(db, row.top.class), row.top.amount.amount));
        for c in &row.children {
            out.push((name_of(db, c.class), c.amount.amount));
        }
    }
    out
}

fn amount(db: &Db, a: &Allocation, name: &str) -> Decimal {
    amounts(db, a)
        .into_iter()
        .find(|(n, _)| n == name)
        .map_or(Decimal::ZERO, |(_, v)| v)
}

fn assert_adds_up(a: &Allocation) {
    let sum: Decimal = a.rows.iter().map(|r| r.top.amount.amount).sum();
    assert_eq!(sum, a.net_worth.amount);
    for row in &a.rows {
        if !row.children.is_empty() {
            let kids: Decimal = row.children.iter().map(|c| c.amount.amount).sum();
            assert_eq!(
                kids, row.top.amount.amount,
                "children add up to their parent"
            );
        }
    }
}

#[test]
fn a_brokerage_account_with_holdings_splits_by_class() {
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
    rate(&mut db, "2027-03-31", dec!(1.4000));
    with_holdings(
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
    let alloc = allocation(&db, "2027-03-31");
    assert_eq!(alloc.net_worth, cad(dec!(19700)));
    assert_eq!(amount(&db, &alloc, "Canadian equity"), dec!(4000));
    assert_eq!(amount(&db, &alloc, "US equity"), dec!(14000));
    assert_eq!(amount(&db, &alloc, "Cash"), dec!(1700));
    assert_eq!(amount(&db, &alloc, "Equities"), dec!(18000));
    assert_adds_up(&alloc);

    // A money market fund counts as cash.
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
    let alloc = allocation(&db, "2027-03-31");
    assert_eq!(amount(&db, &alloc, "Cash"), dec!(3700));
    assert_adds_up(&alloc);
}

#[test]
fn real_estate_counts_as_equity_in_the_property() {
    let mut db = Db::open_in_memory().unwrap();
    let house = account(&mut db, "12 Main St.", "Property", Currency::CAD);
    let mortgage = account(&mut db, "Mortgage", "Mortgage", Currency::CAD);
    for (acct, value) in [(&house, dec!(800000)), (&mortgage, dec!(300000))] {
        let mut e = Entry::new(
            acct,
            d("2027-03-31"),
            vec![EntryPart::new(PartKind::Other, cad(value))],
        );
        e.ownership = Ownership::new(dec!(0.5)).unwrap();
        db.write(|w| w.save_entry(&e)).unwrap();
    }
    let alloc = allocation(&db, "2027-03-31");
    assert_eq!(amount(&db, &alloc, "Real estate"), dec!(250000));
    assert_eq!(alloc.net_worth, cad(dec!(250000)));
    assert_adds_up(&alloc);
}

#[test]
fn before_holdings_were_recorded_cash_counts_as_cash_and_the_rest_is_unclassified() {
    let mut db = Db::open_in_memory().unwrap();
    let a = account(&mut db, "Brokerage RRSP", "Investment", Currency::CAD);
    ensure_cash(&mut db, Currency::CAD);
    plain(
        &mut db,
        &a,
        "2025-06-30",
        vec![
            (PartKind::Cash, cad(dec!(2000))),
            (PartKind::Invested, cad(dec!(48000))),
        ],
    );
    let alloc = allocation(&db, "2025-06-30");
    assert_eq!(amount(&db, &alloc, "Cash"), dec!(2000));
    assert_eq!(amount(&db, &alloc, "Unclassified"), dec!(48000));
    assert_adds_up(&alloc);
    // Given the class Equities, the rest goes there, "(not split)"; the cash
    // stays in Cash.
    let equities = class(&db, "Equities");
    db.write(|w| {
        w.update_account(&Account {
            asset_class_id: Some(equities.id),
            ..a.clone()
        })
    })
    .unwrap();
    let alloc = allocation(&db, "2025-06-30");
    assert_eq!(amount(&db, &alloc, "Equities"), dec!(48000));
    assert_eq!(amount(&db, &alloc, "Equities (not split)"), dec!(48000));
    assert_eq!(amount(&db, &alloc, "Cash"), dec!(2000));
    assert_eq!(amount(&db, &alloc, "Unclassified"), dec!(0));
    assert_adds_up(&alloc);
}

#[test]
fn classify_by_holdings_off_keeps_the_account_in_one_class() {
    let mut db = Db::open_in_memory().unwrap();
    let a = account(&mut db, "Speculative", "Investment", Currency::CAD);
    let fund = make_security(
        &mut db,
        SecurityKind::Invested,
        "EXC",
        Currency::CAD,
        "Canadian equity",
    );
    let other = class(&db, "Other");
    db.write(|w| {
        w.update_account(&Account {
            asset_class_id: Some(other.id),
            classify_by_holdings: false,
            ..a.clone()
        })
    })
    .unwrap();
    with_holdings(&mut db, &a, "2027-03-31", vec![holding(&fund, dec!(1000))]);
    let alloc = allocation(&db, "2027-03-31");
    assert_eq!(amount(&db, &alloc, "Other"), dec!(1000));
    assert_eq!(amount(&db, &alloc, "Canadian equity"), dec!(0));
}

#[test]
fn holdings_that_cancel_out_split_correctly() {
    let mut db = Db::open_in_memory().unwrap();
    let a = account(&mut db, "Margin account", "Investment", Currency::CAD);
    let fund = make_security(
        &mut db,
        SecurityKind::CashLike,
        "EXMM",
        Currency::CAD,
        "Fixed income",
    );
    let cash = ensure_cash(&mut db, Currency::CAD);
    // Cash -1,000 beside a 1,000 cash-like fund: the cash part is zero.
    with_holdings(
        &mut db,
        &a,
        "2027-03-31",
        vec![holding(&cash, dec!(-1000)), holding(&fund, dec!(1000))],
    );
    let alloc = allocation(&db, "2027-03-31");
    assert_eq!(alloc.net_worth, cad(dec!(0)));
    // The fund is cash-like, so it is cash whatever its class: both count in
    // Cash, each listed with its own amount.
    let mut in_cash: Vec<Decimal> = alloc.sources.iter().map(|s| s.amount.amount).collect();
    in_cash.sort();
    assert_eq!(in_cash, [dec!(-1000), dec!(1000)]);
    assert_eq!(amount(&db, &alloc, "Cash"), dec!(0));
    assert_eq!(amount(&db, &alloc, "Fixed income"), dec!(0));
    assert_adds_up(&alloc);
}

#[test]
fn a_three_way_split_at_an_awkward_rate_still_adds_up_exactly() {
    let mut db = Db::open_in_memory().unwrap();
    let a = account(&mut db, "Brokerage", "Investment", Currency::USD);
    let s1 = make_security(
        &mut db,
        SecurityKind::Invested,
        "AAA",
        Currency::USD,
        "US equity",
    );
    let s2 = make_security(
        &mut db,
        SecurityKind::Invested,
        "BBB",
        Currency::USD,
        "Canadian equity",
    );
    let s3 = make_security(
        &mut db,
        SecurityKind::Invested,
        "CCC",
        Currency::USD,
        "Fixed income",
    );
    // Only CAD -> USD is stored, so USD -> CAD is its 28-digit inverse.
    db.write(|w| {
        w.save_fx_rate(&FxRate::new(
            d("2027-03-31"),
            Currency::CAD,
            Currency::USD,
            dec!(0.7),
            FxSource::Manual,
        ))
    })
    .unwrap();
    let mut e = Entry::new(&a, d("2027-03-31"), Vec::new());
    e.ownership = Ownership::new(dec!(0.3333)).unwrap();
    e.holdings = vec![
        holding(&s1, dec!(100.01)),
        holding(&s2, dec!(200.03)),
        holding(&s3, dec!(300.07)),
    ];
    db.write(|w| w.save_entry(&e)).unwrap();
    let alloc = allocation(&db, "2027-03-31");
    assert_adds_up(&alloc);
    let ledger = Ledger::load(&db).unwrap();
    assert_eq!(
        alloc.net_worth,
        ledger
            .net_worth(d("2027-03-31"), Currency::CAD)
            .unwrap()
            .net_worth
    );
}

#[test]
fn allocation_adds_up_to_net_worth_on_every_date() {
    let mut f = fixture();
    // The fixture ledger plus holdings on the brokerage from October on.
    let exa = make_security(
        &mut f.db,
        SecurityKind::Invested,
        "EXA",
        Currency::USD,
        "US equity",
    );
    let usd = ensure_cash(&mut f.db, Currency::USD);
    let mut e = Entry::new(&f.broker, d("2026-10-31"), Vec::new());
    e.holdings = vec![holding(&exa, dec!(950)), holding(&usd, dec!(120))];
    f.db.write(|w| w.save_entry(&e)).unwrap();
    rate(&mut f.db, "2026-10-31", dec!(1.35));
    let ledger = Ledger::load(&f.db).unwrap();
    for date in ["2026-09-30", "2026-10-15", "2026-10-31", "2026-12-20"] {
        for currency in [Currency::CAD, Currency::USD] {
            let alloc = ledger.allocation(d(date), currency).unwrap();
            let sum: Decimal = alloc.rows.iter().map(|r| r.top.amount.amount).sum();
            assert_eq!(sum, alloc.net_worth.amount, "{date} {currency}");
        }
    }
    // The fixture's house is a Property, so it is in Real estate.
    let alloc = ledger.allocation(d("2026-09-30"), Currency::CAD).unwrap();
    assert_eq!(amount(&f.db, &alloc, "Real estate"), dec!(300000));
}

#[test]
fn a_missing_fx_rate_is_reported_not_guessed() {
    let mut db = Db::open_in_memory().unwrap();
    let a = account(&mut db, "US account", "Cash", Currency::USD);
    plain(
        &mut db,
        &a,
        "2027-03-31",
        vec![(PartKind::Cash, Money::new(dec!(10), Currency::USD))],
    );
    let err = Ledger::load(&db)
        .unwrap()
        .allocation(d("2027-03-31"), Currency::CAD)
        .unwrap_err();
    assert!(matches!(err, Error::MissingFxRates { .. }), "{err:?}");
}

#[test]
fn the_copy_made_by_balance_unchanged_has_the_same_allocation() {
    let mut db = Db::open_in_memory().unwrap();
    let a = account(&mut db, "Brokerage", "Investment", Currency::CAD);
    let exc = make_security(
        &mut db,
        SecurityKind::Invested,
        "EXC",
        Currency::CAD,
        "Canadian equity",
    );
    let cash = ensure_cash(&mut db, Currency::CAD);
    with_holdings(
        &mut db,
        &a,
        "2027-03-31",
        vec![holding(&exc, dec!(4000)), holding(&cash, dec!(1000))],
    );
    let first = allocation(&db, "2027-03-31");
    // Copy as Balance unchanged does: same holdings, new IDs, parts derived.
    let mut copy = Entry::new(&a, d("2027-06-30"), Vec::new());
    copy.holdings = db
        .entry_on(a.id, d("2027-03-31"))
        .unwrap()
        .unwrap()
        .holdings
        .into_iter()
        .map(|h| Holding {
            id: newt_core::ids::HoldingId::new(),
            ..h
        })
        .collect();
    db.write(|w| w.save_entry(&copy)).unwrap();
    let second = allocation(&db, "2027-06-30");
    assert_eq!(amounts(&db, &first), amounts(&db, &second));
}

// ---------------------------------------------------------------------------
// Against targets.

fn nw_million(db: &mut Db) {
    let broker = account(db, "Brokerage", "Investment", Currency::CAD);
    let us = make_security(
        db,
        SecurityKind::Invested,
        "EXA",
        Currency::CAD,
        "US equity",
    );
    let ca = make_security(
        db,
        SecurityKind::Invested,
        "EXC",
        Currency::CAD,
        "Canadian equity",
    );
    let intl = make_security(
        db,
        SecurityKind::Invested,
        "EXI",
        Currency::CAD,
        "International equity",
    );
    with_holdings(
        db,
        &broker,
        "2027-03-31",
        vec![
            holding(&us, dec!(420000)),
            holding(&ca, dec!(175000)),
            holding(&intl, dec!(105000)),
        ],
    );
    let house = account(db, "12 Main St.", "Property", Currency::CAD);
    plain(
        db,
        &house,
        "2027-03-31",
        vec![(PartKind::Other, cad(dec!(200000)))],
    );
    let bank = account(db, "Chequing", "Cash", Currency::CAD);
    plain(
        db,
        &bank,
        "2027-03-31",
        vec![(PartKind::Cash, cad(dec!(100000)))],
    );
}

fn target_set(db: &Db) -> TargetSet {
    let l = |name: &str, share: Decimal| {
        TargetLine::new(class(db, name).id, Share::new(share).unwrap())
    };
    TargetSet::new(
        d("2027-01-01"),
        vec![
            l("Equities", dec!(0.75)),
            l("Real estate", dec!(0.15)),
            l("Cash", dec!(0.10)),
            l("US equity", dec!(0.65)),
            l("Canadian equity", dec!(0.25)),
            l("International equity", dec!(0.10)),
        ],
    )
}

#[test]
fn compared_with_the_targets_in_force() {
    let mut db = Db::open_in_memory().unwrap();
    nw_million(&mut db);
    let set = target_set(&db);
    db.write(|w| w.save_target_set(&set)).unwrap();
    let alloc = allocation(&db, "2027-03-31");
    assert_eq!(alloc.net_worth, cad(dec!(1000000)));
    let in_force = db.target_set_in_force(d("2027-03-31")).unwrap();
    let cmp = compare_with_targets(&alloc, in_force.as_ref());
    let row = |name: &str| {
        let id = class(&db, name).id;
        cmp.lines.iter().find(|l| l.class == id).unwrap().clone()
    };
    let eq = row("Equities");
    assert_eq!(eq.level, 1);
    assert_eq!(eq.actual_share, Some(dec!(0.7)));
    assert_eq!(eq.target_amount, Some(cad(dec!(750000))));
    assert_eq!(eq.to_move, Some(cad(dec!(50000))));
    assert_eq!(row("Real estate").to_move, Some(cad(dec!(-50000))));
    assert_eq!(row("Cash").to_move, Some(cad(dec!(0))));
    let us = row("US equity");
    assert_eq!(us.level, 2);
    assert_eq!(us.actual_share, Some(dec!(0.6)));
    // Of what the parent holds (700,000), not its target (750,000).
    assert_eq!(us.target_amount, Some(cad(dec!(455000))));
    assert_eq!(us.to_move, Some(cad(dec!(35000))));
    assert_eq!(row("Canadian equity").to_move, Some(cad(dec!(0))));
    let intl = row("International equity");
    assert_eq!(intl.actual_share, Some(dec!(0.15)));
    assert_eq!(intl.target_amount, Some(cad(dec!(70000))));
    assert_eq!(intl.to_move, Some(cad(dec!(-35000))));
    // The children's moves only rearrange what the parent holds.
    assert_eq!(
        us.to_move.unwrap().amount
            + row("Canadian equity").to_move.unwrap().amount
            + intl.to_move.unwrap().amount,
        dec!(0)
    );
    // Before the first set, and with none, there is nothing to compare.
    assert_eq!(
        compare_with_targets(&alloc, None),
        TargetComparison::default()
    );
    assert!(db.target_set_in_force(d("2026-12-31")).unwrap().is_none());
}

#[test]
fn a_target_with_no_value_still_shows_and_a_zero_base_has_no_shares() {
    let mut db = Db::open_in_memory().unwrap();
    let bank = account(&mut db, "Chequing", "Cash", Currency::CAD);
    plain(
        &mut db,
        &bank,
        "2027-03-31",
        vec![(PartKind::Cash, cad(dec!(1000)))],
    );
    let l = |name: &str, share: Decimal| {
        TargetLine::new(class(&db, name).id, Share::new(share).unwrap())
    };
    let set = TargetSet::new(
        d("2027-01-01"),
        vec![l("Equities", dec!(0.5)), l("Cash", dec!(0.5))],
    );
    let alloc = allocation(&db, "2027-03-31");
    let cmp = compare_with_targets(&alloc, Some(&set));
    let equities = cmp
        .lines
        .iter()
        .find(|r| r.class == class(&db, "Equities").id)
        .unwrap();
    assert_eq!(equities.actual_amount, cad(dec!(0)));
    assert_eq!(equities.to_move, Some(cad(dec!(500))));
    // A negative net worth has no shares or amounts to move.
    let loan = account(&mut db, "Example Loan", "Loan", Currency::CAD);
    plain(
        &mut db,
        &loan,
        "2027-03-31",
        vec![(PartKind::Other, cad(dec!(5000)))],
    );
    let alloc = allocation(&db, "2027-03-31");
    assert!(alloc.net_worth.amount < Decimal::ZERO);
    let cmp = compare_with_targets(&alloc, Some(&set));
    assert!(
        cmp.lines
            .iter()
            .all(|r| r.actual_share.is_none() && r.to_move.is_none())
    );
    assert_adds_up(&alloc);
}

#[test]
fn holdings_that_cancel_out_need_no_fx_rate() {
    let mut db = Db::open_in_memory().unwrap();
    let a = account(&mut db, "US margin", "Investment", Currency::USD);
    let fund = make_security(
        &mut db,
        SecurityKind::CashLike,
        "EXMM",
        Currency::USD,
        "Cash",
    );
    let cash = ensure_cash(&mut db, Currency::USD);
    with_holdings(
        &mut db,
        &a,
        "2027-03-31",
        vec![holding(&cash, dec!(-500)), holding(&fund, dec!(500))],
    );
    let alloc = allocation(&db, "2027-03-31");
    assert_eq!(alloc.net_worth, cad(dec!(0)));
}

#[test]
fn a_child_of_an_over_target_parent_agrees_with_its_percentage() {
    let mut db = Db::open_in_memory().unwrap();
    nw_million(&mut db);
    let l = |db: &Db, name: &str, share: Decimal| {
        TargetLine::new(class(db, name).id, Share::new(share).unwrap())
    };
    // Equities hold 700,000 against a target of 500,000. US equity holds
    // 420,000 of it: 60% against 70%, so it reads buy although the parent
    // reads sell.
    let set = TargetSet::new(
        d("2027-01-01"),
        vec![
            l(&db, "Equities", dec!(0.5)),
            l(&db, "Cash", dec!(0.5)),
            l(&db, "US equity", dec!(0.7)),
            l(&db, "Canadian equity", dec!(0.3)),
        ],
    );
    let alloc = allocation(&db, "2027-03-31");
    let cmp = compare_with_targets(&alloc, Some(&set));
    let id = class(&db, "US equity").id;
    let us = cmp.lines.iter().find(|r| r.class == id).unwrap();
    assert_eq!(us.actual_share, Some(dec!(0.6)));
    assert_eq!(us.target_amount, Some(cad(dec!(490000))));
    assert_eq!(us.to_move, Some(cad(dec!(70000))));
}

#[test]
fn a_child_has_a_target_under_a_parent_that_holds_nothing() {
    let mut db = Db::open_in_memory().unwrap();
    let bank = account(&mut db, "Chequing", "Cash", Currency::CAD);
    plain(
        &mut db,
        &bank,
        "2027-03-31",
        vec![(PartKind::Cash, cad(dec!(1000)))],
    );
    let l = |name: &str, share: Decimal| {
        TargetLine::new(class(&db, name).id, Share::new(share).unwrap())
    };
    let set = TargetSet::new(
        d("2027-01-01"),
        vec![
            l("Equities", dec!(0.5)),
            l("Cash", dec!(0.5)),
            l("US equity", dec!(1)),
        ],
    );
    let cmp = compare_with_targets(&allocation(&db, "2027-03-31"), Some(&set));
    let id = class(&db, "US equity").id;
    let us = cmp.lines.iter().find(|r| r.class == id).unwrap();
    assert_eq!(us.actual_share, None);
    assert_eq!(us.to_move, Some(cad(dec!(500))));
}

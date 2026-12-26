//! Spec 018: merging one account into another. All data is made up.

mod support;

use newt_core::calc::Ledger;
use newt_core::merge::{find_account, merge_accounts};
use newt_core::model::*;
use newt_core::{Currency, Db, Money, Ownership, Queries};
use rust_decimal::{Decimal, dec};
use support::fixture::{d, type_id};
use support::holdings::*;

fn usd(amount: Decimal) -> Money {
    Money::new(amount, Currency::USD)
}

fn account(db: &mut Db, name: &str, type_name: &str) -> Account {
    let a = Account::new(name, type_id(db, type_name), Currency::USD);
    db.write(|w| w.create_account(&a)).unwrap();
    a
}

fn put(db: &mut Db, a: &Account, date: &str, parts: &[(PartKind, Decimal)]) -> Entry {
    let e = Entry::new(
        a,
        d(date),
        parts
            .iter()
            .map(|(k, v)| EntryPart::new(*k, usd(*v)))
            .collect(),
    );
    db.write(|w| w.save_entry(&e)).unwrap();
    e
}

fn rates(db: &mut Db) {
    db.write(|w| {
        w.save_fx_rate(&FxRate::new(
            d("2024-01-01"),
            Currency::USD,
            Currency::CAD,
            dec!(1.35),
            FxSource::Manual,
        ))
    })
    .unwrap();
}

/// "Crypto" and "Crypto cash", as in spec 017's example.
fn crypto() -> (Db, Account, Account) {
    let mut db = Db::open_in_memory().unwrap();
    rates(&mut db);
    let main = account(&mut db, "Crypto", "Investment");
    let cash = account(&mut db, "Crypto cash", "Cash");
    put(
        &mut db,
        &main,
        "2025-01-01",
        &[(PartKind::Invested, dec!(10000))],
    );
    put(
        &mut db,
        &main,
        "2025-07-01",
        &[(PartKind::Invested, dec!(12000))],
    );
    put(&mut db, &cash, "2025-01-01", &[(PartKind::Cash, dec!(500))]);
    put(&mut db, &cash, "2025-04-01", &[(PartKind::Cash, dec!(800))]);
    let checkin = Checkin::new(d("2025-04-01"));
    db.write(|w| w.create_checkin(&checkin)).unwrap();
    (db, main, cash)
}

fn parts_on(db: &Db, a: &Account, date: &str) -> Vec<(PartKind, Decimal)> {
    let mut p: Vec<_> = db
        .entry_on(a.id, d(date))
        .unwrap()
        .unwrap_or_else(|| panic!("no entry on {date}"))
        .parts
        .into_iter()
        .map(|p| (p.kind, p.value.amount))
        .collect();
    p.sort();
    p
}

fn worth(db: &Db, date: &str, currency: Currency) -> Decimal {
    Ledger::load(db)
        .unwrap()
        .net_worth(d(date), currency)
        .unwrap()
        .net_worth
        .amount
}

#[test]
fn merging_a_cash_account_follows_the_worked_example() {
    let (mut db, main, cash) = crypto();
    let dates = [
        "2025-01-01",
        "2025-03-01",
        "2025-04-01",
        "2025-06-01",
        "2025-07-01",
        "2026-01-01",
    ];
    let before: Vec<(Decimal, Decimal)> = dates
        .iter()
        .map(|dt| (worth(&db, dt, Currency::USD), worth(&db, dt, Currency::CAD)))
        .collect();
    db.write(|w| {
        w.create_annotation(&Annotation::new(
            d("2025-02-01"),
            Some(cash.id),
            "Moved cash",
        ))
    })
    .unwrap();
    let report = db.write(|w| merge_accounts(w, cash.id, main.id)).unwrap();

    assert_eq!(
        parts_on(&db, &main, "2025-01-01"),
        vec![
            (PartKind::Cash, dec!(500)),
            (PartKind::Invested, dec!(10000))
        ]
    );
    assert_eq!(
        parts_on(&db, &main, "2025-04-01"),
        vec![
            (PartKind::Cash, dec!(800)),
            (PartKind::Invested, dec!(10000))
        ]
    );
    assert_eq!(
        parts_on(&db, &main, "2025-07-01"),
        vec![
            (PartKind::Cash, dec!(800)),
            (PartKind::Invested, dec!(12000))
        ]
    );
    // Net worth is the same on every date.
    let after: Vec<(Decimal, Decimal)> = dates
        .iter()
        .map(|dt| (worth(&db, dt, Currency::USD), worth(&db, dt, Currency::CAD)))
        .collect();
    assert_eq!(before, after);
    // The source is gone, with its entries; its note moved; the marker is set.
    assert!(db.account(cash.id).is_err());
    assert_eq!(db.entries_for_account(cash.id).unwrap().len(), 0);
    let notes = db.annotations().unwrap();
    assert_eq!(notes[0].account_id, Some(main.id));
    assert_eq!(
        db.setting("accounts_merged").unwrap().as_deref(),
        Some("true")
    );
    assert_eq!(report.dates.len(), 3);
    assert_eq!(
        (
            report.entries_added,
            report.entries_updated,
            report.entries_deleted
        ),
        (1, 2, 2)
    );
    assert!(!report.target_has_book_value);
    // The import now refuses to write.
    assert!(newt_core::import::import_is_blocked(&db).unwrap());
    assert!(find_account(&db, "Crypto cash", None, None).is_err());
    assert_eq!(find_account(&db, "Crypto", None, None).unwrap().id, main.id);
}

#[test]
fn a_source_that_closed_part_way_adds_nothing_afterwards() {
    let (mut db, main, cash) = crypto();
    db.write(|w| {
        w.update_account(&Account {
            closed_on: Some(d("2025-05-01")),
            ..cash.clone()
        })
    })
    .unwrap();
    db.write(|w| merge_accounts(w, cash.id, main.id)).unwrap();
    assert_eq!(
        parts_on(&db, &main, "2025-04-01"),
        vec![
            (PartKind::Cash, dec!(800)),
            (PartKind::Invested, dec!(10000))
        ]
    );
    // The closing date got an entry without the cash, so later dates have none.
    assert_eq!(
        parts_on(&db, &main, "2025-05-01"),
        vec![(PartKind::Invested, dec!(10000))]
    );
    assert_eq!(
        parts_on(&db, &main, "2025-07-01"),
        vec![(PartKind::Invested, dec!(12000))]
    );
}

#[test]
fn a_source_that_started_first_gets_its_own_ownership_and_zero_parts_add_nothing() {
    let mut db = Db::open_in_memory().unwrap();
    rates(&mut db);
    let main = account(&mut db, "Crypto", "Investment");
    let cash = account(&mut db, "Crypto cash", "Cash");
    let half = Ownership::new(dec!(0.5)).unwrap();
    for (acct, date, kind, v) in [
        (&cash, "2024-06-01", PartKind::Cash, dec!(100)),
        (&cash, "2024-09-01", PartKind::Cash, dec!(0)),
        (&main, "2025-01-01", PartKind::Invested, dec!(10000)),
    ] {
        let mut e = Entry::new(acct, d(date), vec![EntryPart::new(kind, usd(v))]);
        e.ownership = half;
        db.write(|w| w.save_entry(&e)).unwrap();
    }
    let before = worth(&db, "2025-02-01", Currency::CAD);
    db.write(|w| merge_accounts(w, cash.id, main.id)).unwrap();
    let first = db.entry_on(main.id, d("2024-06-01")).unwrap().unwrap();
    assert_eq!(first.ownership, half);
    assert_eq!(first.parts.len(), 1);
    // The zero cash on 2024-09-01 is not carried into the 2025 entry.
    assert_eq!(
        parts_on(&db, &main, "2025-01-01"),
        vec![(PartKind::Invested, dec!(10000))]
    );
    assert_eq!(worth(&db, "2025-02-01", Currency::CAD), before);
}

#[test]
fn a_targets_book_value_is_kept_and_reported() {
    let mut db = Db::open_in_memory().unwrap();
    rates(&mut db);
    let main = account(&mut db, "Crypto", "Investment");
    let cash = account(&mut db, "Crypto cash", "Cash");
    let mut e = Entry::new(
        &main,
        d("2025-01-01"),
        vec![EntryPart::new(PartKind::Invested, usd(dec!(10000)))],
    );
    e.book_value = Some(dec!(7000));
    db.write(|w| w.save_entry(&e)).unwrap();
    put(&mut db, &cash, "2025-03-01", &[(PartKind::Cash, dec!(500))]);
    let report = db.write(|w| merge_accounts(w, cash.id, main.id)).unwrap();
    assert!(report.target_has_book_value);
    let merged = db.entry_on(main.id, d("2025-03-01")).unwrap().unwrap();
    assert_eq!(merged.book_value, Some(dec!(7000)));
    let original = db.entry_on(main.id, d("2025-01-01")).unwrap().unwrap();
    assert_eq!(original.book_value, Some(dec!(7000)));
}

#[test]
fn notes_checkins_groups_and_account_notes_are_carried_over() {
    let mut db = Db::open_in_memory().unwrap();
    rates(&mut db);
    let group = AccountGroup {
        id: newt_core::ids::AccountGroupId::new(),
        name: "Example group".into(),
        notes: None,
    };
    db.write(|w| w.create_group(&group)).unwrap();
    let main = account(&mut db, "Crypto", "Investment");
    let cash = Account {
        group_id: Some(group.id),
        notes: Some("Cash side".into()),
        ..account(&mut db, "Crypto cash", "Cash")
    };
    db.write(|w| w.update_account(&cash)).unwrap();
    let checkin = Checkin::new(d("2025-03-01"));
    db.write(|w| w.create_checkin(&checkin)).unwrap();
    let mut own = Entry::new(
        &main,
        d("2025-03-01"),
        vec![EntryPart::new(PartKind::Invested, usd(dec!(10)))],
    );
    own.notes = Some("target note".into());
    db.write(|w| w.save_entry(&own)).unwrap();
    let mut src = Entry::new(
        &cash,
        d("2025-03-01"),
        vec![EntryPart::new(PartKind::Cash, usd(dec!(5)))],
    );
    src.notes = Some("source note".into());
    src.checkin_id = Some(checkin.id);
    db.write(|w| w.save_entry(&src)).unwrap();
    let mut lone = Entry::new(
        &cash,
        d("2025-04-01"),
        vec![EntryPart::new(PartKind::Cash, usd(dec!(6)))],
    );
    lone.checkin_id = Some(checkin.id);
    lone.notes = Some("lone".into());
    db.write(|w| w.save_entry(&lone)).unwrap();
    db.write(|w| merge_accounts(w, cash.id, main.id)).unwrap();
    let on = db.entry_on(main.id, d("2025-03-01")).unwrap().unwrap();
    assert_eq!(on.notes.as_deref(), Some("target note / source note"));
    let added = db.entry_on(main.id, d("2025-04-01")).unwrap().unwrap();
    assert_eq!(added.checkin_id, Some(checkin.id));
    assert_eq!(added.notes.as_deref(), Some("lone"));
    let merged = db.account(main.id).unwrap();
    assert_eq!(merged.group_id, Some(group.id));
    assert_eq!(
        merged.notes.as_deref(),
        Some("Merged from Crypto cash: Cash side")
    );
}

#[test]
fn beneficiaries_move_only_to_a_target_without_any() {
    let beneficiary = |name: &str| newt_core::beneficiaries::Beneficiary {
        name: name.into(),
        relationship: "Child".into(),
        percent: dec!(100),
    };
    for target_has_own in [false, true] {
        let (mut db, main, cash) = crypto();
        db.write(|w| {
            w.set_beneficiaries(cash.id, &[beneficiary("Sam Example")])?;
            if target_has_own {
                w.set_beneficiaries(main.id, &[beneficiary("Kit Example")])?;
            }
            Ok(())
        })
        .unwrap();
        db.write(|w| merge_accounts(w, cash.id, main.id)).unwrap();
        let all = newt_core::beneficiaries::all_beneficiaries(&db).unwrap();
        let kept = if target_has_own {
            "Kit Example"
        } else {
            "Sam Example"
        };
        assert_eq!(all.len(), 1);
        assert_eq!(all[&main.id], [beneficiary(kept)]);
    }
}

#[test]
fn refusals_write_nothing() {
    // Different categories.
    let (mut db, main, _) = crypto();
    let loan = account(&mut db, "Example Loan", "Loan");
    put(&mut db, &loan, "2025-01-01", &[(PartKind::Other, dec!(5))]);
    let m = rejected(&mut db, "merge", |w| merge_accounts(w, loan.id, main.id));
    assert!(m.contains("assets"));
    // Itself.
    rejected(&mut db, "merge", |w| merge_accounts(w, main.id, main.id));
    // Ownership differs on a date where both count.
    let (mut db, main, cash) = crypto();
    let mut e = db.entry_on(cash.id, d("2025-01-01")).unwrap().unwrap();
    e.ownership = Ownership::new(dec!(0.5)).unwrap();
    db.write(|w| w.save_entry(&e)).unwrap();
    let m = rejected(&mut db, "merge", |w| merge_accounts(w, cash.id, main.id));
    assert!(m.contains("ownership"));
    // Holdings on either side.
    let (mut db, main, cash) = crypto();
    let fund = make_security(
        &mut db,
        SecurityKind::Invested,
        "EXA",
        Currency::USD,
        "US equity",
    );
    let mut e = Entry::new(&main, d("2025-09-01"), Vec::new());
    e.holdings = vec![holding(&fund, dec!(1))];
    db.write(|w| w.save_entry(&e)).unwrap();
    let m = rejected(&mut db, "merge", |w| merge_accounts(w, cash.id, main.id));
    assert!(m.contains("holdings"));
    // A book value on the source.
    let (mut db, main, cash) = crypto();
    let mut e = db.entry_on(cash.id, d("2025-01-01")).unwrap().unwrap();
    e.book_value = Some(dec!(1));
    db.write(|w| w.save_entry(&e)).unwrap();
    let m = rejected(&mut db, "merge", |w| merge_accounts(w, cash.id, main.id));
    assert!(m.contains("cost basis"));
    // The target closed while the source still counts.
    let (mut db, main, cash) = crypto();
    db.write(|w| {
        w.update_account(&Account {
            closed_on: Some(d("2025-08-01")),
            ..main.clone()
        })
    })
    .unwrap();
    let m = rejected(&mut db, "merge", |w| merge_accounts(w, cash.id, main.id));
    assert!(m.contains("closed"));
    assert!(db.setting("accounts_merged").unwrap().is_none());
}

#[test]
fn a_source_closed_before_the_targets_first_entry_is_ended_on_its_closing_date() {
    let mut db = Db::open_in_memory().unwrap();
    rates(&mut db);
    let main = account(&mut db, "Crypto", "Investment");
    let cash = account(&mut db, "Crypto cash", "Cash");
    put(&mut db, &cash, "2025-01-01", &[(PartKind::Cash, dec!(500))]);
    db.write(|w| {
        w.update_account(&Account {
            closed_on: Some(d("2025-06-01")),
            ..cash.clone()
        })
    })
    .unwrap();
    put(
        &mut db,
        &main,
        "2025-09-01",
        &[(PartKind::Invested, dec!(10000))],
    );
    db.write(|w| merge_accounts(w, cash.id, main.id)).unwrap();
    assert_eq!(
        parts_on(&db, &main, "2025-01-01"),
        vec![(PartKind::Cash, dec!(500))]
    );
    assert_eq!(
        parts_on(&db, &main, "2025-06-01"),
        vec![(PartKind::Cash, dec!(0))]
    );
    assert_eq!(worth(&db, "2025-07-01", Currency::CAD), dec!(0));
}

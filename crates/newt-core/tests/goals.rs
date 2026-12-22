//! Goal buckets and the Goals screen (spec 029), with made-up data.

use chrono::NaiveDate;
use newt_core::goals::{Bucket, Item, assignments, buckets};
use newt_core::merge::merge_accounts;
use newt_core::model::*;
use newt_core::screens::{self, BucketInput, GoalRowKind, ItemKind};
use newt_core::{Currency, Db, Decimal, Money, Ownership, Queries};

fn dec(text: &str) -> Decimal {
    text.parse().unwrap()
}

fn day(text: &str) -> NaiveDate {
    text.parse().unwrap()
}

fn type_id(db: &Db, name: &str) -> newt_core::ids::AccountTypeId {
    db.account_types()
        .unwrap()
        .into_iter()
        .find(|t| t.name == name)
        .unwrap()
        .id
}

fn cash(amount: &str, currency: Currency) -> EntryPart {
    EntryPart::new(PartKind::Cash, Money::new(dec(amount), currency))
}

struct Fixture {
    db: Db,
    fund: Security,
    money_market: Security,
    one: Account,
    two: Account,
    card: Account,
    us_bank: Account,
}

/// A fund held in two accounts, one of them half owned, with cash and a money
/// market fund beside it; a debt; and an account in USD.
fn fixture() -> Fixture {
    let mut db = Db::open_in_memory().unwrap();
    let class = db.asset_classes().unwrap()[0].id;
    let invest = type_id(&db, "Investment");
    let mut one = Account::new("Broker one", invest, Currency::CAD);
    one.institution = Some("Example Broker".into());
    let mut two = Account::new("Broker two", invest, Currency::CAD);
    two.default_ownership = Ownership::new(dec("0.5")).unwrap();
    let card = Account::new("Card", type_id(&db, "Credit card"), Currency::CAD);
    let us_bank = Account::new("US bank", type_id(&db, "Cash"), Currency::USD);
    let fund = Security::new(
        SecurityKind::Invested,
        Some("EXF"),
        "Example Fund",
        Currency::CAD,
        class,
    );
    let money_market = Security::new(
        SecurityKind::CashLike,
        Some("EXMM"),
        "Example Money Market",
        Currency::CAD,
        class,
    );
    let date = day("2026-06-30");
    db.write(|w| {
        for a in [&one, &two, &card, &us_bank] {
            w.create_account(a)?;
        }
        w.create_security(&fund)?;
        w.create_security(&money_market)?;
        let cash_cad = Security::new(
            SecurityKind::Currency,
            None,
            "CAD cash",
            Currency::CAD,
            class,
        );
        w.create_security(&cash_cad)?;
        let cad = cash_cad.id;
        w.save_fx_rate(&FxRate::new(
            date,
            Currency::USD,
            Currency::CAD,
            dec("1.25"),
            FxSource::Manual,
        ))?;
        let mut first = Entry::new(&one, date, vec![]);
        first.holdings = vec![
            Holding::new(fund.id, dec("1000")),
            Holding::new(money_market.id, dec("200")),
            Holding::new(cad, dec("50")),
        ];
        w.save_entry(&first)?;
        let mut second = Entry::new(&two, date, vec![]);
        second.holdings = vec![Holding::new(fund.id, dec("600"))];
        w.save_entry(&second)?;
        w.save_entry(&Entry::new(
            &card,
            date,
            vec![EntryPart::new(
                PartKind::Other,
                Money::new(dec("100"), Currency::CAD),
            )],
        ))?;
        w.save_entry(&Entry::new(
            &us_bank,
            date,
            vec![cash("400", Currency::USD)],
        ))?;
        Ok(())
    })
    .unwrap();
    Fixture {
        db,
        fund,
        money_market,
        one,
        two,
        card,
        us_bank,
    }
}

#[test]
fn the_split_by_item_adds_up_to_net_worth() {
    let f = fixture();
    let ledger = newt_core::Ledger::load(&f.db).unwrap();
    let split = ledger
        .split_by_item(day("2026-12-31"), Currency::CAD)
        .unwrap();
    let of = |item| split.values.get(&item).copied().unwrap_or_default();
    // 1000 in one, plus half of 600 in two.
    assert_eq!(of(Item::Security(f.fund.id)), dec("1300"));
    assert_eq!(of(Item::Security(f.money_market.id)), dec("200"));
    assert_eq!(of(Item::Account(f.one.id)), dec("50"));
    assert_eq!(of(Item::Account(f.two.id)), Decimal::ZERO);
    assert_eq!(of(Item::Account(f.card.id)), dec("-100"));
    assert_eq!(of(Item::Account(f.us_bank.id)), dec("500"));
    let total: Decimal = split.values.values().copied().sum();
    assert_eq!(total, split.valuation.net_worth.amount);
    assert_eq!(total, dec("1950"));
}

fn add(db: &mut Db, name: &str, group: &str) -> String {
    screens::save_bucket(
        db,
        &BucketInput {
            name: name.into(),
            group: group.into(),
            ..Default::default()
        },
    )
    .unwrap()
}

fn names(db: &Db) -> Vec<String> {
    buckets(db).unwrap().into_iter().map(|b| b.name).collect()
}

#[test]
fn the_screen_shows_groups_buckets_and_what_is_left() {
    let mut f = fixture();
    let today = day("2026-12-31");
    let bonds = add(&mut f.db, "Bonds", "Investments");
    let spare = add(&mut f.db, "Spare", "Cash");
    screens::set_item_bucket(
        &mut f.db,
        ItemKind::Security,
        &f.fund.id.to_string(),
        &bonds,
    )
    .unwrap();
    screens::set_item_bucket(
        &mut f.db,
        ItemKind::Account,
        &f.us_bank.id.to_string(),
        &spare,
    )
    .unwrap();

    let screen = screens::goals_screen(&f.db, today).unwrap();
    let rows: Vec<(GoalRowKind, &str, &str, Option<&str>)> = screen
        .rows
        .iter()
        .map(|r| {
            (
                r.kind,
                r.label.as_str(),
                r.amount.as_str(),
                r.share.as_deref(),
            )
        })
        .collect();
    assert_eq!(
        rows,
        vec![
            (GoalRowKind::Group, "Investments", "1,300", Some("67%")),
            (GoalRowKind::Bucket, "Bonds", "1,300", None),
            (GoalRowKind::Group, "Cash", "500", Some("26%")),
            (GoalRowKind::Bucket, "Spare", "500", None),
            (GoalRowKind::Unsorted, "Not in a bucket yet", "150", None),
            (GoalRowKind::NetWorth, "Net worth", "1,950", None),
        ]
    );
    let unsorted = screen.unsorted.unwrap();
    assert_eq!((unsorted.count, unsorted.total.as_str()), (3, "150"));
    // Unsorted items come first, then by bucket.
    let labels: Vec<&str> = screen.items.iter().map(|i| i.label.as_str()).collect();
    assert_eq!(
        labels,
        vec![
            "Broker one",
            "Card",
            "Example Money Market",
            "Example Fund",
            "US bank"
        ]
    );
    assert_eq!(screen.items[0].detail, "Example Broker, cash only");
}

#[test]
fn bucket_names_are_unique_and_deleting_unsorts() {
    let mut f = fixture();
    let bonds = add(&mut f.db, "Bonds", "Investments");
    let error = screens::save_bucket(
        &mut f.db,
        &BucketInput {
            name: " bonds ".into(),
            ..Default::default()
        },
    )
    .unwrap_err();
    assert_eq!(error.field.as_deref(), Some("name"));
    screens::set_item_bucket(
        &mut f.db,
        ItemKind::Security,
        &f.fund.id.to_string(),
        &bonds,
    )
    .unwrap();
    screens::set_item_bucket(&mut f.db, ItemKind::Account, &f.one.id.to_string(), &bonds).unwrap();
    assert_eq!(assignments(&f.db).unwrap().len(), 2);
    // Saving the account or security forms' records keeps the bucket.
    let one = f.db.account(f.one.id).unwrap();
    let fund = f.db.security(f.fund.id).unwrap();
    f.db.write(|w| {
        w.update_account(&Account {
            name: "Renamed".into(),
            ..one
        })?;
        w.update_security(&Security {
            name: "Renamed Fund".into(),
            ..fund
        })
    })
    .unwrap();
    assert_eq!(assignments(&f.db).unwrap().len(), 2);
    screens::delete_bucket(&mut f.db, &bonds).unwrap();
    assert!(assignments(&f.db).unwrap().is_empty());
    assert!(buckets(&f.db).unwrap().is_empty());
    // The name is free again.
    add(&mut f.db, "Bonds", "");
}

#[test]
fn cash_cannot_be_put_in_a_bucket_by_itself() {
    let mut f = fixture();
    let bonds = add(&mut f.db, "Bonds", "");
    let cad = f.db.currency_security(Currency::CAD).unwrap().unwrap();
    let error =
        screens::set_item_bucket(&mut f.db, ItemKind::Security, &cad.id.to_string(), &bonds)
            .unwrap_err();
    assert_eq!(error.field.as_deref(), Some("item"));
}

#[test]
fn moving_stays_in_the_group_until_its_edge() {
    let mut db = Db::open_in_memory().unwrap();
    let _a = add(&mut db, "A", "One");
    let b = add(&mut db, "B", "Two");
    // Added last, but it stands with its group.
    let c = add(&mut db, "C", "one");
    assert_eq!(names(&db), vec!["A", "C", "B"]);
    screens::move_bucket(&mut db, &c, "up").unwrap();
    assert_eq!(names(&db), vec!["C", "A", "B"]);
    screens::move_bucket(&mut db, &b, "up").unwrap();
    assert_eq!(names(&db), vec!["B", "C", "A"]);
    assert_eq!(buckets(&db).unwrap()[1].group, "One");
}

#[test]
fn buckets_without_a_group_move_one_at_a_time() {
    let mut db = Db::open_in_memory().unwrap();
    let _x = add(&mut db, "X", "");
    let y = add(&mut db, "Y", "");
    let g = add(&mut db, "G", "Grp");
    screens::move_bucket(&mut db, &y, "down").unwrap();
    assert_eq!(names(&db), vec!["X", "G", "Y"]);
    screens::move_bucket(&mut db, &g, "up").unwrap();
    assert_eq!(names(&db), vec!["G", "X", "Y"]);
}

#[test]
fn merging_accounts_keeps_the_target_accounts_bucket() {
    let mut db = Db::open_in_memory().unwrap();
    let kind = type_id(&db, "Cash");
    let from = Account::new("Old", kind, Currency::CAD);
    let into = Account::new("Kept", kind, Currency::CAD);
    let bucket = Bucket::new("Spare", "");
    let other = Bucket::new("Other", "");
    db.write(|w| {
        w.create_account(&from)?;
        w.create_account(&into)?;
        w.create_bucket(&bucket)?;
        w.create_bucket(&other)?;
        w.set_bucket(Item::Account(into.id), Some(bucket.id))?;
        w.set_bucket(Item::Account(from.id), Some(other.id))?;
        w.save_entry(&Entry::new(
            &from,
            day("2026-01-31"),
            vec![cash("1", Currency::CAD)],
        ))?;
        merge_accounts(w, from.id, into.id)?;
        Ok(())
    })
    .unwrap();
    let found = assignments(&db).unwrap();
    assert_eq!(found.get(&Item::Account(into.id)), Some(&bucket.id));
    assert!(!found.contains_key(&Item::Account(from.id)));
}

#[test]
fn a_missing_rate_is_reported_in_place_of_amounts() {
    let mut f = fixture();
    add(&mut f.db, "Bonds", "");
    let rate = f.db.fx_rates().unwrap()[0].id;
    f.db.write(|w| w.delete_fx_rate(rate)).unwrap();
    let screen = screens::goals_screen(&f.db, day("2026-12-31")).unwrap();
    assert!(screen.missing_rate.unwrap().contains("USD to CAD"));
    assert!(screen.rows.is_empty());
    assert_eq!(screen.buckets.len(), 1);
}

#[test]
fn the_sample_has_buckets_with_something_left_unsorted() {
    let dir = tempfile::tempdir().unwrap();
    let today = day("2026-12-22");
    let db = newt_core::sample::create_at(&dir.path().join("sample.db"), today).unwrap();
    let screen = screens::goals_screen(&db, today).unwrap();
    assert_eq!(screen.buckets.len(), 6);
    assert_eq!(screen.unsorted.unwrap().count, 2);
}

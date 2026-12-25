//! Goal buckets (spec 029), kept for their figures (spec 037), with made-up
//! data.

use chrono::NaiveDate;
use newt_core::goals::{Bucket, BucketFigures, GoalSet, Item, assignments, buckets, goal_sets};
use newt_core::goals_import::plan_goals;
use newt_core::merge::merge_accounts;
use newt_core::model::*;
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

fn add(db: &mut Db, name: &str) -> newt_core::ids::BucketId {
    let bucket = Bucket::new(name, "");
    db.write(|w| w.create_bucket(&bucket)).unwrap();
    bucket.id
}

#[test]
fn cash_cannot_be_put_in_a_bucket_by_itself() {
    let mut f = fixture();
    let bonds = add(&mut f.db, "Bonds");
    let cad = f.db.currency_security(Currency::CAD).unwrap().unwrap();
    let error =
        f.db.write(|w| w.set_bucket(Item::Security(cad.id), Some(bonds)))
            .unwrap_err();
    assert!(error.to_string().contains("cash is sorted"), "{error}");
}

#[test]
fn bucket_names_are_unique_and_deleting_unsorts() {
    let mut f = fixture();
    let bonds = add(&mut f.db, "Bonds");
    let again = Bucket::new(" bonds ", "");
    assert!(f.db.write(|w| w.create_bucket(&again)).is_err());
    f.db.write(|w| {
        w.set_bucket(Item::Security(f.fund.id), Some(bonds))?;
        w.set_bucket(Item::Account(f.one.id), Some(bonds))
    })
    .unwrap();
    assert_eq!(assignments(&f.db).unwrap().len(), 2);
    f.db.write(|w| w.delete_bucket(bonds)).unwrap();
    assert!(assignments(&f.db).unwrap().is_empty());
    assert!(buckets(&f.db).unwrap().is_empty());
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

fn end(year: i32) -> NaiveDate {
    NaiveDate::from_ymd_opt(year, 12, 31).unwrap()
}

#[test]
fn import_replaces_only_the_listed_sets() {
    let mut db = Db::open_in_memory().unwrap();
    add(&mut db, "Bonds");
    let id = buckets(&db).unwrap()[0].id;
    for year in [2025, 2026, 2027] {
        let mut goal = GoalSet::new(end(year));
        goal.rent_target = Some(dec("1"));
        goal.rent_actual = Some(dec("2"));
        goal.buckets.insert(
            id,
            BucketFigures {
                target: Some(dec("10")),
                actual: None,
            },
        );
        db.write(|w| w.save_goal_set(&goal)).unwrap();
    }
    let today = day("2026-06-01");
    let file = "[[year]]\nyear = 2025\n[year.buckets]\nBonds = { actual = \"9\" }\n\
                [[year]]\ndate = \"2026-12-31\"\n[year.buckets]\nBonds = { target = \"20\" }\n";
    let plan = plan_goals(&db, file, today).unwrap();
    let changes: Vec<_> = plan
        .changes
        .iter()
        .map(|c| (c.date, c.what.as_str(), c.old, c.new))
        .collect();
    let some = |text: &str| Some(dec(text));
    assert_eq!(
        changes,
        [
            (end(2025), "rent target", some("1"), None),
            (end(2025), "rent actual", some("2"), None),
            (end(2025), "Bonds target", some("10"), None),
            (end(2025), "Bonds actual", None, some("9")),
            (end(2026), "rent target", some("1"), None),
            (end(2026), "Bonds target", some("10"), some("20")),
        ]
    );
    db.write(|w| w.import_goals(&plan, false)).unwrap();
    let sets = goal_sets(&db).unwrap();
    assert_eq!(sets[0].buckets[&id].actual, some("9"));
    assert_eq!(sets[1].rent_actual, some("2"));
    assert_eq!(sets[2].rent_target, some("1"));

    // A total typed on a milestone beside bucket targets is kept.
    let mut typed = goal_sets(&db).unwrap()[2].clone();
    typed.net_worth_target = some("500");
    db.write(|w| w.save_goal_set(&typed)).unwrap();
    let file = "[[year]]\nyear = 2027\n[year.buckets]\nBonds = { target = \"30\" }\n";
    let plan = plan_goals(&db, file, today).unwrap();
    db.write(|w| w.import_goals(&plan, false)).unwrap();
    assert_eq!(goal_sets(&db).unwrap()[2].net_worth_target, some("500"));

    // An actual for a date still to come is refused.
    let file = "[[year]]\nyear = 2026\n[year.buckets]\nBonds = { actual = \"9\" }\n";
    assert!(plan_goals(&db, file, today).is_err());

    // A plan made before a set changed saves nothing.
    let plan = plan_goals(&db, "[[year]]\nyear = 2027\n", today).unwrap();
    let mut goal = GoalSet::new(end(2027));
    goal.rent_target = some("5");
    db.write(|w| w.save_goal_set(&goal)).unwrap();
    assert!(db.write(|w| w.import_goals(&plan, false)).is_err());
    assert_eq!(goal_sets(&db).unwrap()[2].rent_target, some("5"));
}

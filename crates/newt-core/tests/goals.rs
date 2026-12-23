//! Goal buckets and the Goals screen (spec 029), with made-up data.

use chrono::NaiveDate;
use newt_core::goals::{
    Bucket, BucketFigures, GoalYear, Income, Item, assignments, buckets, goal_years,
};
use newt_core::goals_import::plan_goals;
use newt_core::merge::merge_accounts;
use newt_core::model::*;
use newt_core::screens::{
    self, BucketInput, BucketTarget, GoalRowKind, ItemKind, RatesInput, TargetsForm,
};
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
    assert!(screen.has_targets);
    assert_eq!(screen.further.len(), 2);
}

fn answer(item: u32, name: &str, bucket: &str) -> String {
    format!(r#"{{"item": {item}, "name": "{name}", "bucket": "{bucket}"}}"#)
}

#[test]
fn the_prompt_names_items_and_holds_no_amount_units_or_number() {
    let mut f = fixture();
    add(&mut f.db, "Bonds", "Investments");
    let mut one = f.one.clone();
    one.name = "Broker one (9876)".into();
    one.number_hint = Some("9876".into());
    f.db.write(|w| w.update_account(&one)).unwrap();
    let screen = screens::sort_screen(&f.db, day("2026-12-31")).unwrap();
    assert!(!screen.items.is_empty());
    assert_eq!(
        screen.items.iter().map(|i| i.number).collect::<Vec<_>>(),
        (1..=screen.items.len() as u32).collect::<Vec<_>>()
    );
    let fund = screen
        .items
        .iter()
        .find(|i| i.label == "Example Fund")
        .unwrap();
    assert_eq!(fund.accounts, "Broker one (9876), Broker two");
    let prompt = screen.prompt;
    assert!(prompt.contains("\"Bonds\" (group: Investments)"));
    assert!(prompt.contains("\"Example Fund\"; symbol: EXF"));
    assert!(prompt.contains("the cash in an account; institution: Example Broker"));
    assert!(prompt.contains("account type: Investment"));
    assert!(prompt.contains("\"Broker one\""));
    assert!(!prompt.contains("9876"));
    // Every digit left is an item number or the example's "1".
    let items = prompt.split_once("\nItems:\n").unwrap().1;
    for (n, line) in (1..).zip(items.lines()) {
        let rest = line.strip_prefix(&format!("{n}. ")).unwrap();
        assert!(!rest.chars().any(|c| c.is_ascii_digit()), "{line}");
    }
}

#[test]
fn a_good_answer_fills_and_saving_sorts_in_one_write() {
    let mut f = fixture();
    let bonds = add(&mut f.db, "Bonds", "Investments");
    let today = day("2026-12-31");
    let items = screens::sort_screen(&f.db, today).unwrap().items;
    let first = &items[0];
    let text = format!(
        "Here you go:\n```json\n[{}]\n```",
        answer(1, &first.label.to_uppercase(), "bonds")
    );
    let reading = screens::read_sort_answer(&f.db, today, &text).unwrap();
    assert_eq!(reading.error, None);
    assert!(reading.problems.is_empty());
    assert_eq!(reading.answers.len(), 1);
    assert_eq!(reading.answers[0].bucket_id, bonds);
    assert_eq!(reading.answers[0].note, "");
    // Reading writes nothing.
    assert!(assignments(&f.db).unwrap().is_empty());

    let choices: Vec<_> = items
        .iter()
        .enumerate()
        .map(|(i, item)| screens::SortChoice {
            kind: item.kind,
            id: item.id.clone(),
            bucket_id: if i == 0 { bonds.clone() } else { String::new() },
        })
        .collect();
    assert_eq!(screens::save_sorting(&mut f.db, &choices).unwrap(), 1);
    assert_eq!(assignments(&f.db).unwrap().len(), 1);
    let after = screens::sort_screen(&f.db, today).unwrap();
    assert_eq!(after.items.len(), items.len() - 1);
}

#[test]
fn a_bad_answer_fills_nothing_and_says_why() {
    let mut f = fixture();
    add(&mut f.db, "Bonds", "");
    let today = day("2026-12-31");
    let items = screens::sort_screen(&f.db, today).unwrap().items;
    let read = |text: &str| screens::read_sort_answer(&f.db, today, text).unwrap();

    for text in ["I can't do that.", "[{\"item\": 1,", "{\"item\": 1}"] {
        let reading = read(text);
        assert!(reading.error.is_some(), "{text}");
        assert!(reading.answers.is_empty());
    }

    let (one, two, three) = (&items[0].label, &items[1].label, &items[2].label);
    let text = format!(
        "[{}, {}, {}, {}, {}]",
        answer(1, one, "Nope"),
        answer(2, "Something else", "Bonds"),
        answer(99, "Ghost", "Bonds"),
        answer(3, three, "Bonds"),
        answer(3, three, "Nope"),
    );
    assert_ne!(two, "Something else");
    let reading = read(&text);
    assert_eq!(
        reading.problems,
        ["Line 3 of the answer: there is no item 99."]
    );
    assert!(reading.answers.iter().all(|a| a.bucket_id.is_empty()));
    let notes: Vec<&str> = reading.answers.iter().map(|a| a.note.as_str()).collect();
    assert_eq!(notes[0], "There is no bucket called \"Nope\".");
    assert!(notes[1].contains("may have changed"));
    assert_eq!(notes[2], "The answer lists this item twice, differently.");
    assert!(assignments(&f.db).unwrap().is_empty());
}

fn targets(year: &str, total: &str, buckets: &[(&str, &str)]) -> TargetsForm {
    TargetsForm {
        year: year.into(),
        net_worth_target: total.into(),
        rent_target: String::new(),
        rent_actual: String::new(),
        buckets: buckets
            .iter()
            .map(|(id, target)| BucketTarget {
                bucket_id: (*id).into(),
                target: (*target).into(),
                actual: String::new(),
            })
            .collect(),
    }
}

/// Net worth is 1,950: 1,300 in Bonds, 500 in Spare and 150 unsorted.
#[test]
fn gaps_still_to_go_and_shares_match_a_worked_example() {
    let mut f = fixture();
    let bonds = add(&mut f.db, "Bonds", "Investments");
    let growth = add(&mut f.db, "Growth", "Investments");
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
    for form in [
        // The typed total is ignored beside bucket targets.
        targets(
            "2026",
            "9",
            &[(&bonds, "1,500"), (&growth, "100"), (&spare, "400")],
        ),
        targets("2027", "", &[(&bonds, "1,000"), (&spare, "900")]),
        targets("2028", "3000", &[(&bonds, " ")]),
        targets("2029", "1000", &[]),
    ] {
        screens::save_goal_targets(&mut f.db, &form, day("2026-12-31")).unwrap();
    }
    let screen = screens::goals_screen(&f.db, day("2026-12-31")).unwrap();
    assert!(screen.has_targets);
    let rows: Vec<[&str; 6]> = screen
        .rows
        .iter()
        .map(|r| {
            [
                r.label.as_str(),
                r.target.as_str(),
                r.amount.as_str(),
                r.gap.as_str(),
                r.next_target.as_str(),
                r.still_to_go.as_str(),
            ]
        })
        .collect();
    assert_eq!(
        rows,
        vec![
            ["Investments", "1,600", "1,300", "-300", "1,000", "0"],
            ["Bonds", "1,500", "1,300", "-200", "1,000", "0"],
            ["Growth", "100", "0", "-100", "", ""],
            ["Cash", "400", "500", "+100", "900", "400"],
            ["Spare", "400", "500", "+100", "900", "400"],
            ["Not in a bucket yet", "", "150", "", "", ""],
            ["Net worth", "2,000", "1,950", "-50", "1,900", "0"],
        ]
    );
    assert_eq!(screen.rows[0].share.as_deref(), Some("67%"));
    assert_eq!(screen.rows[0].target_share.as_deref(), Some("80%"));
    assert_eq!(screen.rows[3].target_share.as_deref(), Some("20%"));
    let further: Vec<(i32, &str, &str)> = screen
        .further
        .iter()
        .map(|y| (y.year, y.target.as_str(), y.still_to_go.as_str()))
        .collect();
    assert_eq!(
        further,
        vec![(2028, "3,000", "1,050"), (2029, "1,000", "0")]
    );
    let years: Vec<&str> = screen.years.iter().map(|y| y.year.as_str()).collect();
    assert_eq!(years, vec!["2026", "2027", "2028", "2029"]);
    assert_eq!(screen.years[0].net_worth_target, "");
}

#[test]
fn a_bucket_with_figures_cannot_be_deleted_until_they_are_cleared() {
    let mut f = fixture();
    let bonds = add(&mut f.db, "Bonds", "");
    screens::save_goal_targets(
        &mut f.db,
        &targets("2027", "", &[(&bonds, "5")]),
        day("2026-12-31"),
    )
    .unwrap();
    let error = screens::delete_bucket(&mut f.db, &bonds).unwrap_err();
    assert!(error.message.contains("has figures for 2027"), "{error}");
    screens::save_goal_targets(
        &mut f.db,
        &targets("2027", "", &[(&bonds, "")]),
        day("2026-12-31"),
    )
    .unwrap();
    assert!(goal_years(&f.db).unwrap().is_empty());
    screens::delete_bucket(&mut f.db, &bonds).unwrap();
}

#[test]
fn saving_targets_keeps_stored_actuals_and_rent_and_checks_what_is_typed() {
    let mut f = fixture();
    let bonds = add(&mut f.db, "Bonds", "");
    let id = buckets(&f.db).unwrap()[0].id;
    let mut goal = GoalYear::new(2025);
    goal.rent_actual = Some(dec("6000"));
    goal.buckets.insert(
        id,
        BucketFigures {
            target: Some(dec("10")),
            actual: Some(dec("8")),
        },
    );
    f.db.write(|w| w.save_goal_year(&goal)).unwrap();
    screens::save_goal_targets(
        &mut f.db,
        &targets("2025", "700", &[(&bonds, "")]),
        // 2025 isn't over, so its actuals are not this form's to change.
        day("2024-12-31"),
    )
    .unwrap();
    let saved = goal_years(&f.db).unwrap().remove(0);
    assert_eq!(saved.rent_actual, Some(dec("6000")));
    assert_eq!(saved.net_worth_target, Some(dec("700")));
    assert_eq!(saved.buckets[&id].target, None);
    assert_eq!(saved.buckets[&id].actual, Some(dec("8")));

    for (form, field) in [
        (targets("next", "", &[]), "year".to_string()),
        (targets("2026", "$", &[]), "net_worth_target".to_string()),
        (targets("2026", "lots", &[]), "net_worth_target".to_string()),
        (
            targets("2026", "9000000000000000000000000000", &[]),
            "net_worth_target".to_string(),
        ),
        (
            targets("2026", "", &[(&bonds, "x")]),
            format!("buckets.{bonds}"),
        ),
    ] {
        let error = screens::save_goal_targets(&mut f.db, &form, day("2026-12-31")).unwrap_err();
        assert_eq!(error.field, Some(field));
    }
    assert_eq!(goal_years(&f.db).unwrap().len(), 1);

    // A pasted dollar sign and thousands separators are fine.
    let form = targets("2026", " $1,200.50 ", &[]);
    screens::save_goal_targets(&mut f.db, &form, day("2026-12-31")).unwrap();
    let saved = goal_years(&f.db).unwrap();
    let typed = saved.iter().find(|g| g.year == 2026).unwrap();
    assert_eq!(typed.net_worth_target, Some(dec("1200.50")));
}

fn income_lines(screen: &screens::GoalsScreen) -> Vec<[&str; 5]> {
    screen
        .income
        .iter()
        .map(|r| {
            [
                r.label.as_str(),
                r.target.as_str(),
                r.amount.as_str(),
                r.gap.as_str(),
                r.next_target.as_str(),
            ]
        })
        .collect()
}

fn add_counting(db: &mut Db, name: &str, income: Income) -> String {
    screens::save_bucket(
        db,
        &BucketInput {
            name: name.into(),
            income,
            ..Default::default()
        },
    )
    .unwrap()
}

/// 1,300 in Bonds at 4% and 500 in Spare at the income rate.
#[test]
fn yearly_income_is_rent_and_each_rate_times_its_buckets() {
    let mut f = fixture();
    let today = day("2026-12-31");
    let bonds = add_counting(&mut f.db, "Bonds", Income::Withdrawal);
    let growth = add_counting(&mut f.db, "Growth", Income::Withdrawal);
    let spare = add_counting(&mut f.db, "Spare", Income::Income);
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
    let mut now = targets(
        "2026",
        "",
        &[(&bonds, "1000"), (&growth, "500"), (&spare, "1000")],
    );
    now.rent_target = "6,000".into();
    now.rent_actual = "5000".into();
    let mut next = targets("2027", "", &[(&bonds, "2000")]);
    next.rent_target = "8000".into();
    // Only this year's rent actual is taken from the form.
    next.rent_actual = "999".into();
    for form in [now, next] {
        screens::save_goal_targets(&mut f.db, &form, today).unwrap();
    }

    let screen = screens::goals_screen(&f.db, today).unwrap();
    assert!(screen.has_income_buckets);
    assert_eq!(
        income_lines(&screen),
        vec![
            ["Net rental income", "6,000", "5,000", "-1,000", "8,000"],
            ["Income from Spare (6% a year)", "60", "30", "-30", ""],
            [
                "Income from Bonds and Growth (4% a year)",
                "60",
                "52",
                "-8",
                "80"
            ],
            ["Retirement income", "6,120", "5,082", "-1,038", "8,080"],
        ]
    );
    assert_eq!(screen.years[0].rent_actual, "5000");
    assert_eq!(screen.years[1].rent_actual, "");

    let rates = RatesInput {
        income: "10%".into(),
        withdrawal: "2.5".into(),
    };
    screens::save_goal_rates(&mut f.db, &rates).unwrap();
    let screen = screens::goals_screen(&f.db, today).unwrap();
    assert_eq!(screen.rates.income, "10");
    assert_eq!(screen.rates.withdrawal, "2.5");
    assert_eq!(screen.income[1].label, "Income from Spare (10% a year)");
    assert_eq!(screen.income[2].amount, "33");
}

#[test]
fn without_figures_or_income_buckets_only_the_rent_and_total_lines_show() {
    let mut f = fixture();
    add(&mut f.db, "Bonds", "");
    let screen = screens::goals_screen(&f.db, day("2026-12-31")).unwrap();
    assert!(!screen.has_income_buckets);
    assert_eq!(screen.rates.income, "6");
    assert_eq!(screen.rates.withdrawal, "4");
    assert_eq!(
        income_lines(&screen),
        vec![
            ["Net rental income", "", "", "", ""],
            ["Retirement income", "", "", "", ""],
        ]
    );
}

#[test]
fn a_rate_outside_0_to_100_is_refused_and_nothing_is_saved() {
    let mut f = fixture();
    for (income, withdrawal, field) in [("101", "4", "income"), ("6", "", "withdrawal")] {
        let rates = RatesInput {
            income: income.into(),
            withdrawal: withdrawal.into(),
        };
        let error = screens::save_goal_rates(&mut f.db, &rates).unwrap_err();
        assert_eq!(error.field.as_deref(), Some(field));
    }
    assert!(
        f.db.settings()
            .unwrap()
            .iter()
            .all(|(k, _)| !k.starts_with("goals_"))
    );
}

/// Saves a snapshot on `date`.
fn snapshot(db: &mut Db, date: &str) {
    db.write(|w| w.create_checkin(&Checkin::new(day(date))))
        .unwrap();
}

#[test]
fn past_years_show_stored_actuals_else_the_last_snapshot_else_nothing() {
    let mut f = fixture();
    let bonds = add(&mut f.db, "Bonds", "Investments");
    screens::set_item_bucket(
        &mut f.db,
        ItemKind::Security,
        &f.fund.id.to_string(),
        &bonds,
    )
    .unwrap();
    let today = day("2027-03-01");
    let screen = screens::goals_screen(&f.db, today).unwrap();
    assert!(screen.past.is_none());

    // 2026 has two snapshots: the later one counts. 2025 has stored actuals,
    // and 2024 has neither.
    snapshot(&mut f.db, "2026-01-31");
    snapshot(&mut f.db, "2026-06-30");
    let id = buckets(&f.db).unwrap()[0].id;
    for (year, target, actual) in [
        (2024, "100", None),
        (2025, "1000", Some("900")),
        (2026, "1500", None),
    ] {
        let mut goal = GoalYear::new(year);
        goal.buckets.insert(
            id,
            BucketFigures {
                target: Some(dec(target)),
                actual: actual.map(dec),
            },
        );
        f.db.write(|w| w.save_goal_year(&goal)).unwrap();
    }
    let past = screens::goals_screen(&f.db, today).unwrap().past.unwrap();
    let heads: Vec<_> = past
        .years
        .iter()
        .map(|y| (y.year, y.source.as_str()))
        .collect();
    assert_eq!(
        heads,
        [
            (2026, "Snapshot of 2026-06-30"),
            (2025, "Your figures"),
            (2024, "No snapshot"),
        ]
    );
    let row = |label: &str| -> Vec<[String; 3]> {
        past.rows
            .iter()
            .find(|r| r.label == label)
            .unwrap_or_else(|| panic!("{label}"))
            .cells
            .iter()
            .map(|c| [c.target.clone(), c.amount.clone(), c.gap.clone()])
            .collect()
    };
    let expected = |cells: [[&str; 3]; 3]| cells.map(|c| c.map(String::from)).to_vec();
    assert_eq!(
        row("Bonds"),
        expected([
            ["1,500", "1,300", "-200"],
            ["1,000", "900", "-100"],
            ["100", "", ""],
        ])
    );
    assert_eq!(row("Investments"), row("Bonds"));
    assert_eq!(
        row("Net worth"),
        expected([
            ["1,500", "1,950", "+450"],
            ["1,000", "900", "-100"],
            ["100", "", ""],
        ])
    );
    assert_eq!(row("Not in a bucket yet")[0][1], "650");

    // Moving an item changes a year worked out from a snapshot, not a stored one.
    screens::set_item_bucket(&mut f.db, ItemKind::Security, &f.fund.id.to_string(), "").unwrap();
    let past = screens::goals_screen(&f.db, today).unwrap().past.unwrap();
    let amounts: Vec<_> = past.rows[1]
        .cells
        .iter()
        .map(|c| c.amount.as_str())
        .collect();
    assert_eq!(amounts, ["0", "900", ""]);
}

#[test]
fn edit_targets_saves_and_clears_a_finished_years_actuals() {
    let mut f = fixture();
    let bonds = add(&mut f.db, "Bonds", "");
    let today = day("2027-03-01");
    let mut form = targets("2025", "", &[(&bonds, "1,000")]);
    form.buckets[0].actual = "900".into();
    form.rent_actual = "50".into();
    screens::save_goal_targets(&mut f.db, &form, today).unwrap();
    let screen = screens::goals_screen(&f.db, today).unwrap();
    let stored = screen.years.iter().find(|y| y.year == "2025").unwrap();
    assert_eq!(stored.buckets[0].actual, "900");
    assert_eq!(stored.rent_actual, "50");

    form.buckets[0].actual = "x".into();
    let error = screens::save_goal_targets(&mut f.db, &form, today).unwrap_err();
    assert_eq!(error.field, Some(format!("actuals.{bonds}")));

    form.buckets[0].actual = String::new();
    screens::save_goal_targets(&mut f.db, &form, today).unwrap();
    assert_eq!(
        goal_years(&f.db).unwrap()[0]
            .buckets
            .values()
            .next()
            .unwrap()
            .actual,
        None
    );
}

#[test]
fn import_replaces_only_the_listed_years_and_keeps_todays_rent() {
    let mut db = Db::open_in_memory().unwrap();
    add(&mut db, "Bonds", "");
    let id = buckets(&db).unwrap()[0].id;
    for year in [2025, 2026, 2027] {
        let mut goal = GoalYear::new(year);
        goal.rent_target = Some(dec("1"));
        goal.rent_actual = Some(dec("2"));
        goal.buckets.insert(
            id,
            BucketFigures {
                target: Some(dec("10")),
                actual: None,
            },
        );
        db.write(|w| w.save_goal_year(&goal)).unwrap();
    }
    let file = "[[year]]\nyear = 2025\n[year.buckets]\nBonds = { actual = \"9\" }\n\
                [[year]]\nyear = 2026\n[year.buckets]\nBonds = { target = \"20\" }\n";
    let plan = plan_goals(&db, file, 2026).unwrap();
    let changes: Vec<_> = plan
        .changes
        .iter()
        .map(|c| (c.year, c.what.as_str(), c.old, c.new))
        .collect();
    let some = |text: &str| Some(dec(text));
    assert_eq!(
        changes,
        [
            (2025, "rent target", some("1"), None),
            (2025, "rent actual", some("2"), None),
            (2025, "Bonds target", some("10"), None),
            (2025, "Bonds actual", None, some("9")),
            (2026, "rent target", some("1"), None),
            (2026, "Bonds target", some("10"), some("20")),
        ]
    );
    db.write(|w| w.import_goals(&plan, false)).unwrap();
    let years = goal_years(&db).unwrap();
    assert_eq!(years[0].buckets[&id].actual, some("9"));
    assert_eq!(years[1].rent_actual, some("2"));
    assert_eq!(years[2].rent_target, some("1"));

    // An actual for this year is refused.
    let file = "[[year]]\nyear = 2026\n[year.buckets]\nBonds = { actual = \"9\" }\n";
    assert!(plan_goals(&db, file, 2026).is_err());

    // A plan made before a year changed saves nothing.
    let plan = plan_goals(&db, "[[year]]\nyear = 2027\n", 2026).unwrap();
    let mut goal = GoalYear::new(2027);
    goal.rent_target = some("5");
    db.write(|w| w.save_goal_year(&goal)).unwrap();
    assert!(db.write(|w| w.import_goals(&plan, false)).is_err());
    assert_eq!(goal_years(&db).unwrap()[2].rent_target, some("5"));
}

#[test]
fn a_copied_bucket_name_matches_loosely_only_when_one_bucket_fits() {
    let mut f = fixture();
    let spaced = add(&mut f.db, "Growth - US", "");
    let tight = add(&mut f.db, "Growth-US", "");
    let kids = add(&mut f.db, "Kids' fund", "");
    let today = day("2026-12-31");
    let name = screens::sort_screen(&f.db, today).unwrap().items[0]
        .label
        .clone();
    let bucket = |said: &str| {
        let text = format!("[{}]", answer(1, &name, said));
        let reading = screens::read_sort_answer(&f.db, today, &text).unwrap();
        reading.answers[0].bucket_id.clone()
    };
    assert_eq!(bucket("growth-us"), tight);
    assert_eq!(bucket("Growth - US"), spaced);
    assert_eq!(bucket("Growth—US"), "");
    assert_eq!(bucket("Kids’ fund"), kids);
    let goals = screens::goals_screen(&f.db, today).unwrap();
    assert!(
        goals
            .items
            .iter()
            .any(|i| i.label == "Example Fund" && i.accounts == "Broker one, Broker two")
    );
}

//! Goal buckets and the Goals screen (spec 029), with made-up data.

use chrono::NaiveDate;
use newt_core::goals::{
    Bucket, BucketFigures, GoalSet, Income, Item, assignments, buckets, goal_sets,
};
use newt_core::goals_import::plan_goals;
use newt_core::ids::AccountId;
use newt_core::merge::merge_accounts;
use newt_core::model::*;
use newt_core::screens::{
    self, BucketInput, BucketTarget, GoalColumnKind, GoalRowKind, GoalsEdit, ItemKind, RatesInput,
    SetForm,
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
                r.cells[0].amount.as_str(),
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
    assert_eq!(screen.buckets.len(), 8);
    assert_eq!(screen.unsorted.unwrap().count, 2);
    assert_eq!(screen.columns.len(), 10);
    assert_eq!(screen.sets.len(), 9);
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

/// The end of `year`.
fn end_of(year: &str) -> String {
    format!("{year}-12-31")
}

fn end(year: i32) -> NaiveDate {
    day(&format!("{year}-12-31"))
}

/// A new set dated `date`.
fn set(date: &str, total: &str, buckets: &[(&str, &str)]) -> SetForm {
    SetForm {
        date: date.into(),
        net_worth_target: total.into(),
        buckets: buckets
            .iter()
            .map(|(id, target)| BucketTarget {
                bucket_id: (*id).into(),
                target: (*target).into(),
                actual: String::new(),
            })
            .collect(),
        ..Default::default()
    }
}

fn save(db: &mut Db, sets: Vec<SetForm>, today: NaiveDate) -> screens::ScreenResult<()> {
    let edit = GoalsEdit {
        currency: "CAD".into(),
        sets,
        ..Default::default()
    };
    screens::save_goals(db, &edit, today)
}

fn columns(screen: &screens::GoalsScreen) -> Vec<(&str, GoalColumnKind, &str)> {
    screen
        .columns
        .iter()
        .map(|c| (c.date.as_str(), c.kind, c.source.as_str()))
        .collect()
}

/// Target, actual and gap of one row in every column.
fn row<'a>(screen: &'a screens::GoalsScreen, label: &str) -> Vec<[&'a str; 3]> {
    screen
        .rows
        .iter()
        .find(|r| r.label == label)
        .unwrap_or_else(|| panic!("{label}"))
        .cells
        .iter()
        .map(|c| [c.target.as_str(), c.amount.as_str(), c.gap.as_str()])
        .collect()
}

/// Net worth is 1,950: 1,300 in Bonds, 500 in Spare and 150 unsorted.
#[test]
fn gaps_and_shares_match_a_worked_example() {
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
    let today = day("2026-12-31");
    save(
        &mut f.db,
        vec![
            // The typed total is ignored beside bucket targets.
            set(
                "2026-12-31",
                "9",
                &[(&bonds, "1,500"), (&growth, "100"), (&spare, "400")],
            ),
            set("2029-06-30", "3000", &[(&bonds, " ")]),
        ],
        today,
    )
    .unwrap();
    let screen = screens::goals_screen(&f.db, today).unwrap();
    assert_eq!(
        columns(&screen),
        [
            ("2029-06-30", GoalColumnKind::Future, ""),
            ("2026-12-31", GoalColumnKind::Future, ""),
            ("2026-12-31", GoalColumnKind::Today, ""),
        ]
    );
    assert_eq!(
        row(&screen, "Bonds"),
        [["", "", ""], ["1,500", "", "-200"], ["", "1,300", ""]]
    );
    assert_eq!(row(&screen, "Spare")[1], ["400", "", "+100"]);
    assert_eq!(row(&screen, "Not in a bucket yet")[2], ["", "150", ""]);
    assert_eq!(
        row(&screen, "Net worth"),
        [
            ["3,000", "", "-1,050"],
            ["2,000", "", "-50"],
            ["", "1,950", ""],
        ]
    );
    let group = &screen.rows[0];
    assert_eq!(group.share.as_deref(), Some("67%"));
    assert_eq!(group.cells[1].target_share.as_deref(), Some("80%"));
    assert_eq!(screen.sets[0].net_worth_target, "");
}

#[test]
fn a_bucket_with_figures_cannot_be_deleted_until_they_are_cleared() {
    let mut f = fixture();
    let bonds = add(&mut f.db, "Bonds", "");
    let today = day("2026-12-31");
    save(
        &mut f.db,
        vec![set("2027-12-31", "", &[(&bonds, "5")])],
        today,
    )
    .unwrap();
    let error = screens::delete_bucket(&mut f.db, &bonds).unwrap_err();
    assert!(
        error.message.contains("has figures for 2027-12-31"),
        "{error}"
    );
    let mut cleared = set("2027-12-31", "", &[(&bonds, "")]);
    cleared.was = "2027-12-31".into();
    save(&mut f.db, vec![cleared], today).unwrap();
    // The set stays, with nothing in it.
    let sets = goal_sets(&f.db).unwrap();
    assert_eq!(sets.len(), 1);
    assert!(sets[0].is_blank());
    screens::delete_bucket(&mut f.db, &bonds).unwrap();
}

#[test]
fn saving_keeps_hidden_figures_and_checks_what_is_typed() {
    let mut f = fixture();
    let bonds = add(&mut f.db, "Bonds", "");
    let id = buckets(&f.db).unwrap()[0].id;
    let mut goal = GoalSet::new(end(2025));
    goal.rent_actual = Some(dec("6000"));
    goal.buckets.insert(
        id,
        BucketFigures {
            target: Some(dec("10")),
            actual: Some(dec("8")),
        },
    );
    f.db.write(|w| w.save_goal_set(&goal)).unwrap();
    let mut form = set("2025-12-31", "700", &[(&bonds, "")]);
    form.was = "2025-12-31".into();
    // 2025 hasn't passed, so its actuals are not this edit's to change.
    save(&mut f.db, vec![form], day("2024-12-31")).unwrap();
    let saved = goal_sets(&f.db).unwrap().remove(0);
    assert_eq!(saved.rent_actual, Some(dec("6000")));
    assert_eq!(saved.net_worth_target, Some(dec("700")));
    assert_eq!(saved.buckets[&id].target, None);
    assert_eq!(saved.buckets[&id].actual, Some(dec("8")));

    let today = day("2026-12-31");
    let huge = "9000000000000000000000000000";
    for (form, field) in [
        (set("next", "", &[]), "sets.0.date".to_string()),
        (set("2025-12-31", "", &[]), "sets.0.date".to_string()),
        (
            set(&end_of("2026"), "$", &[]),
            "sets.0.net_worth_target".to_string(),
        ),
        (
            set(&end_of("2026"), "lots", &[]),
            "sets.0.net_worth_target".to_string(),
        ),
        (
            set(&end_of("2026"), huge, &[]),
            "sets.0.net_worth_target".to_string(),
        ),
        (
            set(&end_of("2026"), "", &[(&bonds, "x")]),
            format!("sets.0.buckets.{bonds}"),
        ),
    ] {
        let error = save(&mut f.db, vec![form], today).unwrap_err();
        assert_eq!(error.field, Some(field));
    }
    assert_eq!(goal_sets(&f.db).unwrap().len(), 1);

    // A pasted dollar sign and thousands separators are fine.
    let form = set(&end_of("2026"), " $1,200.50 ", &[]);
    save(&mut f.db, vec![form], today).unwrap();
    let saved = goal_sets(&f.db).unwrap();
    assert_eq!(saved[1].net_worth_target, Some(dec("1200.50")));
}

#[test]
fn a_set_can_change_its_date_or_be_deleted() {
    let mut f = fixture();
    let bonds = add(&mut f.db, "Bonds", "");
    let today = day("2026-12-31");
    save(
        &mut f.db,
        vec![
            set("2027-12-31", "", &[(&bonds, "5")]),
            set("2028-12-31", "100", &[]),
        ],
        today,
    )
    .unwrap();
    let id = buckets(&f.db).unwrap()[0].id;

    // One set takes the date another leaves.
    let mut first = set("2028-12-31", "", &[(&bonds, "5")]);
    first.was = "2027-12-31".into();
    let mut second = set("2029-03-15", "100", &[]);
    second.was = "2028-12-31".into();
    save(&mut f.db, vec![first, second], today).unwrap();
    let sets = goal_sets(&f.db).unwrap();
    assert_eq!(
        sets.iter().map(|s| s.date).collect::<Vec<_>>(),
        [end(2028), day("2029-03-15")]
    );
    assert_eq!(sets[0].buckets[&id].target, Some(dec("5")));
    assert_eq!(sets[1].net_worth_target, Some(dec("100")));

    let edit = GoalsEdit {
        currency: "CAD".into(),
        deleted: vec!["2028-12-31".into()],
        ..Default::default()
    };
    screens::save_goals(&mut f.db, &edit, today).unwrap();
    assert_eq!(goal_sets(&f.db).unwrap().len(), 1);
}

fn income_lines(screen: &screens::GoalsScreen) -> Vec<(&str, Vec<[&str; 3]>)> {
    screen
        .income
        .iter()
        .map(|r| {
            let cells = r
                .cells
                .iter()
                .map(|c| [c.target.as_str(), c.amount.as_str(), c.gap.as_str()])
                .collect();
            (r.label.as_str(), cells)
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
    let mut now = set(
        "2026-12-31",
        "",
        &[(&bonds, "1000"), (&growth, "500"), (&spare, "1000")],
    );
    now.rent_target = "6,000".into();
    // A future set's rent actual is not taken.
    now.rent_actual = "999".into();
    let edit = GoalsEdit {
        currency: "CAD".into(),
        sets: vec![now],
        rent_now: "5000".into(),
        ..Default::default()
    };
    screens::save_goals(&mut f.db, &edit, today).unwrap();

    let screen = screens::goals_screen(&f.db, today).unwrap();
    assert!(screen.has_income_buckets);
    assert_eq!(screen.rent_now, "5000");
    assert_eq!(screen.sets[0].rent_actual, "");
    assert_eq!(
        income_lines(&screen),
        vec![
            (
                "Net rental income",
                vec![["6,000", "", "-1,000"], ["", "5,000", ""]]
            ),
            (
                "Income from Spare (6% a year)",
                vec![["60", "", "-30"], ["", "30", ""]]
            ),
            (
                "Income from Bonds and Growth (4% a year)",
                vec![["60", "", "-8"], ["", "52", ""]]
            ),
            (
                "Retirement income",
                vec![["6,120", "", "-1,038"], ["", "5,082", ""]]
            ),
        ]
    );

    let rates = RatesInput {
        income: "10%".into(),
        withdrawal: "2.5".into(),
    };
    screens::save_goal_rates(&mut f.db, &rates).unwrap();
    let screen = screens::goals_screen(&f.db, today).unwrap();
    assert_eq!(screen.rates.income, "10");
    assert_eq!(screen.rates.withdrawal, "2.5");
    assert_eq!(screen.income[1].label, "Income from Spare (10% a year)");
    assert_eq!(screen.income[2].cells[1].amount, "33");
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
fn past_sets_show_stored_actuals_else_a_snapshot_from_the_year_before() {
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
    // Two snapshots before the end of 2026: the later one counts for it. 2025
    // has stored actuals, and 2024 has neither.
    snapshot(&mut f.db, "2026-01-31");
    snapshot(&mut f.db, "2026-06-30");
    let id = buckets(&f.db).unwrap()[0].id;
    for (year, target, actual) in [
        (2024, "100", None),
        (2025, "1000", Some("900")),
        (2026, "1500", None),
    ] {
        let mut goal = GoalSet::new(end(year));
        goal.buckets.insert(
            id,
            BucketFigures {
                target: Some(dec(target)),
                actual: actual.map(dec),
            },
        );
        f.db.write(|w| w.save_goal_set(&goal)).unwrap();
    }
    let screen = screens::goals_screen(&f.db, today).unwrap();
    assert_eq!(
        columns(&screen),
        [
            ("2027-03-01", GoalColumnKind::Today, ""),
            ("2026-12-31", GoalColumnKind::Past, "Snapshot of 2026-06-30"),
            ("2025-12-31", GoalColumnKind::Past, "Your figures"),
            ("2024-12-31", GoalColumnKind::Past, "No snapshot"),
        ]
    );
    assert_eq!(
        row(&screen, "Bonds")[1..],
        [
            ["1,500", "1,300", "-200"],
            ["1,000", "900", "-100"],
            ["100", "", ""],
        ]
    );
    assert_eq!(row(&screen, "Investments"), row(&screen, "Bonds"));
    assert_eq!(row(&screen, "Net worth")[1], ["1,500", "1,950", "+450"]);
    assert_eq!(row(&screen, "Not in a bucket yet")[1], ["", "650", ""]);

    // Moving an item changes a set worked out from a snapshot, not a stored one.
    screens::set_item_bucket(&mut f.db, ItemKind::Security, &f.fund.id.to_string(), "").unwrap();
    let screen = screens::goals_screen(&f.db, today).unwrap();
    let amounts: Vec<_> = row(&screen, "Bonds").iter().map(|c| c[1]).collect();
    assert_eq!(amounts, ["0", "0", "900", ""]);
}

#[test]
fn a_past_sets_actuals_can_be_typed_and_cleared() {
    let mut f = fixture();
    let bonds = add(&mut f.db, "Bonds", "");
    let today = day("2027-03-01");
    let mut form = set("2025-12-31", "", &[(&bonds, "1,000")]);
    form.buckets[0].actual = "900".into();
    form.rent_actual = "50".into();
    save(&mut f.db, vec![form.clone()], today).unwrap();
    let screen = screens::goals_screen(&f.db, today).unwrap();
    assert_eq!(screen.sets[0].buckets[0].actual, "900");
    assert_eq!(screen.sets[0].rent_actual, "50");

    form.was = "2025-12-31".into();
    form.buckets[0].actual = "x".into();
    let error = save(&mut f.db, vec![form.clone()], today).unwrap_err();
    assert_eq!(error.field, Some(format!("sets.0.actuals.{bonds}")));

    form.buckets[0].actual = String::new();
    save(&mut f.db, vec![form], today).unwrap();
    let sets = goal_sets(&f.db).unwrap();
    assert_eq!(sets[0].buckets.values().next().unwrap().actual, None);
}

#[test]
fn import_replaces_only_the_listed_sets() {
    let mut db = Db::open_in_memory().unwrap();
    add(&mut db, "Bonds", "");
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

#[test]
fn a_goal_typed_in_usd_stays_that_amount() {
    let mut f = fixture();
    let bonds = add(&mut f.db, "Bonds", "");
    let today = day("2026-06-01");
    f.db.write(|w| {
        w.save_fx_rate(&FxRate::new(
            day("2025-01-01"),
            Currency::USD,
            Currency::CAD,
            dec("1.25"),
            FxSource::Manual,
        ))
    })
    .unwrap();
    save(
        &mut f.db,
        vec![set("2027-12-31", "", &[(&bonds, "1000")])],
        today,
    )
    .unwrap();
    screens::set_dashboard_currency(&mut f.db, "USD").unwrap();
    let screen = screens::goals_screen(&f.db, today).unwrap();
    assert_eq!(screen.currency, "USD");
    let mut sets = screen.sets.clone();
    let shown = screen.sets.clone();
    let edit = |sets: Vec<SetForm>| GoalsEdit {
        currency: "USD".into(),
        shown: shown.clone(),
        sets,
        ..Default::default()
    };

    // Saved as shown, the CAD figure stays as typed, even after a new rate.
    f.db.write(|w| {
        w.save_fx_rate(&FxRate::new(
            day("2026-05-01"),
            Currency::USD,
            Currency::CAD,
            dec("1.6"),
            FxSource::Manual,
        ))
    })
    .unwrap();
    screens::save_goals(&mut f.db, &edit(sets.clone()), today).unwrap();
    assert!(goal_sets(&f.db).unwrap()[0].usd.is_empty());

    sets[0].buckets[0].target = "900".into();
    screens::save_goals(&mut f.db, &edit(sets), today).unwrap();
    assert_eq!(
        screens::goals_screen(&f.db, today).unwrap().sets[0].buckets[0].target,
        "900"
    );
    let stored = goal_sets(&f.db).unwrap();
    assert_eq!(stored[0].usd.len(), 1);
    screens::set_dashboard_currency(&mut f.db, "CAD").unwrap();
    let screen = screens::goals_screen(&f.db, today).unwrap();
    assert_ne!(screen.sets[0].buckets[0].target, "900");
    assert_eq!(goal_sets(&f.db).unwrap(), stored);
}

/// Saves the account form for a new account of `kind`.
fn add_account(db: &mut Db, name: &str, kind: &str) -> AccountId {
    let input = screens::AccountInput {
        id: String::new(),
        name: name.to_string(),
        institution: String::new(),
        type_id: type_id(db, kind).to_string(),
        tax_treatment_id: String::new(),
        group_id: String::new(),
        currency: "CAD".to_string(),
        default_ownership: "100".to_string(),
        credit_limit: String::new(),
        number_hint: String::new(),
        opened_on: String::new(),
        notes: String::new(),
        asset_class_id: String::new(),
        classify_by_holdings: true,
        cost_basis: None,
    };
    screens::save_account(db, &input).unwrap().parse().unwrap()
}

#[test]
fn a_new_credit_card_goes_in_the_bucket_holding_the_most_cash() {
    let mut db = Db::open_in_memory().unwrap();
    let cash_type = type_id(&db, "Cash");
    let small = Account::new("Small savings", cash_type, Currency::CAD);
    let large = Account::new("Large savings", cash_type, Currency::CAD);
    let house = Bucket {
        sort_order: 1,
        ..Bucket::new("House fund", "")
    };
    let spending = Bucket {
        sort_order: 2,
        ..Bucket::new("Spending", "")
    };
    db.write(|w| {
        w.create_account(&small)?;
        w.create_account(&large)?;
        w.create_bucket(&house)?;
        w.create_bucket(&spending)?;
        Ok(())
    })
    .unwrap();

    // With no cash account in a bucket, the card waits to be sorted.
    let unsorted = add_account(&mut db, "First card", "Credit card");
    assert_eq!(
        assignments(&db).unwrap().get(&Item::Account(unsorted)),
        None
    );

    db.write(|w| {
        w.set_bucket(Item::Account(small.id), Some(house.id))?;
        w.set_bucket(Item::Account(large.id), Some(spending.id))?;
        Ok(())
    })
    .unwrap();
    // Nothing in either yet: the first such bucket.
    let empty = add_account(&mut db, "Second card", "Credit card");
    assert_eq!(assignments(&db).unwrap()[&Item::Account(empty)], house.id);

    for (account, amount) in [(&small, "100"), (&large, "900")] {
        db.write(|w| {
            w.save_entry(&Entry::new(
                account,
                day("2026-06-30"),
                vec![cash(amount, Currency::CAD)],
            ))
        })
        .unwrap();
    }
    // A fund in an unsorted cash account doesn't make its bucket a choice.
    let other = Account::new("Other savings", cash_type, Currency::CAD);
    let investments = Bucket {
        sort_order: 3,
        ..Bucket::new("Investments", "")
    };
    let class = db.asset_classes().unwrap()[0].id;
    let fund = Security::new(
        SecurityKind::CashLike,
        Some("EXMM"),
        "Example Money Market",
        Currency::CAD,
        class,
    );
    db.write(|w| {
        w.create_account(&other)?;
        w.create_bucket(&investments)?;
        w.create_security(&fund)?;
        let mut entry = Entry::new(&other, day("2026-06-30"), vec![]);
        entry.holdings = vec![Holding::new(fund.id, dec("5000"))];
        w.save_entry(&entry)?;
        w.set_bucket(Item::Security(fund.id), Some(investments.id))?;
        Ok(())
    })
    .unwrap();

    let card = add_account(&mut db, "Third card", "Credit card");
    let loan = add_account(&mut db, "Car loan", "Loan");
    let line = add_account(&mut db, "Credit line", "Line of credit");
    let sorted = assignments(&db).unwrap();
    assert_eq!(sorted[&Item::Account(card)], spending.id);
    assert_eq!(sorted.get(&Item::Account(loan)), None);
    assert_eq!(sorted.get(&Item::Account(line)), None);
    // A card already sorted, or still unsorted, is left where it is.
    assert_eq!(sorted[&Item::Account(empty)], house.id);
    assert_eq!(sorted.get(&Item::Account(unsorted)), None);
}

#[test]
fn a_preview_shows_what_saving_would_and_writes_nothing() {
    let mut f = fixture();
    let bonds = add(&mut f.db, "Bonds", "Investments");
    let today = day("2026-12-31");
    save(
        &mut f.db,
        vec![set("2027-12-31", "", &[(&bonds, "5")])],
        today,
    )
    .unwrap();
    let before = goal_sets(&f.db).unwrap();

    let shown = screens::goals_screen(&f.db, today).unwrap();
    let mut form = shown.sets[0].clone();
    form.date = "2028-12-31".into();
    form.buckets[0].target = "900".into();
    let edit = GoalsEdit {
        currency: "CAD".into(),
        sets: vec![form],
        shown: shown.sets.clone(),
        rent_now: "1200".into(),
        ..Default::default()
    };
    let preview = screens::preview_goals(&f.db, &edit, today).unwrap();
    assert_eq!(goal_sets(&f.db).unwrap(), before);
    assert_eq!(preview.columns[0].date, "2028-12-31");
    assert_eq!(row(&preview, "Investments")[0][0], "900");
    assert_eq!(row(&preview, "Net worth")[0][0], "900");

    screens::save_goals(&mut f.db, &edit, today).unwrap();
    assert_eq!(screens::goals_screen(&f.db, today).unwrap(), preview);
}

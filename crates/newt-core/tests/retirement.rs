//! Retirement levels and sources (spec 031), with made-up round numbers.

use chrono::NaiveDate;
use newt_core::db::Db;
use newt_core::model::{Account, Entry, EntryPart, FxRate, FxSource, PartKind};
use newt_core::retirement::{SourceKind, desired_income, levels};
use newt_core::screens::{self, BucketPlace, LevelInput, SourceForm, SourcesEdit};
use newt_core::{Currency, Money, Queries};

fn today() -> NaiveDate {
    NaiveDate::from_ymd_opt(2026, 6, 1).unwrap()
}

fn account(db: &mut Db, name: &str, balance: &str) -> String {
    let type_id = db
        .account_types()
        .unwrap()
        .into_iter()
        .find(|t| t.name == "Cash")
        .unwrap()
        .id;
    let account = Account::new(name, type_id, Currency::CAD);
    let money = Money::new(balance.parse().unwrap(), Currency::CAD);
    let entry = Entry::new(
        &account,
        NaiveDate::from_ymd_opt(2026, 5, 1).unwrap(),
        vec![EntryPart::new(PartKind::Cash, money)],
    );
    db.write(|w| {
        w.create_account(&account)?;
        w.save_entry(&entry)
    })
    .unwrap();
    account.id.to_string()
}

fn bucket(db: &mut Db, name: &str, account: &str) -> String {
    let input = screens::BucketInput {
        name: name.to_string(),
        ..Default::default()
    };
    let id = screens::save_bucket(db, &input).unwrap();
    screens::set_item_bucket(db, screens::ItemKind::Account, account, &id).unwrap();
    id
}

fn source(name: &str, kind: SourceKind, total: &str, cash: &str) -> SourceForm {
    SourceForm {
        key: name.to_string(),
        name: name.to_string(),
        kind: Some(kind),
        total_rate: total.to_string(),
        cash_rate: cash.to_string(),
        ..Default::default()
    }
}

/// 500,000 of investments, 200,000 of real estate, a 300,000 home and 100,000
/// in no source.
fn set_up() -> (Db, SourcesEdit) {
    let mut db = Db::open_in_memory().unwrap();
    let invest = account(&mut db, "Fund", "500000");
    let rental = account(&mut db, "Rental", "200000");
    let home = account(&mut db, "Home", "300000");
    account(&mut db, "Loose", "100000");
    let funds = bucket(&mut db, "Funds", &invest);
    let rentals = bucket(&mut db, "Rentals", &rental);
    let edit = SourcesEdit {
        sources: vec![
            source("Stocks", SourceKind::Investment, "4", "2"),
            source("Property", SourceKind::RealEstate, "5", "3"),
            source("House", SourceKind::Residence, "4", "0"),
        ],
        buckets: vec![
            BucketPlace {
                bucket_id: funds,
                source: "Stocks".to_string(),
            },
            BucketPlace {
                bucket_id: rentals,
                source: "Property".to_string(),
            },
        ],
        home: vec![home],
    };
    screens::save_retirement_sources(&mut db, &edit).unwrap();
    (db, edit)
}

fn level(db: &mut Db, name: &str, income: &str) {
    let input = LevelInput {
        name: name.to_string(),
        income: income.to_string(),
        ..Default::default()
    };
    screens::save_retirement_level(db, &input, &LevelInput::default(), "CAD").unwrap();
}

#[test]
fn counts_four_ways_and_judges_each_level() {
    let (mut db, _) = set_up();
    // Cash 16,000; investments 20,000; real estate 30,000; home 42,000.
    for (name, income) in [
        ("F", "50000"),
        ("A", "16000"),
        ("B", "20000"),
        ("C", "30,000"),
        ("D", "$42000"),
    ] {
        level(&mut db, name, income);
    }
    screens::save_desired_income(&mut db, "60000", "", "CAD").unwrap();
    let screen = screens::retirement_screen(&db, today()).unwrap();

    let totals: Vec<&str> = screen.steps.iter().map(|s| s.total.as_str()).collect();
    assert_eq!(totals, ["$16,000", "$20,000", "$30,000", "$42,000"]);
    assert_eq!(screen.steps[1].added, "+$4,000");
    let status: Vec<&str> = screen
        .levels
        .iter()
        .map(|l| l.status.as_deref().unwrap())
        .collect();
    assert_eq!(
        status,
        [
            "Cash Only",
            "RE Bonus",
            "With Real Estate",
            "With Residence",
            "Not Started"
        ]
    );
    // Net worth 1,100,000, of which the home is 300,000. Without it:
    // 300,000 + 800,000 x 60,000 / 30,000. With it: 1,100,000 x 60,000 / 42,000.
    assert_eq!(screen.steps[2].required.as_deref(), Some("$1.9M"));
    assert_eq!(screen.steps[3].required.as_deref(), Some("$1.57M"));
    assert_eq!(screen.steps[2].used.as_deref(), Some("200.00%"));
    assert_eq!(screen.unplaced.as_deref(), Some("$100,000"));
    assert_eq!(screen.milestones[0].name, "F");
    assert_eq!(screen.milestones[1].name, "B - Cash Only");
    assert_eq!(
        screen.steps[0].detail,
        "2% on Stocks ($500k), 3% on Property ($200k)"
    );
}

#[test]
fn refuses_bad_input_and_frees_a_deleted_source() {
    let (mut db, mut edit) = set_up();
    let refused = screens::save_retirement_level(
        &mut db,
        &LevelInput::default(),
        &LevelInput::default(),
        "CAD",
    );
    assert!(refused.is_err());
    let screen = screens::retirement_screen(&db, today()).unwrap();
    for (form, row) in edit.sources.iter_mut().zip(&screen.sources) {
        form.id = row.id.clone();
    }
    let mut too_high = edit.clone();
    too_high.sources[0].total_rate = "101".to_string();
    let error = screens::save_retirement_sources(&mut db, &too_high).unwrap_err();
    assert_eq!(error.field.as_deref(), Some("sources.0.total_rate"));

    edit.sources.remove(1);
    screens::save_retirement_sources(&mut db, &edit).unwrap();
    let screen = screens::retirement_screen(&db, today()).unwrap();
    assert_eq!(screen.sources.len(), 2);
    assert_eq!(screen.unplaced.as_deref(), Some("$300,000"));
}

#[test]
fn a_file_replaces_everything_or_is_refused() {
    let (mut db, _) = set_up();
    let file = r#"
        desired_income = "40000"
        home = ["home"]
        [[level]]
        name = "Basics"
        income = "10000"
        [[source]]
        name = "All"
        kind = "investment"
        total_rate = "4"
        cash_rate = "1.25"
        buckets = ["funds"]
    "#;
    let read = newt_core::retirement::read_file(&db, file).unwrap();
    db.write(|w| w.replace_retirement(&read)).unwrap();
    let screen = screens::retirement_screen(&db, today()).unwrap();
    assert_eq!(screen.sources.len(), 1);
    assert_eq!(screen.steps[0].total, "$6,250");

    let unknown = file.replace("\"funds\"", "\"Nope\"");
    assert!(newt_core::retirement::read_file(&db, &unknown).is_err());
}

#[test]
fn a_home_without_a_residence_source_stays_in_the_totals() {
    let (mut db, mut edit) = set_up();
    let screen = screens::retirement_screen(&db, today()).unwrap();
    for (form, row) in edit.sources.iter_mut().zip(&screen.sources) {
        form.id = row.id.clone();
    }
    edit.sources.pop();
    screens::save_retirement_sources(&mut db, &edit).unwrap();
    // The 300,000 home is back with what is in no source.
    let screen = screens::retirement_screen(&db, today()).unwrap();
    assert_eq!(screen.unplaced.as_deref(), Some("$400,000"));
}

#[test]
fn a_dry_run_refuses_what_a_save_would() {
    let (mut db, _) = set_up();
    let file = r#"
        [[source]]
        name = "All"
        kind = "investment"
        total_rate = "400"
        cash_rate = "1"
    "#;
    let check = |db: &mut Db, text: &str| {
        let read = newt_core::retirement::read_file(db, text)?;
        newt_core::retirement::check_replace(db, &read)
    };
    assert!(check(&mut db, file).is_err());
    assert!(check(&mut db, &file.replace("400", "4.125")).is_err());
    let good = file.replace("400", "4.25");
    check(&mut db, &good).unwrap();
    let screen = screens::retirement_screen(&db, today()).unwrap();
    assert_eq!(screen.sources.len(), 3, "a check saves nothing");
    let house = good.replace("\"investment\"", "\"residence\"") + "buckets = [\"Funds\"]";
    assert!(newt_core::retirement::read_file(&db, &house).is_err());
}

#[test]
fn says_why_there_is_no_milestone() {
    let (mut db, mut edit) = set_up();
    level(&mut db, "A", "1000");
    let screen = screens::retirement_screen(&db, today()).unwrap();
    assert_eq!(screen.milestone_note, "Nothing left to reach.");
    for (form, row) in edit.sources.iter_mut().zip(&screen.sources) {
        form.id = row.id.clone();
        form.cash_rate = "0".to_string();
    }
    screens::save_retirement_sources(&mut db, &edit).unwrap();
    let screen = screens::retirement_screen(&db, today()).unwrap();
    assert!(screen.milestones.is_empty());
    assert_eq!(screen.milestone_note, "No source pays anything yet.");
}

#[test]
fn usd_figures_keep_their_currency_and_switching_changes_nothing() {
    let (mut db, _) = set_up();
    db.write(|w| {
        w.save_fx_rate(&FxRate::new(
            NaiveDate::from_ymd_opt(2026, 1, 1).unwrap(),
            Currency::USD,
            Currency::CAD,
            "1.25".parse().unwrap(),
            FxSource::Manual,
        ))
    })
    .unwrap();
    level(&mut db, "A", "16000");
    screens::set_dashboard_currency(&mut db, "USD").unwrap();
    let screen = screens::retirement_screen(&db, today()).unwrap();
    assert_eq!(screen.currency, "USD");
    assert_eq!(screen.steps[0].total, "$12,800");
    let form = screen.levels[0].form.clone();
    assert_eq!(form.income, "12800");

    // Saved as opened, the CAD figure stays CAD.
    screens::save_retirement_level(&mut db, &form, &form, "USD").unwrap();
    assert_eq!(levels(&db).unwrap()[0].income.currency, Currency::CAD);

    screens::save_desired_income(&mut db, "40000", "", "USD").unwrap();
    let mut typed = form.clone();
    typed.income = "10000".into();
    screens::save_retirement_level(&mut db, &typed, &form, "USD").unwrap();
    screens::set_dashboard_currency(&mut db, "CAD").unwrap();
    let screen = screens::retirement_screen(&db, today()).unwrap();
    assert_eq!(screen.levels[0].form.income, "12500");
    assert_eq!(screen.desired_income, "50,000");
    screens::save_desired_income(&mut db, "50,000", "50,000", "CAD").unwrap();
    assert_eq!(
        desired_income(&db).unwrap().unwrap().currency,
        Currency::USD
    );
}

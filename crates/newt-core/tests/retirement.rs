//! Retirement levels and sources (spec 031), with made-up round numbers.

use chrono::NaiveDate;
use newt_core::db::Db;
use newt_core::ids::AssetClassId;
use newt_core::model::{Account, AssetClass, Entry, EntryPart, FxRate, FxSource, PartKind};
use newt_core::retirement::{SourceKind, desired_income, levels};
use newt_core::screens::{
    self, ClassPlace, IncomeInput, LevelInput, SourceForm, SourcesEdit, retirement_screen,
    retirement_screen_at,
};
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

/// A new top-level class holding the whole of `account`.
fn class_of(db: &mut Db, name: &str, account: &str) -> String {
    let class = AssetClass::new(name, None, 20);
    db.write(|w| w.create_asset_class(&class)).unwrap();
    put_in_class(db, account, class.id);
    class.id.to_string()
}

fn put_in_class(db: &mut Db, account: &str, class: AssetClassId) {
    let mut account = db
        .accounts()
        .unwrap()
        .into_iter()
        .find(|a| a.id.to_string() == account)
        .unwrap();
    account.asset_class_id = Some(class);
    db.write(|w| w.update_account(&account)).unwrap();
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
    let funds = class_of(&mut db, "Funds", &invest);
    let rentals = class_of(&mut db, "Rentals", &rental);
    let edit = SourcesEdit {
        sources: vec![
            source("Stocks", SourceKind::Investment, "4", "2"),
            source("Property", SourceKind::RealEstate, "5", "3"),
            source("House", SourceKind::Residence, "4", "0"),
        ],
        classes: vec![
            ClassPlace {
                class_id: funds,
                source: "Stocks".to_string(),
            },
            ClassPlace {
                class_id: rentals,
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
    let current = screen.current.as_ref().unwrap();
    assert_eq!(
        (&*current.yearly, &*current.monthly, &*current.cash),
        ("$30,000", "$2,500", "$16,000")
    );
    // D, 42,000: 16,000, 20,000, 30,000 and 42,000 of it, rounded down.
    let d = screen.levels.iter().find(|l| l.name == "D").unwrap();
    let bars: Vec<&str> = d.progress.iter().map(|p| p.pct.as_str()).collect();
    assert_eq!(bars, ["38", "47", "71", "100"]);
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
        classes = ["funds"]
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
    let house = good.replace("\"investment\"", "\"residence\"") + "classes = [\"Funds\"]";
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

#[test]
fn a_class_below_another_counts_with_it_unless_placed() {
    let (mut db, mut edit) = set_up();
    let loose = account(&mut db, "Below", "50000");
    let funds: AssetClassId = edit.classes[0].class_id.parse().unwrap();
    let below = AssetClass::new("Below funds", Some(funds), 1);
    db.write(|w| w.create_asset_class(&below)).unwrap();
    put_in_class(&mut db, &loose, below.id);
    let value = |db: &Db| {
        let screen = screens::retirement_screen(db, today()).unwrap();
        screen
            .sources
            .iter()
            .map(|s| s.value.clone())
            .collect::<Vec<_>>()
    };
    assert_eq!(value(&db), ["$550,000", "$200,000", "$300,000"]);

    let screen = screens::retirement_screen(&db, today()).unwrap();
    let row = screen
        .classes
        .iter()
        .find(|c| c.name == "Below funds")
        .unwrap();
    assert_eq!(row.parent.as_deref(), Some("Funds"));
    assert_eq!(row.source_id, "");
    for (form, row) in edit.sources.iter_mut().zip(&screen.sources) {
        form.id = row.id.clone();
    }
    edit.classes.push(ClassPlace {
        class_id: below.id.to_string(),
        source: "Property".to_string(),
    });
    screens::save_retirement_sources(&mut db, &edit).unwrap();
    assert_eq!(value(&db), ["$500,000", "$250,000", "$300,000"]);
}

fn income(name: &str, amount: &str, start: &str, end: &str, indexed: bool) -> IncomeInput {
    IncomeInput {
        name: name.to_string(),
        amount: amount.to_string(),
        currency: "CAD".to_string(),
        start_age: start.to_string(),
        end_age: end.to_string(),
        indexed,
        ..Default::default()
    }
}

/// `set_up` with its sources saved, a level above what they pay and someone
/// who turns 50 this year.
fn with_incomes(list: &[IncomeInput]) -> Db {
    let (mut db, edit) = set_up();
    screens::save_retirement_sources(&mut db, &edit).unwrap();
    let level = LevelInput {
        name: "Plenty".to_string(),
        income: "60000".to_string(),
        ..Default::default()
    };
    screens::save_retirement_level(&mut db, &level, &LevelInput::default(), "CAD").unwrap();
    screens::save_desired_income(&mut db, "60000", "", "CAD").unwrap();
    screens::save_retirement_assumptions(&mut db, "1976", "", today()).unwrap();
    for i in list {
        screens::save_retirement_income(&mut db, i).unwrap();
    }
    db
}

#[test]
fn pensions_count_from_their_start_age() {
    let plain = retirement_screen(&with_incomes(&[]), today()).unwrap();
    let db = with_incomes(&[
        income("Government", "12000", "65", "", true),
        income("Company", "20000", "60", "", true),
        income("Bridge", "5000", "60", "65", true),
    ]);

    // Today nothing is paid yet, so every figure is as without them.
    let now = retirement_screen(&db, today()).unwrap();
    assert_eq!(now.ages, [60, 65]);
    assert_eq!(now.age, None);
    assert_eq!(now.income_total.as_deref(), Some("$0"));
    assert_eq!(now.steps, plain.steps);
    // The two databases have their own IDs.
    let paid =
        |s: &screens::RetirementScreen| (s.levels[0].status.clone(), s.levels[0].progress.clone());
    assert_eq!(paid(&now), paid(&plain));
    assert!(now.incomes.iter().all(|i| i.counts.is_none()));

    let at_60 = retirement_screen_at(&db, today(), Some(60)).unwrap();
    assert_eq!(at_60.income_total.as_deref(), Some("$25,000"));
    // The bridge stops at 65.
    let at_65 = retirement_screen_at(&db, today(), Some(65)).unwrap();
    assert_eq!(at_65.income_total.as_deref(), Some("$32,000"));
    let current = at_65.current.unwrap();
    assert_eq!(current.pensions.as_deref(), Some("$32,000"));
    assert_eq!(current.savings, plain.current.unwrap().yearly);
    assert!(at_65.steps[0].added.starts_with("+$32,000 pensions"));
    // An age that changes nothing is today.
    let other = retirement_screen_at(&db, today(), Some(70)).unwrap();
    assert_eq!(other.age, None);
}

#[test]
fn pensions_lower_the_net_worth_a_desired_income_needs() {
    // 60,000 of which the pension pays all.
    let db = with_incomes(&[income("Company", "60000", "60", "", true)]);
    let at_60 = retirement_screen_at(&db, today(), Some(60)).unwrap();
    assert_eq!(at_60.levels[0].status.as_deref(), Some("Cash Only"));
    // Only the home is needed, and nothing when it is sold too.
    let required: Vec<_> = at_60.steps.iter().map(|s| s.required.clone()).collect();
    assert_eq!(
        required,
        ["$300k", "$300k", "$300k", "$0"].map(|t| Some(t.to_string()))
    );
    assert!(at_60.milestones.is_empty());
}

#[test]
fn an_income_that_does_not_rise_is_shown_in_todays_money() {
    let db = with_incomes(&[income("Annuity", "10000", "60", "", false)]);
    // Ten years at 2%.
    let at_60 = retirement_screen_at(&db, today(), Some(60)).unwrap();
    assert_eq!(at_60.incomes[0].counts.as_deref(), Some("$8,203"));
    assert_eq!(at_60.incomes[0].amount, "$10,000");
}

#[test]
fn an_income_already_being_paid_counts_today() {
    let db = with_incomes(&[income("Survivor", "1200", "40", "", false)]);
    let now = retirement_screen(&db, today()).unwrap();
    assert_eq!(now.incomes[0].counts.as_deref(), Some("$1,200"));
    assert!(now.ages.is_empty());
}

#[test]
fn pensions_are_changed_deleted_and_checked() {
    let mut db = with_incomes(&[income("Company", "1000", "60", "", true)]);
    let mut form = retirement_screen(&db, today()).unwrap().incomes[0]
        .form
        .clone();
    form.amount = "2000".to_string();
    form.end_age = "70".to_string();
    screens::save_retirement_income(&mut db, &form).unwrap();
    let rows = retirement_screen(&db, today()).unwrap().incomes;
    assert_eq!(rows.len(), 1);
    assert_eq!(
        (rows[0].amount.as_str(), rows[0].end_age),
        ("$2,000", Some(70))
    );

    for bad in [
        income("", "1", "60", "", true),
        income("A", "0", "60", "", true),
        income("A", "1", "", "", true),
        income("A", "1", "121", "", true),
        income("A", "1", "65", "65", true),
    ] {
        assert!(
            screens::save_retirement_income(&mut db, &bad).is_err(),
            "{bad:?}"
        );
    }
    assert!(screens::save_retirement_assumptions(&mut db, "1976", "25", today()).is_err());
    assert!(screens::save_retirement_assumptions(&mut db, "soon", "2", today()).is_err());

    screens::delete_retirement_income(&mut db, &rows[0].id).unwrap();
    assert!(retirement_screen(&db, today()).unwrap().incomes.is_empty());
}

#[test]
fn without_a_birth_year_no_pension_counts() {
    let mut db = with_incomes(&[income("Company", "1000", "60", "", true)]);
    screens::save_retirement_assumptions(&mut db, "", "", today()).unwrap();
    let screen = retirement_screen(&db, today()).unwrap();
    assert!(screen.ages.is_empty());
    assert_eq!(screen.incomes[0].counts, None);
}

#[test]
fn usd_and_cad_agree_on_a_level_the_pensions_just_meet() {
    let mut db = Db::open_in_memory().unwrap();
    let rate = FxRate::new(
        today(),
        Currency::USD,
        Currency::CAD,
        "1.36".parse().unwrap(),
        FxSource::Manual,
    );
    db.write(|w| w.save_fx_rate(&rate)).unwrap();
    let level = LevelInput {
        name: "Plenty".to_string(),
        income: "60000".to_string(),
        ..Default::default()
    };
    screens::save_retirement_level(&mut db, &level, &LevelInput::default(), "CAD").unwrap();
    screens::save_retirement_assumptions(&mut db, "1976", "2", today()).unwrap();
    for name in ["One", "Two"] {
        let paid = income(name, "30000", "40", "", true);
        screens::save_retirement_income(&mut db, &paid).unwrap();
    }
    for currency in ["CAD", "USD"] {
        screens::set_dashboard_currency(&mut db, currency).unwrap();
        let screen = retirement_screen(&db, today()).unwrap();
        assert_eq!(
            screen.levels[0].status.as_deref(),
            Some("Cash Only"),
            "{currency}"
        );
    }
}

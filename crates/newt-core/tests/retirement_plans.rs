//! Retirement plans and what a simulation of one works from (spec 048), with
//! made-up round numbers.

use chrono::NaiveDate;
use newt_core::db::Db;
use newt_core::ids::{AssetClassId, RetirementRunId};
use newt_core::model::{Account, AssetClass, Entry, EntryPart, PartKind, TargetLine, TargetSet};
use newt_core::retirement_incomes::Income;
use newt_core::retirement_plans::{
    InvestedAs, Missing, Plan, Prepared, SavedRun, class_behaviours, plans, prepare, saved_runs,
};
use newt_core::simulation::Behaviour;
use newt_core::{Currency, Ledger, Money, Queries};

fn today() -> NaiveDate {
    NaiveDate::from_ymd_opt(2026, 6, 1).unwrap()
}

fn d(text: &str) -> newt_core::Decimal {
    text.parse().unwrap()
}

fn cad(text: &str) -> Money {
    Money::new(d(text), Currency::CAD)
}

fn class(db: &Db, name: &str) -> AssetClassId {
    db.asset_classes()
        .unwrap()
        .into_iter()
        .find(|c| c.name == name)
        .unwrap()
        .id
}

/// An account of the Cash type holding `balance`, in `class`, under a tax
/// treatment if named.
fn account(
    db: &mut Db,
    name: &str,
    balance: &str,
    class_name: &str,
    treatment: Option<&str>,
) -> Account {
    let type_id = db
        .account_types()
        .unwrap()
        .into_iter()
        .find(|t| t.name == "Property")
        .unwrap()
        .id;
    let mut account = Account::new(name, type_id, Currency::CAD);
    account.asset_class_id = Some(class(db, class_name));
    account.tax_treatment_id = treatment.map(|name| {
        db.tax_treatments()
            .unwrap()
            .into_iter()
            .find(|t| t.name == name)
            .unwrap()
            .id
    });
    let entry = Entry::new(
        &account,
        NaiveDate::from_ymd_opt(2026, 5, 1).unwrap(),
        vec![EntryPart::new(PartKind::Other, cad(balance))],
    );
    db.write(|w| {
        w.create_account(&account)?;
        w.save_entry(&entry)
    })
    .unwrap();
    account
}

fn born(db: &mut Db, year: &str) {
    db.write(|w| {
        w.set_setting("projection_birth_year", year)?;
        w.set_setting("projection_saving", "12000")
    })
    .unwrap();
}

fn plan() -> Plan {
    Plan {
        retire_age: Some(60),
        must: Some(cad("30000")),
        nice: cad("10000"),
        ..Plan::new("Base")
    }
}

fn prepared(db: &Db, plan: &Plan) -> Result<Prepared, Missing> {
    let ledger = Ledger::load(db).unwrap();
    prepare(db, &ledger, plan, today(), Currency::CAD).unwrap()
}

#[test]
fn the_starting_classes_have_a_behaviour_and_their_children_follow() {
    let db = Db::open_in_memory().unwrap();
    let set = class_behaviours(&db).unwrap();
    assert_eq!(set.len(), 4);
    assert_eq!(set[&class(&db, "Equities")], Behaviour::UsStocks);
    assert_eq!(set[&class(&db, "Fixed income")], Behaviour::UsBonds);
    assert_eq!(set[&class(&db, "Cash")], Behaviour::UsBills);
    assert_eq!(set[&class(&db, "Real estate")], Behaviour::HomeAndRent);
    let classes = db.asset_classes().unwrap();
    assert_eq!(
        newt_core::retirement_plans::behaviour_of(&classes, &set, class(&db, "US equity")),
        Behaviour::UsStocks
    );
    assert_eq!(
        newt_core::retirement_plans::behaviour_of(&classes, &set, class(&db, "Other")),
        Behaviour::LeaveOut
    );
}

#[test]
fn money_left_out_and_the_home_are_not_simulated() {
    let mut db = Db::open_in_memory().unwrap();
    account(&mut db, "Fund", "300000", "Equities", None);
    account(&mut db, "Shelter", "100000", "Fixed income", Some("TFSA"));
    account(&mut db, "Car", "20000", "Other", None);
    let home = account(&mut db, "Home", "500000", "Real estate", None);
    db.write(|w| w.set_home(&[home.id].into())).unwrap();

    assert_eq!(prepared(&db, &plan()).unwrap_err(), Missing::BirthYear);
    born(&mut db, "1980");
    assert_eq!(
        prepared(&db, &Plan::new("Empty")).unwrap_err(),
        Missing::RetireAge
    );

    let p = prepared(&db, &plan()).unwrap();
    let inputs = p.inputs;
    assert_eq!(inputs.age, 46);
    assert_eq!(inputs.savings, d("400000"));
    assert_eq!(inputs.saving, d("12000"));
    assert_eq!(inputs.taxed_share, d("0.75"));
    assert_eq!(
        inputs.mix.shares,
        [
            (Behaviour::UsBonds, d("0.25")),
            (Behaviour::UsStocks, d("0.75"))
        ]
    );
    assert_eq!(p.left_out, [("Other".to_string(), d("20000"))]);
}

#[test]
fn a_new_class_follows_its_parent_until_set() {
    let mut db = Db::open_in_memory().unwrap();
    born(&mut db, "1980");
    let equities = class(&db, "Equities");
    let small = AssetClass::new("Small companies", Some(equities), 9);
    db.write(|w| w.create_asset_class(&small)).unwrap();
    account(&mut db, "Fund", "1000", "Small companies", None);
    let shares = |db: &Db| prepared(db, &plan()).unwrap().inputs.mix.shares;
    assert_eq!(shares(&db), [(Behaviour::UsStocks, d("1"))]);
    db.write(|w| w.set_behaviour(small.id, Some(Behaviour::BiggerSwings)))
        .unwrap();
    assert_eq!(shares(&db), [(Behaviour::BiggerSwings, d("1"))]);
}

#[test]
fn targets_leave_out_the_homes_part_of_its_class() {
    let mut db = Db::open_in_memory().unwrap();
    born(&mut db, "1980");
    account(&mut db, "Fund", "100000", "Equities", None);
    account(&mut db, "Rental", "100000", "Real estate", None);
    let home = account(&mut db, "Home", "300000", "Real estate", None);
    db.write(|w| w.set_home(&[home.id].into())).unwrap();
    let targeted = Plan {
        invested_as: InvestedAs::Targets,
        ..plan()
    };
    assert_eq!(prepared(&db, &targeted).unwrap_err(), Missing::Targets);

    let line = |db: &Db, name, share: &str| {
        TargetLine::new(
            class(db, name),
            newt_core::model::Share::new(d(share)).unwrap(),
        )
    };
    let set = TargetSet::new(
        NaiveDate::from_ymd_opt(2026, 1, 1).unwrap(),
        vec![
            line(&db, "Equities", "0.2"),
            line(&db, "Real estate", "0.8"),
        ],
    );
    db.write(|w| w.save_target_set(&set)).unwrap();
    // A quarter of the real estate is not the home: 0.8 × 0.25 against 0.2.
    let p = prepared(&db, &targeted).unwrap();
    assert_eq!(
        p.inputs.mix.shares,
        [
            (Behaviour::HomeAndRent, d("0.5")),
            (Behaviour::UsStocks, d("0.5"))
        ]
    );
    assert_eq!(p.inputs.savings, d("200000"));
}

#[test]
fn targets_find_the_home_in_a_class_below_or_above_the_targeted_one() {
    // The home in a class below a targeted parent, then in the parent above
    // a targeted class: either way a quarter of the real estate counts.
    for home_below in [true, false] {
        let mut db = Db::open_in_memory().unwrap();
        born(&mut db, "1980");
        let real = class(&db, "Real estate");
        db.write(|w| {
            w.create_asset_class(&AssetClass::new("Rentals", Some(real), 1))?;
            w.create_asset_class(&AssetClass::new("House", Some(real), 2))
        })
        .unwrap();
        account(&mut db, "Fund", "100000", "Equities", None);
        account(&mut db, "Rental", "100000", "Rentals", None);
        let holder = if home_below { "House" } else { "Real estate" };
        let home = account(&mut db, "Home", "300000", holder, None);
        db.write(|w| w.set_home(&[home.id].into())).unwrap();
        let mut lines = vec![("Equities", "0.2"), ("Real estate", "0.8")];
        if !home_below {
            lines.push(("Rentals", "1"));
        }
        let lines = lines
            .into_iter()
            .map(|(name, share)| {
                let share = newt_core::model::Share::new(d(share)).unwrap();
                TargetLine::new(class(&db, name), share)
            })
            .collect();
        let set = TargetSet::new(NaiveDate::from_ymd_opt(2026, 1, 1).unwrap(), lines);
        db.write(|w| w.save_target_set(&set)).unwrap();
        let targeted = Plan {
            invested_as: InvestedAs::Targets,
            ..plan()
        };
        assert_eq!(
            prepared(&db, &targeted).unwrap().inputs.mix.shares,
            [
                (Behaviour::HomeAndRent, d("0.5")),
                (Behaviour::UsStocks, d("0.5"))
            ],
            "home below: {home_below}"
        );
    }
}

#[test]
fn a_plan_that_was_never_saved_is_checked_before_it_runs() {
    let mut db = Db::open_in_memory().unwrap();
    born(&mut db, "1980");
    account(&mut db, "Fund", "1000", "Equities", None);
    let ledger = Ledger::load(&db).unwrap();
    let bad = Plan {
        tax_rate: d("1"),
        ..plan()
    };
    assert!(prepare(&db, &ledger, &bad, today(), Currency::CAD).is_err());
}

#[test]
fn pensions_and_the_plans_own_saving_are_taken() {
    let mut db = Db::open_in_memory().unwrap();
    born(&mut db, "1980");
    account(&mut db, "Fund", "1000", "Equities", None);
    let pension = Income {
        id: Default::default(),
        name: "State pension".into(),
        amount: cad("8000"),
        start_age: 65,
        end_age: None,
        indexed: true,
    };
    db.write(|w| w.save_retirement_income(&pension)).unwrap();
    let own = Plan {
        saving: Some(cad("5000")),
        cut_on: false,
        ..plan()
    };
    let inputs = prepared(&db, &own).unwrap().inputs;
    assert_eq!(inputs.saving, d("5000"));
    assert_eq!(inputs.cut, None);
    assert_eq!(inputs.pensions_at(65), d("8000"));
}

#[test]
fn plans_and_results_are_saved_changed_and_deleted() {
    let mut db = Db::open_in_memory().unwrap();
    let mut saved = plan();
    db.write(|w| w.save_plan(&saved)).unwrap();
    assert_eq!(plans(&db).unwrap(), [saved.clone()]);
    saved.name = "Later".into();
    saved.retire_age = Some(62);
    saved.saving = Some(cad("1000"));
    db.write(|w| w.save_plan(&saved)).unwrap();
    assert_eq!(plans(&db).unwrap(), [saved.clone()]);

    let run = SavedRun {
        id: RetirementRunId::new(),
        plan_id: saved.id,
        plan_name: saved.name.clone(),
        date: today(),
        savings: cad("400000"),
        chance: d("0.875"),
        chance_without_cuts: d("0.75"),
    };
    db.write(|w| w.save_run(&run)).unwrap();
    db.write(|w| w.delete_plan(saved.id)).unwrap();
    assert!(plans(&db).unwrap().is_empty());
    assert_eq!(saved_runs(&db).unwrap(), std::slice::from_ref(&run));
    db.write(|w| w.delete_run(run.id)).unwrap();
    assert!(saved_runs(&db).unwrap().is_empty());

    for bad in [
        Plan {
            name: " ".into(),
            ..plan()
        },
        Plan {
            retire_age: Some(95),
            ..plan()
        },
        Plan {
            tax_rate: d("0.9"),
            ..plan()
        },
        Plan {
            must: Some(cad("-1")),
            ..plan()
        },
    ] {
        assert!(db.write(|w| w.save_plan(&bad)).is_err(), "{bad:?}");
    }
}

#[test]
fn an_older_database_gets_the_starting_behaviours_through_the_change_log() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("newt.db");
    let db = Db::open(&path).unwrap();
    // As migration 0025 leaves a database that already had classes.
    let sql = rusqlite::Connection::open(&path).unwrap();
    sql.execute_batch(
        "UPDATE asset_classes SET behaves_like = NULL;
         INSERT INTO local_settings (key, value) VALUES ('set_behaves_like', '1');",
    )
    .unwrap();
    let before = db.changes().unwrap().len();
    drop((db, sql));
    let db = Db::open(&path).unwrap();
    assert_eq!(class_behaviours(&db).unwrap().len(), 4);
    assert_eq!(db.changes().unwrap().len(), before + 4);
    // Once only.
    drop(db);
    let db = Db::open(&path).unwrap();
    assert_eq!(db.changes().unwrap().len(), before + 4);
}

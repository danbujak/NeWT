//! "Your plan" and "Simulation" (spec 048), on the made-up sample database.

use chrono::NaiveDate;
use rust_decimal::dec;

use super::*;
use crate::db::Db;

fn today() -> NaiveDate {
    NaiveDate::from_ymd_opt(2026, 6, 30).unwrap()
}

fn sample() -> Db {
    let mut db = Db::open_in_memory().unwrap();
    crate::sample::fill(&mut db, today()).unwrap();
    db
}

#[test]
fn shows_the_sample_plan_and_its_classes() {
    let db = sample();
    let screen = simulation_screen(&db, "", today()).unwrap();
    assert_eq!(screen.plan.name, "Retire at 52");
    assert_eq!(screen.plan.retire_age, "52");
    assert_eq!(screen.plan.must, "60,000");
    assert_eq!(screen.plan.tax_rate, "15");
    assert_eq!(screen.plan.cut_by, "50");
    assert_eq!(screen.missing, None);
    assert!(!screen.stamp.is_empty());
    assert!(screen.classes.iter().any(|c| c.behaves == "us_stocks"));
}

#[test]
fn a_blank_plan_says_what_is_missing_and_is_saved_when_typed() {
    let mut db = Db::open_in_memory().unwrap();
    let screen = simulation_screen(&db, "", today()).unwrap();
    assert_eq!(screen.plan.id, "");
    assert_eq!(screen.missing.as_deref(), Some("Add your birth year."));

    let typed = PlanForm {
        retire_age: "60".to_string(),
        must: "$40,000".to_string(),
        ..screen.plan.clone()
    };
    let id = save_retirement_plan(&mut db, &typed, &screen.plan, "CAD").unwrap();
    let after = simulation_screen(&db, &id, today()).unwrap();
    assert_eq!(after.plan.id, id);
    assert_eq!(after.plan.must, "40,000");
    assert_eq!(after.plans.len(), 1);
}

#[test]
fn an_untouched_field_keeps_what_is_stored() {
    let mut db = sample();
    let screen = simulation_screen(&db, "", today()).unwrap();
    let mut typed = screen.plan.clone();
    typed.name = "Early".to_string();
    save_retirement_plan(&mut db, &typed, &screen.plan, "CAD").unwrap();
    let saved = &crate::retirement_plans::plans(&db).unwrap()[0];
    assert_eq!(saved.name, "Early");
    assert_eq!(
        saved.saving, None,
        "the projection's saving is not copied in"
    );

    let mut typed = screen.plan.clone();
    typed.last_age = "40".to_string();
    let error = save_retirement_plan(&mut db, &typed, &screen.plan, "CAD").unwrap_err();
    assert_eq!(error.field.as_deref(), Some("retire_age"));
}

#[test]
fn adds_a_copy_and_deletes_it() {
    let mut db = sample();
    let first = simulation_screen(&db, "", today()).unwrap();
    let id = add_retirement_plan(&mut db, &first.plan.id).unwrap();
    let copy = simulation_screen(&db, &id, today()).unwrap();
    assert_eq!(copy.plan.name, "Plan 1");
    assert_eq!(copy.plan.must, first.plan.must);
    delete_retirement_plan(&mut db, &id).unwrap();
    assert_eq!(simulation_screen(&db, "", today()).unwrap().plans.len(), 1);
}

#[test]
fn adding_a_plan_to_none_keeps_the_blank_one_too() {
    let mut db = Db::open_in_memory().unwrap();
    add_retirement_plan(&mut db, "").unwrap();
    let names: Vec<String> = simulation_screen(&db, "", today())
        .unwrap()
        .plans
        .into_iter()
        .map(|p| p.name)
        .collect();
    assert_eq!(names, ["Plan 1", "Plan 2"]);
}

#[test]
fn changing_how_a_class_behaves_changes_the_stamp() {
    let mut db = sample();
    let before = simulation_screen(&db, "", today()).unwrap();
    let stocks = before
        .classes
        .iter()
        .find(|c| c.behaves == "us_stocks" && c.parent.is_none())
        .unwrap();
    set_class_behaviour(&mut db, &stocks.id, "gold").unwrap();
    let after = simulation_screen(&db, "", today()).unwrap();
    assert_ne!(before.stamp, after.stamp);
}

#[test]
fn a_run_gives_every_part_and_can_be_kept() {
    let mut db = sample();
    let of = simulation_inputs(&db, "", today()).unwrap();
    let run = run_with(&of, 50, 10).unwrap();
    assert_eq!(run.runs, "50");
    assert_eq!(run.grid.len(), 5);
    assert_eq!(run.spending.len(), 5);
    assert!(run.grid[2].cells[2].here);
    assert_eq!(run.grid[2].cells[2].chance.as_ref(), Some(&run.chance));
    assert_eq!(run.typical.len() as u32, run.last_age - run.age + 1);
    assert_eq!(run.years.len(), crate::simulation::history().len());
    let recent = run.years.last().unwrap();
    assert_eq!(recent.covers, Some(1));
    assert!(run.past_total > 0);
    assert_eq!(
        run.stamp,
        simulation_screen(&db, "", today()).unwrap().stamp
    );

    let mut kept = run.keep.clone();
    kept.plan_name = "An older name".to_string();
    save_retirement_result(&mut db, &kept, today()).unwrap();
    let saved = simulation_screen(&db, "", today()).unwrap().saved;
    assert_eq!(saved.len(), 1);
    assert_eq!(saved[0].date, "30 Jun 2026");
    assert_eq!(saved[0].plan, "Retire at 52");
    assert!(crate::retirement_plans::saved_runs(&db).unwrap()[0].chance <= dec!(1));
    delete_retirement_result(&mut db, &saved[0].id).unwrap();
    assert!(
        simulation_screen(&db, "", today())
            .unwrap()
            .saved
            .is_empty()
    );
}

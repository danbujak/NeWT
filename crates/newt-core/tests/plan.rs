//! The plan (spec 044). All data is made up.

mod support;

use chrono::NaiveDate;
use newt_core::db::Db;
use newt_core::screens::{
    self, PlanHoldInput, PlanStepInput, delete_plan_hold, delete_plan_step, plan_screen,
    save_plan_hold, save_plan_notes, save_plan_step, set_plan_step_done,
};

fn date(text: &str) -> NaiveDate {
    text.parse().unwrap()
}

fn today() -> NaiveDate {
    date("2030-06-10")
}

fn step(what: &str, due_on: &str) -> PlanStepInput {
    PlanStepInput {
        what: what.into(),
        due_on: due_on.into(),
        ..Default::default()
    }
}

fn hold(what: &str, until: &str) -> PlanHoldInput {
    PlanHoldInput {
        what: what.into(),
        until: until.into(),
        ..Default::default()
    }
}

#[test]
fn steps_are_ordered_and_labelled_by_date() {
    let dir = tempfile::tempdir().unwrap();
    let mut db = Db::open(&dir.path().join("plan.db")).unwrap();
    for input in [
        step("undated", ""),
        step("later", "2030-07-01"),
        PlanStepInput {
            or_later: true,
            ..step("from", "2030-08-01")
        },
        step("today", "2030-06-10"),
        step("late", "2030-06-01"),
        PlanStepInput {
            or_later: true,
            ..step("open", "2030-06-02")
        },
        step("next year", "2031-06-01"),
    ] {
        save_plan_step(&mut db, &input).unwrap();
    }
    let screen = plan_screen(&db, today()).unwrap();
    let shown: Vec<(&str, &str, bool)> = screen
        .to_do
        .iter()
        .map(|s| (s.what.as_str(), s.when.as_str(), s.due))
        .collect();
    assert_eq!(
        shown,
        [
            ("late", "Overdue · Jun 1", true),
            ("open", "Now", true),
            ("today", "Today", true),
            ("later", "Jul 1", false),
            ("from", "Aug 1 or later", false),
            ("next year", "Jun 1, 2031", false),
            ("undated", "", false),
        ]
    );
}

#[test]
fn a_step_is_ticked_off_put_back_edited_and_deleted() {
    let dir = tempfile::tempdir().unwrap();
    let mut db = Db::open(&dir.path().join("plan.db")).unwrap();
    save_plan_step(&mut db, &step("Buy FUND", "2030-06-01")).unwrap();
    let id = plan_screen(&db, today()).unwrap().to_do[0].form.id.clone();

    set_plan_step_done(&mut db, &id, true, today()).unwrap();
    let screen = plan_screen(&db, today()).unwrap();
    assert!(screen.to_do.is_empty());
    assert_eq!(screen.done[0].done_on.as_deref(), Some("Jun 10"));
    assert_eq!(screen.done[0].when, "Jun 1");
    assert!(!screen.done[0].due);

    // Editing keeps it done.
    let mut form = screen.done[0].form.clone();
    form.amount = " 40 shares ".into();
    save_plan_step(&mut db, &form).unwrap();
    let screen = plan_screen(&db, today()).unwrap();
    assert_eq!(screen.done[0].amount, "40 shares");

    set_plan_step_done(&mut db, &id, false, today()).unwrap();
    assert_eq!(plan_screen(&db, today()).unwrap().to_do.len(), 1);
    delete_plan_step(&mut db, &id).unwrap();
    assert!(plan_screen(&db, today()).unwrap().to_do.is_empty());
    assert!(set_plan_step_done(&mut db, &id, true, today()).is_err());
}

#[test]
fn a_hold_ends_on_its_date() {
    let dir = tempfile::tempdir().unwrap();
    let mut db = Db::open(&dir.path().join("plan.db")).unwrap();
    save_plan_hold(&mut db, &hold("AAA", "2030-06-30")).unwrap();
    save_plan_hold(&mut db, &hold("BBB", "2030-06-11")).unwrap();
    save_plan_hold(&mut db, &hold("CCC", "2030-06-10")).unwrap();
    let screen = plan_screen(&db, today()).unwrap();
    let live: Vec<(&str, &str)> = screen
        .holds
        .iter()
        .map(|h| (h.what.as_str(), h.left.as_str()))
        .collect();
    assert_eq!(live, [("BBB", "1 day left"), ("AAA", "20 days left")]);
    assert_eq!(screen.holds[0].account, "any account");
    assert_eq!(screen.ended_holds[0].what, "CCC");

    delete_plan_hold(&mut db, &screen.holds[0].form.id).unwrap();
    assert_eq!(plan_screen(&db, today()).unwrap().holds.len(), 1);
}

#[test]
fn notes_are_kept_and_bad_input_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let mut db = Db::open(&dir.path().join("plan.db")).unwrap();
    save_plan_notes(&mut db, "Each month:\n  buy what is short").unwrap();
    assert_eq!(
        plan_screen(&db, today()).unwrap().notes,
        "Each month:\n  buy what is short"
    );
    save_plan_notes(&mut db, "").unwrap();
    assert_eq!(plan_screen(&db, today()).unwrap().notes, "");

    let field = |r: screens::ScreenResult<()>| r.unwrap_err().field.unwrap();
    assert_eq!(field(save_plan_step(&mut db, &step("  ", ""))), "what");
    assert_eq!(field(save_plan_step(&mut db, &step("x", "soon"))), "due_on");
    assert_eq!(field(save_plan_hold(&mut db, &hold("x", ""))), "until");
    assert_eq!(
        field(save_plan_hold(&mut db, &hold("", "2030-07-01"))),
        "what"
    );
}

#[test]
fn the_plan_stops_naming_a_deleted_account() {
    let f = support::fixture::fixture();
    let (mut db, account) = (f.db, f.chequing.id);
    let input = PlanStepInput {
        account_id: account.to_string(),
        ..step("Buy FUND", "")
    };
    save_plan_step(&mut db, &input).unwrap();
    assert_eq!(
        plan_screen(&db, today()).unwrap().to_do[0].account,
        "Chequing"
    );
    db.write(|w| w.delete_account(account)).unwrap();
    let screen = plan_screen(&db, today()).unwrap();
    assert_eq!(screen.to_do[0].account, "");
    assert_eq!(screen.to_do[0].form.account_id, "");
}

#[test]
fn merging_accounts_moves_the_plan_to_the_one_kept() {
    let f = support::fixture::fixture();
    // `old` is closed, and the plan still names it.
    let (mut db, from, to) = (f.db, f.old.id, f.chequing.id);
    save_plan_step(
        &mut db,
        &PlanStepInput {
            account_id: from.to_string(),
            ..step("Buy FUND", "")
        },
    )
    .unwrap();
    save_plan_hold(
        &mut db,
        &PlanHoldInput {
            account_id: from.to_string(),
            ..hold("AAA", "2030-07-01")
        },
    )
    .unwrap();
    let offered = plan_screen(&db, today()).unwrap().accounts;
    assert!(offered.iter().any(|a| a.id == from.to_string()));

    db.write(|w| newt_core::merge::merge_accounts(w, from, to))
        .unwrap();
    let screen = plan_screen(&db, today()).unwrap();
    assert_eq!(screen.to_do[0].account, "Chequing");
    assert_eq!(screen.holds[0].account, "Chequing");
}

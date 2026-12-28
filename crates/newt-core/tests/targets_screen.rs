//! Spec 023: setting allocation targets. All data is made up.
//!
//! Today is 2027-06-30. The worked example of spec 017 ("Against targets") is
//! net worth 1,000,000.00 CAD on 2027-03-31.

mod support;

use newt_core::model::*;
use newt_core::screens::*;
use newt_core::{Currency, Db, Queries};
use rust_decimal::{Decimal, dec};
use support::fixture::*;
use support::holdings::*;

const NOW: &str = "2027-06-30";

/// Saves the input built from `db` (the borrow of `db` ends before the save).
macro_rules! save {
    ($db:ident, $input:expr) => {{
        let i = $input;
        save_targets(&mut $db, &i, today())
    }};
}

fn today() -> chrono::NaiveDate {
    d(NOW)
}

/// Equities 700,000 (US 420,000, Canadian 175,000, International 105,000),
/// Real estate 200,000 and Cash 100,000, all on 2027-03-31.
fn example() -> Db {
    let mut db = Db::open_in_memory().unwrap();
    let broker = Account::new("Brokerage", type_id(&db, "Investment"), Currency::CAD);
    db.write(|w| w.create_account(&broker)).unwrap();
    let house = Account::new("12 Main St.", type_id(&db, "Property"), Currency::CAD);
    db.write(|w| w.create_account(&house)).unwrap();
    let mut held = Vec::new();
    for (symbol, class_name, value) in [
        ("EXU", "US equity", dec!(420000)),
        ("EXC", "Canadian equity", dec!(175000)),
        ("EXI", "International equity", dec!(105000)),
    ] {
        let s = make_security(
            &mut db,
            SecurityKind::Invested,
            symbol,
            Currency::CAD,
            class_name,
        );
        held.push(holding(&s, value));
    }
    let cash = ensure_cash(&mut db, Currency::CAD);
    held.push(holding(&cash, dec!(100000)));
    let mut e = Entry::new(&broker, d("2027-03-31"), Vec::new());
    e.holdings = held;
    db.write(|w| w.save_entry(&e)).unwrap();
    let e = Entry::new(
        &house,
        d("2027-03-31"),
        vec![EntryPart::new(PartKind::Other, cad(dec!(200000)))],
    );
    db.write(|w| w.save_entry(&e)).unwrap();
    db.write(|w| w.create_checkin(&Checkin::new(d("2027-03-31"))))
        .unwrap();
    db
}

fn id_of(db: &Db, name: &str) -> String {
    class(db, name).id.to_string()
}

fn input(db: &Db, date: &str, shares: &[(&str, &str)]) -> TargetsInput {
    TargetsInput {
        effective_on: date.to_string(),
        notes: None,
        shares: shares
            .iter()
            .map(|(name, percent)| TargetShareInput {
                class_id: id_of(db, name),
                percent: percent.to_string(),
            })
            .collect(),
    }
}

fn example_input(db: &Db, date: &str) -> TargetsInput {
    input(
        db,
        date,
        &[
            ("Equities", "75"),
            ("Real estate", "15"),
            ("Cash", "10"),
            ("US equity", "65"),
            ("Canadian equity", "25"),
            ("International equity", "10"),
        ],
    )
}

fn screen(db: &Db, date: Option<&str>) -> AllocationScreen {
    allocation_screen(db, date, "CAD", today()).unwrap()
}

fn row<'a>(s: &'a AllocationScreen, label: &str) -> &'a AllocationLine {
    s.rows.iter().find(|l| l.label == label).unwrap()
}

fn moved(s: &AllocationScreen, label: &str) -> Option<Decimal> {
    row(s, label)
        .to_move
        .as_ref()
        .map(|m| m.amount.parse().unwrap())
}

#[test]
fn the_worked_example_shows_targets_and_moves() {
    let mut db = example();
    save!(db, example_input(&db, "2027-01-01")).unwrap();
    let s = screen(&db, Some("2027-03-31"));
    assert_eq!(s.targets.as_ref().unwrap().effective_on, "2027-01-01");
    assert_eq!(
        row(&s, "Equities").target_share_text.as_deref(),
        Some("75.0%")
    );
    let target = |label: &str| row(&s, label).target_amount.as_ref().unwrap().text.clone();
    assert_eq!(target("Equities"), "750,000.00");
    // A second-level target is a share of what the parent holds (700,000).
    assert_eq!(target("US equity"), "455,000.00");
    let gauge = |label: &str| {
        let g = row(&s, label).gauge.clone().unwrap();
        (
            g.fill.parse::<Decimal>().unwrap().round_dp(3),
            g.status,
            g.text,
        )
    };
    assert_eq!(
        gauge("Equities"),
        (dec!(0.933), TargetStatus::Near, "93% of target".to_string())
    );
    assert_eq!(gauge("Cash").1, TargetStatus::On);
    assert_eq!(gauge("Real estate").1, TargetStatus::Over);
    assert_eq!(moved(&s, "Equities"), Some(dec!(50000)));
    assert_eq!(moved(&s, "Real estate"), Some(dec!(-50000)));
    assert_eq!(moved(&s, "Cash"), Some(Decimal::ZERO));
    assert_eq!(moved(&s, "US equity"), Some(dec!(35000)));
    assert_eq!(moved(&s, "Canadian equity"), Some(Decimal::ZERO));
    assert_eq!(moved(&s, "International equity"), Some(dec!(-35000)));
    // Under on percentage reads under on the bar, and over reads over.
    let off = |label: &str| row(&s, label).gauge.clone().unwrap().off;
    assert_eq!(off("US equity"), "8% under");
    assert_eq!(off("Canadian equity"), "On target");
    assert_eq!(off("International equity"), "50% over");
    assert_eq!(
        row(&s, "US equity").target_share_text.as_deref(),
        Some("65.0%")
    );
    assert_eq!(
        row(&s, "Equities").to_move.as_ref().unwrap().text,
        "50,000.00"
    );
    // Every class with value has a target, so the top-level moves add up to zero.
    assert!(!s.has_untargeted_value);
    let tops: Decimal = s
        .rows
        .iter()
        .filter(|l| l.depth == 0)
        .filter_map(|l| l.to_move.as_ref())
        .map(|m| m.amount.parse::<Decimal>().unwrap())
        .sum();
    assert_eq!(tops, Decimal::ZERO);
    // Classes without a target (Fixed income, Other) stay out of the table.
    assert!(s.rows.iter().all(|l| l.label != "Fixed income"));
}

#[test]
fn a_past_snapshot_uses_the_set_of_its_time_and_dates_before_the_first_have_none() {
    let mut db = example();
    save!(db, example_input(&db, "2027-01-01")).unwrap();
    let later = input(
        &db,
        "2027-05-01",
        &[("Equities", "60"), ("Real estate", "20"), ("Cash", "20")],
    );
    save!(db, later).unwrap();
    let s = screen(&db, Some("2027-03-31"));
    assert_eq!(s.targets.as_ref().unwrap().effective_on, "2027-01-01");
    let s = screen(&db, None);
    assert_eq!(s.targets.as_ref().unwrap().effective_on, "2027-05-01");
    assert_eq!(
        row(&s, "Equities").target_share_text.as_deref(),
        Some("60.0%")
    );
    // US equity has no target in the later set.
    assert!(row(&s, "US equity").target_share_text.is_none());
    assert!(row(&s, "US equity").to_move.is_none());
    assert!(row(&s, "US equity").target_amount.is_none());
    // Before the first set there are none.
    db.write(|w| w.create_checkin(&Checkin::new(d("2026-12-31"))))
        .unwrap();
    let s = screen(&db, Some("2026-12-31"));
    assert!(s.targets.is_none());
    assert!(!s.has_untargeted_value);
    assert!(
        s.rows
            .iter()
            .all(|l| l.to_move.is_none() && l.target_share_text.is_none())
    );
    // The history does not depend on the date shown.
    assert_eq!(s.target_sets.len(), 2);
}

#[test]
fn a_class_with_a_target_and_no_value_still_shows_with_zero() {
    let mut db = example();
    let set = input(
        &db,
        "2027-01-01",
        &[
            ("Equities", "50"),
            ("Fixed income", "30"),
            ("Real estate", "10"),
            ("Cash", "10"),
        ],
    );
    save!(db, set).unwrap();
    let s = screen(&db, None);
    let fixed = row(&s, "Fixed income");
    assert_eq!(fixed.amount.amount, "0");
    assert_eq!(fixed.target_share_text.as_deref(), Some("30.0%"));
    assert_eq!(moved(&s, "Fixed income"), Some(dec!(300000)));
    // In class sort order: after Equities' children, before Real estate.
    let labels: Vec<&str> = s.rows.iter().map(|l| l.label.as_str()).collect();
    let fi = labels.iter().position(|l| *l == "Fixed income").unwrap();
    let re = labels.iter().position(|l| *l == "Real estate").unwrap();
    let us = labels.iter().position(|l| *l == "US equity").unwrap();
    assert!(us < fi && fi < re);
}

#[test]
fn value_without_a_target_sets_the_note_flag() {
    let mut db = example();
    // Cash has value but no target here; shares still add up to 100%.
    let set = input(
        &db,
        "2027-01-01",
        &[("Equities", "60"), ("Real estate", "40")],
    );
    save!(db, set).unwrap();
    let s = screen(&db, None);
    assert!(s.has_untargeted_value);
    assert!(row(&s, "Cash").to_move.is_none());
}

#[test]
fn saving_adds_a_set_or_edits_the_one_with_that_date_in_place() {
    let mut db = example();
    let first = save!(db, example_input(&db, "2027-01-01")).unwrap();
    assert_eq!(db.target_sets().unwrap().len(), 1);
    let before = changes_len(&db);
    // Edit: Real estate 10, Cash 15, a note; two lines change, one set row changes.
    let mut edit = input(
        &db,
        "2027-01-01",
        &[
            ("Equities", "75"),
            ("Real estate", "10"),
            ("Cash", "15"),
            ("US equity", "65"),
            ("Canadian equity", "25"),
            ("International equity", "10"),
        ],
    );
    edit.notes = Some("  Moved 5% to cash ".into());
    let again = save!(db, edit).unwrap();
    assert_eq!(again, first, "the same set is edited");
    assert_eq!(db.target_sets().unwrap().len(), 1);
    assert_eq!(changes_len(&db) - before, 3);
    let set = db.target_sets().unwrap().remove(0);
    assert_eq!(set.notes.as_deref(), Some("Moved 5% to cash"));
    // Dropping the children removes their lines.
    let simple = input(
        &db,
        "2027-01-01",
        &[("Equities", "75"), ("Real estate", "10"), ("Cash", "15")],
    );
    save!(db, simple).unwrap();
    assert_eq!(db.target_sets().unwrap()[0].lines.len(), 3);
    // A new date adds a second set.
    save!(db, example_input(&db, "2027-02-01")).unwrap();
    assert_eq!(db.target_sets().unwrap().len(), 2);
}

#[test]
fn bad_sets_are_refused_with_a_field_error_and_save_nothing() {
    let mut db = example();
    let before = changes_len(&db);
    let cases: Vec<(TargetsInput, &str)> = vec![
        (
            input(&db, "2027-01-01", &[("Equities", "50"), ("Cash", "40")]),
            "shares",
        ),
        (input(&db, "2027-01-01", &[]), "shares"),
        (
            input(&db, "2027-01-01", &[("Cash", "100"), ("US equity", "100")]),
            "shares",
        ),
        (
            input(
                &db,
                "2027-01-01",
                &[
                    ("Equities", "100"),
                    ("US equity", "60"),
                    ("Canadian equity", "30"),
                ],
            ),
            "shares",
        ),
        (
            input(&db, "2027-01-01", &[("Equities", "101"), ("Cash", "-1")]),
            "shares.",
        ),
        (
            input(
                &db,
                "2027-01-01",
                &[("Equities", "50.123"), ("Cash", "49.877")],
            ),
            "shares.",
        ),
        (input(&db, "2027-01-01", &[("Equities", "abc")]), "shares."),
        (example_input(&db, "2027-07-01"), "effective_on"),
        (example_input(&db, "not a date"), "effective_on"),
    ];
    for (case, field) in cases {
        let err = save!(db, case).unwrap_err();
        assert!(
            err.field.as_deref().unwrap().starts_with(field),
            "{err:?} should be on {field}"
        );
    }
    assert_eq!(changes_len(&db), before);
    assert!(db.target_sets().unwrap().is_empty());
    // The messages are in percents.
    let err = save!(
        db,
        input(&db, "2027-01-01", &[("Equities", "50"), ("Cash", "40")])
    )
    .unwrap_err();
    assert_eq!(
        err.message,
        "The top-level targets add up to 90.0%, not 100%."
    );
}

#[test]
fn deleting_a_set_falls_back_to_the_one_before() {
    let mut db = example();
    let first = save!(db, example_input(&db, "2027-01-01")).unwrap();
    let second = save!(db, input(&db, "2027-05-01", &[("Equities", "100")])).unwrap();
    let before = changes_len(&db);
    delete_targets(&mut db, &second).unwrap();
    assert!(changes_len(&db) > before);
    assert_eq!(
        screen(&db, None).targets.unwrap().effective_on,
        "2027-01-01"
    );
    assert_eq!(db.target_sets().unwrap().len(), 1);
    delete_targets(&mut db, &first).unwrap();
    let s = screen(&db, None);
    assert!(s.targets.is_none() && s.target_sets.is_empty());
    let err = delete_targets(&mut db, &first).unwrap_err();
    assert!(err.field.is_none());
}

#[test]
fn history_lists_newest_first_with_a_summary_and_the_one_in_force() {
    let mut db = example();
    save!(db, example_input(&db, "2027-01-01")).unwrap();
    let mut later = input(
        &db,
        "2027-05-01",
        &[
            ("Equities", "62.5"),
            ("Real estate", "17.5"),
            ("Cash", "20"),
        ],
    );
    later.notes = Some("More cash".into());
    save!(db, later).unwrap();
    let s = screen(&db, None);
    assert_eq!(s.target_sets.len(), 2);
    assert_eq!(s.target_sets[0].effective_on, "2027-05-01");
    assert_eq!(
        s.target_sets[0].summary,
        "Equities 62.5%, Real estate 17.5%, Cash 20%"
    );
    assert_eq!(s.target_sets[0].notes.as_deref(), Some("More cash"));
    assert!(s.target_sets[0].in_force_today);
    assert!(!s.target_sets[1].in_force_today);
    assert_eq!(
        s.target_sets[1].summary,
        "Equities 75%, Real estate 15%, Cash 10%"
    );
}

#[test]
fn check_targets_reports_totals_and_writes_nothing() {
    let db = example();
    let before = changes_len(&db);
    let c = check_targets(
        &db,
        &input(&db, "2027-01-01", &[("Equities", "60"), ("Cash", "30")]),
    )
    .unwrap();
    assert!(!c.ok);
    assert_eq!(c.groups.len(), 1);
    assert_eq!(c.groups[0].label, "Top level");
    assert_eq!(c.groups[0].total_text, "90.0%");
    assert!(!c.groups[0].ok);
    let c = check_targets(&db, &example_input(&db, "2027-01-01")).unwrap();
    assert!(c.ok);
    assert_eq!(c.groups.len(), 2);
    assert_eq!(c.groups[1].label, "Within Equities");
    assert_eq!(c.groups[1].total_text, "100.0%");
    // A child share without its parent's, and text that is not a percent.
    let c = check_targets(
        &db,
        &input(&db, "2027-01-01", &[("Cash", "100"), ("US equity", "100")]),
    )
    .unwrap();
    assert!(!c.ok);
    assert!(
        c.groups[1]
            .problem
            .as_deref()
            .unwrap()
            .contains("needs a target of its own")
    );
    let c = check_targets(&db, &input(&db, "2027-01-01", &[("Cash", "x")])).unwrap();
    assert_eq!(c.row_errors.len(), 1);
    assert!(!c.ok);
    assert_eq!(changes_len(&db), before);
}

#[test]
fn the_editor_prefills_from_the_exact_set_or_the_one_in_force() {
    let mut db = example();
    // No set: every class listed, nothing filled in, today's date.
    let e = target_editor(&db, None, today()).unwrap();
    assert_eq!(e.effective_on, NOW);
    assert!(e.editing_id.is_none());
    assert!(e.classes.iter().all(|c| c.percent.is_none()));
    let names: Vec<&str> = e.classes.iter().map(|c| c.name.as_str()).collect();
    assert_eq!(names[0], "Equities");
    assert_eq!(names[1], "Canadian equity");
    assert_eq!(e.classes[1].depth, 1);
    assert!(!e.check.ok);

    let mut first = example_input(&db, "2027-01-01");
    first.notes = Some("Plan A".into());
    let id = save!(db, first).unwrap();
    // A later date starts from the set in force (a new set).
    let e = target_editor(&db, Some("2027-03-01"), today()).unwrap();
    assert!(e.editing_id.is_none());
    assert!(e.notes.is_none());
    let us = e.classes.iter().find(|c| c.name == "US equity").unwrap();
    assert_eq!(us.percent.as_deref(), Some("65"));
    assert!(e.check.ok);
    // The exact date edits that set.
    let e = target_editor(&db, Some("2027-01-01"), today()).unwrap();
    assert_eq!(e.editing_id.as_deref(), Some(id.as_str()));
    assert_eq!(e.notes.as_deref(), Some("Plan A"));
    // A date before the first set starts empty; a future date is refused.
    let e = target_editor(&db, Some("2026-01-01"), today()).unwrap();
    assert!(e.classes.iter().all(|c| c.percent.is_none()));
    let err = target_editor(&db, Some("2027-07-01"), today()).unwrap_err();
    assert_eq!(err.field.as_deref(), Some("effective_on"));
}

#[test]
fn shares_round_trip_as_percents() {
    let mut db = example();
    let set = input(
        &db,
        "2027-01-01",
        &[("Equities", "62.5"), ("Real estate", "37.50")],
    );
    save!(db, set).unwrap();
    let stored = &db.target_sets().unwrap()[0];
    let equities = stored
        .lines
        .iter()
        .find(|l| l.asset_class_id == class(&db, "Equities").id)
        .unwrap();
    assert_eq!(equities.share.value(), dec!(0.625));
    let e = target_editor(&db, Some("2027-01-01"), today()).unwrap();
    let shown = |name: &str| {
        e.classes
            .iter()
            .find(|c| c.name == name)
            .unwrap()
            .percent
            .clone()
    };
    assert_eq!(shown("Equities").as_deref(), Some("62.5"));
    assert_eq!(shown("Real estate").as_deref(), Some("37.5"));
}

#[test]
fn a_target_only_child_sorts_before_not_split_and_unclassified_counts_as_untargeted() {
    let mut db = Db::open_in_memory().unwrap();
    let mut a = Account::new("Brokerage RRSP", type_id(&db, "Investment"), Currency::CAD);
    a.asset_class_id = Some(class(&db, "Equities").id);
    db.write(|w| w.create_account(&a)).unwrap();
    let e = Entry::new(
        &a,
        d("2027-03-31"),
        vec![EntryPart::new(PartKind::Invested, cad(dec!(50000)))],
    );
    db.write(|w| w.save_entry(&e)).unwrap();
    let set = input(
        &db,
        "2027-01-01",
        &[("Equities", "100"), ("US equity", "100")],
    );
    save_targets(&mut db, &set, today()).unwrap();
    let s = screen(&db, None);
    let labels: Vec<&str> = s.rows.iter().map(|l| l.label.as_str()).collect();
    assert_eq!(labels, ["Equities", "US equity", "(not split)"]);
    assert!(!s.has_untargeted_value);
    // Unclassified value has no target.
    let loose = Account::new("Loose", type_id(&db, "Investment"), Currency::CAD);
    db.write(|w| w.create_account(&loose)).unwrap();
    let e = Entry::new(
        &loose,
        d("2027-03-31"),
        vec![EntryPart::new(PartKind::Invested, cad(dec!(1000)))],
    );
    db.write(|w| w.save_entry(&e)).unwrap();
    assert!(screen(&db, None).has_untargeted_value);
}

#[test]
fn a_refused_edit_leaves_the_existing_set_unchanged_and_delete_logs_every_row() {
    let mut db = example();
    let id = save!(db, example_input(&db, "2027-01-01")).unwrap();
    let before_set = db.target_sets().unwrap();
    let before = changes_len(&db);
    let bad = input(&db, "2027-01-01", &[("Equities", "70"), ("Cash", "20")]);
    assert!(save_targets(&mut db, &bad, today()).is_err());
    assert_eq!(db.target_sets().unwrap(), before_set);
    assert_eq!(changes_len(&db), before);
    // Six lines and the set: seven soft deletes.
    delete_targets(&mut db, &id).unwrap();
    assert_eq!(changes_len(&db) - before, 7);
}

#[test]
fn moves_follow_the_display_currency() {
    let mut db = example();
    db.write(|w| {
        w.save_fx_rate(&FxRate::new(
            d("2027-03-31"),
            Currency::USD,
            Currency::CAD,
            dec!(2),
            FxSource::Manual,
        ))
    })
    .unwrap();
    save!(db, example_input(&db, "2027-01-01")).unwrap();
    let s = allocation_screen(&db, Some("2027-03-31"), "USD", today()).unwrap();
    assert_eq!(moved(&s, "Equities"), Some(dec!(25000)));
    assert_eq!(
        row(&s, "Equities").target_share_text.as_deref(),
        Some("75.0%")
    );
}

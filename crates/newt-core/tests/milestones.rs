//! Spec 037: net worth milestones filled from the target allocation. All data
//! is made up. Today is 2027-06-30.

mod support;

use newt_core::goals::{Bucket, BucketFigures, ClassFigures, GoalSet, goal_sets};
use newt_core::model::*;
use newt_core::past_mix::PastMixPeriod;
use newt_core::screens::*;
use newt_core::{Currency, Db, Queries};
use rust_decimal::{Decimal, dec};
use support::fixture::*;
use support::holdings::*;

fn today() -> chrono::NaiveDate {
    d("2027-06-30")
}

fn targets(db: &mut Db, from: &str, shares: &[(&str, Decimal)]) {
    let lines = shares
        .iter()
        .map(|(name, s)| TargetLine::new(class(db, name).id, Share::new(*s).unwrap()))
        .collect();
    let set = TargetSet::new(d(from), lines);
    db.write(|w| w.save_target_set(&set)).unwrap();
}

/// Equities 700,000 (US 420,000, Canadian 175,000, International 105,000),
/// Real estate 200,000 and Cash 100,000, snapshotted on 2027-03-31.
fn example() -> Db {
    let mut db = Db::open_in_memory().unwrap();
    let broker = Account::new("Brokerage", type_id(&db, "Investment"), Currency::CAD);
    let house = Account::new("12 Main St.", type_id(&db, "Property"), Currency::CAD);
    db.write(|w| {
        w.create_account(&broker)?;
        w.create_account(&house)
    })
    .unwrap();
    let mut held = Vec::new();
    for (symbol, name, value) in [
        ("EXU", "US equity", dec!(420000)),
        ("EXC", "Canadian equity", dec!(175000)),
        ("EXI", "International equity", dec!(105000)),
    ] {
        let s = make_security(&mut db, SecurityKind::Invested, symbol, Currency::CAD, name);
        held.push(holding(&s, value));
    }
    let cash = ensure_cash(&mut db, Currency::CAD);
    held.push(holding(&cash, dec!(100000)));
    let mut e = Entry::new(&broker, d("2027-03-31"), Vec::new());
    e.holdings = held;
    let h = Entry::new(
        &house,
        d("2027-03-31"),
        vec![EntryPart::new(PartKind::Other, cad(dec!(200000)))],
    );
    db.write(|w| {
        w.save_entry(&e)?;
        w.save_entry(&h)?;
        w.create_checkin(&Checkin::new(d("2027-03-31")))
    })
    .unwrap();
    targets(
        &mut db,
        "2027-01-01",
        &[
            ("Equities", dec!(0.7)),
            ("Real estate", dec!(0.2)),
            ("Cash", dec!(0.1)),
            ("US equity", dec!(0.6)),
            ("Canadian equity", dec!(0.25)),
            ("International equity", dec!(0.15)),
        ],
    );
    db
}

fn edit(was: &str, date: &str, net_worth: &str) -> MilestoneEdit {
    MilestoneEdit {
        was: was.into(),
        date: date.into(),
        net_worth: net_worth.into(),
        currency: "CAD".into(),
        ..Default::default()
    }
}

fn screen(db: &Db) -> MilestonesScreen {
    milestones_screen(db, today()).unwrap()
}

/// A row's target, actual and gap in each column.
fn row<'a>(s: &'a MilestonesScreen, label: &str) -> Vec<[&'a str; 3]> {
    s.rows
        .iter()
        .find(|r| r.label == label)
        .unwrap_or_else(|| panic!("no row {label}"))
        .cells
        .iter()
        .map(|c| [c.target.as_str(), c.actual.as_str(), c.gap.as_str()])
        .collect()
}

#[test]
fn class_targets_add_up_to_their_parent_and_to_net_worth() {
    let mut db = example();
    save_milestone(&mut db, &edit("", "2027-12-31", "1,000,001")).unwrap();
    let s = screen(&db);
    let labels: Vec<(&str, Option<&str>)> = s
        .rows
        .iter()
        .map(|r| (r.label.as_str(), r.share.as_deref()))
        .collect();
    assert_eq!(
        labels,
        [
            ("Equities", Some("70%")),
            ("Canadian equity", Some("25% of Equities")),
            ("US equity", Some("60% of Equities")),
            ("International equity", Some("15% of Equities")),
            ("Real estate", Some("20%")),
            ("Cash", Some("10%")),
            ("Net worth", None),
        ]
    );
    // The dollar left over goes to the largest share.
    assert_eq!(row(&s, "Equities"), [["700,001", "700,000", "-1"]]);
    assert_eq!(row(&s, "US equity"), [["420,001", "420,000", "-1"]]);
    assert_eq!(row(&s, "Canadian equity"), [["175,000", "175,000", "+0"]]);
    assert_eq!(
        row(&s, "International equity"),
        [["105,000", "105,000", "+0"]]
    );
    assert_eq!(row(&s, "Real estate"), [["200,000", "200,000", "+0"]]);
    assert_eq!(row(&s, "Cash"), [["100,000", "100,000", "+0"]]);
    assert_eq!(row(&s, "Net worth"), [["1,000,001", "1,000,000", "-1"]]);

    let column = &s.columns[0];
    assert_eq!(column.kind, MilestoneKind::Next);
    // The first milestone has no step to measure.
    assert_eq!(column.headline, "$1 to go · 6 months left");
    assert!(s.rows[0].cells[0].gauge.is_some());
    assert!(s.rows.last().unwrap().cells[0].gauge.is_none());
}

#[test]
fn new_targets_change_coming_milestones_and_not_passed_ones() {
    let mut db = example();
    for date in ["2027-05-31", "2027-12-31", "2029-12-31"] {
        save_milestone(&mut db, &edit("", date, "1000000")).unwrap();
    }
    targets(
        &mut db,
        "2027-06-01",
        &[
            ("Equities", dec!(0.5)),
            ("Real estate", dec!(0.3)),
            ("Cash", dec!(0.2)),
        ],
    );
    let s = screen(&db);
    let dates: Vec<(&str, MilestoneKind)> = s
        .columns
        .iter()
        .map(|c| (c.date.as_str(), c.kind))
        .collect();
    assert_eq!(
        dates,
        [
            ("2029-12-31", MilestoneKind::Later),
            ("2027-12-31", MilestoneKind::Next),
            ("2027-05-31", MilestoneKind::Past),
        ]
    );
    let heads: Vec<(&str, &str)> = s
        .columns
        .iter()
        .map(|c| (c.target.as_str(), c.change.as_str()))
        .collect();
    // The earliest has nothing before it.
    assert_eq!(
        heads,
        [
            ("$1,000,000", "+$0 from Dec 2027"),
            ("$1,000,000", "+$0 from May 2027"),
            ("$1,000,000", ""),
        ]
    );
    let equities: Vec<&str> = row(&s, "Equities").iter().map(|c| c[0]).collect();
    assert_eq!(equities, ["500,000", "500,000", "700,000"]);
    // Only the next milestone has bars.
    let bars: Vec<bool> = s.rows[0].cells.iter().map(|c| c.gauge.is_some()).collect();
    assert_eq!(bars, [false, true, false]);
    assert_eq!(s.columns[2].source, "Snapshot of 2027-03-31");
    assert_eq!(s.columns[2].headline, "Target reached");
    assert_eq!(s.columns[0].headline, "Target reached · 2 years left");
}

#[test]
fn progress_is_of_the_step_from_the_milestone_before() {
    let mut db = example();
    // The snapshot of 2027-03-31 leaves the first one at 1,000,000.
    for (date, net_worth) in [("2027-05-31", "900000"), ("2027-12-31", "1200000")] {
        save_milestone(&mut db, &edit("", date, net_worth)).unwrap();
    }
    let s = screen(&db);
    assert_eq!(s.columns[1].headline, "$100,000 over target");
    assert_eq!(s.columns[0].change, "+$200,000 from May 2027");
    assert_eq!(s.columns[0].headline, "0% of goal · 6 months left");
    assert_eq!(s.columns[0].progress.as_deref(), Some("0"));

    // A target above where it starts, and then one below it.
    for (target, headline) in [
        ("1500000", "0% of goal · 6 months left"),
        ("900000", "$100,000 over target · 6 months left"),
    ] {
        save_milestone(&mut db, &edit("2027-12-31", "2027-12-31", target)).unwrap();
        assert_eq!(screen(&db).columns[0].headline, headline);
    }

    // A later one starts from the target before it, which isn't reached yet.
    save_milestone(&mut db, &edit("2027-12-31", "2027-12-31", "1200000")).unwrap();
    save_milestone(&mut db, &edit("", "2028-12-31", "1300000")).unwrap();
    let s = screen(&db);
    assert_eq!(s.columns[0].change, "+$100,000 from Dec 2027");
    assert_eq!(s.columns[0].headline, "0% of goal · 18 months left");
}

#[test]
fn beating_the_step_reads_over_100() {
    let mut db = example();
    // An old milestone with no snapshot leaves off at its target.
    save_milestone(&mut db, &edit("", "2025-12-31", "500000")).unwrap();
    save_milestone(&mut db, &edit("", "2027-12-31", "750000")).unwrap();
    let s = screen(&db);
    assert_eq!(s.columns[0].change, "+$250,000 from Dec 2025");
    assert_eq!(s.columns[0].headline, "200% of goal · 6 months left");
    assert_eq!(s.columns[0].progress.as_deref(), Some("1"));
}

#[test]
fn a_goal_is_the_same_share_in_either_currency() {
    let mut db = example();
    for (date, rate) in [("2027-03-31", dec!(1.25)), ("2027-06-30", dec!(1.4))] {
        let r = FxRate::new(
            d(date),
            Currency::USD,
            Currency::CAD,
            rate,
            FxSource::Import,
        );
        db.write(|w| w.save_fx_rate(&r)).unwrap();
    }
    for (date, net_worth) in [("2027-05-31", "900000"), ("2027-12-31", "1100000")] {
        save_milestone(&mut db, &edit("", date, net_worth)).unwrap();
    }
    let cad = screen(&db).columns[0].headline.clone();
    set_dashboard_currency(&mut db, "USD").unwrap();
    assert_eq!(screen(&db).columns[0].headline, cad);
}

#[test]
fn earlier_typed_figures_are_kept_and_a_typed_net_worth_wins() {
    let mut db = example();
    let bonds = Bucket::new("Bonds", "Investments");
    db.write(|w| w.create_bucket(&bonds)).unwrap();
    for date in ["2025-12-31", "2027-12-31"] {
        let mut goal = GoalSet::new(d(date));
        goal.buckets.insert(
            bonds.id,
            BucketFigures {
                target: Some(dec!(800)),
                actual: (date == "2025-12-31").then(|| dec!(900)),
            },
        );
        goal.rent_target = Some(dec!(50));
        db.write(|w| w.save_goal_set(&goal)).unwrap();
    }
    let s = screen(&db);
    // With no typed total, the old bucket targets add up to it.
    assert_eq!(s.columns[0].bucket_sum, "800");
    assert_eq!(s.columns[0].net_worth, "");
    assert!(s.columns[0].has_typed_targets);
    // No snapshot and no targets on that date: only the stored actuals.
    assert_eq!(s.columns[1].source, "No snapshot");
    assert_eq!(row(&s, "Net worth")[1], ["800", "900", "+100"]);
    assert_eq!(row(&s, "Equities")[1], ["", "", ""]);

    save_milestone(&mut db, &edit("2027-12-31", "2027-12-31", "2000")).unwrap();
    let s = screen(&db);
    assert_eq!(row(&s, "Net worth")[0][0], "2,000");
    let earlier = s.earlier.unwrap();
    assert_eq!(earlier.dates, ["2027-12-31", "2025-12-31"]);
    let found: Vec<(&str, bool, Vec<&str>)> = earlier
        .rows
        .iter()
        .map(|r| {
            (
                r.label.as_str(),
                r.heading,
                r.cells.iter().map(|c| c.target.as_str()).collect(),
            )
        })
        .collect();
    assert_eq!(
        found,
        [
            ("Investments", true, vec![]),
            ("Bonds", false, vec!["800", "800"]),
            ("Net rental income", false, vec!["50", "50"]),
        ]
    );

    // Clearing the typed total goes back to the sum.
    let mut clear = edit("2027-12-31", "2027-12-31", "");
    clear.shown_net_worth = "2000".into();
    save_milestone(&mut db, &clear).unwrap();
    assert_eq!(row(&screen(&db), "Net worth")[0][0], "800");
}

#[test]
fn a_passed_milestone_shows_what_it_recorded_by_class() {
    let mut db = example();
    let (equities, us) = (class(&db, "Equities").id, class(&db, "US equity").id);
    let figures = |target, actual, estimated| ClassFigures {
        target: Some(target),
        actual: Some(actual),
        estimated,
    };
    let mut goal = GoalSet::new(d("2025-12-31"));
    goal.net_worth_target = Some(dec!(900));
    goal.classes
        .insert(equities, figures(dec!(700), dec!(710), false));
    goal.classes.insert(us, figures(dec!(500), dec!(450), true));
    db.write(|w| w.save_goal_set(&goal)).unwrap();
    assert_eq!(goal_sets(&db).unwrap(), [goal]);

    let s = screen(&db);
    assert_eq!(row(&s, "Equities"), [["700", "710", "+10"]]);
    assert_eq!(row(&s, "US equity"), [["500", "450", "-50"]]);
    assert_eq!(row(&s, "Net worth"), [["900", "710", "-190"]]);
    let marked: Vec<(&str, bool)> = s
        .rows
        .iter()
        .map(|r| (r.label.as_str(), r.cells[0].estimated))
        .collect();
    assert_eq!(
        marked,
        [
            ("Equities", false),
            ("US equity", true),
            ("Net worth", false)
        ]
    );

    // Editing the milestone keeps them, moving it takes them along, and
    // deleting it removes them.
    let mut moved = edit("2025-12-31", "2025-12-30", "900");
    moved.shown_net_worth = "900".into();
    save_milestone(&mut db, &moved).unwrap();
    assert_eq!(row(&screen(&db), "US equity"), [["500", "450", "-50"]]);
    assert!(db.write(|w| w.delete_asset_class(us)).is_err());
    delete_milestone(&mut db, "2025-12-30").unwrap();
    assert!(goal_sets(&db).unwrap().is_empty());
}

#[test]
fn a_milestone_is_a_date_a_net_worth_and_a_note() {
    let mut db = example();
    let error = save_milestone(&mut db, &edit("", "2027-12-31", "")).unwrap_err();
    assert_eq!(error.field.as_deref(), Some("net_worth"));
    let mut new = edit("", "2027-12-31", "$1,200,000");
    new.notes = "  Pay off the mortgage  ".into();

    // A preview writes nothing.
    let changes = changes_len(&db);
    let preview = preview_milestone(&db, &new, today()).unwrap();
    assert_eq!(row(&preview, "Net worth")[0][0], "1,200,000");
    assert_eq!(changes_len(&db), changes);

    save_milestone(&mut db, &new).unwrap();
    assert_eq!(screen(&db).columns[0].notes, "Pay off the mortgage");
    let error = save_milestone(&mut db, &edit("", "2027-12-31", "1")).unwrap_err();
    assert_eq!(error.field.as_deref(), Some("date"));

    // Moved to another date, it keeps what it had.
    let mut moved = edit("2027-12-31", "2028-06-30", "1200000");
    moved.shown_net_worth = "1200000".into();
    moved.notes = "Pay off the mortgage".into();
    save_milestone(&mut db, &moved).unwrap();
    let s = screen(&db);
    assert_eq!(s.columns.len(), 1);
    assert_eq!(s.columns[0].date, "2028-06-30");
    assert_eq!(s.columns[0].net_worth, "1200000");

    delete_milestone(&mut db, "2028-06-30").unwrap();
    assert!(goal_sets(&db).unwrap().is_empty());
    let s = screen(&db);
    assert!(s.columns.is_empty() && s.rows.is_empty() && s.earlier.is_none());
}

#[test]
fn a_net_worth_typed_in_usd_stays_that_amount() {
    let mut db = example();
    db.write(|w| {
        w.save_fx_rate(&FxRate::new(
            d("2027-01-01"),
            Currency::USD,
            Currency::CAD,
            dec!(1.25),
            FxSource::Manual,
        ))
    })
    .unwrap();
    set_dashboard_currency(&mut db, "USD").unwrap();
    let mut new = edit("", "2027-12-31", "800000");
    new.currency = "USD".into();
    save_milestone(&mut db, &new).unwrap();
    let s = screen(&db);
    assert_eq!(s.currency, "USD");
    assert_eq!(row(&s, "Net worth"), [["800,000", "800,000", "+0"]]);
    set_dashboard_currency(&mut db, "CAD").unwrap();
    assert_eq!(row(&screen(&db), "Net worth")[0][0], "1,000,000");

    let rate = db.fx_rates().unwrap()[0].id;
    db.write(|w| w.delete_fx_rate(rate)).unwrap();
    let s = screen(&db);
    assert!(s.missing_rate.unwrap().contains("USD to CAD"));
    assert!(s.rows.is_empty());
}

#[test]
fn the_sample_shows_income_stocks_inside_equities() {
    let dir = tempfile::tempdir().unwrap();
    let today = d("2026-12-22");
    let db = newt_core::sample::create_at(&dir.path().join("sample.db"), today).unwrap();
    let s = milestones_screen(&db, today).unwrap();
    assert_eq!(s.columns.len(), 9);
    let labels: Vec<&str> = s.rows.iter().map(|r| r.label.as_str()).collect();
    assert!(labels.contains(&"Income stocks") && labels.contains(&"Bonds"));
    assert!(s.earlier.is_some());
}

#[test]
fn a_passed_milestone_fills_the_unknown_from_the_past_mix() {
    let mut db = Db::open_in_memory().unwrap();
    let broker = Account::new("Brokerage", type_id(&db, "Investment"), Currency::CAD);
    let entry = Entry::new(
        &broker,
        d("2025-12-01"),
        vec![EntryPart::new(PartKind::Invested, cad(dec!(1000)))],
    );
    db.write(|w| {
        w.create_account(&broker)?;
        w.save_entry(&entry)?;
        w.create_checkin(&Checkin::new(d("2025-12-01")))
    })
    .unwrap();
    targets(&mut db, "2025-01-01", &[("Equities", dec!(1))]);
    let mut goal = GoalSet::new(d("2025-12-31"));
    goal.net_worth_target = Some(dec!(900));
    db.write(|w| w.save_goal_set(&goal)).unwrap();
    let before = screen(&db);
    assert_eq!(row(&before, "Equities"), [["900", "0", "-900"]]);
    assert_eq!(row(&before, "Unclassified"), [["", "1,000", ""]]);

    let mix = PastMixPeriod {
        from: d("2025-07-01"),
        to: d("2025-12-31"),
        shares: vec![
            (class(&db, "Equities").id, dec!(0.6)),
            (class(&db, "Cash").id, dec!(0.4)),
        ],
    };
    db.write(|w| w.replace_past_mix(&[mix])).unwrap();
    let after = screen(&db);
    assert_eq!(row(&after, "Equities"), [["900", "600", "-300"]]);
    assert_eq!(row(&after, "Cash"), [["", "400", ""]]);
    assert_eq!(row(&after, "Net worth"), [["900", "1,000", "+100"]]);
    for r in &after.rows {
        let c = &r.cells[0];
        assert_eq!(c.estimated, r.label != "Net worth", "{}", r.label);
        assert!(!c.target_estimated);
    }

    // What the milestone recorded wins, and the mix leaves it alone.
    goal.classes.insert(
        class(&db, "Equities").id,
        ClassFigures {
            target: Some(dec!(700)),
            actual: Some(dec!(710)),
            estimated: false,
        },
    );
    db.write(|w| w.save_goal_set(&goal)).unwrap();
    let recorded = screen(&db);
    assert_eq!(row(&recorded, "Equities"), [["700", "710", "+10"]]);
    assert!(recorded.rows.iter().all(|r| !r.cells[0].estimated));
}

#[test]
fn not_split_has_a_row_only_beside_a_class_below() {
    let mut db = Db::open_in_memory().unwrap();
    let class_id = |db: &Db, name: &str| {
        db.asset_classes()
            .unwrap()
            .iter()
            .find(|c| c.name == name)
            .unwrap()
            .id
    };
    let hold = |db: &mut Db, name: &str, class: &str, value| {
        let mut a = Account::new(name, type_id(db, "Investment"), Currency::CAD);
        a.asset_class_id = Some(class_id(db, class));
        db.write(|w| w.create_account(&a)).unwrap();
        let e = Entry::new(
            &a,
            d("2027-03-31"),
            vec![EntryPart::new(PartKind::Invested, cad(value))],
        );
        db.write(|w| w.save_entry(&e)).unwrap();
    };
    hold(&mut db, "Brokerage", "Equities", dec!(48000));
    save_milestone(&mut db, &edit("", "2027-12-31", "100,000")).unwrap();
    let labels =
        |db: &Db| -> Vec<String> { screen(db).rows.into_iter().map(|r| r.label).collect() };
    assert_eq!(labels(&db), ["Equities", "Net worth"]);
    hold(&mut db, "US fund", "US equity", dec!(12000));
    assert_eq!(
        labels(&db),
        ["Equities", "US equity", "(not split)", "Net worth"]
    );
}

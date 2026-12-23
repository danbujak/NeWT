//! Spec 020: the sample database. All data is made up.

mod support;

use newt_core::calc::Ledger;
use newt_core::goals::goal_sets;
use newt_core::model::*;
use newt_core::sample;
use newt_core::screens;
use newt_core::{Currency, Db, Queries};
use rust_decimal::Decimal;
use support::fixture::d;

fn today() -> chrono::NaiveDate {
    d("2026-12-21")
}

#[test]
fn check_in_dates_are_the_last_120_month_ends() {
    let dates = sample::check_in_dates(today());
    assert_eq!(dates.len(), 120);
    assert_eq!(dates[119], d("2026-11-30"));
    assert_eq!(dates[0], d("2016-12-31"));
    // On a month end, that day counts.
    assert_eq!(
        sample::check_in_dates(d("2026-12-31"))[119],
        d("2026-12-31")
    );
    // Leap years and short months.
    assert_eq!(
        sample::check_in_dates(d("2028-03-10"))[119],
        d("2028-02-29")
    );
}

#[test]
fn the_sample_fills_every_screen_and_logs_every_write() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("sample.db");
    let db = sample::create_at(&path, today()).unwrap();

    assert_eq!(db.checkins().unwrap().len(), 120);
    assert!(db.accounts().unwrap().len() >= 6);
    assert!(
        db.securities()
            .unwrap()
            .iter()
            .any(|s| s.kind == SecurityKind::Invested)
    );
    assert_eq!(db.target_sets().unwrap().len(), 2);
    assert!(
        db.entries().unwrap().iter().any(|e| !e.holdings.is_empty()),
        "some entries carry holdings"
    );
    // Every write went through the logged write path.
    assert!(db.changes().unwrap().len() > db.entries().unwrap().len());

    let screen = screens::dashboard_screen(&db, "all", "all", "CAD", today()).unwrap();
    assert!(screen.has_entries);
    assert!(screen.net_worth.is_some());
    assert!(screen.missing_rates.is_empty());
    assert!(screen.chart.points.len() >= 120);
}

#[test]
fn the_sample_is_named_and_is_an_ordinary_database() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("Sample.db");
    let db = sample::create_at(&path, today()).unwrap();
    assert_eq!(screens::display_name(&db).unwrap(), "Sample");
    // No sample flag is written.
    assert_eq!(db.setting("sample_data").unwrap(), None);
    drop(db);
    // It opens like any file.
    let db = newt_core::files::open_existing(&path).unwrap();
    assert_eq!(db.checkins().unwrap().len(), 120);
}

#[test]
fn a_file_still_carrying_the_old_sample_marker_is_an_ordinary_database() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("old.db");
    {
        let mut db = Db::open(&path).unwrap();
        db.write(|w| w.set_setting("sample_data", "true")).unwrap();
    }
    let db = newt_core::files::open_existing(&path).unwrap();
    assert_eq!(screens::display_name(&db).unwrap(), "old");
}

#[test]
fn the_sample_never_replaces_or_touches_another_file() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("mine.db");
    {
        let mut db = Db::open(&path).unwrap();
        let t = db.account_types().unwrap().remove(0);
        db.write(|w| w.create_account(&Account::new("Mine", t.id, newt_core::Currency::CAD)))
            .unwrap();
    }
    let bytes = std::fs::read(&path).unwrap();
    assert!(sample::create_at(&path, today()).is_err());
    assert_eq!(std::fs::read(&path).unwrap(), bytes);
    // A missing folder is refused rather than made.
    assert!(sample::create_at(&dir.path().join("no/such/Sample.db"), today()).is_err());
}

#[test]
fn the_sample_history_and_goals_make_sense() {
    // The year's ends fall in different places with the day it is built.
    for day in ["2026-01-01", "2026-12-31", "2028-02-29"] {
        let today = d(day);
        let dir = tempfile::tempdir().unwrap();
        let db = sample::create_at(&dir.path().join("sample.db"), today).unwrap();

        let closed: Vec<_> = db
            .accounts()
            .unwrap()
            .into_iter()
            .filter_map(|a| a.closed_on.map(|on| (a.id, on)))
            .collect();
        assert_eq!(closed.len(), 2);
        let entries = db.entries().unwrap();
        for (id, on) in closed {
            assert!(entries.iter().all(|e| e.account_id != id || e.date < on));
        }

        let chart = screens::dashboard_screen(&db, "all", "all", "CAD", today)
            .unwrap()
            .chart;
        let totals: Vec<Decimal> = chart
            .points
            .iter()
            .map(|p| &p.net_worth)
            .map(|a| a.amount.parse().unwrap())
            .collect();
        assert!(totals.windows(2).any(|w| w[1] < w[0]), "it goes down too");

        // The plan starts beside the year end its amount comes from.
        let year: i32 = db
            .setting("projection_plan_year")
            .unwrap()
            .unwrap()
            .parse()
            .unwrap();
        let amount: Decimal = db
            .setting("projection_plan_amount")
            .unwrap()
            .unwrap()
            .parse()
            .unwrap();
        let start = d(&format!("{}-12-31", year - 1));
        let ledger = Ledger::load(&db).unwrap();
        let then = ledger.net_worth(start, Currency::CAD).unwrap().net_worth;
        assert!((then.amount - amount).abs() <= Decimal::from(500));

        let sets = goal_sets(&db).unwrap();
        let (past, ahead): (Vec<_>, Vec<_>) = sets.iter().partition(|s| s.date < today);
        assert_eq!(past.len(), 5);
        let target = |s: &newt_core::goals::GoalSet| -> Decimal {
            s.buckets.values().filter_map(|f| f.target).sum()
        };
        let now = ledger.net_worth(today, Currency::CAD).unwrap().net_worth;
        assert!(target(ahead[0]) > now.amount);
        let met: Vec<bool> = past
            .iter()
            .map(|s| {
                let then = ledger.net_worth(s.date, Currency::CAD).unwrap().net_worth;
                then.amount >= target(s)
            })
            .collect();
        assert!(
            met.contains(&true) && met.contains(&false),
            "{day}: {met:?}"
        );
    }
}

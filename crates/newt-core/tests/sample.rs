//! Spec 020: the sample database. All data is made up.

mod support;

use newt_core::model::*;
use newt_core::sample;
use newt_core::screens;
use newt_core::{Db, Queries};
use support::fixture::d;

fn today() -> chrono::NaiveDate {
    d("2026-12-21")
}

#[test]
fn check_in_dates_are_the_last_24_month_ends() {
    let dates = sample::check_in_dates(today());
    assert_eq!(dates.len(), 24);
    assert_eq!(dates[23], d("2026-11-30"));
    assert_eq!(dates[0], d("2024-12-31"));
    // On a month end, that day counts.
    assert_eq!(sample::check_in_dates(d("2026-12-31"))[23], d("2026-12-31"));
    // Leap years and short months.
    assert_eq!(sample::check_in_dates(d("2028-03-10"))[23], d("2028-02-29"));
}

#[test]
fn the_sample_fills_every_screen_and_logs_every_write() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("sample.db");
    let db = sample::create_at(&path, today()).unwrap();

    assert_eq!(db.checkins().unwrap().len(), 24);
    assert!(db.accounts().unwrap().len() >= 6);
    assert!(
        db.securities()
            .unwrap()
            .iter()
            .any(|s| s.kind == SecurityKind::Invested)
    );
    assert_eq!(db.target_sets().unwrap().len(), 1);
    assert!(
        db.entries().unwrap().iter().any(|e| !e.holdings.is_empty()),
        "some entries carry holdings"
    );
    // Every write went through the logged write path.
    assert!(db.changes().unwrap().len() > db.entries().unwrap().len());

    let screen = screens::dashboard_screen(&db, "all", "CAD", today()).unwrap();
    assert!(screen.has_entries);
    assert!(screen.net_worth.is_some());
    assert!(screen.missing_rates.is_empty());
    assert!(screen.chart.points.len() >= 24);
}

#[test]
fn creating_again_resets_to_a_fresh_sample() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("sample.db");
    {
        let mut db = sample::create_at(&path, today()).unwrap();
        let account = db.accounts().unwrap().remove(0);
        db.write(|w| w.delete_account(account.id)).unwrap();
        db.write(|w| w.create_account(&Account::new("Mine", account.type_id, account.currency)))
            .unwrap();
    }
    let db = sample::create_at(&path, today()).unwrap();
    assert!(db.accounts().unwrap().iter().all(|a| a.name != "Mine"));
    assert_eq!(db.checkins().unwrap().len(), 24);
}

#[test]
fn creating_never_touches_another_file() {
    let dir = tempfile::tempdir().unwrap();
    let real = dir.path().join("newt.db");
    drop(Db::open(&real).unwrap());
    let before = std::fs::read(&real).unwrap();
    let sub = dir.path().join("sample");
    std::fs::create_dir_all(&sub).unwrap();
    sample::create_at(&sub.join("newt.db"), today()).unwrap();
    assert_eq!(std::fs::read(&real).unwrap(), before);
}

#[test]
fn the_sample_is_marked_and_only_a_sample_is_ever_replaced() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("sample.db");
    let db = sample::create_at(&path, today()).unwrap();
    assert!(sample::is_sample(&db));
    drop(db);

    // A database that isn't the sample is refused and keeps its data.
    let mine = dir.path().join("mine.db");
    {
        let mut db = Db::open(&mine).unwrap();
        let t = db.account_types().unwrap().remove(0);
        db.write(|w| w.create_account(&Account::new("Mine", t.id, newt_core::Currency::CAD)))
            .unwrap();
        assert!(!sample::is_sample(&db));
    }
    let bytes = std::fs::read(&mine).unwrap();
    assert!(sample::create_at(&mine, today()).is_err());
    // Refusing didn't touch it (no migration, no journal change).
    assert_eq!(std::fs::read(&mine).unwrap(), bytes);
    assert_eq!(Db::open(&mine).unwrap().accounts().unwrap().len(), 1);

    // So is a file that isn't a database at all.
    let text = dir.path().join("notes.txt");
    std::fs::write(&text, "hello").unwrap();
    assert!(sample::create_at(&text, today()).is_err());
    assert_eq!(std::fs::read(&text).unwrap(), b"hello");
}

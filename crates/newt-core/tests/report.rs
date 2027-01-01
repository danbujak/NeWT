//! The snapshot PDF (spec 045).

use chrono::NaiveDate;
use newt_core::{report, sample, screens};

fn today() -> NaiveDate {
    NaiveDate::from_ymd_opt(2030, 6, 30).unwrap()
}

#[test]
fn the_sample_database_makes_every_page() {
    let dir = tempfile::tempdir().unwrap();
    let db = sample::create_at(&dir.path().join("sample.db"), today()).unwrap();
    let bytes = report::render(&db, today(), today()).unwrap();
    let text = String::from_utf8_lossy(&bytes);
    for title in [
        "Net worth, with targets",
        "What changed",
        "Allocation",
        "Next milestone by class",
        "All milestones",
        "Snapshots",
        "Allocation over time",
        "Retirement",
        "Income",
        "Accounts",
        "Holdings",
        "Plan",
    ] {
        assert!(text.contains(title), "{title} is missing");
    }
    if let Some(out) = std::env::var_os("NEWT_REPORT_OUT") {
        std::fs::write(out, &bytes).unwrap();
    }
}

#[test]
fn saving_remembers_the_folder() {
    let dir = tempfile::tempdir().unwrap();
    let mut db = sample::create_at(&dir.path().join("sample.db"), today()).unwrap();
    assert_eq!(
        report::suggested_path(&db, today()).unwrap(),
        "NeWT snapshot 2030-06-30.pdf"
    );
    let folder = dir.path().join("drive");
    std::fs::create_dir(&folder).unwrap();
    let path = folder.join("mine.pdf");
    report::export(&mut db, path.to_str().unwrap(), today(), today()).unwrap();
    assert!(std::fs::read(&path).unwrap().starts_with(b"%PDF"));
    assert_eq!(
        report::suggested_path(&db, today()).unwrap(),
        folder
            .join("NeWT snapshot 2030-06-30.pdf")
            .to_str()
            .unwrap()
    );
    // A folder that has gone is forgotten.
    std::fs::remove_dir_all(&folder).unwrap();
    assert_eq!(
        report::suggested_path(&db, today()).unwrap(),
        "NeWT snapshot 2030-06-30.pdf"
    );
}

fn text_of(db: &newt_core::Db) -> String {
    String::from_utf8_lossy(&report::render(db, today(), today()).unwrap()).into_owned()
}

#[test]
fn an_empty_database_leaves_out_empty_sections() {
    let dir = tempfile::tempdir().unwrap();
    let db = newt_core::files::create_new(&dir.path().join("empty.db")).unwrap();
    let text = text_of(&db);
    assert!(text.contains("Net worth"));
    for title in ["What it's made of", "Net worth, with targets", "Allocation"] {
        assert!(!text.contains(title), "{title} is empty");
    }
}

#[test]
fn a_missing_rate_is_named() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("sample.db");
    drop(sample::create_at(&path, today()).unwrap());
    let raw = rusqlite::Connection::open(&path).unwrap();
    raw.execute("DELETE FROM fx_rates", []).unwrap();
    drop(raw);
    let db = newt_core::files::open_existing(&path).unwrap();
    let text = text_of(&db);
    assert!(text.contains("USD"));
    assert!(text.contains("Milestones"));
    assert!(!text.contains("No targets set"));
}

#[test]
fn an_old_snapshot_leaves_out_what_came_after() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("sample.db");
    let db = sample::create_at(&path, today()).unwrap();
    let rows = screens::snapshots_screen(&db, today(), "CAD").unwrap().rows;
    let old = rows.last().unwrap();
    let date = NaiveDate::parse_from_str(&rows[1].date, "%Y-%m-%d").unwrap();
    let bytes = report::render(&db, date, today()).unwrap();
    let text = String::from_utf8_lossy(&bytes);
    assert!(text.contains(&date.format("%B %-d, %Y").to_string()));
    assert!(text.contains(&old.date[..4]));
    // The past asset mix still applies on the snapshot's own date.
    assert!(!text.contains("Targets, milestones"));
    // Neither the newer snapshot nor the plan.
    let newest = NaiveDate::parse_from_str(&rows[0].date, "%Y-%m-%d").unwrap();
    assert!(!text.contains(&newest.format("%b %-d, %Y").to_string()));
    assert!(!text.contains("Due next"));
    // The database itself is untouched.
    let after = screens::snapshots_screen(&db, today(), "CAD").unwrap().rows;
    assert_eq!(after.len(), rows.len());
    assert!(!screens::plan_screen(&db, today()).unwrap().to_do.is_empty());
    if let Some(out) = std::env::var_os("NEWT_REPORT_OLD_OUT") {
        std::fs::write(out, &bytes).unwrap();
    }
}

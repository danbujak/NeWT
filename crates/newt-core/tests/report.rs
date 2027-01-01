//! The snapshot PDF (spec 045).

use chrono::NaiveDate;
use newt_core::{report, sample};

fn today() -> NaiveDate {
    NaiveDate::from_ymd_opt(2030, 6, 30).unwrap()
}

#[test]
fn the_sample_database_makes_every_page() {
    let dir = tempfile::tempdir().unwrap();
    let db = sample::create_at(&dir.path().join("sample.db"), today()).unwrap();
    let bytes = report::render(&db, today()).unwrap();
    let text = String::from_utf8_lossy(&bytes);
    for title in [
        "Net worth, with targets",
        "What changed",
        "Allocation",
        "Next milestone by class",
        "All milestones",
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
    report::export(&mut db, path.to_str().unwrap(), today()).unwrap();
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

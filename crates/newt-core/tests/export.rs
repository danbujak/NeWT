//! JSON and CSV export (spec 008). IDs are replaced by stable labels before
//! comparing with the expected files in `tests/data`. To rewrite them after an
//! intended change, run with `NEWT_UPDATE_EXPECTED=1` and review the diff.
//! The expected CSV files end in `.expected`, because `.gitignore` keeps real
//! `*.csv` files out of the repository.

mod support;

use std::fs;
use std::path::{Path, PathBuf};

use chrono::{TimeZone, Utc};
use newt_core::export;
use support::fixture::d;
use support::full::{full_db, label_ids};

fn data(path: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("data")
        .join(path)
}

fn check(actual: &str, expected_file: &str) {
    let file = data(expected_file);
    if std::env::var_os("NEWT_UPDATE_EXPECTED").is_some() {
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(&file, actual).unwrap();
    }
    let expected = fs::read_to_string(&file).unwrap();
    assert_eq!(actual, expected, "{expected_file}");
}

fn now() -> chrono::DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 12, 20, 14, 30, 0).unwrap()
}

#[test]
fn json_export_matches_the_expected_file() {
    let dir = tempfile::tempdir().unwrap();
    let db = full_db(&dir.path().join("newt.db"));
    let file = dir.path().join("out.json");
    export::write_json(&db, &file, now()).unwrap();
    let text = fs::read_to_string(&file).unwrap();
    assert!(!dir.path().join("out.json.partial").exists());

    // Amounts stay exact text; the deleted entry and `deleted_at` are absent.
    assert!(text.contains("\"amount\": \"0.10\""));
    assert!(!text.contains("deleted_at"));
    assert!(!text.contains("\"amount\": \"5\""));
    let parsed: serde_json::Value = serde_json::from_str(&text).unwrap();
    assert_eq!(parsed["format"], "newt-export");
    assert_eq!(parsed["exported_at"], "2026-12-20T14:30:00Z");
    assert_eq!(parsed["entries"].as_array().unwrap().len(), 4);

    check(&label_ids(&text), "export.json");
}

#[test]
fn csv_export_matches_the_expected_files() {
    let dir = tempfile::tempdir().unwrap();
    let db = full_db(&dir.path().join("newt.db"));
    let out = dir.path().join("out");
    fs::create_dir(&out).unwrap();
    let folder = export::write_csv(&db, &out, d("2026-12-20")).unwrap();
    assert_eq!(folder, out.join("NeWT export 2026-12-20"));

    for table in export::TABLES.iter().copied().chain(["balances"]) {
        let bytes = fs::read(folder.join(format!("{table}.csv"))).unwrap();
        assert!(
            bytes.starts_with("\u{FEFF}".as_bytes()),
            "{table} has a BOM"
        );
        let text = String::from_utf8(bytes).unwrap();
        assert!(text.contains("\r\n"));
        assert!(
            !text.replace("\r\n", "").contains('\n'),
            "{table}: only CRLF"
        );
        check(&label_ids(&text), &format!("export-csv/{table}.expected"));
    }

    // A second export on the same day gets its own folder.
    let second = export::write_csv(&db, &out, d("2026-12-20")).unwrap();
    assert_eq!(second, out.join("NeWT export 2026-12-20 (2)"));
}

#[test]
fn a_failed_csv_export_leaves_no_folder_behind() {
    let dir = tempfile::tempdir().unwrap();
    let db = full_db(&dir.path().join("newt.db"));
    // The parent is a regular file, so the folder can't be made.
    let file = dir.path().join("a-file");
    fs::write(&file, b"x").unwrap();
    assert!(export::write_csv(&db, &file, d("2026-12-20")).is_err());

    // A successful export leaves exactly one new folder.
    let parent = dir.path().join("parent");
    fs::create_dir(&parent).unwrap();
    export::write_csv(&db, &parent, d("2026-12-20")).unwrap();
    assert_eq!(fs::read_dir(&parent).unwrap().count(), 1);
}

#[test]
fn the_holdings_tables_are_exported() {
    for table in [
        "asset_classes",
        "securities",
        "entry_holdings",
        "allocation_targets",
        "allocation_target_lines",
    ] {
        assert!(export::TABLES.contains(&table), "{table}");
    }
}

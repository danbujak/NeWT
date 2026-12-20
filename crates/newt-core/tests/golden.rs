//! The golden test (spec 006): import the real spreadsheet and check that
//! NeWT's net worth matches every History tab total.
//!
//! The spreadsheet and its map are personal data and are never committed, so
//! this test only runs where they are, when both are named by environment
//! variables. Anywhere else (CI included) it reports that it was skipped and
//! passes:
//!
//! ```text
//! NEWT_WORKBOOK=/path/to/NetWorthTracker.xlsx \
//! NEWT_IMPORT_MAP=/path/to/import-map.toml \
//! cargo test -p newt-core --test golden -- --nocapture
//! ```

use std::path::PathBuf;

use newt_core::import::{ImportMap, compare_with_history, import_workbook, read_workbook};
use newt_core::{Db, Ledger};

fn input(var: &str) -> Option<PathBuf> {
    let path = PathBuf::from(std::env::var_os(var)?);
    path.exists().then_some(path)
}

#[test]
fn every_history_total_matches_the_spreadsheet() {
    let (Some(workbook), Some(map)) = (input("NEWT_WORKBOOK"), input("NEWT_IMPORT_MAP")) else {
        eprintln!("golden test skipped: set NEWT_WORKBOOK and NEWT_IMPORT_MAP to run it");
        return;
    };
    let book = read_workbook(&workbook).expect("the workbook reads");
    let map = ImportMap::parse(&std::fs::read_to_string(&map).expect("the map reads"))
        .expect("the map parses");
    let mut db = Db::open_in_memory().expect("a database");
    let report = db
        .write(|w| import_workbook(w, &book, &map))
        .expect("the import succeeds");
    for warning in &report.warnings {
        eprintln!("warning: {warning}");
    }
    let ledger = Ledger::load(&db).expect("the ledger loads");
    let rows = compare_with_history(&ledger, &book.history).expect("totals compute");
    let failures: Vec<String> = rows
        .iter()
        .filter(|r| !r.matches() && !map.accepts(r))
        .map(|r| match (r.checkin_date, r.difference()) {
            (Some(date), Some(diff)) => format!(
                "History {} vs check-in {date}: NeWT is off by {}",
                r.history_date,
                diff.round_dp(2)
            ),
            _ => format!(
                "History {}: no snapshot within the match window",
                r.history_date
            ),
        })
        .collect();
    eprintln!(
        "golden test: {} History rows, {} snapshots, {} match",
        rows.len(),
        book.snapshots.len(),
        rows.len() - failures.len()
    );
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

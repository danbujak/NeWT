//! Runs the built `newt` binary and checks its output.

use assert_cmd::Command;

#[test]
fn version_flag_prints_the_core_version() {
    let output = Command::cargo_bin("newt")
        .expect("the newt binary is built")
        .arg("--version")
        .output()
        .expect("newt runs");
    assert!(output.status.success());
    let stdout = String::from_utf8(output.stdout).expect("output is UTF-8");
    assert_eq!(stdout.trim(), format!("newt {}", newt_core::version()));
}

#[path = "../../newt-core/tests/support/example_workbook.rs"]
mod example_workbook;

fn newt(args: &[&std::ffi::OsStr]) -> (bool, String, String) {
    let output = Command::cargo_bin("newt")
        .expect("the newt binary is built")
        .args(args)
        .output()
        .expect("newt runs");
    (
        output.status.success(),
        String::from_utf8(output.stdout).expect("UTF-8"),
        String::from_utf8(output.stderr).expect("UTF-8"),
    )
}

#[test]
fn import_a_workbook_then_ask_for_net_worth_and_history() {
    let dir = tempfile::tempdir().expect("temp dir");
    let workbook = dir.path().join("example.xlsx");
    let map = dir.path().join("map.toml");
    let db = dir.path().join("data").join("newt.db");
    example_workbook::write_example_workbook(&workbook);

    let (ok, out, err) = newt(&[
        "import-map".as_ref(),
        workbook.as_os_str(),
        "--out".as_ref(),
        map.as_os_str(),
    ]);
    assert!(ok, "{err}");
    assert!(out.contains("Wrote 7 accounts from 4 snapshots"), "{out}");
    let text = std::fs::read_to_string(&map).expect("map written");
    assert!(text.starts_with("# NeWT import map."));
    assert!(text.contains("\"12 Main\""));

    // It won't overwrite a map you may have edited.
    let (ok, _, err) = newt(&[
        "import-map".as_ref(),
        workbook.as_os_str(),
        "--out".as_ref(),
        map.as_os_str(),
    ]);
    assert!(!ok);
    assert!(err.contains("--force"), "{err}");

    let (ok, out, err) = newt(&[
        "import".as_ref(),
        workbook.as_os_str(),
        "--map".as_ref(),
        map.as_os_str(),
        "--db".as_ref(),
        db.as_os_str(),
        "--check".as_ref(),
    ]);
    assert!(ok, "{out}\n{err}");
    assert!(out.contains("Imported 4 snapshots"), "{out}");
    assert!(out.contains("All 4 History totals match."), "{out}");

    let (ok, out, err) = newt(&[
        "networth".as_ref(),
        "--as-of".as_ref(),
        "2022-06-01".as_ref(),
        "--db".as_ref(),
        db.as_os_str(),
    ]);
    assert!(ok, "{err}");
    assert!(
        out.starts_with("Net worth on 2022-06-01: CAD 229900"),
        "{out}"
    );
    assert!(out.contains("Property"), "{out}");

    let (ok, out, err) = newt(&[
        "networth".as_ref(),
        "--as-of".as_ref(),
        "2022-06-01".as_ref(),
        "--currency".as_ref(),
        "usd".as_ref(),
        "--db".as_ref(),
        db.as_os_str(),
    ]);
    assert!(ok, "{err}");
    assert!(out.starts_with("Net worth on 2022-06-01: USD "), "{out}");

    let (ok, out, err) = newt(&["history".as_ref(), "--db".as_ref(), db.as_os_str()]);
    assert!(ok, "{err}");
    assert_eq!(out.lines().count(), 5, "{out}");
    assert!(out.contains("238000"), "{out}");
}

#[test]
fn a_missing_rate_is_an_error_not_a_number() {
    let dir = tempfile::tempdir().expect("temp dir");
    let workbook = dir.path().join("example.xlsx");
    let map = dir.path().join("map.toml");
    let db = dir.path().join("newt.db");
    example_workbook::write_example_workbook(&workbook);
    newt(&[
        "import-map".as_ref(),
        workbook.as_os_str(),
        "-o".as_ref(),
        map.as_os_str(),
    ]);
    newt(&[
        "import".as_ref(),
        workbook.as_os_str(),
        "-m".as_ref(),
        map.as_os_str(),
        "--db".as_ref(),
        db.as_os_str(),
    ]);
    // Before the first stored rate, USD amounts can't be converted.
    let (ok, _, err) = newt(&[
        "networth".as_ref(),
        "--as-of".as_ref(),
        "2020-06-01".as_ref(),
        "--currency".as_ref(),
        "USD".as_ref(),
        "--db".as_ref(),
        db.as_os_str(),
    ]);
    assert!(!ok);
    assert!(err.contains("no FX rate"), "{err}");
}

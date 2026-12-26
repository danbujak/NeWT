//! `import-past-mix` (spec 040). All data is made up.

use std::path::Path;

use assert_cmd::Command;
use newt_core::Db;
use newt_core::past_mix::past_mix;

fn run(db: &Path, file: &Path, extra: &[&str]) -> (bool, String, String) {
    let output = Command::cargo_bin("newt-cli")
        .expect("the newt-cli binary is built")
        .arg("import-past-mix")
        .arg(file)
        .arg("--db")
        .arg(db)
        .args(extra)
        .output()
        .expect("newt-cli runs");
    (
        output.status.success(),
        String::from_utf8(output.stdout).expect("UTF-8"),
        String::from_utf8(output.stderr).expect("UTF-8"),
    )
}

const FILE: &str = r#"
[[period]]
from = "2020-01-01"
to = "2020-06-30"

[period.shares]
"US equity" = "30"
"Cash" = "70"
"#;

#[test]
fn import_past_mix_previews_saves_and_refuses() {
    let dir = tempfile::tempdir().expect("temp dir");
    let db_path = dir.path().join("newt.db");
    let file = dir.path().join("mix.toml");
    std::fs::write(&file, FILE).expect("file");
    let stored = || past_mix(&Db::open(&db_path).expect("database")).expect("past mix");

    let (ok, out, err) = run(&db_path, &file, &["--dry-run"]);
    assert!(ok, "{err}");
    for expected in [
        "2020-01-01 to 2020-06-30",
        "US equity  30%",
        "1 ranges in the file, 0 stored now.",
        "Dry run: nothing saved.",
    ] {
        assert!(out.contains(expected), "{expected}: {out}");
    }
    assert!(stored().is_empty());

    let (ok, out, err) = run(&db_path, &file, &[]);
    assert!(ok, "{err}");
    assert!(out.contains("Safety backup: "), "{out}");
    assert!(out.contains("Saved."), "{out}");
    assert_eq!(stored().len(), 1);

    let (ok, out, err) = run(&db_path, &file, &[]);
    assert!(ok, "{err}");
    assert!(out.contains("Nothing to change."), "{out}");
    assert!(!out.contains("Safety backup"), "{out}");

    std::fs::write(&file, FILE.replace("\"70\"", "\"20\"")).expect("file");
    let (ok, out, err) = run(&db_path, &file, &[]);
    assert!(!ok);
    assert!(err.contains("add up to 50"), "{err}");
    assert!(!out.contains("Safety backup"), "{out}");
    assert_eq!(stored().len(), 1);
}

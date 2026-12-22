//! `import-goals` (spec 029). All data is made up.

use std::path::Path;

use assert_cmd::Command;
use newt_core::Db;
use newt_core::goals::{Bucket, buckets, goal_years};

fn run(db: &Path, file: &Path, extra: &[&str]) -> (bool, String, String) {
    let output = Command::cargo_bin("newt-cli")
        .expect("the newt-cli binary is built")
        .arg("import-goals")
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
[[bucket]]
name = "bonds"
group = "Investments"
income = "withdrawal"

[[bucket]]
name = "House fund"

[[year]]
year = 2020
rent_target = "6000.00"
rent_actual = "5000.00"

[year.buckets]
"bonds" = { target = "70000.00", actual = "60000.00" }
"House fund" = { actual = "1000.00" }

[[year]]
year = 2021
net_worth_target = "900000.00"
"#;

#[test]
fn import_goals_matches_buckets_by_name_and_writes_only_when_asked() {
    let dir = tempfile::tempdir().expect("temp dir");
    let db_path = dir.path().join("newt.db");
    let file = dir.path().join("goals.toml");
    std::fs::write(&file, FILE).expect("file");
    Db::open(&db_path)
        .expect("database")
        .write(|w| w.create_bucket(&Bucket::new("Bonds", "Investments")))
        .expect("bucket");
    let stored = || {
        let db = Db::open(&db_path).expect("database");
        (
            buckets(&db).expect("buckets"),
            goal_years(&db).expect("years"),
        )
    };

    let (ok, out, err) = run(&db_path, &file, &["--dry-run"]);
    assert!(ok, "{err}");
    assert!(out.contains("Buckets matched by name: \"Bonds\"."), "{out}");
    assert!(
        out.contains("In the file but not in NeWT: \"House fund\"."),
        "{out}"
    );
    assert!(
        out.contains("2020  Bonds actual: nothing -> 60,000.00"),
        "{out}"
    );
    assert!(out.contains("would be refused"), "{out}");
    assert!(stored().1.is_empty());

    let (ok, _, err) = run(&db_path, &file, &[]);
    assert!(!ok);
    assert!(err.contains("--create-buckets"), "{err}");
    assert_eq!(stored().0.len(), 1);
    assert!(stored().1.is_empty());

    let (ok, out, err) = run(&db_path, &file, &["--create-buckets"]);
    assert!(ok, "{err}");
    assert!(out.contains("Safety backup: "), "{out}");
    let (list, years) = stored();
    assert_eq!(list.len(), 2);
    assert_eq!(years.len(), 2);
    assert_eq!(years[0].buckets.len(), 2);

    // Again: the same file changes nothing.
    let (ok, out, err) = run(&db_path, &file, &[]);
    assert!(ok, "{err}");
    assert!(out.contains("0 figures to change."), "{out}");
    assert!(out.contains("Nothing to change."), "{out}");
}

#[test]
fn import_goals_refuses_a_bad_file_whole() {
    let dir = tempfile::tempdir().expect("temp dir");
    let db_path = dir.path().join("newt.db");
    let file = dir.path().join("goals.toml");
    for (text, why) in [
        ("[[year]]\nyear = 2200\nrent_actual = \"1\"\n", "isn't over"),
        ("[[year]]\nyear = 2020\nrent_target = 1.5\n", "goals file"),
        (
            "[[year]]\nyear = 2020\nrent_target = \"lots\"\n",
            "not an amount",
        ),
        (
            "[[year]]\nyear = 2020\n[[year]]\nyear = 2020\n",
            "listed twice",
        ),
        (
            "[[year]]\nyear = 2020\nnet_worth_target = \"5\"\n[year.buckets]\nA = { target = \"1\" }\n",
            "leave out",
        ),
        (
            "[[year]]\nyear = 2020\n[year.buckets]\n\"\" = { target = \"1\" }\n",
            "no name",
        ),
    ] {
        std::fs::write(&file, text).expect("file");
        let (ok, _, err) = run(&db_path, &file, &["--create-buckets"]);
        assert!(!ok, "{text}");
        assert!(err.contains(why), "{err}");
    }
    let db = Db::open(&db_path).expect("database");
    assert!(buckets(&db).expect("buckets").is_empty());
}

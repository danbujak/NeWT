//! `import-income` (spec 036). All data is made up.

use std::path::Path;

use assert_cmd::Command;
use newt_core::Db;
use newt_core::income_lines::{categories, lines};

fn run(db: &Path, file: &Path, extra: &[&str]) -> (bool, String, String) {
    let output = Command::cargo_bin("newt-cli")
        .expect("the newt-cli binary is built")
        .arg("import-income")
        .arg(file)
        .arg("--db")
        .arg(db)
        // Nothing listens here, so a fetch fails at once.
        .args(["--valet-url", "http://127.0.0.1:1"])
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
[[category]]
type = "rental"
name = "Rental tax"
counts_as = "rental_tax"

[[category]]
type = "deductions"
name = "Income tax"

[[line]]
year = 2019
date = "2019-12-31"
type = "rental"
category = "Rental tax"
amount = "1000"
currency = "CAD"
whole_year = true

[[line]]
year = 2019
date = "2019-12-31"
type = "deductions"
category = "Income tax"
amount = "200"
currency = "USD"
"#;

#[test]
fn import_income_previews_lines_and_waits_for_sign_answers() {
    let dir = tempfile::tempdir().expect("temp dir");
    let db_path = dir.path().join("newt.db");
    let file = dir.path().join("income.toml");
    std::fs::write(&file, FILE).expect("file");
    let stored = || {
        let db = Db::open(&db_path).expect("database");
        (
            categories(&db).expect("categories"),
            lines(&db).expect("lines"),
        )
    };

    let (ok, out, err) = run(&db_path, &file, &["--dry-run"]);
    assert!(ok, "{err}");
    for expected in [
        "Categories to create: rental \"Rental tax\", deductions \"Income tax\".",
        "2019  lines: 2 to add, 0 to remove",
        "2019  rental total: 1000 CAD",
        "Whole-year totals:\n  2019  2019-12-31  rental \"Rental tax\"  1000 CAD",
        "Dated 31 December but not marked whole year:\n  2019  2019-12-31  deductions",
        "Money back:\n  2019",
        "needs an answer (2019 rental total: 1000 as typed, -1000 opposite)",
        "Nothing was saved.",
    ] {
        assert!(out.contains(expected), "{expected}: {out}");
    }
    assert!(stored().1.is_empty());

    let (ok, out, err) = run(&db_path, &file, &[]);
    assert!(!ok);
    assert!(err.contains("opposite"), "{err}");
    assert!(!out.contains("Safety backup"), "{out}");
    assert!(stored().0.is_empty());

    let answered = FILE.replace(
        "whole_year = true",
        "whole_year = true\nsign = \"opposite\"",
    );
    std::fs::write(&file, answered).expect("file");
    let (ok, out, err) = run(&db_path, &file, &[]);
    assert!(ok, "{err}");
    assert!(out.contains("Safety backup: "), "{out}");
    assert!(out.contains("Saved."), "{out}");
    // The rows are saved even though the rate couldn't be fetched.
    assert!(
        out.contains("Couldn't get the year's average rate."),
        "{out}"
    );
    assert_eq!(stored().1.len(), 2);

    let (ok, out, err) = run(&db_path, &file, &[]);
    assert!(ok, "{err}");
    assert!(out.contains("Nothing to change."), "{out}");
}

#[test]
fn add_income_rows_describes_what_is_typed_and_adds_the_rest_blank() {
    use newt_core::income_lines::rows_of_lines;

    let dir = tempfile::tempdir().expect("temp dir");
    let db_path = dir.path().join("newt.db");
    let typed = dir.path().join("income.toml");
    std::fs::write(
        &typed,
        FILE.replace("amount = \"200\"", "amount = \"-200\"")
            .replace(
                "whole_year = true",
                "whole_year = true\nsign = \"as-typed\"",
            ),
    )
    .expect("file");
    let (ok, _, err) = run(&db_path, &typed, &[]);
    assert!(ok, "{err}");

    let rows = dir.path().join("rows.toml");
    std::fs::write(
        &rows,
        r#"
[[row]]
year = 2019
type = "deductions"
category = "Income tax"
currency = "USD"
source = "Example Employer"
note = "Tax withheld"

[[row]]
year = 2019
type = "deductions"
category = "Income tax"
currency = "USD"
source = "Example Employer"
note = "2020 tax return"
"#,
    )
    .expect("file");
    let add = |extra: &[&str]| {
        let output = Command::cargo_bin("newt-cli")
            .expect("the newt-cli binary is built")
            .arg("add-income-rows")
            .arg(&rows)
            .arg("--db")
            .arg(&db_path)
            .args(extra)
            .output()
            .expect("newt-cli runs");
        assert!(output.status.success(), "{output:?}");
        String::from_utf8(output.stdout).expect("UTF-8")
    };
    let stored = || rows_of_lines(&Db::open(&db_path).expect("database")).expect("rows");

    let before = stored();
    assert!(add(&["--dry-run"]).contains("Nothing was saved."));
    assert_eq!(stored(), before);

    add(&[]);
    let after = stored();
    assert_eq!(after.len(), before.len() + 1);
    assert_eq!(
        lines(&Db::open(&db_path).expect("database"))
            .expect("lines")
            .len(),
        2
    );
    let described = after
        .iter()
        .find(|l| l.note.as_deref() == Some("Tax withheld"))
        .expect("the typed line");
    assert!(!described.blank);
    assert!(
        before
            .iter()
            .any(|l| l.id == described.id && l.amount == described.amount)
    );

    assert!(add(&[]).contains("Nothing to change."));
}

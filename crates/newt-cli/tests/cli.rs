//! Runs the built `newt-cli` binary and checks its output.

use assert_cmd::Command;

#[test]
fn version_flag_prints_the_core_version() {
    let output = Command::cargo_bin("newt-cli")
        .expect("the newt-cli binary is built")
        .arg("--version")
        .output()
        .expect("newt-cli runs");
    assert!(output.status.success());
    let stdout = String::from_utf8(output.stdout).expect("output is UTF-8");
    assert_eq!(stdout.trim(), format!("newt-cli {}", newt_core::version()));
}

#[path = "../../newt-core/tests/support/example_workbook.rs"]
mod example_workbook;

fn newt(args: &[&std::ffi::OsStr]) -> (bool, String, String) {
    let output = Command::cargo_bin("newt-cli")
        .expect("the newt-cli binary is built")
        .args(args)
        .output()
        .expect("newt-cli runs");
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

/// The made-up workbook imported into a fresh database.
fn imported_example(dir: &std::path::Path) -> std::path::PathBuf {
    let workbook = dir.join("example.xlsx");
    let map = dir.join("map.toml");
    let db = dir.join("newt.db");
    example_workbook::write_example_workbook(&workbook);
    let (ok, _, err) = newt(&[
        "import-map".as_ref(),
        workbook.as_os_str(),
        "-o".as_ref(),
        map.as_os_str(),
    ]);
    assert!(ok, "{err}");
    let (ok, _, err) = newt(&[
        "import".as_ref(),
        workbook.as_os_str(),
        "-m".as_ref(),
        map.as_os_str(),
        "--db".as_ref(),
        db.as_os_str(),
    ]);
    assert!(ok, "{err}");
    db
}

#[test]
fn accounts_are_listed_by_type_then_institution_with_their_values() {
    let dir = tempfile::tempdir().expect("temp dir");
    let db = imported_example(dir.path());
    let (ok, out, err) = newt(&[
        "accounts".as_ref(),
        "--as-of".as_ref(),
        "2022-12-01".as_ref(),
        "--db".as_ref(),
        db.as_os_str(),
    ]);
    assert!(ok, "{err}");
    assert!(
        out.starts_with("Accounts on 2022-12-01, values in CAD"),
        "{out}"
    );
    assert!(out.contains("\nCash\n"), "{out}");
    assert!(out.contains("Example Chequing (1234)"), "{out}");
    assert!(out.contains("Total Cash"), "{out}");
    assert!(out.contains(" x 50%"), "{out}");
    assert!(
        out.trim_end().ends_with("Net worth: CAD 238,000.00"),
        "{out}"
    );
    // Closed accounts only with --all.
    assert!(!out.contains("Old Savings"), "{out}");
    let (ok, out, err) = newt(&[
        "accounts".as_ref(),
        "--as-of".as_ref(),
        "2022-12-01".as_ref(),
        "--all".as_ref(),
        "--db".as_ref(),
        db.as_os_str(),
    ]);
    assert!(ok, "{err}");
    assert!(out.contains("closed 2022-12-01"), "{out}");
}

#[test]
fn growth_summarizes_one_date() {
    let dir = tempfile::tempdir().expect("temp dir");
    let db = imported_example(dir.path());
    let (ok, out, err) = newt(&[
        "growth".as_ref(),
        "--as-of".as_ref(),
        "2022-12-01".as_ref(),
        "--db".as_ref(),
        db.as_os_str(),
    ]);
    assert!(ok, "{err}");
    assert!(out.starts_with("2022-12-01, in CAD"), "{out}");
    assert!(out.contains("238,000.00"), "{out}");
    assert!(
        out.contains("By type") && out.contains("By tax treatment"),
        "{out}"
    );
    assert!(out.contains("Latest check-in"), "{out}");
    // 238,000 at 2022-12-01 minus 229,900 at 2022-06-01.
    assert!(out.contains("8,100.00"), "{out}");
}

#[test]
fn the_query_commands_work_on_an_empty_database() {
    let dir = tempfile::tempdir().expect("temp dir");
    let db = dir.path().join("empty.db");
    let (ok, out, err) = newt(&["accounts".as_ref(), "--db".as_ref(), db.as_os_str()]);
    assert!(ok, "{err}");
    assert!(out.contains("(no accounts)"), "{out}");
    assert!(out.contains("Net worth: CAD 0.00"), "{out}");
    let (ok, out, err) = newt(&["growth".as_ref(), "--db".as_ref(), db.as_os_str()]);
    assert!(ok, "{err}");
    assert!(out.contains("No check-in on or before"), "{out}");
}

#[test]
fn the_query_commands_report_a_missing_rate() {
    let dir = tempfile::tempdir().expect("temp dir");
    let db = imported_example(dir.path());
    for command in ["accounts", "growth"] {
        let (ok, _, err) = newt(&[
            command.as_ref(),
            "--as-of".as_ref(),
            "2020-06-01".as_ref(),
            "--currency".as_ref(),
            "USD".as_ref(),
            "--db".as_ref(),
            db.as_os_str(),
        ]);
        assert!(!ok, "{command}");
        assert!(err.contains("no FX rate"), "{command}: {err}");
    }
}

// ---------------------------------------------------------------------------
// `newt-cli fx` (spec 009). No test uses the internet: `fetch` is pointed at a
// server on this machine, or at a port where nothing listens.

/// The core's saved Valet sample (made-up rates for 2026-12-17 to 2026-12-31).
const VALET_SAMPLE: &str = include_str!("../../newt-core/tests/data/valet-fxusdcad.json");

/// Answers one HTTP request with the sample and returns the base URL.
fn serve_sample_once() -> (String, std::thread::JoinHandle<()>) {
    use std::io::{BufRead, BufReader, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
    let url = format!("http://{}/valet", listener.local_addr().expect("addr"));
    let handle = std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().expect("accept");
        let mut reader = BufReader::new(stream.try_clone().expect("clone"));
        loop {
            let mut line = String::new();
            reader.read_line(&mut line).expect("read");
            if line == "\r\n" || line.is_empty() {
                break;
            }
        }
        write!(
            stream,
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{VALET_SAMPLE}",
            VALET_SAMPLE.len()
        )
        .expect("write");
    });
    (url, handle)
}

fn fx(args: &[&str], db: &std::path::Path) -> (bool, String, String) {
    let mut all: Vec<&std::ffi::OsStr> = vec!["fx".as_ref()];
    all.extend(args.iter().map(|a| std::ffi::OsStr::new(*a)));
    all.push("--db".as_ref());
    all.push(db.as_os_str());
    newt(&all)
}

#[test]
fn fx_fetch_saves_the_previous_business_days_rate() {
    let dir = tempfile::tempdir().expect("temp dir");
    let db = dir.path().join("newt.db");
    let (url, server) = serve_sample_once();
    let (ok, out, err) = fx(&["fetch", "--date", "2026-12-20", "--valet-url", &url], &db);
    // Checked before waiting for the server, which waits forever if newt never connected.
    assert!(ok, "{err}");
    server.join().expect("server");
    assert_eq!(
        out.trim(),
        "USD to CAD for 2026-12-20: 1.3750 (Bank of Canada, 2026-12-18). Saved."
    );
    let (ok, out, _) = fx(&["show", "--date", "2026-12-20"], &db);
    assert!(ok);
    assert_eq!(
        out.trim(),
        "USD to CAD as of 2026-12-20: 1.3750 (Bank of Canada, 2026-12-18)"
    );
}

#[test]
fn fx_fetch_keeps_a_rate_typed_by_hand() {
    let dir = tempfile::tempdir().expect("temp dir");
    let db = dir.path().join("newt.db");
    let (ok, out, err) = fx(&["set", "--date", "2026-12-18", "--rate", "1.38"], &db);
    assert!(ok, "{err}");
    assert_eq!(
        out.trim(),
        "Saved USD to CAD 1.38 for 2026-12-18 (typed by hand)."
    );
    let (url, server) = serve_sample_once();
    let (ok, out, err) = fx(&["fetch", "--date", "2026-12-20", "--valet-url", &url], &db);
    // Checked before waiting for the server, which waits forever if newt never connected.
    assert!(ok, "{err}");
    server.join().expect("server");
    assert_eq!(
        out.trim(),
        "USD to CAD for 2026-12-20: 1.38 (typed by hand, 2026-12-18). Kept: the Bank of Canada's 1.3750 wasn't saved over it."
    );
}

#[test]
fn fx_fetch_offline_says_to_type_the_rate() {
    let dir = tempfile::tempdir().expect("temp dir");
    let db = dir.path().join("newt.db");
    let port = std::net::TcpListener::bind("127.0.0.1:0")
        .expect("bind")
        .local_addr()
        .expect("addr")
        .port();
    let url = format!("http://127.0.0.1:{port}/valet");
    let (ok, _, err) = fx(&["fetch", "--date", "2026-12-20", "--valet-url", &url], &db);
    assert!(!ok);
    assert!(
        err.starts_with("newt-cli: couldn't reach the Bank of Canada"),
        "{err}"
    );
    assert!(
        err.trim_end()
            .ends_with("type the rate instead, with `newt-cli fx set --rate <rate>`"),
        "{err}"
    );
    // Then the rate is typed by hand.
    let (ok, _, err) = fx(&["set", "--date", "2026-12-20", "--rate", "1.375"], &db);
    assert!(ok, "{err}");
    let (_, out, _) = fx(&["show", "--date", "2026-12-21"], &db);
    assert_eq!(
        out.trim(),
        "USD to CAD as of 2026-12-21: 1.375 (typed by hand, 2026-12-20)"
    );
}

#[test]
fn fx_show_and_set_handle_missing_and_bad_rates() {
    let dir = tempfile::tempdir().expect("temp dir");
    let db = dir.path().join("newt.db");
    let (ok, out, _) = fx(&["show", "--date", "2026-12-20"], &db);
    assert!(ok);
    assert!(
        out.starts_with("No USD to CAD rate on or before 2026-12-20."),
        "{out}"
    );
    let (ok, _, err) = fx(&["set", "--date", "2026-12-20", "--rate", "0"], &db);
    assert!(!ok);
    assert!(err.contains("an FX rate must be more than 0"), "{err}");
    let (ok, _, _) = fx(&["set", "--date", "2026-12-20", "--rate", "1.3x"], &db);
    assert!(!ok);
}

#[test]
fn fx_fetch_says_when_a_later_rate_is_in_force() {
    let dir = tempfile::tempdir().expect("temp dir");
    let db = dir.path().join("newt.db");
    let (ok, _, err) = fx(&["set", "--date", "2026-12-20", "--rate", "1.40"], &db);
    assert!(ok, "{err}");
    let (url, server) = serve_sample_once();
    let (ok, out, err) = fx(&["fetch", "--date", "2026-12-20", "--valet-url", &url], &db);
    assert!(ok, "{err}");
    server.join().expect("server");
    assert_eq!(
        out.trim(),
        "USD to CAD for 2026-12-20: 1.3750 (Bank of Canada, 2026-12-18). Saved.\n2026-12-20 uses a later rate: 1.40 (typed by hand, 2026-12-20)."
    );
}

#[test]
fn fx_set_and_show_only_take_usd_to_cad() {
    let dir = tempfile::tempdir().expect("temp dir");
    let db = dir.path().join("newt.db");
    let (ok, _, _) = fx(
        &["set", "--rate", "0.7", "--from", "CAD", "--to", "USD"],
        &db,
    );
    assert!(!ok);
    let (ok, _, _) = fx(&["show", "--from", "CAD"], &db);
    assert!(!ok);
}

#[test]
fn backup_then_restore_brings_back_the_earlier_data() {
    use newt_core::{Currency, Db, Queries};
    let dir = tempfile::tempdir().expect("temp dir");
    let db_path = dir.path().join("newt.db");
    let backup = dir.path().join("b.sqlite");
    let mut db = Db::open(&db_path).unwrap();
    let cash = db.account_types().unwrap()[0].id;
    db.write(|w| {
        w.create_account(&newt_core::model::Account::new(
            "Before",
            cash,
            Currency::CAD,
        ))
    })
    .unwrap();
    drop(db);

    let (ok, out, err) = newt(&[
        "backup".as_ref(),
        backup.as_os_str(),
        "--db".as_ref(),
        db_path.as_os_str(),
    ]);
    assert!(ok, "{err}");
    assert!(out.contains("Backed up to"), "{out}");

    let mut db = Db::open(&db_path).unwrap();
    db.write(|w| {
        w.create_account(&newt_core::model::Account::new(
            "Added after",
            cash,
            Currency::CAD,
        ))
    })
    .unwrap();
    drop(db);

    let (ok, out, err) = newt(&[
        "restore".as_ref(),
        backup.as_os_str(),
        "--yes".as_ref(),
        "--db".as_ref(),
        db_path.as_os_str(),
    ]);
    assert!(ok, "{err}");
    assert!(out.contains("1 accounts"), "{out}");
    assert!(
        out.contains("Restored. A copy of the previous data is in"),
        "{out}"
    );
    let names: Vec<String> = Db::open(&db_path)
        .unwrap()
        .accounts()
        .unwrap()
        .into_iter()
        .map(|a| a.name)
        .collect();
    assert_eq!(names, ["Before"]);
    assert_eq!(
        std::fs::read_dir(dir.path().join("backups"))
            .unwrap()
            .count(),
        1
    );
}

#[test]
fn restoring_a_text_file_fails_with_its_message() {
    let dir = tempfile::tempdir().expect("temp dir");
    let text = dir.path().join("notes.txt");
    std::fs::write(&text, "hello").unwrap();
    let db = dir.path().join("newt.db");
    let (ok, _, err) = newt(&[
        "restore".as_ref(),
        text.as_os_str(),
        "--yes".as_ref(),
        "--db".as_ref(),
        db.as_os_str(),
    ]);
    assert!(!ok);
    assert!(err.contains("This file isn't a NeWT backup"), "{err}");
}

#[test]
fn export_json_and_csv_write_their_files_and_daily_backup_runs_once() {
    let dir = tempfile::tempdir().expect("temp dir");
    let db = dir.path().join("newt.db");
    let json = dir.path().join("out.json");
    let (ok, _, err) = newt(&[
        "export".as_ref(),
        "json".as_ref(),
        json.as_os_str(),
        "--db".as_ref(),
        db.as_os_str(),
    ]);
    assert!(ok, "{err}");
    assert!(
        std::fs::read_to_string(&json)
            .unwrap()
            .contains("\"format\": \"newt-export\"")
    );

    let (ok, out, err) = newt(&[
        "export".as_ref(),
        "csv".as_ref(),
        dir.path().as_os_str(),
        "--db".as_ref(),
        db.as_os_str(),
    ]);
    assert!(ok, "{err}");
    let folder = std::path::PathBuf::from(out.trim().strip_prefix("Wrote ").unwrap());
    assert!(folder.join("balances.csv").exists());

    for expected in ["Wrote", "already in the backup folder"] {
        let (ok, out, err) = newt(&[
            "backup".as_ref(),
            "--daily".as_ref(),
            "--db".as_ref(),
            db.as_os_str(),
        ]);
        assert!(ok, "{err}");
        assert!(out.contains(expected), "{out}");
    }
    assert_eq!(
        std::fs::read_dir(dir.path().join("backups"))
            .unwrap()
            .count(),
        1
    );
}

/// Something else in the app's process, such as a file dialog reading a file to
/// show its type, can open and close the database. On macOS and Linux that
/// drops every lock the process holds on the file, so another program thinks
/// nothing has it open. What the app saves afterwards must still reach the file,
/// even before (or without) a clean close.
#[test]
fn nothing_is_lost_when_the_apps_locks_are_dropped_and_the_cli_runs() {
    let dir = tempfile::tempdir().expect("temp dir");
    let path = dir.path().join("Mine.db");
    let mut db = newt_core::files::create_new(&path).expect("new database");
    let classes = || {
        let (ok, out, err) = newt(&["asset-classes".as_ref(), "--db".as_ref(), path.as_os_str()]);
        assert!(ok, "{err}");
        out
    };

    // Every file a dialog lists: the database and whatever sits beside it.
    for entry in std::fs::read_dir(dir.path()).expect("list") {
        drop(std::fs::File::open(entry.expect("entry").path()).expect("open beside SQLite"));
    }
    classes();

    db.write(|w| {
        w.create_asset_class(&newt_core::model::AssetClass::new(
            "Saved afterwards",
            None,
            99,
        ))
    })
    .expect("save");
    // The database is still open here, as in an app that has not quit.
    let seen = classes();
    assert!(seen.contains("Saved afterwards"), "{seen}");
}

#[test]
fn simulating_the_sample_plan_gives_chances_and_can_keep_one() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("newt.db");
    let mut db = newt_core::Db::open(&path).unwrap();
    newt_core::sample::fill(&mut db, newt_core::screens::today()).unwrap();
    drop(db);
    let (ok, out, err) = newt(&[
        "simulate".as_ref(),
        "--year".as_ref(),
        "2008".as_ref(),
        "--save-result".as_ref(),
        "--db".as_ref(),
        path.as_os_str(),
    ]);
    assert!(ok, "{err}");
    for part in [
        "Retire at 52:",
        "Random markets: the money lasts in",
        "Past markets:",
        "picked: 2008",
        "Chance by retirement age",
        "Result saved.",
    ] {
        assert!(out.contains(part), "no \"{part}\" in:\n{out}");
    }
    let db = newt_core::Db::open(&path).unwrap();
    let saved = newt_core::retirement_plans::saved_runs(&db).unwrap();
    assert_eq!(saved.len(), 1);
}

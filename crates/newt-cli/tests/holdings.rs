//! The phase 2 commands (spec 018): asset-classes, securities, holdings,
//! allocation, targets and merge-accounts. All data is made up.

use assert_cmd::Command;
use newt_core::model::*;
use newt_core::{Currency, Db, Decimal, Money, Queries};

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

fn run(db: &std::path::Path, args: &[&str]) -> (bool, String, String) {
    let mut all: Vec<&std::ffi::OsStr> = args.iter().map(|a| a.as_ref()).collect();
    all.push("--db".as_ref());
    all.push(db.as_os_str());
    newt(&all)
}

fn d(text: &str) -> chrono::NaiveDate {
    text.parse().expect("date")
}

fn n(v: i64) -> Decimal {
    Decimal::from(v)
}

fn type_id(db: &Db, name: &str) -> newt_core::ids::AccountTypeId {
    db.account_types()
        .unwrap()
        .into_iter()
        .find(|t| t.name == name)
        .unwrap()
        .id
}

fn class(db: &impl Queries, name: &str) -> AssetClass {
    db.asset_classes()
        .unwrap()
        .into_iter()
        .find(|c| c.name == name)
        .unwrap()
}

/// Net worth 1,000,000 CAD on 2027-03-31 with a target set, as in spec 017.
fn million(path: &std::path::Path) {
    let mut db = Db::open(path).unwrap();
    let broker = Account::new("Brokerage TFSA", type_id(&db, "Investment"), Currency::CAD);
    let house = Account::new("12 Main St.", type_id(&db, "Property"), Currency::CAD);
    let bank = Account::new("Chequing", type_id(&db, "Cash"), Currency::CAD);
    let mut securities = Vec::new();
    for (symbol, class_name) in [
        ("EXA", "US equity"),
        ("EXC", "Canadian equity"),
        ("EXI", "International equity"),
    ] {
        let c = class(&db, class_name);
        securities.push(Security::new(
            SecurityKind::Invested,
            Some(symbol),
            format!("Example {symbol}"),
            Currency::CAD,
            c.id,
        ));
    }
    db.write(|w| {
        for a in [&broker, &house, &bank] {
            w.create_account(a)?;
        }
        for s in &securities {
            w.create_security(s)?;
        }
        let mut e = Entry::new(&broker, d("2027-03-31"), Vec::new());
        let mut us = Holding::new(securities[0].id, n(420000));
        us.quantity = Some(n(125));
        e.holdings = vec![
            us,
            Holding::new(securities[1].id, n(175000)),
            Holding::new(securities[2].id, n(105000)),
        ];
        w.save_entry(&e)?;
        for (a, kind, v) in [
            (&house, PartKind::Other, 200000),
            (&bank, PartKind::Cash, 100000),
        ] {
            w.save_entry(&Entry::new(
                a,
                d("2027-03-31"),
                vec![EntryPart::new(kind, Money::new(n(v), Currency::CAD))],
            ))?;
        }
        let line = |name: &str, share: &str| {
            TargetLine::new(
                class(w, name).id,
                Share::new(share.parse().unwrap()).unwrap(),
            )
        };
        w.save_target_set(&TargetSet::new(
            d("2027-01-01"),
            vec![
                line("Equities", "0.75"),
                line("Real estate", "0.15"),
                line("Cash", "0.10"),
                line("US equity", "0.65"),
                line("Canadian equity", "0.25"),
                line("International equity", "0.10"),
            ],
        ))?;
        Ok(())
    })
    .unwrap();
}

#[test]
fn the_new_commands_work_on_an_empty_database() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("newt.db");
    let (ok, out, err) = run(&db, &["asset-classes"]);
    assert!(ok, "{err}");
    assert!(
        out.starts_with("Equities\n  Canadian equity\n  US equity\n"),
        "{out}"
    );
    assert!(out.contains("\nCash\n"), "{out}");
    let (ok, out, err) = run(&db, &["securities"]);
    assert!(ok, "{err}");
    assert!(out.contains("Symbol"), "{out}");
    let (ok, out, _) = run(&db, &["targets"]);
    assert!(ok);
    assert!(out.contains("No targets are set."), "{out}");
    let (ok, out, err) = run(&db, &["allocation", "--as-of", "2027-03-31", "--targets"]);
    assert!(ok, "{err}");
    assert!(
        out.contains("No targets are in force on 2027-03-31."),
        "{out}"
    );
    assert!(out.contains("Net worth"), "{out}");
    let (ok, _, err) = run(&db, &["holdings", "--account", "Nope"]);
    assert!(!ok);
    assert!(err.contains("no account is named"), "{err}");
}

#[test]
fn securities_holdings_allocation_and_targets_print_what_is_stored() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("newt.db");
    million(&db);

    let (ok, out, err) = run(&db, &["securities"]);
    assert!(ok, "{err}");
    assert!(out.contains("EXA"), "{out}");
    assert!(out.contains("US equity"), "{out}");

    let (ok, out, err) = run(
        &db,
        &[
            "holdings",
            "--account",
            "Brokerage TFSA",
            "--as-of",
            "2027-03-31",
        ],
    );
    assert!(ok, "{err}");
    assert!(out.contains("2027-03-31  Brokerage TFSA"), "{out}");
    assert!(out.contains("420,000.00"), "{out}");
    assert!(out.contains("125 units"), "{out}");
    assert!(out.contains("Parts: invested 700,000.00 CAD"), "{out}");

    // No holdings: the parts are shown.
    let (ok, out, _) = run(
        &db,
        &["holdings", "--account", "Chequing", "--as-of", "2027-03-31"],
    );
    assert!(ok);
    assert!(out.contains("No holdings recorded."), "{out}");

    let (ok, out, err) = run(&db, &["allocation", "--as-of", "2027-03-31"]);
    assert!(ok, "{err}");
    assert!(out.contains("1,000,000.00"), "{out}");
    assert!(out.contains("700,000.00"), "{out}");
    assert!(
        !out.contains("+50,000.00"),
        "no targets without --targets: {out}"
    );

    let (ok, out, err) = run(&db, &["allocation", "--as-of", "2027-03-31", "--targets"]);
    assert!(ok, "{err}");
    assert!(out.contains("+50,000.00"), "{out}");
    assert!(out.contains("-50,000.00"), "{out}");
    assert!(out.contains("+35,000.00"), "{out}");
    assert!(out.contains("-35,000.00"), "{out}");

    let (ok, out, _) = run(&db, &["targets"]);
    assert!(ok);
    assert!(out.contains("2027-01-01"), "{out}");
    assert!(out.contains("Equities 75%"), "{out}");
    assert!(out.contains("US equity 65%"), "{out}");
}

fn crypto(path: &std::path::Path) {
    let mut db = Db::open(path).unwrap();
    let usd = |v: i64| Money::new(n(v), Currency::USD);
    let main = Account::new("Crypto", type_id(&db, "Investment"), Currency::USD);
    let cash = Account::new("Crypto cash", type_id(&db, "Cash"), Currency::USD);
    db.write(|w| {
        w.create_account(&main)?;
        w.create_account(&cash)?;
        for (a, date, kind, v) in [
            (&main, "2025-01-01", PartKind::Invested, 10000),
            (&main, "2025-07-01", PartKind::Invested, 12000),
            (&cash, "2025-01-01", PartKind::Cash, 500),
            (&cash, "2025-04-01", PartKind::Cash, 800),
        ] {
            w.save_entry(&Entry::new(a, d(date), vec![EntryPart::new(kind, usd(v))]))?;
        }
        Ok(())
    })
    .unwrap();
}

#[test]
fn merge_accounts_dry_run_writes_nothing_and_a_real_run_writes_a_backup_first() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("data").join("newt.db");
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    crypto(&path);
    let before = Db::open(&path).unwrap().changes().unwrap().len();

    let args = [
        "merge-accounts",
        "--from",
        "Crypto cash",
        "--into",
        "Crypto",
    ];
    let mut dry: Vec<&str> = args.to_vec();
    dry.push("--dry-run");
    let (ok, out, err) = run(&path, &dry);
    assert!(ok, "{err}");
    assert!(out.contains("Dry run."), "{out}");
    assert!(out.contains("2025-04-01"), "{out}");
    assert!(out.contains("Nothing was saved."), "{out}");
    let db = Db::open(&path).unwrap();
    assert_eq!(db.changes().unwrap().len(), before);
    assert_eq!(db.accounts().unwrap().len(), 2);
    assert!(!path.parent().unwrap().join("backups").exists());
    drop(db);

    let (ok, out, err) = run(&path, &args);
    assert!(ok, "{err}");
    assert!(out.contains("Safety backup:"), "{out}");
    assert!(out.contains("unchanged on every date"), "{out}");
    let backups: Vec<_> = std::fs::read_dir(path.parent().unwrap().join("backups"))
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    assert_eq!(backups.len(), 1, "{backups:?}");
    assert!(backups[0].starts_with("newt-before-merge-"), "{backups:?}");
    let db = Db::open(&path).unwrap();
    assert_eq!(db.accounts().unwrap().len(), 1);
    assert!(db.setting("accounts_merged").unwrap().is_some());

    // Asking again names the missing account.
    let (ok, _, err) = run(&path, &args);
    assert!(!ok);
    assert!(err.contains("no account is named \"Crypto cash\""), "{err}");
}

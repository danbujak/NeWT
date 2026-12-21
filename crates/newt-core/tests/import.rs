//! Spec 006: the spreadsheet import, on a made-up workbook built by the test.

mod support;

use chrono::NaiveDate;
use newt_core::import::{
    ImportMap, RowType, compare_with_history, import_workbook, propose_map, read_workbook,
};
use newt_core::model::*;
use newt_core::{Currency, Db, Error, Ledger, Money, Queries};
use rust_decimal::{Decimal, dec};
use support::example_workbook::{EXPECTED, write_example_workbook};

fn d(text: &str) -> NaiveDate {
    text.parse().unwrap()
}

fn example() -> (tempfile::TempDir, newt_core::import::Workbook) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("example.xlsx");
    write_example_workbook(&path);
    let book = read_workbook(&path).unwrap();
    (dir, book)
}

fn imported() -> (Db, newt_core::import::Workbook) {
    let (_dir, book) = example();
    let map = propose_map(&book);
    let mut db = Db::open_in_memory().unwrap();
    db.write(|w| import_workbook(w, &book, &map)).unwrap();
    (db, book)
}

fn account(db: &Db, name: &str) -> Account {
    db.accounts()
        .unwrap()
        .into_iter()
        .find(|a| a.name == name)
        .unwrap_or_else(|| panic!("no account {name}"))
}

#[test]
fn reads_snapshots_in_both_layouts_and_the_history_tab() {
    let (_dir, book) = example();
    let dates: Vec<NaiveDate> = book.snapshots.iter().map(|s| s.date).collect();
    assert_eq!(
        dates,
        EXPECTED.iter().map(|(day, _)| d(day)).collect::<Vec<_>>()
    );
    let rates: Vec<Option<Decimal>> = book.snapshots.iter().map(|s| s.usd_cad).collect();
    assert_eq!(
        rates,
        vec![None, Some(dec!(1.25)), Some(dec!(1.3)), Some(dec!(1.35))]
    );

    let old = &book.snapshots[0];
    assert_eq!(old.sheet, "Archive");
    assert_eq!(old.rows.len(), 6);
    let property = &old.rows[0];
    assert_eq!(
        (
            property.name.as_str(),
            property.row_type,
            property.amount,
            property.balance,
            property.ownership,
            property.currency
        ),
        (
            "12 Main",
            RowType::Asset,
            dec!(300000),
            dec!(-200000),
            dec!(0.5),
            Currency::CAD
        )
    );
    let newer = &book.snapshots[1];
    let car = newer.rows.iter().find(|r| r.name == "Example Car").unwrap();
    assert_eq!(car.currency, Currency::USD);
    assert_eq!(car.institution, None, "N/A means no institution");

    assert_eq!(book.history.len(), 4);
    assert_eq!(book.history[1].net_worth, dec!(192750));
    assert_eq!(
        book.history[1].notes.as_deref(),
        Some("Started counting the car")
    );
    assert!(
        book.warnings
            .iter()
            .any(|w| w.contains("A note with no type")),
        "{:?}",
        book.warnings
    );
}

#[test]
fn the_proposed_map_merges_renamed_accounts_and_fills_in_details() {
    let (_dir, book) = example();
    let map = propose_map(&book);
    let names: Vec<&str> = map.accounts.iter().map(|a| a.name.as_str()).collect();
    assert_eq!(map.accounts.len(), 7, "{names:?}");

    let main = map
        .accounts
        .iter()
        .find(|a| a.name == "12 Main St.")
        .unwrap();
    assert_eq!(main.rows, vec!["12 Main", "12 Main St."]);
    assert_eq!(main.type_name, "Property");
    assert_eq!(main.loan_name.as_deref(), Some("12 Main St. mortgage"));
    assert_eq!(main.loan_type.as_deref(), Some("Mortgage"));

    let chequing = map
        .accounts
        .iter()
        .find(|a| a.rows == ["Example Chequing (1234)"])
        .unwrap();
    assert_eq!(chequing.name, "Example Chequing");
    assert_eq!(chequing.number_hint.as_deref(), Some("1234"));
    assert_eq!(chequing.type_name, "Cash");

    let broker = map
        .accounts
        .iter()
        .find(|a| a.name == "Example US Brokerage")
        .unwrap();
    assert_eq!(
        (broker.type_name.as_str(), broker.currency.as_str()),
        ("Investment", "USD")
    );
    assert_eq!(broker.tax_treatment.as_deref(), Some("Unregistered"));
    assert_eq!(broker.institution.as_deref(), Some("Example Broker"));

    let card = map
        .accounts
        .iter()
        .find(|a| a.name == "Example Visa")
        .unwrap();
    assert_eq!(card.type_name, "Credit card");
    let car = map
        .accounts
        .iter()
        .find(|a| a.name == "Example Car")
        .unwrap();
    assert_eq!(
        (car.type_name.as_str(), car.currency.as_str()),
        ("Vehicle", "USD")
    );

    // The map survives being written out and read back.
    let text = map.to_toml().unwrap();
    assert_eq!(ImportMap::parse(&text).unwrap(), map);
}

#[test]
fn every_imported_total_matches_the_history_tab() {
    let (db, book) = imported();
    let ledger = Ledger::load(&db).unwrap();
    for (day, total) in EXPECTED {
        assert_eq!(
            ledger
                .net_worth(d(day), Currency::CAD)
                .unwrap()
                .net_worth
                .amount,
            Decimal::from(*total),
            "{day}"
        );
    }
    let rows = compare_with_history(&ledger, &book.history).unwrap();
    assert_eq!(rows.len(), 4);
    assert!(rows.iter().all(|r| r.matches()), "{rows:?}");
    // The History tab rounds 2021-12-31 to 2022-01-01.
    assert_eq!(rows[1].history_date, d("2022-01-01"));
    assert_eq!(rows[1].checkin_date, Some(d("2021-12-31")));
}

#[test]
fn rows_become_accounts_entries_and_parts_as_spec_001_maps_them() {
    let (db, _book) = imported();

    // Property: value is book plus appreciation, book value kept, in a group
    // with its mortgage.
    let house = account(&db, "12 Main St.");
    let entry = db.entry_on(house.id, d("2021-12-31")).unwrap().unwrap();
    assert_eq!(entry.parts.len(), 1);
    assert_eq!(entry.parts[0].value.amount, dec!(450000));
    assert_eq!(entry.book_value, Some(dec!(300000)));
    assert_eq!(entry.ownership.value(), dec!(0.5));
    let mortgage = account(&db, "12 Main St. mortgage");
    let owed = db.entry_on(mortgage.id, d("2021-12-31")).unwrap().unwrap();
    assert_eq!(owed.parts[0].value.amount, dec!(190000));
    assert_eq!(owed.ownership.value(), dec!(0.5));
    assert!(house.group_id.is_some());
    assert_eq!(house.group_id, mortgage.group_id);
    assert_eq!(
        db.group(house.group_id.unwrap()).unwrap().name,
        "12 Main St."
    );

    // Cash and invested rows of one account are one entry; a missing cash
    // row later removes the cash part.
    let tfsa = account(&db, "TFSA");
    let e = db.entry_on(tfsa.id, d("2021-12-31")).unwrap().unwrap();
    let kinds: Vec<PartKind> = e.parts.iter().map(|p| p.kind).collect();
    assert_eq!(kinds, vec![PartKind::Cash, PartKind::Invested]);
    let later = db.entry_on(tfsa.id, d("2022-06-01")).unwrap().unwrap();
    assert_eq!(later.parts.len(), 1);
    assert_eq!(
        tfsa.tax_treatment_id
            .map(|t| db.tax_treatment(t).unwrap().name),
        Some("TFSA".to_string())
    );

    // Cash in two currencies is two parts of one entry.
    let broker = account(&db, "Example US Brokerage");
    assert_eq!(broker.currency, Currency::USD);
    let e = db.entry_on(broker.id, d("2021-12-31")).unwrap().unwrap();
    assert_eq!(e.parts.len(), 3);

    // A credit card: limit on the account, what's owed as a positive amount,
    // a credit balance as a negative one.
    let card = account(&db, "Example Visa");
    assert_eq!(card.credit_limit, Some(dec!(12000)));
    let owed = db.entry_on(card.id, d("2021-12-31")).unwrap().unwrap();
    assert_eq!(owed.parts[0].value.amount, dec!(2000));
    let credit = db.entry_on(card.id, d("2022-06-01")).unwrap().unwrap();
    assert_eq!(credit.parts[0].value.amount, dec!(-500));

    // A USD vehicle keeps its book value in USD.
    let car = account(&db, "Example Car");
    let e = db.entry_on(car.id, d("2021-12-31")).unwrap().unwrap();
    assert_eq!(e.book_value, Some(dec!(20000)));
    assert_eq!(e.parts[0].value.currency, Currency::USD);

    // An account missing from a snapshot gets a zero entry there, and one
    // missing from every later snapshot is closed.
    let savings = account(&db, "Old Savings");
    let gap = db.entry_on(savings.id, d("2021-12-31")).unwrap().unwrap();
    assert!(gap.parts.iter().all(|p| p.value.amount.is_zero()));
    assert_eq!(savings.closed_on, Some(d("2022-12-01")));

    // One check-in and one rate per snapshot, and the History note.
    assert_eq!(db.checkins().unwrap().len(), 4);
    assert_eq!(db.fx_rates().unwrap().len(), 3);
    assert!(
        db.fx_rates()
            .unwrap()
            .iter()
            .all(|r| r.source == FxSource::Import)
    );
    let notes = db.annotations().unwrap();
    assert_eq!(notes.len(), 1);
    assert_eq!(notes[0].text, "Started counting the car");
    // Dated as the matching snapshot, not the History tab's rounded date.
    assert_eq!(notes[0].date, d("2021-12-31"));
    assert!(db.entries().unwrap().iter().all(|e| e.checkin_id.is_some()));
}

#[test]
fn importing_twice_changes_nothing() {
    let (_dir, book) = example();
    let map = propose_map(&book);
    let mut db = Db::open_in_memory().unwrap();
    let first = db.write(|w| import_workbook(w, &book, &map)).unwrap();
    assert!(first.changes_written > 0);
    let counts = |db: &Db| {
        (
            db.accounts().unwrap().len(),
            db.entries().unwrap().len(),
            db.checkins().unwrap().len(),
            db.fx_rates().unwrap().len(),
            db.annotations().unwrap().len(),
            db.groups().unwrap().len(),
            db.changes().unwrap().len(),
        )
    };
    let before = counts(&db);
    let second = db.write(|w| import_workbook(w, &book, &map)).unwrap();
    assert_eq!(second.changes_written, 0);
    assert_eq!(second.accounts_created, 0);
    assert_eq!(counts(&db), before);
}

#[test]
fn names_missing_from_the_map_are_listed_and_nothing_is_saved() {
    let (_dir, book) = example();
    let mut map = propose_map(&book);
    map.accounts.retain(|a| a.name != "Example Car");
    let mut db = Db::open_in_memory().unwrap();
    let before = db.changes().unwrap().len();
    match db.write(|w| import_workbook(w, &book, &map)) {
        Err(Error::Import(message)) => assert!(message.contains("\"Example Car\""), "{message}"),
        other => panic!("expected an import error, got {other:?}"),
    }
    assert_eq!(db.changes().unwrap().len(), before);
}

#[test]
fn a_loan_with_no_loan_account_in_the_map_is_an_error() {
    let (_dir, book) = example();
    let mut map = propose_map(&book);
    for a in &mut map.accounts {
        a.loan_name = None;
        a.loan_type = None;
    }
    let mut db = Db::open_in_memory().unwrap();
    match db.write(|w| import_workbook(w, &book, &map)) {
        Err(Error::Import(message)) => assert!(message.contains("loan"), "{message}"),
        other => panic!("expected an import error, got {other:?}"),
    }
}

#[test]
fn the_map_is_checked_before_anything_is_imported() {
    let (_dir, book) = example();
    let good = propose_map(&book);

    let mut twice = good.clone();
    let row = twice.accounts[0].rows[0].clone();
    twice.accounts[1].rows.push(row);
    assert!(matches!(twice.check(), Err(Error::Import(_))));

    let mut half_loan = good.clone();
    half_loan.accounts[0].loan_name = Some("Loan".into());
    half_loan.accounts[0].loan_type = None;
    assert!(half_loan.check().is_err());

    let mut bad_currency = good.clone();
    bad_currency.accounts[0].currency = "XYZ".into();
    assert!(bad_currency.check().is_err());

    let mut unknown_type = good;
    unknown_type.accounts[0].type_name = "Boat".into();
    let mut db = Db::open_in_memory().unwrap();
    assert!(matches!(
        db.write(|w| import_workbook(w, &book, &unknown_type)),
        Err(Error::Import(_))
    ));

    assert!(ImportMap::parse("[[account]]\nname = \"x\"\n").is_err());
    assert!(ImportMap::parse("surprise = 1\n").is_err());
}

#[test]
fn edits_to_the_map_are_followed() {
    let (_dir, book) = example();
    let mut map = propose_map(&book);
    let chequing = map
        .accounts
        .iter_mut()
        .find(|a| a.name == "Example Chequing")
        .unwrap();
    chequing.name = "Everyday Chequing".into();
    chequing.institution = Some("Another Example Bank".into());
    let mut db = Db::open_in_memory().unwrap();
    db.write(|w| import_workbook(w, &book, &map)).unwrap();
    let a = account(&db, "Everyday Chequing");
    assert_eq!(a.institution.as_deref(), Some("Another Example Bank"));
    assert_eq!(a.number_hint.as_deref(), Some("1234"));
}

/// A copied row: the first Cash or Investment row of the last snapshot,
/// listed twice.
fn with_copied_row() -> (newt_core::import::Workbook, newt_core::import::SheetRow) {
    let (_dir, mut book) = example();
    let last = book.snapshots.last_mut().unwrap();
    let row = last
        .rows
        .iter()
        .find(|r| matches!(r.row_type, RowType::Cash | RowType::Investment))
        .unwrap()
        .clone();
    last.rows.push(row.clone());
    (book, row)
}

#[test]
fn a_copied_row_is_added_in_with_a_warning_and_a_correction_can_skip_it() {
    let (book, row) = with_copied_row();
    let mut map = propose_map(&book);
    let mut db = Db::open_in_memory().unwrap();
    let report = db.write(|w| import_workbook(w, &book, &map)).unwrap();
    assert!(
        report
            .warnings
            .iter()
            .any(|w| w.contains(&row.name) && w.contains("added together")),
        "{:?}",
        report.warnings
    );
    let ledger = Ledger::load(&db).unwrap();
    let rows = compare_with_history(&ledger, &book.history).unwrap();
    let last = rows.last().unwrap();
    assert!(!last.matches());
    assert!(!map.accepts(last));

    let date = book.snapshots.last().unwrap().date.to_string();
    map = ImportMap::parse(&format!(
        "{}\n[[correction]]\ndate = \"{date}\"\nrow = \"{}\"\ntype = \"{}\"\namount = \"{}\"\nskip = true\n",
        map.to_toml().unwrap(),
        row.name,
        row.row_type.as_str(),
        row.amount
    ))
    .unwrap();
    let mut db = Db::open_in_memory().unwrap();
    let report = db.write(|w| import_workbook(w, &book, &map)).unwrap();
    assert!(
        !report.warnings.iter().any(|w| w.contains("added together")),
        "{:?}",
        report.warnings
    );
    let ledger = Ledger::load(&db).unwrap();
    let rows = compare_with_history(&ledger, &book.history).unwrap();
    assert!(rows.iter().all(|r| r.matches()), "{rows:?}");
}

#[test]
fn an_accepted_difference_must_match_to_the_cent() {
    let (book, _row) = with_copied_row();
    let map = propose_map(&book);
    let mut db = Db::open_in_memory().unwrap();
    db.write(|w| import_workbook(w, &book, &map)).unwrap();
    let ledger = Ledger::load(&db).unwrap();
    let rows = compare_with_history(&ledger, &book.history).unwrap();
    let last = rows.last().unwrap();
    let diff = last.difference().unwrap().round_dp(2);
    let accepting = |difference: Decimal| {
        ImportMap::parse(&format!(
            "{}\n[[accepted]]\ndate = \"{}\"\ndifference = \"{difference}\"\nreason = \"checked\"\n",
            map.to_toml().unwrap(),
            last.history_date
        ))
        .unwrap()
    };
    assert!(accepting(diff).accepts(last));
    assert!(!accepting(diff + dec!(0.01)).accepts(last));
    // A row that already matches isn't affected.
    assert!(rows[0].matches() && !accepting(diff).accepts(&rows[0]));
}

#[test]
fn a_correction_can_replace_an_amount() {
    let (_dir, book) = example();
    let snapshot = book.snapshots.last().unwrap();
    let row = snapshot
        .rows
        .iter()
        .find(|r| {
            r.row_type == RowType::Cash
                && r.currency == Currency::CAD
                && r.ownership == Decimal::ONE
        })
        .expect("a fully owned CAD cash row");
    let map = propose_map(&book);
    let text = format!(
        "{}\n[[correction]]\ndate = \"{}\"\nrow = \"{}\"\ntype = \"Cash\"\namount = \"{}\"\nnew_amount = \"{}\"\nnote = \"typo\"\n",
        map.to_toml().unwrap(),
        snapshot.date,
        row.name,
        row.amount,
        row.amount + dec!(100)
    );
    let map = ImportMap::parse(&text).unwrap();
    let mut db = Db::open_in_memory().unwrap();
    db.write(|w| import_workbook(w, &book, &map)).unwrap();
    let ledger = Ledger::load(&db).unwrap();
    let rows = compare_with_history(&ledger, &book.history).unwrap();
    assert_eq!(rows.last().unwrap().difference(), Some(dec!(100)));
}

#[test]
fn a_correction_that_matches_no_row_is_an_error() {
    let (_dir, book) = example();
    let map = propose_map(&book);
    let date = book.snapshots[1].date;
    for (extra, expect) in [
        (
            format!(
                "date = \"{date}\"\nrow = \"Nobody\"\ntype = \"Cash\"\namount = \"1\"\nskip = true"
            ),
            "no Cash row",
        ),
        (
            "date = \"1999-01-01\"\nrow = \"Nobody\"\ntype = \"Cash\"\namount = \"1\"\nskip = true"
                .to_string(),
            "no snapshot",
        ),
    ] {
        let map = ImportMap::parse(&format!(
            "{}\n[[correction]]\n{extra}\n",
            map.to_toml().unwrap()
        ))
        .unwrap();
        let mut db = Db::open_in_memory().unwrap();
        match db.write(|w| import_workbook(w, &book, &map)) {
            Err(Error::Import(m)) => assert!(m.contains(expect), "{m}"),
            other => panic!("expected an import error, got {other:?}"),
        }
        assert!(db.accounts().unwrap().is_empty());
    }
    // Neither skip nor new_amount, or both: rejected when the map is read.
    for body in ["", "skip = true\nnew_amount = \"2\"\n"] {
        let text = format!(
            "{}\n[[correction]]\ndate = \"{date}\"\nrow = \"X\"\ntype = \"Cash\"\namount = \"1\"\n{body}",
            map.to_toml().unwrap()
        );
        assert!(ImportMap::parse(&text).is_err());
    }
}

fn totals_match(db: &Db, book: &newt_core::import::Workbook) -> bool {
    let ledger = Ledger::load(db).unwrap();
    compare_with_history(&ledger, &book.history)
        .unwrap()
        .iter()
        .all(|r| r.matches())
}

#[test]
fn renaming_an_account_and_importing_again_moves_its_entries() {
    let (_dir, book) = example();
    let mut map = propose_map(&book);
    let mut db = Db::open_in_memory().unwrap();
    db.write(|w| import_workbook(w, &book, &map)).unwrap();
    let old = account(&db, "Example Chequing");

    map.accounts
        .iter_mut()
        .find(|a| a.name == "Example Chequing")
        .unwrap()
        .name = "Everyday Chequing".into();
    let report = db.write(|w| import_workbook(w, &book, &map)).unwrap();
    assert_eq!(report.accounts_removed, 1);
    assert!(report.entries_removed > 0);
    assert!(db.accounts().unwrap().iter().all(|a| a.id != old.id));
    assert!(db.entries_for_account(old.id).unwrap().is_empty());
    account(&db, "Everyday Chequing");
    assert!(totals_match(&db, &book));

    // And once more changes nothing.
    let again = db.write(|w| import_workbook(w, &book, &map)).unwrap();
    assert_eq!(again.changes_written, 0);
}

#[test]
fn skipping_an_accounts_last_row_and_importing_again_closes_it_earlier() {
    let (_dir, book) = example();
    let map = propose_map(&book);
    let mut db = Db::open_in_memory().unwrap();
    db.write(|w| import_workbook(w, &book, &map)).unwrap();

    let last = book.snapshots.last().unwrap();
    let row = last
        .rows
        .iter()
        .find(|r| r.row_type == RowType::Cash)
        .unwrap();
    let text = format!(
        "{}\n[[correction]]\ndate = \"{}\"\nrow = \"{}\"\ntype = \"Cash\"\namount = \"{}\"\nskip = true\n",
        map.to_toml().unwrap(),
        last.date,
        row.name,
        row.amount
    );
    let corrected = ImportMap::parse(&text).unwrap();
    let report = db.write(|w| import_workbook(w, &book, &corrected)).unwrap();
    assert!(report.entries_removed >= 1, "{report:?}");
    let ledger = Ledger::load(&db).unwrap();
    let rows = compare_with_history(&ledger, &book.history).unwrap();
    assert!(!rows.last().unwrap().matches());
    assert!(rows[..rows.len() - 1].iter().all(|r| r.matches()));
}

#[test]
fn an_unmatched_history_row_can_be_accepted() {
    let (_dir, mut book) = example();
    book.history.push(newt_core::import::HistoryLine {
        date: d("2030-01-01"),
        net_worth: dec!(1),
        notes: None,
    });
    let map = propose_map(&book);
    let mut db = Db::open_in_memory().unwrap();
    db.write(|w| import_workbook(w, &book, &map)).unwrap();
    let ledger = Ledger::load(&db).unwrap();
    let rows = compare_with_history(&ledger, &book.history).unwrap();
    let unmatched = rows.last().unwrap();
    assert_eq!(unmatched.checkin_date, None);
    assert!(!map.accepts(unmatched));
    let text = format!(
        "{}\n[[accepted]]\ndate = \"2030-01-01\"\nreason = \"no snapshot\"\n",
        map.to_toml().unwrap()
    );
    let accepting = ImportMap::parse(&text).unwrap();
    assert!(accepting.accepts(unmatched));
    // It doesn't accept a matched row on that date with some difference.
    assert!(!accepting.accepts(&rows[0]));
}

#[test]
fn an_asset_row_listed_twice_is_reported() {
    let (_dir, mut book) = example();
    let snapshot = book
        .snapshots
        .iter_mut()
        .find(|s| s.rows.iter().any(|r| r.row_type == RowType::Asset))
        .unwrap();
    let asset = snapshot
        .rows
        .iter()
        .find(|r| r.row_type == RowType::Asset)
        .unwrap()
        .clone();
    snapshot.rows.push(asset.clone());
    let map = propose_map(&book);
    let mut db = Db::open_in_memory().unwrap();
    let report = db.write(|w| import_workbook(w, &book, &map)).unwrap();
    let dupes: Vec<&String> = report
        .warnings
        .iter()
        .filter(|w| w.contains("more than one Asset row"))
        .collect();
    assert_eq!(dupes.len(), 1, "{:?}", report.warnings);
    // An asset with its appreciation row is not reported.
    assert!(
        !report
            .warnings
            .iter()
            .any(|w| w.contains("Appreciation row"))
    );
}

#[test]
fn notes_in_the_map_are_kept_on_the_account() {
    let (_dir, book) = example();
    let mut map = propose_map(&book);
    let chequing = map
        .accounts
        .iter_mut()
        .find(|a| a.name == "Example Chequing")
        .unwrap();
    chequing.notes = Some("Was Example Savings (9999) until 2021".into());
    chequing.dated_notes.push(newt_core::import::DatedNote {
        date: "2021-06-15".into(),
        text: "Converted from a savings account".into(),
    });
    // The TOML form reads back the same.
    let map = ImportMap::parse(&map.to_toml().unwrap()).unwrap();
    let mut db = Db::open_in_memory().unwrap();
    db.write(|w| import_workbook(w, &book, &map)).unwrap();
    let a = account(&db, "Example Chequing");
    assert_eq!(
        a.notes.as_deref(),
        Some("Was Example Savings (9999) until 2021")
    );
    let notes: Vec<_> = db
        .annotations()
        .unwrap()
        .into_iter()
        .filter(|n| n.account_id == Some(a.id))
        .collect();
    assert_eq!(notes.len(), 1);
    assert_eq!(notes[0].date, d("2021-06-15"));
    assert_eq!(notes[0].text, "Converted from a savings account");

    // Importing again adds nothing.
    let again = db.write(|w| import_workbook(w, &book, &map)).unwrap();
    assert_eq!(again.changes_written, 0);

    // A map without notes leaves the account's notes alone.
    let plain = propose_map(&book);
    db.write(|w| import_workbook(w, &book, &plain)).unwrap();
    assert_eq!(
        account(&db, "Example Chequing").notes.as_deref(),
        Some("Was Example Savings (9999) until 2021")
    );
}

#[test]
fn a_dated_note_needs_a_date_and_text() {
    let (_dir, book) = example();
    let base = propose_map(&book).to_toml().unwrap();
    assert!(ImportMap::parse(&base).is_ok());
    let bad_date = format!(
        "{}\n[[account.note]]\ndate = \"soon\"\ntext = \"x\"\n",
        base.trim_end()
    );
    assert!(ImportMap::parse(&bad_date).is_err());
    let no_text = format!(
        "{}\n[[account.note]]\ndate = \"2020-01-01\"\ntext = \" \"\n",
        base.trim_end()
    );
    assert!(ImportMap::parse(&no_text).is_err());
    let note = "\n[[account.note]]\ndate = \"2020-01-01\"\ntext = \"x\"\n";
    let twice = format!("{}{note}{note}", base.trim_end());
    assert!(ImportMap::parse(&twice).is_err());
}

// Spec 015: account names, institutions and stable identity.

fn mapped<'a>(map: &'a mut ImportMap, name: &str) -> &'a mut newt_core::import::MappedAccount {
    map.accounts
        .iter_mut()
        .find(|a| a.name == name)
        .unwrap_or_else(|| panic!("no mapped account {name}"))
}

fn save_extra_entry(db: &mut Db, account: &Account) {
    let entry = Entry::new(
        account,
        d("2030-01-01"),
        vec![EntryPart::new(
            PartKind::Cash,
            Money::new(dec!(5), Currency::CAD),
        )],
    );
    db.write(|w| w.save_entry(&entry)).unwrap();
}

fn imported_with(map: &ImportMap) -> (Db, newt_core::import::Workbook) {
    let (_dir, book) = example();
    let mut db = Db::open_in_memory().unwrap();
    db.write(|w| import_workbook(w, &book, map)).unwrap();
    (db, book)
}

#[test]
fn a_previous_name_renames_an_account_and_keeps_its_history() {
    let (_dir, book) = example();
    let mut map = propose_map(&book);
    let mut db = Db::open_in_memory().unwrap();
    db.write(|w| import_workbook(w, &book, &map)).unwrap();
    let old = account(&db, "Example Chequing");
    save_extra_entry(&mut db, &old);
    let entries_before = db.entries_for_account(old.id).unwrap().len();

    let m = mapped(&mut map, "Example Chequing");
    m.name = "Chequing".into();
    m.previous_names = vec!["Example Chequing".into()];
    let before = db.changes().unwrap().len();
    let report = db.write(|w| import_workbook(w, &book, &map)).unwrap();

    let renamed = account(&db, "Chequing");
    assert_eq!(renamed.id, old.id);
    assert_eq!(
        db.entries_for_account(old.id).unwrap().len(),
        entries_before
    );
    assert_eq!(
        (
            report.accounts_created,
            report.accounts_removed,
            report.entries_removed
        ),
        (0, 0, 0)
    );
    let changes = db.changes().unwrap();
    assert_eq!(changes.len() - before, 1, "only the rename is written");
    assert_eq!(report.changes_written, 1);
    assert_eq!(changes.last().unwrap().table_name, "accounts");
    assert!(totals_match(&db, &book));
}

#[test]
fn without_a_previous_name_a_rename_creates_a_new_account() {
    let (_dir, book) = example();
    let mut map = propose_map(&book);
    let mut db = Db::open_in_memory().unwrap();
    db.write(|w| import_workbook(w, &book, &map)).unwrap();
    let old = account(&db, "Example Chequing");
    save_extra_entry(&mut db, &old);

    mapped(&mut map, "Example Chequing").name = "Chequing".into();
    let report = db.write(|w| import_workbook(w, &book, &map)).unwrap();
    assert_eq!(report.accounts_created, 1);
    let new = account(&db, "Chequing");
    assert_ne!(new.id, old.id);
    // The entry saved in the app stays on the old account.
    assert_eq!(db.entries_for_account(old.id).unwrap().len(), 1);
}

#[test]
fn two_accounts_with_one_name_at_two_institutions_import_and_stay_put() {
    let (_dir, book) = example();
    let mut map = propose_map(&book);
    for (name, institution) in [
        ("Example Chequing", "Example Bank"),
        ("Example US Brokerage", "Other Bank"),
    ] {
        let m = mapped(&mut map, name);
        m.name = "TFSA".into();
        m.institution = Some(institution.into());
        m.number_hint = None;
    }
    map.check().unwrap();
    let mut db = Db::open_in_memory().unwrap();
    db.write(|w| import_workbook(w, &book, &map)).unwrap();
    let tfsas = db
        .accounts()
        .unwrap()
        .into_iter()
        .filter(|a| a.name == "TFSA" && a.institution.as_deref() != Some("Example Broker"))
        .count();
    assert_eq!(tfsas, 2);
    let again = db.write(|w| import_workbook(w, &book, &map)).unwrap();
    assert_eq!(again.changes_written, 0);
    assert_eq!(again.accounts_created, 0);
}

#[test]
fn a_previous_name_that_fits_two_accounts_is_an_error_and_nothing_is_saved() {
    let (_dir, book) = example();
    let mut map = propose_map(&book);
    let mut db = Db::open_in_memory().unwrap();
    let cash = db
        .account_types()
        .unwrap()
        .into_iter()
        .find(|t| t.name == "Cash")
        .unwrap();
    let mut a = Account::new("TFSA", cash.id, Currency::CAD);
    a.institution = Some("Bank A".into());
    let mut b = Account::new("TFSA", cash.id, Currency::CAD);
    b.institution = Some("Bank B".into());
    db.write(|w| {
        w.create_account(&a)?;
        w.create_account(&b)
    })
    .unwrap();
    let m = mapped(&mut map, "Example Chequing");
    m.name = "Savings".into();
    m.institution = Some("Bank C".into());
    m.previous_names = vec!["TFSA".into()];
    let before = db.changes().unwrap().len();
    let err = db
        .write(|w| import_workbook(w, &book, &map))
        .unwrap_err()
        .to_string();
    assert!(err.contains("Bank A") && err.contains("Bank B"), "{err}");
    assert_eq!(db.changes().unwrap().len(), before);
}

#[test]
fn a_loan_renamed_through_its_previous_name_keeps_its_id_and_group() {
    let (_dir, book) = example();
    let mut map = propose_map(&book);
    let mut db = Db::open_in_memory().unwrap();
    db.write(|w| import_workbook(w, &book, &map)).unwrap();
    let asset = account(&db, "12 Main St.");
    let loan = account(&db, "12 Main St. mortgage");
    let group = asset.group_id.unwrap();
    assert_eq!(loan.group_id, Some(group));

    let m = mapped(&mut map, "12 Main St.");
    m.name = "Main House".into();
    m.previous_names = vec!["12 Main St.".into()];
    m.loan_name = Some("Main House mortgage".into());
    m.loan_previous_names = vec!["12 Main St. mortgage".into()];
    let report = db.write(|w| import_workbook(w, &book, &map)).unwrap();
    assert_eq!(report.accounts_created, 0);
    assert_eq!(account(&db, "Main House").id, asset.id);
    let loan_now = account(&db, "Main House mortgage");
    assert_eq!(loan_now.id, loan.id);
    assert_eq!(loan_now.group_id, Some(group));
    let groups = db.groups().unwrap();
    assert_eq!(groups.len(), 1);
    assert_eq!(groups[0].name, "Main House");
}

#[test]
fn a_group_the_user_named_keeps_its_name_when_the_asset_is_renamed() {
    let (_dir, book) = example();
    let mut map = propose_map(&book);
    let mut db = Db::open_in_memory().unwrap();
    db.write(|w| import_workbook(w, &book, &map)).unwrap();
    let mut group = db.groups().unwrap().remove(0);
    group.name = "Home".into();
    db.write(|w| w.update_group(&group)).unwrap();

    let m = mapped(&mut map, "12 Main St.");
    m.name = "Main House".into();
    m.previous_names = vec!["12 Main St.".into()];
    db.write(|w| import_workbook(w, &book, &map)).unwrap();
    let groups = db.groups().unwrap();
    assert_eq!(groups.len(), 1);
    assert_eq!(groups[0].name, "Home");
}

#[test]
fn the_map_check_uses_name_institution_and_hint() {
    let (_dir, book) = example();
    let mut map = propose_map(&book);
    // Same key twice.
    for name in ["Example Chequing", "Example US Brokerage"] {
        let m = mapped(&mut map, name);
        m.name = "TFSA".into();
        m.institution = Some("Example Bank".into());
        m.number_hint = None;
    }
    let err = map.check().unwrap_err().to_string();
    assert!(
        err.contains("\"TFSA\"") && err.contains("Example Bank"),
        "{err}"
    );

    // loan_previous_names needs loan_name.
    let mut map = propose_map(&book);
    mapped(&mut map, "Example Chequing").loan_previous_names = vec!["x".into()];
    assert!(map.check().is_err());

    // A freed name can be reused.
    let mut map = propose_map(&book);
    let a = mapped(&mut map, "Example Chequing");
    a.name = "Savings".into();
    a.previous_names = vec!["Old".into()];
    let b = mapped(&mut map, "Example Visa");
    b.name = "Old".into();
    map.check().unwrap();
}

#[test]
fn exact_matches_win_over_name_fallbacks() {
    let (_dir, book) = example();
    let mut map = propose_map(&book);
    for (name, institution, hint) in [
        ("Example Chequing", "Example Bank", Some("1111")),
        ("Example US Brokerage", "Other Bank", None),
    ] {
        let m = mapped(&mut map, name);
        m.name = "TFSA".into();
        m.institution = Some(institution.into());
        m.number_hint = hint.map(String::from);
    }
    let (mut db, _) = imported_with(&map);
    let find = |db: &Db, inst: &str| {
        db.accounts()
            .unwrap()
            .into_iter()
            .find(|a| a.name == "TFSA" && a.institution.as_deref() == Some(inst))
            .unwrap()
    };
    let first = find(&db, "Example Bank");
    let second = find(&db, "Other Bank");

    // The first map account's hint changes; a third one is new.
    mapped_by_hint(&mut map, "1111").number_hint = Some("2222".into());
    let report = db.write(|w| import_workbook(w, &book, &map)).unwrap();
    assert_eq!(report.accounts_created, 0);
    assert_eq!(find(&db, "Example Bank").id, first.id);
    assert_eq!(find(&db, "Other Bank").id, second.id);
    assert_eq!(
        find(&db, "Example Bank").number_hint.as_deref(),
        Some("2222")
    );

    // A new TFSA at a third institution doesn't take either one.
    let m = mapped(&mut map, "Example Visa");
    m.name = "TFSA".into();
    m.institution = Some("Third Bank".into());
    m.number_hint = None;
    let report = db.write(|w| import_workbook(w, &book, &map)).unwrap();
    assert_eq!(report.accounts_created, 1);
    assert_eq!(find(&db, "Example Bank").id, first.id);
    assert_eq!(find(&db, "Other Bank").id, second.id);
}

fn mapped_by_hint<'a>(
    map: &'a mut ImportMap,
    hint: &str,
) -> &'a mut newt_core::import::MappedAccount {
    map.accounts
        .iter_mut()
        .find(|a| a.number_hint.as_deref() == Some(hint))
        .unwrap()
}

#[test]
fn the_import_warns_about_a_name_that_includes_its_institution() {
    let (_dir, book) = example();
    let mut map = propose_map(&book);
    let a = mapped(&mut map, "Example Chequing");
    a.name = "Example Bank TFSA".into();
    a.institution = Some("Example Bank".into());
    let b = mapped(&mut map, "Example Visa");
    b.name = "Embankment".into();
    b.institution = Some("Bank".into());
    let mut db = Db::open_in_memory().unwrap();
    let report = db.write(|w| import_workbook(w, &book, &map)).unwrap();
    let warned: Vec<&String> = report
        .warnings
        .iter()
        .filter(|w| w.contains("includes its institution"))
        .collect();
    assert_eq!(warned.len(), 1, "{warned:?}");
    assert!(warned[0].contains("Example Bank TFSA"));
}

#[test]
fn exact_matches_win_at_the_same_institution_too() {
    let (_dir, book) = example();
    let mut map = propose_map(&book);
    for (name, hint) in [
        ("Example Chequing", "1111"),
        ("Example US Brokerage", "5678"),
    ] {
        let m = mapped(&mut map, name);
        m.name = "TFSA".into();
        m.institution = Some("Example Bank".into());
        m.number_hint = Some(hint.into());
    }
    let (mut db, book) = imported_with(&map);
    let id_of = |db: &Db, hint: &str| {
        db.accounts()
            .unwrap()
            .into_iter()
            .find(|a| a.name == "TFSA" && a.number_hint.as_deref() == Some(hint))
            .unwrap()
            .id
    };
    let (a, b) = (id_of(&db, "1111"), id_of(&db, "5678"));
    // The first map account's hint changes; without exact-first it would
    // take the second one's account.
    mapped_by_hint(&mut map, "1111").number_hint = Some("2222".into());
    let report = db.write(|w| import_workbook(w, &book, &map)).unwrap();
    assert_eq!(report.accounts_created, 0);
    assert_eq!(id_of(&db, "2222"), a);
    assert_eq!(id_of(&db, "5678"), b);
}

#[test]
fn a_new_asset_with_a_shared_name_gets_its_own_group() {
    let (_dir, book) = example();
    let mut map = propose_map(&book);
    let (mut db, _) = imported_with(&map);
    // A second asset with a loan and the same name, listed first.
    let mut twin = map
        .accounts
        .iter()
        .find(|a| a.name == "12 Main St.")
        .unwrap()
        .clone();
    twin.institution = Some("Other Bank".into());
    twin.rows = vec!["Twin row".into()];
    map.accounts.insert(0, twin);
    let mut book = book;
    for s in &mut book.snapshots {
        if let Some(r) = s.rows.iter().find(|r| r.name == "12 Main St.").cloned() {
            let mut r = r;
            r.name = "Twin row".into();
            s.rows.push(r);
        }
    }
    db.write(|w| import_workbook(w, &book, &map)).unwrap();
    assert_eq!(db.groups().unwrap().len(), 2);
}

#[test]
fn the_import_refuses_once_there_are_holdings_or_a_merge() {
    let (mut db, book) = imported();
    let map = propose_map(&book);
    // Re-importing a database without holdings still works.
    db.write(|w| import_workbook(w, &book, &map)).unwrap();
    assert!(!newt_core::import::import_is_blocked(&db).unwrap());
    let n = db.changes().unwrap().len();

    // A merge marks the database.
    db.write(|w| w.set_setting("accounts_merged", "true"))
        .unwrap();
    let n = n + 1;
    let err = db.write(|w| import_workbook(w, &book, &map)).unwrap_err();
    assert!(
        matches!(&err, Error::Import(m) if m.contains("holdings or merged accounts")),
        "{err:?}"
    );
    assert_eq!(db.changes().unwrap().len(), n, "nothing was written");

    // So does any holding row.
    let (mut db, book) = imported();
    let account = db.accounts().unwrap().remove(0);
    let class = db.asset_classes().unwrap().remove(0);
    let security = Security::new(
        SecurityKind::Invested,
        Some("EXA"),
        "Example fund",
        Currency::CAD,
        class.id,
    );
    db.write(|w| w.create_security(&security)).unwrap();
    let mut e = Entry::new(&account, d("2030-01-31"), Vec::new());
    e.holdings = vec![Holding::new(security.id, dec!(10))];
    db.write(|w| w.save_entry(&e)).unwrap();
    assert!(newt_core::import::import_is_blocked(&db).unwrap());
    assert!(db.write(|w| import_workbook(w, &book, &map)).is_err());
}

//! Core integration tests for storage (spec 004): a real SQLite database,
//! created fresh for each test, used the way the app uses it.
//!
//! Every rule from spec 001 ("Rules the core enforces") has a test showing a
//! bad write is rejected and nothing at all is saved, and every kind of write
//! is checked for exactly one `changes` row with the right values.

use chrono::NaiveDate;
use newt_core::ids::*;
use newt_core::model::*;
use newt_core::{Currency, Db, Error, Money, Ownership, Queries, Result};
use rust_decimal::{Decimal, dec};
use serde_json::{Value, json};

fn date(text: &str) -> NaiveDate {
    text.parse().expect("test dates are valid")
}

fn type_named(db: &impl Queries, name: &str) -> AccountTypeId {
    db.account_types()
        .unwrap()
        .into_iter()
        .find(|t| t.name == name)
        .unwrap_or_else(|| panic!("no account type {name}"))
        .id
}

fn treatment_named(db: &impl Queries, name: &str) -> TaxTreatmentId {
    db.tax_treatments()
        .unwrap()
        .into_iter()
        .find(|t| t.name == name)
        .unwrap()
        .id
}

fn cad(amount: Decimal) -> Money {
    Money::new(amount, Currency::CAD)
}

/// A fresh database with one CAD cash account, "Example Bank Chequing".
fn db_with_account() -> (Db, Account) {
    let mut db = Db::open_in_memory().unwrap();
    let account = Account::new(
        "Example Bank Chequing",
        type_named(&db, "Cash"),
        Currency::CAD,
    );
    db.write(|w| w.create_account(&account)).unwrap();
    (db, account)
}

/// Row counts of every table, so a test can show nothing was saved.
fn snapshot(db: &Db) -> Vec<usize> {
    vec![
        db.account_types().unwrap().len(),
        db.tax_treatments().unwrap().len(),
        db.groups().unwrap().len(),
        db.accounts().unwrap().len(),
        db.checkins().unwrap().len(),
        db.entries().unwrap().len(),
        db.entries()
            .unwrap()
            .iter()
            .map(|e| e.parts.len())
            .sum::<usize>(),
        db.fx_rates().unwrap().len(),
        db.annotations().unwrap().len(),
        db.settings().unwrap().len(),
        db.local_settings().unwrap().len(),
        db.changes().unwrap().len(),
    ]
}

/// Runs a write that must fail on `field`, and checks nothing was saved.
fn assert_rejected<T: std::fmt::Debug>(
    db: &mut Db,
    field: &str,
    write: impl FnOnce(&mut newt_core::Writer<'_>) -> Result<T>,
) {
    let before = snapshot(db);
    match db.write(write) {
        Err(Error::Invalid { field: f, .. }) => assert_eq!(f, field, "rejected on the wrong field"),
        other => panic!("expected a validation error on {field}, got {other:?}"),
    }
    assert_eq!(snapshot(db), before, "a rejected write saved something");
}

fn json_of(text: &str) -> Value {
    serde_json::from_str(text).unwrap()
}

// ---------------------------------------------------------------------------
// Opening, migrations and the starting lists.

#[test]
fn a_new_database_has_the_schema_and_starting_lists() {
    let db = Db::open_in_memory().unwrap();
    assert_eq!(db.schema_version().unwrap(), newt_core::db::SCHEMA_VERSION);
    let types: Vec<(String, Category, PartKind)> = db
        .account_types()
        .unwrap()
        .into_iter()
        .map(|t| (t.name, t.category, t.default_part_kind))
        .collect();
    let expected: Vec<(String, Category, PartKind)> = newt_core::STARTING_ACCOUNT_TYPES
        .iter()
        .map(|(n, c, k)| ((*n).to_string(), *c, *k))
        .collect();
    assert_eq!(types, expected);
    let treatments: Vec<(String, TaxClass)> = db
        .tax_treatments()
        .unwrap()
        .into_iter()
        .map(|t| (t.name, t.tax_class))
        .collect();
    assert_eq!(
        treatments,
        vec![
            ("TFSA".to_string(), TaxClass::TaxFree),
            ("RRSP".to_string(), TaxClass::TaxDeferred),
            ("Unregistered".to_string(), TaxClass::Taxable),
            ("401k".to_string(), TaxClass::TaxDeferred),
            ("IRA".to_string(), TaxClass::TaxDeferred),
        ]
    );
    // The starting rows are written through the logged write path too.
    let changes = db.changes().unwrap();
    assert_eq!(changes.len(), 22);
    assert!(changes.iter().all(|c| c.op == ChangeOp::Insert));
    assert!(!db.device_id().is_empty());
}

#[test]
fn reopening_a_file_keeps_its_data_and_device_without_seeding_again() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("newt.db");
    let (device, account_id) = {
        let mut db = Db::open(&path).unwrap();
        let account = Account::new("Example Savings", type_named(&db, "Cash"), Currency::CAD);
        db.write(|w| w.create_account(&account)).unwrap();
        (db.device_id().to_string(), account.id)
    };
    let db = Db::open(&path).unwrap();
    assert_eq!(db.device_id(), device);
    assert_eq!(db.account(account_id).unwrap().name, "Example Savings");
    assert_eq!(db.account_types().unwrap().len(), 9);
    assert_eq!(db.changes().unwrap().len(), 23);
}

#[test]
fn a_database_from_a_newer_version_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("newt.db");
    drop(Db::open(&path).unwrap());
    let conn = rusqlite::Connection::open(&path).unwrap();
    conn.execute(
        "INSERT INTO schema_migrations (version, applied_at) VALUES (999, '2026-01-01T00:00:00.000Z')",
        [],
    )
    .unwrap();
    drop(conn);
    assert!(matches!(
        Db::open(&path),
        Err(Error::SchemaTooNew { found: 999, .. })
    ));
}

// ---------------------------------------------------------------------------
// Rule 1: at least one part, no two with the same kind and currency.

#[test]
fn rule_1_an_entry_needs_at_least_one_part() {
    let (mut db, account) = db_with_account();
    let entry = Entry::new(&account, date("2026-10-01"), vec![]);
    assert_rejected(&mut db, "balances", |w| w.save_entry(&entry));
}

#[test]
fn rule_1_no_two_parts_share_kind_and_currency() {
    let (mut db, account) = db_with_account();
    let entry = Entry::new(
        &account,
        date("2026-10-01"),
        vec![
            EntryPart::new(PartKind::Cash, cad(dec!(100))),
            EntryPart::new(PartKind::Cash, cad(dec!(50))),
        ],
    );
    assert_rejected(&mut db, "balances", |w| w.save_entry(&entry));
    // The same kind in two currencies is fine.
    let ok = Entry::new(
        &account,
        date("2026-10-01"),
        vec![
            EntryPart::new(PartKind::Cash, cad(dec!(100))),
            EntryPart::new(PartKind::Cash, Money::new(dec!(50), Currency::USD)),
        ],
    );
    db.write(|w| w.save_entry(&ok)).unwrap();
    assert_eq!(db.entry(ok.id).unwrap().parts.len(), 2);
}

// ---------------------------------------------------------------------------
// Rule 2: the account exists, isn't deleted, and isn't closed on that date.

#[test]
fn rule_2_an_entry_needs_a_live_account() {
    let (mut db, account) = db_with_account();
    let mut stranger = account.clone();
    stranger.id = AccountId::new();
    let entry = Entry::new(
        &stranger,
        date("2026-10-01"),
        vec![EntryPart::new(PartKind::Cash, cad(dec!(1)))],
    );
    assert_rejected(&mut db, "account_id", |w| w.save_entry(&entry));

    db.write(|w| w.delete_account(account.id)).unwrap();
    let entry = Entry::new(
        &account,
        date("2026-10-01"),
        vec![EntryPart::new(PartKind::Cash, cad(dec!(1)))],
    );
    assert_rejected(&mut db, "account_id", |w| w.save_entry(&entry));
}

#[test]
fn rule_2_no_entry_on_or_after_the_closing_date() {
    let (mut db, mut account) = db_with_account();
    account.closed_on = Some(date("2024-03-01"));
    db.write(|w| w.update_account(&account)).unwrap();
    for day in ["2024-03-01", "2024-06-30"] {
        let entry = Entry::new(
            &account,
            date(day),
            vec![EntryPart::new(PartKind::Cash, cad(dec!(1)))],
        );
        assert_rejected(&mut db, "date", |w| w.save_entry(&entry));
    }
    let before = Entry::new(
        &account,
        date("2024-02-29"),
        vec![EntryPart::new(PartKind::Cash, cad(dec!(1)))],
    );
    db.write(|w| w.save_entry(&before)).unwrap();
}

#[test]
fn closing_an_account_that_has_later_entries_is_rejected() {
    let (mut db, mut account) = db_with_account();
    let entry = Entry::new(
        &account,
        date("2024-06-30"),
        vec![EntryPart::new(PartKind::Cash, cad(dec!(1)))],
    );
    db.write(|w| w.save_entry(&entry)).unwrap();
    account.closed_on = Some(date("2024-03-01"));
    assert_rejected(&mut db, "closed_on", |w| w.update_account(&account));
}

// ---------------------------------------------------------------------------
// Rule 3: one live entry per account per date.

#[test]
fn rule_3_a_second_entry_on_the_same_day_edits_the_first() {
    let (mut db, account) = db_with_account();
    let first = Entry::new(
        &account,
        date("2026-10-01"),
        vec![EntryPart::new(PartKind::Cash, cad(dec!(100)))],
    );
    db.write(|w| w.save_entry(&first)).unwrap();
    let second = Entry::new(
        &account,
        date("2026-10-01"),
        vec![EntryPart::new(PartKind::Cash, cad(dec!(250)))],
    );
    let saved_as = db.write(|w| w.save_entry(&second)).unwrap();
    assert_eq!(saved_as, first.id);
    let entries = db.entries_for_account(account.id).unwrap();
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].parts[0].value.amount, dec!(250));
    // The part kept its ID: it was edited, not replaced.
    assert_eq!(entries[0].parts[0].id, first.parts[0].id);
}

#[test]
fn rule_3_moving_an_entry_onto_a_taken_date_is_rejected() {
    let (mut db, account) = db_with_account();
    let a = Entry::new(
        &account,
        date("2026-07-01"),
        vec![EntryPart::new(PartKind::Cash, cad(dec!(1)))],
    );
    let b = Entry::new(
        &account,
        date("2026-10-01"),
        vec![EntryPart::new(PartKind::Cash, cad(dec!(2)))],
    );
    db.write(|w| {
        w.save_entry(&a)?;
        w.save_entry(&b)
    })
    .unwrap();
    let mut moved = a.clone();
    moved.date = b.date;
    assert_rejected(&mut db, "date", |w| w.save_entry(&moved));
}

#[test]
fn rule_3_a_deleted_entry_frees_its_date() {
    let (mut db, account) = db_with_account();
    let a = Entry::new(
        &account,
        date("2026-07-01"),
        vec![EntryPart::new(PartKind::Cash, cad(dec!(1)))],
    );
    db.write(|w| w.save_entry(&a)).unwrap();
    db.write(|w| w.delete_entry(a.id)).unwrap();
    let b = Entry::new(
        &account,
        date("2026-07-01"),
        vec![EntryPart::new(PartKind::Cash, cad(dec!(2)))],
    );
    assert_eq!(db.write(|w| w.save_entry(&b)).unwrap(), b.id);
    assert!(matches!(db.entry(a.id), Err(Error::NotFound { .. })));
}

// ---------------------------------------------------------------------------
// Rules 4 and 5: ownership and currency can't be invalid.

#[test]
fn rule_4_ownership_outside_zero_to_one_cannot_be_built() {
    assert!(Ownership::new(dec!(0)).is_err());
    assert!(Ownership::new(dec!(1.5)).is_err());
    assert!(Ownership::new(dec!(-1)).is_err());
    // A stored value that breaks the rule (the file edited outside NeWT) is
    // reported as corrupt rather than used.
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("newt.db");
    let account_id = {
        let mut db = Db::open(&path).unwrap();
        let account = Account::new("Example", type_named(&db, "Cash"), Currency::CAD);
        db.write(|w| w.create_account(&account)).unwrap();
        account.id
    };
    rusqlite::Connection::open(&path)
        .unwrap()
        .execute(
            "UPDATE accounts SET default_ownership = '2' WHERE id = ?1",
            [account_id.to_string()],
        )
        .unwrap();
    let db = Db::open(&path).unwrap();
    assert!(matches!(db.account(account_id), Err(Error::Corrupt(_))));
}

#[test]
fn rule_5_currency_codes_must_be_iso_4217() {
    for bad in ["usd", "US", "ABC", "CAD "] {
        assert!(Currency::new(bad).is_err(), "{bad}");
    }
    assert!(Currency::new("JPY").is_ok());
}

// ---------------------------------------------------------------------------
// Rule 6: credit limits on liabilities only.

#[test]
fn rule_6_credit_limit_only_on_liability_accounts() {
    let mut db = Db::open_in_memory().unwrap();
    let mut chequing = Account::new("Example Chequing", type_named(&db, "Cash"), Currency::CAD);
    chequing.credit_limit = Some(dec!(1000));
    assert_rejected(&mut db, "credit_limit", |w| w.create_account(&chequing));

    let mut card = Account::new(
        "Example Bank Visa",
        type_named(&db, "Credit card"),
        Currency::CAD,
    );
    card.credit_limit = Some(dec!(10000.00));
    db.write(|w| w.create_account(&card)).unwrap();
    assert_eq!(
        db.account(card.id).unwrap().credit_limit,
        Some(dec!(10000.00))
    );

    // A type with credit-limited accounts can't become an asset type.
    let mut card_type = db.account_type(card.type_id).unwrap();
    card_type.category = Category::Asset;
    assert_rejected(&mut db, "category", |w| w.update_account_type(&card_type));
}

// ---------------------------------------------------------------------------
// Rule 7: FX rates.

#[test]
fn rule_7_fx_rates_are_positive_between_two_currencies() {
    let mut db = Db::open_in_memory().unwrap();
    let d = date("2026-10-01");
    for rate in [dec!(0), dec!(-1.35)] {
        let r = FxRate::new(d, Currency::USD, Currency::CAD, rate, FxSource::Manual);
        assert_rejected(&mut db, "rate", |w| w.save_fx_rate(&r));
    }
    let same = FxRate::new(d, Currency::CAD, Currency::CAD, dec!(1), FxSource::Manual);
    assert_rejected(&mut db, "to_currency", |w| w.save_fx_rate(&same));
}

#[test]
fn a_second_rate_for_the_same_date_and_pair_edits_the_first() {
    let mut db = Db::open_in_memory().unwrap();
    let d = date("2026-10-01");
    let fetched = FxRate::new(
        d,
        Currency::USD,
        Currency::CAD,
        dec!(1.3500),
        FxSource::BankOfCanada,
    );
    db.write(|w| w.save_fx_rate(&fetched)).unwrap();
    let manual = FxRate::new(
        d,
        Currency::USD,
        Currency::CAD,
        dec!(1.3600),
        FxSource::Manual,
    );
    assert_eq!(db.write(|w| w.save_fx_rate(&manual)).unwrap(), fetched.id);
    let stored = db
        .fx_rate_on(d, Currency::USD, Currency::CAD)
        .unwrap()
        .unwrap();
    assert_eq!(
        (stored.rate, stored.source),
        (dec!(1.3600), FxSource::Manual)
    );
    assert_eq!(db.fx_rates().unwrap().len(), 1);
}

// ---------------------------------------------------------------------------
// Rule 8: negative amounts are allowed.

#[test]
fn rule_8_negative_amounts_are_allowed() {
    let (mut db, account) = db_with_account();
    let overdrawn = Entry::new(
        &account,
        date("2026-10-01"),
        vec![EntryPart::new(PartKind::Cash, cad(dec!(-42.50)))],
    );
    db.write(|w| w.save_entry(&overdrawn)).unwrap();
    assert_eq!(
        db.entry(overdrawn.id).unwrap().parts[0].value.amount,
        dec!(-42.50)
    );
}

// ---------------------------------------------------------------------------
// Rule 9: all or nothing.

#[test]
fn rule_9_a_failure_part_way_through_saves_nothing() {
    let (mut db, account) = db_with_account();
    let before = snapshot(&db);
    let good = Entry::new(
        &account,
        date("2026-07-01"),
        vec![EntryPart::new(PartKind::Cash, cad(dec!(1)))],
    );
    let bad = Entry::new(&account, date("2026-10-01"), vec![]);
    let result = db.write(|w| {
        w.create_checkin(&Checkin::new(date("2026-10-01")))?;
        w.save_entry(&good)?;
        w.save_entry(&bad)
    });
    assert!(result.is_err());
    assert_eq!(snapshot(&db), before);
    // The database still works normally afterwards.
    db.write(|w| w.save_entry(&good)).unwrap();
}

#[test]
fn the_change_log_cannot_be_edited_or_deleted() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("newt.db");
    drop(Db::open(&path).unwrap());
    let conn = rusqlite::Connection::open(&path).unwrap();
    assert!(conn.execute("DELETE FROM changes", []).is_err());
    assert!(
        conn.execute("UPDATE changes SET op = 'insert'", [])
            .is_err()
    );
}

// ---------------------------------------------------------------------------
// The change log: one row per write, with the right values.

#[test]
fn an_insert_logs_every_column_and_no_old_values() {
    let mut db = Db::open_in_memory().unwrap();
    let before = db.changes().unwrap().len();
    let mut account = Account::new(
        "Example Broker TFSA",
        type_named(&db, "Investment"),
        Currency::CAD,
    );
    account.institution = Some("Example Broker".into());
    account.tax_treatment_id = Some(treatment_named(&db, "TFSA"));
    db.write(|w| w.create_account(&account)).unwrap();

    let changes = db.changes().unwrap();
    assert_eq!(changes.len(), before + 1);
    let change = changes.last().unwrap();
    assert_eq!(change.table_name, "accounts");
    assert_eq!(change.row_id, account.id.to_string());
    assert_eq!(change.op, ChangeOp::Insert);
    assert_eq!(change.old_values, None);
    assert_eq!(change.device_id, db.device_id());
    let new = json_of(&change.new_values);
    assert_eq!(new["name"], json!("Example Broker TFSA"));
    assert_eq!(new["institution"], json!("Example Broker"));
    assert_eq!(new["currency"], json!("CAD"));
    assert_eq!(new["default_ownership"], json!("1"));
    assert_eq!(new["credit_limit"], Value::Null);
    assert_eq!(new["sort_order"], json!(0));
    assert_eq!(new.as_object().unwrap().len(), 15);
}

#[test]
fn an_update_logs_only_the_changed_columns() {
    let (mut db, mut account) = db_with_account();
    let before = db.changes().unwrap().len();
    account.name = "Example Bank Everyday".into();
    account.notes = Some("Renamed by the bank".into());
    db.write(|w| w.update_account(&account)).unwrap();
    let changes = db.changes().unwrap();
    assert_eq!(changes.len(), before + 1);
    let change = changes.last().unwrap();
    assert_eq!(change.op, ChangeOp::Update);
    assert_eq!(
        json_of(change.old_values.as_deref().unwrap()),
        json!({"name": "Example Bank Chequing", "notes": null})
    );
    assert_eq!(
        json_of(&change.new_values),
        json!({"name": "Example Bank Everyday", "notes": "Renamed by the bank"})
    );
}

#[test]
fn an_update_that_changes_nothing_writes_nothing() {
    let (mut db, account) = db_with_account();
    let before = db.changes().unwrap().len();
    db.write(|w| w.update_account(&account)).unwrap();
    assert_eq!(db.changes().unwrap().len(), before);
}

#[test]
fn a_delete_is_logged_as_a_soft_delete() {
    let mut db = Db::open_in_memory().unwrap();
    let group = AccountGroup {
        id: AccountGroupId::new(),
        name: "12 Main St.".into(),
        notes: None,
    };
    db.write(|w| w.create_group(&group)).unwrap();
    db.write(|w| w.delete_group(group.id)).unwrap();
    let change = db.changes().unwrap().pop().unwrap();
    assert_eq!(change.op, ChangeOp::Delete);
    assert_eq!(change.row_id, group.id.to_string());
    assert_eq!(
        json_of(change.old_values.as_deref().unwrap()),
        json!({"deleted_at": null})
    );
    assert!(json_of(&change.new_values)["deleted_at"].is_string());
    assert!(db.groups().unwrap().is_empty());
    // Deleting it again finds nothing to delete.
    assert!(matches!(
        db.write(|w| w.delete_group(group.id)),
        Err(Error::NotFound { .. })
    ));
}

#[test]
fn saving_an_entry_logs_the_entry_and_each_part() {
    let mut db = Db::open_in_memory().unwrap();
    let account = Account::new(
        "Example Broker TFSA",
        type_named(&db, "Investment"),
        Currency::CAD,
    );
    db.write(|w| w.create_account(&account)).unwrap();
    let before = db.changes().unwrap().len();
    let entry = Entry::new(
        &account,
        date("2026-10-01"),
        vec![
            EntryPart::new(PartKind::Cash, cad(dec!(2000.00))),
            EntryPart::new(PartKind::Invested, cad(dec!(48000.00))),
        ],
    );
    db.write(|w| w.save_entry(&entry)).unwrap();
    let changes = db.changes().unwrap();
    let new: Vec<_> = changes[before..]
        .iter()
        .map(|c| (c.table_name.as_str(), c.op))
        .collect();
    assert_eq!(
        new,
        vec![
            ("entries", ChangeOp::Insert),
            ("securities", ChangeOp::Insert),
            ("entry_holdings", ChangeOp::Insert),
            ("securities", ChangeOp::Insert),
            ("entry_holdings", ChangeOp::Insert),
        ]
    );
    let holding = json_of(&changes[before + 4].new_values);
    assert_eq!(holding["value"], json!("48000.00"));
    assert_eq!(holding["entry_id"], json!(entry.id.to_string()));
    let general = json_of(&changes[before + 3].new_values);
    assert_eq!(general["name"], json!("Invested (CAD)"));
}

#[test]
fn editing_an_entry_keeps_matching_parts_and_drops_missing_ones() {
    let mut db = Db::open_in_memory().unwrap();
    let account = Account::new(
        "Example Broker margin",
        type_named(&db, "Investment"),
        Currency::USD,
    );
    db.write(|w| w.create_account(&account)).unwrap();
    let usd = |a| Money::new(a, Currency::USD);
    let mut entry = Entry::new(
        &account,
        date("2026-10-01"),
        vec![
            EntryPart::new(PartKind::Cash, usd(dec!(1000.00))),
            EntryPart::new(PartKind::Cash, cad(dec!(500.00))),
            EntryPart::new(PartKind::Invested, usd(dec!(20000.00))),
        ],
    );
    db.write(|w| w.save_entry(&entry)).unwrap();
    let invested_id = entry.parts[2].id;
    let before = db.changes().unwrap().len();

    // Same invested amount, new USD cash amount, CAD cash gone.
    entry.parts = vec![
        EntryPart::new(PartKind::Cash, usd(dec!(1500.00))),
        EntryPart::new(PartKind::Invested, usd(dec!(20000.00))),
    ];
    db.write(|w| w.save_entry(&entry)).unwrap();

    let stored = db.entry(entry.id).unwrap();
    assert_eq!(stored.parts.len(), 2);
    let invested = stored
        .parts
        .iter()
        .find(|p| p.kind == PartKind::Invested)
        .unwrap();
    assert_eq!(invested.id, invested_id);
    let changes = db.changes().unwrap();
    let ops: Vec<_> = changes[before..].iter().map(|c| c.op).collect();
    // USD cash amount updated, CAD cash deleted; the unchanged parts write nothing.
    assert_eq!(ops, vec![ChangeOp::Update, ChangeOp::Delete]);
}

#[test]
fn changes_are_in_order_even_within_one_millisecond() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("newt.db");
    let mut db = Db::open(&path).unwrap();
    let account = Account::new("Example", type_named(&db, "Cash"), Currency::CAD);
    db.write(|w| w.create_account(&account)).unwrap();
    db.write(|w| {
        for day in 1..=28 {
            let e = Entry::new(
                &account,
                NaiveDate::from_ymd_opt(2026, 2, day).unwrap(),
                vec![EntryPart::new(PartKind::Cash, cad(Decimal::from(day)))],
            );
            w.save_entry(&e)?;
        }
        Ok(())
    })
    .unwrap();
    // Read the log in the order the rows were inserted, not sorted by `at`.
    drop(db);
    let conn = rusqlite::Connection::open(&path).unwrap();
    let mut stmt = conn
        .prepare("SELECT at FROM changes ORDER BY rowid")
        .unwrap();
    let ats: Vec<String> = stmt
        .query_map([], |row| row.get(0))
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap();
    assert!(ats.len() > 28 * 2);
    assert!(
        ats.windows(2).all(|pair| pair[0] < pair[1]),
        "every `at` is later than the one before"
    );
}

// ---------------------------------------------------------------------------
// Other rules from spec 004.

#[test]
fn names_are_required_and_list_names_are_unique() {
    let mut db = Db::open_in_memory().unwrap();
    let blank = Account::new("  ", type_named(&db, "Cash"), Currency::CAD);
    assert_rejected(&mut db, "name", |w| w.create_account(&blank));
    let duplicate = AccountType {
        id: AccountTypeId::new(),
        name: "Cash".into(),
        category: Category::Asset,
        default_part_kind: PartKind::Cash,
        sort_order: 10,
        default_asset_class_id: None,
    };
    assert_rejected(&mut db, "name", |w| w.create_account_type(&duplicate));
    let duplicate = TaxTreatment {
        id: TaxTreatmentId::new(),
        name: "TFSA".into(),
        tax_class: TaxClass::TaxFree,
        sort_order: 10,
    };
    assert_rejected(&mut db, "name", |w| w.create_tax_treatment(&duplicate));
}

#[test]
fn an_account_needs_a_live_type_treatment_and_group() {
    let mut db = Db::open_in_memory().unwrap();
    let mut a = Account::new("Example", AccountTypeId::new(), Currency::CAD);
    assert_rejected(&mut db, "type_id", |w| w.create_account(&a));
    a.type_id = type_named(&db, "Cash");
    a.tax_treatment_id = Some(TaxTreatmentId::new());
    assert_rejected(&mut db, "tax_treatment_id", |w| w.create_account(&a));
    a.tax_treatment_id = None;
    a.group_id = Some(AccountGroupId::new());
    assert_rejected(&mut db, "group_id", |w| w.create_account(&a));
}

#[test]
fn number_hint_keeps_at_most_four_digits() {
    let mut db = Db::open_in_memory().unwrap();
    let mut a = Account::new("Example", type_named(&db, "Cash"), Currency::CAD);
    for bad in ["12345", "12a4", ""] {
        a.number_hint = Some(bad.into());
        assert_rejected(&mut db, "number_hint", |w| w.create_account(&a));
    }
    a.number_hint = Some("0042".into());
    db.write(|w| w.create_account(&a)).unwrap();
}

#[test]
fn an_account_cannot_close_before_it_opened() {
    let mut db = Db::open_in_memory().unwrap();
    let mut a = Account::new("Example", type_named(&db, "Cash"), Currency::CAD);
    a.opened_on = Some(date("2020-01-01"));
    a.closed_on = Some(date("2019-12-31"));
    assert_rejected(&mut db, "closed_on", |w| w.create_account(&a));
}

#[test]
fn book_value_only_on_asset_accounts() {
    let mut db = Db::open_in_memory().unwrap();
    let mortgage = Account::new(
        "12 Main St. mortgage",
        type_named(&db, "Mortgage"),
        Currency::CAD,
    );
    db.write(|w| w.create_account(&mortgage)).unwrap();
    let mut entry = Entry::new(
        &mortgage,
        date("2026-10-01"),
        vec![EntryPart::new(PartKind::Other, cad(dec!(300000)))],
    );
    entry.book_value = Some(dec!(1));
    assert_rejected(&mut db, "book_value", |w| w.save_entry(&entry));
}

#[test]
fn an_entry_needs_a_live_checkin_if_it_names_one() {
    let (mut db, account) = db_with_account();
    let mut entry = Entry::new(
        &account,
        date("2026-10-01"),
        vec![EntryPart::new(PartKind::Cash, cad(dec!(1)))],
    );
    entry.checkin_id = Some(CheckinId::new());
    assert_rejected(&mut db, "checkin_id", |w| w.save_entry(&entry));
}

#[test]
fn list_items_groups_and_checkins_in_use_cannot_be_deleted() {
    let mut db = Db::open_in_memory().unwrap();
    let group = AccountGroup {
        id: AccountGroupId::new(),
        name: "12 Main St.".into(),
        notes: None,
    };
    let checkin = Checkin::new(date("2026-10-01"));
    let mut account = Account::new("Example TFSA", type_named(&db, "Investment"), Currency::CAD);
    account.tax_treatment_id = Some(treatment_named(&db, "TFSA"));
    account.group_id = Some(group.id);
    let mut entry = Entry::new(
        &account,
        checkin.date,
        vec![EntryPart::new(PartKind::Invested, cad(dec!(1)))],
    );
    entry.checkin_id = Some(checkin.id);
    db.write(|w| {
        w.create_group(&group)?;
        w.create_checkin(&checkin)?;
        w.create_account(&account)?;
        w.save_entry(&entry)
    })
    .unwrap();

    assert_rejected(&mut db, "id", |w| w.delete_account_type(account.type_id));
    assert_rejected(&mut db, "id", |w| {
        w.delete_tax_treatment(account.tax_treatment_id.unwrap())
    });
    assert_rejected(&mut db, "id", |w| w.delete_group(group.id));
    assert_rejected(&mut db, "id", |w| w.delete_checkin(checkin.id));
    assert_eq!(db.entries_for_checkin(checkin.id).unwrap().len(), 1);
}

#[test]
fn deleting_an_account_deletes_its_entries_and_annotations() {
    let (mut db, account) = db_with_account();
    let entry = Entry::new(
        &account,
        date("2026-10-01"),
        vec![EntryPart::new(PartKind::Cash, cad(dec!(1)))],
    );
    let note = Annotation::new(date("2026-10-01"), Some(account.id), "Opened");
    let overall = Annotation::new(date("2026-10-01"), None, "Started tracking");
    db.write(|w| {
        w.save_entry(&entry)?;
        w.create_annotation(&note)?;
        w.create_annotation(&overall)
    })
    .unwrap();
    db.write(|w| w.delete_account(account.id)).unwrap();
    assert!(db.accounts().unwrap().is_empty());
    assert!(db.entries().unwrap().is_empty());
    assert_eq!(db.annotations().unwrap(), vec![overall]);
}

#[test]
fn annotations_need_text_and_a_live_account_if_they_name_one() {
    let mut db = Db::open_in_memory().unwrap();
    let blank = Annotation::new(date("2026-10-01"), None, " ");
    assert_rejected(&mut db, "text", |w| w.create_annotation(&blank));
    let orphan = Annotation::new(date("2026-10-01"), Some(AccountId::new()), "Note");
    assert_rejected(&mut db, "account_id", |w| w.create_annotation(&orphan));
    let mut ok = Annotation::new(
        date("2026-10-01"),
        None,
        "Started counting the car at book value",
    );
    db.write(|w| w.create_annotation(&ok)).unwrap();
    ok.text = "Car counted at book value".into();
    db.write(|w| w.update_annotation(&ok)).unwrap();
    assert_eq!(db.annotations().unwrap(), vec![ok]);
}

#[test]
fn settings_are_logged_and_local_settings_are_not() {
    let mut db = Db::open_in_memory().unwrap();
    let before = db.changes().unwrap().len();
    db.write(|w| {
        w.set_setting("display_currency", "CAD")?;
        w.set_setting("display_currency", "USD")?;
        w.set_local_setting("checkin_draft", "{}")
    })
    .unwrap();
    assert_eq!(
        db.setting("display_currency").unwrap().as_deref(),
        Some("USD")
    );
    assert_eq!(
        db.local_setting("checkin_draft").unwrap().as_deref(),
        Some("{}")
    );
    let changes = db.changes().unwrap();
    assert_eq!(changes.len(), before + 2);
    assert_eq!(changes[before].row_id, "display_currency");
    assert_eq!(changes[before + 1].op, ChangeOp::Update);

    db.write(|w| w.delete_local_setting("checkin_draft"))
        .unwrap();
    assert_eq!(db.local_setting("checkin_draft").unwrap(), None);
    assert!(db.write(|w| w.delete_local_setting("device_id")).is_err());
}

#[test]
fn migration_2_deletes_a_stored_checkin_draft_and_keeps_other_settings() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("newt.db");
    // A file as the first version left it: only migration 1 applied.
    let conn = rusqlite::Connection::open(&path).unwrap();
    conn.execute_batch(include_str!("../migrations/0001_initial.sql"))
        .unwrap();
    conn.execute_batch(
        "CREATE TABLE schema_migrations (
             version INTEGER PRIMARY KEY NOT NULL, applied_at TEXT NOT NULL
         ) STRICT;
         INSERT INTO schema_migrations VALUES (1, '2026-12-19T00:00:00.000Z');
         INSERT INTO local_settings VALUES ('checkin_draft', '{}');
         INSERT INTO local_settings VALUES ('window', 'wide');",
    )
    .unwrap();
    drop(conn);

    let db = Db::open(&path).unwrap();
    assert_eq!(db.schema_version().unwrap(), newt_core::db::SCHEMA_VERSION);
    assert_eq!(db.local_setting("checkin_draft").unwrap(), None);
    assert_eq!(db.local_setting("window").unwrap().as_deref(), Some("wide"));
}

#[test]
fn records_round_trip_with_every_field_set() {
    let mut db = Db::open_in_memory().unwrap();
    let group = AccountGroup {
        id: AccountGroupId::new(),
        name: "12 Main St.".into(),
        notes: Some("Joint".into()),
    };
    let mut property = Account::new("12 Main St.", type_named(&db, "Property"), Currency::CAD);
    property.institution = Some("Example Bank".into());
    property.group_id = Some(group.id);
    property.default_ownership = Ownership::new(dec!(0.5)).unwrap();
    property.number_hint = Some("1234".into());
    property.opened_on = Some(date("2016-05-01"));
    property.notes = Some("Bought in 2016".into());
    property.sort_order = 3;
    let checkin = Checkin {
        id: CheckinId::new(),
        date: date("2026-10-01"),
        notes: Some("Quarterly".into()),
    };
    let mut entry = Entry::new(
        &property,
        checkin.date,
        vec![EntryPart::new(PartKind::Other, cad(dec!(800000.00)))],
    );
    entry.checkin_id = Some(checkin.id);
    entry.book_value = Some(dec!(600000.00));
    entry.notes = Some("Assessed".into());
    db.write(|w| {
        w.create_group(&group)?;
        w.create_account(&property)?;
        w.create_checkin(&checkin)?;
        w.save_entry(&entry)
    })
    .unwrap();
    assert_eq!(db.group(group.id).unwrap(), group);
    assert_eq!(db.account(property.id).unwrap(), property);
    assert_eq!(db.checkin(checkin.id).unwrap(), checkin);
    let stored = db.entry(entry.id).unwrap();
    assert_eq!(stored, entry);
    assert_eq!(stored.ownership.value(), dec!(0.5));
}

// ---------------------------------------------------------------------------
// Found in review.

#[test]
fn the_device_id_cannot_be_changed_or_removed() {
    let mut db = Db::open_in_memory().unwrap();
    assert_rejected(&mut db, "key", |w| {
        w.set_local_setting("device_id", "other")
    });
    assert_rejected(&mut db, "key", |w| w.delete_local_setting("device_id"));
}

#[test]
fn blank_setting_keys_are_rejected() {
    let mut db = Db::open_in_memory().unwrap();
    assert_rejected(&mut db, "key", |w| w.set_setting(" ", "x"));
    assert_rejected(&mut db, "key", |w| w.set_local_setting("", "x"));
    assert_rejected(&mut db, "key", |w| w.delete_local_setting(""));
}

#[test]
fn deleting_something_already_gone_is_not_found() {
    let mut db = Db::open_in_memory().unwrap();
    let rate = FxRate::new(
        date("2026-10-01"),
        Currency::USD,
        Currency::CAD,
        dec!(1.35),
        FxSource::Manual,
    );
    let note = Annotation::new(date("2026-10-01"), None, "Note");
    db.write(|w| {
        w.save_fx_rate(&rate)?;
        w.create_annotation(&note)
    })
    .unwrap();
    db.write(|w| {
        w.delete_fx_rate(rate.id)?;
        w.delete_annotation(note.id)
    })
    .unwrap();
    let before = snapshot(&db);
    assert!(matches!(
        db.write(|w| w.delete_fx_rate(rate.id)),
        Err(Error::NotFound { .. })
    ));
    assert!(matches!(
        db.write(|w| w.delete_annotation(note.id)),
        Err(Error::NotFound { .. })
    ));
    assert_eq!(snapshot(&db), before);
}

#[test]
fn a_first_open_that_stopped_before_seeding_is_seeded_next_time() {
    // A file where migration 1 ran but the starting lists were never written.
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("newt.db");
    let conn = rusqlite::Connection::open(&path).unwrap();
    conn.execute_batch(
        "CREATE TABLE schema_migrations (version INTEGER PRIMARY KEY NOT NULL, applied_at TEXT NOT NULL) STRICT;",
    )
    .unwrap();
    conn.execute_batch(include_str!("../migrations/0001_initial.sql"))
        .unwrap();
    conn.execute(
        "INSERT INTO schema_migrations VALUES (1, '2026-12-20T00:00:00.000Z')",
        [],
    )
    .unwrap();
    drop(conn);
    let db = Db::open(&path).unwrap();
    assert_eq!(db.account_types().unwrap().len(), 9);
    assert_eq!(db.tax_treatments().unwrap().len(), 5);
}

#[test]
fn deleting_every_type_does_not_bring_the_starting_lists_back() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("newt.db");
    {
        let mut db = Db::open(&path).unwrap();
        let ids: Vec<_> = db
            .account_types()
            .unwrap()
            .into_iter()
            .map(|t| t.id)
            .collect();
        db.write(|w| ids.iter().try_for_each(|id| w.delete_account_type(*id)))
            .unwrap();
    }
    let db = Db::open(&path).unwrap();
    assert!(db.account_types().unwrap().is_empty());
}

#[test]
fn an_account_with_book_values_cannot_become_a_liability() {
    let mut db = Db::open_in_memory().unwrap();
    let mut car = Account::new("Example car", type_named(&db, "Vehicle"), Currency::CAD);
    db.write(|w| w.create_account(&car)).unwrap();
    let mut entry = Entry::new(
        &car,
        date("2026-10-01"),
        vec![EntryPart::new(PartKind::Other, cad(dec!(20000)))],
    );
    entry.book_value = Some(dec!(25000));
    db.write(|w| w.save_entry(&entry)).unwrap();

    car.type_id = type_named(&db, "Loan");
    assert_rejected(&mut db, "type_id", |w| w.update_account(&car));

    let mut vehicle = db.account_type(type_named(&db, "Vehicle")).unwrap();
    vehicle.category = Category::Liability;
    assert_rejected(&mut db, "category", |w| w.update_account_type(&vehicle));
}

#[test]
fn an_id_cannot_be_reused_even_after_a_delete() {
    let (mut db, account) = db_with_account();
    let entry = Entry::new(
        &account,
        date("2026-07-01"),
        vec![EntryPart::new(PartKind::Cash, cad(dec!(1)))],
    );
    db.write(|w| w.save_entry(&entry)).unwrap();
    db.write(|w| w.delete_entry(entry.id)).unwrap();
    assert_rejected(&mut db, "id", |w| w.save_entry(&entry));
    assert_rejected(&mut db, "id", |w| w.create_account(&account));
}

#[test]
fn an_entry_cannot_move_to_another_account() {
    let (mut db, account) = db_with_account();
    let other = Account::new("Example Savings", account.type_id, Currency::CAD);
    let mut entry = Entry::new(
        &account,
        date("2026-07-01"),
        vec![EntryPart::new(PartKind::Cash, cad(dec!(1)))],
    );
    db.write(|w| {
        w.create_account(&other)?;
        w.save_entry(&entry)
    })
    .unwrap();
    entry.account_id = other.id;
    assert_rejected(&mut db, "account_id", |w| w.save_entry(&entry));
}

#[test]
fn negative_zero_is_stored_as_zero_and_isnt_a_change() {
    let (mut db, account) = db_with_account();
    let mut minus_zero = Decimal::ZERO;
    minus_zero.set_sign_negative(true);
    let entry = Entry::new(
        &account,
        date("2026-10-01"),
        vec![EntryPart::new(PartKind::Cash, cad(minus_zero))],
    );
    db.write(|w| w.save_entry(&entry)).unwrap();
    let stored = db
        .entry_on(account.id, date("2026-10-01"))
        .unwrap()
        .unwrap();
    assert_eq!(stored.parts[0].value.amount.to_string(), "0");

    let before = db.changes().unwrap().len();
    let again = Entry::new(
        &account,
        date("2026-10-01"),
        vec![EntryPart::new(PartKind::Cash, cad(Decimal::ZERO))],
    );
    db.write(|w| w.save_entry(&again)).unwrap();
    db.write(|w| w.save_entry(&entry)).unwrap();
    assert_eq!(db.changes().unwrap().len(), before);
}

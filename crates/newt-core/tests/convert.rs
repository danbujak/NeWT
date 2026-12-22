//! Converting a database whose balances are parts into holdings (spec 027).
//! The old database is built with the old migrations and plain SQL, so it is
//! what an earlier NeWT left behind. All names and amounts are made up.

use std::fs;
use std::path::Path;

use chrono::NaiveDate;
use newt_core::backup;
use newt_core::db::{Db, SCHEMA_VERSION};
use newt_core::model::{PartKind, SecurityKind};
use newt_core::{Currency, Decimal, Error, Queries};
use rusqlite::Connection;

fn id(n: u32) -> String {
    format!("00000000-0000-7000-8000-{n:012}")
}

fn d(text: &str) -> NaiveDate {
    text.parse().unwrap()
}

fn amount(text: &str) -> Decimal {
    text.parse().unwrap()
}

/// Every shape of spec 027: one part, cash plus invested, other, several
/// currencies, an entry with holdings, a closed account, a liability, a
/// deleted entry and a snapshot.
fn old_database(path: &Path) {
    let conn = Connection::open(path).unwrap();
    conn.execute_batch(include_str!("../migrations/0001_initial.sql"))
        .unwrap();
    conn.execute_batch(include_str!("../migrations/0002_drop_checkin_draft.sql"))
        .unwrap();
    conn.execute_batch(include_str!("../migrations/0003_holdings.sql"))
        .unwrap();
    let mut sql = String::from(
        "CREATE TABLE schema_migrations (
             version INTEGER PRIMARY KEY NOT NULL, applied_at TEXT NOT NULL
         ) STRICT;
         INSERT INTO schema_migrations VALUES (1, '2026-12-19T00:00:00.000Z'),
             (2, '2026-12-19T00:00:00.000Z'), (3, '2026-12-21T00:00:00.000Z');\n",
    );
    sql += &format!(
        "INSERT INTO asset_classes (id, name, sort_order) VALUES
             ('{}', 'Cash', 1), ('{}', 'Equities', 2), ('{}', 'Real estate', 3);
         INSERT INTO account_types (id, name, category, default_part_kind, sort_order,
             default_asset_class_id) VALUES
             ('{}', 'Cash', 'asset', 'cash', 1, '{}'),
             ('{}', 'Investment', 'asset', 'invested', 2, NULL),
             ('{}', 'Property', 'asset', 'other', 3, '{}'),
             ('{}', 'Mortgage', 'liability', 'other', 4, '{}');\n",
        id(1),
        id(2),
        id(3),
        id(11),
        id(1),
        id(12),
        id(13),
        id(3),
        id(14),
        id(3),
    );
    // Accounts: number, name, type, currency, closed.
    for (n, name, kind, currency, closed) in [
        (21, "Example Chequing", 11, "CAD", "NULL"),
        (22, "Example Brokerage", 12, "USD", "NULL"),
        (23, "12 Main St.", 13, "CAD", "NULL"),
        (24, "Example Mortgage", 14, "CAD", "NULL"),
        (25, "Old Savings", 11, "CAD", "'2026-11-01'"),
        (26, "Example Funds", 12, "CAD", "NULL"),
    ] {
        sql += &format!(
            "INSERT INTO accounts (id, name, type_id, currency, closed_on)
                 VALUES ('{}', '{name}', '{}', '{currency}', {closed});\n",
            id(n),
            id(kind)
        );
    }
    sql += &format!(
        "INSERT INTO securities (id, kind, symbol, name, currency, asset_class_id) VALUES
             ('{}', 'currency', NULL, 'CAD cash', 'CAD', '{}'),
             ('{}', 'currency', NULL, 'USD cash', 'USD', '{}'),
             ('{}', 'invested', 'EXF', 'Example Fund', 'CAD', '{}');
         INSERT INTO checkins (id, date) VALUES ('{}', '2026-10-31');
         INSERT INTO fx_rates (id, date, from_currency, to_currency, rate, source)
             VALUES ('{}', '2026-09-01', 'USD', 'CAD', '1.3456789', 'manual');\n",
        id(31),
        id(1),
        id(32),
        id(1),
        id(33),
        id(2),
        id(41),
        id(42),
    );
    // Entries: number, account, date, deleted.
    for (n, account, date, deleted) in [
        (51, 21, "2026-09-30", "NULL"),
        (52, 22, "2026-09-30", "NULL"),
        (53, 23, "2026-09-30", "NULL"),
        (54, 24, "2026-09-30", "NULL"),
        (55, 25, "2026-09-30", "NULL"),
        (56, 26, "2026-10-31", "NULL"),
        (57, 21, "2026-10-31", "'2026-11-02T00:00:00.000Z'"),
    ] {
        sql += &format!(
            "INSERT INTO entries (id, account_id, date, ownership, deleted_at)
                 VALUES ('{}', '{}', '{date}', '0.5', {deleted});\n",
            id(n),
            id(account)
        );
    }
    // Parts: number, entry, kind, currency, amount, deleted.
    for (n, entry, kind, currency, amount, deleted) in [
        (61, 51, "cash", "CAD", "1000.10", "NULL"),
        (62, 52, "cash", "USD", "100", "NULL"),
        (63, 52, "invested", "USD", "900.333333", "NULL"),
        (64, 52, "cash", "CAD", "7", "NULL"),
        (65, 53, "other", "CAD", "800000", "NULL"),
        (66, 54, "other", "CAD", "300000", "NULL"),
        (67, 55, "cash", "CAD", "0", "NULL"),
        (68, 56, "invested", "CAD", "4000", "NULL"),
        (69, 56, "cash", "CAD", "20", "NULL"),
        (70, 57, "cash", "CAD", "55", "'2026-11-02T00:00:00.000Z'"),
    ] {
        sql += &format!(
            "INSERT INTO entry_parts (id, entry_id, kind, currency, amount, deleted_at)
                 VALUES ('{}', '{}', '{kind}', '{currency}', '{amount}', {deleted});\n",
            id(n),
            id(entry)
        );
    }
    sql += &format!(
        "INSERT INTO entry_holdings (id, entry_id, security_id, value) VALUES
             ('{}', '{}', '{}', '4000'), ('{}', '{}', '{}', '20');
         INSERT INTO changes (id, at, device_id, table_name, row_id, op, old_values, new_values)
             VALUES ('{}', '2026-12-21T00:00:00.000Z 000000 dev', 'dev', 'accounts', '{}',
                     'insert', NULL, '{{}}');",
        id(71),
        id(56),
        id(33),
        id(72),
        id(56),
        id(31),
        id(81),
        id(21),
    );
    conn.execute_batch(&sql).unwrap();
}

fn count(path: &Path, sql: &str) -> i64 {
    Connection::open(path)
        .unwrap()
        .query_row(sql, [], |row| row.get(0))
        .unwrap()
}

const LIVE_PARTS: &str = "SELECT COUNT(*) FROM entry_parts WHERE deleted_at IS NULL";
const VERSION: &str = "SELECT MAX(version) FROM schema_migrations";

fn safety_copies(dir: &Path) -> Vec<std::path::PathBuf> {
    let Ok(folder) = fs::read_dir(dir.join("backups")) else {
        return Vec::new();
    };
    folder
        .map(|f| f.unwrap().path())
        .filter(|p| {
            p.file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with("newt-before-holdings-conversion-")
        })
        .collect()
}

/// `(kind, currency, amount)` of each part of the entry numbered `n`.
fn parts(db: &Db, n: u32) -> Vec<(PartKind, String, Decimal)> {
    db.entry(id(n).parse().unwrap())
        .unwrap()
        .parts
        .iter()
        .map(|p| (p.kind, p.value.currency.to_string(), p.value.amount))
        .collect()
}

fn part(kind: PartKind, currency: &str, value: &str) -> (PartKind, String, Decimal) {
    (kind, currency.to_string(), amount(value))
}

#[test]
fn every_part_becomes_a_holding_and_no_figure_moves() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("newt.db");
    old_database(&path);
    let db = Db::open(&path).unwrap();
    assert_eq!(db.schema_version().unwrap(), SCHEMA_VERSION);
    assert_eq!(count(&path, LIVE_PARTS), 0);

    use PartKind::{Cash, Invested, Other};
    assert_eq!(parts(&db, 51), [part(Cash, "CAD", "1000.10")]);
    assert_eq!(
        parts(&db, 52),
        [
            part(Cash, "CAD", "7"),
            part(Cash, "USD", "100"),
            part(Invested, "USD", "900.333333"),
        ]
    );
    assert_eq!(parts(&db, 53), [part(Other, "CAD", "800000")]);
    assert_eq!(
        parts(&db, 56),
        [part(Cash, "CAD", "20"), part(Invested, "CAD", "4000")]
    );
    // The entry with holdings keeps them and gains no general ones.
    let held = db.entry(id(56).parse().unwrap()).unwrap();
    assert_eq!(held.holdings.len(), 2);
    assert_eq!(
        count(
            &path,
            &format!(
                "SELECT COUNT(*) FROM entry_holdings WHERE entry_id = '{}' AND deleted_at IS NULL",
                id(56)
            )
        ),
        2
    );

    // Cash (CAD), Cash (USD), Invested (USD), Other (CAD); none is listed.
    assert_eq!(
        count(&path, "SELECT COUNT(*) FROM securities WHERE general = 1"),
        4
    );
    assert_eq!(db.securities().unwrap().len(), 3);
    assert!(
        db.securities()
            .unwrap()
            .iter()
            .all(|s| s.kind != SecurityKind::Other)
    );

    // Half of everything: assets less the mortgage.
    let worth = db_net_worth(&db, "2026-10-31");
    let usd = amount("1000.333333") * amount("1.3456789");
    let expected = (amount("1000.10") + amount("7") + amount("800000") + amount("4020") + usd
        - amount("300000"))
        * amount("0.5");
    assert!((worth - expected).abs() < amount("0.000001"), "{worth}");

    // Every write is in the change log.
    assert!(
        db.changes()
            .unwrap()
            .iter()
            .any(|c| c.table_name == "entry_parts")
    );
}

fn db_net_worth(db: &Db, date: &str) -> Decimal {
    newt_core::Ledger::load(db)
        .unwrap()
        .net_worth(d(date), Currency::CAD)
        .unwrap()
        .net_worth
        .amount
}

#[test]
fn the_safety_backup_is_the_old_database_and_a_second_open_does_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("newt.db");
    old_database(&path);
    let changes = {
        let db = Db::open(&path).unwrap();
        db.changes().unwrap().len()
    };
    let copies = safety_copies(dir.path());
    assert_eq!(copies.len(), 1);
    assert_eq!(count(&copies[0], VERSION), 3);
    assert_eq!(count(&copies[0], LIVE_PARTS), 9);

    let db = Db::open(&path).unwrap();
    assert_eq!(db.changes().unwrap().len(), changes);
    assert_eq!(safety_copies(dir.path()).len(), 1);
}

#[test]
fn a_figure_that_would_change_keeps_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("newt.db");
    old_database(&path);
    // Parts that disagree with the holdings they were written from.
    Connection::open(&path)
        .unwrap()
        .execute(
            "UPDATE entry_parts SET amount = '4001' WHERE id = ?1",
            [id(68)],
        )
        .unwrap();
    let changes = count(&path, "SELECT COUNT(*) FROM changes");

    assert!(matches!(Db::open(&path), Err(Error::Conversion(_))));
    // Still the old database, which an older NeWT can open.
    assert_eq!(count(&path, VERSION), 3);
    assert_eq!(count(&path, LIVE_PARTS), 9);
    assert_eq!(count(&path, "SELECT COUNT(*) FROM changes"), changes);
    assert_eq!(count(&path, "SELECT COUNT(*) FROM entry_holdings"), 2);
}

#[test]
fn nothing_converts_without_a_safety_backup() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("newt.db");
    old_database(&path);
    // A file where the backup folder belongs.
    fs::write(dir.path().join("backups"), "in the way").unwrap();

    assert!(matches!(Db::open(&path), Err(Error::Io { .. })));
    assert_eq!(count(&path, VERSION), 3);
    assert_eq!(count(&path, LIVE_PARTS), 9);
}

#[test]
fn a_deleted_entry_can_still_be_brought_back() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("newt.db");
    old_database(&path);
    let mut db = Db::open(&path).unwrap();
    let entry = id(57).parse().unwrap();
    db.write(|w| w.restore_entry(entry)).unwrap();
    assert_eq!(parts(&db, 57), [part(PartKind::Cash, "CAD", "55")]);
}

#[test]
fn an_old_backup_restores_and_converts() {
    let dir = tempfile::tempdir().unwrap();
    let old = dir.path().join("old.sqlite");
    old_database(&old);
    let mut db = Db::open(&dir.path().join("newt.db")).unwrap();
    backup::restore(&mut db, &old, "2026-12-22T09:00:00".parse().unwrap()).unwrap();
    assert_eq!(count(&dir.path().join("newt.db"), LIVE_PARTS), 0);
    assert_eq!(parts(&db, 53), [part(PartKind::Other, "CAD", "800000")]);
    // The picked file is left as it was.
    assert_eq!(count(&old, VERSION), 3);

    // A backup made now holds no live parts.
    let new = dir.path().join("new.sqlite");
    backup::write_backup(&db, &new).unwrap();
    assert_eq!(count(&new, LIVE_PARTS), 0);
}

#[test]
fn a_general_security_cannot_be_used_edited_or_deleted() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("newt.db");
    old_database(&path);
    let mut db = Db::open(&path).unwrap();
    let general: String = Connection::open(&path)
        .unwrap()
        .query_row(
            "SELECT id FROM securities WHERE name = 'Cash (CAD)'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    let general = general.parse().unwrap();
    let changes = db.changes().unwrap().len();

    assert!(db.security(general).is_err());
    assert!(db.write(|w| w.delete_security(general)).is_err());
    let mut fund = db.security(id(33).parse().unwrap()).unwrap();
    fund.id = general;
    assert!(db.write(|w| w.update_security(&fund)).is_err());
    let mut entry = db.entry(id(56).parse().unwrap()).unwrap();
    entry.holdings[0].security_id = general;
    entry.parts.clear();
    assert!(db.write(|w| w.save_entry(&entry)).is_err());
    let mut other = db.security(id(33).parse().unwrap()).unwrap();
    other.kind = SecurityKind::Other;
    assert!(db.write(|w| w.update_security(&other)).is_err());
    assert_eq!(db.changes().unwrap().len(), changes);
}

#[test]
fn an_entry_stays_readable_when_its_security_is_deleted() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("newt.db");
    old_database(&path);
    // The entry and its holdings are deleted, then the fund.
    Connection::open(&path)
        .unwrap()
        .execute_batch(&format!(
            "UPDATE securities SET deleted_at = 'x' WHERE id = '{}';",
            id(33)
        ))
        .unwrap();
    let mut db = Db::open(&path).unwrap();
    assert_eq!(db.entries().unwrap().len(), 6);

    let entry = id(56).parse().unwrap();
    db.write(|w| w.delete_entry(entry)).unwrap();
    assert!(db.write(|w| w.restore_entry(entry)).is_err());
    assert_eq!(db.entries().unwrap().len(), 5);
}

#[test]
fn zeros_written_differently_are_the_same_figure() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("newt.db");
    old_database(&path);
    Connection::open(&path)
        .unwrap()
        .execute_batch(&format!(
            "UPDATE entry_holdings SET value = '0.00' WHERE id = '{}';
             UPDATE entry_parts SET amount = '0' WHERE id = '{}';",
            id(72),
            id(69)
        ))
        .unwrap();
    Db::open(&path).unwrap();
}

#[test]
fn parts_written_by_an_older_newt_after_converting_are_taken_in() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("newt.db");
    old_database(&path);
    drop(Db::open(&path).unwrap());
    Connection::open(&path)
        .unwrap()
        .execute(
            "INSERT INTO entry_parts (id, entry_id, kind, currency, amount)
             VALUES (?1, ?2, 'cash', 'CAD', '1234')",
            [id(99), id(51)],
        )
        .unwrap();
    let db = Db::open(&path).unwrap();
    assert_eq!(parts(&db, 51), [part(PartKind::Cash, "CAD", "1234")]);
    assert_eq!(parts(&db, 53), [part(PartKind::Other, "CAD", "800000")]);
    assert_eq!(count(&path, LIVE_PARTS), 0);
}

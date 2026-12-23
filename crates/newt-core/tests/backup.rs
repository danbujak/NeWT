//! Backup, daily backup and restore (spec 008), on real files in temporary
//! folders.

mod support;

use std::fs;
use std::path::{Path, PathBuf};

use chrono::{NaiveDate, NaiveDateTime};
use newt_core::backup::{self, DailyOutcome};
use newt_core::db::SCHEMA_VERSION;
use newt_core::model::*;
use newt_core::{Currency, Db, Error, Queries};
use rusqlite::Connection;
use rust_decimal::dec;
use support::fixture::{cad, d, type_id};
use support::full::{dump, dump_with_local, full_db};

fn at(text: &str) -> NaiveDateTime {
    NaiveDateTime::parse_from_str(text, "%Y-%m-%d %H:%M:%S").unwrap()
}

/// A temp folder holding `newt.db`, filled with the made-up data.
fn setup() -> (tempfile::TempDir, PathBuf, Db) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("newt.db");
    let db = full_db(&path);
    (dir, path, db)
}

fn names_in(folder: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(folder)
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
}

fn add_account_and_edit(db: &mut Db) {
    let account = Account::new("Added later", type_id(db, "Cash"), Currency::CAD);
    let entries = db.entries().unwrap();
    let mut edited = entries[0].clone();
    edited.parts[0].value = cad(dec!(777));
    let gone = entries[1].id;
    db.write(|w| {
        w.create_account(&account)?;
        w.save_entry(&edited)?;
        w.delete_entry(gone)
    })
    .unwrap();
}

#[test]
fn a_backup_has_every_row_and_leaves_no_partial_file() {
    let (dir, path, db) = setup();
    let target = dir.path().join("copy.sqlite");
    backup::write_backup(&db, &target).unwrap();
    assert_eq!(dump_with_local(&path), dump_with_local(&target));
    assert!(
        names_in(dir.path())
            .iter()
            .all(|n| !n.ends_with(".partial"))
    );
    assert!(!dir.path().join("copy.sqlite.partial").exists());
    // Writing again over an existing file works.
    backup::write_backup(&db, &target).unwrap();
    assert_eq!(dump_with_local(&path), dump_with_local(&target));
}

#[test]
fn a_backup_is_a_self_contained_file_in_rollback_journal_mode() {
    let (dir, _path, db) = setup();
    let folder = dir.path().join("out");
    fs::create_dir(&folder).unwrap();
    let target = folder.join("b.sqlite");
    backup::write_backup(&db, &target).unwrap();
    let conn =
        Connection::open_with_flags(&target, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
    let mode: String = conn
        .query_row("PRAGMA journal_mode", [], |r| r.get(0))
        .unwrap();
    assert_eq!(mode, "delete");
    let accounts: i64 = conn
        .query_row("SELECT COUNT(*) FROM accounts", [], |r| r.get(0))
        .unwrap();
    assert!(accounts > 0);
    drop(conn);
    assert_eq!(names_in(&folder), ["b.sqlite"]);
}

#[test]
fn the_daily_backup_is_written_once_a_day() {
    let (dir, path, mut db) = setup();
    let day1 = d("2026-12-20");
    let outcome = backup::run_daily(&mut db, day1, at("2026-12-20 09:30:00")).unwrap();
    let folder = dir.path().join("backups");
    let key = backup::daily_key(&path);
    let day = |date: &str| format!("{key}-daily-{date}.sqlite");
    assert_eq!(
        outcome,
        DailyOutcome::Written(folder.join(day("2026-12-20")))
    );
    assert_eq!(
        db.local_setting("backup_last_ok").unwrap().as_deref(),
        Some("2026-12-20T09:30:00")
    );
    assert_eq!(
        backup::run_daily(&mut db, day1, at("2026-12-20 10:30:00")).unwrap(),
        DailyOutcome::AlreadyDone
    );
    assert_eq!(names_in(&folder), [day("2026-12-20")]);
    backup::run_daily(&mut db, d("2026-12-21"), at("2026-12-21 08:00:00")).unwrap();
    assert_eq!(names_in(&folder), [day("2026-12-20"), day("2026-12-21")]);
}

#[test]
fn daily_backups_are_named_after_the_database_so_two_do_not_clash() {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("shared");
    fs::create_dir(&folder).unwrap();
    let mut backups = Vec::new();
    for file in ["Family.db", "Sample.db"] {
        let mut db = Db::open(&dir.path().join(file)).unwrap();
        backup::set_backup_folder(&mut db, Some(&folder)).unwrap();
        backup::run_daily(&mut db, d("2026-12-20"), at("2026-12-20 09:30:00")).unwrap();
        backups.push(db);
    }
    let names = names_in(&folder);
    assert_eq!(names.len(), 2);
    assert!(names[0].starts_with("Family-") && names[0].ends_with("-daily-2026-12-20.sqlite"));
    assert!(names[1].starts_with("Sample-") && names[1].ends_with("-daily-2026-12-20.sqlite"));
    // The check for "already done today" is per database.
    assert_eq!(
        backup::run_daily(&mut backups[0], d("2026-12-20"), at("2026-12-20 10:00:00")).unwrap(),
        DailyOutcome::AlreadyDone
    );
    // Pruning one database's backups leaves the other's alone.
    for i in 0..40u64 {
        let date = d("2026-10-01") + chrono::Days::new(i);
        fs::write(folder.join(backup::daily_name("Other", date)), b"").unwrap();
    }
    backup::prune(&folder, "Other", 5).unwrap();
    assert!(folder.join(&names[0]).exists());
    assert!(folder.join(&names[1]).exists());
}

#[test]
fn the_same_file_name_in_two_folders_still_gets_separate_backups() {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("shared");
    fs::create_dir(&folder).unwrap();
    for sub in ["x", "y"] {
        fs::create_dir(dir.path().join(sub)).unwrap();
        let mut db = Db::open(&dir.path().join(sub).join("Family.db")).unwrap();
        backup::set_backup_folder(&mut db, Some(&folder)).unwrap();
        let outcome =
            backup::run_daily(&mut db, d("2026-12-20"), at("2026-12-20 09:30:00")).unwrap();
        assert!(matches!(outcome, DailyOutcome::Written(_)), "{sub}");
    }
    assert_eq!(names_in(&folder).len(), 2);
}

#[test]
fn pruning_keeps_30_newest_and_the_earliest_of_each_older_month() {
    let dir = tempfile::tempdir().unwrap();
    let start = d("2026-10-22");
    let all: Vec<NaiveDate> = (0..60).map(|i| start + chrono::Days::new(i)).collect();
    for date in &all {
        fs::write(dir.path().join(backup::daily_name("newt", *date)), b"").unwrap();
    }
    let others = [
        "NeWT backup 2026-01-01.sqlite",
        "newt-before-restore-2026-01-01-090000.sqlite",
        "newt-daily-2026-01-01.sqlite.partial",
        "notes.txt",
        "newt-daily-bad.sqlite",
        "newt-daily-2026-1-5.sqlite",
    ];
    for name in others {
        fs::write(dir.path().join(name), b"").unwrap();
    }
    let deleted = backup::prune(dir.path(), "newt", 30).unwrap();

    // 60 days from 2026-10-22 end on 2026-12-20; the 30 newest start 2026-11-21.
    let mut expected: Vec<String> = all
        .iter()
        .filter(|date| **date >= d("2026-11-21"))
        .map(|date| backup::daily_name("newt", *date))
        .collect();
    // Older: October 22 to 31 keeps the 22nd; November 1 to 20 keeps the 1st.
    expected.push(backup::daily_name("newt", d("2026-10-22")));
    expected.push(backup::daily_name("newt", d("2026-11-01")));
    expected.extend(others.iter().map(|s| s.to_string()));
    expected.sort();
    assert_eq!(names_in(dir.path()), expected);
    assert_eq!(deleted.len(), 60 - 30 - 2);
}

#[test]
fn a_failed_daily_backup_is_recorded_and_the_next_success_clears_it() {
    let (dir, _path, mut db) = setup();
    // A folder under a regular file can't be made, on any platform.
    let file = dir.path().join("plain-file");
    fs::write(&file, b"x").unwrap();
    let bad = file.join("backups");
    db.write(|w| w.set_local_setting("backup_folder", bad.to_str().unwrap()))
        .unwrap();
    let today = d("2026-12-20");
    assert!(backup::run_daily(&mut db, today, at("2026-12-20 09:00:00")).is_err());
    let error = db.local_setting("backup_last_error").unwrap().unwrap();
    assert!(error.contains("plain-file"), "{error}");
    assert_eq!(db.local_setting("backup_last_ok").unwrap(), None);

    backup::set_backup_folder(&mut db, None).unwrap();
    backup::run_daily(&mut db, today, at("2026-12-20 09:05:00")).unwrap();
    assert_eq!(db.local_setting("backup_last_error").unwrap(), None);
    assert!(db.local_setting("backup_last_ok").unwrap().is_some());
}

#[test]
fn a_chosen_folder_is_not_rebuilt_but_the_default_is_created() {
    let (dir, _path, mut db) = setup();
    let missing = dir.path().join("unplugged").join("backups");
    db.write(|w| w.set_local_setting("backup_folder", missing.to_str().unwrap()))
        .unwrap();
    assert!(backup::run_daily(&mut db, d("2026-12-20"), at("2026-12-20 09:00:00")).is_err());
    assert!(!dir.path().join("unplugged").exists());
    assert!(db.local_setting("backup_last_error").unwrap().is_some());

    backup::set_backup_folder(&mut db, None).unwrap();
    assert!(!dir.path().join("backups").exists());
    backup::run_daily(&mut db, d("2026-12-20"), at("2026-12-20 09:00:00")).unwrap();
    assert!(dir.path().join("backups").is_dir());
}

#[test]
fn choosing_a_backup_folder_is_checked() {
    let (dir, _path, mut db) = setup();
    let field = |error: Error| match error {
        Error::Invalid { field, .. } => field,
        other => panic!("unexpected {other}"),
    };
    let file = dir.path().join("a-file");
    fs::write(&file, b"x").unwrap();
    for bad in [
        PathBuf::from("relative/folder"),
        dir.path().join("missing"),
        file,
    ] {
        let error = backup::set_backup_folder(&mut db, Some(&bad)).unwrap_err();
        assert_eq!(field(error), "folder", "{bad:?}");
    }
    let good = dir.path().join("good");
    fs::create_dir(&good).unwrap();
    backup::set_backup_folder(&mut db, Some(&good)).unwrap();
    assert_eq!(backup::backup_folder(&db).unwrap(), good);
    assert!(!backup::folder_is_default(&db).unwrap());
    assert_eq!(
        names_in(&good),
        Vec::<String>::new(),
        "the test file is removed"
    );
    backup::set_backup_folder(&mut db, None).unwrap();
    assert!(backup::folder_is_default(&db).unwrap());
}

#[test]
fn the_default_folder_is_beside_the_database() {
    let (dir, _path, db) = setup();
    assert_eq!(
        backup::backup_folder(&db).unwrap(),
        dir.path().join("backups")
    );
}

#[test]
fn restore_gives_back_every_row_and_the_safety_copy_restores_the_rest() {
    let (dir, path, mut db) = setup();
    let backup_file = dir.path().join("b.sqlite");
    backup::write_backup(&db, &backup_file).unwrap();
    let before = dump(&path);
    add_account_and_edit(&mut db);
    let after_changes = dump(&path);
    assert_ne!(before, after_changes);

    let report = backup::restore(&mut db, &backup_file, at("2026-12-20 09:30:00")).unwrap();
    assert_eq!(dump(&path), before);
    assert_eq!(
        report.safety_copy,
        dir.path()
            .join("backups")
            .join("newt-before-restore-2026-12-20-093000.sqlite")
    );
    assert!(report.safety_copy.exists());
    assert!(!dir.path().join("newt.db.restoring").exists());
    assert_eq!(report.summary.accounts, 6);

    // The safety copy restores the data as it was before the restore.
    backup::restore(&mut db, &report.safety_copy, at("2026-12-20 09:31:00")).unwrap();
    assert_eq!(dump(&path), after_changes);
}

#[test]
fn restore_keeps_this_devices_settings() {
    let (dir, path, mut db) = setup();
    // A backup from another device, with its own ID and folder.
    let other = dir.path().join("other.sqlite");
    backup::write_backup(&db, &other).unwrap();
    let conn = Connection::open(&other).unwrap();
    conn.execute(
        "UPDATE local_settings SET value = 'other-device' WHERE key = 'device_id'",
        [],
    )
    .unwrap();
    conn.execute(
        "INSERT INTO local_settings (key, value) VALUES ('backup_folder', '/elsewhere')",
        [],
    )
    .unwrap();
    drop(conn);

    let own_id = db.device_id().to_string();
    let folder = dir.path().join("mine");
    fs::create_dir(&folder).unwrap();
    backup::set_backup_folder(&mut db, Some(&folder)).unwrap();
    let report = backup::restore(&mut db, &other, at("2026-12-20 09:30:00")).unwrap();
    assert!(report.safety_copy.starts_with(&folder));
    let reopened = Db::open(&path).unwrap();
    assert_eq!(reopened.device_id(), own_id);
    assert_eq!(
        reopened.local_setting("backup_folder").unwrap().as_deref(),
        folder.to_str()
    );
    assert_eq!(db.device_id(), own_id);
}

/// A copy of the database as the first version wrote it: a file made only
/// from the first migration, filled with the live data's version 1 columns.
fn version_one_file(from: &Db, to: &Path) {
    let copy = to.with_extension("current");
    backup::write_backup(from, &copy).unwrap();
    let conn = Connection::open(to).unwrap();
    conn.execute_batch(include_str!("../migrations/0001_initial.sql"))
        .unwrap();
    conn.execute_batch(
        "CREATE TABLE schema_migrations (
             version INTEGER PRIMARY KEY NOT NULL, applied_at TEXT NOT NULL
         ) STRICT;
         INSERT INTO schema_migrations VALUES (1, '2026-12-19T00:00:00.000Z');",
    )
    .unwrap();
    conn.execute("ATTACH DATABASE ?1 AS src", [copy.to_str().unwrap()])
        .unwrap();
    let tables: Vec<String> = conn
        .prepare("SELECT name FROM main.sqlite_master WHERE type = 'table' AND name NOT LIKE 'sqlite_%' AND name != 'schema_migrations'")
        .unwrap()
        .query_map([], |row| row.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    for table in tables {
        let columns: Vec<String> = conn
            .prepare(&format!(
                "SELECT name FROM pragma_table_info('{table}', 'main')"
            ))
            .unwrap()
            .query_map([], |row| row.get(0))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        let list = columns.join(", ");
        conn.execute(
            &format!("INSERT INTO main.{table} ({list}) SELECT {list} FROM src.{table}"),
            [],
        )
        .unwrap();
    }
    conn.execute("DETACH DATABASE src", []).unwrap();
    drop(conn);
    fs::remove_file(copy).unwrap();
}

#[test]
fn a_version_one_backup_restores_and_is_brought_up_to_date() {
    let (dir, path, mut db) = setup();
    let old = dir.path().join("v1.sqlite");
    version_one_file(&db, &old);
    assert_eq!(backup::inspect(&old).unwrap().schema_version, 1);
    add_account_and_edit(&mut db);
    backup::restore(&mut db, &old, at("2026-12-20 09:30:00")).unwrap();
    assert_eq!(db.schema_version().unwrap(), SCHEMA_VERSION);
    assert_eq!(Db::open(&path).unwrap().accounts().unwrap().len(), 6);
}

#[test]
fn files_that_are_not_backups_are_refused_and_nothing_changes() {
    let (dir, path, mut db) = setup();
    let good = dir.path().join("good.sqlite");
    backup::write_backup(&db, &good).unwrap();
    let bytes = fs::read(&good).unwrap();
    let before = dump_with_local(&path);

    let write = |name: &str, data: &[u8]| {
        let p = dir.path().join(name);
        fs::write(&p, data).unwrap();
        p
    };
    let unrelated = {
        let p = dir.path().join("unrelated.sqlite");
        let conn = Connection::open(&p).unwrap();
        conn.execute_batch("CREATE TABLE recipes (name TEXT); INSERT INTO recipes VALUES ('x');")
            .unwrap();
        p
    };
    let no_changes = {
        let p = dir.path().join("no-changes.sqlite");
        fs::copy(&good, &p).unwrap();
        let conn = Connection::open(&p).unwrap();
        conn.execute_batch("DROP TRIGGER changes_no_delete; DELETE FROM changes;")
            .unwrap();
        p
    };
    let mut overwritten = bytes.clone();
    for byte in overwritten[8192..12288].iter_mut() {
        *byte = 0xFF;
    }
    let too_new = {
        let p = dir.path().join("too-new.sqlite");
        fs::copy(&good, &p).unwrap();
        let conn = Connection::open(&p).unwrap();
        conn.execute(
            "INSERT INTO schema_migrations (version, applied_at) VALUES (?1, 'x')",
            [SCHEMA_VERSION + 1],
        )
        .unwrap();
        p
    };
    let cases: Vec<(PathBuf, &str)> = vec![
        (
            write("text.sqlite", b"this is not a database at all, just text"),
            "not",
        ),
        (write("empty.sqlite", b""), "not"),
        (unrelated, "not"),
        (no_changes, "not"),
        (write("overwritten.sqlite", &overwritten), "damaged"),
        (write("truncated.sqlite", &bytes[..4096 * 3]), "damaged"),
        (too_new, "new"),
        (dir.path().join("missing.sqlite"), "not"),
    ];
    for (file, kind) in cases {
        let error = backup::restore(&mut db, &file, at("2026-12-20 09:30:00")).unwrap_err();
        let matched = matches!(
            (&error, kind),
            (Error::NotABackup, "not")
                | (Error::BackupDamaged, "damaged")
                | (Error::BackupTooNew { .. }, "new")
        );
        assert!(matched, "{file:?}: {error:?}");
        assert_eq!(dump_with_local(&path), before, "{file:?}");
        assert!(
            !dir.path().join("backups").exists(),
            "no safety copy for {file:?}"
        );
    }
}

#[test]
fn a_restore_that_fails_after_the_safety_copy_changes_nothing() {
    let (dir, path, mut db) = setup();
    // No local_settings table, so migration 2 can't run on it.
    let broken = dir.path().join("broken.sqlite");
    version_one_file(&db, &broken);
    Connection::open(&broken)
        .unwrap()
        .execute("DROP TABLE local_settings", [])
        .unwrap();
    assert!(backup::inspect(&broken).is_ok());
    let before = dump_with_local(&path);
    assert!(backup::restore(&mut db, &broken, at("2026-12-20 09:30:00")).is_err());
    assert_eq!(dump_with_local(&path), before);
    assert!(!dir.path().join("newt.db.restoring").exists());
    assert!(!dir.path().join("newt.db.restoring-wal").exists());
    // The database still works.
    let account = Account::new("Still works", type_id(&db, "Cash"), Currency::CAD);
    db.write(|w| w.create_account(&account)).unwrap();
}

#[test]
fn restore_works_while_another_connection_has_the_file_open() {
    let (dir, path, mut db) = setup();
    let file = dir.path().join("b.sqlite");
    backup::write_backup(&db, &file).unwrap();
    let other = Connection::open(&path).unwrap();
    let count = || -> i64 {
        other
            .query_row("SELECT COUNT(*) FROM accounts", [], |r| r.get(0))
            .unwrap()
    };
    assert_eq!(count(), 6);
    add_account_and_edit(&mut db);
    assert_eq!(count(), 7);
    backup::restore(&mut db, &file, at("2026-12-20 09:30:00")).unwrap();
    assert_eq!(count(), 6);
}

#[test]
fn a_database_that_cannot_be_opened_is_restored_from_a_backup() {
    for device_id_readable in [false, true] {
        let (dir, path, db) = setup();
        let good = dir.path().join("good.sqlite");
        backup::write_backup(&db, &good).unwrap();
        let expected = dump(&good);
        let own_id = db.device_id().to_string();
        drop(db);
        if device_id_readable {
            // Written by a newer version: unopenable, but readable.
            let conn = Connection::open(&path).unwrap();
            conn.execute(
                "INSERT INTO schema_migrations (version, applied_at) VALUES (?1, 'x')",
                [SCHEMA_VERSION + 1],
            )
            .unwrap();
            drop(conn);
        } else {
            fs::write(&path, b"garbage garbage garbage").unwrap();
            let _ = fs::remove_file(dir.path().join("newt.db-wal"));
            let _ = fs::remove_file(dir.path().join("newt.db-shm"));
        }
        assert!(Db::open(&path).is_err());
        let broken = fs::read(&path).unwrap();

        let report = backup::restore_unopenable(&path, &good, at("2026-12-20 09:30:00")).unwrap();
        assert_eq!(
            report.safety_copy,
            dir.path()
                .join("backups")
                .join("newt-before-restore-2026-12-20-093000-unreadable.sqlite")
        );
        assert_eq!(fs::read(&report.safety_copy).unwrap(), broken);
        let reopened = Db::open(&path).unwrap();
        assert_eq!(dump(&path), expected);
        if device_id_readable {
            assert_eq!(reopened.device_id(), own_id);
        } else {
            // A new ID; the backup came from this device, so compare to a
            // freshly made one only by shape.
            assert!(!reopened.device_id().is_empty());
        }
        assert!(!dir.path().join("newt.db.restoring").exists());
    }
}

#[test]
fn after_a_restore_new_writes_sort_after_every_restored_change() {
    let (dir, path, mut db) = setup();
    let file = dir.path().join("b.sqlite");
    backup::write_backup(&db, &file).unwrap();
    add_account_and_edit(&mut db);
    backup::restore(&mut db, &file, at("2026-12-20 09:30:00")).unwrap();
    let newest_restored = db.changes().unwrap().last().unwrap().at.clone();
    let account = Account::new("After restore", type_id(&db, "Cash"), Currency::CAD);
    db.write(|w| w.create_account(&account)).unwrap();
    let newest = db.changes().unwrap().last().unwrap().at.clone();
    assert!(newest > newest_restored);
    assert_eq!(Db::open(&path).unwrap().accounts().unwrap().len(), 7);
}

#[test]
fn inspect_counts_live_rows() {
    let (dir, _path, db) = setup();
    let file = dir.path().join("b.sqlite");
    backup::write_backup(&db, &file).unwrap();
    let summary = backup::inspect(&file).unwrap();
    assert_eq!(summary, backup::summary(&db).unwrap());
    // Chequing x2 live entries, broker, house; one entry is soft deleted.
    assert_eq!(summary.entries, 4);
    assert_eq!(summary.checkins, 1);
    assert!(summary.newest_change.is_some());
}

#[test]
fn backups_and_exports_refuse_to_overwrite_the_live_database() {
    let (dir, path, db) = setup();
    let before = dump_with_local(&path);
    for name in ["newt.db", "newt.db-wal", "newt.db-shm", "NEWT.DB"] {
        let target = dir.path().join(name);
        let error = backup::write_backup(&db, &target).unwrap_err();
        assert!(
            matches!(error, Error::Invalid { field: "path", .. }),
            "{name}"
        );
        let error = newt_core::export::write_json(&db, &target, chrono::Utc::now()).unwrap_err();
        assert!(
            matches!(error, Error::Invalid { field: "path", .. }),
            "{name}"
        );
    }
    // A path that reaches the same file another way.
    let sneaky = dir.path().join("backups").join("..").join("newt.db");
    fs::create_dir(dir.path().join("backups")).unwrap();
    assert!(backup::write_backup(&db, &sneaky).is_err());
    assert_eq!(dump_with_local(&path), before);
    assert!(Db::open(&path).is_ok());
}

#[test]
fn safety_copies_made_in_the_same_second_do_not_replace_each_other() {
    let (dir, _path, mut db) = setup();
    let file = dir.path().join("b.sqlite");
    backup::write_backup(&db, &file).unwrap();
    let now = at("2026-12-20 09:30:00");
    let first = backup::restore(&mut db, &file, now).unwrap().safety_copy;
    let second = backup::restore(&mut db, &file, now).unwrap().safety_copy;
    assert_ne!(first, second);
    assert!(first.exists() && second.exists());
    assert!(second.to_string_lossy().ends_with("093000 (2).sqlite"));
}

#[test]
fn a_backup_picked_with_a_write_ahead_log_beside_it_is_restored_whole() {
    let (dir, path, db) = setup();
    drop(db);
    // A copy of a database from when NeWT used a write-ahead log, taken while
    // it was open: the newest change is still only in the log.
    let old = rusqlite::Connection::open(&path).unwrap();
    old.query_row("PRAGMA journal_mode=WAL", [], |_| Ok(()))
        .unwrap();
    old.execute(
        "UPDATE accounts SET deleted_at = '2026-12-20T00:00:00.000Z'
         WHERE id = (SELECT MIN(id) FROM accounts)",
        [],
    )
    .unwrap();
    let picked = dir.path().join("picked.sqlite");
    fs::copy(&path, &picked).unwrap();
    fs::copy(
        dir.path().join("newt.db-wal"),
        dir.path().join("picked.sqlite-wal"),
    )
    .unwrap();
    let summary = backup::inspect(&picked).unwrap();
    assert_eq!(summary.accounts, 5);

    let other_dir = tempfile::tempdir().unwrap();
    let mut other = Db::open(&other_dir.path().join("newt.db")).unwrap();
    backup::restore(&mut other, &picked, at("2026-12-20 09:30:00")).unwrap();
    assert_eq!(other.accounts().unwrap().len(), 5);
}

#[test]
fn an_unopenable_restore_moves_the_old_log_out_of_the_way() {
    let (dir, path, db) = setup();
    let good = dir.path().join("good.sqlite");
    backup::write_backup(&db, &good).unwrap();
    drop(db);
    fs::write(&path, b"garbage garbage garbage").unwrap();
    fs::write(dir.path().join("newt.db-wal"), b"stale log").unwrap();
    let report = backup::restore_unopenable(&path, &good, at("2026-12-20 09:30:00")).unwrap();
    assert!(!dir.path().join("newt.db-wal").exists());
    assert!(!dir.path().join("newt.db-wal.before-restore").exists());
    let log_copy = PathBuf::from(format!("{}-wal", report.safety_copy.display()));
    assert_eq!(fs::read(log_copy).unwrap(), b"stale log");
    assert_eq!(Db::open(&path).unwrap().accounts().unwrap().len(), 6);
    assert!(
        names_in(&dir.path().join("backups"))
            .iter()
            .all(|n| !n.ends_with(".partial"))
    );
}

#[test]
fn only_a_file_that_cannot_be_used_counts_as_unopenable() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("newt.db");
    fs::write(&path, b"garbage garbage garbage").unwrap();
    assert!(backup::is_unusable_file(&Db::open(&path).err().unwrap()));
    // A folder where the file should be is an I/O problem, not a broken file.
    let folder = dir.path().join("folder.db");
    fs::create_dir(&folder).unwrap();
    assert!(!backup::is_unusable_file(&Db::open(&folder).err().unwrap()));
}

#[test]
fn a_pruning_error_clears_on_the_next_hourly_run_that_finds_the_backup_there() {
    let (_dir, _path, mut db) = setup();
    let today = d("2026-12-20");
    backup::run_daily(&mut db, today, at("2026-12-20 09:00:00")).unwrap();
    db.write(|w| w.set_local_setting("backup_last_error", "pruning failed"))
        .unwrap();
    assert_eq!(
        backup::run_daily(&mut db, today, at("2026-12-20 10:00:00")).unwrap(),
        DailyOutcome::AlreadyDone
    );
    assert_eq!(db.local_setting("backup_last_error").unwrap(), None);
}

#[test]
fn choosing_a_folder_leaves_a_user_file_with_the_old_probe_name_alone() {
    let (dir, _path, mut db) = setup();
    let keep = dir.path().join(".newt-write-test");
    fs::write(&keep, b"mine").unwrap();
    backup::set_backup_folder(&mut db, Some(dir.path())).unwrap();
    assert_eq!(fs::read(&keep).unwrap(), b"mine");
}

#[test]
fn a_journal_left_beside_a_replaced_backup_does_not_spoil_the_new_one() {
    let (dir, _path, db) = setup();
    let target = dir.path().join("b.sqlite");
    fs::write(&target, b"old").unwrap();
    let journal = dir.path().join("b.sqlite-journal");
    fs::write(&journal, b"left over").unwrap();
    backup::write_backup(&db, &target).unwrap();
    assert!(!journal.exists());
    assert_eq!(backup::inspect(&target).unwrap().accounts, 6);
    // The copy made beside the database on the way is gone.
    let left = fs::read_dir(dir.path())
        .unwrap()
        .filter(|e| {
            let name = e.as_ref().unwrap().file_name();
            name.to_string_lossy().contains(".copy-")
        })
        .count();
    assert_eq!(left, 0);
}

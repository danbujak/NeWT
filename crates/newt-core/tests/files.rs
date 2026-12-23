//! Spec 021: opening and creating database files. All data is made up.

use newt_core::files;
use newt_core::{Db, Queries};

#[test]
fn a_new_database_has_the_starting_lists_and_is_never_overwritten() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("Mine.db");
    let db = files::create_new(&path).unwrap();
    assert!(!db.account_types().unwrap().is_empty());
    assert!(db.accounts().unwrap().is_empty());
    drop(db);
    let before = std::fs::read(&path).unwrap();
    assert!(files::create_new(&path).is_err());
    assert_eq!(std::fs::read(&path).unwrap(), before);
    // A missing folder is refused rather than made.
    assert!(files::create_new(&dir.path().join("no/such/folder/x.db")).is_err());
}

#[test]
fn open_checks_the_file_first_and_changes_nothing_when_it_refuses() {
    let dir = tempfile::tempdir().unwrap();
    assert!(files::open_existing(&dir.path().join("missing.db")).is_err());

    let text = dir.path().join("notes.db");
    std::fs::write(&text, "hello").unwrap();
    assert!(files::open_existing(&text).is_err());
    assert_eq!(std::fs::read(&text).unwrap(), b"hello");

    // A database from another program (no NeWT tables) is left untouched.
    let other = dir.path().join("other.db");
    {
        let conn = rusqlite::Connection::open(&other).unwrap();
        conn.execute("CREATE TABLE recipes (name TEXT)", [])
            .unwrap();
    }
    let before = std::fs::read(&other).unwrap();
    assert!(files::open_existing(&other).is_err());
    assert_eq!(std::fs::read(&other).unwrap(), before);

    let mine = dir.path().join("mine.db");
    drop(Db::open(&mine).unwrap());
    assert!(files::open_existing(&mine).is_ok());
}

#[test]
fn the_same_file_is_recognised_through_a_different_spelling() {
    let dir = tempfile::tempdir().unwrap();
    let a = dir.path().join("a.db");
    drop(Db::open(&a).unwrap());
    let spelled = dir.path().join(".").join("a.db");
    assert!(files::same_file(&a, &spelled));
    assert!(!files::same_file(&a, &dir.path().join("b.db")));
}

// --- spec 025: name, save as ---------------------------------------------

use newt_core::screens;

fn db_with_account(path: &std::path::Path, name: &str) -> Db {
    let mut db = Db::open(path).unwrap();
    let t = db.account_types().unwrap().remove(0);
    db.write(|w| {
        w.create_account(&newt_core::model::Account::new(
            name,
            t.id,
            newt_core::Currency::CAD,
        ))
    })
    .unwrap();
    db
}

#[test]
fn the_name_is_stored_trimmed_limited_and_clears_to_the_file_name() {
    let dir = tempfile::tempdir().unwrap();
    let mut db = Db::open(&dir.path().join("Family plan.db")).unwrap();
    assert_eq!(screens::display_name(&db).unwrap(), "Family plan");
    assert_eq!(
        screens::database_info(&db, None).unwrap().name,
        "Family plan"
    );

    let before = db.changes().unwrap().len();
    assert_eq!(
        screens::rename_database(&mut db, "  Our money  ").unwrap(),
        "Our money"
    );
    assert_eq!(
        db.setting("database_name").unwrap().as_deref(),
        Some("Our money")
    );
    // A normal logged write.
    assert_eq!(db.changes().unwrap().len(), before + 1);

    let long = "x".repeat(81);
    let error = screens::rename_database(&mut db, &long).unwrap_err();
    assert_eq!(error.field.as_deref(), Some("name"));
    assert_eq!(screens::display_name(&db).unwrap(), "Our money");
    assert_eq!(
        screens::rename_database(&mut db, &"y".repeat(80))
            .unwrap()
            .len(),
        80
    );

    assert_eq!(
        screens::rename_database(&mut db, "   ").unwrap(),
        "Family plan"
    );
    // The name travels with the file.
    drop(db);
    assert_eq!(files::peek_name(&dir.path().join("Family plan.db")), None);
}

#[test]
fn save_as_makes_a_consistent_copy_and_leaves_the_original_alone() {
    let dir = tempfile::tempdir().unwrap();
    let original = dir.path().join("a.db");
    let mut db = db_with_account(&original, "Chequing");
    screens::rename_database(&mut db, "Family").unwrap();
    db.write(|w| w.set_local_setting("backup_last_ok", "2026-12-20T09:30:00"))
        .unwrap();
    db.write(|w| w.set_local_setting("backup_last_error", "disk full"))
        .unwrap();
    db.write(|w| w.set_local_setting("backup_folder", dir.path().to_str().unwrap()))
        .unwrap();
    let before = std::fs::read(&original).unwrap();

    let target = dir.path().join("b.db");
    let copy = files::save_as(&db, &target).unwrap();
    assert_eq!(copy.accounts().unwrap().len(), 1);
    assert_eq!(screens::display_name(&copy).unwrap(), "Family");
    assert_eq!(copy.local_setting("backup_last_ok").unwrap(), None);
    assert_eq!(copy.local_setting("backup_last_error").unwrap(), None);
    assert!(copy.local_setting("backup_folder").unwrap().is_some());
    assert_eq!(copy.device_id(), db.device_id());
    assert_eq!(std::fs::read(&original).unwrap(), before);
    // The original keeps its own status.
    assert!(db.local_setting("backup_last_ok").unwrap().is_some());
    drop(copy);
    assert_eq!(
        files::open_existing(&target)
            .unwrap()
            .accounts()
            .unwrap()
            .len(),
        1
    );
}

#[test]
fn save_as_refuses_an_existing_file_a_missing_folder_and_the_open_file() {
    let dir = tempfile::tempdir().unwrap();
    let original = dir.path().join("a.db");
    let db = db_with_account(&original, "Chequing");
    let other = dir.path().join("other.db");
    std::fs::write(&other, "keep me").unwrap();
    assert!(files::save_as(&db, &other).is_err());
    assert_eq!(std::fs::read(&other).unwrap(), b"keep me");
    assert!(files::save_as(&db, &dir.path().join("no/such/b.db")).is_err());
    assert!(files::save_as(&db, &original).is_err());
    assert_eq!(db.accounts().unwrap().len(), 1);
}

#[test]
fn save_as_refuses_a_target_with_leftover_side_files_and_cleans_up_on_failure() {
    let dir = tempfile::tempdir().unwrap();
    let db = db_with_account(&dir.path().join("a.db"), "Chequing");
    let target = dir.path().join("t.db");
    std::fs::write(dir.path().join("t.db-wal"), "leftover").unwrap();
    assert!(files::save_as(&db, &target).is_err());
    assert!(!target.exists());
    assert_eq!(
        std::fs::read(dir.path().join("t.db-wal")).unwrap(),
        b"leftover"
    );
}

#[test]
fn suggested_paths_are_cleaned_and_inside_the_databases_folder() {
    let dir = tempfile::tempdir().unwrap();
    let path = files::suggested_new_path(dir.path(), "Family 2026/27: plan.db").unwrap();
    assert_eq!(path.parent().unwrap(), dir.path().join("databases"));
    assert_eq!(path.file_name().unwrap(), "Family 2026-27- plan.db");
    assert!(dir.path().join("databases").is_dir());
    let path = files::suggested_new_path(dir.path(), "/etc/x.db").unwrap();
    assert_eq!(path.parent().unwrap(), dir.path().join("databases"));
    let path = files::suggested_new_path(dir.path(), "  ").unwrap();
    assert_eq!(path.file_name().unwrap(), "Untitled.db");
}

#[test]
fn a_database_left_mid_save_opens_with_the_half_save_undone() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("Mine.db");
    drop(files::create_new(&path).unwrap());

    // What a crash leaves: the file partly written, its journal beside it.
    let crashed = dir.path().join("Crashed.db");
    {
        let mut conn = rusqlite::Connection::open(&path).unwrap();
        // A tiny cache, so the save reaches the file before it is committed.
        conn.pragma_update(None, "cache_size", 1).unwrap();
        let tx = conn.transaction().unwrap();
        tx.execute_batch(
            "CREATE TABLE filler (x BLOB);
             INSERT INTO filler VALUES (randomblob(200000));
             DELETE FROM account_types;",
        )
        .unwrap();
        std::fs::copy(&path, &crashed).unwrap();
        std::fs::copy(
            dir.path().join("Mine.db-journal"),
            dir.path().join("Crashed.db-journal"),
        )
        .unwrap();
    }

    let db = files::open_existing(&crashed).unwrap();
    assert!(!db.account_types().unwrap().is_empty());
}

#[test]
fn a_database_from_the_write_ahead_log_days_keeps_what_was_only_in_the_log() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("Old.db");
    drop(files::create_new(&path).unwrap());
    let old = dir.path().join("Copy.db");
    {
        let conn = rusqlite::Connection::open(&path).unwrap();
        let mode: String = conn
            .query_row("PRAGMA journal_mode=WAL", [], |r| r.get(0))
            .unwrap();
        assert_eq!(mode, "wal");
        conn.execute(
            "INSERT INTO settings (key, value) VALUES ('database_name', 'From the log')",
            [],
        )
        .unwrap();
        // The file and its log as an app that stopped without closing leaves them.
        std::fs::copy(&path, &old).unwrap();
        std::fs::copy(
            dir.path().join("Old.db-wal"),
            dir.path().join("Copy.db-wal"),
        )
        .unwrap();
    }

    let db = files::open_existing(&old).unwrap();
    assert_eq!(
        db.setting(files::NAME_SETTING).unwrap().as_deref(),
        Some("From the log")
    );
    assert!(!dir.path().join("Copy.db-wal").exists());
}

#[test]
fn a_database_another_program_is_writing_is_not_called_damaged() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("Mine.db");
    drop(files::create_new(&path).unwrap());
    let other = rusqlite::Connection::open(&path).unwrap();
    other.execute_batch("BEGIN EXCLUSIVE").unwrap();
    let error = files::open_existing(&path).err().expect("locked");
    assert!(error.to_string().contains("locked"), "{error}");
}

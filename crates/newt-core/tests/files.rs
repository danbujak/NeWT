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

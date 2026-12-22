//! Spec 025: the recent databases list. All names are made up.

use std::path::Path;

use newt_core::Db;
use newt_core::recent;

fn touch(dir: &Path, name: &str) -> std::path::PathBuf {
    let path = dir.join(name);
    drop(Db::open(&path).unwrap());
    path
}

#[test]
fn newest_first_moved_to_the_top_and_capped_at_ten() {
    let dir = tempfile::tempdir().unwrap();
    let a = touch(dir.path(), "a.db");
    let b = touch(dir.path(), "b.db");
    recent::push(dir.path(), &a, "A").unwrap();
    recent::push(dir.path(), &b, "B").unwrap();
    let names: Vec<_> = recent::list(dir.path())
        .into_iter()
        .map(|e| e.name)
        .collect();
    assert_eq!(names, ["B", "A"]);
    recent::push(dir.path(), &a, "A again").unwrap();
    let list = recent::list(dir.path());
    assert_eq!((list[0].name.as_str(), list.len()), ("A again", 2));

    for i in 0..12 {
        recent::push(dir.path(), &dir.path().join(format!("f{i}.db")), "F").unwrap();
    }
    let list = recent::list(dir.path());
    assert_eq!(list.len(), recent::MAX);
    assert!(list[0].path.ends_with("f11.db"));
}

#[test]
fn missing_files_are_flagged_and_can_be_removed_and_renamed() {
    let dir = tempfile::tempdir().unwrap();
    let a = touch(dir.path(), "a.db");
    let gone = dir.path().join("gone.db");
    recent::push(dir.path(), &a, "A").unwrap();
    recent::push(dir.path(), &gone, "Gone").unwrap();
    let list = recent::list(dir.path());
    assert!(!list[0].exists && list[1].exists);
    recent::rename(dir.path(), &a, "Renamed").unwrap();
    assert_eq!(recent::list(dir.path())[1].name, "Renamed");
    recent::remove(dir.path(), &gone).unwrap();
    assert_eq!(recent::list(dir.path()).len(), 1);
    assert!(a.exists());
}

#[test]
fn the_open_state_is_remembered() {
    let dir = tempfile::tempdir().unwrap();
    let a = touch(dir.path(), "a.db");
    assert_eq!(recent::last_open(dir.path()), None);
    recent::push(dir.path(), &a, "A").unwrap();
    recent::set_open(dir.path(), Some(&a)).unwrap();
    assert_eq!(recent::last_open(dir.path()), Some(a.display().to_string()));
    recent::set_open(dir.path(), None).unwrap();
    assert_eq!(recent::last_open(dir.path()), None);
    assert_eq!(recent::list(dir.path()).len(), 1);
}

#[test]
fn seeding_uses_last_database_then_newt_db_once() {
    let dir = tempfile::tempdir().unwrap();
    touch(dir.path(), "newt.db");
    let other = touch(dir.path(), "Other.db");
    std::fs::write(
        dir.path().join(recent::LEGACY_LAST_FILE),
        other.to_str().unwrap(),
    )
    .unwrap();
    recent::seed(dir.path()).unwrap();
    let list = recent::list(dir.path());
    assert_eq!(list.len(), 2);
    assert!(list[0].path.ends_with("Other.db") && list[1].path.ends_with("newt.db"));
    assert!(recent::last_open(dir.path()).is_some());
    assert!(!dir.path().join(recent::LEGACY_LAST_FILE).exists());
    // Only once: removing an entry sticks across a second seed.
    recent::remove(dir.path(), &other).unwrap();
    recent::seed(dir.path()).unwrap();
    assert_eq!(recent::list(dir.path()).len(), 1);
}

#[test]
fn seeding_from_newt_db_alone_and_a_fresh_install() {
    let dir = tempfile::tempdir().unwrap();
    touch(dir.path(), "newt.db");
    recent::seed(dir.path()).unwrap();
    assert_eq!(recent::list(dir.path()).len(), 1);
    assert!(recent::last_open(dir.path()).is_some());

    let fresh = tempfile::tempdir().unwrap();
    recent::seed(fresh.path()).unwrap();
    assert!(recent::list(fresh.path()).is_empty());
    assert_eq!(recent::last_open(fresh.path()), None);
    assert!(!fresh.path().join("newt.db").exists());
}

#[test]
fn a_damaged_list_file_is_an_empty_list() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join(recent::FILE), "not json").unwrap();
    assert!(recent::list(dir.path()).is_empty());
    let a = touch(dir.path(), "a.db");
    recent::push(dir.path(), &a, "A").unwrap();
    assert_eq!(recent::list(dir.path()).len(), 1);
}

#[test]
fn a_missing_app_data_folder_is_made_when_saving() {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("not/yet/made");
    let a = touch(dir.path(), "a.db");
    recent::push(&folder, &a, "A").unwrap();
    recent::set_open(&folder, Some(&a)).unwrap();
    assert_eq!(recent::list(&folder).len(), 1);
    // A fresh install seeds to an empty list, in a folder that doesn't exist yet.
    recent::seed(&dir.path().join("fresh/data")).unwrap();
}

#[test]
fn removing_the_open_entry_keeps_what_was_open_unless_it_is_gone() {
    let dir = tempfile::tempdir().unwrap();
    let a = touch(dir.path(), "a.db");
    let b = touch(dir.path(), "b.db");
    recent::push(dir.path(), &a, "A").unwrap();
    recent::push(dir.path(), &b, "B").unwrap();
    recent::set_open(dir.path(), Some(&b)).unwrap();
    // B is still open: forgetting it doesn't make the next start open A.
    recent::remove(dir.path(), &b).unwrap();
    assert_eq!(recent::last_open(dir.path()), Some(b.display().to_string()));
    // A missing file that was open is forgotten completely.
    std::fs::remove_file(&b).unwrap();
    recent::remove(dir.path(), &b).unwrap();
    assert_eq!(recent::last_open(dir.path()), None);
}

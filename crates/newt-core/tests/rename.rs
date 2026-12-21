//! Spec 016: bulk account renames. All data is made up.

mod support;

use newt_core::Queries;
use newt_core::rename::{Rename, RenameFile, rename_accounts};
use support::fixture::*;

fn r(from: &str, to: &str) -> Rename {
    Rename {
        from: from.into(),
        to: to.into(),
        institution: None,
        number_hint: None,
    }
}

#[test]
fn a_rename_keeps_the_account_and_writes_one_logged_change() {
    let mut f = fixture();
    let before = f.db.changes().unwrap().len();
    let report =
        f.db.write(|w| rename_accounts(w, &[r("Chequing", "Everyday")]))
            .unwrap();
    assert_eq!((report.renamed, report.unchanged), (1, 0));
    let a =
        f.db.accounts()
            .unwrap()
            .into_iter()
            .find(|a| a.id == f.chequing.id)
            .unwrap();
    assert_eq!(a.name, "Everyday");
    assert_eq!(f.db.changes().unwrap().len() - before, 1);
    // Again: already renamed, nothing written.
    let report =
        f.db.write(|w| rename_accounts(w, &[r("Chequing", "Everyday")]))
            .unwrap();
    assert_eq!((report.renamed, report.unchanged), (0, 1));
    assert_eq!(f.db.changes().unwrap().len() - before, 1);
}

#[test]
fn a_bad_rename_writes_nothing() {
    let mut f = fixture();
    let before = f.db.changes().unwrap().len();
    let err =
        f.db.write(|w| rename_accounts(w, &[r("Chequing", "Everyday"), r("Nope", "X")]))
            .unwrap_err()
            .to_string();
    assert!(err.contains("no account is named \"Nope\""), "{err}");
    assert_eq!(f.db.changes().unwrap().len(), before);
}

#[test]
fn shared_names_need_an_institution_or_digits() {
    let mut f = fixture();
    let cash = type_id(&f.db, "Cash");
    let mut other = newt_core::model::Account::new("Chequing", cash, newt_core::Currency::CAD);
    other.number_hint = Some("9605".into());
    f.db.write(|w| w.create_account(&other)).unwrap();
    let err =
        f.db.write(|w| rename_accounts(w, &[r("Chequing", "Savings")]))
            .unwrap_err()
            .to_string();
    assert!(err.contains("more than one"), "{err}");
    let mut pick = r("Chequing", "Savings");
    pick.number_hint = Some("9605".into());
    f.db.write(|w| rename_accounts(w, &[pick])).unwrap();
    let names: Vec<String> =
        f.db.accounts()
            .unwrap()
            .into_iter()
            .map(|a| a.name)
            .collect();
    assert!(names.contains(&"Savings".to_string()) && names.contains(&"Chequing".to_string()));
}

#[test]
fn the_file_is_checked() {
    let ok = RenameFile::parse("[[rename]]\nfrom = \"A\"\nto = \"B\"\nnumber_hint = \"1234\"\n")
        .unwrap();
    assert_eq!(ok.renames.len(), 1);
    assert!(RenameFile::parse("[[rename]]\nfrom = \"A\"\n").is_err());
    assert!(RenameFile::parse("surprise = 1\n").is_err());
}

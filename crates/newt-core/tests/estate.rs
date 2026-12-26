//! Spec 042: beneficiaries and the estate summary. All data is made up.

mod support;

use newt_core::Currency;
use newt_core::beneficiaries::all_beneficiaries;
use newt_core::estate;
use newt_core::screens::*;
use rust_decimal::dec;
use support::fixture::*;

fn typed(name: &str, relationship: &str, percent: &str) -> BeneficiaryInput {
    BeneficiaryInput {
        name: name.into(),
        relationship: relationship.into(),
        percent: percent.into(),
    }
}

fn save(f: &mut Fixture, list: Vec<BeneficiaryInput>) -> Result<String, ScreenError> {
    let id = f.chequing.id.to_string();
    let mut input = account_form(&f.db, Some(&id)).unwrap();
    input.beneficiaries = list;
    save_account(&mut f.db, &input)
}

fn stored(f: &Fixture) -> Vec<BeneficiaryInput> {
    account_form(&f.db, Some(&f.chequing.id.to_string()))
        .unwrap()
        .beneficiaries
}

#[test]
fn the_form_saves_changes_and_removes_beneficiaries_in_order() {
    let mut f = fixture();
    let both = vec![
        typed("Alex Example", "Spouse", "60"),
        typed("Sam Example", "Child", "33.5"),
    ];
    save(&mut f, both.clone()).unwrap();
    assert_eq!(stored(&f), both);

    // A wholly empty row is dropped, and a removed one is gone.
    save(
        &mut f,
        vec![typed(" Sam Example ", "Child", "100 %"), typed("", " ", "")],
    )
    .unwrap();
    assert_eq!(stored(&f), [typed("Sam Example", "Child", "100")]);
    let detail = account_detail(&f.db, &f.chequing.id.to_string(), CAD, today_date()).unwrap();
    assert_eq!(detail.beneficiaries, stored(&f));

    save(&mut f, vec![]).unwrap();
    assert!(all_beneficiaries(&f.db).unwrap().is_empty());
}

#[test]
fn a_bad_beneficiary_is_refused_and_nothing_is_saved() {
    let mut f = fixture();
    for (list, message) in [
        (vec![typed("", "Spouse", "50")], "needs a name"),
        (vec![typed("Alex", "", "50")], "needs a relationship"),
        (vec![typed("Alex", "Spouse", "")], "needs a percentage"),
        (vec![typed("Alex", "Spouse", "0")], "more than 0"),
        (vec![typed("Alex", "Spouse", "101")], "at most 100"),
        (
            vec![typed("Alex", "Spouse", "60"), typed("Sam", "Child", "41")],
            "more than 100",
        ),
    ] {
        let error = save(&mut f, list).unwrap_err();
        assert_eq!(error.field.as_deref(), Some("beneficiaries"));
        assert!(error.message.contains(message), "{}", error.message);
    }
    assert!(all_beneficiaries(&f.db).unwrap().is_empty());
}

#[test]
fn deleting_an_account_deletes_its_beneficiaries() {
    let mut f = fixture();
    save(&mut f, vec![typed("Alex Example", "Spouse", "100")]).unwrap();
    delete_account(&mut f.db, &f.chequing.id.to_string()).unwrap();
    assert!(all_beneficiaries(&f.db).unwrap().is_empty());
}

#[test]
fn the_summary_lists_open_accounts_by_institution() {
    let mut f = fixture();
    save(&mut f, vec![typed("Alex Example", "Spouse", "100")]).unwrap();
    let summary = estate::summary(&f.db, today_date(), Currency::CAD).unwrap();
    let names: Vec<&str> = summary
        .institutions
        .iter()
        .map(|i| i.name.as_str())
        .collect();
    assert_eq!(names, ["Example Bank", "Example Broker", "Other"]);
    // The closed account is left out.
    assert!(
        summary
            .institutions
            .iter()
            .flat_map(|i| &i.accounts)
            .all(|a| a.name != "Old savings")
    );
    let chequing = &summary.institutions[0].accounts[0];
    assert_eq!(chequing.value.map(|v| v.amount), Some(dec!(1000)));
    assert_eq!(chequing.beneficiaries.len(), 1);
    assert_eq!(
        summary.net_worth.amount,
        summary.assets.amount - summary.debts.amount
    );
}

#[test]
fn the_export_writes_a_pdf_and_refuses_a_missing_rate() {
    let f = fixture();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("summary.pdf");
    let text = path.to_str().unwrap();
    export_estate_summary(&f.db, text, CAD, today_date()).unwrap();
    assert!(std::fs::read(&path).unwrap().starts_with(b"%PDF-"));

    let missing = export_estate_summary(&f.db, text, "EUR", today_date()).unwrap_err();
    assert!(missing.message.contains("EUR"), "{}", missing.message);
}

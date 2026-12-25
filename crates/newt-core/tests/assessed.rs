//! Spec 038: assessed values of property. All data is made up.

mod support;

use newt_core::model::*;
use newt_core::screens::*;
use newt_core::{Ownership, Queries};
use rust_decimal::dec;
use support::fixture::*;

fn card(f: &Fixture) -> Option<AssessedCard> {
    let id = f.house.id.to_string();
    account_detail(&f.db, &id, CAD, today_date())
        .unwrap()
        .assessed
}

/// Puts a half-owned mortgage of 200,000 in a group with the house.
fn add_mortgage(f: &mut Fixture) {
    let mut house = f.house.clone();
    let mortgage_type = type_id(&f.db, "Mortgage");
    f.db.write(|w| {
        let group = AccountGroup {
            id: newt_core::ids::AccountGroupId::new(),
            name: "12 Main St.".into(),
            notes: None,
        };
        w.create_group(&group)?;
        house.group_id = Some(group.id);
        w.update_account(&house)?;
        let mut mortgage = Account::new("12 Main St. mortgage", mortgage_type, house.currency);
        mortgage.group_id = Some(group.id);
        w.create_account(&mortgage)?;
        let mut owed = Entry::new(
            &mortgage,
            d("2026-09-30"),
            vec![EntryPart::new(PartKind::Other, cad(dec!(200000)))],
        );
        owed.ownership = Ownership::new(dec!(0.5)).unwrap();
        w.save_entry(&owed)
    })
    .unwrap();
}

#[test]
fn only_a_property_has_the_card() {
    let f = fixture();
    assert!(card(&f).is_some());
    let id = f.chequing.id.to_string();
    let detail = account_detail(&f.db, &id, CAD, today_date()).unwrap();
    assert!(detail.assessed.is_none());
}

#[test]
fn books_loan_equity_and_the_share_of_assessed() {
    let mut f = fixture();
    add_mortgage(&mut f);
    let id = f.house.id.to_string();
    set_assessed_target(&mut f.db, "90%").unwrap();
    save_assessment(&mut f.db, &id, "2025-07-01", "$ 700,000", today_date()).unwrap();
    save_assessment(&mut f.db, &id, "2026-07-01", "750,000", today_date()).unwrap();

    let c = card(&f).unwrap();
    assert_eq!(c.books.unwrap().text, "600,000.00");
    assert_eq!(c.loan.unwrap().text, "200,000.00");
    assert_eq!(c.equity.unwrap().text, "400,000.00");
    assert_eq!(c.assessed.unwrap().text, "750,000.00");
    assert_eq!(c.assessed_on.as_deref(), Some("2026-07-01"));
    let compared = c.compared.unwrap();
    assert_eq!(compared.percent, "80");
    assert_eq!(
        compared.against_target.as_deref(),
        Some("10 points under target")
    );
    let dates: Vec<&str> = c.history.iter().map(|h| h.date.as_str()).collect();
    assert_eq!(dates, ["2026-07-01", "2025-07-01"]);
    // One property: no totals.
    assert!(c.all.is_none());
}

#[test]
fn saving_the_same_date_replaces_and_delete_removes() {
    let mut f = fixture();
    let id = f.house.id.to_string();
    save_assessment(&mut f.db, &id, "2026-07-01", "700000", today_date()).unwrap();
    save_assessment(&mut f.db, &id, "2026-07-01", "800000", today_date()).unwrap();
    let history = card(&f).unwrap().history;
    assert_eq!(history.len(), 1);
    assert_eq!(history[0].value.text, "800,000.00");
    delete_assessment(&mut f.db, &history[0].id).unwrap();
    let c = card(&f).unwrap();
    assert!(c.history.is_empty());
    assert!(c.assessed.is_none() && c.compared.is_none());
}

#[test]
fn an_assessed_value_never_changes_net_worth() {
    let mut f = fixture();
    let before = snapshot_check(&f.db, TODAY, &[], today_date(), CAD).unwrap();
    let id = f.house.id.to_string();
    save_assessment(&mut f.db, &id, "2026-07-01", "999999", today_date()).unwrap();
    let after = snapshot_check(&f.db, TODAY, &[], today_date(), CAD).unwrap();
    assert_eq!(before.net_worth, after.net_worth);
}

#[test]
fn two_assessed_properties_total_at_your_share() {
    let mut f = fixture();
    add_mortgage(&mut f);
    let property = type_id(&f.db, "Property");
    let cottage = Account::new("34 Lake Rd.", property, f.house.currency);
    f.db.write(|w| {
        w.create_account(&cottage)?;
        w.save_entry(&Entry::new(
            &cottage,
            d("2026-09-30"),
            vec![EntryPart::new(PartKind::Other, cad(dec!(300000)))],
        ))
    })
    .unwrap();
    let house = f.house.id.to_string();
    save_assessment(&mut f.db, &house, "2026-07-01", "750000", today_date()).unwrap();
    save_assessment(
        &mut f.db,
        &cottage.id.to_string(),
        "2026-07-01",
        "400000",
        today_date(),
    )
    .unwrap();

    let all = card(&f).unwrap().all.unwrap();
    // Half of the house and all of the cottage.
    assert_eq!(all.books.text, "600,000.00");
    assert_eq!(all.loan.text, "100,000.00");
    assert_eq!(all.equity.text, "500,000.00");
    assert_eq!(all.assessed.text, "775,000.00");
    assert_eq!(all.compared.percent, "77.4");
    assert_eq!(all.compared.against_target, None);
}

#[test]
fn bad_figures_are_refused_beside_their_field() {
    let mut f = fixture();
    let id = f.house.id.to_string();
    let field = |e: ScreenError| e.field;
    let none = save_assessment(&mut f.db, &id, "2026-07-01", "0", today_date()).unwrap_err();
    assert_eq!(field(none).as_deref(), Some("value"));
    let date = save_assessment(&mut f.db, &id, "July", "5", today_date()).unwrap_err();
    assert_eq!(field(date).as_deref(), Some("date"));
    let later = save_assessment(&mut f.db, &id, "2027-07-01", "5", today_date()).unwrap_err();
    assert_eq!(field(later).as_deref(), Some("date"));
    let target = set_assessed_target(&mut f.db, "-5").unwrap_err();
    assert_eq!(field(target).as_deref(), Some("target"));
    assert_eq!(f.db.setting("assessed_target").unwrap(), None);
}

#[test]
fn deleting_the_account_takes_its_values_with_it() {
    let mut f = fixture();
    let id = f.house.id.to_string();
    save_assessment(&mut f.db, &id, "2026-07-01", "700000", today_date()).unwrap();
    let house = f.house.id;
    f.db.write(|w| w.delete_account(house)).unwrap();
    assert!(
        newt_core::assessments::all_assessments(&f.db)
            .unwrap()
            .is_empty()
    );
}

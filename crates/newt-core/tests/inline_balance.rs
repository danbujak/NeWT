//! Spec 026: updating one balance from the Accounts list. All data is made up.

mod support;

use newt_core::Currency;
use newt_core::Queries;
use newt_core::model::*;
use newt_core::screens::*;
use rust_decimal::dec;
use support::fixture::*;

fn save(f: &mut Fixture, account: &Account, amount: &str) -> Result<InlineSaved, ScreenError> {
    save_inline_balance(
        &mut f.db,
        &account.id.to_string(),
        amount,
        today_date(),
        CAD,
    )
}

fn today_entry(f: &Fixture, account: &Account) -> Option<Entry> {
    f.db.entry_on(account.id, today_date()).unwrap()
}

fn overview(f: &Fixture, as_of: &str) -> AccountsOverview {
    accounts_overview_on(
        &f.db,
        d(as_of),
        today_date(),
        CAD,
        Grouping::TypeInstitution,
        false,
    )
    .unwrap()
}

fn find(o: &AccountsOverview, name: &str) -> AccountRow {
    o.sections
        .iter()
        .flat_map(|s| s.subsections.iter())
        .flat_map(|s| s.accounts.iter())
        .find(|a| a.name == name)
        .unwrap()
        .clone()
}

#[test]
fn a_new_balance_is_saved_dated_today_with_no_checkin_and_undo_removes_it() {
    let mut f = fixture();
    let chequing = f.chequing.clone();
    let saved = save(&mut f, &chequing, "1,250.50").unwrap();
    assert!(saved.saved);
    let e = today_entry(&f, &chequing).unwrap();
    assert_eq!(e.parts.len(), 1);
    assert_eq!(e.parts[0].value, cad(dec!(1250.50)));
    assert_eq!(e.parts[0].kind, PartKind::Cash);
    assert!(e.checkin_id.is_none());

    undo_inline_balance(&mut f.db, saved.undo.as_ref().unwrap()).unwrap();
    assert!(today_entry(&f, &chequing).is_none());
}

#[test]
fn a_save_keeps_the_latest_entrys_ownership_and_book_value() {
    let mut f = fixture();
    let house = f.house.clone();
    save(&mut f, &house, "650000").unwrap();
    let e = today_entry(&f, &house).unwrap();
    assert_eq!(e.parts[0].value, cad(dec!(650000)));
    assert_eq!(e.parts[0].kind, PartKind::Other);
    assert_eq!(e.ownership.value(), dec!(0.5));
    assert_eq!(e.book_value, Some(dec!(400000)));
}

#[test]
fn a_same_day_entry_is_updated_keeping_its_id_and_notes_and_undo_restores_it() {
    let mut f = fixture();
    let chequing = f.chequing.clone();
    save(&mut f, &chequing, "1100").unwrap();
    let mut first = today_entry(&f, &chequing).unwrap();
    first.notes = Some("Made-up note".into());
    f.db.write(|w| w.save_entry(&first)).unwrap();

    let saved = save(&mut f, &chequing, "1200").unwrap();
    let after = today_entry(&f, &chequing).unwrap();
    assert_eq!(after.id, first.id);
    assert_eq!(after.notes.as_deref(), Some("Made-up note"));
    assert_eq!(after.parts[0].value, cad(dec!(1200)));

    undo_inline_balance(&mut f.db, saved.undo.as_ref().unwrap()).unwrap();
    let back = today_entry(&f, &chequing).unwrap();
    assert_eq!(back.id, first.id);
    assert_eq!(back.parts[0].value, cad(dec!(1100)));
    assert_eq!(back.notes.as_deref(), Some("Made-up note"));
}

#[test]
fn an_untouched_amount_on_a_stale_account_saves_balance_unchanged() {
    let mut f = fixture();
    let chequing = f.chequing.clone();
    let saved = save(&mut f, &chequing, "1000").unwrap();
    assert!(saved.saved);
    let e = today_entry(&f, &chequing).unwrap();
    assert_eq!(e.parts[0].value, cad(dec!(1000)));
    assert!(e.checkin_id.is_none());

    // Now it is updated since the last snapshot: the same amount does nothing.
    let before = f.db.changes().unwrap().len();
    let again = save(&mut f, &chequing, "1000").unwrap();
    assert!(!again.saved);
    assert!(again.undo.is_none());
    assert_eq!(f.db.changes().unwrap().len(), before);
}

#[test]
fn an_account_with_no_entry_takes_a_first_entry_including_zero() {
    let mut f = fixture();
    let visa =
        f.db.accounts()
            .unwrap()
            .into_iter()
            .find(|a| a.name == "Visa")
            .unwrap();
    let saved = save(&mut f, &visa, "0").unwrap();
    assert!(saved.saved);
    let e = today_entry(&f, &visa).unwrap();
    assert_eq!(e.parts[0].value, cad(dec!(0)));
}

#[test]
fn refused_saves_write_nothing() {
    let mut f = fixture();
    let before = f.db.changes().unwrap().len();
    let (broker, old, chequing) = (f.broker.clone(), f.old.clone(), f.chequing.clone());

    let err = save(&mut f, &broker, "5").unwrap_err();
    assert!(err.message.contains("several balances or holdings"));
    assert!(save(&mut f, &old, "5").is_err());
    let err = save(&mut f, &chequing, "abc").unwrap_err();
    assert_eq!(err.field.as_deref(), Some("amount"));
    let err = save(&mut f, &chequing, "").unwrap_err();
    assert_eq!(err.field.as_deref(), Some("amount"));
    assert_eq!(f.db.changes().unwrap().len(), before);
}

#[test]
fn the_list_says_which_accounts_a_box_can_edit_and_which_updated_today() {
    let mut f = fixture();
    let o = overview(&f, TODAY);
    let chequing = find(&o, "Chequing");
    assert!(chequing.inline_editable);
    assert_eq!(chequing.edit_amount.as_deref(), Some("1000"));
    assert!(!chequing.updated_today);
    let broker = find(&o, "Brokerage");
    assert!(!broker.inline_editable);
    assert_eq!(broker.edit_amount, None);
    let visa = find(&o, "Visa");
    assert!(visa.inline_editable);
    assert_eq!(visa.edit_amount, None);

    let chequing_account = f.chequing.clone();
    save(&mut f, &chequing_account, "1300").unwrap();
    let o = overview(&f, TODAY);
    assert!(find(&o, "Chequing").updated_today);
    assert_eq!(find(&o, "Chequing").edit_amount.as_deref(), Some("1300"));
    // The day before today, the same entry isn't dated "today".
    let o = overview(&f, "2026-12-19");
    assert!(!find(&o, "Chequing").updated_today);
}

#[test]
fn updated_this_week_reaches_back_seven_days() {
    let mut f = fixture();
    let chequing = f.chequing.clone();
    save(&mut f, &chequing, "1300").unwrap();
    for (days_later, today, week) in [
        (0, true, true),
        (1, false, true),
        (7, false, true),
        (8, false, false),
    ] {
        let later = today_date() + chrono::Days::new(days_later);
        let o = accounts_overview_on(&f.db, later, later, CAD, Grouping::TypeInstitution, false)
            .unwrap();
        let row = find(&o, "Chequing");
        assert_eq!(
            (row.updated_today, row.updated_this_week),
            (today, week),
            "{days_later} days later"
        );
    }
}

#[test]
fn a_single_part_in_another_currency_gets_an_empty_box_that_saves_the_accounts_currency() {
    let mut f = fixture();
    let chequing = f.chequing.clone();
    let mut e = Entry::new(
        &chequing,
        today_date(),
        vec![EntryPart::new(PartKind::Cash, usd(dec!(10)))],
    );
    e.checkin_id = None;
    f.db.write(|w| w.save_entry(&e)).unwrap();
    let row = find(&overview(&f, TODAY), "Chequing");
    assert!(row.inline_editable);
    assert_eq!(row.edit_amount, None);
    // The same number is still a new balance: it is in another currency.
    assert!(save(&mut f, &chequing, "10").unwrap().saved);
    let stored = f.db.entry_on(chequing.id, today_date()).unwrap().unwrap();
    assert_eq!(stored.parts[0].value.currency, Currency::CAD);
    assert_eq!(stored.parts[0].value.amount, dec!(10));
}

#[test]
fn a_zero_in_another_currency_fills_the_box_and_saves_as_the_accounts() {
    let mut f = fixture();
    let chequing = f.chequing.clone();
    let e = Entry::new(
        &chequing,
        today_date(),
        vec![EntryPart::new(PartKind::Cash, usd(dec!(0)))],
    );
    f.db.write(|w| w.save_entry(&e)).unwrap();
    let row = find(&overview(&f, TODAY), "Chequing");
    assert_eq!(row.edit_amount.as_deref(), Some("0"));
    assert!(save(&mut f, &chequing, "0").unwrap().saved);
    let stored = f.db.entry_on(chequing.id, today_date()).unwrap().unwrap();
    assert_eq!(stored.parts[0].value.currency, Currency::CAD);
}

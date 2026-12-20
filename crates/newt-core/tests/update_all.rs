//! Spec 010: Update all. Reading the screen, checking and saving a row,
//! undoing it, and the rate box. All data is made up, and no test uses the
//! internet.

mod support;

use newt_core::fx::{FetchError, RateSource};
use newt_core::model::*;
use newt_core::screens::*;
use newt_core::{Currency, Db, Queries};
use rust_decimal::dec;
use support::fixture::*;

fn screen(f: &Fixture, date: &str) -> UpdateAllScreen {
    update_all_screen(&f.db, date, today_date(), CAD).unwrap()
}

fn row(f: &Fixture, date: &str, name: &str) -> UpdateRow {
    screen(f, date)
        .sections
        .into_iter()
        .flat_map(|s| s.accounts)
        .find(|r| r.name == name)
        .unwrap()
}

fn no_rate() -> RateBox {
    RateBox::default()
}

fn typed(rate: &str, for_date: &str) -> RateBox {
    RateBox {
        rate: rate.into(),
        typed: true,
        for_date: for_date.into(),
        ..RateBox::default()
    }
}

fn check(f: &Fixture, date: &str, input: &RowInput, rate: &RateBox) -> RowCheck {
    check_update_row(&f.db, date, input, rate, today_date(), CAD).unwrap()
}

fn save(
    f: &mut Fixture,
    date: &str,
    input: &RowInput,
    rate: &RateBox,
) -> Result<RowSaved, ScreenError> {
    save_update_row(&mut f.db, date, input, rate, today_date(), CAD)
}

fn fields(errors: &[ScreenError]) -> Vec<String> {
    errors
        .iter()
        .map(|e| e.field.clone().unwrap_or_default())
        .collect()
}

fn part(kind: &str, currency: &str, amount: &str, added: bool) -> RowPart {
    RowPart {
        kind: kind.into(),
        currency: currency.into(),
        amount: amount.into(),
        added,
    }
}

// ---------------------------------------------------------------------------
// The screen.

/// Gives the fixture's chequing account the last 4 digits "1234".
fn set_hint(f: &mut Fixture) {
    f.chequing.number_hint = Some("1234".into());
    let account = f.chequing.clone();
    f.db.write(|w| w.update_account(&account)).unwrap();
}

#[test]
fn the_screen_lists_open_accounts_from_their_latest_entry() {
    let mut f = fixture();
    set_hint(&mut f);
    let s = screen(&f, TODAY);
    assert_eq!(s.date, TODAY);
    assert_eq!(s.display_currency, CAD);

    let types: Vec<&str> = s.sections.iter().map(|t| t.type_name.as_str()).collect();
    assert_eq!(types, ["Cash", "Investment", "Property", "Credit card"]);
    let rows: Vec<&UpdateRow> = s.sections.iter().flat_map(|t| &t.accounts).collect();
    let names: Vec<&str> = rows.iter().map(|r| r.name.as_str()).collect();
    assert_eq!(names, ["Chequing", "Brokerage", "12 Main St.", "Visa"]);
    assert_eq!(rows[0].number_hint.as_deref(), Some("1234"));
    assert_eq!(rows[1].number_hint, None);

    let starts: Vec<Vec<(&str, &str, &str)>> = rows
        .iter()
        .map(|r| {
            r.start
                .parts
                .iter()
                .map(|p| (p.kind.as_str(), p.currency.as_str(), p.amount.as_str()))
                .collect()
        })
        .collect();
    assert_eq!(
        starts,
        vec![
            vec![("cash", "CAD", "1000")],
            vec![("cash", "USD", "100"), ("invested", "USD", "900")],
            vec![("other", "CAD", "600000")],
            // No entry yet: one part of the type's default kind, at 0.
            vec![("other", "CAD", "0")],
        ]
    );
    assert_eq!(rows[0].start.ownership, "100");
    assert_eq!(rows[2].start.ownership, "50");
    assert_eq!(rows[2].start.book_value, "400000");
    assert!(rows[2].show_ownership && rows[2].show_book_value);
    assert!(!rows[0].show_ownership && !rows[0].show_book_value);
    assert_eq!(rows[0].last_balance.as_ref().unwrap().text, "1,000.00");
    assert_eq!(rows[0].last_on.as_deref(), Some("2026-09-30"));
    // 100 + 900 USD in the account's own currency.
    assert_eq!(rows[1].last_balance.as_ref().unwrap().text, "1,000.00");
    assert!(rows[3].last_balance.is_none() && rows[3].last_on.is_none());
    // The closed account is left out.
    assert!(rows.iter().all(|r| r.name != "Old savings"));

    assert_eq!(s.summary.net_worth.as_ref().unwrap().text, "302,300.00");
    assert_eq!(s.summary.last_snapshot.as_deref(), Some("2026-09-30"));
    assert_eq!(s.summary.change.as_ref().unwrap().text, "0.00");
}

#[test]
fn a_date_before_an_entry_shows_the_earlier_entry_or_none() {
    let mut f = fixture();
    f.db.write(|w| {
        let e = Entry::new(
            &f.chequing,
            d("2026-06-01"),
            vec![EntryPart::new(PartKind::Cash, cad(dec!(500)))],
        );
        w.save_entry(&e)?;
        Ok(())
    })
    .unwrap();
    let june = row(&f, "2026-07-01", "Chequing");
    assert_eq!(june.last_on.as_deref(), Some("2026-06-01"));
    assert_eq!(june.start.parts[0].amount, "500");

    let before = row(&f, "2026-05-01", "Chequing");
    assert_eq!(before.last_on, None);
    assert_eq!(before.start.parts[0].amount, "0");
    assert!(before.stale);
}

#[test]
fn entries_after_the_last_snapshot_count_as_updated() {
    let mut f = fixture();
    let s = screen(&f, TODAY);
    // The entries made on the snapshot's own date don't count.
    assert_eq!((s.summary.updated, s.summary.total), (0, 4));
    assert!(s.sections.iter().flat_map(|t| &t.accounts).all(|r| r.stale));

    f.db.write(|w| {
        let e = Entry::new(
            &f.chequing,
            d("2026-10-15"),
            vec![EntryPart::new(PartKind::Cash, cad(dec!(1100)))],
        );
        w.save_entry(&e)?;
        Ok(())
    })
    .unwrap();
    let s = screen(&f, TODAY);
    assert_eq!((s.summary.updated, s.summary.total), (1, 4));
    assert!(!row(&f, TODAY, "Chequing").stale);
    assert!(row(&f, TODAY, "Brokerage").stale);

    // A snapshot on the screen date doesn't make the entries since the
    // previous one look old.
    f.db.write(|w| {
        w.create_checkin(&Checkin::new(today_date()))?;
        Ok(())
    })
    .unwrap();
    let s = screen(&f, TODAY);
    assert!(s.summary.snapshot_on_date);
    assert_eq!(s.summary.last_snapshot.as_deref(), Some("2026-09-30"));
    assert_eq!(s.summary.updated, 1);
}

#[test]
fn a_date_after_today_is_refused_everywhere() {
    let mut f = fixture();
    let err = update_all_screen(&f.db, "2026-12-21", today_date(), CAD).unwrap_err();
    assert_eq!(err.field.as_deref(), Some("date"));
    let r = row(&f, TODAY, "Chequing").start;
    let err = check_update_row(&f.db, "2026-12-21", &r, &no_rate(), today_date(), CAD).unwrap_err();
    assert_eq!(err.field.as_deref(), Some("date"));
    assert!(save(&mut f, "2026-12-21", &r, &no_rate()).is_err());
    let err = update_all_screen(&f.db, "soon", today_date(), CAD).unwrap_err();
    assert_eq!(err.field.as_deref(), Some("date"));
    // An empty date means today.
    assert_eq!(
        update_all_screen(&f.db, "", today_date(), CAD)
            .unwrap()
            .date,
        TODAY
    );
}

// ---------------------------------------------------------------------------
// Checking a row.

#[test]
fn a_row_shows_differences_per_part_and_whether_it_changed() {
    let f = fixture();
    let mut input = row(&f, TODAY, "Brokerage").start;
    let untouched = check(&f, TODAY, &input, &no_rate());
    assert!(!untouched.changed && untouched.errors.is_empty());
    assert!(untouched.parts.iter().all(|p| !p.changed));

    input.parts[0].amount = "150".into(); // cash 100 -> 150 USD
    input.parts[1].amount = "850.50".into(); // invested 900 -> 850.50 USD
    let c = check(&f, TODAY, &input, &no_rate());
    assert!(c.changed && c.errors.is_empty());
    assert_eq!(c.parts[0].difference.as_ref().unwrap().text, "+50.00");
    assert_eq!(c.parts[0].difference.as_ref().unwrap().currency, "USD");
    assert_eq!(c.parts[1].difference.as_ref().unwrap().text, "-49.50");

    // An added part with amount 0 isn't a change; with an amount it is.
    let mut added = row(&f, TODAY, "Chequing").start;
    added.parts.push(part("invested", "CAD", "0", true));
    let c = check(&f, TODAY, &added, &no_rate());
    assert!(!c.changed);
    added.parts[1].amount = "25".into();
    let c = check(&f, TODAY, &added, &no_rate());
    assert!(c.changed);
    assert_eq!(c.parts[1].difference.as_ref().unwrap().text, "+25.00");

    // Ownership and book value count too.
    let mut house = row(&f, TODAY, "12 Main St.").start;
    house.ownership = "60".into();
    assert!(check(&f, TODAY, &house, &no_rate()).changed);
    house.ownership = "50".into();
    house.book_value = "450000".into();
    assert!(check(&f, TODAY, &house, &no_rate()).changed);
}

#[test]
fn errors_name_their_field_relative_to_the_row() {
    let f = fixture();
    let mut input = row(&f, TODAY, "Brokerage").start;
    input.ownership = "lots".into();
    input.parts[1].amount = "12k".into();
    input.parts[0].currency = "dollars".into();
    let c = check(&f, TODAY, &input, &no_rate());
    let mut names = fields(&c.errors);
    names.sort();
    assert_eq!(names, ["ownership", "parts.0.currency", "parts.1.amount"]);

    let mut dup = row(&f, TODAY, "Brokerage").start;
    dup.parts.push(part("cash", "USD", "5", true));
    assert_eq!(
        fields(&check(&f, TODAY, &dup, &no_rate()).errors),
        ["parts"]
    );

    let mut none = row(&f, TODAY, "Chequing").start;
    none.parts.clear();
    assert_eq!(
        fields(&check(&f, TODAY, &none, &no_rate()).errors),
        ["parts"]
    );

    let mut book = row(&f, TODAY, "12 Main St.").start;
    book.book_value = "lots".into();
    assert_eq!(
        fields(&check(&f, TODAY, &book, &no_rate()).errors),
        ["book_value"]
    );
}

#[test]
fn a_row_never_needs_a_rate_but_a_bad_typed_rate_is_an_error_when_it_uses_it() {
    let f = fixture();
    let usd_row = row(&f, TODAY, "Brokerage").start;
    assert!(check(&f, TODAY, &usd_row, &no_rate()).errors.is_empty());

    let c = check(&f, TODAY, &usd_row, &typed("abc", TODAY));
    assert_eq!(fields(&c.errors), ["rate"]);
    // A row in the display currency doesn't use the rate, so it isn't blocked.
    let cad_row = row(&f, TODAY, "Chequing").start;
    assert!(
        check(&f, TODAY, &cad_row, &typed("abc", TODAY))
            .errors
            .is_empty()
    );
    // A rate typed for another date is cleared, not an error.
    assert!(
        check(&f, TODAY, &usd_row, &typed("abc", "2026-12-19"))
            .errors
            .is_empty()
    );
}

#[test]
fn a_closed_accounts_row_is_refused_and_writes_nothing() {
    let mut f = fixture();
    let mut input = row(&f, TODAY, "Chequing").start;
    input.account_id = f.old.id.to_string();
    input.parts[0].amount = "10".into();
    let before = f.db.changes().unwrap().len();
    assert!(
        check_update_row(&f.db, TODAY, &input, &no_rate(), today_date(), CAD)
            .unwrap_err()
            .field
            .is_none()
    );
    assert!(save(&mut f, TODAY, &input, &no_rate()).is_err());
    assert_eq!(f.db.changes().unwrap().len(), before);
}

// ---------------------------------------------------------------------------
// Saving and undoing a row.

#[test]
fn saving_a_row_writes_one_logged_entry_with_no_checkin() {
    let mut f = fixture();
    let mut input = row(&f, TODAY, "Chequing").start;
    input.parts[0].amount = "1,250".into();
    let before = f.db.changes().unwrap().len();
    let saved = save(&mut f, TODAY, &input, &no_rate()).unwrap();

    let entry =
        f.db.entry_on(f.chequing.id, d(TODAY))
            .unwrap()
            .expect("an entry dated today");
    assert_eq!(entry.checkin_id, None);
    assert_eq!(entry.parts[0].value, cad(dec!(1250)));
    assert_eq!(saved.undo.entry_id, entry.id.to_string());
    assert!(saved.undo.previous.is_none());

    let new_changes: Vec<_> = f.db.changes().unwrap().split_off(before);
    assert!(new_changes.iter().any(|c| c.table_name == "entries"));
    assert!(new_changes.iter().any(|c| c.table_name == "entry_parts"));

    assert!(!saved.row.stale);
    assert_eq!(saved.row.last_balance.as_ref().unwrap().text, "1,250.00");
    assert_eq!(saved.row.last_on.as_deref(), Some(TODAY));
    assert_eq!((saved.summary.updated, saved.summary.total), (1, 4));
    // 1,250 + 1,000 USD at 1.30 + 300,000.
    assert_eq!(saved.summary.net_worth.as_ref().unwrap().text, "302,550.00");
    assert_eq!(saved.summary.change.as_ref().unwrap().text, "+250.00");
}

#[test]
fn saving_onto_a_same_day_entry_keeps_its_id_notes_and_checkin_and_undo_restores_it() {
    let mut f = fixture();
    let original = f.db.entry_on(f.house.id, d("2026-09-30")).unwrap().unwrap();
    let mut with_notes = original.clone();
    with_notes.notes = Some("Made-up note".into());
    f.db.write(|w| w.save_entry(&with_notes)).unwrap();

    let mut input = row(&f, "2026-09-30", "12 Main St.").start;
    input.ownership = "60".into();
    input.book_value = "450000".into();
    input.parts[0].amount = "650000".into();
    let saved = save(&mut f, "2026-09-30", &input, &no_rate()).unwrap();

    let after = f.db.entry_on(f.house.id, d("2026-09-30")).unwrap().unwrap();
    assert_eq!(after.id, original.id);
    assert_eq!(after.notes.as_deref(), Some("Made-up note"));
    assert_eq!(after.checkin_id, original.checkin_id);
    assert!(after.checkin_id.is_some());
    assert_eq!(after.ownership.value(), dec!(0.6));
    assert_eq!(after.book_value, Some(dec!(450000)));
    assert_eq!(after.parts[0].value, cad(dec!(650000)));
    assert!(saved.undo.previous.is_some());

    let undone = undo_update_row(&mut f.db, "2026-09-30", &saved.undo, today_date(), CAD).unwrap();
    let back = f.db.entry_on(f.house.id, d("2026-09-30")).unwrap().unwrap();
    assert_eq!(back.id, original.id);
    assert_eq!(back.ownership.value(), dec!(0.5));
    assert_eq!(back.book_value, Some(dec!(400000)));
    assert_eq!(back.parts[0].value, cad(dec!(600000)));
    assert_eq!(back.notes.as_deref(), Some("Made-up note"));
    assert_eq!(back.checkin_id, original.checkin_id);
    assert_eq!(undone.row.start.parts[0].amount, "600000");
}

#[test]
fn undoing_a_new_entry_deletes_it() {
    let mut f = fixture();
    let mut input = row(&f, TODAY, "Chequing").start;
    input.parts[0].amount = "1250".into();
    let saved = save(&mut f, TODAY, &input, &no_rate()).unwrap();
    assert_eq!(saved.summary.updated, 1);

    let undone = undo_update_row(&mut f.db, TODAY, &saved.undo, today_date(), CAD).unwrap();
    assert!(f.db.entry_on(f.chequing.id, d(TODAY)).unwrap().is_none());
    assert!(undone.row.stale);
    assert_eq!(undone.row.last_on.as_deref(), Some("2026-09-30"));
    assert_eq!(undone.summary.updated, 0);
}

#[test]
fn a_row_save_that_the_core_refuses_names_the_field_and_writes_nothing() {
    let mut f = fixture();
    // The check catches a bad ownership before anything is written, and the
    // refusal names the field.
    let mut input = row(&f, TODAY, "Chequing").start;
    input.ownership = "0".into();
    input.parts[0].amount = "1".into();
    let before = f.db.changes().unwrap().len();
    let err = save(&mut f, TODAY, &input, &no_rate()).unwrap_err();
    assert_eq!(err.field.as_deref(), Some("ownership"));
    assert_eq!(f.db.changes().unwrap().len(), before);

    // A row that hasn't changed isn't saved.
    let same = row(&f, TODAY, "Chequing").start;
    let err = save(&mut f, TODAY, &same, &no_rate()).unwrap_err();
    assert!(err.message.contains("nothing to save"));
    assert_eq!(f.db.changes().unwrap().len(), before);
}

#[test]
fn a_typed_rate_is_saved_only_when_the_row_uses_it_and_it_is_for_that_date() {
    let mut f = fixture();
    let mut usd_row = row(&f, TODAY, "Brokerage").start;
    usd_row.parts[0].amount = "150".into();

    // Typed for another date: ignored, the row still saves.
    save(&mut f, TODAY, &usd_row, &typed("1.40", "2026-12-19")).unwrap();
    assert!(
        f.db.fx_rate_on(d(TODAY), Currency::USD, Currency::CAD)
            .unwrap()
            .is_none_or(|r| r.date != d(TODAY))
    );

    // Typed for the screen date and used: saved as manual.
    usd_row.parts[0].amount = "175".into();
    save(&mut f, TODAY, &usd_row, &typed("1.40", TODAY)).unwrap();
    let rate =
        f.db.fx_rate_on(d(TODAY), Currency::USD, Currency::CAD)
            .unwrap()
            .unwrap();
    assert_eq!(rate.rate, dec!(1.40));
    assert_eq!(rate.source, FxSource::Manual);
    assert_eq!(rate.date, d(TODAY));

    // A row that doesn't use the rate doesn't save it.
    let mut cad_row = row(&f, TODAY, "Chequing").start;
    cad_row.parts[0].amount = "1".into();
    save(&mut f, TODAY, &cad_row, &typed("1.99", TODAY)).unwrap();
    let rate =
        f.db.fx_rate_on(d(TODAY), Currency::USD, Currency::CAD)
            .unwrap()
            .unwrap();
    assert_eq!(rate.rate, dec!(1.40));
}

#[test]
fn a_usd_row_saves_without_any_rate_and_the_summary_lists_the_missing_pair() {
    let mut db = Db::open_in_memory().unwrap();
    let cash = type_id(&db, "Cash");
    let account = Account::new("Example USD", cash, Currency::USD);
    db.write(|w| w.create_account(&account)).unwrap();
    let mut f = Fixture {
        db,
        chequing: account.clone(),
        broker: account.clone(),
        house: account.clone(),
        old: account,
    };
    let mut input = row(&f, TODAY, "Example USD").start;
    input.parts[0].amount = "100".into();
    let saved = save(&mut f, TODAY, &input, &no_rate()).unwrap();
    assert!(saved.summary.net_worth.is_none());
    assert_eq!(saved.summary.missing_rates, ["USD to CAD"]);
}

// ---------------------------------------------------------------------------
// Balance unchanged.

fn unchanged(f: &mut Fixture, date: &str, account: &Account) -> Result<RowSaved, ScreenError> {
    save_unchanged_row(&mut f.db, date, &account.id.to_string(), today_date(), CAD)
}

#[test]
fn balance_unchanged_is_offered_only_to_stale_accounts_with_an_entry() {
    let mut f = fixture();
    assert!(row(&f, TODAY, "Chequing").offer_unchanged);
    assert!(row(&f, TODAY, "12 Main St.").offer_unchanged);
    // No entry yet: nothing to carry forward.
    assert!(!row(&f, TODAY, "Visa").offer_unchanged);

    let mut input = row(&f, TODAY, "Chequing").start;
    input.parts[0].amount = "1,250".into();
    save(&mut f, TODAY, &input, &no_rate()).unwrap();
    assert!(!row(&f, TODAY, "Chequing").offer_unchanged);

    // On or before the snapshot's date nothing is stale, so nothing is offered.
    assert!(!row(&f, "2026-09-30", "Brokerage").offer_unchanged);
}

#[test]
fn balance_unchanged_copies_the_latest_entry_with_new_part_ids_and_no_rate() {
    let mut f = fixture();
    let latest = f.db.entry_on(f.house.id, d("2026-09-30")).unwrap().unwrap();
    let before = f.db.changes().unwrap().len();
    let updated_before = screen(&f, TODAY).summary.updated;
    let house = f.house.clone();
    let saved = unchanged(&mut f, TODAY, &house).unwrap();

    let entry =
        f.db.entry_on(house.id, d(TODAY))
            .unwrap()
            .expect("an entry");
    assert_eq!(entry.checkin_id, None);
    assert_eq!(entry.notes, None);
    assert_eq!(entry.ownership, latest.ownership);
    assert_eq!(entry.book_value, latest.book_value);
    assert!(entry.book_value.is_some());
    assert_eq!(entry.parts.len(), latest.parts.len());
    for (new, old) in entry.parts.iter().zip(&latest.parts) {
        assert_eq!((new.kind, new.value), (old.kind, old.value));
        assert_ne!(new.id, old.id);
    }

    let new_changes: Vec<_> = f.db.changes().unwrap().split_off(before);
    assert!(
        new_changes
            .iter()
            .all(|c| c.table_name == "entries" || c.table_name == "entry_parts")
    );
    assert!(!new_changes.is_empty());

    assert!(!saved.row.stale && !saved.row.offer_unchanged);
    assert_eq!(saved.summary.updated, updated_before + 1);
    assert_eq!(saved.undo.entry_id, entry.id.to_string());
    assert!(saved.undo.previous.is_none());
}

#[test]
fn balance_unchanged_keeps_usd_parts_with_no_rate_in_the_database() {
    let mut db = Db::open_in_memory().unwrap();
    let cash = type_id(&db, "Cash");
    let account = Account::new("Example USD", cash, Currency::USD);
    db.write(|w| {
        w.create_account(&account)?;
        w.save_entry(&Entry::new(
            &account,
            d("2026-09-01"),
            vec![EntryPart::new(PartKind::Cash, usd(dec!(100)))],
        ))?;
        w.create_checkin(&Checkin::new(d("2026-09-30")))?;
        Ok(())
    })
    .unwrap();
    let mut f = Fixture {
        db,
        chequing: account.clone(),
        broker: account.clone(),
        house: account.clone(),
        old: account.clone(),
    };
    unchanged(&mut f, TODAY, &account).unwrap();
    let entry = f.db.entry_on(account.id, d(TODAY)).unwrap().unwrap();
    assert_eq!(entry.parts[0].value, usd(dec!(100)));
    assert!(f.db.fx_rates().unwrap().is_empty());
}

#[test]
fn undoing_balance_unchanged_deletes_the_entry_and_offers_it_again() {
    let mut f = fixture();
    let chequing = f.chequing.clone();
    let saved = unchanged(&mut f, TODAY, &chequing).unwrap();
    let undone = undo_update_row(&mut f.db, TODAY, &saved.undo, today_date(), CAD).unwrap();
    assert!(f.db.entry_on(chequing.id, d(TODAY)).unwrap().is_none());
    assert!(undone.row.stale && undone.row.offer_unchanged);
}

#[test]
fn balance_unchanged_refusals_write_nothing() {
    let mut f = fixture();
    let before = f.db.changes().unwrap().len();
    let visa_id = row(&f, TODAY, "Visa").id;

    let no_entry = save_unchanged_row(&mut f.db, TODAY, &visa_id, today_date(), CAD).unwrap_err();
    assert!(no_entry.message.contains("no balance yet"));

    // Already updated since the snapshot.
    let chequing = f.chequing.clone();
    let mut input = row(&f, TODAY, "Chequing").start;
    input.parts[0].amount = "1,250".into();
    save(&mut f, TODAY, &input, &no_rate()).unwrap();
    let after_save = f.db.changes().unwrap().len();
    let fresh = unchanged(&mut f, TODAY, &chequing).unwrap_err();
    assert!(fresh.message.contains("already updated"));

    let old = f.old.clone();
    assert_eq!(unchanged(&mut f, TODAY, &old).unwrap_err().field, None);
    let broker = f.broker.clone();
    let future = save_unchanged_row(
        &mut f.db,
        "2027-01-01",
        &broker.id.to_string(),
        today_date(),
        CAD,
    )
    .unwrap_err();
    assert_eq!(future.field.as_deref(), Some("date"));

    assert!(before < after_save);
    assert_eq!(f.db.changes().unwrap().len(), after_save);
}

// ---------------------------------------------------------------------------
// The rate box.

struct FakeBank(Result<(), FetchError>);

impl RateSource for FakeBank {
    fn observations(
        &self,
        _series: &str,
        _start: chrono::NaiveDate,
        _end: chrono::NaiveDate,
    ) -> Result<String, FetchError> {
        self.0.clone()?;
        Ok(r#"{"observations":[{"d":"2026-12-18","FXUSDCAD":{"v":"1.3750"}}]}"#.into())
    }
}

fn fetch(f: &mut Fixture, date: &str, current: &RateBox) -> Result<RateView, ScreenError> {
    let fetched = fetch_update_rate(&FakeBank(Ok(())), TODAY)?;
    apply_update_rate(&mut f.db, date, current, &fetched)
}

#[test]
fn the_rate_view_clears_other_dates_tags_rates_and_reports_bad_numbers() {
    let empty = rate_view(TODAY, &no_rate()).unwrap();
    assert!(empty.needs_fetch && empty.tag.is_none() && empty.error.is_none());

    let elsewhere = rate_view(TODAY, &typed("1.40", "2026-12-19")).unwrap();
    assert_eq!(elsewhere.rate, RateBox::default());
    assert!(elsewhere.needs_fetch);

    let mine = rate_view(TODAY, &typed("1.40", TODAY)).unwrap();
    assert_eq!(mine.tag.as_deref(), Some("Typed by you"));
    assert!(!mine.needs_fetch);

    let stored = rate_view(
        TODAY,
        &RateBox {
            rate: "1.375".into(),
            typed: false,
            source: "bank_of_canada".into(),
            rate_date: "2026-12-18".into(),
            for_date: TODAY.into(),
        },
    )
    .unwrap();
    assert_eq!(stored.tag.as_deref(), Some("Bank of Canada, 2026-12-18"));
    assert!(!stored.needs_fetch);

    let bad = rate_view(TODAY, &typed("abc", TODAY)).unwrap();
    assert_eq!(bad.error.unwrap().field.as_deref(), Some("rate"));
    let zero = rate_view(TODAY, &typed("0", TODAY)).unwrap();
    assert_eq!(zero.error.unwrap().field.as_deref(), Some("rate"));
}

#[test]
fn a_fetched_rate_is_stored_under_its_publication_day_and_fills_the_box() {
    let mut f = fixture();
    let view = fetch(&mut f, TODAY, &no_rate()).unwrap();
    assert_eq!(view.rate.rate, "1.375");
    assert!(!view.rate.typed);
    assert_eq!(view.rate.source, "bank_of_canada");
    assert_eq!(view.rate.rate_date, "2026-12-18");
    assert_eq!(view.rate.for_date, TODAY);
    assert_eq!(view.tag.as_deref(), Some("Bank of Canada, 2026-12-18"));
    let stored =
        f.db.fx_rate_on(d("2026-12-18"), Currency::USD, Currency::CAD)
            .unwrap()
            .unwrap();
    assert_eq!(stored.rate, dec!(1.375));
    assert_eq!(stored.source, FxSource::BankOfCanada);
}

#[test]
fn a_typed_box_is_kept_and_a_fetch_for_another_date_is_ignored() {
    let mut f = fixture();
    let mine = typed("1.40", TODAY);
    let view = fetch(&mut f, TODAY, &mine).unwrap();
    assert_eq!(view.rate, mine);
    // The fetched rate is stored either way.
    assert!(
        f.db.fx_rate_on(d("2026-12-18"), Currency::USD, Currency::CAD)
            .unwrap()
            .is_some_and(|r| r.date == d("2026-12-18"))
    );

    let mut g = fixture();
    let view = fetch(&mut g, "2026-12-19", &no_rate()).unwrap();
    assert_eq!(view.rate, RateBox::default());
    assert!(
        g.db.fx_rate_on(d("2026-12-18"), Currency::USD, Currency::CAD)
            .unwrap()
            .is_none_or(|r| r.date != d("2026-12-18"))
    );
}

#[test]
fn a_stored_manual_rate_wins_over_a_fetched_one_and_a_failed_fetch_is_an_error() {
    let mut f = fixture();
    f.db.write(|w| {
        w.save_fx_rate(&FxRate::new(
            d("2026-12-18"),
            Currency::USD,
            Currency::CAD,
            dec!(1.40),
            FxSource::Manual,
        ))?;
        Ok(())
    })
    .unwrap();
    let view = fetch(&mut f, TODAY, &no_rate()).unwrap();
    assert_eq!(view.rate.rate, "1.4");
    assert_eq!(view.rate.source, "manual");

    let err = fetch_update_rate(
        &FakeBank(Err(FetchError::Unreachable("offline".into()))),
        TODAY,
    )
    .unwrap_err();
    assert_eq!(err.field.as_deref(), Some("rate"));
}

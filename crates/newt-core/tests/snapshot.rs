//! Spec 010: Record snapshot. Checking a date, recording the check-in, and
//! undoing it. All data is made up.

mod support;

use newt_core::model::*;
use newt_core::screens::*;
use newt_core::{Currency, Db, Ledger, Queries};
use rust_decimal::dec;
use support::fixture::*;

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

fn check(f: &Fixture, date: &str) -> Result<SnapshotCheck, ScreenError> {
    snapshot_check(&f.db, date, today_date(), CAD)
}

fn record(f: &mut Fixture, date: &str, rate: &RateBox) -> Result<SnapshotRecorded, ScreenError> {
    record_snapshot(&mut f.db, date, rate, today_date(), CAD)
}

fn update_chequing(f: &mut Fixture, date: &str, amount: &str) {
    let screen = update_all_screen(&f.db, date, today_date(), CAD).unwrap();
    let mut input = screen
        .sections
        .into_iter()
        .flat_map(|s| s.accounts)
        .find(|r| r.name == "Chequing")
        .unwrap()
        .start;
    input.parts[0].amount = amount.into();
    save_update_row(
        &mut f.db,
        date,
        &input,
        &RateBox::default(),
        today_date(),
        CAD,
    )
    .unwrap();
}

/// Gives the fixture's chequing account the last 4 digits "1234".
fn set_hint(f: &mut Fixture) {
    f.chequing.number_hint = Some("1234".into());
    let account = f.chequing.clone();
    f.db.write(|w| w.update_account(&account)).unwrap();
}

#[test]
fn the_check_lists_stale_accounts_in_screen_order_with_net_worth_and_change() {
    let mut f = fixture();
    set_hint(&mut f);
    let c = check(&f, TODAY).unwrap();
    assert!(!c.existing);
    let names: Vec<&str> = c.stale.iter().map(|a| a.name.as_str()).collect();
    assert_eq!(names, ["Chequing", "Brokerage", "12 Main St.", "Visa"]);
    assert_eq!(c.stale[0].last_on.as_deref(), Some("2026-09-30"));
    assert_eq!(c.stale[0].institution.as_deref(), Some("Example Bank"));
    assert_eq!(c.stale[0].number_hint.as_deref(), Some("1234"));
    assert_eq!(c.stale[1].number_hint, None);
    assert_eq!(c.stale[3].last_on, None);
    assert_eq!(c.net_worth.as_ref().unwrap().text, "302,300.00");
    assert_eq!(c.last_snapshot.as_deref(), Some("2026-09-30"));
    assert_eq!(c.change.as_ref().unwrap().text, "0.00");

    update_chequing(&mut f, TODAY, "1250");
    let c = check(&f, TODAY).unwrap();
    let names: Vec<&str> = c.stale.iter().map(|a| a.name.as_str()).collect();
    assert_eq!(names, ["Brokerage", "12 Main St.", "Visa"]);
    assert_eq!(c.net_worth.as_ref().unwrap().text, "302,550.00");
    assert_eq!(c.change.as_ref().unwrap().text, "+250.00");
}

#[test]
fn recording_creates_one_checkin_and_history_gets_a_row() {
    let mut f = fixture();
    update_chequing(&mut f, TODAY, "1250");
    let before = f.db.changes().unwrap().len();
    let recorded = record(&mut f, TODAY, &no_rate()).unwrap();
    assert!(recorded.created);
    assert_eq!(recorded.date, TODAY);
    assert_eq!(recorded.net_worth.as_ref().unwrap().text, "302,550.00");
    let new: Vec<_> = f.db.changes().unwrap().split_off(before);
    assert_eq!(new.len(), 1);
    assert_eq!(new[0].table_name, "checkins");

    let history = Ledger::load(&f.db).unwrap().history(Currency::CAD).unwrap();
    let last = history.last().unwrap();
    assert_eq!(last.date, today_date());
    assert_eq!(last.net_worth.amount, dec!(302550));
    assert!(check(&f, TODAY).unwrap().existing);
}

#[test]
fn recording_on_a_date_that_has_a_snapshot_writes_nothing() {
    let mut f = fixture();
    let first = record(&mut f, TODAY, &no_rate()).unwrap();
    let before = f.db.changes().unwrap().len();
    let again = record(&mut f, TODAY, &no_rate()).unwrap();
    assert!(!again.created);
    assert_eq!(again.checkin_id, first.checkin_id);
    assert_eq!(f.db.changes().unwrap().len(), before);
    // The one on the fixture's date too.
    let old = record(&mut f, "2026-09-30", &no_rate()).unwrap();
    assert!(!old.created);
}

#[test]
fn a_future_or_empty_date_is_refused() {
    let mut f = fixture();
    assert_eq!(check(&f, "").unwrap_err().field.as_deref(), Some("date"));
    assert_eq!(
        record(&mut f, "", &no_rate()).unwrap_err().field.as_deref(),
        Some("date")
    );
    assert_eq!(
        check(&f, "2026-12-21").unwrap_err().field.as_deref(),
        Some("date")
    );
    assert_eq!(
        record(&mut f, "2026-12-21", &no_rate())
            .unwrap_err()
            .field
            .as_deref(),
        Some("date")
    );
}

fn usd_only() -> Fixture {
    let mut db = Db::open_in_memory().unwrap();
    let cash = type_id(&db, "Cash");
    let account = Account::new("Example USD", cash, Currency::USD);
    db.write(|w| {
        w.create_account(&account)?;
        w.save_entry(&Entry::new(
            &account,
            d("2026-12-01"),
            vec![EntryPart::new(PartKind::Cash, usd(dec!(100)))],
        ))?;
        Ok(())
    })
    .unwrap();
    Fixture {
        db,
        chequing: account.clone(),
        broker: account.clone(),
        house: account.clone(),
        old: account,
    }
}

#[test]
fn a_missing_rate_is_refused_unless_a_rate_typed_for_that_date_fills_it() {
    let mut f = usd_only();
    let c = check(&f, TODAY).unwrap();
    assert!(c.net_worth.is_none());
    assert_eq!(c.missing_rates, ["USD to CAD"]);

    let err = record(&mut f, TODAY, &no_rate()).unwrap_err();
    assert!(err.field.is_none());
    assert!(err.message.contains("USD to CAD"), "{}", err.message);
    // A rate typed for another date is ignored.
    assert!(record(&mut f, TODAY, &typed("1.40", "2026-12-19")).is_err());
    assert!(f.db.checkins().unwrap().is_empty());

    let recorded = record(&mut f, TODAY, &typed("1.40", TODAY)).unwrap();
    assert!(recorded.created);
    assert_eq!(recorded.net_worth.as_ref().unwrap().text, "140.00");
    let rate =
        f.db.fx_rate_on(d(TODAY), Currency::USD, Currency::CAD)
            .unwrap()
            .unwrap();
    assert_eq!(rate.source, FxSource::Manual);
    assert_eq!(rate.rate, dec!(1.40));
}

#[test]
fn undo_deletes_the_snapshot() {
    let mut f = fixture();
    let recorded = record(&mut f, TODAY, &no_rate()).unwrap();
    undo_snapshot(&mut f.db, &recorded.checkin_id).unwrap();
    assert!(!check(&f, TODAY).unwrap().existing);
    assert!(
        f.db.checkins()
            .unwrap()
            .iter()
            .all(|c| c.date != today_date())
    );
    assert!(undo_snapshot(&mut f.db, "not an id").is_err());
}

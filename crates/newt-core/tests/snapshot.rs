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
    snapshot_check(&f.db, date, &[], today_date(), CAD)
}

fn record(f: &mut Fixture, date: &str, rate: &RateBox) -> Result<SnapshotRecorded, ScreenError> {
    record_snapshot(&mut f.db, date, rate, today_date(), CAD)
}

fn update_chequing(f: &mut Fixture, date: &str, amount: &str) {
    let account = f.chequing.clone();
    let entry = Entry::new(
        &account,
        d(date),
        vec![EntryPart::new(
            PartKind::Cash,
            cad(amount.replace(',', "").parse().unwrap()),
        )],
    );
    f.db.write(|w| {
        let mut entry = entry;
        if let Some(old) = w.entry_on(account.id, d(date))? {
            entry.id = old.id;
        }
        w.save_entry(&entry)
    })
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

fn skip_check(f: &Fixture, skip: &[String]) -> SnapshotCheck {
    snapshot_check(&f.db, TODAY, skip, today_date(), CAD).unwrap()
}

fn mark(f: &mut Fixture, date: &str, skip: &[String]) -> Result<MarkedUnchanged, ScreenError> {
    mark_unchanged(&mut f.db, date, skip, today_date(), CAD)
}

fn names(c: &SnapshotCheck) -> Vec<&str> {
    c.stale.iter().map(|a| a.name.as_str()).collect()
}

#[test]
fn the_check_counts_accounts_that_can_be_marked_unchanged() {
    let f = fixture();
    let c = skip_check(&f, &[]);
    let flags: Vec<bool> = c.stale.iter().map(|a| a.has_balance).collect();
    // Chequing, Brokerage, 12 Main St. have balances; Visa has none.
    assert_eq!(flags, [true, true, true, false]);
    assert_eq!(c.unchanged_count, 3);
    let skipped = skip_check(&f, &[c.stale[0].id.clone()]);
    assert_eq!(skipped.unchanged_count, 2);
    assert_eq!(skipped.stale.len(), 4);
}

#[test]
fn marking_saves_one_copy_per_counted_account_in_one_write() {
    let mut f = fixture();
    let stale = skip_check(&f, &[]).stale;
    let chequing_id = stale[0].id.clone();
    let skip = vec![stale[1].id.clone()]; // Brokerage
    let before = f.db.changes().unwrap().len();
    let marked = mark(&mut f, TODAY, &skip).unwrap();
    let new: Vec<_> = f.db.changes().unwrap().split_off(before);
    assert!(new.iter().all(|c| c.table_name != "fx_rates"));
    assert_eq!(new.iter().filter(|c| c.table_name == "entries").count(), 2);
    assert_eq!(marked.entry_ids.len(), 2);
    assert_eq!(marked.account_ids.len(), 2);
    assert_eq!(marked.account_ids[0], chequing_id);
    assert_eq!(names(&marked.check), ["Brokerage", "Visa"]);
    assert_eq!(marked.check.unchanged_count, 0);

    // Each copy matches its account's earlier entry, with new part IDs.
    for entry_id in &marked.entry_ids {
        let id = entry_id.parse().unwrap();
        let copy = f.db.entry(id).unwrap();
        assert_eq!(copy.date, today_date());
        assert_eq!(copy.checkin_id, None);
        assert_eq!(copy.notes, None);
        let earlier =
            f.db.entries_for_account(copy.account_id)
                .unwrap()
                .into_iter()
                .find(|e| e.id != copy.id)
                .unwrap();
        assert_eq!(copy.ownership, earlier.ownership);
        assert_eq!(copy.book_value, earlier.book_value);
        let amounts = |e: &Entry| -> Vec<_> { e.parts.iter().map(|p| (p.kind, p.value)).collect() };
        assert_eq!(amounts(&copy), amounts(&earlier));
        assert!(
            copy.parts
                .iter()
                .all(|p| earlier.parts.iter().all(|q| q.id != p.id))
        );
    }
    // Net worth is unchanged.
    assert_eq!(marked.check.net_worth.as_ref().unwrap().text, "302,300.00");
}

#[test]
fn marking_refuses_a_future_date_and_a_count_of_zero_writing_nothing() {
    let mut f = fixture();
    let before = f.db.changes().unwrap().len();
    assert_eq!(
        mark(&mut f, "2026-12-21", &[])
            .unwrap_err()
            .field
            .as_deref(),
        Some("date")
    );
    assert_eq!(
        mark(&mut f, "", &[]).unwrap_err().field.as_deref(),
        Some("date")
    );
    // Everything with a balance skipped.
    let all: Vec<String> = skip_check(&f, &[])
        .stale
        .iter()
        .map(|a| a.id.clone())
        .collect();
    assert!(mark(&mut f, TODAY, &all).is_err());
    assert_eq!(f.db.changes().unwrap().len(), before);
    // After marking, only the account with no balance is left: nothing to mark.
    mark(&mut f, TODAY, &[]).unwrap();
    let after = f.db.changes().unwrap().len();
    let err = mark(&mut f, TODAY, &[]).unwrap_err();
    assert_eq!(err.message, "no accounts to mark unchanged");
    assert_eq!(f.db.changes().unwrap().len(), after);
}

#[test]
fn undo_deletes_the_marked_entries_and_skips_ones_already_gone() {
    let mut f = fixture();
    let marked = mark(&mut f, TODAY, &[]).unwrap();
    assert_eq!(names(&marked.check), ["Visa"]);
    // One is deleted by hand first.
    delete_entry(&mut f.db, &marked.entry_ids[0]).unwrap();
    let before = f.db.changes().unwrap().len();
    let check =
        undo_mark_unchanged(&mut f.db, TODAY, &marked.entry_ids, &[], today_date(), CAD).unwrap();
    assert_eq!(
        names(&check),
        ["Chequing", "Brokerage", "12 Main St.", "Visa"]
    );
    assert_eq!(check.unchanged_count, 3);
    let new: Vec<_> = f.db.changes().unwrap().split_off(before);
    assert_eq!(new.iter().filter(|c| c.table_name == "entries").count(), 2);
}

#[test]
fn undo_leaves_a_marked_entry_alone_once_a_balance_was_saved_over_it() {
    let mut f = fixture();
    let marked = mark(&mut f, TODAY, &[]).unwrap();
    // The chequing row is saved with a new balance: the same-day entry keeps its ID.
    update_chequing(&mut f, TODAY, "1250");
    let check =
        undo_mark_unchanged(&mut f.db, TODAY, &marked.entry_ids, &[], today_date(), CAD).unwrap();
    // Chequing keeps its typed balance and isn't stale; the other two are undone.
    assert_eq!(names(&check), ["Brokerage", "12 Main St.", "Visa"]);
    assert_eq!(check.net_worth.as_ref().unwrap().text, "302,550.00");
}

#[test]
fn the_currency_on_view_never_stops_a_snapshot() {
    let mut f = fixture();
    let recorded = record_snapshot(&mut f.db, TODAY, &no_rate(), today_date(), "USD").unwrap();
    assert!(recorded.created);
}

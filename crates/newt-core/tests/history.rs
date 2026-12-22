//! Spec 028: the history table. Reading, bulk delete and restore.
//! All data is made up.

mod support;

use newt_core::model::*;
use newt_core::screens::*;
use newt_core::{Currency, Ledger, Queries};
use rust_decimal::dec;
use support::fixture::*;
use support::holdings::*;

fn visa(f: &Fixture) -> Account {
    f.db.accounts()
        .unwrap()
        .into_iter()
        .find(|a| a.name == "Visa")
        .unwrap()
}

fn chequing_entry(f: &mut Fixture, date: &str, amount: rust_decimal::Decimal) -> String {
    let e = Entry::new(
        &f.chequing,
        d(date),
        vec![EntryPart::new(PartKind::Cash, cad(amount))],
    );
    f.db.write(|w| w.save_entry(&e)).unwrap().to_string()
}

fn col(s: &HistoryScreen, name: &str) -> usize {
    s.accounts.iter().position(|a| a.name == name).unwrap()
}

fn screen(f: &Fixture, from: Option<&str>) -> HistoryScreen {
    history_screen(&f.db, from, today_date()).unwrap()
}

fn cell<'a>(s: &'a HistoryScreen, date: &str, name: &str) -> &'a [HistoryCell] {
    let row = s.rows.iter().find(|r| r.date == date).unwrap();
    &row.cells[col(s, name)]
}

#[test]
fn columns_rows_and_cells_in_each_accounts_own_currency() {
    let mut f = fixture();
    // Chequing: 1,000 (2026-09-30, from the fixture), 1,000 again, then 1,250.
    chequing_entry(&mut f, "2026-10-15", dec!(1000));
    chequing_entry(&mut f, "2026-11-01", dec!(1250));
    // Brokerage as holdings: 1,000 USD of cash on 2026-10-15.
    let usd_cash = ensure_cash(&mut f.db, Currency::USD);
    let mut e = Entry::new(&f.broker, d("2026-10-15"), vec![]);
    e.holdings = vec![holding(&usd_cash, dec!(1000))];
    e.notes = Some("statement".into());
    f.db.write(|w| w.save_entry(&e)).unwrap();
    // Visa: 200 owed.
    let v = visa(&f);
    let owed = Entry::new(
        &v,
        d("2026-11-01"),
        vec![EntryPart::new(PartKind::Other, cad(dec!(200)))],
    );
    f.db.write(|w| w.save_entry(&owed)).unwrap();
    // Chequing with a line in another currency.
    let mixed = Entry::new(
        &f.chequing,
        d("2026-11-05"),
        vec![
            EntryPart::new(PartKind::Cash, cad(dec!(100))),
            EntryPart::new(PartKind::Cash, usd(dec!(5))),
        ],
    );
    f.db.write(|w| w.save_entry(&mixed)).unwrap();
    // The closed account's last entry is before the range below.
    let old = Entry::new(
        &f.old,
        d("2025-12-15"),
        vec![EntryPart::new(PartKind::Cash, cad(dec!(50)))],
    );
    f.db.write(|w| w.save_entry(&old)).unwrap();

    let s = screen(&f, None);
    assert_eq!(s.earliest.as_deref(), Some("2025-12-15"));
    let names: Vec<&str> = s.accounts.iter().map(|a| a.name.as_str()).collect();
    assert_eq!(names.len(), 5);
    assert_eq!(*names.last().unwrap(), "Old savings");
    assert!(s.accounts.last().unwrap().closed);
    assert_eq!(s.accounts[col(&s, "Brokerage")].currency, "USD");
    let dates: Vec<&str> = s.rows.iter().map(|r| r.date.as_str()).collect();
    assert_eq!(
        dates,
        [
            "2026-11-05",
            "2026-11-01",
            "2026-10-15",
            "2026-09-30",
            "2025-12-15"
        ]
    );
    assert!(
        s.rows
            .iter()
            .find(|r| r.date == "2026-09-30")
            .unwrap()
            .snapshot
    );
    assert!(
        !s.rows
            .iter()
            .find(|r| r.date == "2026-11-01")
            .unwrap()
            .snapshot
    );

    assert_eq!(cell(&s, "2026-11-01", "Chequing")[0].balance, "1,250.00");
    assert_eq!(cell(&s, "2026-11-01", "Visa")[0].balance, "-200.00");
    assert_eq!(
        cell(&s, "2026-11-05", "Chequing")[0].balance,
        "100.00 CAD + 5.00 USD"
    );
    let held = &cell(&s, "2026-10-15", "Brokerage")[0];
    assert_eq!(held.balance, "1,000.00");
    assert!(held.holdings);
    assert_eq!(held.notes.as_deref(), Some("statement"));
    // The other 2026-10-15 cells and accounts with nothing that day are empty.
    assert!(cell(&s, "2026-10-15", "Visa").is_empty());
    assert!(cell(&s, "2026-09-30", "Brokerage")[0].balance == "1,000.00");
    assert!(cell(&s, "2026-09-30", "Chequing")[0].linked_to_snapshot);
    assert!(!cell(&s, "2026-11-01", "Chequing")[0].linked_to_snapshot);

    // A range hides old rows and a closed account with nothing in it.
    let s = screen(&f, Some("2026-01-01"));
    assert_eq!(s.from.as_deref(), Some("2026-01-01"));
    assert_eq!(s.accounts.len(), 4);
    assert_eq!(s.rows.len(), 4);
    assert_eq!(s.earliest.as_deref(), Some("2025-12-15"));
    assert!(history_screen(&f.db, Some("soon"), today_date()).is_err());
}

#[test]
fn same_as_previous_is_judged_over_the_whole_history() {
    let mut f = fixture();
    chequing_entry(&mut f, "2026-10-15", dec!(1000)); // same as 2026-09-30
    chequing_entry(&mut f, "2026-11-01", dec!(1250)); // changed
    chequing_entry(&mut f, "2026-11-02", dec!(1250)); // same again
    chequing_entry(&mut f, "2026-11-03", dec!(1000)); // changed back: not same
    let s = screen(&f, Some("2026-10-15"));
    let same = |date: &str| cell(&s, date, "Chequing")[0].same_as_previous;
    // The first row shown is judged against 2026-09-30, which isn't shown.
    assert!(same("2026-10-15"));
    assert!(!same("2026-11-01"));
    assert!(same("2026-11-02"));
    assert!(!same("2026-11-03"));
    // An account's first entry is never "same".
    let s = screen(&f, None);
    assert!(!cell(&s, "2026-09-30", "Chequing")[0].same_as_previous);
    // A different ownership or book value is a difference.
    let mut e = Entry::new(
        &f.house,
        d("2026-10-01"),
        vec![EntryPart::new(PartKind::Other, cad(dec!(600000)))],
    );
    e.ownership = newt_core::Ownership::new(dec!(0.5)).unwrap();
    e.book_value = Some(dec!(450000));
    f.db.write(|w| w.save_entry(&e)).unwrap();
    let s = screen(&f, None);
    assert!(!cell(&s, "2026-10-01", "12 Main St.")[0].same_as_previous);
}

fn ids_for(s: &HistoryScreen, date: &str) -> Vec<String> {
    let row = s.rows.iter().find(|r| r.date == date).unwrap();
    row.cells
        .iter()
        .flatten()
        .map(|c| c.entry_id.clone())
        .collect()
}

#[test]
fn check_counts_and_warns_without_writing() {
    let mut f = fixture();
    chequing_entry(&mut f, "2026-10-15", dec!(1000));
    let s = screen(&f, None);
    let changes = changes_len(&f.db);

    let check = check_delete_entries(&f.db, &ids_for(&s, "2026-10-15"), CAD).unwrap();
    assert_eq!(
        (
            check.entries,
            check.dates,
            check.accounts,
            check.linked_to_snapshots
        ),
        (1, 1, 1, 0)
    );
    assert!(check.snapshots_changed.is_empty());
    assert!(check.accounts_emptied.is_empty());

    // The snapshot's three entries: linked, one date, three accounts, and the
    // snapshot's net worth falls to nothing.
    let check = check_delete_entries(&f.db, &ids_for(&s, "2026-09-30"), CAD).unwrap();
    assert_eq!(
        (
            check.entries,
            check.dates,
            check.accounts,
            check.linked_to_snapshots
        ),
        (3, 1, 3, 3)
    );
    assert_eq!(check.snapshots_changed, ["2026-09-30"]);
    assert_eq!(check.accounts_emptied, ["12 Main St.", "Brokerage"]);

    assert!(check_delete_entries(&f.db, &[], CAD).is_err());
    assert!(check_delete_entries(&f.db, &["nope".into()], CAD).is_err());
    assert_eq!(changes_len(&f.db), changes);
}

#[test]
fn deleting_one_day_keeps_balances_on_other_dates_and_restore_round_trips() {
    let mut f = fixture();
    chequing_entry(&mut f, "2026-10-15", dec!(1000));
    let usd_cash = ensure_cash(&mut f.db, Currency::USD);
    let mut e = Entry::new(&f.broker, d("2026-10-15"), vec![]);
    e.holdings = vec![holding(&usd_cash, dec!(1000))];
    e.notes = Some("kept".into());
    f.db.write(|w| w.save_entry(&e)).unwrap();
    let net = |db: &newt_core::Db, date: &str| {
        Ledger::load(db)
            .unwrap()
            .net_worth(d(date), Currency::CAD)
            .unwrap()
            .net_worth
    };
    let before_oct = net(&f.db, "2026-10-15");
    let before_dec = net(&f.db, "2026-12-01");
    let figures = Ledger::load(&f.db).unwrap().history(Currency::CAD).unwrap();

    let s = screen(&f, None);
    let ids = ids_for(&s, "2026-10-15");
    assert_eq!(ids.len(), 2);
    let log_before = changes_len(&f.db);
    let deleted = delete_entries(&mut f.db, &ids).unwrap();
    assert_eq!(deleted.len(), 2);
    // One change per entry, holding and part row.
    assert!(changes_len(&f.db) > log_before);
    assert!(screen(&f, None).rows.iter().all(|r| r.date != "2026-10-15"));
    // Dates fall back to the earlier entries, which are equal here.
    assert_eq!(net(&f.db, "2026-10-15"), net(&f.db, "2026-09-30"));
    assert_eq!(net(&f.db, "2026-12-01"), before_dec);

    assert_eq!(restore_entries(&mut f.db, &deleted).unwrap(), 2);
    assert_eq!(net(&f.db, "2026-10-15"), before_oct);
    assert_eq!(
        Ledger::load(&f.db).unwrap().history(Currency::CAD).unwrap(),
        figures
    );
    let s = screen(&f, None);
    let back = &cell(&s, "2026-10-15", "Brokerage")[0];
    assert!(back.holdings);
    assert_eq!(back.notes.as_deref(), Some("kept"));
    assert!(ids.contains(&back.entry_id));
    // Restoring what is already live does nothing.
    assert_eq!(restore_entries(&mut f.db, &deleted).unwrap(), 0);
}

#[test]
fn delete_is_all_or_nothing() {
    let mut f = fixture();
    let id = chequing_entry(&mut f, "2026-10-15", dec!(1000));
    let before = changes_len(&f.db);
    let err = delete_entries(&mut f.db, &[id.clone(), "not an id".into()]).unwrap_err();
    assert!(err.message.contains("no longer exists"));
    assert_eq!(changes_len(&f.db), before);
    assert!(delete_entries(&mut f.db, &[]).is_err());
    assert!(screen(&f, None).rows.iter().any(|r| r.date == "2026-10-15"));
}

#[test]
fn restore_skips_entries_of_deleted_accounts_and_clears_dead_snapshot_links() {
    let mut f = fixture();
    let s = screen(&f, None);
    let ids = ids_for(&s, "2026-09-30");
    let deleted = delete_entries(&mut f.db, &ids).unwrap();
    // The snapshot the entries were linked to goes away meanwhile.
    let checkin = f.db.checkins().unwrap()[0].id;
    f.db.write(|w| w.delete_checkin(checkin)).unwrap();
    // Delete the chequing account (it has no live entries now).
    let chequing = f.chequing.id;
    f.db.write(|w| w.delete_account(chequing)).unwrap();
    assert_eq!(restore_entries(&mut f.db, &deleted).unwrap(), 2);
    let s = screen(&f, None);
    let cells: Vec<&HistoryCell> = s.rows[0].cells.iter().flatten().collect();
    assert_eq!(cells.len(), 2);
    assert!(cells.iter().all(|c| !c.linked_to_snapshot));
}

#[test]
fn the_screen_opens_on_the_last_12_months_and_show_all_lifts_the_limit() {
    let mut f = fixture();
    let old = Entry::new(
        &f.old,
        d("2025-06-01"),
        vec![EntryPart::new(PartKind::Cash, cad(dec!(5)))],
    );
    f.db.write(|w| w.save_entry(&old)).unwrap();
    let s = history_for(&f.db, None, false, today_date()).unwrap();
    assert_eq!(s.from.as_deref(), Some("2025-12-20"));
    assert!(s.rows.iter().all(|r| r.date.as_str() >= "2025-12-20"));
    let s = history_for(&f.db, Some("2025-01-01"), false, today_date()).unwrap();
    assert_eq!(s.rows.last().unwrap().date, "2025-06-01");
    let s = history_for(&f.db, Some("2026-10-01"), true, today_date()).unwrap();
    assert_eq!(s.from, None);
    assert_eq!(s.rows.last().unwrap().date, "2025-06-01");
}

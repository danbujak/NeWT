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

fn screen(f: &Fixture) -> HistoryScreen {
    history_screen(&f.db, today_date(), "CAD").unwrap()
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
    // The closed account's last entry is older than the others.
    let old = Entry::new(
        &f.old,
        d("2025-12-15"),
        vec![EntryPart::new(PartKind::Cash, cad(dec!(50)))],
    );
    f.db.write(|w| w.save_entry(&old)).unwrap();

    let s = screen(&f);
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
    assert_eq!(held.notes.as_deref(), Some("statement"));
    // The other 2026-10-15 cells and accounts with nothing that day are empty.
    assert!(cell(&s, "2026-10-15", "Visa").is_empty());
    assert!(cell(&s, "2026-09-30", "Brokerage")[0].balance == "1,000.00");
    assert!(cell(&s, "2026-09-30", "Chequing")[0].linked_to_snapshot);
    assert!(!cell(&s, "2026-11-01", "Chequing")[0].linked_to_snapshot);
}

#[test]
fn changes_are_from_the_accounts_entry_before() {
    use ChangeDirection::{Down, Same, Up};
    let mut f = fixture();
    // Chequing starts at 1,000 on 2026-09-30.
    chequing_entry(&mut f, "2026-10-15", dec!(1000));
    chequing_entry(&mut f, "2026-11-01", dec!(1250.50));
    chequing_entry(&mut f, "2026-11-03", dec!(900));
    // Visa owes 500, then 200, then 650.
    let v = visa(&f);
    for (date, owed) in [
        ("2026-10-01", dec!(500)),
        ("2026-11-01", dec!(200)),
        ("2026-11-03", dec!(650)),
    ] {
        let e = Entry::new(
            &v,
            d(date),
            vec![EntryPart::new(PartKind::Other, cad(owed))],
        );
        f.db.write(|w| w.save_entry(&e)).unwrap();
    }
    let s = screen(&f);
    let changes = |date: &str, name: &str| -> Vec<(String, ChangeDirection)> {
        cell(&s, date, name)[0]
            .changes
            .iter()
            .map(|c| (c.text.clone(), c.direction))
            .collect()
    };
    let one = |text: &str, direction| vec![(text.to_string(), direction)];
    // An account's first entry has nothing to compare with.
    assert!(changes("2026-09-30", "Chequing").is_empty());
    assert_eq!(changes("2026-10-15", "Chequing"), one("0.00", Same));
    assert_eq!(changes("2026-11-01", "Chequing"), one("+250.50", Up));
    assert_eq!(changes("2026-11-03", "Chequing"), one("-350.50", Down));
    // Paying a debt down is up; owing more is down.
    assert_eq!(changes("2026-11-01", "Visa"), one("+300.00", Up));
    assert_eq!(changes("2026-11-03", "Visa"), one("-450.00", Down));
}

#[test]
fn a_change_too_small_to_show_is_no_change() {
    let mut f = fixture();
    chequing_entry(&mut f, "2026-10-15", dec!(1000.003));
    chequing_entry(&mut f, "2026-11-01", dec!(1000));
    let s = screen(&f);
    for date in ["2026-10-15", "2026-11-01"] {
        let change = &cell(&s, date, "Chequing")[0].changes[0];
        assert_eq!(change.text, "0.00");
        assert_eq!(change.direction, ChangeDirection::Same);
    }
}

#[test]
fn a_change_names_each_currency_when_there_is_more_than_one() {
    let mut f = fixture();
    let mixed = Entry::new(
        &f.chequing,
        d("2026-11-05"),
        vec![
            EntryPart::new(PartKind::Cash, cad(dec!(100))),
            EntryPart::new(PartKind::Cash, usd(dec!(5))),
        ],
    );
    f.db.write(|w| w.save_entry(&mixed)).unwrap();
    chequing_entry(&mut f, "2026-11-06", dec!(100));
    let s = screen(&f);
    let text = |date: &str| -> Vec<String> {
        let changes = &cell(&s, date, "Chequing")[0].changes;
        changes.iter().map(|c| c.text.clone()).collect()
    };
    assert_eq!(text("2026-11-05"), ["-900.00 CAD", "+5.00 USD"]);
    assert_eq!(text("2026-11-06"), ["0.00 CAD", "-5.00 USD"]);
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
    let s = screen(&f);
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

    let s = screen(&f);
    let ids = ids_for(&s, "2026-10-15");
    assert_eq!(ids.len(), 2);
    let log_before = changes_len(&f.db);
    let deleted = delete_entries(&mut f.db, &ids).unwrap();
    assert_eq!(deleted.len(), 2);
    // One change per entry, holding and part row.
    assert!(changes_len(&f.db) > log_before);
    assert!(screen(&f).rows.iter().all(|r| r.date != "2026-10-15"));
    // Dates fall back to the earlier entries, which are equal here.
    assert_eq!(net(&f.db, "2026-10-15"), net(&f.db, "2026-09-30"));
    assert_eq!(net(&f.db, "2026-12-01"), before_dec);

    assert_eq!(restore_entries(&mut f.db, &deleted).unwrap(), 2);
    assert_eq!(net(&f.db, "2026-10-15"), before_oct);
    assert_eq!(
        Ledger::load(&f.db).unwrap().history(Currency::CAD).unwrap(),
        figures
    );
    let s = screen(&f);
    let back = &cell(&s, "2026-10-15", "Brokerage")[0];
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
    assert!(screen(&f).rows.iter().any(|r| r.date == "2026-10-15"));
}

#[test]
fn restore_skips_entries_of_deleted_accounts_and_clears_dead_snapshot_links() {
    let mut f = fixture();
    let s = screen(&f);
    let ids = ids_for(&s, "2026-09-30");
    let deleted = delete_entries(&mut f.db, &ids).unwrap();
    // The snapshot the entries were linked to goes away meanwhile.
    let checkin = f.db.checkins().unwrap()[0].id;
    f.db.write(|w| w.delete_checkin(checkin)).unwrap();
    // Delete the chequing account (it has no live entries now).
    let chequing = f.chequing.id;
    f.db.write(|w| w.delete_account(chequing)).unwrap();
    assert_eq!(restore_entries(&mut f.db, &deleted).unwrap(), 2);
    let s = screen(&f);
    let cells: Vec<&HistoryCell> = s.rows[0].cells.iter().flatten().collect();
    assert_eq!(cells.len(), 2);
    assert!(cells.iter().all(|c| !c.linked_to_snapshot));
}

#[test]
fn every_date_is_shown_however_old() {
    let mut f = fixture();
    let old = Entry::new(
        &f.old,
        d("2012-06-01"),
        vec![EntryPart::new(PartKind::Cash, cad(dec!(5)))],
    );
    f.db.write(|w| w.save_entry(&old)).unwrap();
    let s = screen(&f);
    assert_eq!(s.rows.last().unwrap().date, "2012-06-01");
    // A closed account with any entry has a column.
    assert_eq!(s.accounts.last().unwrap().name, "Old savings");
}

#[test]
fn each_date_has_the_net_worth_in_the_display_currency() {
    let mut f = fixture();
    chequing_entry(&mut f, "2026-10-15", dec!(1000));
    chequing_entry(&mut f, "2026-11-01", dec!(1250));

    let s = screen(&f);
    assert_eq!(s.currency, "CAD");
    let ledger = Ledger::load(&f.db).unwrap();
    let cad_code = Currency::new("CAD").unwrap();
    let worth = |date: &str| {
        ledger
            .net_worth(d(date), cad_code)
            .unwrap()
            .net_worth
            .amount
    };
    for row in &s.rows {
        assert_eq!(
            row.net_worth.as_deref().unwrap().replace(',', ""),
            format!("{:.2}", worth(&row.date))
        );
    }
    // Only Chequing moved between these two dates.
    assert_eq!(worth("2026-11-01") - worth("2026-10-15"), dec!(250));

    // The fixture's snapshot is 2026-09-30: later dates without one are not
    // settled.
    let settled = |date: &str| s.rows.iter().find(|r| r.date == date).unwrap().settled;
    assert!(settled("2026-09-30"));
    assert!(!settled("2026-10-15"));
    // A date before the first snapshot is one the charts draw.
    chequing_entry(&mut f, "2025-01-15", dec!(10));
    assert!(screen(&f).rows.last().unwrap().settled);

    // With no rate into the display currency the total is left out.
    let other = history_screen(&f.db, today_date(), "eur").unwrap();
    assert_eq!(other.currency, "EUR");
    assert!(other.rows.iter().all(|r| r.net_worth.is_none()));
    assert!(history_screen(&f.db, today_date(), "nope").is_err());
}

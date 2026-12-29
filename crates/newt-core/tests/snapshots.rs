//! Spec 014: the Snapshots list. Listing, editing and deleting snapshots.
//! All data is made up.

mod support;

use newt_core::ids::CheckinId;
use newt_core::import::{import_workbook, propose_map, read_workbook};
use newt_core::model::*;
use newt_core::screens::*;
use newt_core::{Currency, Db, Ledger, Queries};
use rust_decimal::dec;
use support::example_workbook::write_example_workbook;
use support::fixture::*;

/// The shared fixture has one snapshot on 2026-09-30 (net worth 302,300 CAD)
/// whose three entries are linked to it. This adds:
///
/// - the chequing balance 1,250 on 2026-10-15 (not linked to any snapshot);
/// - a recorded snapshot on 2026-10-31 (no linked entries): 302,550 CAD;
/// - a recorded snapshot on 2026-12-01 with notes: 302,550 CAD.
///
/// Returns the IDs of the recorded snapshots.
fn with_recorded(f: &mut Fixture) -> (CheckinId, CheckinId) {
    let chequing = f.chequing.clone();
    f.db.write(|w| {
        let e = Entry::new(
            &chequing,
            d("2026-10-15"),
            vec![EntryPart::new(PartKind::Cash, cad(dec!(1250)))],
        );
        w.save_entry(&e)?;
        let a = w.create_checkin(&Checkin::new(d("2026-10-31")))?;
        let mut later = Checkin::new(d("2026-12-01"));
        later.notes = Some("year end".into());
        let b = w.create_checkin(&later)?;
        Ok((a, b))
    })
    .unwrap()
}

fn screen(f: &Fixture) -> SnapshotsScreen {
    snapshots_screen(&f.db, today_date(), CAD).unwrap()
}

fn input(id: &CheckinId, date: &str, notes: &str) -> SnapshotInput {
    SnapshotInput {
        id: id.to_string(),
        date: date.into(),
        notes: notes.into(),
    }
}

fn update(f: &mut Fixture, i: &SnapshotInput) -> Result<SnapshotsScreen, ScreenError> {
    update_snapshot(&mut f.db, i, today_date(), CAD)
}

#[test]
fn rows_are_newest_first_with_net_worth_change_and_linked_balances() {
    let mut f = fixture();
    with_recorded(&mut f);
    let s = screen(&f);
    assert_eq!(s.display_currency, "CAD");
    assert_eq!(s.today, TODAY);
    assert!(s.missing_rates.is_empty());
    let dates: Vec<&str> = s.rows.iter().map(|r| r.date.as_str()).collect();
    assert_eq!(dates, ["2026-12-01", "2026-10-31", "2026-09-30"]);
    let worth: Vec<&str> = s
        .rows
        .iter()
        .map(|r| r.net_worth.as_ref().unwrap().text.as_str())
        .collect();
    // 2026-09-30: 1,000 + 1,000 USD x 1.30 + 300,000 (half of the house)
    // 2026-10-31 and 2026-12-01: the same with chequing at 1,250.
    assert_eq!(worth, ["302,550.00", "302,550.00", "302,300.00"]);
    let change: Vec<Option<&str>> = s
        .rows
        .iter()
        .map(|r| r.change.as_ref().map(|c| c.text.as_str()))
        .collect();
    assert_eq!(change, [Some("0.00"), Some("+250.00"), None]);
    assert_eq!(s.rows[0].notes.as_deref(), Some("year end"));
    assert_eq!(s.rows[1].notes, None);
    let linked: Vec<(u32, bool)> = s
        .rows
        .iter()
        .map(|r| (r.linked_balances, r.date_locked))
        .collect();
    assert_eq!(linked, [(0, false), (0, false), (3, true)]);
}

#[test]
fn a_date_missing_a_rate_has_no_net_worth_and_names_the_pair_once() {
    let mut f = fixture();
    let broker = f.broker.clone();
    // The only USD to CAD rate is dated 2026-09-30, so 2026-06-30 has none.
    f.db.write(|w| {
        w.save_entry(&Entry::new(
            &broker,
            d("2026-06-01"),
            vec![EntryPart::new(PartKind::Cash, usd(dec!(10)))],
        ))?;
        w.create_checkin(&Checkin::new(d("2026-06-30")))?;
        w.create_checkin(&Checkin::new(d("2026-05-31")))
    })
    .unwrap();
    let s = screen(&f);
    let rows: Vec<(&str, bool, bool)> = s
        .rows
        .iter()
        .map(|r| (r.date.as_str(), r.net_worth.is_some(), r.change.is_some()))
        .collect();
    // 2026-05-31 has no entries yet, so it has a net worth of zero.
    assert_eq!(
        rows,
        [
            ("2026-09-30", true, false),
            ("2026-06-30", false, false),
            ("2026-05-31", true, false),
        ]
    );
    assert_eq!(s.missing_rates, ["USD to CAD"]);
}

#[test]
fn notes_change_on_any_snapshot_and_a_recorded_date_can_move() {
    let mut f = fixture();
    let (recorded, _) = with_recorded(&mut f);
    let imported = f.db.checkins().unwrap()[0].id;

    let before = f.db.changes().unwrap().len();
    let s = update(&mut f, &input(&imported, "2026-09-30", "  after the move ")).unwrap();
    assert_eq!(f.db.changes().unwrap().len(), before + 1);
    let row = s
        .rows
        .iter()
        .find(|r| r.id == imported.to_string())
        .unwrap();
    assert_eq!(row.notes.as_deref(), Some("after the move"));

    let s = update(&mut f, &input(&recorded, "2026-10-30", "")).unwrap();
    let dates: Vec<&str> = s.rows.iter().map(|r| r.date.as_str()).collect();
    assert_eq!(dates, ["2026-12-01", "2026-10-30", "2026-09-30"]);

    // Saving the same values again writes nothing.
    let before = f.db.changes().unwrap().len();
    update(&mut f, &input(&recorded, "2026-10-30", "")).unwrap();
    assert_eq!(f.db.changes().unwrap().len(), before);
}

#[test]
fn refused_updates_say_why_and_write_nothing() {
    let mut f = fixture();
    let (recorded, _) = with_recorded(&mut f);
    let imported = f.db.checkins().unwrap()[0].id;
    let before = f.db.changes().unwrap().len();

    let field = |e: ScreenError| (e.field, e.message);
    let (f1, m1) = field(update(&mut f, &input(&recorded, "2026-12-21", "")).unwrap_err());
    assert_eq!(f1.as_deref(), Some("date"));
    assert!(m1.contains("after today"));
    let (f2, _) = field(update(&mut f, &input(&recorded, "last week", "")).unwrap_err());
    assert_eq!(f2.as_deref(), Some("date"));
    let (f3, _) = field(update(&mut f, &input(&recorded, "", "")).unwrap_err());
    assert_eq!(f3.as_deref(), Some("date"));
    let (f4, m4) = field(update(&mut f, &input(&recorded, "2026-12-01", "")).unwrap_err());
    assert_eq!(f4.as_deref(), Some("date"));
    assert_eq!(m4, "A snapshot is already recorded on 2026-12-01");
    let (f5, m5) = field(update(&mut f, &input(&imported, "2026-09-29", "x")).unwrap_err());
    assert_eq!(f5.as_deref(), Some("date"));
    assert!(m5.contains("came with balances from the import"));
    let (f6, m6) = field(update(&mut f, &input(&CheckinId::new(), "2026-09-29", "")).unwrap_err());
    assert_eq!(f6, None);
    assert!(m6.contains("no longer exists"));

    assert_eq!(f.db.changes().unwrap().len(), before);
}

#[test]
fn deleting_a_recorded_snapshot_is_one_logged_change() {
    let mut f = fixture();
    let (recorded, _) = with_recorded(&mut f);
    let before = f.db.changes().unwrap().len();
    let s = delete_snapshot(&mut f.db, &recorded.to_string(), today_date(), CAD).unwrap();
    assert_eq!(f.db.changes().unwrap().len(), before + 1);
    let dates: Vec<&str> = s.rows.iter().map(|r| r.date.as_str()).collect();
    assert_eq!(dates, ["2026-12-01", "2026-09-30"]);
    let ledger = Ledger::load(&f.db).unwrap();
    assert!(!ledger.checkin_dates().contains(&d("2026-10-31")));
    // Deleting it again is an error.
    let err = delete_snapshot(&mut f.db, &recorded.to_string(), today_date(), CAD).unwrap_err();
    assert!(err.message.contains("no longer exists"));
}

#[test]
fn deleting_an_imported_snapshot_keeps_and_unlinks_its_balances() {
    let mut f = fixture();
    with_recorded(&mut f);
    let imported = f.db.checkins().unwrap()[0].id;
    let entries_before = f.db.entries().unwrap();
    assert_eq!(
        entries_before
            .iter()
            .filter(|e| e.checkin_id.is_some())
            .count(),
        3
    );
    let worth = |f: &Fixture, date: &str| {
        Ledger::load(&f.db)
            .unwrap()
            .net_worth(d(date), newt_core::Currency::CAD)
            .unwrap()
            .net_worth
    };
    let (w1, w2) = (worth(&f, "2026-09-30"), worth(&f, TODAY));
    let log_before = f.db.changes().unwrap().len();

    delete_snapshot(&mut f.db, &imported.to_string(), today_date(), CAD).unwrap();

    // Same entries and parts, only the link is gone.
    let mut expected = entries_before.clone();
    for e in &mut expected {
        e.checkin_id = None;
    }
    assert_eq!(f.db.entries().unwrap(), expected);
    // One change per entry plus the check-in's delete; no part was touched.
    let new: Vec<Change> = f.db.changes().unwrap().split_off(log_before);
    assert_eq!(new.len(), 4);
    let tables: Vec<&str> = new.iter().map(|c| c.table_name.as_str()).collect();
    assert_eq!(tables.iter().filter(|t| **t == "entries").count(), 3);
    assert_eq!(tables.iter().filter(|t| **t == "checkins").count(), 1);
    assert!(
        new.iter()
            .filter(|c| c.table_name == "entries")
            .all(|c| { c.new_values.contains("checkin_id") && !c.new_values.contains("amount") })
    );
    // Net worth is unchanged, and the date is gone from the history.
    assert_eq!(worth(&f, "2026-09-30"), w1);
    assert_eq!(worth(&f, TODAY), w2);
    let ledger = Ledger::load(&f.db).unwrap();
    assert!(!ledger.checkin_dates().contains(&d("2026-09-30")));
}

#[test]
fn importing_again_brings_a_deleted_imported_snapshot_back() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("example.xlsx");
    write_example_workbook(&path);
    let book = read_workbook(&path).unwrap();
    let map = propose_map(&book);
    let mut db = Db::open_in_memory().unwrap();
    db.write(|w| import_workbook(w, &book, &map)).unwrap();

    let first = db.checkins().unwrap()[0].clone();
    let linked = db.entries_for_checkin(first.id).unwrap().len();
    assert!(linked > 0);
    let entries = db.entries().unwrap().len();
    let checkins = db.checkins().unwrap().len();

    delete_snapshot(&mut db, &first.id.to_string(), today_date(), CAD).unwrap();
    assert_eq!(db.checkins().unwrap().len(), checkins - 1);
    assert_eq!(db.entries().unwrap().len(), entries);

    db.write(|w| import_workbook(w, &book, &map)).unwrap();
    assert_eq!(db.checkins().unwrap().len(), checkins);
    assert_eq!(db.entries().unwrap().len(), entries);
    let back = db.checkins().unwrap()[0].clone();
    assert_eq!(back.date, first.date);
    assert_eq!(db.entries_for_checkin(back.id).unwrap().len(), linked);
}

#[test]
fn each_category_shows_what_it_added_to_the_change() {
    let mut f = fixture();
    with_recorded(&mut f);
    let (chequing, broker) = (f.chequing.clone(), f.broker.clone());
    let mortgage_type = f.db.account_types().unwrap();
    let mortgage_type = mortgage_type.iter().find(|t| t.name == "Mortgage").unwrap();
    f.db.write(|w| {
        let loan = Account::new("Home loan", mortgage_type.id, Currency::CAD);
        w.create_account(&loan)?;
        for (date, owed) in [("2026-10-31", dec!(500)), ("2026-11-30", dec!(400))] {
            w.save_entry(&Entry::new(
                &loan,
                d(date),
                vec![EntryPart::new(PartKind::Other, cad(owed))],
            ))?;
        }
        // 100 USD of brokerage cash bought shares, at 1.30: Cash down 130.
        w.save_entry(&Entry::new(
            &broker,
            d("2026-11-30"),
            vec![
                EntryPart::new(PartKind::Cash, usd(dec!(0))),
                EntryPart::new(PartKind::Invested, usd(dec!(1000))),
            ],
        ))?;
        w.save_entry(&Entry::new(
            &chequing,
            d("2026-11-30"),
            vec![EntryPart::new(PartKind::Cash, cad(dec!(1400)))],
        ))
    })
    .unwrap();
    let s = screen(&f);
    assert_eq!(
        s.categories,
        ["Cash", "Investment", "Property", "Loans & cards"]
    );
    let texts = |i: usize| -> Vec<&str> {
        s.rows[i]
            .category_changes
            .iter()
            .map(|a| a.text.as_str())
            .collect()
    };
    // 2026-12-01 against 2026-10-31: chequing +150, 130 from Cash to
    // Investment, 100 of the loan paid off.
    assert_eq!(texts(0), ["+20.00", "+130.00", "0.00", "+100.00"]);
    assert_eq!(s.rows[0].change.as_ref().unwrap().text, "+250.00");
    // The oldest has nothing to compare with.
    assert!(s.rows[2].category_changes.is_empty());
}

/// The dates marked as closing their year, oldest first, on `today`.
fn year_ends_on(dates: &[&str], today: &str) -> Vec<String> {
    let mut f = fixture();
    f.db.write(|w| {
        for date in dates {
            w.create_checkin(&Checkin::new(d(date)))?;
        }
        Ok(())
    })
    .unwrap();
    let mut found: Vec<String> = snapshots_screen(&f.db, d(today), CAD)
        .unwrap()
        .rows
        .into_iter()
        .filter(|r| r.year_end)
        .map(|r| r.date)
        .collect();
    found.reverse();
    found
}

#[test]
fn the_last_snapshot_of_each_year_closes_it() {
    // The fixture adds its own snapshot on 2026-09-30.
    let dates = [
        "2022-04-01",
        "2023-03-01",
        "2023-12-28",
        "2024-10-01",
        // Recorded in the first week of January: still 2024's.
        "2025-01-07",
        // Past that week, it is 2025's own.
        "2025-01-08",
    ];
    assert_eq!(
        year_ends_on(&dates, "2026-12-01"),
        ["2022-04-01", "2023-12-28", "2025-01-07", "2025-01-08"]
    );
}

#[test]
fn the_running_year_is_closed_only_by_a_december_snapshot() {
    assert!(year_ends_on(&[], "2026-12-31").is_empty());
    assert_eq!(year_ends_on(&["2026-12-01"], "2026-12-31"), ["2026-12-01"]);
    // In January the year before is over, whatever its last month was.
    assert_eq!(year_ends_on(&[], "2027-01-03"), ["2026-09-30"]);
}

/// Every figure on every row is the History figure for that date, as shown.
fn assert_figures_match_history(f: &Fixture, s: &SnapshotsScreen) {
    let history = Ledger::load(&f.db).unwrap().history(Currency::CAD).unwrap();
    assert_eq!(s.rows.len(), history.len());
    // Newest first here, oldest first there.
    for (row, expected) in s.rows.iter().rev().zip(&history) {
        assert_eq!(row.date, expected.date.to_string());
        for (shown, exact) in [
            (&row.growth.avg_monthly, expected.avg_monthly_since_start),
            (&row.growth.yoy_change, expected.yoy_change),
            (&row.growth.avg_monthly_2y, expected.avg_monthly_2y),
            (&row.growth.current_monthly, expected.current_monthly),
        ] {
            let shown = shown.as_ref().map(|a| a.text.trim_start_matches('+'));
            let exact = exact.map(|m| money_text(m.amount));
            assert_eq!(shown, exact.as_deref(), "{}", row.date);
        }
    }
}

#[test]
fn each_row_has_the_history_tables_growth_figures() {
    let mut f = fixture();
    with_recorded(&mut f);
    let s = screen(&f);
    assert_figures_match_history(&f, &s);
    // 2026-10-31: 250 more than on 2026-09-30, 31 days before.
    let october = &s.rows[1].growth;
    assert_eq!(october.current_monthly.as_ref().unwrap().text, "+241.94");
    assert_eq!(october.avg_monthly.as_ref().unwrap().text, "+241.94");
    // Less than a year of history.
    assert_eq!(october.yoy, None);
    assert_eq!(s.rows[2].growth, SnapshotGrowth::default());
}

#[test]
fn growth_a_year_on_is_a_percentage() {
    let mut f = fixture();
    let chequing = f.chequing.clone();
    f.db.write(|w| {
        let e = Entry::new(
            &chequing,
            d("2027-09-30"),
            vec![EntryPart::new(PartKind::Cash, cad(dec!(31230)))],
        );
        w.save_entry(&e)?;
        w.create_checkin(&Checkin::new(d("2027-09-30")))
    })
    .unwrap();
    let s = snapshots_screen(&f.db, d("2027-10-01"), CAD).unwrap();
    // 30,230 more than a year before, on 302,300.
    let yoy = s.rows[0].growth.yoy.as_ref().unwrap();
    assert_eq!((yoy.value.as_str(), yoy.text.as_str()), ("10.0", "+10.0%"));
    let change = s.rows[0].growth.yoy_change.as_ref().unwrap();
    assert_eq!(change.text, "+30,230.00");

    let chequing = f.chequing.clone();
    f.db.write(|w| {
        let e = Entry::new(
            &chequing,
            d("2028-09-30"),
            vec![EntryPart::new(PartKind::Cash, cad(dec!(91690)))],
        );
        w.save_entry(&e)?;
        w.create_checkin(&Checkin::new(d("2028-09-30")))
    })
    .unwrap();
    let s = snapshots_screen(&f.db, d("2028-10-01"), CAD).unwrap();
    assert_figures_match_history(&f, &s);
    let growth = &s.rows[0].growth;
    // 90,690 more than two years (731 days) before; 60,460 more than one.
    assert_eq!(growth.avg_monthly_2y.as_ref().unwrap().text, "+3,721.89");
    assert_eq!(growth.current_monthly.as_ref().unwrap().text, "+4,955.74");
}

#[test]
fn history_notes_are_on_their_dates_row() {
    let mut f = fixture();
    let chequing = f.chequing.id;
    f.db.write(|w| {
        w.create_annotation(&Annotation::new(d("2026-09-30"), None, "a made up note"))?;
        // A note on one account is not a History note.
        w.create_annotation(&Annotation::new(d("2026-09-30"), Some(chequing), "other"))
    })
    .unwrap();
    assert_eq!(screen(&f).rows[0].history_notes, ["a made up note"]);
    let history = history_screen(&f.db, today_date(), CAD).unwrap();
    let row = history
        .rows
        .iter()
        .find(|r| r.date == "2026-09-30")
        .unwrap();
    assert_eq!(row.notes, ["a made up note"]);
}

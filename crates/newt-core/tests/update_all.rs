//! Specs 010 and 026: Balance unchanged, its undo, and the rate box. All data
//! is made up, and no test uses the internet.

mod support;

use newt_core::fx::{FetchError, RateSource};
use newt_core::model::*;
use newt_core::screens::*;
use newt_core::{Currency, Db, Queries};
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

fn unchanged(f: &mut Fixture, account: &Account) -> Result<RowUndo, ScreenError> {
    save_unchanged_row(&mut f.db, &account.id.to_string(), today_date(), CAD)
}

// ---------------------------------------------------------------------------
// Balance unchanged.

#[test]
fn balance_unchanged_copies_the_latest_entry_with_new_part_ids_and_no_rate() {
    let mut f = fixture();
    let latest = f.db.entry_on(f.house.id, d("2026-09-30")).unwrap().unwrap();
    let before = f.db.changes().unwrap().len();
    let house = f.house.clone();
    let undo = unchanged(&mut f, &house).unwrap();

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
            .all(|c| c.table_name == "entries" || c.table_name == "entry_holdings")
    );
    assert!(!new_changes.is_empty());
    assert_eq!(undo.entry_id, entry.id.to_string());
    assert!(undo.previous.is_none());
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
    unchanged(&mut f, &account).unwrap();
    let entry = f.db.entry_on(account.id, d(TODAY)).unwrap().unwrap();
    assert_eq!(entry.parts[0].value, usd(dec!(100)));
    assert!(f.db.fx_rates().unwrap().is_empty());
}

#[test]
fn undoing_balance_unchanged_deletes_the_entry() {
    let mut f = fixture();
    let chequing = f.chequing.clone();
    let undo = unchanged(&mut f, &chequing).unwrap();
    assert!(f.db.entry_on(chequing.id, d(TODAY)).unwrap().is_some());
    undo_update_row(&mut f.db, &undo).unwrap();
    assert!(f.db.entry_on(chequing.id, d(TODAY)).unwrap().is_none());
}

#[test]
fn balance_unchanged_refusals_write_nothing() {
    let mut f = fixture();
    let before = f.db.changes().unwrap().len();
    let visa =
        f.db.accounts()
            .unwrap()
            .into_iter()
            .find(|a| a.name == "Visa")
            .unwrap();

    let no_entry = unchanged(&mut f, &visa).unwrap_err();
    assert!(no_entry.message.contains("no balance yet"));

    // Already updated since the snapshot.
    let chequing = f.chequing.clone();
    unchanged(&mut f, &chequing).unwrap();
    let after_first = f.db.changes().unwrap().len();
    let fresh = unchanged(&mut f, &chequing).unwrap_err();
    assert!(fresh.message.contains("already updated"));

    // A closed account isn't open today.
    let old = f.old.clone();
    assert_eq!(unchanged(&mut f, &old).unwrap_err().field, None);

    assert!(before < after_first);
    assert_eq!(f.db.changes().unwrap().len(), after_first);
}

#[test]
fn a_typed_rate_is_stored_as_manual_for_its_date() {
    let mut f = fixture();
    save_manual_rate(&mut f.db, TODAY, "1.3612").unwrap();
    let stored =
        f.db.fx_rate_on(d(TODAY), Currency::USD, Currency::CAD)
            .unwrap()
            .unwrap();
    assert_eq!(stored.rate, dec!(1.3612));
    assert_eq!(stored.source, FxSource::Manual);

    let before = f.db.changes().unwrap().len();
    for bad in ["abc", "0", "-1", ""] {
        let err = save_manual_rate(&mut f.db, TODAY, bad).unwrap_err();
        assert_eq!(err.field.as_deref(), Some("rate"), "{bad}");
    }
    assert_eq!(
        save_manual_rate(&mut f.db, "nope", "1.4")
            .unwrap_err()
            .field
            .as_deref(),
        Some("date")
    );
    assert_eq!(f.db.changes().unwrap().len(), before);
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

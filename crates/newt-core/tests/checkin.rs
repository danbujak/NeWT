//! Spec 010: Update all, the check-in screen. The draft, its preview, the
//! rate and saving. All data is made up, and no test uses the internet.

use chrono::NaiveDate;
use newt_core::fx::{FetchError, RateSource};
use newt_core::model::*;
use newt_core::screens::*;
use newt_core::{Currency, Db, Money, Ownership, Queries};
use rust_decimal::dec;

fn d(text: &str) -> NaiveDate {
    text.parse().unwrap()
}

const TODAY: &str = "2026-12-20";
const CAD: &str = "CAD";

fn today() -> NaiveDate {
    d(TODAY)
}

/// Made-up accounts, with one check-in on 2026-09-30 at 1 USD = 1.30 CAD:
///
/// | Row | Account | Type | Last entry |
/// | 0 | Chequing (Example Bank) | Cash | 1,000 CAD |
/// | 1 | Brokerage (Example Broker) | Investment | cash 100 USD + invested 900 USD |
/// | 2 | 12 Main St. | Property | 600,000 CAD, 50% yours, book value 400,000 |
/// | 3 | Visa | Credit card | none |
///
/// Plus an account closed on 2026-01-01, which Update all leaves out.
/// Net worth on 2026-09-30: 1,000 + 1,000 × 1.30 + 300,000 = 302,300 CAD.
struct Fixture {
    db: Db,
    chequing: Account,
    broker: Account,
}

fn type_id(db: &Db, name: &str) -> newt_core::ids::AccountTypeId {
    db.account_types()
        .unwrap()
        .into_iter()
        .find(|t| t.name == name)
        .unwrap()
        .id
}

fn cad(amount: rust_decimal::Decimal) -> Money {
    Money::new(amount, Currency::CAD)
}

fn usd(amount: rust_decimal::Decimal) -> Money {
    Money::new(amount, Currency::USD)
}

fn fixture_in(mut db: Db) -> Fixture {
    let mut chequing = Account::new("Chequing", type_id(&db, "Cash"), Currency::CAD);
    chequing.institution = Some("Example Bank".into());
    let mut broker = Account::new("Brokerage", type_id(&db, "Investment"), Currency::USD);
    broker.institution = Some("Example Broker".into());
    let house = Account::new("12 Main St.", type_id(&db, "Property"), Currency::CAD);
    let visa = Account::new("Visa", type_id(&db, "Credit card"), Currency::CAD);
    let mut old = Account::new("Old savings", type_id(&db, "Cash"), Currency::CAD);
    old.closed_on = Some(d("2026-01-01"));
    db.write(|w| {
        for a in [&chequing, &broker, &house, &visa, &old] {
            w.create_account(a)?;
        }
        let checkin = w.create_checkin(&Checkin::new(d("2026-09-30")))?;
        w.save_fx_rate(&FxRate::new(
            d("2026-09-30"),
            Currency::USD,
            Currency::CAD,
            dec!(1.30),
            FxSource::Import,
        ))?;
        let mut e = Entry::new(
            &chequing,
            d("2026-09-30"),
            vec![EntryPart::new(PartKind::Cash, cad(dec!(1000)))],
        );
        e.checkin_id = Some(checkin);
        w.save_entry(&e)?;
        let mut e = Entry::new(
            &broker,
            d("2026-09-30"),
            vec![
                EntryPart::new(PartKind::Cash, usd(dec!(100))),
                EntryPart::new(PartKind::Invested, usd(dec!(900))),
            ],
        );
        e.checkin_id = Some(checkin);
        w.save_entry(&e)?;
        let mut e = Entry::new(
            &house,
            d("2026-09-30"),
            vec![EntryPart::new(PartKind::Other, cad(dec!(600000)))],
        );
        e.checkin_id = Some(checkin);
        e.ownership = Ownership::new(dec!(0.5)).unwrap();
        e.book_value = Some(dec!(400000));
        w.save_entry(&e)?;
        Ok(())
    })
    .unwrap();
    Fixture {
        db,
        chequing,
        broker,
    }
}

fn fixture() -> Fixture {
    fixture_in(Db::open_in_memory().unwrap())
}

impl Fixture {
    fn screen(&self) -> CheckinScreen {
        checkin_screen(&self.db, today(), CAD).unwrap()
    }

    fn draft(&self) -> CheckinDraft {
        self.screen().draft
    }

    fn update(&mut self, draft: CheckinDraft) -> CheckinState {
        update_checkin_draft(&mut self.db, draft, today(), CAD).unwrap()
    }

    fn save(&mut self, draft: CheckinDraft) -> Result<SavedCheckin, ScreenError> {
        save_checkin(&mut self.db, draft, today(), CAD)
    }

    fn stored_draft(&self) -> Option<String> {
        self.db.local_setting(DRAFT_KEY).unwrap()
    }
}

fn set_status(draft: &mut CheckinDraft, statuses: [RowStatus; 4]) {
    for (row, status) in draft.rows.iter_mut().zip(statuses) {
        row.status = status;
    }
}

fn type_rate(draft: &mut CheckinDraft, rate: &str) {
    draft.fx_rate = rate.into();
    draft.fx_typed = true;
}

fn fields(errors: &[ScreenError]) -> Vec<String> {
    errors
        .iter()
        .map(|e| e.field.clone().unwrap_or_default())
        .collect()
}

use RowStatus::{Confirmed, Open, Skipped};

// ---------------------------------------------------------------------------
// A fresh draft.

#[test]
fn a_fresh_draft_lists_every_open_account_from_its_latest_entry() {
    let f = fixture();
    let screen = f.screen();

    let types: Vec<&str> = screen
        .sections
        .iter()
        .map(|s| s.type_name.as_str())
        .collect();
    assert_eq!(types, ["Cash", "Investment", "Property", "Credit card"]);
    let names: Vec<&str> = screen
        .sections
        .iter()
        .flat_map(|s| s.accounts.iter().map(|a| a.name.as_str()))
        .collect();
    assert_eq!(names, ["Chequing", "Brokerage", "12 Main St.", "Visa"]);

    let draft = &screen.draft;
    assert_eq!(draft.version, DRAFT_VERSION);
    assert_eq!(draft.date, TODAY);
    assert_eq!(draft.fx_rate, "");
    assert!(draft.rows.iter().all(|r| r.status == Open));
    let amounts: Vec<Vec<(&str, &str, &str)>> = draft
        .rows
        .iter()
        .map(|r| {
            r.parts
                .iter()
                .map(|p| (p.kind.as_str(), p.currency.as_str(), p.amount.as_str()))
                .collect()
        })
        .collect();
    assert_eq!(
        amounts,
        vec![
            vec![("cash", "CAD", "1000")],
            vec![("cash", "USD", "100"), ("invested", "USD", "900")],
            vec![("other", "CAD", "600000")],
            // No entry yet: one part of the type's default kind, at 0.
            vec![("other", "CAD", "0")],
        ]
    );
    assert_eq!(draft.rows[2].ownership, "50");
    assert_eq!(draft.rows[2].book_value, "400000");

    let accounts: Vec<&CheckinAccount> = screen
        .sections
        .iter()
        .flat_map(|s| s.accounts.iter())
        .collect();
    assert_eq!(
        accounts.iter().map(|a| a.row).collect::<Vec<_>>(),
        [0, 1, 2, 3]
    );
    assert_eq!(accounts[1].last_balance.as_ref().unwrap().text, "1,000.00");
    assert_eq!(accounts[1].last_balance.as_ref().unwrap().currency, "USD");
    assert_eq!(accounts[1].last_on.as_deref(), Some("2026-09-30"));
    assert_eq!(accounts[3].last_balance, None);
    assert_eq!(
        accounts
            .iter()
            .map(|a| a.show_ownership)
            .collect::<Vec<_>>(),
        [false, false, true, false]
    );
    assert_eq!(
        accounts
            .iter()
            .map(|a| a.show_book_value)
            .collect::<Vec<_>>(),
        [false, false, true, false]
    );

    // Nothing is stored until the first change, and the rate is to be fetched.
    assert_eq!(f.stored_draft(), None);
    assert!(screen.preview.rate_needs_fetch);
    assert_eq!(screen.preview.left, 4);
    assert!(!screen.preview.ready);
    assert_eq!(
        screen.preview.to_do.as_deref(),
        Some("4 to confirm or skip")
    );
}

// ---------------------------------------------------------------------------
// The preview.

#[test]
fn the_preview_adds_up_the_typed_balances_and_shows_differences() {
    let mut f = fixture();
    let mut draft = f.draft();
    draft.rows[0].parts[0].amount = "1,500.00".into();
    type_rate(&mut draft, "1.40");
    let state = f.update(draft);
    let p = &state.preview;

    // 1,500 + (100 + 900) × 1.40 + 50% of 600,000 − 0 = 302,900 CAD.
    let nw = p.net_worth.as_ref().unwrap();
    assert_eq!(
        (nw.amount.as_str(), nw.currency.as_str()),
        ("302900", "CAD")
    );
    assert_eq!(p.last_checkin.as_deref(), Some("2026-09-30"));
    // Against 302,300 CAD on 2026-09-30, at that day's rate of 1.30.
    assert_eq!(p.change.as_ref().unwrap().text, "+600.00");
    assert_eq!(p.fx_tag.as_deref(), Some("Typed by you"));
    assert!(!p.rate_needs_fetch);

    let chequing = &p.rows[0].parts[0];
    assert!(chequing.changed);
    assert_eq!(chequing.difference.as_ref().unwrap().text, "+500.00");
    assert_eq!(chequing.difference.as_ref().unwrap().currency, "CAD");
    assert!(!p.rows[1].parts[0].changed);
    assert_eq!(p.rows[1].parts[0].difference, None);
    assert!(p.errors.is_empty());
}

#[test]
fn a_skipped_row_counts_with_its_stored_balance() {
    let mut f = fixture();
    let mut draft = f.draft();
    draft.rows[0].parts[0].amount = "5000".into();
    draft.rows[0].status = Skipped;
    // Even a bad amount on a skipped row isn't checked.
    draft.rows[0].parts[0].amount = "lots".into();
    type_rate(&mut draft, "1.40");
    let p = f.update(draft).preview;
    assert!(p.errors.is_empty());
    // 1,000 + 1,400 + 300,000.
    assert_eq!(p.net_worth.unwrap().amount, "302400");
    assert_eq!((p.skipped, p.left), (1, 3));
}

#[test]
fn errors_name_their_field_and_a_confirmed_row_with_one_goes_back_to_open() {
    let mut f = fixture();
    let mut draft = f.draft();
    draft.rows[0].parts[0].amount = "12k".into();
    draft.rows[0].status = Confirmed;
    draft.rows[2].ownership = "0".into();
    draft.rows[2].book_value = "lots".into();
    draft.rows[1].parts.push(DraftPart {
        kind: "cash".into(),
        currency: "usd".into(),
        amount: "5".into(),
        added: true,
    });
    draft.fx_rate = "-1".into();
    draft.fx_typed = true;
    draft.date = "31/12/2026".into();
    let state = f.update(draft);
    let p = &state.preview;

    assert_eq!(
        fields(&p.errors),
        [
            "date",
            "fx_rate",
            "rows.0.parts.0.amount",
            "rows.0",
            "rows.1.parts",
            "rows.2.ownership",
            "rows.2.book_value",
        ]
    );
    assert_eq!(p.errors[3].message, "fix this row before confirming");
    assert_eq!(state.draft.rows[0].status, Open);
    assert_eq!(p.rows[0].status, Open);
    assert_eq!(p.net_worth, None);
    assert_eq!(p.to_do.as_deref(), Some("7 fields to fix"));
    assert!(!p.ready);
}

#[test]
fn a_missing_rate_is_named_rather_than_guessed() {
    let mut f = fixture();
    // No rate in the box and none stored: an account in EUR can't be valued.
    let mut euro = Account::new(
        "Euro savings",
        type_id(&f.db, "Cash"),
        Currency::new("EUR").unwrap(),
    );
    euro.institution = Some("Example Bank".into());
    f.db.write(|w| w.create_account(&euro)).unwrap();
    let mut draft = f.draft();
    let row = draft
        .rows
        .iter_mut()
        .find(|r| r.account_id == euro.id.to_string())
        .unwrap();
    row.parts[0].amount = "100".into();
    let p = f.update(draft).preview;
    assert_eq!(p.net_worth, None);
    assert_eq!(p.missing_rates, ["EUR to CAD"]);
}

// ---------------------------------------------------------------------------
// The draft is kept.

#[test]
fn the_draft_survives_closing_and_reopening_the_database() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("newt.db");
    let mut f = fixture_in(Db::open(&path).unwrap());
    let mut draft = f.draft();
    draft.rows[0].parts[0].amount = "1,234.56".into();
    draft.rows[0].status = Confirmed;
    draft.rows[3].status = Skipped;
    type_rate(&mut draft, "1.41");
    let kept = f.update(draft).draft;
    assert!(f.stored_draft().is_some());
    drop(f);

    let db = Db::open(&path).unwrap();
    let reopened = checkin_screen(&db, today(), CAD).unwrap();
    assert_eq!(reopened.draft, kept);
    assert_eq!(reopened.preview.confirmed, 1);
    assert_eq!(reopened.preview.skipped, 1);
    // Saving a draft is never logged.
    assert!(
        db.changes()
            .unwrap()
            .iter()
            .all(|c| c.table_name != "local_settings")
    );
}

#[test]
fn the_stored_draft_is_brought_up_to_date_with_the_accounts() {
    let mut f = fixture();
    let mut draft = f.draft();
    draft.rows[1].status = Skipped;
    f.update(draft);

    // A new account, and the chequing account closed.
    let mut savings = Account::new("Savings", type_id(&f.db, "Cash"), Currency::CAD);
    savings.institution = Some("Example Bank".into());
    let mut chequing = f.chequing.clone();
    chequing.closed_on = Some(d("2026-12-01"));
    f.db.write(|w| {
        w.create_account(&savings)?;
        w.update_account(&chequing)
    })
    .unwrap();

    let screen = f.screen();
    let ids: Vec<&str> = screen
        .draft
        .rows
        .iter()
        .map(|r| r.account_id.as_str())
        .collect();
    assert_eq!(ids[0], savings.id.to_string());
    assert_eq!(ids[1], f.broker.id.to_string());
    assert_eq!(ids.len(), 4);
    assert!(!ids.contains(&f.chequing.id.to_string().as_str()));
    assert_eq!(screen.draft.rows[1].status, Skipped);
    assert_eq!(screen.draft.rows[0].status, Open);
}

#[test]
fn start_over_discards_the_draft() {
    let mut f = fixture();
    let mut draft = f.draft();
    draft.rows[0].status = Skipped;
    f.update(draft);
    discard_checkin_draft(&mut f.db).unwrap();
    assert_eq!(f.stored_draft(), None);
    assert_eq!(f.draft().rows[0].status, Open);
}

#[test]
fn a_draft_in_an_older_shape_is_replaced_by_a_fresh_one() {
    let mut f = fixture();
    f.db.write(|w| w.set_local_setting(DRAFT_KEY, r#"{"v":2,"rows":"?"}"#))
        .unwrap();
    assert_eq!(f.draft().rows.len(), 4);
}

// ---------------------------------------------------------------------------
// The rate.

/// Serves one made-up Bank of Canada rate: 1.3750 on Friday 2026-12-18.
struct FakeBank(Result<(), FetchError>);

impl RateSource for FakeBank {
    fn observations(
        &self,
        _series: &str,
        _start: NaiveDate,
        _end: NaiveDate,
    ) -> Result<String, FetchError> {
        self.0.clone()?;
        Ok(r#"{"observations":[{"d":"2026-12-18","FXUSDCAD":{"v":"1.3750"}}]}"#.into())
    }
}

fn fetch(f: &mut Fixture, draft: CheckinDraft) -> Result<CheckinState, ScreenError> {
    let fetched = fetch_checkin_rate(&FakeBank(Ok(())), &draft.date)?;
    apply_checkin_rate(&mut f.db, draft, &fetched, today(), CAD)
}

#[test]
fn a_fetched_rate_is_stored_tagged_and_cleared_when_the_date_changes() {
    let mut f = fixture();
    let draft = f.draft();
    let state = fetch(&mut f, draft).unwrap();
    assert_eq!(state.draft.fx_rate, "1.375");
    assert!(!state.draft.fx_typed);
    assert_eq!(state.draft.fx_for, TODAY);
    assert_eq!(
        state.preview.fx_tag.as_deref(),
        Some("Bank of Canada, 2026-12-18")
    );
    assert!(!state.preview.rate_needs_fetch);
    let stored =
        f.db.fx_rate_on(d("2026-12-18"), Currency::USD, Currency::CAD)
            .unwrap()
            .unwrap();
    assert_eq!(
        (stored.rate, stored.source),
        (dec!(1.3750), FxSource::BankOfCanada)
    );

    let mut moved = state.draft;
    moved.date = "2026-12-01".into();
    let state = f.update(moved);
    assert_eq!(state.draft.fx_rate, "");
    assert_eq!(state.preview.fx_tag, None);
    assert!(state.preview.rate_needs_fetch);

    // A typed rate stays when the date changes.
    let mut typed = state.draft;
    type_rate(&mut typed, "1.36");
    typed.date = "2026-12-02".into();
    let state = f.update(typed);
    assert_eq!(state.draft.fx_rate, "1.36");
    assert!(!state.preview.rate_needs_fetch);
}

#[test]
fn a_fetch_keeps_a_rate_typed_by_hand_for_that_day() {
    let mut f = fixture();
    f.db.write(|w| {
        w.save_fx_rate(&FxRate::new(
            d("2026-12-18"),
            Currency::USD,
            Currency::CAD,
            dec!(1.38),
            FxSource::Manual,
        ))
    })
    .unwrap();
    let draft = f.draft();
    let state = fetch(&mut f, draft).unwrap();
    assert_eq!(state.draft.fx_rate, "1.38");
    assert_eq!(
        state.preview.fx_tag.as_deref(),
        Some("typed by hand, 2026-12-18")
    );
}

#[test]
fn a_failed_fetch_changes_nothing() {
    let f = fixture();
    let error = fetch_checkin_rate(
        &FakeBank(Err(FetchError::Unreachable("offline".into()))),
        TODAY,
    )
    .unwrap_err();
    assert_eq!(error.field.as_deref(), Some("fx_rate"));
    assert!(error.message.contains("type the rate instead"));
    assert!(
        f.db.fx_rates()
            .unwrap()
            .iter()
            .all(|r| r.date != d("2026-12-18"))
    );
    assert_eq!(f.stored_draft(), None);
}

#[test]
fn a_fetch_for_a_date_the_draft_no_longer_has_is_ignored() {
    let mut f = fixture();
    let fetched = fetch_checkin_rate(&FakeBank(Ok(())), TODAY).unwrap();
    let mut draft = f.draft();
    draft.date = "2026-12-01".into();
    let state = apply_checkin_rate(&mut f.db, draft, &fetched, today(), CAD).unwrap();
    assert_eq!(state.draft.fx_rate, "");
    assert!(
        f.db.fx_rate_on(d("2026-12-18"), Currency::USD, Currency::CAD)
            .unwrap()
            .is_none()
    );
}

// ---------------------------------------------------------------------------
// Saving.

#[test]
fn save_refuses_rows_left_open_an_empty_check_in_and_a_missing_rate() {
    let mut f = fixture();

    let mut draft = f.draft();
    set_status(&mut draft, [Confirmed, Open, Skipped, Open]);
    let error = f.save(draft).unwrap_err();
    assert_eq!(error.field, None);
    assert_eq!(error.message, "2 accounts still need Confirm or Skip");

    let mut draft = f.draft();
    set_status(&mut draft, [Skipped; 4]);
    let error = f.save(draft).unwrap_err();
    assert!(error.message.starts_with("confirm at least one account"));

    // The brokerage is in USD, so confirming it needs the rate.
    let mut draft = f.draft();
    set_status(&mut draft, [Skipped, Confirmed, Skipped, Skipped]);
    let state = f.update(draft.clone());
    assert!(state.preview.rate_needed);
    assert_eq!(
        state.preview.to_do.as_deref(),
        Some("Type the USD to CAD rate, or fetch it")
    );
    let error = f.save(draft).unwrap_err();
    assert_eq!(error.field.as_deref(), Some("fx_rate"));

    // A CAD account alone doesn't.
    let mut draft = f.draft();
    set_status(&mut draft, [Confirmed, Skipped, Skipped, Skipped]);
    assert!(f.update(draft).preview.ready);

    assert_eq!(f.db.checkins().unwrap().len(), 1);
}

#[test]
fn save_writes_the_check_in_its_entries_and_the_typed_rate_and_deletes_the_draft() {
    let mut f = fixture();
    let changes_before = f.db.changes().unwrap().len();
    let mut draft = f.draft();
    draft.rows[0].parts[0].amount = "1,500".into();
    draft.rows[1].parts.push(DraftPart {
        kind: "cash".into(),
        currency: "CAD".into(),
        amount: "50".into(),
        added: true,
    });
    set_status(&mut draft, [Confirmed, Confirmed, Skipped, Skipped]);
    type_rate(&mut draft, "1.40");
    let state = f.update(draft);
    assert!(state.preview.ready, "{:?}", state.preview.to_do);

    let saved = f.save(state.draft).unwrap();
    assert_eq!(saved.date, TODAY);
    assert_eq!((saved.entries, saved.skipped), (2, 2));

    let checkins = f.db.checkins().unwrap();
    assert_eq!(checkins.len(), 2);
    let checkin = checkins.iter().find(|c| c.date == today()).unwrap();
    assert_eq!(checkin.id.to_string(), saved.checkin_id);

    let on_date: Vec<Entry> =
        f.db.entries()
            .unwrap()
            .into_iter()
            .filter(|e| e.date == today())
            .collect();
    assert_eq!(on_date.len(), 2);
    assert!(on_date.iter().all(|e| e.checkin_id == Some(checkin.id)));
    let chequing = on_date
        .iter()
        .find(|e| e.account_id == f.chequing.id)
        .unwrap();
    assert_eq!(chequing.parts[0].value, cad(dec!(1500)));
    let broker = on_date
        .iter()
        .find(|e| e.account_id == f.broker.id)
        .unwrap();
    assert_eq!(broker.parts.len(), 3);

    let rate =
        f.db.fx_rate_on(today(), Currency::USD, Currency::CAD)
            .unwrap()
            .unwrap();
    assert_eq!((rate.rate, rate.source), (dec!(1.40), FxSource::Manual));
    assert_eq!(f.stored_draft(), None);

    // Logged: the check-in, the rate, 2 entries and 4 parts.
    let tables: Vec<String> = f.db.changes().unwrap()[changes_before..]
        .iter()
        .map(|c| c.table_name.clone())
        .collect();
    assert_eq!(tables.iter().filter(|t| *t == "checkins").count(), 1);
    assert_eq!(tables.iter().filter(|t| *t == "fx_rates").count(), 1);
    assert_eq!(tables.iter().filter(|t| *t == "entries").count(), 2);
    assert_eq!(tables.iter().filter(|t| *t == "entry_parts").count(), 4);

    // The next draft starts from the new balances.
    assert_eq!(f.draft().rows[0].parts[0].amount, "1500");
}

#[test]
fn a_save_that_fails_part_way_writes_nothing_and_keeps_the_draft() {
    let mut f = fixture();
    let mut draft = f.draft();
    draft.date = "2026-12-31".into();
    set_status(&mut draft, [Confirmed, Skipped, Confirmed, Skipped]);
    let state = f.update(draft);
    assert!(state.preview.ready);

    // The chequing account closes after today but before the check-in date.
    let mut chequing = f.chequing.clone();
    chequing.closed_on = Some(d("2026-12-24"));
    f.db.write(|w| w.update_account(&chequing)).unwrap();
    let changes_before = f.db.changes().unwrap().len();

    let error = f.save(state.draft).unwrap_err();
    assert_eq!(error.field.as_deref(), Some("rows.0"));
    assert!(
        error.message.contains("closed on 2026-12-24"),
        "{}",
        error.message
    );
    assert_eq!(f.db.checkins().unwrap().len(), 1);
    assert_eq!(f.db.changes().unwrap().len(), changes_before);
    assert!(f.stored_draft().is_some());
}

#[test]
fn saving_onto_a_check_in_date_reuses_it_and_updates_same_day_entries() {
    let mut f = fixture();
    let old =
        f.db.entry_on(f.chequing.id, d("2026-09-30"))
            .unwrap()
            .unwrap();
    let mut noted = old.clone();
    noted.notes = Some("Made-up note".into());
    f.db.write(|w| w.save_entry(&noted)).unwrap();

    let mut draft = f.draft();
    draft.date = "2026-09-30".into();
    draft.rows[0].parts[0].amount = "1200".into();
    set_status(&mut draft, [Confirmed, Skipped, Skipped, Skipped]);
    f.save(draft).unwrap();

    assert_eq!(f.db.checkins().unwrap().len(), 1);
    let updated =
        f.db.entry_on(f.chequing.id, d("2026-09-30"))
            .unwrap()
            .unwrap();
    assert_eq!(updated.id, old.id);
    assert_eq!(updated.parts[0].id, old.parts[0].id);
    assert_eq!(updated.parts[0].value, cad(dec!(1200)));
    assert_eq!(updated.notes.as_deref(), Some("Made-up note"));
    assert_eq!(updated.checkin_id, old.checkin_id);
}

#[test]
fn ownership_and_book_value_typed_in_a_row_are_saved() {
    let mut f = fixture();
    let mut draft = f.draft();
    draft.rows[2].ownership = "60".into();
    draft.rows[2].book_value = "410,000".into();
    draft.rows[2].parts[0].amount = "650000".into();
    set_status(&mut draft, [Skipped, Skipped, Confirmed, Skipped]);
    let house_id = draft.rows[2].account_id.clone();
    f.save(draft).unwrap();
    let house =
        f.db.entries()
            .unwrap()
            .into_iter()
            .find(|e| e.account_id.to_string() == house_id && e.date == today())
            .unwrap();
    assert_eq!(house.ownership.value(), dec!(0.6));
    assert_eq!(house.book_value, Some(dec!(410000)));
}

#[test]
fn a_fetched_rate_deleted_since_is_saved_with_the_check_in() {
    let mut f = fixture();
    let draft = f.draft();
    let mut draft = fetch(&mut f, draft).unwrap().draft;
    let fetched =
        f.db.fx_rate_on(d("2026-12-18"), Currency::USD, Currency::CAD)
            .unwrap()
            .unwrap();
    f.db.write(|w| w.delete_fx_rate(fetched.id)).unwrap();
    // The 2026-09-30 import rate would otherwise be used instead.
    f.db.write(|w| {
        let old = w
            .fx_rate_on(d("2026-09-30"), Currency::USD, Currency::CAD)?
            .unwrap();
        w.delete_fx_rate(old.id)
    })
    .unwrap();
    set_status(&mut draft, [Skipped, Confirmed, Skipped, Skipped]);
    f.save(draft).unwrap();
    let rate =
        f.db.fx_rate_in_force(today(), Currency::USD, Currency::CAD)
            .unwrap()
            .unwrap();
    assert_eq!((rate.rate, rate.date), (dec!(1.375), today()));
}

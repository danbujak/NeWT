//! Spec 019 part C: holdings rows in Update all. All data is made up, with
//! hand-worked numbers.

mod support;

use newt_core::model::*;
use newt_core::screens::*;
use newt_core::{Currency, Db, Queries};
use rust_decimal::dec;
use support::fixture::*;
use support::holdings::*;

struct H {
    f: Fixture,
    exa: String,
    usd: String,
    cad: String,
}

fn screen(h: &H, date: &str) -> UpdateAllScreen {
    update_all_screen(&h.f.db, date, today_date(), CAD).unwrap()
}

fn row(h: &H, date: &str, name: &str) -> UpdateRow {
    screen(h, date)
        .sections
        .into_iter()
        .flat_map(|s| s.accounts)
        .find(|r| r.name == name)
        .unwrap()
}

fn no_rate() -> RateBox {
    RateBox::default()
}

fn typed(rate: &str) -> RateBox {
    RateBox {
        rate: rate.into(),
        typed: true,
        for_date: TODAY.into(),
        ..RateBox::default()
    }
}

fn check(h: &H, input: &RowInput, rate: &RateBox) -> RowCheck {
    check_update_row(&h.f.db, TODAY, input, rate, today_date(), CAD).unwrap()
}

fn save(h: &mut H, input: &RowInput, rate: &RateBox) -> Result<RowSaved, ScreenError> {
    save_update_row(&mut h.f.db, TODAY, input, rate, today_date(), CAD)
}

fn line(security: &str, value: &str) -> RowHolding {
    RowHolding {
        security_id: security.into(),
        value: value.into(),
        quantity: String::new(),
        added: false,
    }
}

/// The fixture's Brokerage (USD, one 2026-09-30 snapshot at 1.30) with its
/// 2026-09-30 entry turned into holdings: EXA 900 USD and USD cash 100 USD.
fn app() -> H {
    let mut f = fixture();
    let exa = make_security(
        &mut f.db,
        SecurityKind::Invested,
        "EXA",
        Currency::USD,
        "US equity",
    );
    let usd = ensure_cash(&mut f.db, Currency::USD);
    let cad = ensure_cash(&mut f.db, Currency::CAD);
    let mut e =
        f.db.entry_on(f.broker.id, d("2026-09-30"))
            .unwrap()
            .unwrap();
    e.holdings = vec![holding(&exa, dec!(900)), holding(&usd, dec!(100))];
    e.parts.clear();
    f.db.write(|w| w.save_entry(&e)).unwrap();
    H {
        f,
        exa: exa.id.to_string(),
        usd: usd.id.to_string(),
        cad: cad.id.to_string(),
    }
}

fn stored_holdings(h: &H, account: &Account, date: &str) -> Vec<(String, String)> {
    let e = h.f.db.entry_on(account.id, d(date)).unwrap().unwrap();
    let mut v: Vec<_> = e
        .holdings
        .iter()
        .map(|x| {
            (
                h.f.db.security(x.security_id).unwrap().name,
                x.value.normalize().to_string(),
            )
        })
        .collect();
    v.sort();
    v
}

#[test]
fn a_holdings_row_starts_from_the_last_values() {
    let h = app();
    let r = row(&h, TODAY, "Brokerage");
    assert!(r.holdings_mode && !r.can_enter_holdings);
    assert!(r.start.use_holdings && r.start.parts.is_empty());
    let mut lines: Vec<(&str, &str)> = r
        .start
        .holdings
        .iter()
        .map(|x| (x.security_id.as_str(), x.value.as_str()))
        .collect();
    lines.sort();
    let mut want = vec![(h.exa.as_str(), "900"), (h.usd.as_str(), "100")];
    want.sort();
    assert_eq!(lines, want);
    assert_eq!(r.holdings.len(), 2);
    assert_eq!(r.holdings[0].class_label, "Equities / US equity");
    assert_eq!(r.holdings[1].class_label, "Cash");
    // A plain row offers Enter holdings; a liability does not.
    let chequing = row(&h, TODAY, "Chequing");
    assert!(!chequing.holdings_mode && chequing.can_enter_holdings);
    assert!(!row(&h, TODAY, "Visa").can_enter_holdings);
}

#[test]
fn a_changed_value_shows_its_difference_and_the_total_follows_the_rate_rules() {
    let h = app();
    let mut input = row(&h, TODAY, "Brokerage").start;
    let untouched = check(&h, &input, &no_rate());
    assert!(untouched.errors.is_empty(), "{:?}", untouched.errors);
    assert!(!untouched.changed, "{:?}", untouched.holdings);
    assert_eq!(untouched.total.text, "Total 1,000.00 USD");
    for x in &mut input.holdings {
        if x.security_id == h.exa {
            x.value = "1,100".into();
        }
    }
    let c = check(&h, &input, &no_rate());
    assert!(c.changed && c.errors.is_empty());
    let diffs: Vec<_> = c
        .holdings
        .iter()
        .filter_map(|x| x.difference.as_ref())
        .collect();
    assert_eq!(diffs.len(), 1);
    assert_eq!(diffs[0].text, "+200.00");
    assert_eq!(diffs[0].currency, "USD");
    // The account is in USD, so no rate is needed.
    assert_eq!(
        c.total.in_account_currency.as_ref().unwrap().text,
        "1,200.00"
    );
    assert_eq!(c.total.text, "Total 1,200.00 USD");
}

#[test]
fn the_statement_check_matches_is_short_over_unreadable_and_needs_a_rate() {
    let h = app();
    let mut input = row(&h, TODAY, "Brokerage").start;
    input.holdings[0].value = "900".into();
    let with = |total: &str| {
        let mut i = input.clone();
        i.statement_total = total.into();
        check(&h, &i, &no_rate())
    };
    assert_eq!(with("").statement.state, "none");
    assert_eq!(with("1,000").statement.state, "matches");
    assert_eq!(with("1,000.004").statement.state, "matches");
    let short = with("1,200");
    assert_eq!(short.statement.state, "short");
    assert_eq!(
        short.statement.message,
        "Holdings are 200.00 USD short of the statement"
    );
    let over = with("950.50");
    assert_eq!(over.statement.state, "over");
    assert_eq!(
        over.statement.message,
        "Holdings are 49.50 USD over the statement"
    );
    let bad = with("abc");
    assert_eq!(bad.statement.state, "none");
    assert!(fields(&bad.errors).contains(&"statement_total".to_string()));
    assert!(
        bad.errors
            .iter()
            .all(|e| e.field.as_deref() == Some("statement_total"))
    );
}

fn fields(errors: &[ScreenError]) -> Vec<String> {
    errors
        .iter()
        .map(|e| e.field.clone().unwrap_or_default())
        .collect()
}

/// A CAD brokerage holding 500 USD of EXA and 100 CAD of cash.
fn cad_broker(h: &mut H) -> Account {
    let mut a = Account::new(
        "Brokerage TFSA",
        type_id(&h.f.db, "Investment"),
        Currency::CAD,
    );
    a.institution = Some("Example Broker".into());
    h.f.db.write(|w| w.create_account(&a)).unwrap();
    let exa = h.f.db.security(h.exa.parse().unwrap()).unwrap();
    let cad = h.f.db.security(h.cad.parse().unwrap()).unwrap();
    let mut e = Entry::new(&a, d("2026-10-31"), Vec::new());
    e.holdings = vec![holding(&exa, dec!(500)), holding(&cad, dec!(100))];
    h.f.db.write(|w| w.save_entry(&e)).unwrap();
    a
}

#[test]
fn a_mixed_currency_row_shows_each_currency_until_a_rate_is_typed() {
    let mut h = app();
    cad_broker(&mut h);
    let mut input = row(&h, TODAY, "Brokerage TFSA").start;
    let c = check(&h, &input, &no_rate());
    assert!(c.total.in_account_currency.is_none());
    assert_eq!(c.total.text, "100.00 CAD + 500.00 USD");
    // No rate, so the statement check can't compare.
    input.statement_total = "750".into();
    let c = check(&h, &input, &no_rate());
    assert_eq!(c.statement.state, "needs_rate");
    assert_eq!(c.statement.message, "Needs a USD to CAD rate to compare");
    // 500 USD at 1.30 is 650 CAD, plus 100 CAD cash.
    let c = check(&h, &input, &typed("1.30"));
    assert_eq!(c.total.text, "Total 750.00 CAD");
    assert_eq!(c.statement.state, "matches");
    // A row never needs a rate to save.
    input.holdings[0].value = "600".into();
    assert!(save(&mut h, &input, &no_rate()).is_ok());
}

#[test]
fn saving_writes_one_entry_with_holdings_adds_and_removes_and_no_checkin() {
    let mut h = app();
    let mut input = row(&h, TODAY, "Brokerage").start;
    for x in &mut input.holdings {
        if x.security_id == h.exa {
            x.value = "950".into();
        }
    }
    input.holdings.push(RowHolding {
        added: true,
        ..line(&h.cad, "25")
    });
    let before = h.f.db.changes().unwrap().len();
    let saved = save(&mut h, &input, &no_rate()).unwrap();
    assert!(!saved.row.stale);
    assert!(saved.row.holdings_mode);
    let entry = h.f.db.entry_on(h.f.broker.id, d(TODAY)).unwrap().unwrap();
    assert_eq!(entry.checkin_id, None);
    assert_eq!(entry.holdings.len(), 3);
    let mut parts: Vec<_> = entry
        .parts
        .iter()
        .map(|p| {
            (
                p.kind.to_string(),
                p.value.currency.to_string(),
                p.value.amount.normalize().to_string(),
            )
        })
        .collect();
    parts.sort();
    assert_eq!(
        parts,
        vec![
            ("cash".to_string(), "CAD".to_string(), "25".to_string()),
            ("cash".to_string(), "USD".to_string(), "100".to_string()),
            ("invested".to_string(), "USD".to_string(), "950".to_string()),
        ]
    );
    assert!(h.f.db.changes().unwrap().len() > before);

    // Saving again the same day with one holding removed deletes it.
    let mut again = row(&h, TODAY, "Brokerage").start;
    again.holdings.retain(|x| x.security_id != h.cad);
    again.holdings[0].value = "951".into();
    save(&mut h, &again, &no_rate()).unwrap();
    let names: Vec<String> = stored_holdings(&h, &h.f.broker.clone(), TODAY)
        .into_iter()
        .map(|x| x.0)
        .collect();
    assert_eq!(names.len(), 2);
    assert!(!names.contains(&"CAD cash".to_string()));
}

#[test]
fn a_holdings_row_needs_a_holding_and_an_unreadable_statement_does_not_block_save() {
    let mut h = app();
    let mut input = row(&h, TODAY, "Brokerage").start;
    input.holdings.clear();
    let c = check(&h, &input, &no_rate());
    assert_eq!(fields(&c.errors), ["holdings"]);
    assert_eq!(c.errors[0].message, "Add at least one holding.");
    input = row(&h, TODAY, "Brokerage").start;
    input.holdings[0].value = "1".into();
    input.statement_total = "oops".into();
    let c = check(&h, &input, &no_rate());
    assert!(!c.blocked);
    assert!(save(&mut h, &input, &no_rate()).is_ok());
    // A repeated security or a missing one is refused with the row's field.
    let mut dup = row(&h, TODAY, "Brokerage").start;
    dup.holdings.push(line(&h.exa.clone(), "5"));
    dup.holdings[0].value = "2".into();
    let c = check(&h, &dup, &no_rate());
    assert!(
        fields(&c.errors)
            .iter()
            .any(|f| f.starts_with("holdings.") && f.ends_with(".security"))
    );
    let mut none = row(&h, TODAY, "Brokerage").start;
    none.holdings.push(line("", "5"));
    assert!(
        fields(&check(&h, &none, &no_rate()).errors).contains(&"holdings.2.security".to_string())
    );
}

#[test]
fn undo_deletes_a_new_entry_and_restores_a_same_day_holdings_entry() {
    let mut h = app();
    // (a) The save created the entry: undo deletes it.
    let mut input = row(&h, TODAY, "Brokerage").start;
    input.holdings[0].value = "10".into();
    input.holdings[1].value = "20".into();
    let saved = save(&mut h, &input, &no_rate()).unwrap();
    assert!(saved.undo.previous.is_none());
    undo_update_row(&mut h.f.db, TODAY, &saved.undo, today_date(), CAD).unwrap();
    assert!(h.f.db.entry_on(h.f.broker.id, d(TODAY)).unwrap().is_none());
    assert!(row(&h, TODAY, "Brokerage").holdings_mode);

    // (b) A same-day holdings entry: undo puts its values and units back,
    // removing a holding the save added and restoring one it removed.
    let mut first = row(&h, TODAY, "Brokerage").start;
    first.holdings[0].value = "300".into();
    first.holdings[1].value = "40".into();
    save(&mut h, &first, &no_rate()).unwrap();
    let before = stored_holdings(&h, &h.f.broker.clone(), TODAY);
    let mut second = row(&h, TODAY, "Brokerage").start;
    second.holdings.retain(|x| x.security_id != h.usd);
    second.holdings.push(RowHolding {
        added: true,
        ..line(&h.cad, "7")
    });
    second.holdings[0].value = "301".into();
    let saved = save(&mut h, &second, &no_rate()).unwrap();
    assert_ne!(stored_holdings(&h, &h.f.broker.clone(), TODAY), before);
    undo_update_row(&mut h.f.db, TODAY, &saved.undo, today_date(), CAD).unwrap();
    assert_eq!(stored_holdings(&h, &h.f.broker.clone(), TODAY), before);
}

#[test]
fn enter_holdings_makes_a_holdings_row_and_undo_puts_the_parts_back() {
    let mut h = app();
    // A same-day plain entry for Chequing first.
    let mut plain = row(&h, TODAY, "Chequing").start;
    plain.parts[0].amount = "1,250".into();
    save(&mut h, &plain, &no_rate()).unwrap();
    // An empty holdings list is refused.
    let mut enter = row(&h, TODAY, "Chequing").start;
    enter.use_holdings = true;
    enter.parts.clear();
    let c = check(&h, &enter, &no_rate());
    assert_eq!(c.errors[0].message, "Add at least one holding.");
    assert!(save(&mut h, &enter, &no_rate()).is_err());
    // With a holding it saves, and the account opens as a holdings row.
    enter.holdings = vec![line(&h.cad, "1,300")];
    let saved = save(&mut h, &enter, &no_rate()).unwrap();
    assert!(saved.row.holdings_mode);
    assert!(row(&h, TODAY, "Chequing").holdings_mode);
    let previous = saved.undo.previous.clone().unwrap();
    assert!(previous.holdings.is_empty());
    // Undo clears the holdings and restores the parts, in one write.
    let n = h.f.db.changes().unwrap().len();
    let undone = undo_update_row(&mut h.f.db, TODAY, &saved.undo, today_date(), CAD).unwrap();
    assert!(!undone.row.holdings_mode && undone.row.can_enter_holdings);
    let entry = h.f.db.entry_on(h.f.chequing.id, d(TODAY)).unwrap().unwrap();
    assert!(entry.holdings.is_empty());
    assert_eq!(entry.parts[0].value.amount, dec!(1250));
    assert!(h.f.db.changes().unwrap().len() > n);
}

#[test]
fn balance_unchanged_and_mark_the_rest_give_holdings_rows() {
    let mut h = app();
    // The holdings entry is dated the snapshot's day, so the row is stale.
    let r = row(&h, TODAY, "Brokerage");
    assert!(r.stale && r.offer_unchanged);
    let id = h.f.broker.id.to_string();
    let saved = save_unchanged_row(&mut h.f.db, TODAY, &id, today_date(), CAD).unwrap();
    assert!(saved.row.holdings_mode && !saved.row.stale);
    assert_eq!(saved.row.start.holdings.len(), 2);
    assert_eq!(
        stored_holdings(&h, &h.f.broker.clone(), TODAY),
        stored_holdings(&h, &h.f.broker.clone(), "2026-09-30")
    );
    // Mark the rest: the other rows are carried forward as before.
    let marked = mark_unchanged(&mut h.f.db, TODAY, &[], today_date(), CAD).unwrap();
    // The brokerage was already updated above, so only other stale accounts moved.
    assert!(!marked.account_ids.contains(&id));
}

#[test]
fn net_worth_is_the_same_from_parts_or_from_the_same_holdings() {
    let f = fixture();
    let before = update_all_screen(&f.db, TODAY, today_date(), CAD)
        .unwrap()
        .summary
        .net_worth;
    let h = app();
    let after = screen(&h, TODAY).summary.net_worth;
    assert_eq!(before, after);
}

#[allow(dead_code)]
fn unused(_: &Db) {}

#[test]
fn a_row_cannot_leave_holdings_here_and_a_blocked_check_says_so() {
    let h = app();
    let mut input = row(&h, TODAY, "Brokerage").start;
    input.use_holdings = false;
    input.holdings.clear();
    let err = check_update_row(&h.f.db, TODAY, &input, &no_rate(), today_date(), CAD).unwrap_err();
    assert!(err.message.contains("account screen"));
    let mut bad = row(&h, TODAY, "Brokerage").start;
    bad.holdings[0].value = "x".into();
    assert!(check(&h, &bad, &no_rate()).blocked);
}

#[test]
fn a_pasted_set_of_lines_runs_through_the_row_check_and_the_statement_matches() {
    let mut h = app();
    let account = h.f.broker.id.to_string();
    let text = r#"{"newt_holdings":1,"statement_total":"1,000.00","holdings":[
      {"symbol":"EXA","name":"Example EXA","kind":"invested","currency":"USD","value":"950.00"},
      {"kind":"cash","currency":"USD","value":"50.00"}]}"#;
    let applied = apply_pasted_holdings(
        &mut h.f.db,
        &account,
        &PasteApply {
            text: text.into(),
            choices: vec![],
        },
    )
    .unwrap();
    let mut input = row(&h, TODAY, "Brokerage").start;
    input.holdings = applied
        .holdings
        .iter()
        .map(|x| line(&x.security_id, &x.value))
        .collect();
    input.statement_total = applied.statement_total.clone().unwrap();
    let c = check(&h, &input, &no_rate());
    assert_eq!(c.statement.state, "matches");
    assert_eq!(c.holdings.len(), 2);
    assert!(c.holdings.iter().all(|x| x.changed));
    assert_eq!(c.holdings[0].difference.as_ref().unwrap().text, "+50.00");
    assert_eq!(c.holdings[1].difference.as_ref().unwrap().text, "-50.00");
    assert!(!c.blocked);
}

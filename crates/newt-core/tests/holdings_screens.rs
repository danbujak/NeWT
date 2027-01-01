//! Spec 019 part B: holdings on the entry form and the account screen.
//! All data is made up.

mod support;

use newt_core::model::*;
use newt_core::screens::*;
use newt_core::{Currency, Db, Queries};
use rust_decimal::dec;
use support::fixture::*;
use support::holdings::*;

const TODAY: &str = "2026-12-20";

struct App {
    db: Db,
    account: String,
    exc: String,
    exa: String,
    cad: String,
    usd: String,
}

fn sec_id(s: &Security) -> String {
    s.id.to_string()
}

/// "Brokerage TFSA" in CAD with EXC, EXA and CAD and USD cash, and a 1.40 rate.
fn app() -> App {
    let mut db = Db::open_in_memory().unwrap();
    let input = AccountInput {
        name: "Brokerage TFSA".into(),
        institution: "Example Broker".into(),
        type_id: type_id(&db, "Investment").to_string(),
        currency: "CAD".into(),
        default_ownership: "100".into(),
        ..AccountInput::default()
    };
    let account = save_account(&mut db, &input).unwrap();
    let exc = make_security(
        &mut db,
        SecurityKind::Invested,
        "EXC",
        Currency::CAD,
        "Canadian equity",
    );
    let exa = make_security(
        &mut db,
        SecurityKind::Invested,
        "EXA",
        Currency::USD,
        "US equity",
    );
    let cad = ensure_cash(&mut db, Currency::CAD);
    let usd = ensure_cash(&mut db, Currency::USD);
    db.write(|w| {
        w.save_fx_rate(&FxRate::new(
            d("2027-03-31"),
            Currency::USD,
            Currency::CAD,
            dec!(1.40),
            FxSource::Import,
        ))
    })
    .unwrap();
    App {
        db,
        account,
        exc: sec_id(&exc),
        exa: sec_id(&exa),
        cad: sec_id(&cad),
        usd: sec_id(&usd),
    }
}

fn row(security: &str, value: &str) -> HoldingInput {
    HoldingInput {
        security_id: security.into(),
        value: value.into(),
        quantity: String::new(),
        cost: String::new(),
    }
}

impl App {
    fn input(&self, date: &str, holdings: Vec<HoldingInput>) -> EntryInput {
        EntryInput {
            account_id: self.account.clone(),
            date: date.into(),
            ownership: "100".into(),
            holdings,
            ..EntryInput::default()
        }
    }

    fn broker_rows(&self) -> Vec<HoldingInput> {
        vec![
            row(&self.exc, "4,000.00"),
            row(&self.exa, "10000"),
            row(&self.cad, "1000"),
            row(&self.usd, "500"),
        ]
    }

    fn save(&mut self, date: &str, holdings: Vec<HoldingInput>) -> String {
        let input = self.input(date, holdings);
        save_entry(&mut self.db, &input).unwrap()
    }

    fn detail(&self) -> AccountDetail {
        account_detail(&self.db, &self.account, "CAD", d(TODAY)).unwrap()
    }
}

fn parts(entry: &EntryRow) -> Vec<(String, String, String)> {
    let mut p: Vec<_> = entry
        .balances
        .iter()
        .map(|p| {
            (
                p.kind.clone(),
                p.amount.currency.clone(),
                p.amount.amount.clone(),
            )
        })
        .collect();
    p.sort();
    p
}

fn expect_parts(entry: &EntryRow, want: &[(&str, &str, &str)]) {
    let mut want: Vec<_> = want
        .iter()
        .map(|(a, b, c)| (a.to_string(), b.to_string(), c.to_string()))
        .collect();
    want.sort();
    assert_eq!(parts(entry), want);
}

#[test]
fn spec_017_brokerage_example_saves_with_the_stated_parts_and_total() {
    let mut a = app();
    let preview = holdings_preview(&a.db, &a.account, &a.broker_rows()).unwrap();
    assert_eq!(
        preview.summary,
        "Balance: Invested 4,000.00 CAD, Invested 10,000.00 USD, Cash 1,000.00 CAD, Cash 500.00 USD"
    );
    assert_eq!(preview.note, "");
    a.save("2027-03-31", a.broker_rows());
    let detail = a.detail();
    let e = &detail.entries[0];
    expect_parts(
        e,
        &[
            ("invested", "CAD", "4000"),
            ("invested", "USD", "10000"),
            ("cash", "CAD", "1000"),
            ("cash", "USD", "500"),
        ],
    );
    assert_eq!(e.total.as_ref().unwrap().text, "19,700.00");
    // The preview names the same parts the save wrote.
    for p in &preview.balances {
        assert!(e.balances.iter().any(|x| x.amount == p.amount));
    }
    // Holdings, with classes and the kind, by security name.
    let names: Vec<&str> = e.holdings.iter().map(|h| h.name.as_str()).collect();
    assert_eq!(
        names,
        ["CAD cash", "Example EXA", "Example EXC", "USD cash"]
    );
    let exa = e.holdings.iter().find(|h| h.symbol == "EXA").unwrap();
    assert_eq!(exa.class_label, "Equities / US equity");
    assert_eq!(exa.value.text, "10,000.00");
    assert_eq!(exa.value.currency, "USD");
    assert_eq!(exa.kind_label, "Investment");
}

#[test]
fn spec_017_money_market_example_counts_as_cash() {
    let mut a = app();
    let mm = make_security(
        &mut a.db,
        SecurityKind::CashLike,
        "EXMM",
        Currency::CAD,
        "Cash",
    );
    let mut rows = a.broker_rows();
    rows.push(row(&sec_id(&mm), "2000"));
    a.save("2027-03-31", rows);
    let detail = a.detail();
    expect_parts(
        &detail.entries[0],
        &[
            ("invested", "CAD", "4000"),
            ("invested", "USD", "10000"),
            ("cash", "CAD", "3000"),
            ("cash", "USD", "500"),
        ],
    );
    let mmr = detail.entries[0]
        .holdings
        .iter()
        .find(|h| h.symbol == "EXMM")
        .unwrap();
    assert_eq!(mmr.kind_label, "Cash-like (counts as cash)");
}

#[test]
fn the_form_opens_in_the_mode_the_entry_has_and_starts_from_the_last_holdings() {
    let mut a = app();
    let first = entry_form(&a.db, &a.account, None, d(TODAY)).unwrap();
    // An investment account types its balance as a general holding.
    assert_eq!(first.mode, "holdings");
    assert!(first.can_use_holdings);
    assert_eq!(rows_of(&first.input), [("general:invested:CAD", "")]);
    // Choices: ordered by class then name, with labels.
    let labels: Vec<&str> = first
        .security_choices
        .iter()
        .map(|c| c.label.as_str())
        .collect();
    assert!(labels.contains(&"EXA · Example EXA (USD)"));
    assert!(labels.contains(&"CAD cash"));

    let id = a.save("2027-03-31", a.broker_rows());
    let new = entry_form(&a.db, &a.account, None, d(TODAY)).unwrap();
    assert_eq!(new.mode, "holdings");
    assert!(new.input.balances.is_empty());
    assert_eq!(new.input.holdings.len(), 4);
    assert!(
        new.input
            .holdings
            .iter()
            .all(|h| h.value.is_empty() && h.quantity.is_empty())
    );
    let existing = entry_form(&a.db, &a.account, Some(&id), d(TODAY)).unwrap();
    assert_eq!(existing.mode, "holdings");
    assert_eq!(
        existing
            .input
            .holdings
            .iter()
            .find(|h| h.security_id == a.exc)
            .unwrap()
            .value,
        "4000.00"
    );
}

#[test]
fn editing_one_value_writes_one_holding() {
    let mut a = app();
    let id = a.save("2027-03-31", a.broker_rows());
    let before = a.db.changes().unwrap().len();
    let mut input = entry_form(&a.db, &a.account, Some(&id), d(TODAY))
        .unwrap()
        .input;
    input
        .holdings
        .iter_mut()
        .find(|h| h.security_id == a.exc)
        .unwrap()
        .value = "4,250".into();
    save_entry(&mut a.db, &input).unwrap();
    let new: Vec<_> = a.db.changes().unwrap().into_iter().skip(before).collect();
    let tables: Vec<&str> = new.iter().map(|c| c.table_name.as_str()).collect();
    assert_eq!(
        tables.iter().filter(|t| **t == "entry_holdings").count(),
        1,
        "{tables:?}"
    );
    assert_eq!(new.len(), 1, "{tables:?}");
}

#[test]
fn removing_a_row_deletes_that_holding() {
    let mut a = app();
    let id = a.save("2027-03-31", a.broker_rows());
    let mut input = entry_form(&a.db, &a.account, Some(&id), d(TODAY))
        .unwrap()
        .input;
    input.holdings.retain(|h| h.security_id != a.usd);
    save_entry(&mut a.db, &input).unwrap();
    let e = &a.detail().entries[0];
    assert_eq!(e.holdings.len(), 3);
    assert!(
        e.balances
            .iter()
            .all(|p| !(p.kind == "cash" && p.amount.currency == "USD"))
    );
}

#[test]
fn a_plain_entry_can_be_switched_to_holdings_and_back_off_keeping_its_balances() {
    let mut a = app();
    let plain = EntryInput {
        balances: vec![BalanceInput {
            kind: "cash".into(),
            currency: "CAD".into(),
            amount: "50".into(),
        }],
        ..a.input("2027-03-31", Vec::new())
    };
    let id = save_entry(&mut a.db, &plain).unwrap();
    let mut input = entry_form(&a.db, &a.account, Some(&id), d(TODAY))
        .unwrap()
        .input;
    assert!(input.balances.is_empty());
    assert_eq!(rows_of(&input), [("general:cash:CAD", "50")]);
    input.holdings = vec![row(&a.exc, "300"), row(&a.cad, "20")];
    save_entry(&mut a.db, &input).unwrap();
    expect_parts(
        &a.detail().entries[0],
        &[("invested", "CAD", "300"), ("cash", "CAD", "20")],
    );

    let n = a.db.changes().unwrap().len();
    clear_entry_holdings(&mut a.db, &id).unwrap();
    let detail = a.detail();
    assert!(detail.entries[0].holdings.is_empty());
    expect_parts(
        &detail.entries[0],
        &[("invested", "CAD", "300"), ("cash", "CAD", "20")],
    );
    // Two holdings deleted, the balance written as two general holdings, and
    // the general security for invested CAD made for the first time.
    assert_eq!(a.db.changes().unwrap().len(), n + 5);
    // The form then lists the balances as general rows, so they can be edited.
    let form = entry_form(&a.db, &a.account, Some(&id), d(TODAY)).unwrap();
    assert!(!form.tracks_holdings);
    assert_eq!(
        rows_of(&form.input),
        [("general:cash:CAD", "20"), ("general:invested:CAD", "300")]
    );
}

#[test]
fn screen_refusals_name_the_row_and_field_and_save_nothing() {
    let mut a = app();
    let before = a.db.changes().unwrap().len();
    let mut fails = |rows: Vec<HoldingInput>, field: &str| {
        let e = save_entry(
            &mut a.db,
            &EntryInput {
                account_id: a.account.clone(),
                date: "2027-03-31".into(),
                ownership: "100".into(),
                holdings: rows,
                ..EntryInput::default()
            },
        )
        .unwrap_err();
        assert_eq!(e.field.as_deref(), Some(field), "{}", e.message);
        e.message
    };
    assert_eq!(
        fails(vec![row("", "5")], "holdings.0.security"),
        "choose a security"
    );
    let m = fails(
        vec![row(&a.exc, "5"), row(&a.exc, "6")],
        "holdings.1.security",
    );
    assert!(m.contains("listed twice"), "{m}");
    fails(vec![row(&a.exc, "")], "holdings.0.value");
    fails(vec![row(&a.exc, "12k")], "holdings.0.value");
    let mut neg = row(&a.exc, "5");
    neg.quantity = "-1".into();
    assert_eq!(
        fails(vec![neg], "holdings.0.quantity"),
        "units can't be negative"
    );
    let mut cash = row(&a.cad, "5");
    cash.quantity = "3".into();
    assert_eq!(
        fails(vec![row(&a.exc, "1"), cash], "holdings.1.quantity"),
        "cash has no units"
    );
    assert_eq!(a.db.changes().unwrap().len(), before);
}

fn rows_of(input: &EntryInput) -> Vec<(&str, &str)> {
    input
        .holdings
        .iter()
        .map(|h| (h.security_id.as_str(), h.value.as_str()))
        .collect()
}

#[test]
fn general_rows_sit_beside_real_holdings_and_follow_the_account() {
    let mut a = app();
    let mut input = a.input("2027-03-31", vec![]);
    input.balances = vec![
        balance("cash", "CAD", "100"),
        balance("invested", "CAD", "900"),
    ];
    let id = save_entry(&mut a.db, &input).unwrap();

    // The two totals open as two filled rows.
    let day = d("2027-03-31");
    let mut today = entry_form_from_update(&a.db, &a.account, None, day)
        .unwrap()
        .input;
    assert_eq!(
        rows_of(&today),
        [("general:cash:CAD", "100"), ("general:invested:CAD", "900")]
    );
    // Saving them unchanged stays a plain balance.
    assert_eq!(save_entry(&mut a.db, &today).unwrap(), id);
    assert!(a.detail().entries[0].holdings.is_empty());

    // A fund beside them.
    today.holdings.push(row(&a.exc, "4000"));
    let check = statement_check(&a.db, &a.account, &today.holdings, &today.date, "5000").unwrap();
    assert_eq!(check.state, "matches");
    let preview = holdings_preview(&a.db, &a.account, &today.holdings).unwrap();
    assert_eq!(
        preview.summary,
        "Balance: Invested 4,900.00 CAD, Cash 100.00 CAD"
    );
    assert_eq!(save_entry(&mut a.db, &today).unwrap(), id);
    let entry = a.detail().entries.remove(0);
    expect_parts(
        &entry,
        &[("cash", "CAD", "100"), ("invested", "CAD", "4900")],
    );
    let names: Vec<&str> = entry.holdings.iter().map(|h| h.name.as_str()).collect();
    assert_eq!(names, ["Cash", "Example EXC", "General Invested"]);
    assert_eq!(entry.holdings[2].class_label, "Unclassified");

    // Edited again, the general rows come back and can change.
    let form = entry_form(&a.db, &a.account, Some(&id), d(TODAY)).unwrap();
    assert!(form.tracks_holdings);
    let mut again = form.input;
    for h in &mut again.holdings {
        if h.security_id == "general:invested:CAD" {
            h.value = "800".into();
        }
    }
    save_entry(&mut a.db, &again).unwrap();
    expect_parts(
        &a.detail().entries[0],
        &[("cash", "CAD", "100"), ("invested", "CAD", "4800")],
    );

    // The general amount has no class; the fund keeps its own.
    let ledger = newt_core::calc::Ledger::load(&a.db).unwrap();
    let split = ledger.allocation(day, Currency::CAD).unwrap();
    assert_eq!(split.net_worth.amount, dec!(4900));
    let unclassified = split
        .rows
        .iter()
        .find(|r| r.top.class == newt_core::calc::AllocationClass::Unclassified)
        .unwrap();
    assert_eq!(unclassified.top.amount.amount, dec!(800));
    // In goals, it and the cash are the account's, not the fund's.
    let items = ledger.split_by_item(day, Currency::CAD).unwrap().values;
    let account = newt_core::goals::Item::Account(a.account.parse().unwrap());
    assert_eq!(items[&account], dec!(900));

    // Deleting the only fund leaves a plain balance of the rest.
    let fund = a.db.entry(id.parse().unwrap()).unwrap();
    let exc = fund
        .holdings
        .iter()
        .find(|h| h.security_id.to_string() == a.exc)
        .unwrap()
        .id;
    a.db.write(|w| w.delete_holding(exc)).unwrap();
    let entry = a.detail().entries.remove(0);
    assert!(entry.holdings.is_empty());
    expect_parts(
        &entry,
        &[("cash", "CAD", "100"), ("invested", "CAD", "800")],
    );

    // Removing every real row on the form does the same.
    let mut form = entry_form(&a.db, &a.account, Some(&id), d(TODAY))
        .unwrap()
        .input;
    form.holdings.push(row(&a.exc, "1"));
    save_entry(&mut a.db, &form).unwrap();
    form.holdings.pop();
    save_entry(&mut a.db, &form).unwrap();
    let entry = a.detail().entries.remove(0);
    assert!(entry.holdings.is_empty());
    expect_parts(
        &entry,
        &[("cash", "CAD", "100"), ("invested", "CAD", "800")],
    );
}

#[test]
fn an_accounts_list_amount_fills_a_single_general_row() {
    let mut a = app();
    let mut input = a.input("2027-03-31", vec![]);
    input.balances = vec![balance("invested", "CAD", "900")];
    save_entry(&mut a.db, &input).unwrap();
    let form = entry_form_from_update(&a.db, &a.account, Some("950"), d("2027-04-01")).unwrap();
    assert_eq!(rows_of(&form.input), [("general:invested:CAD", "950")]);
}

#[test]
fn a_liability_has_no_holdings_mode_and_refuses_them() {
    let mut a = app();
    let visa = AccountInput {
        name: "Visa".into(),
        type_id: type_id(&a.db, "Credit card").to_string(),
        currency: "CAD".into(),
        default_ownership: "100".into(),
        ..AccountInput::default()
    };
    let card = save_account(&mut a.db, &visa).unwrap();
    let form = entry_form(&a.db, &card, None, d(TODAY)).unwrap();
    assert!(!form.can_use_holdings);
    assert!(!form.holdings_first);
    assert!(form.security_choices.is_empty());
    let before = a.db.changes().unwrap().len();
    let err = save_entry(
        &mut a.db,
        &EntryInput {
            account_id: card,
            date: "2027-03-31".into(),
            ownership: "100".into(),
            holdings: vec![row(&a.cad, "5")],
            ..EntryInput::default()
        },
    )
    .unwrap_err();
    assert_eq!(err.field.as_deref(), Some("holdings"));
    assert_eq!(a.db.changes().unwrap().len(), before);
}

#[test]
fn the_preview_skips_incomplete_rows_and_says_how_many() {
    let a = app();
    let rows = vec![
        row(&a.exc, "100"),
        row(&a.exa, ""),
        row("", "5"),
        row(&a.cad, "x"),
    ];
    let p = holdings_preview(&a.db, &a.account, &rows).unwrap();
    assert_eq!(p.summary, "Balance: Invested 100.00 CAD");
    assert_eq!(p.note, "3 holdings are incomplete");
    let none = holdings_preview(&a.db, &a.account, &[row(&a.exc, "")]).unwrap();
    assert_eq!(
        (none.summary.as_str(), none.note.as_str()),
        ("", "1 holding is incomplete")
    );
}

#[test]
fn deleting_an_entry_deletes_its_holdings_and_a_plain_account_has_none() {
    let mut a = app();
    let plain = a.detail();
    assert!(plain.entries.is_empty());
    assert_eq!(plain.asset_class, None);
    assert!(!plain.holdings_classed);
    let id = a.save("2027-03-31", a.broker_rows());
    delete_entry(&mut a.db, &id).unwrap();
    assert!(a.detail().entries.is_empty());
    assert!(a.db.entries().unwrap().is_empty());
}

#[test]
fn the_account_screen_says_how_the_account_is_classified() {
    let mut a = app();
    let mut form = account_form(&a.db, Some(&a.account)).unwrap();
    form.asset_class_id = class(&a.db, "Equities").id.to_string();
    save_account(&mut a.db, &form).unwrap();
    assert_eq!(a.detail().asset_class.as_deref(), Some("Equities"));
    assert!(!a.detail().holdings_classed);
    a.save("2027-03-31", a.broker_rows());
    assert!(a.detail().holdings_classed);
}

#[test]
fn holdings_mode_keeps_the_date_rules() {
    let mut a = app();
    a.save("2027-03-31", a.broker_rows());
    let later = a.save("2027-04-30", a.broker_rows());
    // A new holdings entry on a taken date is refused.
    let mut dup = a.input("2027-03-31", a.broker_rows());
    let e = save_entry(&mut a.db, &dup).unwrap_err();
    assert_eq!(e.field.as_deref(), Some("date"));
    // Moving an entry onto a taken date is refused too.
    dup.id = later;
    dup.date = "2027-03-31".into();
    let e = save_entry(&mut a.db, &dup).unwrap_err();
    assert_eq!(e.field.as_deref(), Some("date"));
}

// ---------------------------------------------------------------------------
// Spec 026: the entry form opened by Update, and the statement check.

#[test]
fn update_starts_the_form_from_the_latest_entry_dated_today() {
    let mut a = app();
    // No entry yet: the empty new-entry form.
    let none = entry_form_from_update(&a.db, &a.account, Some("5"), d(TODAY)).unwrap();
    assert_eq!(none.mode, "holdings");
    assert_eq!(none.input.date, TODAY);
    // A typed amount lands in the single general row.
    assert_eq!(rows_of(&none.input), [("general:invested:CAD", "5")]);

    let mut input = a.input("2026-09-30", a.broker_rows());
    input.notes = "old note".into();
    input.ownership = "50".into();
    save_entry(&mut a.db, &input).unwrap();
    let mut account = account_form(&a.db, Some(&a.account)).unwrap();
    account.cost_basis = Some("15,000".into());
    save_account(&mut a.db, &account).unwrap();

    let form = entry_form_from_update(&a.db, &a.account, Some("999"), d(TODAY)).unwrap();
    assert_eq!(form.mode, "holdings");
    assert_eq!(form.input.id, "");
    assert_eq!(form.input.date, TODAY);
    assert_eq!(form.input.notes, "");
    assert_eq!(form.input.ownership, "50");
    assert_eq!(form.input.holdings.len(), 4);
    let exc = form.input.holdings.iter().find(|h| h.security_id == a.exc);
    assert_eq!(exc.unwrap().value, "4000.00");
    // The amount only goes into a single part: holdings are left as they were.
    // It is the same as saving it: one new entry dated today.
    let saved = save_entry(&mut a.db, &form.input).unwrap();
    assert!(!saved.is_empty());

    // The latest entry is now dated today: the form edits it, keeping its ID.
    let again = entry_form_from_update(&a.db, &a.account, None, d(TODAY)).unwrap();
    assert_eq!(again.input.id, saved);
}

#[test]
fn update_keeps_the_notes_of_a_same_day_entry_and_ignores_the_amount_on_several_parts() {
    let mut f = fixture();
    let chequing = f.chequing.id.to_string();
    let entry =
        f.db.entry_on(f.chequing.id, d("2026-09-30"))
            .unwrap()
            .unwrap();
    let mut input = entry_input(&entry);
    input.id = String::new();
    input.date = TODAY.into();
    input.notes = "kept".into();
    input.balances.push(BalanceInput {
        kind: "invested".into(),
        currency: "CAD".into(),
        amount: "10".into(),
    });
    let id = save_entry(&mut f.db, &input).unwrap();
    let form = entry_form_from_update(&f.db, &chequing, Some("1,250"), d(TODAY)).unwrap();
    assert_eq!(form.input.id, id);
    assert_eq!(form.input.notes, "kept");
    assert_ne!(form.input.balances[0].amount, "1,250");
}

fn check(a: &App, date: &str, total: &str) -> Result<StatementCheck, ScreenError> {
    statement_check(&a.db, &a.account, &a.broker_rows(), date, total)
}

#[test]
fn the_statement_check_matches_is_short_or_over_and_never_blocks() {
    let a = app();
    // 4,000 CAD + 10,000 USD at 1.40 + 1,000 CAD + 500 USD at 1.40 = 19,700.
    let ok = check(&a, "2027-03-31", "19,700").unwrap();
    assert_eq!(
        (ok.state.as_str(), ok.message.as_str()),
        ("matches", "Matches the statement")
    );
    let short = check(&a, "2027-03-31", "19,900.00").unwrap();
    assert_eq!(short.state, "short");
    assert_eq!(
        short.message,
        "Holdings are 200.00 CAD short of the statement"
    );
    assert_eq!(short.difference.unwrap().text, "200.00");
    let over = check(&a, "2027-03-31", "19,500").unwrap();
    assert_eq!(over.state, "over");
    assert_eq!(over.message, "Holdings are 200.00 CAD over the statement");
    // A cent apart still matches.
    assert_eq!(
        check(&a, "2027-03-31", "19,700.004").unwrap().state,
        "matches"
    );
    // No statement total: the holdings' total alone.
    let none = check(&a, "2027-03-31", "").unwrap();
    assert_eq!((none.state.as_str(), none.message.as_str()), ("none", ""));
    assert_eq!(none.total.unwrap().text, "19,700.00");
    let bad = check(&a, "2027-03-31", "abc").unwrap_err();
    assert_eq!(bad.field.as_deref(), Some("statement_total"));
}

#[test]
fn the_statement_check_needs_a_rate_only_when_usd_holdings_are_in_the_sum() {
    let a = app();
    // No rate on or before this date.
    let none = check(&a, "2026-12-20", "19,700").unwrap();
    assert_eq!(none.state, "needs_rate");
    assert_eq!(none.message, "Needs a USD to CAD rate to compare");
    assert_eq!(none.total, None);
    let by_currency: Vec<_> = none
        .totals_by_currency
        .iter()
        .map(|t| format!("{} {}", t.text, t.currency))
        .collect();
    assert_eq!(by_currency, ["5,000.00 CAD", "10,500.00 USD"]);
    // CAD-only holdings compare without one.
    let rows = vec![row(&a.exc, "4,000"), row(&a.cad, "1,000")];
    let cad_only = statement_check(&a.db, &a.account, &rows, "2026-12-20", "5,000").unwrap();
    assert_eq!(cad_only.state, "matches");
    // No readable holdings: nothing to compare.
    let empty = statement_check(&a.db, &a.account, &[], "2026-12-20", "5,000").unwrap();
    assert_eq!(empty, StatementCheck::default());
}

#[test]
fn foreign_holdings_match_within_half_a_percent_of_the_statement() {
    let a = app();
    // The holdings come to 19,700.00 CAD. 0.5% of 19,798 is 98.99.
    let inside = check(&a, "2027-03-31", "19,798").unwrap();
    assert_eq!(inside.state, "matches");
    assert_eq!(
        inside.message,
        "Matches the statement: 98.00 CAD apart, which exchange rates can explain"
    );
    assert_eq!(inside.difference.unwrap().text, "98.00");
    assert_eq!(check(&a, "2027-03-31", "19,800").unwrap().state, "short");
    // Over: 0.5% of 19,602 is 98.01, and it is 98.00 apart.
    assert_eq!(check(&a, "2027-03-31", "19,602").unwrap().state, "matches");
    assert_eq!(check(&a, "2027-03-31", "19,601").unwrap().state, "over");
    // One currency: to the cent.
    let rows = vec![row(&a.exc, "4,000"), row(&a.cad, "1,000")];
    let check_cad = |total| {
        statement_check(&a.db, &a.account, &rows, "2027-03-31", total)
            .unwrap()
            .state
    };
    assert_eq!(check_cad("5,000.009"), "matches");
    assert_eq!(check_cad("5,000.01"), "short");
    assert_eq!(check_cad("4,999.99"), "over");
}

#[test]
fn a_foreign_holding_worth_nothing_allows_no_slack_and_needs_no_rate() {
    let a = app();
    let rows = vec![row(&a.cad, "99,600"), row(&a.exc, "0")];
    let mut with_zero_usd = rows.clone();
    with_zero_usd[1] = a.broker_rows().remove(1);
    with_zero_usd[1].value = "0".into();
    // No rate on or before this date, and none is needed.
    let check = statement_check(&a.db, &a.account, &with_zero_usd, "2026-12-20", "100,000");
    assert_eq!(check.unwrap().state, "short");
    // No date yet: the totals still show.
    let none = statement_check(&a.db, &a.account, &a.broker_rows(), "", "19,700").unwrap();
    assert_eq!(none.message, "Enter the date to convert the currencies");
    assert_eq!(none.totals_by_currency.len(), 2);
}

#[test]
fn switching_back_from_holdings_offers_one_balance() {
    let mut a = app();
    a.save("2026-09-30", a.broker_rows());
    let form = entry_form(&a.db, &a.account, None, d(TODAY)).unwrap();
    assert_eq!(form.default_balances.len(), 1);
    assert_eq!(form.default_balances[0].currency, form.account_currency);
    assert!(form.default_balances[0].amount.is_empty());
}

#[test]
fn update_ignores_entries_dated_after_today() {
    let mut a = app();
    a.save("2027-03-31", a.broker_rows());
    // Only a future entry exists: the ordinary new-entry form (empty values),
    // not a copy of the future entry's values.
    let form = entry_form_from_update(&a.db, &a.account, None, d(TODAY)).unwrap();
    assert_eq!(form.input.id, "");
    assert_eq!(form.input.date, TODAY);
    assert!(form.input.holdings.iter().all(|h| h.value.is_empty()));
}

fn balance(kind: &str, currency: &str, amount: &str) -> BalanceInput {
    BalanceInput {
        kind: kind.into(),
        currency: currency.into(),
        amount: amount.into(),
    }
}

#[test]
fn saving_one_balance_over_holdings_replaces_them_and_back_again() {
    let mut a = app();
    let id = a.save("2027-03-31", a.broker_rows());
    let mut input = entry_form(&a.db, &a.account, Some(&id), d(TODAY))
        .unwrap()
        .input;
    input.holdings.clear();
    input.balances = vec![balance("invested", "CAD", "1234.50")];
    assert_eq!(save_entry(&mut a.db, &input).unwrap(), id);
    let detail = a.detail();
    assert!(detail.entries[0].holdings.is_empty());
    expect_parts(&detail.entries[0], &[("invested", "CAD", "1234.5")]);

    input.balances.clear();
    input.holdings = vec![row(&a.cad, "20")];
    assert_eq!(save_entry(&mut a.db, &input).unwrap(), id);
    let detail = a.detail();
    assert_eq!(detail.entries[0].holdings.len(), 1);
    expect_parts(&detail.entries[0], &[("cash", "CAD", "20")]);
}

#[test]
fn a_refused_switch_to_one_balance_keeps_the_holdings() {
    let mut a = app();
    let id = a.save("2027-03-31", a.broker_rows());
    let before = a.db.changes().unwrap().len();
    let mut input = entry_form(&a.db, &a.account, Some(&id), d(TODAY))
        .unwrap()
        .input;
    input.holdings.clear();
    // Two balances of one kind and currency are refused by the store.
    input.balances = vec![balance("cash", "CAD", "1"), balance("cash", "CAD", "2")];
    let e = save_entry(&mut a.db, &input).unwrap_err();
    assert_eq!(e.field.as_deref(), Some("balances"));
    assert_eq!(a.detail().entries[0].holdings.len(), 4);
    assert_eq!(a.db.changes().unwrap().len(), before);
}

#[test]
fn an_older_entry_with_several_balances_can_be_edited_and_shortened() {
    let mut a = app();
    let two = EntryInput {
        balances: vec![
            balance("cash", "CAD", "10"),
            balance("invested", "CAD", "90"),
        ],
        ..a.input("2027-03-31", Vec::new())
    };
    let id = save_entry(&mut a.db, &two).unwrap();
    let mut input = entry_form(&a.db, &a.account, Some(&id), d(TODAY))
        .unwrap()
        .input;
    assert_eq!(input.holdings.len(), 2);
    input
        .holdings
        .retain(|h| h.security_id == "general:invested:CAD");
    input.holdings[0].value = "95".into();
    save_entry(&mut a.db, &input).unwrap();
    expect_parts(&a.detail().entries[0], &[("invested", "CAD", "95")]);
}

#[test]
fn a_holdings_form_with_every_row_gone_is_refused() {
    let mut a = app();
    let id = a.save("2027-03-31", a.broker_rows());
    let mut input = entry_form(&a.db, &a.account, Some(&id), d(TODAY))
        .unwrap()
        .input;
    assert!(input.balances.is_empty());
    input.holdings.clear();
    let e = save_entry(&mut a.db, &input).unwrap_err();
    assert_eq!(e.field.as_deref(), Some("balances"));
    assert_eq!(a.detail().entries[0].holdings.len(), 4);
}

#[test]
fn a_new_balance_starts_in_the_accounts_currency_and_a_saved_one_keeps_its_own() {
    let mut f = fixture();
    let chequing = f.chequing.id.to_string();
    let saved =
        f.db.entry_on(f.chequing.id, d("2026-09-30"))
            .unwrap()
            .unwrap()
            .id
            .to_string();
    let mut account = f.chequing.clone();
    account.currency = Currency::USD;
    f.db.write(|w| w.update_account(&account)).unwrap();

    let new = entry_form(&f.db, &chequing, None, d(TODAY)).unwrap();
    assert_eq!(new.input.balances[0].currency, "USD");
    assert_eq!(new.currencies, ["USD", "CAD"]);

    let old = entry_form(&f.db, &chequing, Some(&saved), d(TODAY)).unwrap();
    assert_eq!(old.input.balances[0].currency, "CAD");

    // Update copies nothing across currencies, but takes a typed amount.
    let update = entry_form_from_update(&f.db, &chequing, None, d(TODAY)).unwrap();
    assert_eq!(update.input.balances[0].currency, "USD");
    assert_eq!(update.input.balances[0].amount, "");
    let mut typed = entry_form_from_update(&f.db, &chequing, Some("250"), d(TODAY))
        .unwrap()
        .input;
    assert_eq!(typed.balances[0].amount, "250");

    // The currency picked on the form is the one stored.
    typed.balances[0].currency = "CAD".into();
    save_entry(&mut f.db, &typed).unwrap();
    let stored = f.db.entry_on(f.chequing.id, d(TODAY)).unwrap().unwrap();
    assert_eq!(stored.parts[0].value.currency, Currency::CAD);

    // Today's entry is shown as stored, but a carried amount was typed in
    // the account's currency.
    let shown = entry_form_from_update(&f.db, &chequing, None, d(TODAY)).unwrap();
    assert_eq!(shown.input.balances[0].currency, "CAD");
    let carried = entry_form_from_update(&f.db, &chequing, Some("300"), d(TODAY)).unwrap();
    assert_eq!(carried.input.balances[0].currency, "USD");
    assert_eq!(carried.input.balances[0].amount, "300");
}

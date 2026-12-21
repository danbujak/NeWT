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
        .parts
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
    for p in &preview.parts {
        assert!(e.parts.iter().any(|x| x.amount == p.amount));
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
    assert_eq!(first.mode, "parts");
    assert!(first.can_use_holdings);
    assert!(first.input.holdings.is_empty());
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
    assert!(new.input.parts.is_empty());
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
fn editing_one_value_writes_one_holding_and_one_part() {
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
    assert_eq!(
        tables.iter().filter(|t| **t == "entry_parts").count(),
        1,
        "{tables:?}"
    );
    assert_eq!(new.len(), 2, "{tables:?}");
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
        e.parts
            .iter()
            .all(|p| !(p.kind == "cash" && p.amount.currency == "USD"))
    );
}

#[test]
fn a_plain_entry_can_be_switched_to_holdings_and_back_off_keeping_its_parts() {
    let mut a = app();
    let plain = EntryInput {
        parts: vec![PartInput {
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
    assert!(input.holdings.is_empty());
    input.parts.clear();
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
    assert_eq!(
        a.db.changes().unwrap().len(),
        n + 2,
        "one delete per holding"
    );
    // The form then opens in parts mode, so the parts can be edited.
    let form = entry_form(&a.db, &a.account, Some(&id), d(TODAY)).unwrap();
    assert_eq!(form.mode, "parts");
    assert_eq!(form.input.parts.len(), 2);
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
    assert_eq!(
        plain.classification_note,
        "No class: entries without holdings show as Unclassified, except their cash, which counts as Cash. Entries with holdings are split by each holding's class."
    );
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
    assert_eq!(
        a.detail().classification_note,
        "Entries with holdings are split by each holding's class. Entries without holdings count in Equities."
    );
}

#[test]
fn holdings_mode_keeps_the_date_rules_and_offers_default_parts() {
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
    // Default parts for going back to parts mode: the account's currency.
    let form = entry_form(&a.db, &a.account, None, d(TODAY)).unwrap();
    assert_eq!(form.default_parts.len(), 4);
    assert!(form.default_parts.iter().all(|p| p.amount.is_empty()));
}

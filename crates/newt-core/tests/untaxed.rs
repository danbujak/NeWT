//! Spec 047: cost per holding and untaxed net worth. All data is made up.

mod support;

use chrono::NaiveDate;
use newt_core::model::*;
use newt_core::screens::*;
use newt_core::{Currency, Db, Queries};
use rust_decimal::dec;
use support::fixture::*;
use support::holdings::*;

const TODAY: &str = "2026-12-20";

fn d(text: &str) -> NaiveDate {
    text.parse().unwrap()
}

fn account(db: &mut Db, name: &str, type_name: &str, treatment: Option<&str>) -> String {
    let choices = form_choices(db).unwrap();
    let input = AccountInput {
        name: name.into(),
        institution: "Example Broker".into(),
        type_id: type_id(db, type_name).to_string(),
        tax_treatment_id: treatment
            .map(|t| {
                choices
                    .tax_treatments
                    .iter()
                    .find(|c| c.name == t)
                    .unwrap()
                    .id
                    .clone()
            })
            .unwrap_or_default(),
        currency: "CAD".into(),
        default_ownership: "100".into(),
        ..AccountInput::default()
    };
    save_account(db, &input).unwrap()
}

fn security(db: &mut Db, kind: SecurityKind, symbol: &str) -> String {
    let c = class(db, "Canadian equity");
    let s = Security::new(
        kind,
        Some(symbol),
        format!("Example {symbol}"),
        Currency::CAD,
        c.id,
    );
    db.write(|w| w.create_security(&s)).unwrap();
    s.id.to_string()
}

fn held(security_id: &str, value: &str, cost: &str) -> HoldingInput {
    HoldingInput {
        security_id: security_id.into(),
        value: value.into(),
        quantity: String::new(),
        cost: cost.into(),
    }
}

fn entry(account: &str, holdings: Vec<HoldingInput>) -> EntryInput {
    EntryInput {
        account_id: account.into(),
        date: "2026-12-01".into(),
        ownership: "100".into(),
        holdings,
        ..EntryInput::default()
    }
}

fn balance(account: &str, kind: &str, amount: &str) -> EntryInput {
    EntryInput {
        balances: vec![BalanceInput {
            kind: kind.into(),
            currency: "CAD".into(),
            amount: amount.into(),
        }],
        ..entry(account, Vec::new())
    }
}

fn card(db: &Db) -> Option<Untaxed> {
    dashboard_screen(db, "all", "all", "CAD", d(TODAY))
        .unwrap()
        .untaxed
}

#[test]
fn pre_tax_counts_whole_tax_free_and_cash_count_nothing() {
    let mut db = Db::open_in_memory().unwrap();
    let rrsp = account(&mut db, "Retirement", "Investment", Some("RRSP"));
    let tfsa = account(&mut db, "Free", "Investment", Some("TFSA"));
    let bank = account(&mut db, "Bank", "Cash", None);
    save_entry(&mut db, &balance(&rrsp, "invested", "1000")).unwrap();
    save_entry(&mut db, &balance(&tfsa, "invested", "2000")).unwrap();
    save_entry(&mut db, &balance(&bank, "cash", "500")).unwrap();

    let u = card(&db).unwrap();
    assert_eq!(u.total.text, "1,000.00");
    assert_eq!(u.pre_tax.text, "1,000.00");
    assert_eq!(u.gains.text, "0.00");
    assert_eq!(u.net_worth.unwrap().text, "3,500.00");
    assert_eq!(u.share.as_deref(), Some("29%"));
    assert_eq!(u.rows.len(), 1);
    assert!(u.unknown.is_empty());
    assert_eq!(u.note, "");
}

#[test]
fn taxable_holdings_count_gain_net_of_losses_and_list_unknown_costs() {
    let mut db = Db::open_in_memory().unwrap();
    let broker = account(&mut db, "Broker", "Investment", Some("Unregistered"));
    let up = security(&mut db, SecurityKind::Invested, "UP");
    let down = security(&mut db, SecurityKind::Invested, "DOWN");
    let blank = security(&mut db, SecurityKind::Invested, "BLANK");
    let mm = security(&mut db, SecurityKind::CashLike, "MM");
    save_entry(
        &mut db,
        &entry(
            &broker,
            vec![
                held(&up, "5000", "3000"),
                held(&down, "800", "1000"),
                held(&blank, "400", ""),
                held(&mm, "900", ""),
            ],
        ),
    )
    .unwrap();

    let u = card(&db).unwrap();
    assert_eq!(u.gains.text, "1,800.00");
    assert_eq!(u.total.text, "1,800.00");
    assert_eq!(u.unknown.len(), 1);
    assert_eq!(u.unknown[0].amount.text, "400.00");
    assert_eq!(u.note, "Cost missing for 1 account.");
}

#[test]
fn an_account_cost_basis_covers_a_single_figure() {
    let mut db = Db::open_in_memory().unwrap();
    let house = account(&mut db, "12 Main St.", "Investment", None);
    save_entry(&mut db, &balance(&house, "invested", "700000")).unwrap();
    assert_eq!(card(&db).unwrap().unknown.len(), 1);

    let mut form = account_form(&db, Some(&house)).unwrap();
    form.cost_basis = Some("400000".into());
    save_account(&mut db, &form).unwrap();
    let u = card(&db).unwrap();
    assert_eq!(u.gains.text, "300,000.00");
    assert!(u.unknown.is_empty());
}

#[test]
fn only_cash_shows_no_card() {
    let mut db = Db::open_in_memory().unwrap();
    let bank = account(&mut db, "Bank", "Cash", None);
    save_entry(&mut db, &balance(&bank, "cash", "500")).unwrap();
    assert_eq!(card(&db), None);
}

#[test]
fn cost_is_kept_shown_exported_and_refused_where_it_cannot_be() {
    let mut db = Db::open_in_memory().unwrap();
    let broker = account(&mut db, "Broker", "Investment", None);
    let up = security(&mut db, SecurityKind::Invested, "UP");
    let id = save_entry(
        &mut db,
        &entry(&broker, vec![held(&up, "5000", "3,000.50")]),
    )
    .unwrap();

    let form = entry_form(&db, &broker, Some(&id), d(TODAY)).unwrap();
    assert_eq!(form.input.holdings[0].cost, "3000.50");
    let row = &account_detail(&db, &broker, "CAD", d(TODAY))
        .unwrap()
        .entries[0]
        .holdings[0];
    assert_eq!(row.cost.as_ref().unwrap().text, "3,000.50");
    assert_eq!(row.gain.as_ref().unwrap().text, "+1,999.50");
    assert_eq!(
        db.entries().unwrap()[0].holdings[0].cost,
        Some(dec!(3000.50))
    );

    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("export.json");
    newt_core::export::write_json(&db, &file, chrono::Utc::now()).unwrap();
    assert!(
        std::fs::read_to_string(&file)
            .unwrap()
            .contains("\"cost\": \"3000.50\"")
    );

    let negative = entry(&broker, vec![held(&up, "5000", "-1")]);
    let negative = EntryInput {
        id: id.clone(),
        ..negative
    };
    assert!(save_entry(&mut db, &negative).is_err());
    let cash = EntryInput {
        id,
        ..entry(&broker, vec![held("general:cash:CAD", "5", "5")])
    };
    assert!(save_entry(&mut db, &cash).is_err());
}

#[test]
fn a_paste_reads_cost_and_combined_lines_need_all_of_them() {
    let mut db = Db::open_in_memory().unwrap();
    let broker = account(&mut db, "Broker", "Investment", None);
    security(&mut db, SecurityKind::Invested, "UP");
    security(&mut db, SecurityKind::Invested, "DOWN");
    let text = r#"{"newt_holdings":1,"holdings":[
        {"symbol":"UP","name":"Example UP","kind":"invested","currency":"CAD","value":"600","cost":"$1,000.00"},
        {"symbol":"UP","name":"Example UP","kind":"invested","currency":"CAD","value":"400","cost":"200"},
        {"symbol":"DOWN","name":"Example DOWN","kind":"invested","currency":"CAD","value":"50","cost":"40"},
        {"symbol":"DOWN","name":"Example DOWN","kind":"invested","currency":"CAD","value":"50"}
    ]}"#;
    let review = read_pasted_holdings(&db, &broker, text, &[], "2026-12-01").unwrap();
    assert_eq!(review.lines[0].cost.as_ref().unwrap().text, "1,200.00");
    assert_eq!(review.lines[1].cost, None);
    let applied = apply_pasted_holdings(
        &mut db,
        &broker,
        &PasteApply {
            text: text.into(),
            choices: Vec::new(),
        },
    )
    .unwrap();
    assert_eq!(applied.holdings[0].cost, "1200");
    assert_eq!(applied.holdings[1].cost, "");

    let bad = text.replace("\"40\"", "\"-40\"");
    let review = read_pasted_holdings(&db, &broker, &bad, &[], "2026-12-01").unwrap();
    assert!(!review.can_fill);
}

#[test]
fn a_paste_without_cost_keeps_it_while_the_units_are_the_same() {
    let mut db = Db::open_in_memory().unwrap();
    let broker = account(&mut db, "Broker", "Investment", None);
    let up = security(&mut db, SecurityKind::Invested, "UP");
    let mut first = held(&up, "500", "300");
    first.quantity = "10".into();
    save_entry(&mut db, &entry(&broker, vec![first])).unwrap();

    let paste = |units: &str| {
        format!(
            r#"{{"newt_holdings":1,"holdings":[{{"symbol":"UP","name":"Example UP","kind":"invested","currency":"CAD","value":"600","units":"{units}"}}]}}"#
        )
    };
    let read = |db: &Db, units: &str| {
        read_pasted_holdings(db, &broker, &paste(units), &[], "2026-12-15").unwrap()
    };
    assert_eq!(
        read(&db, "10").lines[0].cost.as_ref().unwrap().text,
        "300.00"
    );
    assert_eq!(read(&db, "12").lines[0].cost, None);
}

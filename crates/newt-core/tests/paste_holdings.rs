//! Spec 020: pasting holdings. All data is made up.

mod support;

use newt_core::model::*;
use newt_core::screens::*;
use newt_core::{Currency, Db, Queries};
use support::fixture::*;
use support::holdings::*;

struct App {
    db: Db,
    account: String,
}

fn app() -> App {
    let mut db = Db::open_in_memory().unwrap();
    let input = AccountInput {
        name: "Example Brokerage".into(),
        institution: "Example Broker".into(),
        type_id: type_id(&db, "Investment").to_string(),
        currency: "CAD".into(),
        default_ownership: "100".into(),
        ..AccountInput::default()
    };
    let account = save_account(&mut db, &input).unwrap();
    App { db, account }
}

fn add(
    db: &mut Db,
    kind: SecurityKind,
    symbol: &str,
    exchange: Option<&str>,
    cur: Currency,
) -> Security {
    let class_name = if kind == SecurityKind::CashLike {
        "Cash"
    } else {
        "Canadian equity"
    };
    let c = class(db, class_name);
    let mut s = Security::new(kind, Some(symbol), format!("Example {symbol}"), cur, c.id);
    s.exchange = exchange.map(str::to_string);
    db.write(|w| w.create_security(&s)).unwrap();
    s
}

const EXAMPLE: &str = r#"{
  "newt_holdings": 1,
  "as_of": "2026-12-15",
  "statement_total": "19700.00",
  "holdings": [
    {"symbol": "EXA", "exchange": "TSX", "name": "Example Canadian Equity ETF",
     "kind": "invested", "currency": "CAD", "value": "5000.00", "units": "125.5",
     "class": "Canadian equity"},
    {"symbol": "EXMM", "name": "Example Money Market Fund", "kind": "cash_like",
     "currency": "CAD", "value": "1200.00"},
    {"kind": "cash", "currency": "usd", "value": "-150.00"}
  ]
}"#;

fn read(app: &App, text: &str) -> PasteReview {
    read_pasted_holdings(&app.db, &app.account, text, &[], "2026-12-15").unwrap()
}

fn one(json_line: &str) -> String {
    format!(r#"{{"newt_holdings":1,"holdings":[{json_line}]}}"#)
}

#[test]
fn the_prompts_own_shape_reads() {
    let prompt = holdings_paste_prompt();
    assert!(prompt.contains("\"newt_holdings\": 1"));
    for kind in ["invested", "cash_like", "cash"] {
        assert!(prompt.contains(kind));
    }
    let app = app();
    // The shape in the prompt is a template with prose in the values, so it is
    // reported line by line rather than crashing or being read as holdings.
    let review = read(&app, &prompt);
    assert_eq!(review.lines.len(), 1);
    assert_eq!(review.lines[0].status, "problem");
    assert!(!review.can_fill);
}

#[test]
fn the_example_reads_with_matches_new_and_cash() {
    let mut app = app();
    add(
        &mut app.db,
        SecurityKind::Invested,
        "EXA",
        None,
        Currency::CAD,
    );
    let review = read(&app, EXAMPLE);
    assert!(review.problems.is_empty());
    let l = &review.lines;
    assert_eq!(l.len(), 3);
    assert_eq!(l[0].status, "matched"); // symbol alone, NeWT has no exchange stored
    assert_eq!(l[0].value.as_ref().unwrap().text, "5,000.00");
    assert_eq!(l[0].units.as_deref(), Some("125.5"));
    assert_eq!(l[1].status, "new");
    assert_eq!(l[1].class_label, "Cash"); // cash-like default
    assert_eq!(l[2].status, "matched"); // cash is never New
    assert_eq!(l[2].security_id, None); // made on Accept
    assert_eq!(l[2].currency, "USD");
    assert_eq!(review.statement_total.as_ref().unwrap().text, "19,700.00");
    assert_eq!(review.as_of_note, "");
    assert!(review.can_fill);
}

#[test]
fn a_different_date_warns_and_nothing_changes() {
    let app = app();
    let review = read_pasted_holdings(&app.db, &app.account, EXAMPLE, &[], "2026-12-20").unwrap();
    assert_eq!(
        review.as_of_note,
        "The paste is dated 2026-12-15; this entry is dated 2026-12-20."
    );
    assert!(review.can_fill);
}

#[test]
fn the_wrapper_is_forgiving() {
    let app = app();
    let fenced = format!("Sure! Here it is:\n```json\n{EXAMPLE}\n```\nAnything else?");
    assert_eq!(read(&app, &fenced).lines.len(), 3);
    let bare = r#"[{"symbol":"EXA","name":"A","kind":"invested","currency":"CAD","value":1234.5}]"#;
    let review = read(&app, bare);
    assert_eq!(review.lines[0].value.as_ref().unwrap().text, "1,234.50");
    let precise = read(
        &app,
        &one(r#"{"symbol":"EXA","name":"A","kind":"invested","currency":"CAD","value":0.1}"#),
    );
    assert_eq!(precise.lines[0].value.as_ref().unwrap().amount, "0.1");
}

#[test]
fn whole_paste_problems() {
    let app = app();
    let p = |text: &str| read(&app, text).problems;
    assert_eq!(
        p(r#"{"newt_holdings":2,"holdings":[]}"#),
        vec![
            "This paste is from a newer version of NeWT's format (2). Update NeWT, or ask the LLM for version 1."
        ]
    );
    assert_eq!(
        p(r#"{"newt_holdings":1,"holdings":[]}"#),
        vec!["No holdings were found in the paste."]
    );
    assert!(p("hello").first().unwrap().contains("No JSON"));
    let bad = p("{\n\"newt_holdings\": 1,\n\"holdings\": [ {\"a\" 1} ]\n}");
    assert!(bad[0].starts_with("The paste isn't valid JSON"), "{bad:?}");
    assert!(bad[0].contains("line 3"), "{bad:?}");
    assert!(p(r#"{"holdings":[]}"#)[0].contains("newt_holdings"));
    assert!(!read(&app, "nope").can_fill);
}

#[test]
fn every_line_problem_is_reported_together() {
    let app = app();
    let text = r#"{"newt_holdings":1,"holdings":[
      {"symbol":"A","name":"A","kind":"stock","currency":"CAD","value":"1"},
      {"symbol":"B","name":"B","kind":"invested","currency":"CA","value":"1"},
      {"symbol":"C","name":"C","kind":"invested","currency":"CAD"},
      {"symbol":"D","name":"D","kind":"invested","currency":"CAD","value":"12k"},
      {"symbol":"E","name":"E","kind":"invested","currency":"CAD","value":"1","units":"-3"},
      {"kind":"invested","currency":"CAD","value":"1"},
      {"symbol":"F","name":"F","kind":"invested","currency":"CAD","value":"2"}
    ]}"#;
    let review = read(&app, text);
    let status: Vec<_> = review.lines.iter().map(|l| l.status.as_str()).collect();
    assert_eq!(
        status,
        [
            "problem", "problem", "problem", "problem", "problem", "problem", "new"
        ]
    );
    assert!(review.lines[0].message.contains("isn't one of invested"));
    assert!(review.lines[1].message.contains("3-letter"));
    assert!(review.lines[2].message.contains("no value"));
    assert!(
        review.lines[3]
            .message
            .contains("doesn't read as an amount")
    );
    assert!(review.lines[4].message.contains("units"));
    assert!(review.lines[5].message.contains("no symbol or name"));
    assert_eq!(review.lines[5].position, 6);
    assert!(!review.can_fill);
}

#[test]
fn amounts_strip_separators_and_symbols() {
    let app = app();
    let r = read(
        &app,
        &one(
            r#"{"symbol":"A","name":"A","kind":"invested","currency":"cad","value":"$1,234.50","units":"1 000"}"#,
        ),
    );
    assert_eq!(r.lines[0].value.as_ref().unwrap().amount, "1234.5");
    assert_eq!(r.lines[0].currency, "CAD");
    assert_eq!(r.lines[0].units.as_deref(), Some("1000"));
}

#[test]
fn matching_follows_the_order() {
    let mut app = app();
    let exa_tsx = add(
        &mut app.db,
        SecurityKind::Invested,
        "EXA",
        Some("TSX"),
        Currency::CAD,
    );
    add(
        &mut app.db,
        SecurityKind::Invested,
        "EXB",
        Some("NYSE"),
        Currency::CAD,
    );
    add(
        &mut app.db,
        SecurityKind::Invested,
        "EXB",
        Some("TSX"),
        Currency::CAD,
    );
    add(
        &mut app.db,
        SecurityKind::Invested,
        "EXC",
        None,
        Currency::CAD,
    );
    let line = |extra: &str| {
        let r = read(
            &app,
            &one(&format!(
                r#"{{"kind":"invested","currency":"CAD","value":"1",{extra}}}"#
            )),
        );
        r.lines[0].clone()
    };
    // symbol + exchange
    let l = line(r#""symbol":"exa","exchange":"tsx","name":"x""#);
    assert_eq!(
        (l.status.as_str(), l.security_id),
        ("matched", Some(exa_tsx.id.to_string()))
    );
    // symbol only, exactly one security has it
    assert_eq!(line(r#""symbol":" EXA ","name":"x""#).status, "matched");
    // two listings: choose
    let l = line(r#""symbol":"EXB","name":"x""#);
    assert_eq!(l.status, "choose");
    assert_eq!(l.candidates.len(), 2);
    assert!(l.candidates.iter().any(|c| c.label.contains("NYSE")));
    // a ticker on a different exchange is new
    assert_eq!(
        line(r#""symbol":"EXA","exchange":"NYSE","name":"x""#).status,
        "new"
    );
    // a security stored without an exchange matches a named exchange
    assert_eq!(
        line(r#""symbol":"EXC","exchange":"TSX","name":"x""#).status,
        "matched"
    );
    // name match, ignoring case and spacing, when there is no symbol
    assert_eq!(line(r#""name":"  example   exa ""#).status, "matched");
    // nothing matches
    assert_eq!(line(r#""symbol":"ZZZ","name":"Zed""#).status, "new");
}

#[test]
fn the_name_rule_needs_the_same_kind_and_a_matched_security_must_agree() {
    let mut app = app();
    add(
        &mut app.db,
        SecurityKind::Invested,
        "EXA",
        None,
        Currency::CAD,
    );
    let r = read(
        &app,
        &one(r#"{"name":"Example EXA","kind":"cash_like","currency":"CAD","value":"1"}"#),
    );
    assert_eq!(r.lines[0].status, "new");
    let r = read(
        &app,
        &one(r#"{"symbol":"EXA","name":"x","kind":"invested","currency":"USD","value":"1"}"#),
    );
    assert_eq!(r.lines[0].status, "problem");
    assert_eq!(
        r.lines[0].message,
        "EXA is a CAD security in NeWT but the paste says USD. Fix the paste, or edit the security on Settings."
    );
    assert!(!r.can_fill);
}

#[test]
fn a_deleted_security_is_never_matched() {
    let mut app = app();
    let s = add(
        &mut app.db,
        SecurityKind::Invested,
        "EXA",
        None,
        Currency::CAD,
    );
    app.db.write(|w| w.delete_security(s.id)).unwrap();
    let r = read(
        &app,
        &one(r#"{"symbol":"EXA","name":"x","kind":"invested","currency":"CAD","value":"1"}"#),
    );
    assert_eq!(r.lines[0].status, "new");
}

#[test]
fn two_lines_for_one_security_combine() {
    let mut app = app();
    add(
        &mut app.db,
        SecurityKind::Invested,
        "EXA",
        None,
        Currency::CAD,
    );
    let text = r#"{"newt_holdings":1,"holdings":[
      {"symbol":"EXA","name":"x","kind":"invested","currency":"CAD","value":"100","units":"1.5"},
      {"symbol":"EXA","name":"x","kind":"invested","currency":"CAD","value":"50.25","units":"2"},
      {"symbol":"NEW","name":"n","kind":"invested","currency":"CAD","value":"10","units":"1"},
      {"symbol":"NEW","name":"n","kind":"invested","currency":"CAD","value":"5"},
      {"symbol":"NEW","name":"n","kind":"invested","currency":"USD","value":"5"}
    ]}"#;
    let r = read(&app, text);
    assert_eq!(r.lines.len(), 3);
    assert_eq!(r.lines[0].value.as_ref().unwrap().amount, "150.25");
    assert_eq!(r.lines[0].units.as_deref(), Some("3.5"));
    assert_eq!(r.lines[0].message, "Combined 2 lines");
    assert_eq!(r.lines[1].units, None); // one line had none
    assert_eq!(r.lines[2].status, "problem");
    assert!(r.lines[2].message.contains("line 3"));
}

#[test]
fn reading_writes_nothing_and_a_liability_is_refused() {
    let mut app = app();
    let before = (
        app.db.securities().unwrap().len(),
        app.db.changes().unwrap().len(),
    );
    read(&app, EXAMPLE);
    assert_eq!(
        before,
        (
            app.db.securities().unwrap().len(),
            app.db.changes().unwrap().len()
        )
    );
    let liability = AccountInput {
        name: "Example Loan".into(),
        institution: "Example Bank".into(),
        type_id: type_id(&app.db, "Loan").to_string(),
        currency: "CAD".into(),
        default_ownership: "100".into(),
        ..AccountInput::default()
    };
    let id = save_account(&mut app.db, &liability).unwrap();
    assert!(read_pasted_holdings(&app.db, &id, EXAMPLE, &[], "").is_err());
}

#[test]
fn applying_creates_only_new_securities_in_one_write_and_fills_the_lines() {
    let mut app = app();
    let exa = add(
        &mut app.db,
        SecurityKind::Invested,
        "EXA",
        None,
        Currency::CAD,
    );
    let exb = add(
        &mut app.db,
        SecurityKind::Invested,
        "EXB",
        None,
        Currency::CAD,
    );
    let cad = ensure_cash(&mut app.db, Currency::CAD);
    let cash_class = class(&app.db, "Cash").id.to_string();
    let current = vec![
        HoldingInput {
            security_id: exa.id.to_string(),
            value: "1".into(),
            quantity: String::new(),
            cost: String::new(),
        },
        HoldingInput {
            security_id: exb.id.to_string(),
            value: "3000".into(),
            quantity: String::new(),
            cost: String::new(),
        },
        HoldingInput {
            security_id: cad.id.to_string(),
            value: "1000".into(),
            quantity: String::new(),
            cost: String::new(),
        },
    ];
    let review =
        read_pasted_holdings(&app.db, &app.account, EXAMPLE, &current, "2026-12-15").unwrap();
    let removed: Vec<_> = review.removed.iter().map(|r| r.label.clone()).collect();
    assert_eq!(removed.len(), 2);
    assert!(removed[0].contains("EXB"));
    assert!(removed[1].contains("CAD cash"));
    assert_eq!(review.removed[0].value.as_ref().unwrap().text, "3,000.00");

    let changes_before = app.db.changes().unwrap().len();
    // Missing class: nothing is created.
    let mut apply = PasteApply {
        text: EXAMPLE.into(),
        choices: vec![],
    };
    let err = apply_pasted_holdings(&mut app.db, &app.account, &apply).unwrap_err();
    assert_eq!(err.field.as_deref(), Some("lines.1.class"));
    assert_eq!(app.db.changes().unwrap().len(), changes_before);

    apply.choices.push(LineChoice {
        position: 2,
        security_id: String::new(),
        class_id: cash_class,
    });
    let done = apply_pasted_holdings(&mut app.db, &app.account, &apply).unwrap();
    assert_eq!(done.holdings.len(), 3);
    assert_eq!(done.holdings[0].security_id, exa.id.to_string());
    assert_eq!(done.holdings[0].value, "5000");
    assert_eq!(done.holdings[0].quantity, "125.5");
    assert_eq!(done.statement_total.as_deref(), Some("19700"));
    // EXMM and USD cash were created; nothing else.
    assert_eq!(app.db.changes().unwrap().len(), changes_before + 2);
    assert!(app.db.currency_security(Currency::USD).unwrap().is_some());
    let exmm = app
        .db
        .securities()
        .unwrap()
        .into_iter()
        .find(|s| s.symbol.as_deref() == Some("EXMM"))
        .unwrap();
    assert_eq!(exmm.kind, SecurityKind::CashLike);
    assert_eq!(
        exmm.asset_class_id.to_string(),
        class(&app.db, "Cash").id.to_string()
    );
    assert!(
        done.security_choices
            .iter()
            .any(|c| c.label.contains("EXMM"))
    );

    // The worked example: the balance reads as spec 020 says.
    let preview = holdings_preview(&app.db, &app.account, &done.holdings).unwrap();
    assert_eq!(
        preview.summary,
        "Balance: Invested 5,000.00 CAD, Cash 1,200.00 CAD, Cash -150.00 USD"
    );

    // A second paste now matches everything: nothing new is made.
    let again = read_pasted_holdings(&app.db, &app.account, EXAMPLE, &[], "").unwrap();
    assert!(again.lines.iter().all(|l| l.status == "matched"));
}

#[test]
fn choose_lines_need_a_candidate_and_a_failed_apply_creates_nothing() {
    let mut app = app();
    let nyse = add(
        &mut app.db,
        SecurityKind::Invested,
        "EXB",
        Some("NYSE"),
        Currency::CAD,
    );
    add(
        &mut app.db,
        SecurityKind::Invested,
        "EXB",
        Some("TSX"),
        Currency::CAD,
    );
    let class_id = class(&app.db, "Cash").id.to_string();
    let text = r#"{"newt_holdings":1,"holdings":[
      {"symbol":"NEW1","name":"n","kind":"invested","currency":"CAD","value":"10"},
      {"symbol":"EXB","name":"b","kind":"invested","currency":"CAD","value":"20"}]}"#;
    let before = app.db.securities().unwrap().len();
    let mut apply = PasteApply {
        text: text.into(),
        choices: vec![LineChoice {
            position: 1,
            security_id: String::new(),
            class_id,
        }],
    };
    let err = apply_pasted_holdings(&mut app.db, &app.account, &apply).unwrap_err();
    assert_eq!(err.field.as_deref(), Some("lines.1.security"));
    assert_eq!(app.db.securities().unwrap().len(), before);
    apply.choices.push(LineChoice {
        position: 2,
        security_id: nyse.id.to_string(),
        class_id: String::new(),
    });
    let done = apply_pasted_holdings(&mut app.db, &app.account, &apply).unwrap();
    assert_eq!(done.holdings[1].security_id, nyse.id.to_string());
    assert_eq!(app.db.securities().unwrap().len(), before + 1);
}

#[test]
fn a_paste_with_a_problem_cannot_be_applied() {
    let mut app = app();
    let text = one(r#"{"symbol":"A","name":"A","kind":"x","currency":"CAD","value":"1"}"#);
    let err = apply_pasted_holdings(
        &mut app.db,
        &app.account,
        &PasteApply {
            text,
            choices: vec![],
        },
    )
    .unwrap_err();
    assert_eq!(err.field.as_deref(), Some("lines.0.problem"));
}

#[test]
fn class_hints_preselect_only_when_unambiguous() {
    let app = app();
    let hint = |h: &str| {
        let r = read(
            &app,
            &one(&format!(
                r#"{{"symbol":"Q","name":"Q","kind":"invested","currency":"CAD","value":"1","class":"{h}"}}"#
            )),
        );
        r.lines[0].class_label.clone()
    };
    assert_eq!(hint("cash"), "Cash");
    assert_eq!(hint("nonsense"), "");
    let classes = app.db.asset_classes().unwrap();
    let child = classes.iter().find(|c| c.parent_id.is_some()).unwrap();
    assert_eq!(
        hint(&class_label(&classes, child.id).to_uppercase()),
        class_label(&classes, child.id)
    );
}

#[test]
fn a_pasted_total_that_cant_be_read_is_noted() {
    let app = app();
    let r = read(
        &app,
        r#"{"newt_holdings":1,"statement_total":"lots","holdings":[{"symbol":"Q","name":"Q","kind":"invested","currency":"CAD","value":"1"}]}"#,
    );
    assert!(r.statement_total.is_none());
    assert_eq!(r.statement_total_note, "Couldn't read the statement total.");
    assert!(r.can_fill);
}

#[test]
fn units_on_cash_are_ignored_even_when_unreadable() {
    let app = app();
    let r = read(
        &app,
        &one(r#"{"kind":"cash","currency":"CAD","value":"-5","units":"N/A"}"#),
    );
    assert_eq!(r.lines[0].status, "matched");
    assert_eq!(r.lines[0].units, None);
    assert!(r.can_fill);
}

#[test]
fn brackets_in_the_chat_around_the_json_are_ignored() {
    let app = app();
    let body = r#"{"newt_holdings":1,"holdings":[{"symbol":"Q","name":"Q","kind":"invested","currency":"CAD","value":"1"}]}"#;
    let wrapped = format!("From your statement [1]: {body}\nSee [source](http://x) [2]");
    assert_eq!(read(&app, &wrapped).lines.len(), 1);
    let list = r#"[{"symbol":"Q","name":"Q","kind":"invested","currency":"CAD","value":"1"}]"#;
    let wrapped = format!("Here you go [a]: {list} done [b]");
    assert!(read(&app, &wrapped).problems.is_empty());
}

#[test]
fn json_numbers_keep_every_digit() {
    let app = app();
    let r = read(
        &app,
        &one(
            r#"{"symbol":"Q","name":"Q","kind":"invested","currency":"CAD","value":123456789012345678.123456789,"units":0.123456789012345678901}"#,
        ),
    );
    assert_eq!(
        r.lines[0].value.as_ref().unwrap().amount,
        "123456789012345678.123456789"
    );
    assert_eq!(r.lines[0].units.as_deref(), Some("0.123456789012345678901"));
}

#[test]
fn unknown_fields_are_ignored() {
    let app = app();
    let r = read(
        &app,
        r#"{"newt_holdings":1,"extra":{"a":[1]},"holdings":[{"symbol":"Q","name":"Q","kind":"invested","currency":"CAD","value":"1","note":"x"}]}"#,
    );
    assert!(r.can_fill);
}

#[test]
fn a_symbol_match_keeps_the_saved_kind() {
    let mut app = app();
    add(
        &mut app.db,
        SecurityKind::Invested,
        "EXA",
        None,
        Currency::CAD,
    );
    let r = read(
        &app,
        &one(r#"{"symbol":"EXA","name":"x","kind":"cash_like","currency":"CAD","value":"1"}"#),
    );
    assert_eq!(
        (r.lines[0].status.as_str(), r.lines[0].kind.as_str()),
        ("matched", "invested")
    );

    add(
        &mut app.db,
        SecurityKind::CashLike,
        "EXMM",
        None,
        Currency::CAD,
    );
    let r = read(
        &app,
        &one(
            r#"{"symbol":"EXMM","name":"x","kind":"invested","currency":"CAD","value":"1"},
               {"symbol":"EXMM","name":"x","kind":"cash_like","currency":"CAD","value":"2"}"#,
        ),
    );
    assert_eq!(r.lines.len(), 1);
    assert_eq!(
        (r.lines[0].status.as_str(), r.lines[0].kind.as_str()),
        ("matched", "cash_like")
    );
    assert!(r.can_fill);
}

#[test]
fn choosing_the_same_listing_twice_combines_and_creates_nothing_on_refusal() {
    let mut app = app();
    let nyse = add(
        &mut app.db,
        SecurityKind::Invested,
        "EXB",
        Some("NYSE"),
        Currency::CAD,
    );
    add(
        &mut app.db,
        SecurityKind::Invested,
        "EXB",
        Some("TSX"),
        Currency::CAD,
    );
    let cls = class(&app.db, "Cash").id.to_string();
    let text = r#"{"newt_holdings":1,"holdings":[
      {"symbol":"NEW1","name":"n","kind":"invested","currency":"CAD","value":"10"},
      {"symbol":"EXB","name":"b","kind":"invested","currency":"CAD","value":"20","units":"1"},
      {"symbol":"EXB","name":"b","kind":"invested","currency":"CAD","value":"5","units":"2"}]}"#;
    let pick = |p, id: &str| LineChoice {
        position: p,
        security_id: id.into(),
        class_id: String::new(),
    };
    let before = (
        app.db.securities().unwrap().len(),
        app.db.changes().unwrap().len(),
    );
    // One Choose line unresolved: refused, nothing created, line named.
    let err = apply_pasted_holdings(
        &mut app.db,
        &app.account,
        &PasteApply {
            text: text.into(),
            choices: vec![
                LineChoice {
                    position: 1,
                    security_id: String::new(),
                    class_id: cls.clone(),
                },
                pick(2, &nyse.id.to_string()),
            ],
        },
    )
    .unwrap_err();
    assert_eq!(err.message, "Line 3: Pick which security this is.");
    assert_eq!(
        before,
        (
            app.db.securities().unwrap().len(),
            app.db.changes().unwrap().len()
        )
    );
    // Same listing for both: combined into one holding.
    let done = apply_pasted_holdings(
        &mut app.db,
        &app.account,
        &PasteApply {
            text: text.into(),
            choices: vec![
                LineChoice {
                    position: 1,
                    security_id: String::new(),
                    class_id: cls,
                },
                pick(2, &nyse.id.to_string()),
                pick(3, &nyse.id.to_string()),
            ],
        },
    )
    .unwrap();
    assert_eq!(done.holdings.len(), 2);
    assert_eq!(done.holdings[1].value, "25");
    assert_eq!(done.holdings[1].quantity, "3");
}

#[test]
fn a_held_security_that_may_still_be_chosen_is_not_listed_as_removed() {
    let mut app = app();
    let nyse = add(
        &mut app.db,
        SecurityKind::Invested,
        "EXB",
        Some("NYSE"),
        Currency::CAD,
    );
    add(
        &mut app.db,
        SecurityKind::Invested,
        "EXB",
        Some("TSX"),
        Currency::CAD,
    );
    let current = vec![HoldingInput {
        security_id: nyse.id.to_string(),
        value: "9".into(),
        quantity: String::new(),
        cost: String::new(),
    }];
    let r = read_pasted_holdings(
        &app.db,
        &app.account,
        &one(r#"{"symbol":"EXB","name":"b","kind":"invested","currency":"CAD","value":"20"}"#),
        &current,
        "",
    )
    .unwrap();
    assert_eq!(r.lines[0].status, "choose");
    assert!(r.removed.is_empty());
}

#[test]
fn listings_that_disagree_on_currency_are_not_offered() {
    let mut app = app();
    add(
        &mut app.db,
        SecurityKind::Invested,
        "EXB",
        Some("NYSE"),
        Currency::USD,
    );
    let tsx = add(
        &mut app.db,
        SecurityKind::Invested,
        "EXB",
        Some("TSX"),
        Currency::CAD,
    );
    let r = read(
        &app,
        &one(r#"{"symbol":"EXB","name":"b","kind":"invested","currency":"CAD","value":"20"}"#),
    );
    // Only one listing agrees, so it simply matches.
    assert_eq!(r.lines[0].status, "matched");
    assert_eq!(r.lines[0].security_id, Some(tsx.id.to_string()));
}

#[test]
fn an_unnamed_cash_like_line_is_plain_cash() {
    let app = app();
    let r = read(
        &app,
        &one(r#"{"kind":"cash_like","currency":"USD","value":"100","units":"100","class":"Cash"}"#),
    );
    let line = &r.lines[0];
    assert_eq!(
        (line.status.as_str(), line.kind.as_str()),
        ("matched", "currency")
    );
    assert_eq!(line.label, "USD cash");
    assert_eq!(line.units, None);
    assert!(r.can_fill);
    // It adds to a cash line in the same currency.
    let r = read(
        &app,
        &one(r#"{"kind":"cash","currency":"USD","value":"5"},
               {"kind":"cash_like","currency":"USD","value":"100"}"#),
    );
    assert_eq!(r.lines.len(), 1);
    assert_eq!(r.lines[0].combined, 2);
    assert_eq!(r.lines[0].value.as_ref().unwrap().amount, "105");
}

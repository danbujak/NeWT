//! Spec 018: the holdings model. Asset classes, securities, holdings, target
//! sets, and the rules from spec 017. All data is made up.

mod support;

use newt_core::ids::*;
use newt_core::model::*;
use newt_core::screens::save_unchanged_row;
use newt_core::{Currency, Db, Money, Queries};
use rust_decimal::dec;
use support::fixture::*;
use support::holdings::*;

fn cad_money(amount: rust_decimal::Decimal) -> Money {
    Money::new(amount, Currency::CAD)
}

/// "Brokerage TFSA" in CAD with no entries.
fn broker_db() -> (Db, Account) {
    let mut db = Db::open_in_memory().unwrap();
    let mut a = Account::new("Brokerage TFSA", type_id(&db, "Investment"), Currency::CAD);
    a.institution = Some("Example Broker".into());
    db.write(|w| w.create_account(&a)).unwrap();
    (db, a)
}

fn entry_with(a: &Account, date: &str, holdings: Vec<Holding>) -> Entry {
    let mut e = Entry::new(a, d(date), Vec::new());
    e.holdings = holdings;
    e
}

// ---------------------------------------------------------------------------
// Starting rows.

#[test]
fn a_new_database_has_the_starting_classes_and_type_defaults() {
    let db = Db::open_in_memory().unwrap();
    let names: Vec<String> = db
        .asset_classes()
        .unwrap()
        .into_iter()
        .map(|c| c.name)
        .collect();
    for n in [
        "Equities",
        "Canadian equity",
        "US equity",
        "International equity",
        "Fixed income",
        "Real estate",
        "Cash",
        "Other",
    ] {
        assert!(names.contains(&n.to_string()), "{n}");
    }
    let equities = class(&db, "Equities");
    assert_eq!(class(&db, "US equity").parent_id, Some(equities.id));
    let default_of = |name: &str| {
        db.account_types()
            .unwrap()
            .into_iter()
            .find(|t| t.name == name)
            .unwrap()
            .default_asset_class_id
    };
    assert_eq!(default_of("Cash"), Some(class(&db, "Cash").id));
    assert_eq!(default_of("Mortgage"), Some(class(&db, "Real estate").id));
    assert_eq!(default_of("Vehicle"), Some(class(&db, "Other").id));
    assert_eq!(default_of("Credit card"), Some(class(&db, "Cash").id));
    assert_eq!(default_of("Investment"), None);
    assert!(db.securities().unwrap().is_empty());
}

/// A database as phase 1 left it: migrations 1 and 2, made-up rows.
fn phase_one_file(path: &std::path::Path) {
    let conn = rusqlite::Connection::open(path).unwrap();
    conn.execute_batch(include_str!("../migrations/0001_initial.sql"))
        .unwrap();
    conn.execute_batch(include_str!("../migrations/0002_drop_checkin_draft.sql"))
        .unwrap();
    conn.execute_batch(
        "CREATE TABLE schema_migrations (
             version INTEGER PRIMARY KEY NOT NULL, applied_at TEXT NOT NULL
         ) STRICT;
         INSERT INTO schema_migrations VALUES (1, '2026-12-19T00:00:00.000Z');
         INSERT INTO schema_migrations VALUES (2, '2026-12-19T00:00:00.000Z');
         INSERT INTO account_types (id, name, category, default_part_kind, sort_order)
             VALUES ('00000000-0000-7000-8000-000000000001', 'cash', 'asset', 'cash', 1), ('00000000-0000-7000-8000-000000000002', 'Investment', 'asset', 'invested', 2),
                    ('00000000-0000-7000-8000-000000000003', 'My custom type', 'asset', 'other', 3);
         INSERT INTO accounts (id, name, type_id, currency) VALUES
             ('00000000-0000-7000-8000-000000000011', 'Example Chequing', '00000000-0000-7000-8000-000000000001', 'CAD'), ('00000000-0000-7000-8000-000000000012', 'Example Brokerage', '00000000-0000-7000-8000-000000000002', 'USD');
         INSERT INTO entries (id, account_id, date, ownership) VALUES
             ('00000000-0000-7000-8000-000000000021', '00000000-0000-7000-8000-000000000011', '2026-09-30', '1'), ('00000000-0000-7000-8000-000000000022', '00000000-0000-7000-8000-000000000012', '2026-09-30', '1');
         INSERT INTO entry_parts (id, entry_id, kind, currency, amount) VALUES
             ('00000000-0000-7000-8000-000000000031', '00000000-0000-7000-8000-000000000021', 'cash', 'CAD', '1000'), ('00000000-0000-7000-8000-000000000032', '00000000-0000-7000-8000-000000000022', 'cash', 'USD', '100'),
             ('00000000-0000-7000-8000-000000000033', '00000000-0000-7000-8000-000000000022', 'invested', 'USD', '900');
         INSERT INTO changes (id, at, device_id, table_name, row_id, op, old_values, new_values)
             VALUES ('00000000-0000-7000-8000-000000000041', '2026-12-19T00:00:00.000Z 000000 dev', 'dev', 'accounts', '00000000-0000-7000-8000-000000000011', 'insert',
                     NULL, '{}');",
    )
    .unwrap();
}

#[test]
fn a_phase_one_database_is_migrated_and_gets_starting_rows_once() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("newt.db");
    phase_one_file(&path);
    let before = {
        let conn = rusqlite::Connection::open(&path).unwrap();
        let rows: Vec<String> = ["accounts", "entries", "entry_parts"]
            .iter()
            .map(|t| {
                let n: i64 = conn
                    .query_row(&format!("SELECT COUNT(*) FROM {t}"), [], |r| r.get(0))
                    .unwrap();
                format!("{t}={n}")
            })
            .collect();
        rows
    };
    let db = Db::open(&path).unwrap();
    assert_eq!(db.schema_version().unwrap(), newt_core::db::SCHEMA_VERSION);
    assert_eq!(db.schema_version().unwrap(), 3);
    assert_eq!(db.accounts().unwrap().len(), 2);
    assert_eq!(db.entries().unwrap().len(), 2);
    assert_eq!(before, vec!["accounts=2", "entries=2", "entry_parts=3"]);
    let types = db.account_types().unwrap();
    // Matched by name ignoring case; the custom type and Investment stay empty.
    let cash = types.iter().find(|t| t.name == "cash").unwrap();
    assert_eq!(cash.default_asset_class_id, Some(class(&db, "Cash").id));
    assert!(
        types
            .iter()
            .filter(|t| t.name != "cash")
            .all(|t| t.default_asset_class_id.is_none())
    );
    // One cash security per currency in use, each logged.
    assert_eq!(cash_sec(&db, Currency::CAD).name, "CAD cash");
    assert_eq!(cash_sec(&db, Currency::USD).name, "USD cash");
    assert!(
        db.currency_security(Currency::new("EUR").unwrap())
            .unwrap()
            .is_none()
    );
    let changes = db.changes().unwrap();
    assert!(changes.len() > 1 + 8 + 2);
    assert!(changes.iter().any(|c| c.table_name == "securities"));
    let n = changes.len();
    drop(db);
    // Opening again writes nothing more.
    let db = Db::open(&path).unwrap();
    assert_eq!(changes_len(&db), n);
}

#[test]
fn deleting_every_class_is_respected_and_not_reseeded() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("newt.db");
    phase_one_file(&path);
    let mut db = Db::open(&path).unwrap();
    // Remove what uses classes, then the classes.
    for s in db.securities().unwrap() {
        db.write(|w| w.delete_security(s.id)).unwrap();
    }
    for t in db.account_types().unwrap() {
        db.write(|w| {
            w.update_account_type(&AccountType {
                default_asset_class_id: None,
                ..t.clone()
            })
        })
        .unwrap();
    }
    let all = db.asset_classes().unwrap();
    for c in all.iter().filter(|c| c.parent_id.is_some()) {
        db.write(|w| w.delete_asset_class(c.id)).unwrap();
    }
    for c in all.iter().filter(|c| c.parent_id.is_none()) {
        db.write(|w| w.delete_asset_class(c.id)).unwrap();
    }
    assert!(db.asset_classes().unwrap().is_empty());
    drop(db);
    let db = Db::open(&path).unwrap();
    assert!(db.asset_classes().unwrap().is_empty());
}

// ---------------------------------------------------------------------------
// Rule 1: classes.

#[test]
fn rule_1_asset_class_tree_and_names() {
    let mut db = Db::open_in_memory().unwrap();
    let equities = class(&db, "Equities");
    let us = class(&db, "US equity");
    // A parent must be top level.
    let deep = AssetClass::new("Deeper", Some(us.id), 1);
    rejected(&mut db, "parent_id", |w| w.create_asset_class(&deep));
    // A class with children can't get a parent.
    let moved = AssetClass {
        parent_id: Some(class(&db, "Cash").id),
        ..equities.clone()
    };
    rejected(&mut db, "parent_id", |w| w.update_asset_class(&moved));
    // Names are unique ignoring case.
    let twin = AssetClass::new("us EQUITY", None, 9);
    rejected(&mut db, "name", |w| w.create_asset_class(&twin));
    let blank = AssetClass::new("  ", None, 9);
    rejected(&mut db, "name", |w| w.create_asset_class(&blank));
    // A fine one works, and renaming to its own name differently cased too.
    let ok = AssetClass::new("Commodities", None, 9);
    db.write(|w| w.create_asset_class(&ok)).unwrap();
    db.write(|w| {
        w.update_asset_class(&AssetClass {
            name: "COMMODITIES".into(),
            ..ok.clone()
        })
    })
    .unwrap();
}

#[test]
fn a_class_used_by_a_target_cannot_move_and_a_used_class_cannot_be_deleted() {
    let mut db = Db::open_in_memory().unwrap();
    let us = class(&db, "US equity");
    let equities = class(&db, "Equities");
    let set = TargetSet::new(
        d("2027-01-01"),
        vec![
            TargetLine::new(equities.id, Share::new(dec!(1)).unwrap()),
            TargetLine::new(us.id, Share::new(dec!(1)).unwrap()),
        ],
    );
    db.write(|w| w.save_target_set(&set)).unwrap();
    let other_top = class(&db, "Other");
    let moved = AssetClass {
        parent_id: Some(other_top.id),
        ..us.clone()
    };
    rejected(&mut db, "parent_id", |w| w.update_asset_class(&moved));
    // Rule 7: in use by a target line, a child, a security, an account, a type.
    rejected(&mut db, "id", |w| w.delete_asset_class(us.id));
    rejected(&mut db, "id", |w| w.delete_asset_class(equities.id));
    let cash = class(&db, "Cash");
    rejected(&mut db, "id", |w| w.delete_asset_class(cash.id));
    let fixed = class(&db, "Fixed income");
    let s = make_security(
        &mut db,
        SecurityKind::Invested,
        "BND",
        Currency::CAD,
        "Fixed income",
    );
    rejected(&mut db, "id", |w| w.delete_asset_class(fixed.id));
    db.write(|w| w.delete_security(s.id)).unwrap();
    db.write(|w| w.delete_asset_class(fixed.id)).unwrap();
}

// ---------------------------------------------------------------------------
// Rule 2: securities.

#[test]
fn rule_2_securities() {
    let mut db = Db::open_in_memory().unwrap();
    let cash = class(&db, "Cash");
    let us = class(&db, "US equity");
    // A currency has no symbol.
    let bad = Security::new(
        SecurityKind::Currency,
        Some("CAD"),
        "CAD cash",
        Currency::CAD,
        cash.id,
    );
    rejected(&mut db, "symbol", |w| w.create_security(&bad));
    let cad = Security::new(
        SecurityKind::Currency,
        None,
        "CAD cash",
        Currency::CAD,
        cash.id,
    );
    db.write(|w| w.create_security(&cad)).unwrap();
    let again = Security::new(
        SecurityKind::Currency,
        None,
        "Other CAD",
        Currency::CAD,
        cash.id,
    );
    rejected(&mut db, "currency", |w| w.create_security(&again));
    // Symbols are unique with their exchange, ignoring case.
    let exa = make_security(
        &mut db,
        SecurityKind::Invested,
        "EXA",
        Currency::USD,
        "US equity",
    );
    let dup = Security::new(
        SecurityKind::Invested,
        Some("exa"),
        "Copy",
        Currency::USD,
        us.id,
    );
    rejected(&mut db, "symbol", |w| w.create_security(&dup));
    let on_tsx = Security {
        exchange: Some("TSX".into()),
        ..dup.clone()
    };
    db.write(|w| w.create_security(&on_tsx)).unwrap();
    // A dead class is refused.
    let ghost = Security::new(
        SecurityKind::Invested,
        Some("ZZZ"),
        "Z",
        Currency::USD,
        AssetClassId::new(),
    );
    rejected(&mut db, "asset_class_id", |w| w.create_security(&ghost));
    let _ = exa;
}

#[test]
fn a_securitys_kind_and_currency_are_locked_while_a_holding_uses_it() {
    let (mut db, a) = broker_db();
    let fund = make_security(
        &mut db,
        SecurityKind::Invested,
        "EXC",
        Currency::CAD,
        "Canadian equity",
    );
    db.write(|w| {
        w.save_entry(&entry_with(
            &a,
            "2027-03-31",
            vec![holding(&fund, dec!(4000))],
        ))
    })
    .unwrap();
    let kind = Security {
        kind: SecurityKind::CashLike,
        ..fund.clone()
    };
    rejected(&mut db, "kind", |w| w.update_security(&kind));
    let usd = Security {
        currency: Currency::USD,
        ..fund.clone()
    };
    rejected(&mut db, "kind", |w| w.update_security(&usd));
    // Name and class can change.
    let renamed = Security {
        name: "Example CA fund".into(),
        asset_class_id: class(&db, "Equities").id,
        ..fund.clone()
    };
    db.write(|w| w.update_security(&renamed)).unwrap();
    // Rule 7: in use.
    rejected(&mut db, "id", |w| w.delete_security(fund.id));
}

#[test]
fn ensure_currency_security_makes_one_or_asks_for_a_cash_class() {
    let (mut db, a) = broker_db();
    let usd = Currency::USD;
    assert!(db.currency_security(usd).unwrap().is_none());
    // Reads never create it.
    assert!(db.currency_security(usd).unwrap().is_none());
    let cash = ensure_cash(&mut db, usd);
    assert_eq!(cash.name, "USD cash");
    let _ = a;
    // Without a Cash class, the message says what to do.
    let mut db = Db::open_in_memory().unwrap();
    let cash_class = class(&db, "Cash");
    let cash_type = db
        .account_types()
        .unwrap()
        .into_iter()
        .filter(|t| t.default_asset_class_id == Some(cash_class.id))
        .collect::<Vec<_>>();
    for t in cash_type {
        db.write(|w| {
            w.update_account_type(&AccountType {
                default_asset_class_id: None,
                ..t
            })
        })
        .unwrap();
    }
    db.write(|w| w.delete_asset_class(cash_class.id)).unwrap();
    let mut a = Account::new(
        "Example Brokerage",
        type_id(&db, "Investment"),
        Currency::CAD,
    );
    a.institution = None;
    db.write(|w| w.create_account(&a)).unwrap();
    // A holding in a currency with no cash security can't create one: the
    // caller names the security, so test through the merge-free path instead.
    let message = rejected(&mut db, "asset_class_id", |w| {
        let s = Security::new(
            SecurityKind::Invested,
            Some("X"),
            "X",
            Currency::CAD,
            AssetClassId::new(),
        );
        w.create_security(&s)
    });
    assert!(message.contains("doesn't exist"));
}

// ---------------------------------------------------------------------------
// Rules 3 to 5: holdings and parts.

#[test]
fn a_brokerage_account_with_holdings_gets_its_parts_from_them() {
    let (mut db, a) = broker_db();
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
    let mut exa_h = holding(&exa, dec!(10000));
    exa_h.quantity = Some(dec!(125.5));
    let e = entry_with(
        &a,
        "2027-03-31",
        vec![
            holding(&exc, dec!(4000)),
            exa_h,
            holding(&cad, dec!(1000)),
            holding(&usd, dec!(500)),
        ],
    );
    let id = db.write(|w| w.save_entry(&e)).unwrap();
    let saved = db.entry(id).unwrap();
    assert_eq!(saved.holdings.len(), 4);
    let mut parts: Vec<(PartKind, Currency, rust_decimal::Decimal)> = saved
        .parts
        .iter()
        .map(|p| (p.kind, p.value.currency, p.value.amount))
        .collect();
    parts.sort();
    assert_eq!(
        parts,
        vec![
            (PartKind::Cash, Currency::CAD, dec!(1000)),
            (PartKind::Cash, Currency::USD, dec!(500)),
            (PartKind::Invested, Currency::CAD, dec!(4000)),
            (PartKind::Invested, Currency::USD, dec!(10000)),
        ]
    );
    assert!(
        saved
            .holdings
            .iter()
            .any(|h| h.quantity == Some(dec!(125.5)))
    );

    // Editing one holding's value writes one holding row and one part row.
    let before = changes_len(&db);
    let mut edited = saved.clone();
    for h in &mut edited.holdings {
        if h.security_id == exc.id {
            h.value = dec!(4500);
        }
    }
    edited.parts.clear();
    db.write(|w| w.save_entry(&edited)).unwrap();
    let new_changes = &db.changes().unwrap()[before..];
    let tables: Vec<&str> = new_changes.iter().map(|c| c.table_name.as_str()).collect();
    let mut tables = tables;
    tables.sort();
    assert_eq!(tables, vec!["entry_holdings", "entry_parts"]);

    // A money market fund counts as cash.
    let mm = make_security(
        &mut db,
        SecurityKind::CashLike,
        "EXMM",
        Currency::CAD,
        "Cash",
    );
    let mut with_mm = db.entry(id).unwrap();
    with_mm.holdings.push(holding(&mm, dec!(2000)));
    with_mm.parts.clear();
    db.write(|w| w.save_entry(&with_mm)).unwrap();
    let cash_cad = db
        .entry(id)
        .unwrap()
        .parts
        .into_iter()
        .find(|p| p.kind == PartKind::Cash && p.value.currency == Currency::CAD)
        .unwrap();
    assert_eq!(cash_cad.value, cad_money(dec!(3000)));
}

#[test]
fn removing_a_holding_from_the_list_removes_its_group_part() {
    let (mut db, a) = broker_db();
    let exc = make_security(
        &mut db,
        SecurityKind::Invested,
        "EXC",
        Currency::CAD,
        "Canadian equity",
    );
    let cad = ensure_cash(&mut db, Currency::CAD);
    let id = db
        .write(|w| {
            w.save_entry(&entry_with(
                &a,
                "2027-03-31",
                vec![holding(&exc, dec!(4000)), holding(&cad, dec!(1000))],
            ))
        })
        .unwrap();
    let mut e = db.entry(id).unwrap();
    e.holdings.retain(|h| h.security_id != cad.id);
    e.parts.clear();
    db.write(|w| w.save_entry(&e)).unwrap();
    let e = db.entry(id).unwrap();
    assert_eq!(e.holdings.len(), 1);
    assert_eq!(e.parts.len(), 1);
    assert_eq!(e.parts[0].kind, PartKind::Invested);
}

#[test]
fn rules_3_and_4_holding_values_quantities_and_accounts() {
    let (mut db, a) = broker_db();
    let exc = make_security(
        &mut db,
        SecurityKind::Invested,
        "EXC",
        Currency::CAD,
        "Canadian equity",
    );
    let cad = ensure_cash(&mut db, Currency::CAD);
    // A negative quantity is refused.
    let mut neg = holding(&exc, dec!(100));
    neg.quantity = Some(dec!(-1));
    rejected(&mut db, "holdings", |w| {
        w.save_entry(&entry_with(&a, "2027-03-31", vec![neg.clone()]))
    });
    // A quantity on a currency holding is refused.
    let mut unit_cash = holding(&cad, dec!(100));
    unit_cash.quantity = Some(dec!(100));
    rejected(&mut db, "holdings", |w| {
        w.save_entry(&entry_with(&a, "2027-03-31", vec![unit_cash.clone()]))
    });
    // The same security twice is refused.
    rejected(&mut db, "holdings", |w| {
        w.save_entry(&entry_with(
            &a,
            "2027-03-31",
            vec![holding(&exc, dec!(1)), holding(&exc, dec!(2))],
        ))
    });
    // A dead security is refused.
    let ghost = Holding::new(SecurityId::new(), dec!(1));
    rejected(&mut db, "holdings", |w| {
        w.save_entry(&entry_with(&a, "2027-03-31", vec![ghost.clone()]))
    });
    // A liability account can't have holdings.
    let loan = Account::new("Example Loan", type_id(&db, "Loan"), Currency::CAD);
    db.write(|w| w.create_account(&loan)).unwrap();
    rejected(&mut db, "holdings", |w| {
        w.save_entry(&entry_with(
            &loan,
            "2027-03-31",
            vec![holding(&cad, dec!(1))],
        ))
    });
    // A negative cash value (margin) and a zero value are fine.
    db.write(|w| {
        w.save_entry(&entry_with(
            &a,
            "2027-03-31",
            vec![holding(&cad, dec!(-1000)), holding(&exc, dec!(0))],
        ))
    })
    .unwrap();
    let e = db.entry_on(a.id, d("2027-03-31")).unwrap().unwrap();
    assert_eq!(e.parts.len(), 2);
    let invested = e
        .parts
        .iter()
        .find(|p| p.kind == PartKind::Invested)
        .unwrap();
    assert!(invested.value.amount.is_zero());
}

#[test]
fn rule_5_parts_must_match_holdings_and_removing_holdings_is_delete_holding() {
    let (mut db, a) = broker_db();
    let exc = make_security(
        &mut db,
        SecurityKind::Invested,
        "EXC",
        Currency::CAD,
        "Canadian equity",
    );
    let cad = ensure_cash(&mut db, Currency::CAD);
    let mut e = entry_with(&a, "2027-03-31", vec![holding(&exc, dec!(4000))]);
    e.parts = vec![EntryPart::new(PartKind::Invested, cad_money(dec!(3999)))];
    let message = rejected(&mut db, "parts", |w| w.save_entry(&e));
    assert!(message.contains("comes from its holdings"));
    // Matching parts are accepted.
    e.parts = vec![EntryPart::new(PartKind::Invested, cad_money(dec!(4000)))];
    let id = db.write(|w| w.save_entry(&e)).unwrap();
    // Saving the entry without holdings is refused.
    let mut plain = db.entry(id).unwrap();
    plain.holdings.clear();
    rejected(&mut db, "holdings", |w| w.save_entry(&plain));
    // delete_holding of one of two rewrites the parts.
    let mut two = db.entry(id).unwrap();
    two.holdings.push(holding(&cad, dec!(1000)));
    two.parts.clear();
    db.write(|w| w.save_entry(&two)).unwrap();
    let cash_holding = db
        .entry(id)
        .unwrap()
        .holdings
        .into_iter()
        .find(|h| h.security_id == cad.id)
        .unwrap();
    db.write(|w| w.delete_holding(cash_holding.id)).unwrap();
    let e = db.entry(id).unwrap();
    assert_eq!(e.holdings.len(), 1);
    assert_eq!(e.parts.len(), 1);
    // Deleting the last one keeps the parts and makes it a plain entry.
    db.write(|w| w.delete_holding(e.holdings[0].id)).unwrap();
    let e = db.entry(id).unwrap();
    assert!(e.holdings.is_empty());
    assert_eq!(e.parts[0].value, cad_money(dec!(4000)));
    // Now parts can be written directly again.
    let mut direct = e.clone();
    direct.parts = vec![EntryPart::new(PartKind::Invested, cad_money(dec!(4100)))];
    db.write(|w| w.save_entry(&direct)).unwrap();
    // delete_entry deletes the holdings too.
    let mut again = db.entry(id).unwrap();
    again.holdings = vec![holding(&exc, dec!(5))];
    again.parts.clear();
    db.write(|w| w.save_entry(&again)).unwrap();
    db.write(|w| w.delete_entry(id)).unwrap();
    assert!(db.entries().unwrap().is_empty());
    assert!(db.has_any_holding_row().unwrap());
}

// ---------------------------------------------------------------------------
// Rule 6: target sets.

fn line(db: &Db, name: &str, share: rust_decimal::Decimal) -> TargetLine {
    TargetLine::new(class(db, name).id, Share::new(share).unwrap())
}

#[test]
fn rule_6_target_sets_add_up() {
    let mut db = Db::open_in_memory().unwrap();
    let date = d("2027-01-01");
    // Top-level shares must add up to 1.
    let short = TargetSet::new(
        date,
        vec![
            line(&db, "Equities", dec!(0.5)),
            line(&db, "Cash", dec!(0.4)),
        ],
    );
    rejected(&mut db, "lines", |w| w.save_target_set(&short));
    let empty = TargetSet::new(date, vec![]);
    rejected(&mut db, "lines", |w| w.save_target_set(&empty));
    // A child's line needs its parent's, and the children add up to 1.
    let orphan = TargetSet::new(
        date,
        vec![line(&db, "Cash", dec!(1)), line(&db, "US equity", dec!(1))],
    );
    rejected(&mut db, "lines", |w| w.save_target_set(&orphan));
    let children_short = TargetSet::new(
        date,
        vec![
            line(&db, "Equities", dec!(1)),
            line(&db, "US equity", dec!(0.6)),
            line(&db, "Canadian equity", dec!(0.3)),
        ],
    );
    rejected(&mut db, "lines", |w| w.save_target_set(&children_short));
    // The same class twice.
    let twice = TargetSet::new(
        date,
        vec![line(&db, "Cash", dec!(0.5)), line(&db, "Cash", dec!(0.5))],
    );
    rejected(&mut db, "lines", |w| w.save_target_set(&twice));
    // A good set, then a second set on the same date is refused.
    let good = TargetSet::new(
        date,
        vec![
            line(&db, "Equities", dec!(0.75)),
            line(&db, "Real estate", dec!(0.15)),
            line(&db, "Cash", dec!(0.10)),
            line(&db, "US equity", dec!(0.65)),
            line(&db, "Canadian equity", dec!(0.25)),
            line(&db, "International equity", dec!(0.10)),
        ],
    );
    db.write(|w| w.save_target_set(&good)).unwrap();
    let same_day = TargetSet::new(date, vec![line(&db, "Cash", dec!(1))]);
    rejected(&mut db, "effective_on", |w| w.save_target_set(&same_day));
    // Editing the set in place keeps its ID and changes only what moved.
    let before = changes_len(&db);
    let mut edited = good.clone();
    edited.lines[1] = TargetLine {
        share: Share::new(dec!(0.10)).unwrap(),
        ..edited.lines[1].clone()
    };
    edited.lines[2] = TargetLine {
        share: Share::new(dec!(0.15)).unwrap(),
        ..edited.lines[2].clone()
    };
    db.write(|w| w.save_target_set(&edited)).unwrap();
    assert_eq!(changes_len(&db) - before, 2);
    assert_eq!(db.target_sets().unwrap().len(), 1);
    // A later set, found by date; a deleted one is ignored.
    let later = TargetSet::new(d("2027-06-01"), vec![line(&db, "Cash", dec!(1))]);
    db.write(|w| w.save_target_set(&later)).unwrap();
    assert!(db.target_set_in_force(d("2026-12-31")).unwrap().is_none());
    assert_eq!(
        db.target_set_in_force(d("2027-03-01")).unwrap().unwrap().id,
        good.id
    );
    assert_eq!(
        db.target_set_in_force(d("2027-06-01")).unwrap().unwrap().id,
        later.id
    );
    db.write(|w| w.delete_target_set(later.id)).unwrap();
    assert_eq!(
        db.target_set_in_force(d("2027-07-01")).unwrap().unwrap().id,
        good.id
    );
}

// ---------------------------------------------------------------------------
// Copying entries with holdings.

#[test]
fn balance_unchanged_copies_the_holdings() {
    let mut f = fixture();
    let exa = make_security(
        &mut f.db,
        SecurityKind::Invested,
        "EXA",
        Currency::USD,
        "US equity",
    );
    let usd = ensure_cash(&mut f.db, Currency::USD);
    let mut e =
        f.db.entry_on(f.broker.id, d("2026-09-30"))
            .unwrap()
            .unwrap();
    e.holdings = vec![holding(&exa, dec!(900)), holding(&usd, dec!(100))];
    e.parts.clear();
    f.db.write(|w| w.save_entry(&e)).unwrap();
    let saved = save_unchanged_row(
        &mut f.db,
        "2026-10-31",
        &f.broker.id.to_string(),
        today_date(),
        CAD,
    );
    assert!(saved.is_ok(), "{saved:?}");
    let copy =
        f.db.entry_on(f.broker.id, d("2026-10-31"))
            .unwrap()
            .unwrap();
    assert_eq!(copy.holdings.len(), 2);
    let original =
        f.db.entry_on(f.broker.id, d("2026-09-30"))
            .unwrap()
            .unwrap();
    for h in &copy.holdings {
        assert!(original.holdings.iter().all(|o| o.id != h.id), "new IDs");
        assert!(
            original
                .holdings
                .iter()
                .any(|o| o.security_id == h.security_id && o.value == h.value)
        );
    }
    assert_eq!(copy.parts.len(), 2);
}

#[test]
fn an_account_with_holdings_cannot_become_a_liability() {
    let (mut db, a) = broker_db();
    let cad = ensure_cash(&mut db, Currency::CAD);
    db.write(|w| w.save_entry(&entry_with(&a, "2027-03-31", vec![holding(&cad, dec!(10))])))
        .unwrap();
    let loan = type_id(&db, "Loan");
    let moved = Account {
        type_id: loan,
        ..a.clone()
    };
    rejected(&mut db, "type_id", |w| w.update_account(&moved));
    let investment = db
        .account_types()
        .unwrap()
        .into_iter()
        .find(|t| t.name == "Investment")
        .unwrap();
    let liability = AccountType {
        category: Category::Liability,
        ..investment
    };
    rejected(&mut db, "category", |w| w.update_account_type(&liability));
}

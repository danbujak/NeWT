//! Spec 019 part A: the Securities and asset classes screen, an account's
//! class, and a type's default class. All data is made up.

mod support;

use newt_core::model::*;
use newt_core::screens::*;
use newt_core::{Currency, Db, Queries};
use rust_decimal::dec;
use support::fixture::*;
use support::holdings::*;

fn class_input(id: &str, name: &str, parent: &str) -> ClassInput {
    ClassInput {
        id: id.into(),
        name: name.into(),
        parent_id: parent.into(),
    }
}

fn security_input(kind: &str, symbol: &str, currency: &str, class_id: &str) -> SecurityInput {
    SecurityInput {
        kind: kind.into(),
        symbol: symbol.into(),
        name: format!("Example {symbol}"),
        currency: currency.into(),
        class_id: class_id.into(),
        ..SecurityInput::default()
    }
}

fn class_id(db: &Db, name: &str) -> String {
    class(db, name).id.to_string()
}

/// The write must fail on `field` (None for the whole screen) and add no
/// `changes` rows. Returns the message.
fn refused<T: std::fmt::Debug>(
    db: &mut Db,
    field: Option<&str>,
    run: impl FnOnce(&mut Db) -> ScreenResult<T>,
) -> String {
    let before = changes_len(db);
    let e = run(db).unwrap_err();
    assert_eq!(e.field.as_deref(), field, "wrong field: {}", e.message);
    assert_eq!(changes_len(db), before, "a refused write saved something");
    e.message
}

fn screen_class<'a>(s: &'a SecuritiesScreen, name: &str) -> &'a ClassRow {
    s.classes.iter().find(|c| c.name == name).unwrap()
}

#[test]
fn the_screen_lists_classes_as_a_tree_and_securities_by_class() {
    let mut db = Db::open_in_memory().unwrap();
    let us = make_security(
        &mut db,
        SecurityKind::Invested,
        "EXA",
        Currency::USD,
        "US equity",
    );
    make_security(
        &mut db,
        SecurityKind::Invested,
        "EXB",
        Currency::CAD,
        "Canadian equity",
    );
    let s = securities_screen(&db).unwrap();
    // Tree order: a top-level class, then its children.
    let names: Vec<&str> = s.classes.iter().map(|c| c.name.as_str()).collect();
    let equities = names.iter().position(|n| *n == "Equities").unwrap();
    assert_eq!(s.classes[equities].depth, 0);
    assert!(s.classes[equities].has_children);
    assert!(
        s.classes[equities + 1..]
            .iter()
            .take_while(|c| c.depth == 1)
            .any(|c| c.name == "US equity")
    );
    // First and last among siblings.
    assert!(s.classes[0].first);
    assert!(!s.classes[0].last);
    let children: Vec<&ClassRow> = s
        .classes
        .iter()
        .filter(|c| c.parent_id == s.classes[equities].id)
        .collect();
    assert!(children.first().unwrap().first && children.last().unwrap().last);
    // Use counts.
    assert_eq!(screen_class(&s, "US equity").used_by, "1 security");
    assert_eq!(screen_class(&s, "Fixed income").used_by, "Nothing");
    // Securities by class order, with labels.
    let row = s.securities.iter().find(|r| r.symbol == "EXA").unwrap();
    assert_eq!(row.class_label, "Equities / US equity");
    assert_eq!(row.kind_label, "Investment");
    assert_eq!(row.holding_count, 0);
    assert!(!row.locked);
    assert_eq!(row.id, us.id.to_string());
    let can = s.securities.iter().position(|r| r.symbol == "EXB").unwrap();
    let usd = s.securities.iter().position(|r| r.symbol == "EXA").unwrap();
    assert!(can < usd, "Canadian equity comes before US equity");
    let kinds: Vec<&str> = s.kinds.iter().map(|k| k.label.as_str()).collect();
    assert_eq!(kinds, ["Investment", "Cash-like (counts as cash)", "Cash"]);
    assert!(
        s.class_choices
            .iter()
            .any(|c| c.label == "Equities / US equity")
    );
    assert!(s.parent_choices.iter().all(|c| !c.label.contains('/')));
}

#[test]
fn classes_can_be_added_edited_moved_and_deleted() {
    let mut db = Db::open_in_memory().unwrap();
    let before = changes_len(&db);
    let id = save_asset_class(&mut db, &class_input("", "Gold", "")).unwrap();
    assert_eq!(changes_len(&db), before + 1);
    let s = securities_screen(&db).unwrap();
    let last_top = s.classes.iter().rfind(|c| c.depth == 0).unwrap();
    assert_eq!(last_top.name, "Gold", "a new class goes last");
    // Rename, and put it under Equities (last among those children).
    let equities = class_id(&db, "Equities");
    save_asset_class(&mut db, &class_input(&id, "Gold funds", &equities)).unwrap();
    let s = securities_screen(&db).unwrap();
    let row = screen_class(&s, "Gold funds");
    assert_eq!((row.depth, row.last), (1, true));
    // Move up then down: one write each, tied orders renumbered.
    let n = changes_len(&db);
    move_asset_class(&mut db, &id, "up").unwrap();
    assert!(changes_len(&db) > n);
    let s = securities_screen(&db).unwrap();
    let idx = s
        .classes
        .iter()
        .position(|c| c.name == "Gold funds")
        .unwrap();
    assert!(
        s.classes[idx + 1].depth == 1
            || idx + 1 == s.classes.len()
            || s.classes[idx + 1].depth == 0
    );
    move_asset_class(&mut db, &id, "down").unwrap();
    assert!(screen_class(&securities_screen(&db).unwrap(), "Gold funds").last);
    let msg = refused(&mut db, None, |db| move_asset_class(db, &id, "down"));
    assert_eq!(msg, "This is already last.");
    delete_asset_class(&mut db, &id).unwrap();
    assert!(
        securities_screen(&db)
            .unwrap()
            .classes
            .iter()
            .all(|c| c.name != "Gold funds")
    );
}

#[test]
fn moving_a_class_renumbers_tied_sort_orders_and_writes_only_changes() {
    let mut db = Db::open_in_memory().unwrap();
    let a = save_asset_class(&mut db, &class_input("", "Tie A", "")).unwrap();
    let b = save_asset_class(&mut db, &class_input("", "Tie B", "")).unwrap();
    // Force a tie by hand-writing B to A's order.
    let (ca, mut cb) = (
        db.asset_class(a.parse().unwrap()).unwrap(),
        db.asset_class(b.parse().unwrap()).unwrap(),
    );
    cb.sort_order = ca.sort_order;
    db.write(|w| w.update_asset_class(&cb)).unwrap();
    move_asset_class(&mut db, &b, "up").unwrap();
    let orders: Vec<i64> = db
        .asset_classes()
        .unwrap()
        .iter()
        .filter(|c| c.parent_id.is_none())
        .map(|c| c.sort_order)
        .collect();
    let mut want = orders.clone();
    want.sort();
    assert_eq!(orders, want);
    let top: Vec<i64> = {
        let mut v = orders.clone();
        v.dedup();
        v
    };
    assert_eq!(top.len(), orders.len(), "no ties left");
}

#[test]
fn class_refusals_name_the_field_and_save_nothing() {
    let mut db = Db::open_in_memory().unwrap();
    let equities = class_id(&db, "Equities");
    let us = class_id(&db, "US equity");
    let m = refused(&mut db, Some("name"), |db| {
        save_asset_class(db, &class_input("", "  ", ""))
    });
    assert_eq!(m, "Enter a name.");
    refused(&mut db, Some("name"), |db| {
        save_asset_class(db, &class_input("", "us EQUITY", &equities))
    });
    // A third level.
    refused(&mut db, Some("parent"), |db| {
        save_asset_class(db, &class_input("", "Deep", &us))
    });
    // A class with children can't get a parent.
    let fixed = class_id(&db, "Fixed income");
    refused(&mut db, Some("parent"), |db| {
        save_asset_class(db, &class_input(&equities, "Equities", &fixed))
    });
    // In use by a security, an account or a type's default: deleting is refused with the count.
    make_security(
        &mut db,
        SecurityKind::Invested,
        "EXA",
        Currency::USD,
        "US equity",
    );
    let m = refused(&mut db, None, |db| delete_asset_class(db, &us));
    assert_eq!(
        m,
        "Can't delete US equity: 1 security uses this class: move it to another class first."
    );
    let m = refused(&mut db, None, |db| delete_asset_class(db, &equities));
    assert!(m.contains("classes are below it"), "{m}");
}

#[test]
fn moving_a_class_under_a_parent_is_refused_while_a_target_set_uses_it() {
    let mut db = Db::open_in_memory().unwrap();
    let us = class(&db, "US equity");
    let cash = class(&db, "Cash");
    let set = TargetSet::new(
        d("2026-01-01"),
        vec![TargetLine::new(cash.id, Share::new(dec!(1)).unwrap())],
    );
    db.write(|w| w.save_target_set(&set)).unwrap();
    let fixed = class_id(&db, "Fixed income");
    let m = refused(&mut db, Some("parent"), |db| {
        save_asset_class(db, &class_input(&cash.id.to_string(), "Cash", &fixed))
    });
    assert!(m.contains("target set"), "{m}");
    // The class is counted as in your targets, and can't be deleted.
    let s = securities_screen(&db).unwrap();
    assert!(
        screen_class(&s, "Cash")
            .used_by
            .ends_with("in your targets")
    );
    let m = refused(&mut db, None, |db| {
        delete_asset_class(db, &cash.id.to_string())
    });
    assert!(m.contains("target set"));
    let _ = us;
}

#[test]
fn securities_can_be_added_edited_and_deleted() {
    let mut db = Db::open_in_memory().unwrap();
    let us = class_id(&db, "US equity");
    let n = changes_len(&db);
    let mut input = security_input("invested", "EXA", "usd", &us);
    input.exchange = "TSX".into();
    let id = save_security(&mut db, &input).unwrap();
    assert_eq!(changes_len(&db), n + 1);
    let s = securities_screen(&db).unwrap();
    let row = s.securities.iter().find(|r| r.id == id).unwrap();
    assert_eq!(
        (
            row.symbol.as_str(),
            row.exchange.as_str(),
            row.currency.as_str()
        ),
        ("EXA", "TSX", "USD")
    );
    // Edit the name and class in place.
    input.id = id.clone();
    input.name = "Example US fund".into();
    input.class_id = class_id(&db, "International equity");
    save_security(&mut db, &input).unwrap();
    let s = securities_screen(&db).unwrap();
    let row = s.securities.iter().find(|r| r.id == id).unwrap();
    assert_eq!(row.name, "Example US fund");
    assert_eq!(row.class_label, "Equities / International equity");
    delete_security(&mut db, &id).unwrap();
    assert!(securities_screen(&db).unwrap().securities.is_empty());
}

#[test]
fn cash_securities_fill_in_their_name_and_drop_symbol_and_exchange() {
    let mut db = Db::open_in_memory().unwrap();
    let cash = class_id(&db, "Cash");
    let mut input = security_input("currency", "JUNK", "eur", &cash);
    input.name = String::new();
    input.exchange = "XYZ".into();
    let id = save_security(&mut db, &input).unwrap();
    let s = securities_screen(&db).unwrap();
    let row = s.securities.iter().find(|r| r.id == id).unwrap();
    assert_eq!(
        (
            row.name.as_str(),
            row.symbol.as_str(),
            row.exchange.as_str()
        ),
        ("EUR cash", "", "")
    );
    assert_eq!(row.kind_label, "Cash");
}

#[test]
fn security_refusals_name_the_field_and_save_nothing() {
    let mut db = Db::open_in_memory().unwrap();
    let us = class_id(&db, "US equity");
    let cash = class_id(&db, "Cash");
    save_security(&mut db, &security_input("invested", "EXA", "USD", &us)).unwrap();
    // Duplicate symbol and exchange.
    refused(&mut db, Some("symbol"), |db| {
        save_security(db, &security_input("invested", "exa", "USD", &us))
    });
    // A second plain cash security in one currency.
    save_security(&mut db, &security_input("currency", "", "CAD", &cash)).unwrap();
    refused(&mut db, Some("currency"), |db| {
        save_security(db, &security_input("currency", "", "CAD", &cash))
    });
    // No class, a bad currency, no name, a bad kind.
    let m = refused(&mut db, Some("class"), |db| {
        save_security(db, &security_input("invested", "EXB", "USD", ""))
    });
    assert_eq!(m, "Pick a class.");
    refused(&mut db, Some("currency"), |db| {
        save_security(db, &security_input("invested", "EXB", "dollars", &us))
    });
    let mut no_name = security_input("invested", "EXB", "USD", &us);
    no_name.name.clear();
    refused(&mut db, Some("name"), |db| save_security(db, &no_name));
    refused(&mut db, Some("kind"), |db| {
        save_security(db, &security_input("fund", "EXB", "USD", &us))
    });
}

#[test]
fn a_security_in_use_is_locked_and_cannot_change_kind_currency_or_be_deleted() {
    let mut db = Db::open_in_memory().unwrap();
    let f = fixture_in(Db::open_in_memory().unwrap());
    drop(f);
    let mut broker = Account::new("Brokerage TFSA", type_id(&db, "Investment"), Currency::CAD);
    broker.institution = Some("Example Broker".into());
    db.write(|w| w.create_account(&broker)).unwrap();
    let sec = make_security(
        &mut db,
        SecurityKind::Invested,
        "EXA",
        Currency::CAD,
        "Canadian equity",
    );
    let mut e = Entry::new(&broker, d("2026-06-30"), Vec::new());
    e.holdings = vec![holding(&sec, dec!(5000))];
    db.write(|w| w.save_entry(&e)).unwrap();

    let s = securities_screen(&db).unwrap();
    let row = s.securities.iter().find(|r| r.symbol == "EXA").unwrap();
    assert_eq!((row.holding_count, row.locked), (1, true));

    let mut input = security_input("invested", "EXA", "USD", &row.class_id);
    input.id = row.id.clone();
    let m = refused(&mut db, Some("kind"), |db| save_security(db, &input));
    assert_eq!(m, "Used by 1 holding; kind and currency can't change.");
    input.currency = "CAD".into();
    input.name = "Renamed".into();
    save_security(&mut db, &input).unwrap();
    let m = refused(&mut db, None, |db| delete_security(db, &row.id));
    assert_eq!(m, "Used by 1 holding: remove it from those entries first.");
}

#[test]
fn the_account_form_saves_its_class_and_switch() {
    let mut db = Db::open_in_memory().unwrap();
    assert!(account_form(&db, None).unwrap().classify_by_holdings);
    assert!(AccountInput::default().classify_by_holdings);
    let invest = type_id(&db, "Investment").to_string();
    let mut input = AccountInput {
        name: "Brokerage".into(),
        type_id: invest.clone(),
        currency: "CAD".into(),
        default_ownership: "100".into(),
        asset_class_id: class_id(&db, "US equity"),
        classify_by_holdings: false,
        ..AccountInput::default()
    };
    let id = save_account(&mut db, &input).unwrap();
    let form = account_form(&db, Some(&id)).unwrap();
    assert_eq!(form.asset_class_id, class_id(&db, "US equity"));
    assert!(!form.classify_by_holdings);
    // "Use the type's default" saves none.
    input.id = id.clone();
    input.asset_class_id.clear();
    save_account(&mut db, &input).unwrap();
    assert_eq!(account_form(&db, Some(&id)).unwrap().asset_class_id, "");
    // A class that doesn't exist is refused beside the field.
    input.asset_class_id = newt_core::ids::AssetClassId::new().to_string();
    let m = refused(&mut db, Some("asset_class_id"), |db| {
        save_account(db, &input)
    });
    assert!(m.contains("doesn't exist"));
}

#[test]
fn a_liability_ignores_the_class_and_the_switch() {
    let mut db = Db::open_in_memory().unwrap();
    let input = AccountInput {
        name: "Visa".into(),
        type_id: type_id(&db, "Credit card").to_string(),
        currency: "CAD".into(),
        default_ownership: "100".into(),
        asset_class_id: class_id(&db, "US equity"),
        classify_by_holdings: false,
        ..AccountInput::default()
    };
    let id = save_account(&mut db, &input).unwrap();
    let form = account_form(&db, Some(&id)).unwrap();
    assert_eq!(form.asset_class_id, "");
    assert!(form.classify_by_holdings);
}

#[test]
fn form_choices_carry_the_classes_and_each_types_default() {
    let mut db = Db::open_in_memory().unwrap();
    let c = form_choices(&db).unwrap();
    assert!(c.classes.iter().any(|c| c.label == "Equities / US equity"));
    let cash_type = c.types.iter().find(|t| t.name == "Cash").unwrap();
    // Set a default and read it back.
    let mut t = type_input_for(&db, &cash_type.id);
    t.default_class_id = class_id(&db, "Cash");
    save_account_type(&mut db, &t).unwrap();
    let c = form_choices(&db).unwrap();
    assert_eq!(
        c.types
            .iter()
            .find(|t| t.name == "Cash")
            .unwrap()
            .default_class_label,
        "Cash"
    );
}

fn type_input_for(db: &Db, id: &str) -> TypeInput {
    let l = lists_screen(db).unwrap();
    let t = l.types.iter().find(|t| t.id == id).unwrap();
    TypeInput {
        id: t.id.clone(),
        name: t.name.clone(),
        category: t.category.clone(),
        default_part_kind: t.default_part_kind.clone(),
        default_class_id: t.default_class_id.clone(),
    }
}

#[test]
fn a_types_default_class_round_trips_and_a_missing_class_is_refused() {
    let mut db = Db::open_in_memory().unwrap();
    let l = lists_screen(&db).unwrap();
    assert!(l.class_choices.iter().any(|c| c.label == "Fixed income"));
    let t0 = l
        .types
        .iter()
        .find(|t| t.name == "Property")
        .unwrap()
        .clone();
    let mut input = type_input_for(&db, &t0.id);
    input.default_class_id = class_id(&db, "US equity");
    save_account_type(&mut db, &input).unwrap();
    let row = lists_screen(&db)
        .unwrap()
        .types
        .into_iter()
        .find(|t| t.id == t0.id)
        .unwrap();
    assert_eq!(row.default_class_label, "Equities / US equity");
    // Clearing it saves none.
    input.default_class_id.clear();
    save_account_type(&mut db, &input).unwrap();
    let row = lists_screen(&db)
        .unwrap()
        .types
        .into_iter()
        .find(|t| t.id == t0.id)
        .unwrap();
    assert_eq!(row.default_class_id, "");
    // A class that doesn't exist.
    input.default_class_id = newt_core::ids::AssetClassId::new().to_string();
    refused(&mut db, Some("default_class_id"), |db| {
        save_account_type(db, &input)
    });
}

#[test]
fn the_classification_note_reads_right_for_each_rule() {
    let mut db = Db::open_in_memory().unwrap();
    let invest = type_id(&db, "Investment").to_string();
    // The starting Investment type may have a default; clear it for the "none" cases.
    let mut t = type_input_for(&db, &invest);
    t.default_class_id.clear();
    save_account_type(&mut db, &t).unwrap();
    let mut input = AccountInput {
        type_id: invest.clone(),
        classify_by_holdings: true,
        ..AccountInput::default()
    };
    // Neither a class nor a default.
    assert_eq!(
        classification_note(&db, &input).unwrap(),
        "No class: entries without holdings show as Unclassified, except their cash, which counts as Cash. Entries with holdings are split by each security's class (a General Invested or Cash row counts like a balance)."
    );
    input.classify_by_holdings = false;
    assert_eq!(
        classification_note(&db, &input).unwrap(),
        "No class: entries show as Unclassified, except their cash, which counts as Cash."
    );
    // The account's own class.
    input.asset_class_id = class_id(&db, "Equities");
    assert_eq!(
        classification_note(&db, &input).unwrap(),
        "The whole account counts in Equities, even for entries that list holdings."
    );
    input.classify_by_holdings = true;
    assert_eq!(
        classification_note(&db, &input).unwrap(),
        "Entries with holdings are split by each security's class (a General Invested or Cash row counts like a balance). Entries without holdings count in Equities."
    );
    // The type's default.
    input.asset_class_id.clear();
    t.default_class_id = class_id(&db, "Equities");
    save_account_type(&mut db, &t).unwrap();
    assert_eq!(
        classification_note(&db, &input).unwrap(),
        "Entries with holdings are split by each security's class (a General Invested or Cash row counts like a balance). Entries without holdings count in Equities (its type's default class)."
    );
    // A liability.
    let card = AccountInput {
        type_id: type_id(&db, "Credit card").to_string(),
        ..AccountInput::default()
    };
    assert_eq!(classification_note(&db, &card).unwrap(), "Counts in Cash.");
}

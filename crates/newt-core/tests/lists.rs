//! Spec 013: editing the account type and tax treatment lists.
//! All data is made up.

use newt_core::Db;
use newt_core::Queries;
use newt_core::ids::AccountTypeId;
use newt_core::model::*;
use newt_core::screens::*;

struct App {
    db: Db,
}

impl App {
    fn new() -> App {
        App {
            db: Db::open_in_memory().unwrap(),
        }
    }

    fn screen(&self) -> ListsScreen {
        lists_screen(&self.db).unwrap()
    }

    fn type_names(&self) -> Vec<String> {
        self.screen().types.into_iter().map(|t| t.name).collect()
    }

    fn treatment_names(&self) -> Vec<String> {
        self.screen()
            .tax_treatments
            .into_iter()
            .map(|t| t.name)
            .collect()
    }

    fn type_id(&self, name: &str) -> String {
        self.screen()
            .types
            .into_iter()
            .find(|t| t.name == name)
            .unwrap()
            .id
    }

    fn treatment_id(&self, name: &str) -> String {
        self.screen()
            .tax_treatments
            .into_iter()
            .find(|t| t.name == name)
            .unwrap()
            .id
    }

    fn changes(&self) -> Vec<Change> {
        self.db.changes().unwrap()
    }

    fn account(&mut self, name: &str, type_name: &str, treatment: Option<&str>) -> String {
        let input = AccountInput {
            name: name.into(),
            type_id: self.type_id(type_name),
            tax_treatment_id: treatment.map(|t| self.treatment_id(t)).unwrap_or_default(),
            currency: "CAD".into(),
            default_ownership: "100".into(),
            ..AccountInput::default()
        };
        save_account(&mut self.db, &input).unwrap()
    }

    fn add_type(&mut self, name: &str) -> String {
        save_account_type(&mut self.db, &type_input("", name)).unwrap()
    }

    fn add_treatment(&mut self, name: &str) -> String {
        save_tax_treatment(&mut self.db, &treatment_input("", name)).unwrap()
    }
}

fn type_input(id: &str, name: &str) -> TypeInput {
    TypeInput {
        id: id.into(),
        name: name.into(),
        category: "asset".into(),
        default_part_kind: "other".into(),
        default_class_id: String::new(),
    }
}

fn treatment_input(id: &str, name: &str) -> TaxTreatmentInput {
    TaxTreatmentInput {
        id: id.into(),
        name: name.into(),
        tax_class: "taxable".into(),
    }
}

fn field_of<T: std::fmt::Debug>(r: Result<T, ScreenError>) -> (Option<String>, String) {
    let e = r.unwrap_err();
    (e.field, e.message)
}

#[test]
fn a_new_database_shows_the_starting_lists_in_order() {
    let app = App::new();
    let s = app.screen();
    assert_eq!(s.types.len(), 9);
    assert_eq!(s.tax_treatments.len(), 5);
    assert!(s.types[0].first && !s.types[0].last);
    assert!(s.types[8].last && !s.types[8].first);
    assert!(s.tax_treatments[0].first && s.tax_treatments[4].last);
    assert!(s.types.iter().all(|t| t.account_count == 0));
    assert!(s.tax_treatments.iter().all(|t| t.account_count == 0));
    assert_eq!(s.categories[0].label, "Asset");
    assert_eq!(s.tax_classes[0].value, "tax_free");
    assert_eq!(s.tax_classes[0].label, "Tax free");
    assert_eq!(s.part_kinds.len(), 3);
}

#[test]
fn counts_include_closed_accounts_and_exclude_deleted_ones() {
    let mut app = App::new();
    app.account("Open one", "Cash", Some("TFSA"));
    let closed = app.account("Closed one", "Cash", Some("TFSA"));
    let gone = app.account("Gone one", "Cash", Some("TFSA"));
    close_account(&mut app.db, &closed, "2026-01-01").unwrap();
    delete_account(&mut app.db, &gone).unwrap();
    let s = app.screen();
    assert_eq!(
        s.types
            .iter()
            .find(|t| t.name == "Cash")
            .unwrap()
            .account_count,
        2
    );
    assert_eq!(
        s.tax_treatments
            .iter()
            .find(|t| t.name == "TFSA")
            .unwrap()
            .account_count,
        2
    );
}

#[test]
fn adding_a_type_puts_it_last_and_logs_one_insert() {
    let mut app = App::new();
    let before = app.changes().len();
    let id = app.add_type("Collectibles");
    assert_eq!(app.type_names().last().unwrap(), "Collectibles");
    let changes = app.changes();
    assert_eq!(changes.len(), before + 1);
    let last = changes.last().unwrap();
    assert_eq!(last.table_name, "account_types");
    assert_eq!(last.row_id, id);
    assert_eq!(last.op, ChangeOp::Insert);
}

#[test]
fn bad_input_is_refused_beside_the_right_field_and_saves_nothing() {
    let mut app = App::new();
    let before = app.changes().len();
    let mut bad_category = type_input("", "X");
    bad_category.category = "nope".into();
    let mut bad_kind = type_input("", "X");
    bad_kind.default_part_kind = "nope".into();
    let mut bad_class = treatment_input("", "X");
    bad_class.tax_class = "nope".into();
    assert_eq!(
        field_of(save_account_type(&mut app.db, &type_input("", "cash")))
            .0
            .as_deref(),
        Some("name")
    );
    assert_eq!(
        field_of(save_account_type(&mut app.db, &type_input("", "  ")))
            .0
            .as_deref(),
        Some("name")
    );
    assert_eq!(
        field_of(save_account_type(&mut app.db, &bad_category))
            .0
            .as_deref(),
        Some("category")
    );
    assert_eq!(
        field_of(save_account_type(&mut app.db, &bad_kind))
            .0
            .as_deref(),
        Some("default_part_kind")
    );
    assert_eq!(
        field_of(save_tax_treatment(&mut app.db, &bad_class))
            .0
            .as_deref(),
        Some("tax_class")
    );
    assert_eq!(
        field_of(save_tax_treatment(
            &mut app.db,
            &treatment_input("", "tfsa")
        ))
        .0
        .as_deref(),
        Some("name")
    );
    assert_eq!(app.changes().len(), before);
}

#[test]
fn renaming_a_type_shows_everywhere() {
    let mut app = App::new();
    app.account("Chequing", "Cash", None);
    let id = app.type_id("Cash");
    save_account_type(&mut app.db, &type_input(&id, "Everyday cash")).unwrap();
    let choices = form_choices(&app.db).unwrap();
    assert!(choices.types.iter().any(|t| t.name == "Everyday cash"));
    assert!(!choices.types.iter().any(|t| t.name == "Cash"));
    let o = accounts_overview(
        &app.db,
        "2026-12-20".parse().unwrap(),
        "CAD",
        Grouping::TypeInstitution,
        true,
    )
    .unwrap();
    let text = format!("{o:?}");
    assert!(text.contains("Everyday cash"));
}

#[test]
fn category_changes_only_while_no_account_uses_the_type() {
    let mut app = App::new();
    let unused = app.add_type("Spare");
    let mut input = type_input(&unused, "Spare");
    input.category = "liability".into();
    save_account_type(&mut app.db, &input).unwrap();

    let used = app.type_id("Cash");
    let account = app.account("Chequing", "Cash", None);
    let mut input = type_input(&used, "Cash");
    input.category = "liability".into();
    let before = app.changes().len();
    let (field, message) = field_of(save_account_type(&mut app.db, &input));
    assert_eq!(field.as_deref(), Some("category"));
    assert!(message.starts_with("1 account uses this type"), "{message}");
    assert_eq!(app.changes().len(), before);

    // Closed accounts count too.
    close_account(&mut app.db, &account, "2026-01-01").unwrap();
    assert!(save_account_type(&mut app.db, &input).is_err());
}

#[test]
fn default_part_and_tax_class_change_while_in_use() {
    let mut app = App::new();
    app.account("Chequing", "Cash", Some("TFSA"));
    let t = app.type_id("Cash");
    let mut input = type_input(&t, "Cash");
    input.default_part_kind = "cash".into();
    save_account_type(&mut app.db, &input).unwrap();
    let row = app.screen().types.into_iter().find(|r| r.id == t).unwrap();
    assert_eq!(row.default_part_kind, "cash");

    let x = app.treatment_id("TFSA");
    let mut input = treatment_input(&x, "TFSA");
    input.tax_class = "tax_free".into();
    save_tax_treatment(&mut app.db, &input).unwrap();
    let row = app
        .screen()
        .tax_treatments
        .into_iter()
        .find(|r| r.id == x)
        .unwrap();
    assert_eq!(row.tax_class, "tax_free");
}

#[test]
fn deleting_unused_items_works_and_used_ones_are_refused() {
    let mut app = App::new();
    let t = app.add_type("Spare");
    let x = app.add_treatment("Spare plan");
    delete_account_type(&mut app.db, &t).unwrap();
    delete_tax_treatment(&mut app.db, &x).unwrap();
    assert!(!app.type_names().contains(&"Spare".to_string()));
    assert!(!app.treatment_names().contains(&"Spare plan".to_string()));
    assert!(delete_account_type(&mut app.db, &t).is_err());

    app.account("Chequing", "Cash", Some("TFSA"));
    app.account("Savings", "Cash", Some("TFSA"));
    let before = app.changes().len();
    let (field, message) = {
        let id = app.type_id("Cash");
        field_of(delete_account_type(&mut app.db, &id))
    };
    assert_eq!(field, None);
    assert!(message.starts_with("2 accounts use this type"), "{message}");
    let (_, message) = {
        let id = app.treatment_id("TFSA");
        field_of(delete_tax_treatment(&mut app.db, &id))
    };
    assert!(message.contains("tax treatment"), "{message}");
    assert_eq!(app.changes().len(), before);
}

#[test]
fn the_last_type_stays_but_treatments_can_be_emptied() {
    let mut app = App::new();
    for id in app.screen().types.iter().skip(1).map(|t| t.id.clone()) {
        delete_account_type(&mut app.db, &id).unwrap();
    }
    let last = app.screen().types[0].id.clone();
    let (_, message) = field_of(delete_account_type(&mut app.db, &last));
    assert!(message.contains("at least one account type"));
    for id in app.screen().tax_treatments.iter().map(|t| t.id.clone()) {
        delete_tax_treatment(&mut app.db, &id).unwrap();
    }
    assert!(app.screen().tax_treatments.is_empty());
}

#[test]
fn moving_swaps_neighbours_and_keeps_orders_one_to_n() {
    let mut app = App::new();
    let names = app.type_names();
    let first = app.type_id(&names[0]);
    move_account_type(&mut app.db, &first, "down").unwrap();
    let moved = app.type_names();
    assert_eq!(moved[0], names[1]);
    assert_eq!(moved[1], names[0]);
    let orders: Vec<i64> = app
        .db
        .account_types()
        .unwrap()
        .iter()
        .map(|t| t.sort_order)
        .collect();
    assert_eq!(orders, (1..=9).collect::<Vec<i64>>());

    let top = app.type_id(&moved[0]);
    assert_eq!(
        field_of(move_account_type(&mut app.db, &top, "up")).1,
        "This is already first."
    );
    let bottom = app.type_id(&moved[8]);
    assert_eq!(
        field_of(move_account_type(&mut app.db, &bottom, "down")).1,
        "This is already last."
    );
    assert!(move_account_type(&mut app.db, &top, "sideways").is_err());
}

#[test]
fn moving_renumbers_ties_and_writes_only_changed_rows() {
    let mut app = App::new();
    let types = app.db.account_types().unwrap();
    // Make the first two tie, leaving the rest as they were.
    let second = AccountType {
        sort_order: types[0].sort_order,
        ..types[1].clone()
    };
    app.db.write(|w| w.update_account_type(&second)).unwrap();
    let before = app.changes().len();
    let last = app.type_id(&types[8].name);
    move_account_type(&mut app.db, &last, "up").unwrap();
    let after = app.db.account_types().unwrap();
    let orders: Vec<i64> = after.iter().map(|t| t.sort_order).collect();
    assert_eq!(orders, (1..=9).collect::<Vec<i64>>());
    // Only rows whose order differs from before are written: the tied second
    // row (1 -> 2, as the sort puts it second) and the swapped last two.
    let old: std::collections::HashMap<_, _> = [(second.id, second.sort_order)]
        .into_iter()
        .chain(types.iter().skip(2).map(|t| (t.id, t.sort_order)))
        .chain([(types[0].id, types[0].sort_order)])
        .collect();
    let expected: Vec<_> = after
        .iter()
        .filter(|t| old.get(&t.id) != Some(&t.sort_order))
        .map(|t| t.id.to_string())
        .collect();
    let written: Vec<_> = app.changes()[before..]
        .iter()
        .map(|c| c.row_id.clone())
        .collect();
    assert_eq!(written.len(), expected.len(), "{written:?} vs {expected:?}");
    for id in &written {
        assert!(expected.contains(id));
    }
}

#[test]
fn tax_treatments_add_rename_refuse_and_move() {
    let mut app = App::new();
    let id = app.add_treatment("Test plan");
    assert_eq!(app.treatment_names().last().unwrap(), "Test plan");
    save_tax_treatment(&mut app.db, &treatment_input(&id, "Example plan")).unwrap();
    assert_eq!(app.treatment_names().last().unwrap(), "Example plan");
    move_tax_treatment(&mut app.db, &id, "up").unwrap();
    let names = app.treatment_names();
    assert_eq!(names[names.len() - 2], "Example plan");
    let first = app.screen().tax_treatments[0].id.clone();
    assert_eq!(
        field_of(move_tax_treatment(&mut app.db, &first, "up")).1,
        "This is already first."
    );
    app.account("Chequing", "Cash", Some("Example plan"));
    assert!(delete_tax_treatment(&mut app.db, &id).is_err());
    assert!(move_tax_treatment(&mut app.db, "not-an-id", "up").is_err());
}

#[test]
fn a_type_keeps_its_colour_through_rename_move_and_delete() {
    let mut db = Db::open_in_memory().unwrap();
    let colours = |db: &Db| {
        type_colours(db)
            .unwrap()
            .into_iter()
            .map(|c| (c.name, c.colour))
            .collect::<std::collections::HashMap<_, _>>()
    };
    let start = colours(&db);
    assert_eq!(start["Cash"], 0);
    assert_eq!(start["Credit card"], 8);

    let vehicle = db
        .account_types()
        .unwrap()
        .into_iter()
        .find(|t| t.name == "Vehicle")
        .unwrap();
    db.write(|w| w.delete_account_type(vehicle.id)).unwrap();
    for name in ["Crypto", "Collectibles", "Art", "Boat"] {
        db.write(|w| {
            w.create_account_type(&AccountType {
                id: AccountTypeId::new(),
                name: name.to_string(),
                sort_order: 0,
                ..vehicle.clone()
            })
        })
        .unwrap();
    }
    let mut cash = db
        .account_types()
        .unwrap()
        .into_iter()
        .find(|t| t.name == "Cash")
        .unwrap();
    cash.name = "Bank".to_string();
    cash.sort_order = 50;
    db.write(|w| w.update_account_type(&cash)).unwrap();

    let now = colours(&db);
    assert_eq!(now["Bank"], 0);
    assert_eq!(now["Credit card"], 8);
    assert!(!now.contains_key("Vehicle"));
    assert_eq!(
        (now["Crypto"], now["Collectibles"], now["Art"]),
        (9, 10, 11)
    );
    // Past twelve the colours start again.
    assert_eq!(now["Boat"], 0);
}

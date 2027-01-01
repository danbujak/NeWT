//! Spec 007: what the accounts screens read and what their forms save.
//! All data is made up.

use chrono::NaiveDate;
use newt_core::model::*;
use newt_core::screens::*;
use newt_core::{Currency, Db, Money, Queries};
use rust_decimal::dec;

fn d(text: &str) -> NaiveDate {
    text.parse().unwrap()
}

const TODAY: &str = "2026-12-20";

/// A field name and a change to a good form that should break that field.
type Case<T> = (&'static str, Box<dyn Fn(&mut T)>);

/// Types `text` as the account's cost basis on its form.
fn set_cost_basis(db: &mut Db, account: &str, text: &str) {
    let mut form = account_form(db, Some(account)).unwrap();
    form.cost_basis = Some(text.into());
    save_account(db, &form).unwrap();
}

struct App {
    db: Db,
}

impl App {
    fn new() -> App {
        App {
            db: Db::open_in_memory().unwrap(),
        }
    }

    fn choices(&self) -> FormChoices {
        form_choices(&self.db).unwrap()
    }

    fn type_id(&self, name: &str) -> String {
        self.choices()
            .types
            .into_iter()
            .find(|t| t.name == name)
            .unwrap()
            .id
    }

    fn treatment_id(&self, name: &str) -> String {
        self.choices()
            .tax_treatments
            .into_iter()
            .find(|t| t.name == name)
            .unwrap()
            .id
    }

    fn input(
        &self,
        name: &str,
        type_name: &str,
        institution: &str,
        currency: &str,
    ) -> AccountInput {
        AccountInput {
            name: name.into(),
            institution: institution.into(),
            type_id: self.type_id(type_name),
            currency: currency.into(),
            default_ownership: "100".into(),
            ..AccountInput::default()
        }
    }

    fn account(
        &mut self,
        name: &str,
        type_name: &str,
        institution: &str,
        currency: &str,
    ) -> String {
        let input = self.input(name, type_name, institution, currency);
        save_account(&mut self.db, &input).unwrap()
    }

    fn entry(&mut self, account: &str, date: &str, parts: &[(&str, &str, &str)]) -> String {
        let input = EntryInput {
            id: String::new(),
            account_id: account.into(),
            date: date.into(),
            ownership: "100".into(),
            notes: String::new(),
            balances: parts
                .iter()
                .map(|(kind, currency, amount)| BalanceInput {
                    kind: (*kind).into(),
                    currency: (*currency).into(),
                    amount: (*amount).into(),
                })
                .collect(),
            ..EntryInput::default()
        };
        save_entry(&mut self.db, &input).unwrap()
    }

    fn rate(&mut self, date: &str, rate: rust_decimal::Decimal) {
        let r = FxRate::new(
            d(date),
            Currency::USD,
            Currency::CAD,
            rate,
            FxSource::Manual,
        );
        self.db.write(|w| w.save_fx_rate(&r)).unwrap();
    }

    fn overview(&self, grouping: Grouping, show_closed: bool) -> AccountsOverview {
        accounts_overview(&self.db, d(TODAY), "CAD", grouping, show_closed).unwrap()
    }

    fn change_count(&self) -> usize {
        self.db.changes().unwrap().len()
    }
}

fn text(a: &Option<Amount>) -> Option<&str> {
    a.as_ref().map(|a| a.text.as_str())
}

/// Every account row in the order shown.
fn names(o: &AccountsOverview) -> Vec<String> {
    o.sections
        .iter()
        .flat_map(|s| s.subsections.iter())
        .flat_map(|s| s.accounts.iter())
        .map(|a| a.name.clone())
        .collect()
}

fn row<'a>(o: &'a AccountsOverview, name: &str) -> &'a AccountRow {
    o.sections
        .iter()
        .flat_map(|s| s.subsections.iter())
        .flat_map(|s| s.accounts.iter())
        .find(|a| a.name == name)
        .unwrap()
}

/// A small made-up household: two banks, a broker in USD, a house and its
/// mortgage, and a card with no entries yet.
fn household() -> App {
    let mut app = App::new();
    app.rate("2026-12-01", dec!(1.40));
    let chequing = app.account("Chequing", "Cash", "Example Bank", "CAD");
    let savings = app.account("Savings", "Cash", "Example Bank", "CAD");
    let other = app.account("Wallet", "Cash", "", "CAD");
    let broker = app.account("Brokerage", "Investment", "Example Broker", "USD");
    let house = app.account("12 Main St.", "Property", "", "CAD");
    let mortgage = app.account("Mortgage", "Mortgage", "Example Bank", "CAD");
    app.account("Card", "Credit card", "Example Bank", "CAD");
    app.entry(&chequing, "2026-12-01", &[("cash", "CAD", "1,000.00")]);
    app.entry(&savings, "2026-12-01", &[("cash", "CAD", "4000")]);
    app.entry(&other, "2026-11-01", &[("cash", "CAD", "50")]);
    app.entry(
        &broker,
        "2026-12-01",
        &[("cash", "USD", "100"), ("invested", "USD", "900")],
    );
    app.entry(&house, "2026-12-01", &[("other", "CAD", "500000")]);
    app.entry(&mortgage, "2026-12-01", &[("other", "CAD", "300000")]);
    app
}

#[test]
fn overview_groups_by_type_then_institution_with_subtotals() {
    let app = household();
    let o = app.overview(Grouping::TypeInstitution, false);

    let titles: Vec<_> = o.sections.iter().map(|s| s.title.as_str()).collect();
    assert_eq!(
        titles,
        ["Cash", "Investment", "Property", "Mortgage", "Credit card"]
    );
    let cash = &o.sections[0];
    assert_eq!(cash.type_name.as_deref(), Some("Cash"));
    assert_eq!(text(&cash.total), Some("5,050.00"));
    let subs: Vec<_> = cash
        .subsections
        .iter()
        .map(|s| (s.title.clone().unwrap(), text(&s.total).map(str::to_string)))
        .collect();
    // Institutions A to Z, "No institution" last; a total only with 2+ accounts.
    assert_eq!(
        subs,
        [
            ("Example Bank".to_string(), Some("5,000.00".to_string())),
            ("No institution".to_string(), None)
        ]
    );
    assert_eq!(
        names(&o),
        [
            "Chequing",
            "Savings",
            "Wallet",
            "Brokerage",
            "12 Main St.",
            "Mortgage",
            "Card"
        ]
    );

    // 1000 USD at 1.40 is 1,400 CAD; balance stays in USD.
    let broker = row(&o, "Brokerage");
    assert_eq!(text(&broker.balance), Some("1,000.00"));
    assert_eq!(broker.balance.as_ref().unwrap().currency, "USD");
    assert_eq!(text(&broker.share), Some("1,400.00"));

    // Debts show as negative, in balance and share.
    let mortgage = row(&o, "Mortgage");
    assert_eq!(text(&mortgage.balance), Some("-300,000.00"));
    assert_eq!(text(&mortgage.share), Some("-300,000.00"));
    assert_eq!(mortgage.category, "liability");

    // An account with no entry shows no balance and counts as zero.
    let card = row(&o, "Card");
    assert!(!card.has_entries);
    assert_eq!(card.first_entry_on, None);
    assert_eq!(card.balance, None);
    assert_eq!(card.updated_on, None);
    assert_eq!(text(&o.sections[4].total), Some("0.00"));

    // 5,050 + 1,400 + 500,000 - 300,000
    assert_eq!(text(&o.net_worth), Some("206,450.00"));
    assert_eq!(o.open_count, 7);
    assert!(o.missing_rates.is_empty());
}

#[test]
fn overview_can_group_by_institution_or_group() {
    let mut app = household();
    let by_institution = app.overview(Grouping::InstitutionType, false);
    let titles: Vec<_> = by_institution
        .sections
        .iter()
        .map(|s| s.title.as_str())
        .collect();
    assert_eq!(titles, ["Example Bank", "Example Broker", "No institution"]);
    let bank_types: Vec<_> = by_institution.sections[0]
        .subsections
        .iter()
        .map(|s| s.title.clone().unwrap())
        .collect();
    assert_eq!(bank_types, ["Cash", "Mortgage", "Credit card"]);
    assert_eq!(by_institution.sections[0].type_name, None);

    let group = save_group(
        &mut app.db,
        &GroupInput {
            id: String::new(),
            name: "Home".into(),
            notes: String::new(),
        },
    )
    .unwrap();
    for name in ["12 Main St.", "Mortgage"] {
        let id = row(&by_institution, name).id.clone();
        let mut input = account_form(&app.db, Some(&id)).unwrap();
        input.group_id = group.clone();
        save_account(&mut app.db, &input).unwrap();
    }
    let by_group = app.overview(Grouping::Group, false);
    let titles: Vec<_> = by_group.sections.iter().map(|s| s.title.as_str()).collect();
    assert_eq!(titles, ["Home", "Not grouped"]);
    assert_eq!(text(&by_group.sections[0].total), Some("200,000.00"));
    assert_eq!(by_group.sections[0].subsections.len(), 1);
    assert_eq!(by_group.sections[0].subsections[0].title, None);
}

#[test]
fn the_list_narrows_to_one_type_with_its_total() {
    let mut app = household();
    let narrow = |app: &App, grouping, name| {
        accounts_overview_of_type(&app.db, d(TODAY), "CAD", grouping, true, Some(name), false)
            .unwrap()
    };
    let whole = app.overview(Grouping::TypeInstitution, false);
    assert_eq!(whole.filtered, None);
    assert_eq!(
        whole.type_names,
        ["Cash", "Investment", "Property", "Mortgage", "Credit card"]
    );

    let cash = narrow(&app, Grouping::InstitutionType, "Cash");
    // The brokerage is there too, for its 100 USD of cash (140 CAD).
    assert_eq!(names(&cash), ["Chequing", "Savings", "Brokerage", "Wallet"]);
    let filtered = cash.filtered.unwrap();
    assert_eq!(filtered.open_count, 4);
    assert_eq!(text(&filtered.total), Some("5,190.00"));
    // The count and net worth above the list stay those of every account.
    assert_eq!(cash.open_count, whole.open_count);
    assert_eq!(cash.net_worth, whole.net_worth);
    assert_eq!(cash.type_names, whole.type_names);

    let debt = narrow(&app, Grouping::Group, "Mortgage").filtered.unwrap();
    assert_eq!(text(&debt.total), Some("-300,000.00"));

    let wallet = row(&whole, "Wallet").id.clone();
    close_account(&mut app.db, &wallet, "2026-12-10").unwrap();
    let property = narrow(&app, Grouping::TypeInstitution, "Property");
    assert!(property.closed.is_empty());
    let cash = narrow(&app, Grouping::TypeInstitution, "Cash");
    assert_eq!(cash.closed.len(), 1);
    assert_eq!(cash.filtered.unwrap().open_count, 3);
}

#[test]
fn closed_accounts_are_hidden_unless_asked_for() {
    let mut app = household();
    let id = row(&app.overview(Grouping::TypeInstitution, false), "Wallet")
        .id
        .clone();
    close_account(&mut app.db, &id, "2026-12-10").unwrap();

    let o = app.overview(Grouping::TypeInstitution, false);
    assert!(!names(&o).contains(&"Wallet".to_string()));
    assert_eq!(o.open_count, 6);
    assert_eq!(text(&o.net_worth), Some("206,400.00"));

    assert!(o.closed.is_empty());

    // Asked for, it is listed apart and leaves the grouped accounts as they were.
    let all = app.overview(Grouping::TypeInstitution, true);
    assert_eq!(all.sections, o.sections);
    assert_eq!(all.closed.len(), 1);
    let wallet = &all.closed[0];
    assert_eq!(wallet.name, "Wallet");
    assert_eq!(wallet.closed_on.as_deref(), Some("2026-12-10"));
    assert_eq!(wallet.balance, None);
    assert_eq!(wallet.share, None);
    assert_eq!(text(&all.sections[0].total), Some("5,000.00"));

    reopen_account(&mut app.db, &id).unwrap();
    let o = app.overview(Grouping::TypeInstitution, false);
    assert!(names(&o).contains(&"Wallet".to_string()));
}

#[test]
fn closed_accounts_are_one_list_in_name_order_whatever_the_grouping() {
    let mut app = household();
    let before = app.overview(Grouping::TypeInstitution, false);
    for name in ["Wallet", "Brokerage", "12 Main St."] {
        let id = row(&before, name).id.clone();
        close_account(&mut app.db, &id, "2026-12-10").unwrap();
    }
    for grouping in [
        Grouping::TypeInstitution,
        Grouping::InstitutionType,
        Grouping::Group,
    ] {
        let o = app.overview(grouping, true);
        let closed: Vec<_> = o.closed.iter().map(|a| a.name.as_str()).collect();
        assert_eq!(closed, ["12 Main St.", "Brokerage", "Wallet"]);
        assert_eq!(names(&o).len(), 4);
    }
}

#[test]
fn an_account_with_only_future_entries_says_when_it_starts() {
    let mut app = App::new();
    let bank = app.account("Chequing", "Cash", "Example Bank", "CAD");
    app.entry(&bank, "2027-01-31", &[("cash", "CAD", "10")]);
    let o = app.overview(Grouping::TypeInstitution, false);
    let row = row(&o, "Chequing");
    assert!(!row.has_entries);
    assert_eq!(row.first_entry_on.as_deref(), Some("2027-01-31"));
    assert_eq!(row.balance, None);
}

#[test]
fn a_missing_rate_still_lists_every_account() {
    let mut app = App::new();
    let bank = app.account("Chequing", "Cash", "Example Bank", "CAD");
    let broker = app.account("Brokerage", "Investment", "Example Broker", "USD");
    app.entry(&bank, "2026-12-01", &[("cash", "CAD", "1000")]);
    app.entry(&broker, "2026-12-01", &[("invested", "USD", "900")]);

    let o = app.overview(Grouping::TypeInstitution, false);
    assert_eq!(o.missing_rates, ["USD to CAD"]);
    assert_eq!(o.net_worth, None);
    assert_eq!(names(&o), ["Chequing", "Brokerage"]);
    // Each balance in its own currency needs no rate; shares do.
    assert_eq!(text(&row(&o, "Chequing").balance), Some("1,000.00"));
    assert_eq!(text(&row(&o, "Brokerage").balance), Some("900.00"));
    assert_eq!(row(&o, "Chequing").share, None);
    assert_eq!(o.sections[0].total, None);
}

#[test]
fn account_detail_lists_entries_newest_first() {
    let mut app = App::new();
    app.rate("2026-01-01", dec!(1.25));
    app.rate("2026-06-01", dec!(1.50));
    let broker = app.account("Brokerage", "Investment", "Example Broker", "USD");
    app.entry(&broker, "2026-02-01", &[("invested", "USD", "800")]);
    app.entry(
        &broker,
        "2026-07-01",
        &[("cash", "USD", "100"), ("invested", "CAD", "150")],
    );
    let house = app.account("12 Main St.", "Property", "", "CAD");
    let mut input = EntryInput {
        id: String::new(),
        account_id: house.clone(),
        date: "2026-07-01".into(),
        ownership: "50".into(),
        notes: "Appraised".into(),
        balances: vec![BalanceInput {
            kind: "other".into(),
            currency: "CAD".into(),
            amount: "500000".into(),
        }],
        ..EntryInput::default()
    };
    save_entry(&mut app.db, &input).unwrap();
    set_cost_basis(&mut app.db, &house, "400,000");

    let detail = account_detail(&app.db, &broker, "CAD", d(TODAY)).unwrap();
    assert_eq!(detail.name, "Brokerage");
    assert_eq!(detail.type_name, "Investment");
    assert_eq!(detail.institution.as_deref(), Some("Example Broker"));
    let dates: Vec<_> = detail.entries.iter().map(|e| e.date.as_str()).collect();
    assert_eq!(dates, ["2026-07-01", "2026-02-01"]);
    let latest = &detail.entries[0];
    assert_eq!(latest.balances.len(), 2);
    // 100 USD + 150 CAD / 1.50 = 200 USD in the account's currency.
    assert_eq!(text(&latest.total), Some("200.00"));
    // 100 USD * 1.50 + 150 CAD = 300 CAD.
    assert_eq!(text(&latest.share), Some("300.00"));
    // The older entry uses the older rate.
    assert_eq!(text(&detail.entries[1].share), Some("1,000.00"));

    let home = account_detail(&app.db, &house, "CAD", d(TODAY)).unwrap();
    let e = &home.entries[0];
    assert_eq!(e.ownership_percent, "50");
    assert_eq!(text(&e.total), Some("500,000.00"));
    assert_eq!(text(&e.share), Some("250,000.00"));
    assert_eq!(text(&e.book_value), Some("400,000.00"));
    assert_eq!(text(&e.appreciation), Some("100,000.00"));
    assert_eq!(e.notes.as_deref(), Some("Appraised"));

    // A debt's share is negative.
    let card = app.account("Card", "Credit card", "Example Bank", "CAD");
    input.account_id = card.clone();
    input.ownership = "100".into();
    input.balances[0].amount = "250".into();
    save_entry(&mut app.db, &input).unwrap();
    let card = account_detail(&app.db, &card, "CAD", d(TODAY)).unwrap();
    assert_eq!(text(&card.entries[0].total), Some("250.00"));
    assert_eq!(text(&card.entries[0].share), Some("-250.00"));
}

#[test]
fn editing_an_entry_from_the_form_keeps_its_checkin() {
    let mut app = App::new();
    let bank = app.account("Chequing", "Cash", "Example Bank", "CAD");
    let account = app.db.account(bank.parse().unwrap()).unwrap();
    let checkin = Checkin::new(d("2026-03-31"));
    let mut entry = Entry::new(
        &account,
        d("2026-03-31"),
        vec![EntryPart::new(
            PartKind::Cash,
            Money::new(dec!(10), Currency::CAD),
        )],
    );
    entry.checkin_id = Some(checkin.id);
    app.db
        .write(|w| {
            w.create_checkin(&checkin)?;
            w.save_entry(&entry)
        })
        .unwrap();
    // Editing it from the entry form keeps its check-in.
    let mut form = entry_form(&app.db, &bank, Some(&entry.id.to_string()), d(TODAY))
        .unwrap()
        .input;
    form.balances[0].amount = "20".into();
    save_entry(&mut app.db, &form).unwrap();
    let saved = app.db.entry(entry.id).unwrap();
    assert_eq!(saved.checkin_id, Some(checkin.id));
    assert_eq!(saved.parts[0].id, entry.parts[0].id);
    assert_eq!(saved.parts[0].value.amount, dec!(20));
}

#[test]
fn account_form_creates_and_edits_accounts() {
    let mut app = App::new();
    let blank = account_form(&app.db, None).unwrap();
    assert_eq!(blank.id, "");
    assert_eq!(blank.type_id, app.type_id("Cash"));
    assert_eq!(blank.currency, "CAD");
    assert_eq!(blank.default_ownership, "100");

    let mut input = app.input("Example TFSA", "Investment", " Example Broker ", "usd");
    input.tax_treatment_id = app.treatment_id("TFSA");
    input.default_ownership = "50".into();
    input.number_hint = "1234".into();
    input.opened_on = "2020-01-15".into();
    input.notes = "Made-up account".into();
    let before = app.change_count();
    let id = save_account(&mut app.db, &input).unwrap();
    assert_eq!(app.change_count(), before + 1, "one logged insert");

    let saved = app.db.account(id.parse().unwrap()).unwrap();
    assert_eq!(saved.institution.as_deref(), Some("Example Broker"));
    assert_eq!(saved.currency, Currency::USD);
    assert_eq!(saved.default_ownership.value(), dec!(0.5));
    assert_eq!(saved.opened_on, Some(d("2020-01-15")));

    let mut form = account_form(&app.db, Some(&id)).unwrap();
    assert_eq!(form.default_ownership, "50");
    assert_eq!(form.institution, "Example Broker");
    form.name = "Example TFSA (renamed)".into();
    assert_eq!(save_account(&mut app.db, &form).unwrap(), id);
    assert_eq!(
        app.db.account(id.parse().unwrap()).unwrap().name,
        "Example TFSA (renamed)"
    );

    let detail = account_detail(&app.db, &id, "CAD", d(TODAY)).unwrap();
    assert_eq!(detail.tax_treatment.as_deref(), Some("TFSA"));
    assert_eq!(detail.number_hint.as_deref(), Some("1234"));
    assert_eq!(detail.default_ownership_percent, "50");
}

#[test]
fn account_form_errors_name_their_field_and_save_nothing() {
    let mut app = App::new();
    let cases: Vec<Case<AccountInput>> = vec![
        ("name", Box::new(|i| i.name = "  ".into())),
        ("currency", Box::new(|i| i.currency = "dollars".into())),
        (
            "default_ownership",
            Box::new(|i| i.default_ownership = "0".into()),
        ),
        (
            "default_ownership",
            Box::new(|i| i.default_ownership = "150".into()),
        ),
        ("number_hint", Box::new(|i| i.number_hint = "123456".into())),
        ("credit_limit", Box::new(|i| i.credit_limit = "5000".into())),
        ("opened_on", Box::new(|i| i.opened_on = "yesterday".into())),
        ("type_id", Box::new(|i| i.type_id = String::new())),
    ];
    let before = app.change_count();
    for (field, spoil) in cases {
        let mut input = app.input("Chequing", "Cash", "Example Bank", "CAD");
        spoil(&mut input);
        let err = save_account(&mut app.db, &input).unwrap_err();
        assert_eq!(err.field.as_deref(), Some(field), "{err:?}");
    }
    assert_eq!(app.change_count(), before);
    assert!(app.db.accounts().unwrap().is_empty());

    // A liability can have a credit limit, but not a negative one.
    let mut card = app.input("Card", "Credit card", "Example Bank", "CAD");
    card.credit_limit = "-1".into();
    assert_eq!(
        save_account(&mut app.db, &card)
            .unwrap_err()
            .field
            .as_deref(),
        Some("credit_limit")
    );
    card.credit_limit = "10,000".into();
    let id = save_account(&mut app.db, &card).unwrap();
    let detail = account_detail(&app.db, &id, "CAD", d(TODAY)).unwrap();
    assert_eq!(text(&detail.credit_limit), Some("10,000.00"));
}

#[test]
fn closing_before_a_later_entry_is_refused() {
    let mut app = App::new();
    let bank = app.account("Chequing", "Cash", "Example Bank", "CAD");
    app.entry(&bank, "2026-06-30", &[("cash", "CAD", "10")]);
    let err = close_account(&mut app.db, &bank, "2026-06-30").unwrap_err();
    assert_eq!(err.field.as_deref(), Some("closed_on"));
    assert_eq!(
        app.db.account(bank.parse().unwrap()).unwrap().closed_on,
        None
    );
    close_account(&mut app.db, &bank, "2026-07-01").unwrap();
    let detail = account_detail(&app.db, &bank, "CAD", d(TODAY)).unwrap();
    assert_eq!(detail.closed_on.as_deref(), Some("2026-07-01"));

    // No entry on or after the closing date.
    let err = save_entry(
        &mut app.db,
        &EntryInput {
            account_id: bank.clone(),
            date: "2026-08-01".into(),
            ownership: "100".into(),
            balances: vec![BalanceInput {
                kind: "cash".into(),
                currency: "CAD".into(),
                amount: "5".into(),
            }],
            ..EntryInput::default()
        },
    )
    .unwrap_err();
    assert_eq!(err.field.as_deref(), Some("date"));
}

#[test]
fn deleting_an_account_removes_its_entries() {
    let mut app = App::new();
    let bank = app.account("Mistake", "Cash", "", "CAD");
    app.entry(&bank, "2026-06-30", &[("cash", "CAD", "10")]);
    delete_account(&mut app.db, &bank).unwrap();
    assert!(app.db.accounts().unwrap().is_empty());
    assert!(app.db.entries().unwrap().is_empty());
    assert!(account_detail(&app.db, &bank, "CAD", d(TODAY)).is_err());
}

#[test]
fn a_new_entry_form_copies_parts_but_not_amounts() {
    let mut app = App::new();
    let broker = app.account("Brokerage", "Investment", "Example Broker", "USD");
    let empty = entry_form(&app.db, &broker, None, d(TODAY)).unwrap();
    assert_eq!(empty.input.date, TODAY);
    assert_eq!(empty.input.ownership, "100");
    assert_eq!(
        empty.input.holdings,
        [HoldingInput {
            security_id: "general:invested:USD".into(),
            value: String::new(),
            quantity: String::new(),
            cost: String::new()
        }]
    );

    app.entry(
        &broker,
        "2026-06-30",
        &[("cash", "CAD", "5"), ("invested", "USD", "10")],
    );
    let next = entry_form(&app.db, &broker, None, d(TODAY)).unwrap();
    let rows: Vec<_> = next
        .input
        .holdings
        .iter()
        .map(|h| (h.security_id.as_str(), h.value.as_str()))
        .collect();
    assert_eq!(
        rows,
        [("general:cash:CAD", ""), ("general:invested:USD", "")]
    );

    let card = app.account("Card", "Credit card", "", "CAD");
    // A debt has no cost basis.
    app.entry(&card, "2026-06-30", &[("cash", "CAD", "5")]);
    assert_eq!(account_form(&app.db, Some(&card)).unwrap().cost_basis, None);
}

#[test]
fn entry_form_errors_name_their_field_and_save_nothing() {
    let mut app = App::new();
    let bank = app.account("Chequing", "Cash", "Example Bank", "CAD");
    app.entry(&bank, "2026-06-30", &[("cash", "CAD", "10")]);
    let good = EntryInput {
        id: String::new(),
        account_id: bank.clone(),
        date: "2026-07-31".into(),
        ownership: "100".into(),
        notes: String::new(),
        balances: vec![
            BalanceInput {
                kind: "cash".into(),
                currency: "CAD".into(),
                amount: "10".into(),
            },
            BalanceInput {
                kind: "invested".into(),
                currency: "CAD".into(),
                amount: "20".into(),
            },
        ],
        ..EntryInput::default()
    };
    let cases: Vec<Case<EntryInput>> = vec![
        ("date", Box::new(|i| i.date = String::new())),
        // A new entry on a date that already has one isn't merged into it.
        ("date", Box::new(|i| i.date = "2026-06-30".into())),
        ("ownership", Box::new(|i| i.ownership = "0".into())),
        (
            "balances.1.amount",
            Box::new(|i| i.balances[1].amount = String::new()),
        ),
        (
            "balances.1.amount",
            Box::new(|i| i.balances[1].amount = "ten".into()),
        ),
        (
            "balances.0.kind",
            Box::new(|i| i.balances[0].kind = "stock".into()),
        ),
        (
            "balances.0.currency",
            Box::new(|i| i.balances[0].currency = "XX".into()),
        ),
        ("balances", Box::new(|i| i.balances.clear())),
        ("balances", Box::new(|i| i.balances[1].kind = "cash".into())),
    ];
    let before = app.change_count();
    for (field, spoil) in cases {
        let mut input = good.clone();
        spoil(&mut input);
        let err = save_entry(&mut app.db, &input).unwrap_err();
        assert_eq!(err.field.as_deref(), Some(field), "{err:?}");
    }
    assert_eq!(app.change_count(), before);
    assert_eq!(app.db.entries().unwrap().len(), 1);

    save_entry(&mut app.db, &good).unwrap();
    assert_eq!(app.db.entries().unwrap().len(), 2);
}

#[test]
fn editing_an_entry_can_move_it_but_not_onto_another() {
    let mut app = App::new();
    let bank = app.account("Chequing", "Cash", "Example Bank", "CAD");
    let first = app.entry(&bank, "2026-06-30", &[("cash", "CAD", "10")]);
    app.entry(&bank, "2026-07-31", &[("cash", "CAD", "20")]);

    let mut form = entry_form(&app.db, &bank, Some(&first), d(TODAY))
        .unwrap()
        .input;
    assert_eq!(form.date, "2026-06-30");
    assert_eq!(form.balances[0].amount, "10");
    form.date = "2026-07-31".into();
    let err = save_entry(&mut app.db, &form).unwrap_err();
    assert_eq!(err.field.as_deref(), Some("date"));

    form.date = "2026-06-15".into();
    form.notes = " moved ".into();
    assert_eq!(save_entry(&mut app.db, &form).unwrap(), first);
    let moved = app.db.entry(first.parse().unwrap()).unwrap();
    assert_eq!(moved.date, d("2026-06-15"));
    assert_eq!(moved.notes.as_deref(), Some("moved"));

    let before = app.change_count();
    delete_entry(&mut app.db, &first).unwrap();
    assert!(app.change_count() > before, "the delete is logged");
    assert_eq!(app.db.entries().unwrap().len(), 1);
}

#[test]
fn groups_are_added_renamed_and_deleted_when_empty() {
    let mut app = App::new();
    let home = save_group(
        &mut app.db,
        &GroupInput {
            id: String::new(),
            name: "Home".into(),
            notes: "House and mortgage".into(),
        },
    )
    .unwrap();
    let err = save_group(
        &mut app.db,
        &GroupInput {
            id: String::new(),
            name: "home".into(),
            notes: String::new(),
        },
    )
    .unwrap_err();
    assert_eq!(err.field.as_deref(), Some("name"));
    let err = save_group(&mut app.db, &GroupInput::default()).unwrap_err();
    assert_eq!(err.field.as_deref(), Some("name"));

    save_group(
        &mut app.db,
        &GroupInput {
            id: home.clone(),
            name: "Main St.".into(),
            notes: String::new(),
        },
    )
    .unwrap();
    let mut input = app.input("12 Main St.", "Property", "", "CAD");
    input.group_id = home.clone();
    let house = save_account(&mut app.db, &input).unwrap();

    let list = groups_list(&app.db).unwrap();
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].name, "Main St.");
    assert_eq!(list[0].notes, None);
    assert_eq!(list[0].account_count, 1);
    assert!(form_choices(&app.db).unwrap().groups[0].name == "Main St.");

    let err = delete_group(&mut app.db, &home).unwrap_err();
    assert!(err.message.contains("1 account is still in this group"));

    let mut form = account_form(&app.db, Some(&house)).unwrap();
    form.group_id = String::new();
    save_account(&mut app.db, &form).unwrap();
    delete_group(&mut app.db, &home).unwrap();
    assert!(groups_list(&app.db).unwrap().is_empty());
}

#[test]
fn bad_ids_and_currencies_are_reported_not_panicked() {
    let mut app = App::new();
    assert!(account_detail(&app.db, "not-an-id", "CAD", d(TODAY)).is_err());
    assert!(account_detail(&app.db, &uuid_like(), "CAD", d(TODAY)).is_err());
    assert_eq!(
        accounts_overview(&app.db, d(TODAY), "XX", Grouping::Group, false)
            .unwrap_err()
            .field
            .as_deref(),
        Some("display_currency")
    );
    assert!(delete_entry(&mut app.db, &uuid_like()).is_err());
}

fn uuid_like() -> String {
    "01900000-0000-7000-8000-000000000000".to_string()
}

// --- spec 008: the Settings screen -------------------------------------------

#[test]
fn the_settings_screen_shows_the_folder_and_the_last_backup_or_error() {
    let dir = tempfile::tempdir().unwrap();
    let mut db = Db::open(&dir.path().join("newt.db")).unwrap();
    let screen = settings_screen(&db).unwrap();
    assert!(screen.folder_is_default);
    assert!(screen.backup_folder.ends_with("backups"));
    assert_eq!((screen.last_backup, screen.last_error), (None, None));

    db.write(|w| {
        w.set_local_setting("backup_last_ok", "2026-12-20T09:30:00")?;
        w.set_local_setting("backup_last_error", "disk full")
    })
    .unwrap();
    let screen = settings_screen(&db).unwrap();
    assert_eq!(screen.last_backup.as_deref(), Some("20 Dec 2026, 9:30"));
    assert_eq!(screen.last_error.as_deref(), Some("disk full"));
}

#[test]
fn a_bad_backup_folder_is_refused_on_the_folder_field() {
    let dir = tempfile::tempdir().unwrap();
    let mut db = Db::open(&dir.path().join("newt.db")).unwrap();
    let missing = dir.path().join("missing");
    let error = set_backup_folder(&mut db, Some(missing.to_str().unwrap())).unwrap_err();
    assert_eq!(error.field.as_deref(), Some("folder"));
    set_backup_folder(&mut db, Some(dir.path().to_str().unwrap())).unwrap();
    assert!(!settings_screen(&db).unwrap().folder_is_default);
    set_backup_folder(&mut db, None).unwrap();
    assert!(settings_screen(&db).unwrap().folder_is_default);
}

#[test]
fn backup_inspect_and_restore_through_the_screen_functions() {
    let dir = tempfile::tempdir().unwrap();
    let mut db = Db::open(&dir.path().join("newt.db")).unwrap();
    let paths = suggested_paths(&db, d(TODAY)).unwrap();
    assert!(paths.backup.ends_with("newt backup 2026-12-20.sqlite"));
    assert_eq!(paths.json, "NeWT export 2026-12-20.json");

    let file = dir.path().join("b.sqlite");
    let written = back_up_now(&db, file.to_str().unwrap()).unwrap();
    assert_eq!(written, file.to_str().unwrap());
    let preview = inspect_backup(&db, &written).unwrap();
    assert_eq!(preview.backup, preview.current);

    let text = dir.path().join("not.sqlite");
    std::fs::write(&text, "hello").unwrap();
    let error = inspect_backup(&db, text.to_str().unwrap()).unwrap_err();
    assert_eq!(error.message, "This file isn't a NeWT backup");

    let now = d(TODAY).and_hms_opt(9, 30, 0).unwrap();
    let safety = restore_backup(&mut db, &written, now).unwrap();
    assert!(safety.ends_with("newt-before-restore-2026-12-20-093000.sqlite"));
    assert!(std::path::Path::new(&safety).exists());
}

#[test]
fn exports_return_what_they_wrote() {
    let dir = tempfile::tempdir().unwrap();
    let db = Db::open(&dir.path().join("newt.db")).unwrap();
    let json = dir.path().join("e.json");
    assert_eq!(
        export_json(&db, json.to_str().unwrap()).unwrap(),
        json.to_str().unwrap()
    );
    let folder = export_csv(&db, dir.path().to_str().unwrap(), d(TODAY)).unwrap();
    assert!(folder.ends_with("NeWT export 2026-12-20"));
}

#[test]
fn the_cost_basis_is_typed_on_the_account_and_kept_by_later_entries() {
    let mut app = App::new();
    let house = app.account("12 Main St.", "Property", "", "CAD");
    // Nothing to keep it on until there is an entry.
    let mut form = account_form(&app.db, Some(&house)).unwrap();
    assert_eq!(form.cost_basis, None);
    app.entry(&house, "2026-01-31", &[("other", "CAD", "500000")]);
    app.entry(&house, "2026-03-31", &[("other", "CAD", "510000")]);
    set_cost_basis(&mut app.db, &house, "400000");

    let books = |db: &Db| -> Vec<Option<String>> {
        account_detail(db, &house, "CAD", d(TODAY))
            .unwrap()
            .entries
            .iter()
            .map(|e| e.book_value.as_ref().map(|b| b.text.clone()))
            .collect()
    };
    let text = |t: &str| Some(t.to_string());
    // Newest first: only the latest entry changed.
    assert_eq!(books(&app.db), [text("400,000.00"), None]);

    // A later entry takes it, and so does one dated between.
    app.entry(&house, "2026-05-31", &[("other", "CAD", "520000")]);
    app.entry(&house, "2026-02-28", &[("other", "CAD", "505000")]);
    assert_eq!(
        books(&app.db),
        [text("400,000.00"), text("400,000.00"), None, None]
    );

    // A change leaves earlier dates as they were.
    set_cost_basis(&mut app.db, &house, "425,000");
    assert_eq!(
        books(&app.db)[..2],
        [text("425,000.00"), text("400,000.00")]
    );

    // Saving the form unchanged writes no entry.
    form = account_form(&app.db, Some(&house)).unwrap();
    assert_eq!(form.cost_basis.as_deref(), Some("425000"));
    let before = app.change_count();
    save_account(&mut app.db, &form).unwrap();
    assert_eq!(app.change_count(), before);

    form.cost_basis = Some("lots".into());
    let err = save_account(&mut app.db, &form).unwrap_err();
    assert_eq!(err.field.as_deref(), Some("cost_basis"));

    set_cost_basis(&mut app.db, &house, "");
    assert_eq!(books(&app.db)[..2], [None, text("400,000.00")]);
}

#[test]
fn a_sorted_list_is_flat_with_empty_values_last_either_way() {
    let app = household();
    let sorted = |column, descending| {
        let o = accounts_overview_sorted(
            &app.db,
            d(TODAY),
            "CAD",
            Grouping::TypeInstitution,
            false,
            None,
            false,
            Some(AccountSort { column, descending }),
        )
        .unwrap();
        assert!(o.sections.is_empty());
        o.sorted.into_iter().map(|a| a.name).collect::<Vec<_>>()
    };

    // The broker's 1,000 USD counts as 1,400, above the chequing account's
    // 1,000; the card has no balance and stays last.
    assert_eq!(
        sorted(SortColumn::Balance, true),
        [
            "12 Main St.",
            "Savings",
            "Brokerage",
            "Chequing",
            "Wallet",
            "Mortgage",
            "Card"
        ]
    );
    assert_eq!(
        sorted(SortColumn::Balance, false),
        [
            "Mortgage",
            "Wallet",
            "Chequing",
            "Brokerage",
            "Savings",
            "12 Main St.",
            "Card"
        ]
    );
    // No institution goes last; equal ones are in name order.
    assert_eq!(
        sorted(SortColumn::Institution, true),
        [
            "Brokerage",
            "Card",
            "Chequing",
            "Mortgage",
            "Savings",
            "12 Main St.",
            "Wallet"
        ]
    );
}

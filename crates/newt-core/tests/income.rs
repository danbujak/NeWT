//! Yearly income (spec 036): typed years, their rates and the worked-out rows.
//! All figures are made up.

use std::cell::RefCell;
use std::collections::BTreeMap;

use chrono::NaiveDate;
use newt_core::export::write_json;
use newt_core::fx::{FetchError, RateSource, year_average};
use newt_core::income::{Figure, average_rates, income_years, years_needing_average};
use newt_core::income_import::{Against, Sign, plan_income};
use newt_core::income_lines::{categories, lines};
use newt_core::model::*;
use newt_core::screens::{
    IncomeCategoryInput, IncomeEditor, IncomeLineInput, IncomeRatesWanted, IncomeScreen,
    IncomeYearInput, add_starter_categories, delete_income_category, delete_income_figures,
    fetch_income_rates, income_lines_screen, income_rates_wanted, income_screen,
    income_year_editor, move_income_category, save_income_category, save_income_rates,
    save_income_year_lines, save_income_years, set_dashboard_currency,
};
use newt_core::{Currency, Db, Queries};
use rust_decimal::dec;

fn date(text: &str) -> NaiveDate {
    text.parse().expect("test dates are valid")
}

const TODAY: &str = "2031-06-15";

/// Serves the same two made-up rates for whatever year is asked.
#[derive(Default)]
struct Rates {
    asked: RefCell<Vec<(String, NaiveDate, NaiveDate)>>,
    down: bool,
}

impl RateSource for Rates {
    fn observations(
        &self,
        series: &str,
        start: NaiveDate,
        end: NaiveDate,
    ) -> Result<String, FetchError> {
        if self.down {
            return Err(FetchError::Unreachable("no network".into()));
        }
        self.asked
            .borrow_mut()
            .push((series.to_string(), start, end));
        let year = start.format("%Y");
        Ok(format!(
            r#"{{"observations": [
                {{"d": "{year}-01-02", "{series}": {{"v": "1.2000"}}}},
                {{"d": "{end}", "{series}": {{"v": "1.3000"}}}}
            ]}}"#
        ))
    }
}

fn years(years: &[i32]) -> IncomeRatesWanted {
    IncomeRatesWanted {
        years: years.to_vec(),
    }
}

fn input(year: i32, figures: &[(&str, &str)]) -> IncomeYearInput {
    IncomeYearInput {
        year: year.to_string(),
        usd_rate: String::new(),
        figures: figures
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect::<BTreeMap<_, _>>(),
    }
}

fn add(db: &mut Db, year: IncomeYearInput) {
    save_income_years(db, &[year], &[], date(TODAY)).unwrap();
}

fn screen(db: &Db) -> IncomeScreen {
    income_screen(db, date(TODAY)).unwrap()
}

/// The texts of the row with `label`, the `nth` of that name.
fn row(screen: &IncomeScreen, label: &str, nth: usize) -> Vec<String> {
    screen
        .rows
        .iter()
        .filter(|r| r.label == label)
        .nth(nth)
        .unwrap_or_else(|| panic!("no row {label}"))
        .cells
        .iter()
        .map(|c| c.text.clone())
        .collect()
}

fn usd_rate_on(db: &mut Db, on: &str, rate: rust_decimal::Decimal) {
    db.write(|w| {
        w.save_fx_rate(&FxRate::new(
            date(on),
            Currency::USD,
            Currency::CAD,
            rate,
            FxSource::Manual,
        ))
    })
    .unwrap();
}

#[test]
fn typed_years_show_what_was_typed_and_work_out_growth() {
    let mut db = Db::open_in_memory().unwrap();
    add(
        &mut db,
        input(2029, &[("salary", "100,000"), ("at_close", "200000")]),
    );
    add(
        &mut db,
        input(
            2030,
            &[
                ("salary", "110000.50"),
                // Not the sum of its parts, and kept that way.
                ("gross", "999"),
                ("at_close", "250000"),
                ("savings_growth", "20000"),
                ("capital_gains", "-800"),
            ],
        ),
    );
    let screen = screen(&db);
    assert_eq!(
        screen.columns.iter().map(|c| c.year).collect::<Vec<_>>(),
        [2030, 2029]
    );
    assert_eq!(row(&screen, "Salary", 0), ["110,000.50", "100,000"]);
    assert_eq!(row(&screen, "Gross", 0), ["999", ""]);
    assert_eq!(row(&screen, "Capital gains", 0), ["-800", ""]);
    assert_eq!(row(&screen, "Growth", 0), ["50,000", ""]);
    assert_eq!(row(&screen, "% growth", 0), ["25%", ""]);
    assert_eq!(row(&screen, "Investment growth", 0), ["30,000", ""]);
    // Running totals leave out blanks, and are blank only with nothing yet.
    assert_eq!(row(&screen, "Salary", 2), ["210,000.50", "100,000"]);
    assert_eq!(row(&screen, "Gross", 1), ["999", ""]);
    assert!(screen.note.is_none());
    assert!(!screen.columns[0].so_far);
}

#[test]
fn growth_uses_the_snapshot_of_an_untyped_year_before() {
    let mut db = Db::open_in_memory().unwrap();
    let chequing = db
        .account_types()
        .unwrap()
        .into_iter()
        .find(|t| t.category == Category::Asset)
        .unwrap();
    db.write(|w| {
        let mut account = Account::new("Example", chequing.id, Currency::CAD);
        account.id = w.create_account(&account)?;
        for (on, amount) in [("2029-03-31", dec!(1)), ("2029-11-30", dec!(400000))] {
            let checkin = w.create_checkin(&Checkin::new(date(on)))?;
            let cash = newt_core::Money::new(amount, Currency::CAD);
            let parts = vec![EntryPart::new(PartKind::Cash, cash)];
            let mut entry = Entry::new(&account, date(on), parts);
            entry.checkin_id = Some(checkin);
            w.save_entry(&entry)?;
        }
        Ok(())
    })
    .unwrap();
    add(&mut db, input(2030, &[("at_close", "500000")]));
    assert_eq!(row(&screen(&db), "Growth", 0), ["100,000"]);
}

#[test]
fn usd_divides_by_the_typed_rate_else_the_average() {
    let mut db = Db::open_in_memory().unwrap();
    usd_rate_on(&mut db, "2029-12-31", dec!(2));
    let mut typed = input(2030, &[("salary", "1000"), ("at_close", "1000")]);
    typed.usd_rate = "1.6".into();
    add(&mut db, typed);
    add(
        &mut db,
        input(2029, &[("salary", "1000"), ("at_close", "1000")]),
    );
    set_dashboard_currency(&mut db, "USD").unwrap();

    // Without an average, the rate on 31 December.
    let before = screen(&db);
    assert_eq!(row(&before, "Salary", 0), ["625", "500"]);

    let wanted = income_rates_wanted(&db, date(TODAY)).unwrap();
    assert_eq!(wanted.years, [2029]);
    let source = Rates::default();
    let (rates, error) = fetch_income_rates(&source, &wanted, date(TODAY));
    assert!(error.is_none());
    assert_eq!(rates.averages[0].rate, dec!(1.25));
    save_income_rates(&mut db, &rates).unwrap();
    assert!(income_rates_wanted(&db, date(TODAY)).unwrap().is_empty());

    let after = screen(&db);
    // Amounts over the year use the average; the balance at close doesn't.
    assert_eq!(row(&after, "Salary", 0), ["625", "800"]);
    assert_eq!(row(&after, "At close", 0), ["625", "500"]);
    assert_eq!(row(&after, "USD to CAD rate", 0), ["1.6", "1.25"]);
}

#[test]
fn a_year_without_a_rate_is_blank_and_named() {
    let mut db = Db::open_in_memory().unwrap();
    add(&mut db, input(2029, &[("salary", "1000")]));
    set_dashboard_currency(&mut db, "USD").unwrap();
    let screen = screen(&db);
    assert_eq!(row(&screen, "Salary", 0), [""]);
    assert_eq!(row(&screen, "Salary", 2), [""]);
    assert_eq!(screen.note.as_deref(), Some("No USD to CAD rate for 2029."));
    let (rates, error) = fetch_income_rates(
        &Rates {
            down: true,
            ..Rates::default()
        },
        &years(&[2029]),
        date(TODAY),
    );
    assert!(rates.is_empty());
    assert_eq!(
        error.as_deref(),
        Some("Couldn't get the year's average rate.")
    );
}

#[test]
fn the_average_of_this_year_is_to_date_and_refreshed() {
    let source = Rates::default();
    let (through, rate) = year_average(&source, 2031, date(TODAY)).unwrap();
    assert_eq!((through, rate), (date(TODAY), dec!(1.25)));
    year_average(&source, 2012, date(TODAY)).unwrap();
    assert_eq!(
        source.asked.borrow().as_slice(),
        [
            ("FXUSDCAD".to_string(), date("2031-01-01"), date(TODAY)),
            (
                "IEXE0101".to_string(),
                date("2012-01-01"),
                date("2012-12-31")
            ),
        ]
    );
    // May 2007 on is not a whole year.
    assert!(year_average(&source, 2007, date(TODAY)).is_err());

    let mut db = Db::open_in_memory().unwrap();
    add(&mut db, input(2031, &[("salary", "1")]));
    let (rates, _) = fetch_income_rates(&source, &years(&[2031]), date(TODAY));
    save_income_rates(&mut db, &rates).unwrap();
    // At most once a day while the year isn't over, however old its last rate.
    assert!(
        years_needing_average(&db, date(TODAY), Currency::USD)
            .unwrap()
            .is_empty()
    );
    assert_eq!(
        years_needing_average(&db, date("2031-06-16"), Currency::USD).unwrap(),
        [2031]
    );
    // Asked for after the year, it is final.
    let (rates, _) = fetch_income_rates(&source, &years(&[2031]), date("2032-01-05"));
    save_income_rates(&mut db, &rates).unwrap();
    assert!(
        years_needing_average(&db, date("2032-03-01"), Currency::USD)
            .unwrap()
            .is_empty()
    );
}

#[test]
fn editing_saves_only_what_changed_and_deleting_keeps_the_rate() {
    let mut db = Db::open_in_memory().unwrap();
    let mut typed = input(2029, &[("salary", "1000")]);
    typed.usd_rate = "1.5".into();
    add(&mut db, typed);
    let shown: Vec<_> = screen(&db).columns.into_iter().map(|c| c.form).collect();
    let changes = db.changes().unwrap().len();
    save_income_years(&mut db, &shown, &shown, date(TODAY)).unwrap();
    assert_eq!(db.changes().unwrap().len(), changes);

    let mut edited = shown.clone();
    edited[0].figures.insert("net".into(), "x".into());
    let refused = save_income_years(&mut db, &edited, &shown, date(TODAY)).unwrap_err();
    assert_eq!(refused.field.as_deref(), Some("2029.net"));

    // A year saved elsewhere since the form was opened isn't overwritten.
    let mut stale = shown.clone();
    stale[0].figures.insert("salary".into(), "900".into());
    let mut edit = stale.clone();
    edit[0].figures.insert("net".into(), "1".into());
    assert!(save_income_years(&mut db, &edit, &stale, date(TODAY)).is_err());

    let mut emptied = shown.clone();
    emptied[0].figures.clear();
    assert!(save_income_years(&mut db, &emptied, &shown, date(TODAY)).is_err());

    let twice = save_income_years(&mut db, &[input(2029, &[("net", "1")])], &[], date(TODAY));
    assert_eq!(twice.unwrap_err().message, "2029 is already there");
    let ahead = save_income_years(&mut db, &[input(2032, &[("net", "1")])], &[], date(TODAY));
    assert!(ahead.is_err());

    delete_income_figures(&mut db, 2029).unwrap();
    assert!(screen(&db).columns.is_empty());
    // Typing the year again keeps the rate.
    add(&mut db, input(2029, &[("salary", "2000")]));
    assert_eq!(income_years(&db).unwrap()[0].usd_rate, Some(dec!(1.5)));
}

#[test]
fn a_file_replaces_the_years_it_lists_and_no_others() {
    let mut db = Db::open_in_memory().unwrap();
    add(&mut db, input(2028, &[("salary", "1")]));
    add(&mut db, input(2029, &[("salary", "1"), ("net", "1")]));
    let file = r#"
        [[year]]
        year = 2029
        usd_rate = "1.25"
        salary = "100000"
        at_close = "500000"
    "#;
    let plan = plan_income(&db, file).unwrap();
    assert_eq!(plan.changes.len(), 4);
    db.write(|w| w.import_income(&plan)).unwrap();
    let years = income_years(&db).unwrap();
    assert_eq!(years[0].figures.len(), 1);
    assert_eq!(years[1].usd_rate, Some(dec!(1.25)));
    assert_eq!(years[1].figures.get(&Figure::Salary), Some(&dec!(100000)));
    assert!(!years[1].figures.contains_key(&Figure::Net));
    assert!(plan_income(&db, file).unwrap().is_empty());
    // A plan made before the figures changed is refused.
    assert!(db.write(|w| w.import_income(&plan)).is_err());
    assert!(average_rates(&db).unwrap().is_empty());

    for bad in [
        "[[year]]\nyear = 2029\nsalry = \"1\"",
        "[[year]]\nyear = 2029\nsalary = 1.5",
        "[[line]]\nyear = 2029",
        "[[year]]\nyear = 2029\n[[year]]\nyear = 2029",
    ] {
        assert!(plan_income(&db, bad).is_err(), "{bad}");
    }
}

#[test]
fn the_export_holds_income_years() {
    let mut db = Db::open_in_memory().unwrap();
    add(&mut db, input(2029, &[("salary", "1000")]));
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("all.json");
    write_json(&db, &path, chrono::Utc::now()).unwrap();
    let text = std::fs::read_to_string(path).unwrap();
    let json: serde_json::Value = serde_json::from_str(&text).unwrap();
    assert_eq!(json["income_years"][0]["salary"], "1000");
    assert_eq!(json["income_rates"], serde_json::json!([]));
}

/// A new line of the starting category `name`.
fn line(db: &mut Db, year: i32, name: &str, amount: &str) -> IncomeLineInput {
    add_starter_categories(db).unwrap();
    let category = categories(db)
        .unwrap()
        .into_iter()
        .find(|c| c.name == name)
        .unwrap();
    IncomeLineInput {
        date: format!("{year}-03-10"),
        category_id: category.id.to_string(),
        amount: amount.into(),
        currency: "CAD".into(),
        ..IncomeLineInput::default()
    }
}

fn editor(db: &Db, year: i32) -> IncomeEditor {
    income_year_editor(db, year, date(TODAY)).unwrap()
}

fn save(db: &mut Db, year: i32, lines: &[IncomeLineInput], shown: &[IncomeLineInput]) {
    save_income_year_lines(db, year, lines, shown, date(TODAY)).unwrap();
}

/// Adds a line to the year of its date.
fn add_line(db: &mut Db, line: &IncomeLineInput) {
    let year = line.date[..4].parse().unwrap();
    let shown = editor(db, year).lines;
    let mut all = shown.clone();
    all.push(line.clone());
    save(db, year, &all, &shown);
}

#[test]
fn a_year_with_lines_is_worked_out() {
    let mut db = Db::open_in_memory().unwrap();
    for (name, amount) in [
        ("Salary", "1000"),
        ("Bonus", "100"),
        ("Interest and dividends", "10"),
        ("Capital gains", "7"),
        ("Employer match", "5000"),
        ("Income tax", "200"),
        ("Benefits", "25"),
        ("Investments", "300"),
        ("Food", "50"),
        ("Rent", "400"),
        ("Rental expenses", "90"),
        ("Rental tax", "40"),
        ("Mortgage prepayment", "60"),
    ] {
        let line = line(&mut db, 2030, name, amount);
        add_line(&mut db, &line);
    }
    // A refund of tax lowers the total.
    let mut refund = line(&mut db, 2030, "Income tax", "20");
    refund.amount = format!("-{}", refund.amount);
    add_line(&mut db, &refund);

    let found = screen(&db);
    let salary = |nth| row(&found, "Salary", nth);
    assert_eq!(salary(0), ["1,100"]);
    assert_eq!(salary(1), ["1,100"]);
    assert_eq!(row(&found, "Rental (gross)", 0), ["400"]);
    assert_eq!(row(&found, "Gross", 0), ["1,510"]);
    // Rental is before tax; rental tax is part of total tax, insurance isn't.
    assert_eq!(row(&found, "Rental", 0), ["310"]);
    assert_eq!(row(&found, "Net", 0), ["1,420"]);
    assert_eq!(row(&found, "Total tax", 0), ["220"]);
    assert_eq!(row(&found, "Take home", 0), ["1,200"]);
    assert_eq!(row(&found, "Capital gains", 0), ["7"]);
    assert_eq!(row(&found, "Savings growth", 0), ["300"]);
    assert_eq!(row(&found, "At close", 0), [""]);
    assert!(!found.columns[0].typed);

    // A figure with no lines is blank; a total leaves it out.
    let only = line(&mut db, 2029, "Salary", "500");
    add_line(&mut db, &only);
    let found = screen(&db);
    assert_eq!(row(&found, "Rental (gross)", 0), ["400", ""]);
    assert_eq!(row(&found, "Gross", 0), ["1,510", "500"]);
    assert_eq!(row(&found, "Total tax", 0), ["220", ""]);
    assert_eq!(row(&found, "Gross", 1), ["2,010", "500"]);
}

#[test]
fn typed_figures_win_over_lines_and_only_a_rate_can_be_typed_without_them() {
    let mut db = Db::open_in_memory().unwrap();
    let salary = line(&mut db, 2030, "Salary", "1000");
    add_line(&mut db, &salary);
    let shown: Vec<_> = screen(&db).columns.into_iter().map(|c| c.form).collect();

    let mut figures = shown.clone();
    figures[0].figures.insert("salary".into(), "5".into());
    assert!(save_income_years(&mut db, &figures, &shown, date(TODAY)).is_err());
    let added = save_income_years(&mut db, &[input(2030, &[("net", "1")])], &[], date(TODAY));
    assert!(added.is_err());

    let mut rate = shown.clone();
    rate[0].usd_rate = "1.5".into();
    save_income_years(&mut db, &rate, &shown, date(TODAY)).unwrap();
    assert_eq!(row(&screen(&db), "USD to CAD rate", 0), ["1.5"]);
    assert_eq!(row(&screen(&db), "Salary", 0), ["1,000"]);
}

#[test]
fn every_line_of_a_year_converts_at_the_years_rate() {
    let mut db = Db::open_in_memory().unwrap();
    usd_rate_on(&mut db, "2030-03-10", dec!(2));
    let mut paid = line(&mut db, 2030, "Salary", "100");
    paid.currency = "USD".into();
    add_line(&mut db, &paid);
    let mut total = line(&mut db, 2030, "Interest and dividends", "100");
    total.currency = "USD".into();
    total.whole_year = true;
    add_line(&mut db, &total);

    // A payment wants the year's average too, even in CAD.
    let wanted = income_rates_wanted(&db, date(TODAY)).unwrap();
    assert_eq!(wanted.years, [2030]);
    // Without one, the latest rate on or before its date.
    assert_eq!(row(&screen(&db), "Salary", 0), ["200"]);
    let (rates, error) = fetch_income_rates(&Rates::default(), &wanted, date(TODAY));
    assert!(error.is_none());
    save_income_rates(&mut db, &rates).unwrap();
    let found = screen(&db);
    assert_eq!(row(&found, "Salary", 0), ["125"]);
    assert_eq!(row(&found, "Interest + dividends", 0), ["125"]);

    // The other way: CAD divided by the same rate.
    let mut cad = line(&mut db, 2030, "Food", "100");
    cad.date = "2030-03-11".into();
    add_line(&mut db, &cad);
    set_dashboard_currency(&mut db, "USD").unwrap();
    let found = editor(&db, 2030);
    let totals: Vec<_> = found
        .totals
        .iter()
        .map(|t| (t.kind.as_str(), t.text.as_str()))
        .collect();
    assert_eq!(
        totals,
        [
            ("income", "200 USD"),
            ("deductions", ""),
            ("saving", ""),
            ("spending", "80 USD"),
        ]
    );
    assert!(income_lines_screen(&db, None).unwrap().note.is_none());

    // A typed rate overrides the average for every line.
    let shown: Vec<_> = screen(&db).columns.into_iter().map(|c| c.form).collect();
    let mut typed = shown.clone();
    typed[0].usd_rate = "1.6".into();
    save_income_years(&mut db, &typed, &shown, date(TODAY)).unwrap();
    set_dashboard_currency(&mut db, "CAD").unwrap();
    assert_eq!(row(&screen(&db), "Salary", 0), ["160"]);
}

#[test]
fn a_year_with_no_rate_at_all_is_blank_until_fetched() {
    let mut db = Db::open_in_memory().unwrap();
    let mut paid = line(&mut db, 2030, "Salary", "100");
    paid.currency = "USD".into();
    add_line(&mut db, &paid);
    let found = screen(&db);
    assert_eq!(row(&found, "Salary", 0), [""]);
    assert_eq!(row(&found, "Gross", 1), [""]);
    assert_eq!(found.note.as_deref(), Some("No USD to CAD rate for 2030."));
}

#[test]
fn the_year_editor_signs_amounts_saves_changes_and_deletes_emptied_lines() {
    let mut db = Db::open_in_memory().unwrap();
    let mut tax = line(&mut db, 2030, "Income tax", "1,000");
    tax.whole_year = true;
    add_line(&mut db, &tax);
    let stored = &lines(&db).unwrap()[0];
    assert_eq!(stored.amount, dec!(-1000));
    assert_eq!(stored.date, date("2030-12-31"));

    let mut food = line(&mut db, 2030, "Food", "50");
    food.currency = "USD".into();
    food.note = "Made up".into();
    add_line(&mut db, &food);
    let found = editor(&db, 2030);
    assert!(!found.typed && !found.so_far);
    assert_eq!(found.lines[0].amount, "1,000");
    let written = db.changes().unwrap().len();

    // Nothing changed, nothing written.
    let shown = found.lines.clone();
    save(&mut db, 2030, &shown, &shown);
    assert_eq!(db.changes().unwrap().len(), written);

    // A minus is money back; an emptied line goes.
    let mut edited = shown.clone();
    edited[0].amount = "-200".into();
    edited[1].amount = String::new();
    save(&mut db, 2030, &edited, &shown);
    let now = lines(&db).unwrap();
    assert_eq!(now.len(), 1);
    assert_eq!(now[0].amount, dec!(200));
    assert_eq!(editor(&db, 2030).lines[0].amount, "-200");

    // A line that wasn't opened here is refused.
    let mut foreign = editor(&db, 2030).lines;
    let opened = foreign.clone();
    foreign.push(IncomeLineInput {
        id: newt_core::ids::IncomeLineId::new().to_string(),
        ..foreign[0].clone()
    });
    assert!(save_income_year_lines(&mut db, 2030, &foreign, &opened, date(TODAY)).is_err());

    // Saved elsewhere since it was opened.
    assert!(save_income_year_lines(&mut db, 2030, &edited, &shown, date(TODAY)).is_err());

    for (field, bad) in [
        (
            "amount",
            IncomeLineInput {
                amount: "x".into(),
                ..tax.clone()
            },
        ),
        (
            "currency",
            IncomeLineInput {
                currency: "EUR".into(),
                ..tax.clone()
            },
        ),
        (
            "category_id",
            IncomeLineInput {
                category_id: String::new(),
                ..tax.clone()
            },
        ),
    ] {
        let shown = editor(&db, 2030).lines;
        let all = [shown[0].clone(), bad];
        let refused = save_income_year_lines(&mut db, 2030, &all, &shown, date(TODAY)).unwrap_err();
        assert_eq!(refused.field, Some(format!("1.{field}")));
        assert_eq!(lines(&db).unwrap().len(), 1);
    }
    let later = save_income_year_lines(&mut db, 2032, &[], &[], date(TODAY));
    assert!(later.is_err());
}

fn enter(db: &Db) -> Vec<(i32, bool)> {
    screen(db)
        .enter
        .iter()
        .map(|e| (e.year, e.started))
        .collect()
}

#[test]
fn the_year_editor_shows_the_year_before_and_the_screen_says_which_years_can_be_entered() {
    let mut db = Db::open_in_memory().unwrap();
    assert_eq!(enter(&db), [(2030, false), (2031, false)]);
    for amount in ["100", "20"] {
        let salary = line(&mut db, 2030, "Salary", amount);
        add_line(&mut db, &salary);
    }
    let mut other = line(&mut db, 2030, "Salary", "5");
    other.currency = "USD".into();
    add_line(&mut db, &other);
    add(&mut db, input(2029, &[("gross", "1")]));

    let found = editor(&db, 2031);
    assert!(found.so_far && found.lines.is_empty());
    assert_eq!(found.previous_year, 2030);
    assert_eq!(found.previous.len(), 1);
    assert_eq!(found.previous[0].text, "120 CAD + 5 USD");
    assert_eq!(found.previous[0].currency, "CAD");

    assert_eq!(enter(&db), [(2030, true), (2031, false)]);
    // A typed year with no lines can have them entered too.
    assert!(editor(&db, 2029).lines.is_empty());
}

#[test]
fn categories_are_named_once_keep_their_type_with_lines_and_reorder() {
    let mut db = Db::open_in_memory().unwrap();
    let salary = line(&mut db, 2030, "Salary", "1");
    add_line(&mut db, &salary);
    // The starting list is made once.
    let count = categories(&db).unwrap().len();
    add_starter_categories(&mut db).unwrap();
    assert_eq!(categories(&db).unwrap().len(), count);

    let flow = editor(&db, 2030);
    let form = |name: &str| {
        flow.categories
            .iter()
            .find(|c| c.form.name == name)
            .unwrap()
            .form
            .clone()
    };
    let new = |name: &str, kind: &str, counts_as: &str| IncomeCategoryInput {
        id: String::new(),
        name: name.into(),
        kind: kind.into(),
        counts_as: counts_as.into(),
        direction: "out".into(),
    };
    assert!(save_income_category(&mut db, &new("salary", "income", "none"), None).is_err());
    assert!(save_income_category(&mut db, &new("Travel", "spending", "rent"), None).is_err());
    save_income_category(&mut db, &new("Travel", "spending", "none"), None).unwrap();
    assert_eq!(categories(&db).unwrap().len(), count + 1);

    let used = form("Salary");
    let mut moved = used.clone();
    moved.kind = "spending".into();
    moved.counts_as = "none".into();
    assert!(save_income_category(&mut db, &moved, Some(&used)).is_err());
    assert!(delete_income_category(&mut db, &used.id).is_err());

    let bonus = form("Bonus");
    move_income_category(&mut db, &bonus.id, true).unwrap();
    let first = categories(&db).unwrap().remove(0);
    assert_eq!(first.name, "Bonus");
    delete_income_category(&mut db, &bonus.id).unwrap();
    assert_eq!(categories(&db).unwrap().len(), count);
}

#[test]
fn the_sample_database_has_income() {
    let dir = tempfile::tempdir().unwrap();
    let db = newt_core::sample::create_at(&dir.path().join("sample.newt"), date(TODAY)).unwrap();
    let found = screen(&db);
    assert_eq!(found.columns.len(), 10);
    assert!(found.note.is_none());
    assert!(income_rates_wanted(&db, date(TODAY)).unwrap().is_empty());
    assert!(found.columns[0].so_far && !found.columns[0].typed);
}

#[test]
fn the_summary_opens_on_the_last_finished_year_and_charts_run_oldest_first() {
    let mut db = Db::open_in_memory().unwrap();
    add(
        &mut db,
        input(2029, &[("gross", "90000"), ("at_close", "200000")]),
    );
    add(
        &mut db,
        input(
            2030,
            &[
                ("gross", "100000"),
                ("salary", "80000"),
                ("capital_gains", "-300"),
                ("at_close", "210000"),
                ("savings_growth", "20000"),
            ],
        ),
    );
    add(&mut db, input(2031, &[("gross", "5000")]));
    let charts = screen(&db).charts;
    assert_eq!(charts.summary_year, Some(2030));
    let years: Vec<_> = charts.years.iter().map(|y| (y.year, y.so_far)).collect();
    assert_eq!(years, [(2029, false), (2030, false), (2031, true)]);
    assert_eq!(charts.years[1].gross.as_ref().unwrap().amount, "100000");
    assert_eq!(charts.years[1].salary.as_ref().unwrap().amount, "80000");
    assert_eq!(
        charts.years[1].capital_gains.as_ref().unwrap().amount,
        "-300"
    );
    assert!(charts.years[0].take_home.is_none());
}

#[test]
fn the_summary_opens_on_this_year_when_no_finished_year_has_its_figures() {
    let mut db = Db::open_in_memory().unwrap();
    add(&mut db, input(2030, &[("salary", "90000")]));
    add(&mut db, input(2031, &[("gross", "5000")]));
    assert_eq!(screen(&db).charts.summary_year, Some(2031));
}

#[test]
fn the_money_flow_has_the_years_diagrams_in_the_currency_shown() {
    let mut db = Db::open_in_memory().unwrap();
    let salary = line(&mut db, 2030, "Salary", "100.50");
    add_line(&mut db, &salary);
    let food = line(&mut db, 2030, "Food", "40");
    add_line(&mut db, &food);
    let mut rent = line(&mut db, 2030, "Rent", "100");
    rent.currency = "USD".into();
    add_line(&mut db, &rent);

    // The rent has no rate: only its diagram waits.
    let found = income_lines_screen(&db, None).unwrap();
    assert_eq!(found.rental, None);
    let flow = found.flow.unwrap();
    let boxes: Vec<(&str, &str)> = flow
        .boxes
        .iter()
        .map(|b| (b.name.as_str(), b.text.as_str()))
        .collect();
    assert_eq!(
        boxes,
        [
            ("Salary", "100.50"),
            ("Income", "100.50"),
            ("Spending", "40"),
            ("Food", "40"),
            ("Left over", "60.50"),
        ]
    );
    assert_eq!(flow.bands.len(), 4);

    usd_rate_on(&mut db, "2030-01-01", dec!(2));
    let found = income_lines_screen(&db, None).unwrap();
    let rental = found.rental.unwrap();
    assert_eq!(rental.boxes[0].name, "Rent");
    assert_eq!(rental.boxes[0].text, "200");
    assert_eq!(rental.boxes.last().unwrap().name, "Cash");
}

const LINES: &str = r#"
    [[category]]
    type = "spending"
    name = "Food"

    [[category]]
    type = "deductions"
    name = "Income tax"

    [[category]]
    type = "rental"
    name = "Rental tax"
    counts_as = "rental_tax"

    [[category]]
    type = "income"
    name = "Salary"
    counts_as = "salary"

    [[line]]
    year = 2029
    date = "2029-12-31"
    type = "rental"
    category = "rental TAX"
    amount = "1000"
    currency = "CAD"
    whole_year = true
    sign = "opposite"
    note = "Made up"

    [[line]]
    year = 2029
    date = "2029-04-01"
    type = "deductions"
    category = "Income tax"
    amount = "300"
    currency = "CAD"

    [[line]]
    year = 2029
    date = "2029-05-01"
    type = "spending"
    category = "Food"
    amount = "-500"
    currency = "CAD"

    [[line]]
    year = 2029
    date = "2029-06-01"
    type = "spending"
    category = "Food"
    amount = "-500"
    currency = "CAD"

    [[line]]
    year = 2029
    date = "2029-07-01"
    type = "income"
    category = "Salary"
    amount = "2000"
    currency = "USD"
    source = "Example Co"
"#;

fn amounts(db: &Db) -> Vec<rust_decimal::Decimal> {
    lines(db).unwrap().iter().map(|l| l.amount).collect()
}

#[test]
fn a_file_brings_in_categories_and_lines_and_changes_only_answered_signs() {
    let mut db = Db::open_in_memory().unwrap();
    let plan = plan_income(&db, LINES).unwrap();
    assert!(lines(&db).unwrap().is_empty() && categories(&db).unwrap().is_empty());
    assert_eq!(plan.created.len(), 4);
    assert_eq!(plan.unanswered(), 0);
    assert_eq!(
        plan.lines[0].against,
        Some(Against::Answered(Sign::Opposite))
    );
    assert_eq!(plan.lines[1].against, Some(Against::MoneyBack));
    assert_eq!(plan.lines[2].against, None);
    db.write(|w| w.import_income(&plan)).unwrap();
    assert_eq!(
        amounts(&db),
        [dec!(-1000), dec!(300), dec!(-500), dec!(-500), dec!(2000)]
    );
    let stored = lines(&db).unwrap();
    assert_eq!(
        stored[0].note.as_deref(),
        Some("Made up; Typed as 1000 in the spreadsheet")
    );
    assert_eq!(stored[4].source.as_deref(), Some("Example Co"));

    // The same file again changes nothing.
    let again = plan_income(&db, LINES).unwrap();
    assert!(again.is_empty());
    assert_eq!(again.matched.len(), 4);

    // A changed line is replaced; the others, and other years, are kept.
    let other = line(&mut db, 2030, "Food", "1");
    add_line(&mut db, &other);
    let ids: Vec<_> = lines(&db).unwrap().iter().map(|l| l.id).collect();
    let changed = LINES.replace("\"300\"", "\"301\"");
    let plan = plan_income(&db, &changed).unwrap();
    assert_eq!(
        (plan.line_years[0].added, plan.line_years[0].removed),
        (1, 1)
    );
    assert_eq!(plan.removed[0].typed, dec!(300));
    db.write(|w| w.import_income(&plan)).unwrap();
    let now: Vec<_> = lines(&db).unwrap().iter().map(|l| l.id).collect();
    assert_eq!(now.len(), ids.len());
    assert_eq!(
        ids.iter().filter(|id| now.contains(id)).count(),
        ids.len() - 1
    );
    // A plan made before the lines changed is refused.
    assert!(db.write(|w| w.import_income(&plan)).is_err());
}

#[test]
fn a_line_against_the_usual_direction_needs_an_answer() {
    let mut db = Db::open_in_memory().unwrap();
    let file = LINES.replace("sign = \"opposite\"", "");
    let plan = plan_income(&db, &file).unwrap();
    assert_eq!(plan.unanswered(), 1);
    assert_eq!(
        plan.lines[0].against,
        Some(Against::NeedsAnswer {
            as_typed: dec!(1000),
            opposite: dec!(-1000),
        })
    );
    assert!(db.write(|w| w.import_income(&plan)).is_err());
    assert!(lines(&db).unwrap().is_empty() && categories(&db).unwrap().is_empty());

    let kept = LINES.replace("\"opposite\"", "\"as-typed\"");
    let plan = plan_income(&db, &kept).unwrap();
    db.write(|w| w.import_income(&plan)).unwrap();
    assert_eq!(amounts(&db)[0], dec!(1000));
    assert_eq!(lines(&db).unwrap()[0].note.as_deref(), Some("Made up"));
}

#[test]
fn a_file_can_change_what_a_category_counts_as() {
    let mut db = Db::open_in_memory().unwrap();
    add_starter_categories(&mut db).unwrap();
    let food = line(&mut db, 2030, "Income tax", "20");
    add_line(&mut db, &food);
    let file = r#"
        [[category]]
        type = "deductions"
        name = "Income tax"
        counts_as = "not_tax"
    "#;
    let plan = plan_income(&db, file).unwrap();
    assert_eq!(plan.recounted.len(), 1);
    assert!(!plan.is_empty());
    db.write(|w| w.import_income(&plan)).unwrap();
    assert_eq!(row(&screen(&db), "Total tax", 0), [""]);
    assert!(plan_income(&db, file).unwrap().is_empty());
}

#[test]
fn a_bad_line_or_category_refuses_the_file() {
    let db = Db::open_in_memory().unwrap();
    for (from, to) in [
        ("category = \"Food\"", "category = \"Fuel\""),
        ("type = \"spending\"", "type = \"spend\""),
        ("counts_as = \"salary\"", "counts_as = \"rent\""),
        ("name = \"Income tax\"", "name = \" \""),
        (
            "name = \"Income tax\"",
            "name = \"Food\"\ndirection = \"up\"",
        ),
        ("\"2029-12-31\"", "\"2029-12-30\""),
        ("\"2029-05-01\"", "\"May\""),
        ("amount = \"300\"", "amount = \"0\""),
        ("amount = \"300\"", "amount = 300"),
        ("currency = \"USD\"", "currency = \"EUR\""),
        // A line has no rate of its own.
        ("currency = \"USD\"", "currency = \"USD\"\nrate = \"1.25\""),
        ("\"opposite\"", "\"flip\""),
        // Stored as written, so there is nothing to turn round.
        ("amount = \"300\"", "amount = \"300\"\nsign = \"opposite\""),
        (
            "amount = \"-500\"",
            "amount = \"-500\"\nsign = \"opposite\"",
        ),
    ] {
        let file = LINES.replacen(from, to, 1);
        assert_ne!(file, LINES, "{from}");
        assert!(plan_income(&db, &file).is_err(), "{to}");
    }
}

#[test]
fn a_described_row_is_kept_until_filled_and_zero_means_nothing() {
    let mut db = Db::open_in_memory().unwrap();
    let row = IncomeLineInput {
        source: "Example Employer".into(),
        note: "2030 tax return".into(),
        whole_year: true,
        ..line(&mut db, 2030, "Income tax", "")
    };
    add_line(&mut db, &row);

    // Kept and shown, but nothing adds it up or draws it.
    let opened = editor(&db, 2030);
    assert_eq!(opened.lines.len(), 1);
    assert_eq!(opened.lines[0].amount, "");
    assert!(lines(&db).unwrap().is_empty());
    assert!(opened.totals.iter().all(|t| t.text.is_empty()));
    assert!(opened.copy.is_empty());
    // A category with rows can't be deleted from under them.
    assert!(delete_income_category(&mut db, &row.category_id).is_err());

    // The next year is offered it, blank, with the year in its note moved on.
    let next = editor(&db, 2031);
    assert!(next.lines.is_empty());
    assert_eq!(next.copy.len(), 1);
    assert_eq!(next.copy[0].id, "");
    assert_eq!(next.copy[0].note, "2031 tax return");
    assert_eq!(next.copy[0].source, "Example Employer");
    assert_eq!(next.copy_before, [""]);
    save(&mut db, 2031, &next.copy, &next.lines);
    assert_eq!(editor(&db, 2031).lines.len(), 1);

    let mut filled = opened.lines.clone();
    filled[0].amount = "0".into();
    save(&mut db, 2030, &filled, &opened.lines);
    let stored = lines(&db).unwrap();
    assert_eq!(stored.len(), 1);
    assert_eq!(stored[0].amount, dec!(0));
    assert_eq!(editor(&db, 2030).lines[0].id, opened.lines[0].id);
    assert_eq!(editor(&db, 2030).lines[0].amount, "0");
    assert_eq!(editor(&db, 2031).before, ["0 CAD"]);

    // Emptied again, it stays; without its description it goes.
    let shown = editor(&db, 2030).lines;
    let mut emptied = shown.clone();
    emptied[0].amount = String::new();
    save(&mut db, 2030, &emptied, &shown);
    assert_eq!(editor(&db, 2030).lines.len(), 1);
    let shown = editor(&db, 2030).lines;
    let mut gone = shown.clone();
    gone[0].source = String::new();
    gone[0].note = String::new();
    save(&mut db, 2030, &gone, &shown);
    assert!(editor(&db, 2030).lines.is_empty());
}

#[test]
fn a_line_from_before_ranges_keeps_the_first_day_when_its_last_moves() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("newt.db");
    let mut db = Db::open(&path).unwrap();
    let row = IncomeLineInput {
        whole_year: true,
        ..line(&mut db, 2030, "Salary", "100")
    };
    add_line(&mut db, &row);
    drop(db);
    rusqlite::Connection::open(&path)
        .unwrap()
        .execute("UPDATE income_lines SET from_date = NULL", [])
        .unwrap();

    let mut db = Db::open(&path).unwrap();
    let shown = editor(&db, 2030).lines;
    assert_eq!(shown[0].from, "2030-01-01");
    let mut edited = shown.clone();
    edited[0].whole_year = false;
    edited[0].date = "2030-03-31".into();
    save(&mut db, 2030, &edited, &shown);
    let now = &editor(&db, 2030).lines[0];
    assert_eq!(
        (now.from.as_str(), now.date.as_str()),
        ("2030-01-01", "2030-03-31")
    );
}

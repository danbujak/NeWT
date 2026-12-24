//! Yearly income (spec 036): typed years, their rates and the worked-out rows.
//! All figures are made up.

use std::cell::RefCell;
use std::collections::BTreeMap;

use chrono::NaiveDate;
use newt_core::export::write_json;
use newt_core::fx::{FetchError, RateSource, year_average};
use newt_core::income::{Figure, average_rates, income_years, years_needing_average};
use newt_core::income_import::plan_income;
use newt_core::model::*;
use newt_core::screens::{
    IncomeScreen, IncomeYearInput, delete_income_figures, fetch_income_rates, income_rates_wanted,
    income_screen, save_income_rates, save_income_years, set_dashboard_currency,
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
    assert_eq!(wanted, [2029]);
    let source = Rates::default();
    let (rates, error) = fetch_income_rates(&source, &wanted, date(TODAY));
    assert!(error.is_none());
    assert_eq!(rates[0].rate, dec!(1.25));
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
        &[2029],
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
    let (rates, _) = fetch_income_rates(&source, &[2031], date(TODAY));
    save_income_rates(&mut db, &rates).unwrap();
    // At most once a day while the year isn't over, however old its last rate.
    assert!(years_needing_average(&db, date(TODAY)).unwrap().is_empty());
    assert_eq!(
        years_needing_average(&db, date("2031-06-16")).unwrap(),
        [2031]
    );
    // Asked for after the year, it is final.
    let (rates, _) = fetch_income_rates(&source, &[2031], date("2032-01-05"));
    save_income_rates(&mut db, &rates).unwrap();
    assert!(
        years_needing_average(&db, date("2032-03-01"))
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

#[test]
fn tiles_are_for_the_last_finished_year_and_charts_run_oldest_first() {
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
                ("at_close", "210000"),
                ("savings_growth", "20000"),
            ],
        ),
    );
    add(&mut db, input(2031, &[("gross", "5000")]));
    let charts = screen(&db).charts;
    assert_eq!(charts.tile_year, Some(2030));
    let tiles: Vec<_> = charts
        .tiles
        .iter()
        .map(|t| (t.label.as_str(), t.value.text.as_str()))
        .collect();
    // No take home typed, so no tile for it.
    assert_eq!(
        tiles,
        [
            ("Gross income", "100,000"),
            ("Savings growth", "20,000"),
            ("Investment growth", "-10,000"),
        ]
    );
    let years: Vec<_> = charts.years.iter().map(|y| (y.year, y.so_far)).collect();
    assert_eq!(years, [(2029, false), (2030, false), (2031, true)]);
    assert_eq!(charts.years[1].gross.as_ref().unwrap().amount, "100000");
    assert!(charts.years[0].take_home.is_none());
}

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
use newt_core::income_sections::{sections, year_section};
use newt_core::model::*;
use newt_core::screens::{
    IncomeCategoryInput, IncomeEditor, IncomeLineInput, IncomeRatesWanted, IncomeScreen,
    IncomeSectionInput, IncomeYearInput, add_starter_categories, delete_income_category,
    delete_income_figures, delete_income_section, fetch_income_rates, income_lines_screen,
    income_rates_wanted, income_screen, income_section_editor, move_income_category,
    new_income_section, save_income_bank, save_income_category, save_income_rates,
    save_income_section_lines, save_income_years, set_dashboard_currency,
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

fn period(name: &str, from: &str, to: &str) -> IncomeSectionInput {
    IncomeSectionInput {
        name: name.into(),
        from: from.into(),
        to: to.into(),
        counted: true,
        ..IncomeSectionInput::default()
    }
}

fn year_input(year: i32) -> IncomeSectionInput {
    period(
        &year.to_string(),
        &format!("{year}-01-01"),
        &format!("{year}-12-31"),
    )
}

/// The ID of the section of the whole of `year`, made if there is none.
fn section_of(db: &mut Db, year: i32) -> String {
    let all = sections(db).unwrap();
    match year_section(&all, year) {
        Some(found) => found.id.to_string(),
        None => new_income_section(db, &year_input(year), None, date(TODAY)).unwrap(),
    }
}

fn open(db: &Db, id: &str) -> IncomeEditor {
    income_section_editor(db, Some(id), date(TODAY)).unwrap()
}

fn editor(db: &mut Db, year: i32) -> IncomeEditor {
    let id = section_of(db, year);
    open(db, &id)
}

fn try_save(
    db: &mut Db,
    year: i32,
    lines: &[IncomeLineInput],
    shown: &[IncomeLineInput],
) -> Result<(), newt_core::screens::ScreenError> {
    let section = editor(db, year).section.unwrap();
    save_income_section_lines(db, &section, &section, lines, shown, date(TODAY))
}

fn save(db: &mut Db, year: i32, lines: &[IncomeLineInput], shown: &[IncomeLineInput]) {
    try_save(db, year, lines, shown).unwrap();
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
    let found = editor(&mut db, 2030);
    assert!(!found.typed && found.whole_year);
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
    assert_eq!(editor(&mut db, 2030).lines[0].amount, "-200");

    // A line that wasn't opened here is refused.
    let mut foreign = editor(&mut db, 2030).lines;
    let opened = foreign.clone();
    foreign.push(IncomeLineInput {
        id: newt_core::ids::IncomeLineId::new().to_string(),
        ..foreign[0].clone()
    });
    assert!(try_save(&mut db, 2030, &foreign, &opened).is_err());

    // Saved elsewhere since it was opened.
    assert!(try_save(&mut db, 2030, &edited, &shown).is_err());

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
        let shown = editor(&mut db, 2030).lines;
        let all = [shown[0].clone(), bad];
        let refused = try_save(&mut db, 2030, &all, &shown).unwrap_err();
        assert_eq!(refused.field, Some(format!("1.{field}")));
        assert_eq!(lines(&db).unwrap().len(), 1);
    }
    let later = new_income_section(&mut db, &year_input(2032), None, date(TODAY));
    assert!(later.is_err());
}

#[test]
fn a_section_takes_currencies_from_the_one_before_and_each_year_column_says_which_to_open() {
    let mut db = Db::open_in_memory().unwrap();
    let empty = income_section_editor(&db, None, date(TODAY)).unwrap();
    assert!(empty.section.is_none() && empty.sections.is_empty());
    for amount in ["100", "20"] {
        let salary = line(&mut db, 2030, "Salary", amount);
        add_line(&mut db, &salary);
    }
    let mut other = line(&mut db, 2030, "Salary", "5");
    other.currency = "USD".into();
    add_line(&mut db, &other);
    add(&mut db, input(2029, &[("gross", "1")]));

    let found = editor(&mut db, 2031);
    assert!(found.lines.is_empty());
    assert_eq!(found.previous.len(), 1);
    assert_eq!(found.previous[0].currency, "CAD");

    let columns = screen(&db).columns;
    assert_eq!(columns[0].year, 2030);
    assert_eq!(columns[0].section, Some(section_of(&mut db, 2030)));
    // A typed year with no section has none to open.
    assert_eq!(columns[1].section, None);
}

#[test]
fn a_quarter_beside_its_year_is_not_counted_twice() {
    let mut db = Db::open_in_memory().unwrap();
    let salary = line(&mut db, 2030, "Salary", "100");
    add_line(&mut db, &salary);
    let quarter = period("2030-Q1", "2030-01-01", "2030-03-31");
    let id = new_income_section(&mut db, &quarter, None, date(TODAY)).unwrap();
    let opened = open(&db, &id);
    assert!(!opened.section.as_ref().unwrap().counted);
    assert_eq!(opened.counted_by.as_deref(), Some("2030"));

    let mut pay = line(&mut db, 2030, "Salary", "30");
    pay.whole_year = true;
    let form = opened.section.clone().unwrap();
    save_income_section_lines(&mut db, &form, &form, &[pay], &[], date(TODAY)).unwrap();
    // A row for the whole period covers the quarter.
    let stored = &open(&db, &id).lines[0];
    assert_eq!(
        (stored.from.as_str(), stored.date.as_str()),
        ("2030-01-01", "2030-03-31")
    );
    assert_eq!(row(&screen(&db), "Salary", 0), ["100"]);

    // Both can't count, so the quarter is refused until the year is unticked.
    let shown = open(&db, &id);
    let form = shown.section.clone().unwrap();
    let mut ticked = form.clone();
    ticked.counted = true;
    let refused = save_income_section_lines(
        &mut db,
        &ticked,
        &form,
        &shown.lines,
        &shown.lines,
        date(TODAY),
    );
    assert!(refused.is_err());
    let year = editor(&mut db, 2030);
    let was = year.section.clone().unwrap();
    let mut unticked = was.clone();
    unticked.counted = false;
    save_income_section_lines(
        &mut db,
        &unticked,
        &was,
        &year.lines,
        &year.lines,
        date(TODAY),
    )
    .unwrap();
    save_income_section_lines(
        &mut db,
        &ticked,
        &form,
        &shown.lines,
        &shown.lines,
        date(TODAY),
    )
    .unwrap();
    assert_eq!(row(&screen(&db), "Salary", 0), ["30"]);

    // Each section draws its own money.
    let flow = income_lines_screen(&db, Some(&id), date("2031-01-01")).unwrap();
    assert_eq!(flow.name.as_deref(), Some("2030-Q1"));
    let drawn = flow.flow.unwrap();
    assert_eq!(drawn.boxes[0].text, "30");
    let hub = drawn.boxes.iter().find(|b| b.column == 1).unwrap();
    assert_eq!(hub.percent, "100%");

    delete_income_section(&mut db, &id).unwrap();
    assert_eq!(lines(&db).unwrap().len(), 1);
    assert_eq!(sections(&db).unwrap().len(), 1);
}

#[test]
fn a_new_section_copies_rows_blank_and_moves_their_dates_and_years() {
    let mut db = Db::open_in_memory().unwrap();
    let whole = IncomeLineInput {
        source: "Example Employer".into(),
        note: "2030 tax return".into(),
        whole_year: true,
        ..line(&mut db, 2030, "Income tax", "10")
    };
    add_line(&mut db, &whole);
    // A dated row with no words is copied too.
    let dated = line(&mut db, 2030, "Salary", "100");
    add_line(&mut db, &dated);
    let from = section_of(&mut db, 2030);

    let id = new_income_section(&mut db, &year_input(2031), Some(&from), date(TODAY)).unwrap();
    let next = open(&db, &id);
    assert_eq!(next.lines.len(), 2);
    assert!(next.lines.iter().all(|l| l.amount.is_empty()));
    assert_eq!(next.lines[0].date, "2031-03-10");
    assert_eq!(next.lines[1].note, "2031 tax return");
    assert_eq!(next.lines[1].date, "2031-12-31");
    // Nothing copied is added up.
    assert_eq!(lines(&db).unwrap().len(), 2);

    // Saving beside a row with no words doesn't drop it.
    let mut edited = next.lines.clone();
    edited[1].amount = "11".into();
    save(&mut db, 2031, &edited, &next.lines);
    assert_eq!(open(&db, &id).lines.len(), 2);

    // Into a quarter, a dated row outside it covers the whole quarter.
    let quarter = period("2031-Q4", "2031-10-01", "2031-12-31");
    let id = new_income_section(&mut db, &quarter, Some(&from), date(TODAY)).unwrap();
    let copied = open(&db, &id).lines;
    assert!(
        copied
            .iter()
            .any(|l| l.whole_year && l.from == "2031-10-01")
    );
}

#[test]
fn a_file_from_before_sections_gets_one_for_each_year() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("newt.db");
    let mut db = Db::open(&path).unwrap();
    let salary = line(&mut db, 2030, "Salary", "100");
    add_line(&mut db, &salary);
    let food = line(&mut db, 2029, "Food", "5");
    add_line(&mut db, &food);
    let before = lines(&db).unwrap();
    drop(db);
    let raw = rusqlite::Connection::open(&path).unwrap();
    raw.execute_batch("UPDATE income_lines SET section_id = NULL; DELETE FROM income_sections;")
        .unwrap();
    drop(raw);

    let db = Db::open(&path).unwrap();
    let all = sections(&db).unwrap();
    let names: Vec<&str> = all.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(names, ["2030", "2029"]);
    assert!(all.iter().all(|s| s.counted && s.is_whole_year()));
    let after = lines(&db).unwrap();
    for (old, new) in before.iter().zip(&after) {
        assert_eq!(
            (old.id, old.amount, old.date, old.year),
            (new.id, new.amount, new.date, new.year)
        );
        assert!(new.section_id.is_some());
    }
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

    let flow = editor(&mut db, 2030);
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
fn a_part_that_took_away_from_growth_has_no_share() {
    let mut db = Db::open_in_memory().unwrap();
    let year = |y, close, saved| input(y, &[("at_close", close), ("savings_growth", saved)]);
    add(&mut db, year(2028, "100000", "0"));
    // Growth 30000: 20000 saved, 10000 invested.
    add(&mut db, year(2029, "130000", "20000"));
    // Growth 10000: 20000 saved, investments lost 10000.
    add(&mut db, year(2030, "140000", "20000"));
    let years = screen(&db).charts.years;
    let shares: Vec<_> = years
        .iter()
        .map(|y| (y.savings_share.as_deref(), y.investment_share.as_deref()))
        .collect();
    assert_eq!(
        shares,
        [
            (None, None),
            (Some("67%"), Some("33%")),
            (Some("100%"), None)
        ]
    );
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
    let found = income_lines_screen(&db, None, date("2031-01-01")).unwrap();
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
    let shares: Vec<&str> = flow.boxes.iter().map(|b| b.percent.as_str()).collect();
    assert_eq!(shares, ["100%", "100%", "39.8%", "39.8%", "60.2%"]);

    usd_rate_on(&mut db, "2030-01-01", dec!(2));
    let found = income_lines_screen(&db, None, date("2031-01-01")).unwrap();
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
    let opened = editor(&mut db, 2030);
    assert_eq!(opened.lines.len(), 1);
    assert_eq!(opened.lines[0].amount, "");
    assert!(lines(&db).unwrap().is_empty());
    assert!(opened.totals.iter().all(|t| t.text.is_empty()));
    // A category with rows can't be deleted from under them.
    assert!(delete_income_category(&mut db, &row.category_id).is_err());

    // The next year copies it, blank, with the year in its note moved on.
    let from = section_of(&mut db, 2030);
    let id = new_income_section(&mut db, &year_input(2031), Some(&from), date(TODAY)).unwrap();
    let next = open(&db, &id);
    assert_eq!(next.lines.len(), 1);
    assert_eq!(next.lines[0].note, "2031 tax return");
    assert_eq!(next.lines[0].source, "Example Employer");

    let mut filled = opened.lines.clone();
    filled[0].amount = "0".into();
    save(&mut db, 2030, &filled, &opened.lines);
    let stored = lines(&db).unwrap();
    assert_eq!(stored.len(), 1);
    assert_eq!(stored[0].amount, dec!(0));
    assert_eq!(editor(&mut db, 2030).lines[0].id, opened.lines[0].id);
    assert_eq!(editor(&mut db, 2030).lines[0].amount, "0");

    // Emptied again, it stays; without its description it goes.
    let shown = editor(&mut db, 2030).lines;
    let mut emptied = shown.clone();
    emptied[0].amount = String::new();
    save(&mut db, 2030, &emptied, &shown);
    assert_eq!(editor(&mut db, 2030).lines.len(), 1);
    let shown = editor(&mut db, 2030).lines;
    let mut gone = shown.clone();
    gone[0].source = String::new();
    gone[0].note = String::new();
    save(&mut db, 2030, &gone, &shown);
    assert!(editor(&mut db, 2030).lines.is_empty());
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
    let shown = editor(&mut db, 2030).lines;
    assert_eq!(shown[0].from, "2030-01-01");
    let mut edited = shown.clone();
    edited[0].whole_year = false;
    edited[0].date = "2030-03-31".into();
    save(&mut db, 2030, &edited, &shown);
    let now = &editor(&mut db, 2030).lines[0];
    assert_eq!(
        (now.from.as_str(), now.date.as_str()),
        ("2030-01-01", "2030-03-31")
    );
}

#[test]
fn a_file_is_refused_where_its_lines_would_not_count() {
    let mut db = Db::open_in_memory().unwrap();
    let quarter = period("2029-Q1", "2029-01-01", "2029-03-31");
    new_income_section(&mut db, &quarter, None, date(TODAY)).unwrap();
    let refused = newt_core::income_import::plan_income(&db, LINES).unwrap_err();
    assert!(refused.to_string().contains("2029-Q1"));
}

/// An account of the starting type `kind`, with balances on the dates given.
fn bank_account(db: &mut Db, name: &str, kind: &str, balances: &[(&str, i64)]) {
    let types = db.account_types().unwrap();
    let kind = types.iter().find(|t| t.name == kind).unwrap();
    let account = Account::new(name, kind.id, Currency::CAD);
    db.write(|w| {
        w.create_account(&account)?;
        for &(on, amount) in balances {
            let value = newt_core::Money::new(amount.into(), Currency::CAD);
            let parts = vec![EntryPart::new(kind.default_part_kind, value)];
            w.save_entry(&Entry::new(&account, date(on), parts))?;
        }
        Ok(())
    })
    .unwrap();
}

fn flow_screen(db: &Db) -> newt_core::screens::IncomeLinesScreen {
    income_lines_screen(db, None, date("2031-06-15")).unwrap()
}

fn working(db: &Db) -> Vec<(String, String)> {
    let bank = flow_screen(db).bank.unwrap();
    bank.rows.into_iter().map(|r| (r.label, r.text)).collect()
}

fn pairs(rows: &[(&str, &str)]) -> Vec<(String, String)> {
    rows.iter()
        .map(|&(label, text)| (label.to_string(), text.to_string()))
        .collect()
}

#[test]
fn the_money_flow_explains_what_is_left_over_by_the_change_in_bank_balances() {
    let mut db = Db::open_in_memory().unwrap();
    let salary = line(&mut db, 2030, "Salary", "1000");
    add_line(&mut db, &salary);
    let food = line(&mut db, 2030, "Food", "400");
    add_line(&mut db, &food);

    // No checking or card account: one leftover box, and it says why.
    let found = flow_screen(&db);
    let bank = found.bank.unwrap();
    assert!(bank.rows.is_empty());
    assert!(bank.note.unwrap().starts_with("No checking"));
    assert!(
        found
            .flow
            .unwrap()
            .boxes
            .iter()
            .any(|b| b.name == "Left over")
    );

    let chequing = [("2029-12-31", 2000), ("2031-01-05", 2900)];
    bank_account(&mut db, "Example Chequing", "Cash", &chequing);
    // Owing more is a fall; savings don't count.
    let card = [("2029-12-20", 100), ("2030-12-30", 150)];
    bank_account(&mut db, "Example Card", "Credit card", &card);
    let savings = [("2029-12-31", 5000), ("2030-12-31", 9000)];
    bank_account(&mut db, "Example Savings", "Cash", &savings);

    assert_eq!(
        working(&db),
        pairs(&[
            ("Bank and card balances went up", "850"),
            ("Small differences", "-250"),
            ("Total left over", "600"),
        ])
    );
    let bank = flow_screen(&db).bank.unwrap();
    assert_eq!(
        bank.basis.as_deref(),
        Some("From balances dated 2029-12-20 to 2031-01-05.")
    );
    assert_eq!(bank.accounts.len(), 2);

    // A refund of the year before explains part of the rise.
    let id = section_of(&mut db, 2030);
    let shown = bank.form;
    let mut typed = shown.clone();
    typed.refund = "300".into();
    save_income_bank(&mut db, &id, &typed, &shown).unwrap();
    assert_eq!(
        working(&db),
        pairs(&[
            ("Bank and card balances went up", "850"),
            ("Less last year's refund, received this year", "-300"),
            ("Kept from 2030 income", "550"),
            ("Small differences", "50"),
            ("Total left over", "600"),
        ])
    );
    let flow = flow_screen(&db).flow.unwrap();
    let ends: Vec<(&str, &str)> = flow
        .boxes
        .iter()
        .filter(|b| b.tone == "balance")
        .map(|b| (b.name.as_str(), b.text.as_str()))
        .collect();
    assert_eq!(
        ends,
        [
            ("Change in bank balance", "550"),
            ("Small differences", "50")
        ]
    );

    // A typed change wins over the balances, and an old form is refused.
    let mut again = typed.clone();
    again.change = "-100".into();
    assert!(save_income_bank(&mut db, &id, &again, &shown).is_err());
    save_income_bank(&mut db, &id, &again, &typed).unwrap();
    assert_eq!(
        working(&db),
        pairs(&[
            ("Bank and card balances went down", "-100"),
            ("Less last year's refund, received this year", "-300"),
            ("Taken from the bank in 2030", "-400"),
            ("Small differences", "1,000"),
            ("Total left over", "600"),
        ])
    );
    let bank = flow_screen(&db).bank.unwrap();
    assert!(bank.accounts.is_empty());
    assert_eq!(bank.basis.as_deref(), Some("Typed by you."));

    // Renaming or editing the section keeps what is typed.
    let was = editor(&mut db, 2030);
    let section = was.section.unwrap();
    let mut renamed = section.clone();
    renamed.name = "2030 all".into();
    save_income_section_lines(
        &mut db,
        &renamed,
        &section,
        &was.lines,
        &was.lines,
        date(TODAY),
    )
    .unwrap();
    assert_eq!(flow_screen(&db).bank.unwrap().form.change, "-100");

    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("all.json");
    write_json(&db, &path, chrono::Utc::now()).unwrap();
    let text = std::fs::read_to_string(path).unwrap();
    assert!(text.contains("refund_received"));
}

#[test]
fn a_missing_balance_leaves_the_change_unknown_and_names_the_account() {
    let mut db = Db::open_in_memory().unwrap();
    let salary = line(&mut db, 2030, "Salary", "1000");
    add_line(&mut db, &salary);
    bank_account(&mut db, "Example Checking", "Cash", &[("2030-08-01", 10)]);
    let bank = flow_screen(&db).bank.unwrap();
    assert!(bank.rows.is_empty());
    assert_eq!(
        bank.note.as_deref(),
        Some("No balance near the start or end of 2030 for Example Checking.")
    );
}

#[test]
fn rental_cash_is_not_counted_as_unexplained_and_usd_balances_ask_for_the_rate() {
    let mut db = Db::open_in_memory().unwrap();
    for (name, amount) in [("Salary", "1000"), ("Rent", "200")] {
        let line = line(&mut db, 2030, name, amount);
        add_line(&mut db, &line);
    }
    let balances = [("2029-12-31", 0), ("2030-12-31", 1200)];
    bank_account(&mut db, "Example Chequing", "Cash", &balances);
    assert_eq!(
        working(&db),
        pairs(&[
            ("Bank and card balances went up", "1,200"),
            ("Less rental cash, counted under Rental", "-200"),
            ("Kept from 2030 income", "1,000"),
            ("Small differences", "0"),
            ("Total left over", "1,000"),
        ])
    );

    let wanted = |db: &Db| years_needing_average(db, date(TODAY), Currency::CAD).unwrap();
    assert!(wanted(&db).is_empty());
    let id = section_of(&mut db, 2030);
    let shown = flow_screen(&db).bank.unwrap().form;
    let mut typed = shown.clone();
    typed.refund = "10".into();
    typed.refund_currency = "USD".into();
    save_income_bank(&mut db, &id, &typed, &shown).unwrap();
    assert_eq!(wanted(&db), [2030]);
}

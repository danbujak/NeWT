//! Series plotted on the Projection chart (spec 033).

use chrono::NaiveDate;
use newt_core::screens::{self, PlanInput, PointInput, ProjectionScreen, SeriesCard, SeriesInput};
use newt_core::{Db, db::SCHEMA_VERSION};

fn today() -> NaiveDate {
    "2026-06-30".parse().unwrap()
}

fn point(date: &str, value: &str) -> PointInput {
    PointInput {
        id: String::new(),
        date: date.to_string(),
        value: value.to_string(),
    }
}

fn series(name: &str, points: Vec<PointInput>) -> SeriesInput {
    SeriesInput {
        id: String::new(),
        name: name.to_string(),
        points,
        plan: None,
    }
}

fn add(db: &mut Db, input: &SeriesInput) {
    screens::save_series(db, input, &SeriesInput::default(), "CAD").unwrap();
}

fn screen(db: &Db, range: &str) -> ProjectionScreen {
    screens::projection_screen(db, range, None, today()).unwrap()
}

fn cards(db: &Db) -> Vec<SeriesCard> {
    screens::series_screen(db, today()).unwrap().series
}

#[test]
fn a_series_is_listed_and_drawn_to_its_last_point() {
    let mut db = Db::open_in_memory().unwrap();
    let typed = vec![
        point("2024-01-01", "2,000"),
        point("2020-01-01", "$1,000"),
        point("", ""),
    ];
    add(&mut db, &series("Baseline", typed));

    let shown = screen(&db, "5");
    let card = &cards(&db)[0];
    assert_eq!(
        (card.name.as_str(), card.summary.as_str()),
        ("Baseline", "2 typed points")
    );
    let dates: Vec<&str> = card.rows.iter().map(|r| r.date.as_str()).collect();
    assert_eq!(dates, ["2024-01-01", "2020-01-01"]);

    let chart = shown.chart.unwrap();
    // Five years back, so the line is cut at the edge; it ends at its last point.
    assert_eq!(chart.from, "2021-06-30");
    let line = &chart.series[0].points;
    assert_eq!(line.len(), 2);
    assert!(!line[0].typed);
    assert_eq!(line[0].date, "2021-06-30");
    assert_eq!(line[1].date, "2024-01-01");
    assert!(line[1].typed);
    assert_eq!(chart.top.as_deref(), Some("2000"));
}

#[test]
fn a_series_can_be_edited_switched_off_and_deleted() {
    let mut db = Db::open_in_memory().unwrap();
    add(
        &mut db,
        &series(
            "Baseline",
            vec![point("2024-01-01", "1000"), point("2025-01-01", "2000")],
        ),
    );
    let form = cards(&db)[0].form.clone();

    let mut edit = form.clone();
    edit.name = "Stretch".to_string();
    edit.points.remove(0);
    edit.points[0].value = "2500".to_string();
    edit.points.push(point("2026-01-01", "3000"));
    screens::save_series(&mut db, &edit, &form, "CAD").unwrap();
    let card = cards(&db)[0].clone();
    assert_eq!(card.name, "Stretch");
    assert_eq!(card.form.points.len(), 2);
    assert_eq!(card.form.points[0].value, "2,500");
    assert_eq!(card.form.points[0].id, form.points[1].id);

    screens::show_line(&mut db, &card.id, false).unwrap();
    let off = screen(&db, "5");
    let chart = off.chart.unwrap();
    assert!(!chart.legend.last().unwrap().shown);
    assert!(chart.series.is_empty());
    screens::show_line(&mut db, &card.id, true).unwrap();
    assert_eq!(screen(&db, "5").chart.unwrap().series.len(), 1);

    screens::delete_series(&mut db, &card.id).unwrap();
    assert!(cards(&db).is_empty());
}

#[test]
fn refuses_bad_input() {
    let mut db = Db::open_in_memory().unwrap();
    let refused = |db: &mut Db, input: &SeriesInput| {
        screens::save_series(db, input, &SeriesInput::default(), "CAD")
            .unwrap_err()
            .field
    };
    let cases = [
        (series(" ", vec![]), "name"),
        (series("A", vec![point("soon", "1")]), "points.0.date"),
        (series("A", vec![point("2024-01-01", "")]), "points.0.value"),
        (
            series(
                "A",
                vec![point("2024-01-01", "1"), point("2024-01-01", "2")],
            ),
            "points.1.date",
        ),
    ];
    for (input, field) in cases {
        assert_eq!(refused(&mut db, &input).as_deref(), Some(field));
    }
    assert!(cards(&db).is_empty());
}

#[test]
fn a_usd_value_stays_as_typed() {
    let mut db = Db::open_in_memory().unwrap();
    let input = series("Baseline", vec![point("2024-01-01", "1000")]);
    screens::save_series(&mut db, &input, &SeriesInput::default(), "USD").unwrap();
    screens::set_dashboard_currency(&mut db, "USD").unwrap();
    assert_eq!(cards(&db)[0].form.points[0].value, "1,000");

    // With no rate, the CAD view says so and leaves the point out.
    screens::set_dashboard_currency(&mut db, "CAD").unwrap();
    let cad = screen(&db, "5");
    assert!(cards(&db)[0].rows[0].value.is_none());
    assert!(cad.note.is_some());
    assert_eq!(db.schema_version().unwrap(), SCHEMA_VERSION);
}

fn calculated(name: &str, start: &str, amount: &str, raise: &str) -> SeriesInput {
    SeriesInput {
        plan: Some(PlanInput {
            start: start.to_string(),
            amount: amount.to_string(),
            saving: "100".to_string(),
            growth: "10%".to_string(),
            raise: raise.to_string(),
        }),
        ..series(name, vec![])
    }
}

#[test]
fn a_calculated_series_is_carried_forward_a_year_at_a_time() {
    let mut db = Db::open_in_memory().unwrap();
    add(&mut db, &calculated("Plan", "2025-01-01", "$1,000", ""));
    add(&mut db, &calculated("Rising", "2025-01-01", "1,000", "50"));

    let found = cards(&db);
    assert_eq!(
        found[0].summary,
        "From 2025-01-01 with $1,000 · $100 a year · 10% growth"
    );
    assert_eq!(
        found[1].summary,
        "From 2025-01-01 with $1,000 · $100 a year, up 50% yearly · 10% growth"
    );
    // The formula stands for the values: none are listed, only drawn.
    assert!(found.iter().all(|card| card.rows.is_empty()));

    let chart = screen(&db, "5").chart.unwrap();
    let value = |n: usize, date: &str| {
        let points = &chart.series[n].points;
        points
            .iter()
            .find(|p| p.date == date)
            .unwrap()
            .value
            .amount
            .clone()
    };
    assert_eq!(value(0, "2027-01-01"), "1420");
    assert_eq!(value(1, "2027-01-01"), "1470");
    let line = &chart.series[0].points;
    assert_eq!(line[0].date, "2025-01-01");
    assert_eq!(line.last().unwrap().date, chart.to);
    assert!(line.iter().all(|p| !p.typed));
}

#[test]
fn a_calculated_series_can_be_edited_and_refuses_bad_fields() {
    let mut db = Db::open_in_memory().unwrap();
    add(&mut db, &calculated("Plan", "2025-01-01", "1000", ""));
    let form = cards(&db)[0].form.clone();
    let mut edit = form.clone();
    edit.plan.as_mut().unwrap().raise = "5".to_string();
    screens::save_series(&mut db, &edit, &form, "CAD").unwrap();
    assert_eq!(cards(&db)[0].form, edit);

    for (field, change) in [
        ("plan.start", 0),
        ("plan.amount", 1),
        ("plan.growth", 2),
        ("plan.raise", 3),
    ] {
        let mut bad = edit.clone();
        let plan = bad.plan.as_mut().unwrap();
        match change {
            0 => plan.start = "soon".to_string(),
            1 => plan.amount = String::new(),
            2 => plan.growth = "101".to_string(),
            _ => plan.raise = "lots".to_string(),
        }
        let error = screens::save_series(&mut db, &bad, &edit, "CAD").unwrap_err();
        assert_eq!(error.field.as_deref(), Some(field));
    }
}

#[test]
fn a_calculated_series_keeps_the_currency_it_was_typed_in() {
    let mut db = Db::open_in_memory().unwrap();
    screens::save_series(
        &mut db,
        &calculated("Plan", "2025-01-01", "1000", ""),
        &SeriesInput::default(),
        "USD",
    )
    .unwrap();
    screens::set_dashboard_currency(&mut db, "USD").unwrap();
    assert_eq!(cards(&db)[0].form.plan.as_ref().unwrap().amount, "1,000");
    screens::set_dashboard_currency(&mut db, "CAD").unwrap();
    let screen = screens::series_screen(&db, today()).unwrap();
    assert!(screen.note.is_some());
    assert!(screen.series[0].summary.contains("with USD $1,000"));
}

#[test]
fn the_charts_own_lines_can_be_switched_off() {
    let mut db = Db::open_in_memory().unwrap();
    assert!(screens::show_line(&mut db, "nonsense", false).is_err());
    screens::show_line(&mut db, "coast", false).unwrap();
    let chart = screen(&db, "5").chart.unwrap();
    assert!(chart.coast.is_empty() && !chart.saving.is_empty());
    assert!(
        !chart
            .legend
            .iter()
            .find(|l| l.key == "coast")
            .unwrap()
            .shown
    );
}

#[test]
fn a_target_alone_still_scales_the_chart() {
    let mut db = Db::open_in_memory().unwrap();
    for key in ["actual", "saving", "coast"] {
        screens::show_line(&mut db, key, false).unwrap();
    }
    let input = screens::ProjectionInput {
        target: "5000".into(),
        growth: "6".into(),
        ..Default::default()
    };
    let chart = screens::projection_screen(&db, "5", Some(&input), today())
        .unwrap()
        .chart
        .unwrap();
    assert_eq!(chart.top.as_deref(), Some("5000"));
}

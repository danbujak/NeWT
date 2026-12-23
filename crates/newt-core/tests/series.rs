//! Series plotted on the Projection chart (spec 033).

use chrono::NaiveDate;
use newt_core::screens::{self, PointInput, ProjectionScreen, SeriesInput};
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
    }
}

fn add(db: &mut Db, input: &SeriesInput) {
    screens::save_series(db, input, &SeriesInput::default(), "CAD").unwrap();
}

fn screen(db: &Db, range: &str) -> ProjectionScreen {
    screens::projection_screen(db, range, None, today()).unwrap()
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
    let card = &shown.series[0];
    assert_eq!((card.name.as_str(), card.shown), ("Baseline", true));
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
    let form = screen(&db, "5").series[0].form.clone();

    let mut edit = form.clone();
    edit.name = "Stretch".to_string();
    edit.points.remove(0);
    edit.points[0].value = "2500".to_string();
    edit.points.push(point("2026-01-01", "3000"));
    screens::save_series(&mut db, &edit, &form, "CAD").unwrap();
    let card = screen(&db, "5").series[0].clone();
    assert_eq!(card.name, "Stretch");
    assert_eq!(card.form.points.len(), 2);
    assert_eq!(card.form.points[0].value, "2,500");
    assert_eq!(card.form.points[0].id, form.points[1].id);

    screens::show_series(&mut db, &card.id, false).unwrap();
    let off = screen(&db, "5");
    assert!(!off.series[0].shown);
    assert!(off.chart.unwrap().series.is_empty());
    screens::show_series(&mut db, &card.id, true).unwrap();
    assert_eq!(screen(&db, "5").chart.unwrap().series.len(), 1);

    screens::delete_series(&mut db, &card.id).unwrap();
    assert!(screen(&db, "5").series.is_empty());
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
    assert!(screen(&db, "5").series.is_empty());
}

#[test]
fn a_usd_value_stays_as_typed() {
    let mut db = Db::open_in_memory().unwrap();
    let input = series("Baseline", vec![point("2024-01-01", "1000")]);
    screens::save_series(&mut db, &input, &SeriesInput::default(), "USD").unwrap();
    screens::set_dashboard_currency(&mut db, "USD").unwrap();
    assert_eq!(screen(&db, "5").series[0].form.points[0].value, "1,000");

    // With no rate, the CAD view says so and leaves the point out.
    screens::set_dashboard_currency(&mut db, "CAD").unwrap();
    let cad = screen(&db, "5");
    assert!(cad.series[0].rows[0].value.is_none());
    assert!(cad.note.is_some());
    assert_eq!(db.schema_version().unwrap(), SCHEMA_VERSION);
}

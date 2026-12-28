//! The Projection screen (spec 030), with made-up data.

use chrono::NaiveDate;
use newt_core::goals::GoalSet;
use newt_core::model::*;
use newt_core::screens::{self, ProjectionInput};
use newt_core::{Currency, Db, Decimal, Money, Queries};

fn day(text: &str) -> NaiveDate {
    text.parse().unwrap()
}

fn dec(text: &str) -> Decimal {
    text.parse().unwrap()
}

/// One cash account: 1,000 in 2025, 2,000 in 2026.
fn fixture() -> Db {
    let mut db = Db::open_in_memory().unwrap();
    let cash = db
        .account_types()
        .unwrap()
        .into_iter()
        .find(|t| t.name == "Cash")
        .unwrap()
        .id;
    let account = Account::new("Savings", cash, Currency::CAD);
    db.write(|w| {
        w.create_account(&account)?;
        for (date, amount) in [("2025-03-01", "1000"), ("2026-03-01", "2000")] {
            let part = EntryPart::new(PartKind::Cash, Money::new(dec(amount), Currency::CAD));
            w.save_entry(&Entry::new(&account, day(date), vec![part]))?;
        }
        Ok(())
    })
    .unwrap();
    db
}

fn typed() -> ProjectionInput {
    ProjectionInput {
        target: "$3,000".into(),
        saving: "500".into(),
        growth: "10%".into(),
        birth_year: "1990".into(),
    }
}

/// Saves as a screen just loaded would.
fn save(db: &mut Db, input: &ProjectionInput, currency: &str) -> screens::ScreenResult<()> {
    let before = screens::projection_screen(db, "5", None, day(TODAY))
        .unwrap()
        .input;
    screens::save_projection(db, input, &before, currency, day(TODAY))
}

const TODAY: &str = "2026-06-01";

#[test]
fn nothing_set_shows_history_and_growth_of_six_percent() {
    let db = fixture();
    let s = screens::projection_screen(&db, "5", None, day(TODAY)).unwrap();
    assert_eq!(s.input.growth, "6");
    assert_eq!(s.input.target, "");
    assert_eq!(s.reach_saving, None);
    assert_eq!(s.reach_trend, None);
    assert_eq!(s.today_value.unwrap().amount, "2000");
    let chart = s.chart.unwrap();
    assert_eq!(chart.birth_year, None);
    assert_eq!(chart.actual.len(), 3);
    assert_eq!(chart.coast[1].value.amount, "2120");
    assert!(chart.series.is_empty() && chart.target.is_none());
}

#[test]
fn actual_skips_balances_entered_between_snapshots() {
    let mut db = fixture();
    db.write(|w| {
        let account = w.accounts()?.remove(0);
        for date in ["2025-03-01", "2026-03-01"] {
            w.create_checkin(&Checkin::new(day(date)))?;
        }
        let part = EntryPart::new(PartKind::Cash, Money::new(dec("10"), Currency::CAD));
        w.save_entry(&Entry::new(&account, day("2026-05-01"), vec![part]))?;
        Ok(())
    })
    .unwrap();
    let s = screens::projection_screen(&db, "5", None, day(TODAY)).unwrap();
    let actual = s.chart.unwrap().actual;
    let dates: Vec<&str> = actual.iter().map(|p| p.date.as_str()).collect();
    assert_eq!(dates, ["2025-03-01", "2026-03-01", TODAY]);
}

#[test]
fn typed_fields_are_previewed_without_saving_then_saved() {
    let mut db = fixture();
    let s = screens::projection_screen(&db, "5", Some(&typed()), day(TODAY)).unwrap();
    // 2000 -> 2700 -> 3470 with saving; 2000 -> ... -> 3221.02 in 5 years without.
    assert_eq!(s.reach_saving.as_deref(), Some("2028 · age 38"));
    assert_eq!(s.reach_coast.as_deref(), Some("2031 · age 41"));
    assert_eq!(s.chart.as_ref().unwrap().birth_year, Some(1990));
    // History rises about 1000 a year: 2000 -> 3000.
    assert_eq!(s.reach_trend.as_deref(), Some("2027 · age 37"));
    assert_eq!(screens::projection_input(&db).unwrap().target, "");

    save(&mut db, &typed(), "CAD").unwrap();
    let stored = screens::projection_input(&db).unwrap();
    assert_eq!(stored.target, "3,000");
    assert_eq!(stored.growth, "10");
    assert_eq!(db.setting("projection_growth").unwrap().unwrap(), "0.1");
}

#[test]
fn milestones_are_drawn() {
    let mut db = fixture();
    let mut goal = GoalSet::new("2026-12-31".parse().unwrap());
    goal.net_worth_target = Some(dec("2500"));
    db.write(|w| w.save_goal_set(&goal)).unwrap();
    let input = ProjectionInput {
        target: "10000000".into(),
        ..typed()
    };
    let chart = screens::projection_screen(&db, "3", Some(&input), day(TODAY))
        .unwrap()
        .chart
        .unwrap();
    assert_eq!(chart.goals[0].date, "2026-12-31");
    assert_eq!(chart.to, "2029-06-01");
    assert!(chart.target_above);
    let names: Vec<&str> = chart.legend.iter().map(|l| l.name.as_str()).collect();
    assert_eq!(
        names,
        ["Actual", "Trend", "Still saving", "Coast", "Milestones"]
    );
}

#[test]
fn usd_view_converts_at_the_latest_rate() {
    let mut db = fixture();
    screens::set_dashboard_currency(&mut db, "USD").unwrap();
    let s = screens::projection_screen(&db, "5", None, day(TODAY)).unwrap();
    assert!(s.today_value.is_none());
    assert_eq!(
        s.note.as_deref(),
        Some("No CAD to USD rate on or before 2026-06-01.")
    );

    let rate = FxRate::new(
        day("2024-01-01"),
        Currency::USD,
        Currency::CAD,
        dec("1.25"),
        FxSource::Manual,
    );
    db.write(|w| w.save_fx_rate(&rate)).unwrap();
    save(&mut db, &typed(), "CAD").unwrap();
    let s = screens::projection_screen(&db, "5", None, day(TODAY)).unwrap();
    assert_eq!(s.today_value.unwrap().amount, "1600");
    assert_eq!(s.chart.unwrap().target.unwrap().amount, "2400");
}

#[test]
fn refused_values_name_their_field() {
    let mut db = fixture();
    for (field, input) in [
        (
            "target",
            ProjectionInput {
                target: "0".into(),
                ..typed()
            },
        ),
        (
            "saving",
            ProjectionInput {
                saving: "lots".into(),
                ..typed()
            },
        ),
        (
            "growth",
            ProjectionInput {
                growth: "101".into(),
                ..typed()
            },
        ),
    ] {
        let error = save(&mut db, &input, "CAD").unwrap_err();
        assert_eq!(error.field.as_deref(), Some(field));
    }
    // The other fields were saved all the same.
    let stored = screens::projection_input(&db).unwrap();
    assert_eq!(
        (stored.target.as_str(), stored.saving.as_str()),
        ("3,000", "500")
    );
}

#[test]
fn small_and_fine_amounts_read_back_exactly() {
    let mut db = fixture();
    let input = ProjectionInput {
        target: "0.001".into(),
        saving: "1234.567".into(),
        ..typed()
    };
    save(&mut db, &input, "CAD").unwrap();
    let stored = screens::projection_input(&db).unwrap();
    assert_eq!(stored.target, "0.001");
    assert_eq!(stored.saving, "1,234.567");
    screens::projection_screen(&db, "5", None, day(TODAY)).unwrap();
}

#[test]
fn the_range_sets_the_years_ahead() {
    let db = fixture();
    for (range, to, points) in [("1", "2027-06-01", 2), ("20", "2046-06-01", 21)] {
        let chart = screens::projection_screen(&db, range, None, day(TODAY))
            .unwrap()
            .chart
            .unwrap();
        assert_eq!((chart.to.as_str(), chart.coast.len()), (to, points));
    }
    assert!(screens::projection_screen(&db, "7", None, day(TODAY)).is_err());
}

fn usd_rate(db: &mut Db, date: &str, rate: &str) {
    db.write(|w| {
        w.save_fx_rate(&FxRate::new(
            day(date),
            Currency::USD,
            Currency::CAD,
            dec(rate),
            FxSource::Manual,
        ))
    })
    .unwrap();
}

#[test]
fn a_figure_typed_in_usd_stays_that_amount_and_switching_changes_nothing() {
    let mut db = fixture();
    usd_rate(&mut db, "2025-01-01", "1.25");
    save(&mut db, &typed(), "CAD").unwrap();
    screens::set_dashboard_currency(&mut db, "USD").unwrap();
    let s = screens::projection_screen(&db, "5", None, day(TODAY)).unwrap();
    assert_eq!(
        (s.input.target.as_str(), s.input.saving.as_str()),
        ("2,400", "400")
    );

    // Sent back as shown, the CAD figures stay CAD.
    let mut input = s.input.clone();
    save(&mut db, &input, "USD").unwrap();
    assert_eq!(db.setting("projection_target").unwrap().unwrap(), "3000");

    input.target = "5,000".into();
    save(&mut db, &input, "USD").unwrap();
    assert_eq!(
        db.setting("projection_target").unwrap().unwrap(),
        "USD 5000"
    );
    assert_eq!(db.setting("projection_saving").unwrap().unwrap(), "500");

    usd_rate(&mut db, "2026-05-01", "1.6");

    // A rate that arrives while the screen is open rewrites nothing.
    let stale = input.clone();
    screens::save_projection(&mut db, &stale, &stale, "USD", day(TODAY)).unwrap();
    assert_eq!(db.setting("projection_saving").unwrap().unwrap(), "500");
    let s = screens::projection_screen(&db, "5", None, day(TODAY)).unwrap();
    assert_eq!(s.input.target, "5,000");
    assert_eq!(s.chart.unwrap().target.unwrap().amount, "5000");
    screens::set_dashboard_currency(&mut db, "CAD").unwrap();
    let s = screens::projection_screen(&db, "5", None, day(TODAY)).unwrap();
    assert_eq!(
        (s.input.target.as_str(), s.input.saving.as_str()),
        ("8,000", "500")
    );
}

#[test]
fn today_without_figures_is_not_history_for_the_trend() {
    let db = fixture();
    // A year on from today, which holds the saving read from history.
    let next_year = |today: &str| {
        screens::projection_screen(&db, "5", None, day(today))
            .unwrap()
            .chart
            .unwrap()
            .trend
            .get(1)
            .map(|p| p.value.amount.clone())
    };
    assert!(next_year("2026-06-01").is_some());
    assert_eq!(next_year("2026-06-01"), next_year("2027-02-20"));
    // One entry, more than a year old: nothing to read a saving from.
    assert_eq!(next_year("2025-06-15"), None);
}

#[test]
fn a_close_up_chart_still_looks_back_three_years() {
    let db = fixture();
    let chart = screens::projection_screen(&db, "1", None, day(TODAY))
        .unwrap()
        .chart
        .unwrap();
    assert_eq!(chart.trend.len(), 2);
    // The older entry is fitted but not drawn.
    assert!(chart.actual.iter().all(|p| p.date.as_str() >= "2025-06-01"));
    assert!(chart.legend.iter().any(|l| l.key == "trend"));
}

#[test]
fn the_trend_starts_at_today_and_stays_when_actual_is_off() {
    let mut db = fixture();
    screens::show_line(&mut db, "actual", false).unwrap();
    let chart = screens::projection_screen(&db, "5", None, day(TODAY))
        .unwrap()
        .chart
        .unwrap();
    assert!(chart.actual.is_empty());
    assert_eq!(chart.trend.len(), 6);
    assert_eq!(chart.trend[0].date, TODAY);
    assert_eq!(chart.trend[0].value.amount, "2000");

    screens::show_line(&mut db, "trend", false).unwrap();
    let chart = screens::projection_screen(&db, "5", None, day(TODAY))
        .unwrap()
        .chart
        .unwrap();
    assert!(chart.trend.is_empty());
    assert!(chart.legend.iter().any(|l| l.key == "trend" && !l.shown));
}

#[test]
fn the_trend_reaches_a_target_past_the_end_of_the_chart() {
    let db = fixture();
    let input = ProjectionInput {
        target: "10000".into(),
        ..typed()
    };
    let s = screens::projection_screen(&db, "1", Some(&input), day(TODAY)).unwrap();
    let chart = s.chart.unwrap();
    assert_eq!(chart.trend.len(), 2);
    let reached: i32 = s.reach_trend.unwrap()[..4].parse().unwrap();
    assert!(reached > 2027);

    // Under a year of history there is no trend to follow.
    let s = screens::projection_screen(&db, "5", Some(&input), day("2025-06-01")).unwrap();
    assert_eq!(s.reach_trend.as_deref(), Some("Under a year of history"));
}

#[test]
fn nothing_typed_moves_the_trend() {
    let db = fixture();
    let read = |growth: &str, saving: &str| {
        let input = ProjectionInput {
            growth: growth.into(),
            saving: saving.into(),
            ..typed()
        };
        let s = screens::projection_screen(&db, "5", Some(&input), day(TODAY)).unwrap();
        (s.reach_trend, s.chart.unwrap().trend)
    };
    assert_eq!(read("10", "500"), read("0", "90000"));
}

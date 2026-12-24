//! Spec 011: the dashboard and the account chart. All data is made up.
//!
//! Fixture (all CAD except Brokerage), rates 1 USD = 1.25 CAD on 2024-01-01
//! and 1.30 CAD on 2025-01-01; check-ins on 2024-01-01, 2025-01-01 and
//! 2026-06-01; today is 2026-12-20.
//!
//! | Account | Type | Entries |
//! | Chequing | Cash | 2024-01-01: 1,000; 2025-01-01: 2,000; 2026-06-01: 3,000 |
//! | Brokerage (USD) | Investment | 2024-01-01: 1,000; 2025-01-01: 2,000 |
//! | 12 Main St. | Property | 2024-01-01: 500,000, 50% yours, book 400,000 |
//! | Mortgage | Mortgage | 2024-01-01: 300,000, 50% yours |
//!
//! Net worth in CAD: 2024-01-01 is 1,000 + 1,000 × 1.25 + 250,000 − 150,000
//! = 102,250. 2025-01-01 is 2,000 + 2,000 × 1.30 + 100,000 = 104,600.
//! 2026-06-01 and today (the 2025 rate carries forward) are 3,000 + 2,600 +
//! 100,000 = 105,600.

mod support;

use newt_core::calc::AllocationClass;
use newt_core::model::*;
use newt_core::screens::*;
use newt_core::{Currency, Db, Ledger, Money, Ownership, Queries};
use rust_decimal::dec;
use support::fixture::*;

const TODAY_DATE: &str = "2026-12-20";

fn fx(date: &str, rate: rust_decimal::Decimal) -> FxRate {
    FxRate::new(
        d(date),
        Currency::USD,
        Currency::CAD,
        rate,
        FxSource::Import,
    )
}

fn build(rates: &[FxRate]) -> Db {
    let mut db = Db::open_in_memory().unwrap();
    let chequing = Account::new("Chequing", type_id(&db, "Cash"), Currency::CAD);
    let broker = Account::new("Brokerage", type_id(&db, "Investment"), Currency::USD);
    let house = Account::new("12 Main St.", type_id(&db, "Property"), Currency::CAD);
    let mortgage = Account::new("Mortgage", type_id(&db, "Mortgage"), Currency::CAD);
    db.write(|w| {
        for a in [&chequing, &broker, &house, &mortgage] {
            w.create_account(a)?;
        }
        for r in rates {
            w.save_fx_rate(r)?;
        }
        for date in ["2024-01-01", "2025-01-01", "2026-06-01"] {
            w.create_checkin(&Checkin::new(d(date)))?;
        }
        let mut save = |a: &Account, date: &str, kind: PartKind, money: Money| {
            w.save_entry(&Entry::new(a, d(date), vec![EntryPart::new(kind, money)]))
        };
        save(&chequing, "2024-01-01", PartKind::Cash, cad(dec!(1000)))?;
        save(&chequing, "2025-01-01", PartKind::Cash, cad(dec!(2000)))?;
        save(&chequing, "2026-06-01", PartKind::Cash, cad(dec!(3000)))?;
        save(&broker, "2024-01-01", PartKind::Invested, usd(dec!(1000)))?;
        save(&broker, "2025-01-01", PartKind::Invested, usd(dec!(2000)))?;
        let mut e = Entry::new(
            &house,
            d("2024-01-01"),
            vec![EntryPart::new(PartKind::Other, cad(dec!(500000)))],
        );
        e.ownership = Ownership::new(dec!(0.5)).unwrap();
        e.book_value = Some(dec!(400000));
        w.save_entry(&e)?;
        let mut e = Entry::new(
            &mortgage,
            d("2024-01-01"),
            vec![EntryPart::new(PartKind::Other, cad(dec!(300000)))],
        );
        e.ownership = Ownership::new(dec!(0.5)).unwrap();
        w.save_entry(&e)?;
        Ok(())
    })
    .unwrap();
    db
}

fn full() -> Db {
    build(&[fx("2024-01-01", dec!(1.25)), fx("2025-01-01", dec!(1.30))])
}

fn screen(db: &Db, range: &str, currency: &str) -> DashboardScreen {
    dashboard_screen(db, range, range, currency, d(TODAY_DATE)).unwrap()
}

fn dates(s: &DashboardScreen) -> Vec<&str> {
    s.chart.points.iter().map(|p| p.date.as_str()).collect()
}

#[test]
fn headline_figures_equal_the_ledger() {
    let db = full();
    let s = screen(&db, "all", "CAD");
    let ledger = Ledger::load(&db).unwrap();
    let today = ledger.net_worth(d(TODAY_DATE), Currency::CAD).unwrap();
    assert_eq!(s.net_worth, Some(Amount::new(today.net_worth)));
    assert_eq!(s.net_worth.as_ref().unwrap().text, "105,600.00");
    assert_eq!(s.last_snapshot.as_deref(), Some("2026-06-01"));
    // Nothing has changed since the last snapshot.
    assert_eq!(s.since_last_snapshot.as_ref().unwrap().text, "0.00");
    let row = ledger
        .growth(d(TODAY_DATE), Currency::CAD)
        .unwrap()
        .unwrap();
    let g = s.growth.unwrap();
    assert!(!g.unavailable);
    assert_eq!(g.date, "2026-06-01");
    // The figures are the ledger's, with the sign shown.
    let amounts = |a: &Option<Amount>| a.as_ref().map(|a| a.amount.clone());
    let ledger_amount = |m: Option<Money>| m.map(|m| Amount::new(m).amount);
    assert_eq!(
        amounts(&g.since_previous),
        ledger_amount(row.change_since_previous)
    );
    assert_eq!(g.since_previous.as_ref().unwrap().text, "+1,000.00");
    assert_eq!(g.over_year.as_ref().unwrap().text, "+1,000.00");
    assert_eq!(amounts(&g.per_month_2y), ledger_amount(row.avg_monthly_2y));
    assert_eq!(
        amounts(&g.per_month_all_time),
        ledger_amount(row.avg_monthly_since_start)
    );
    // 1,000 / 104,600 is about 1%.
    assert_eq!(s.title, "Your net worth is up 1% over the last year");
}

#[test]
fn since_the_last_snapshot_shows_movement_after_it() {
    let mut db = full();
    let chequing = db
        .accounts()
        .unwrap()
        .into_iter()
        .find(|a| a.name == "Chequing")
        .unwrap();
    db.write(|w| {
        w.save_entry(&Entry::new(
            &chequing,
            d("2026-08-01"),
            vec![EntryPart::new(PartKind::Cash, cad(dec!(5000)))],
        ))?;
        Ok(())
    })
    .unwrap();
    let s = screen(&db, "all", "CAD");
    assert_eq!(s.net_worth.as_ref().unwrap().text, "107,600.00");
    assert_eq!(s.since_last_snapshot.as_ref().unwrap().text, "+2,000.00");
}

// Today: Cash 3,000, Investment 2,600, Property 250,000, Mortgage -150,000.
// The mortgage comes off Property: 250,000 - 150,000. Ring total 105,600:
// shares 3,000 = 2.8%, 2,600 = 2.5%, 100,000 = 94.7%.
#[test]
fn composition_adds_up_and_only_positive_assets_are_in_the_ring() {
    let s = screen(&full(), "all", "CAD");
    let c = s.composition.unwrap();
    let rows: Vec<(&str, &str, Option<&str>, bool)> = c
        .rows
        .iter()
        .map(|r| {
            (
                r.type_name.as_str(),
                r.value.text.as_str(),
                r.share.as_deref(),
                r.in_ring,
            )
        })
        .collect();
    assert_eq!(
        rows,
        [
            ("Cash", "3,000.00", Some("3%"), true),
            ("Investment", "2,600.00", Some("2%"), true),
            ("Property", "100,000.00", Some("95%"), true),
        ]
    );
    let less = c.rows[2].less_loans.as_ref().unwrap();
    assert_eq!(
        (less.assets.text.as_str(), less.owed.text.as_str()),
        ("250,000.00", "150,000.00")
    );
    assert_eq!(c.net_worth.text, "105,600.00");
    let sum: rust_decimal::Decimal = c
        .rows
        .iter()
        .map(|r| r.value.amount.parse::<rust_decimal::Decimal>().unwrap())
        .sum();
    assert_eq!(sum, dec!(105600));
}

#[test]
fn chart_points_are_snapshots_and_today() {
    let db = full();
    let all = screen(&db, "all", "CAD");
    assert_eq!(
        dates(&all),
        ["2024-01-01", "2025-01-01", "2026-06-01", TODAY_DATE]
    );
    let names: Vec<&str> = all.chart.types.iter().map(|t| t.name.as_str()).collect();
    assert_eq!(names, ["Cash", "Investment", "Property", "Mortgage"]);
    for p in &all.chart.points {
        let sum: rust_decimal::Decimal = p
            .by_type
            .iter()
            .map(|a| a.amount.parse::<rust_decimal::Decimal>().unwrap())
            .sum();
        assert_eq!(sum.to_string(), p.net_worth.amount);
    }
    assert_eq!(all.chart.points[0].net_worth.text, "102,250.00");
    assert_eq!(all.chart.points[1].net_worth.text, "104,600.00");
    // 1Y starts exactly a year before today, as of the snapshot before.
    let one = screen(&db, "1y", "CAD");
    assert_eq!(dates(&one), ["2025-12-20", "2026-06-01", TODAY_DATE]);
    assert_eq!(one.chart.points[0].net_worth.text, "104,600.00");
    // 3Y starts 2023-12-20, before the first entry, so nothing is inserted.
    let three = screen(&db, "3y", "CAD");
    assert_eq!(dates(&three), dates(&all)[..]);
}

/// Saves a chequing balance and, for each date asked, a snapshot.
fn chequing_history(balances: &[&str], snapshots: &[&str]) -> Db {
    let mut db = Db::open_in_memory().unwrap();
    let chequing = Account::new("Chequing", type_id(&db, "Cash"), Currency::CAD);
    db.write(|w| {
        w.create_account(&chequing)?;
        for date in snapshots {
            w.create_checkin(&Checkin::new(d(date)))?;
        }
        for date in balances {
            let part = EntryPart::new(PartKind::Cash, cad(dec!(1000)));
            w.save_entry(&Entry::new(&chequing, d(date), vec![part]))?;
        }
        Ok(())
    })
    .unwrap();
    db
}

#[test]
fn balances_entered_between_snapshots_make_no_points() {
    let db = chequing_history(
        &["2025-01-01", "2026-09-05", "2026-09-07", "2026-12-18"],
        &["2025-01-01", "2026-09-07"],
    );
    let s = screen(&db, "all", "CAD");
    assert_eq!(dates(&s), ["2025-01-01", "2026-09-07", TODAY_DATE]);
    let cash: Vec<&str> = s.trends[0].points.iter().map(|p| p.date.as_str()).collect();
    assert_eq!(cash, dates(&s));
}

#[test]
fn history_before_the_first_snapshot_keeps_its_entry_dates() {
    let db = chequing_history(
        &["2025-01-01", "2025-03-01", "2026-06-01", "2026-08-01"],
        &["2026-07-01"],
    );
    assert_eq!(
        dates(&screen(&db, "all", "CAD")),
        [
            "2025-01-01",
            "2025-03-01",
            "2026-06-01",
            "2026-07-01",
            TODAY_DATE
        ]
    );
    // No snapshot as early as the range's start, so it is valued as it is.
    assert_eq!(
        dates(&screen(&db, "1y", "CAD")),
        ["2025-12-20", "2026-06-01", "2026-07-01", TODAY_DATE]
    );
    let none = chequing_history(&["2025-01-01", "2026-06-01"], &[]);
    assert_eq!(
        dates(&screen(&none, "all", "CAD")),
        ["2025-01-01", "2026-06-01", TODAY_DATE]
    );
}

#[test]
fn a_range_starts_as_of_the_snapshot_before_it() {
    // Money entered after the last snapshot before the range is left out of
    // the start, with one, two or no snapshots inside the range.
    for later in [&[][..], &["2026-12-15"][..]] {
        let mut snapshots = vec!["2025-06-01"];
        snapshots.extend(later);
        let mut db = chequing_history(&["2025-01-01"], &snapshots);
        db.write(|w| {
            let savings = Account::new("Savings", w.accounts()?[0].type_id, Currency::CAD);
            w.create_account(&savings)?;
            let part = EntryPart::new(PartKind::Cash, cad(dec!(500)));
            w.save_entry(&Entry::new(&savings, d("2025-09-01"), vec![part]))?;
            Ok(())
        })
        .unwrap();
        let s = screen(&db, "1y", "CAD");
        let mut expected = vec!["2025-12-20"];
        expected.extend(later);
        expected.push(TODAY_DATE);
        assert_eq!(dates(&s), expected);
        assert_eq!(s.chart.points[0].net_worth.text, "1,000.00");
    }
}

#[test]
fn trends_have_a_line_per_asset_type_total_debt_and_snapshot_bars() {
    let db = full();
    let all = screen(&db, "all", "CAD");
    let titles: Vec<&str> = all.trends.iter().map(|t| t.title.as_str()).collect();
    assert_eq!(
        titles,
        [
            "Cash",
            "Investment",
            "Property",
            "Total debt",
            "Change at each snapshot"
        ]
    );
    let cash = &all.trends[0];
    assert_eq!(cash.kind, "line");
    assert_eq!(cash.type_name.as_deref(), Some("Cash"));
    assert_eq!(cash.latest.as_ref().unwrap().text, "3,000.00");
    let debt = &all.trends[3];
    assert_eq!(debt.type_name, None);
    assert_eq!(debt.points[0].value.text, "150,000.00");
    assert_eq!(debt.latest.as_ref().unwrap().text, "150,000.00");
    let bars = &all.trends[4];
    assert_eq!(bars.kind, "bars");
    assert!(bars.latest.is_none());
    let bar: Vec<(&str, &str, Option<&str>)> = bars
        .points
        .iter()
        .map(|p| (p.date.as_str(), p.value.text.as_str(), p.since.as_deref()))
        .collect();
    assert_eq!(
        bar,
        [
            ("2025-01-01", "+2,350.00", Some("2024-01-01")),
            ("2026-06-01", "+1,000.00", Some("2025-01-01")),
        ]
    );
    // The previous snapshot of the 1Y range's one bar is before the range.
    let one = screen(&db, "1y", "CAD");
    let bars = one.trends.last().unwrap();
    assert_eq!(bars.points.len(), 1);
    assert_eq!(bars.points[0].since.as_deref(), Some("2025-01-01"));
}

#[test]
fn the_trends_range_is_chosen_apart_from_the_charts() {
    let db = full();
    let ranges = |range: &str, trends: &str| {
        dashboard_screen(&db, range, trends, "CAD", d(TODAY_DATE)).unwrap()
    };
    let (all, one) = (ranges("all", "all"), ranges("1y", "1y"));

    let s = ranges("all", "1y");
    assert_eq!((s.range.as_str(), s.trends_range.as_str()), ("all", "1y"));
    assert_eq!(s.chart, all.chart);
    assert_eq!(s.trends, one.trends);
    assert_eq!(s.extra_charts, one.extra_charts);

    let s = ranges("1y", "all");
    assert_eq!(s.chart, one.chart);
    assert_eq!(s.trends, all.trends);
    assert_eq!(s.extra_charts, all.extra_charts);

    let e = dashboard_screen(&db, "all", "2y", "CAD", d(TODAY_DATE)).unwrap_err();
    assert_eq!(e.field.as_deref(), Some("trends_range"));
}

// A type emptied before the shorter range has a card only in the longer one.
#[test]
fn a_type_emptied_before_the_trends_range_has_no_card() {
    let mut db = full();
    let cash = type_id(&db, "Cash");
    let car = Account::new("Old car", type_id(&db, "Vehicle"), Currency::CAD);
    db.write(|w| {
        w.create_account(&car)?;
        for (date, value) in [("2024-01-01", dec!(5000)), ("2025-01-01", dec!(0))] {
            let part = EntryPart::new(PartKind::Other, cad(value));
            w.save_entry(&Entry::new(&car, d(date), vec![part]))?;
        }
        Ok(())
    })
    .unwrap();
    let s = dashboard_screen(&db, "all", "1y", "CAD", d(TODAY_DATE)).unwrap();
    assert!(s.chart.types.iter().any(|t| t.name == "Vehicle"));
    assert!(!s.trends.iter().any(|t| t.title == "Vehicle"));
    assert!(s.trends.iter().any(|t| t.key == format!("type:{cash}")));
}

// A date only the Trends range asks for is still counted in the note.
#[test]
fn a_date_left_out_of_the_trends_alone_is_noted() {
    let db = build(&[fx("2025-01-01", dec!(1.30))]);
    let s = dashboard_screen(&db, "1y", "all", "CAD", d(TODAY_DATE)).unwrap();
    assert_eq!(s.chart.left_out, 0);
    assert!(
        s.notes
            .contains(&"1 date left out: no USD to CAD rate on or before 2024-01-01.".to_string()),
        "{:?}",
        s.notes
    );
}

#[test]
fn usd_matches_the_ledger_in_usd() {
    let db = full();
    let s = screen(&db, "all", "usd");
    assert_eq!(s.display_currency, "USD");
    let ledger = Ledger::load(&db).unwrap();
    for p in &s.chart.points {
        let v = ledger.net_worth(d(&p.date), Currency::USD).unwrap();
        assert_eq!(p.net_worth, Amount::new(v.net_worth));
        assert_eq!(p.net_worth.currency, "USD");
        assert!(p.by_type.iter().all(|a| a.currency == "USD"));
    }
    let today = ledger.net_worth(d(TODAY_DATE), Currency::USD).unwrap();
    assert_eq!(s.net_worth, Some(Amount::new(today.net_worth)));
    assert_eq!(s.since_last_snapshot.as_ref().unwrap().currency, "USD");
}

// No rate on or before 2024-01-01, so that date can't be valued; later
// dates look the 2025 rate up as normal.
#[test]
fn an_old_missing_rate_leaves_that_date_out() {
    let db = build(&[fx("2025-01-01", dec!(1.30))]);
    let s = screen(&db, "all", "CAD");
    assert_eq!(dates(&s), ["2025-01-01", "2026-06-01", TODAY_DATE]);
    assert_eq!(s.chart.left_out, 1);
    assert!(
        s.notes
            .contains(&"1 date left out: no USD to CAD rate on or before 2024-01-01.".to_string()),
        "{:?}",
        s.notes
    );
    // Growth needs 2024-01-01 as its start.
    let g = s.growth.unwrap();
    assert!(g.unavailable);
    assert!(g.since_previous.is_none() && g.over_year.is_none());
    assert!(
        s.notes.contains(
            &"Growth figures need a USD to CAD rate on or before 2024-01-01.".to_string()
        )
    );
    assert!(s.net_worth.is_some());
    assert_eq!(s.title, "Dashboard");
}

#[test]
fn no_rate_at_all_makes_today_unavailable() {
    let db = build(&[]);
    let s = screen(&db, "all", "CAD");
    assert_eq!(s.net_worth, None);
    assert_eq!(s.composition, None);
    assert_eq!(s.since_last_snapshot, None);
    assert_eq!(s.missing_rates, ["USD to CAD"]);
    assert_eq!(s.notes[0], "No USD to CAD rate on or before 2026-12-20.");
    assert!(s.chart.points.is_empty());
    assert_eq!(s.chart.left_out, 4);
    assert!(s.trends.is_empty());
}

#[test]
fn an_empty_database_and_accounts_without_entries() {
    let db = Db::open_in_memory().unwrap();
    let s = screen(&db, "all", "CAD");
    assert!(!s.has_accounts && !s.has_entries);
    assert!(s.chart.points.is_empty() && s.trends.is_empty());
    assert!(s.growth.is_none());
    assert_eq!(s.title, "Dashboard");

    let mut db = Db::open_in_memory().unwrap();
    let a = Account::new("Chequing", type_id(&db, "Cash"), Currency::CAD);
    db.write(|w| w.create_account(&a).map(|_| ())).unwrap();
    let s = screen(&db, "all", "CAD");
    assert!(s.has_accounts && !s.has_entries);
    assert_eq!(s.net_worth.as_ref().unwrap().text, "0.00");
    assert!(s.chart.points.is_empty());
}

#[test]
fn bad_range_and_currency_are_field_errors() {
    let db = full();
    let e = dashboard_screen(&db, "2y", "all", "CAD", d(TODAY_DATE)).unwrap_err();
    assert_eq!(e.field.as_deref(), Some("range"));
    let e = dashboard_screen(&db, "all", "all", "EUR", d(TODAY_DATE)).unwrap_err();
    assert_eq!(e.field.as_deref(), Some("display_currency"));
}

#[test]
fn the_account_chart_lists_entries_oldest_first() {
    let db = full();
    let id_of = |name: &str| {
        db.accounts()
            .unwrap()
            .into_iter()
            .find(|a| a.name == name)
            .unwrap()
            .id
            .to_string()
    };
    let house = account_chart(&db, &id_of("12 Main St.")).unwrap();
    assert!(!house.owed && house.has_book_value);
    assert_eq!(house.currency, "CAD");
    assert_eq!(house.points.len(), 1);
    assert_eq!(house.points[0].value.text, "500,000.00");
    assert_eq!(
        house.points[0].book_value.as_ref().unwrap().text,
        "400,000.00"
    );
    let mortgage = account_chart(&db, &id_of("Mortgage")).unwrap();
    assert!(mortgage.owed && !mortgage.has_book_value);
    assert_eq!(mortgage.points[0].value.text, "300,000.00");
    let chequing = account_chart(&db, &id_of("Chequing")).unwrap();
    let dates: Vec<&str> = chequing.points.iter().map(|p| p.date.as_str()).collect();
    assert_eq!(dates, ["2024-01-01", "2025-01-01", "2026-06-01"]);
    assert!(account_chart(&db, "not-an-id").is_err());
}

#[test]
fn an_entry_that_needs_a_missing_rate_is_left_out_of_the_account_chart() {
    let mut db = full();
    let broker = db
        .accounts()
        .unwrap()
        .into_iter()
        .find(|a| a.name == "Brokerage")
        .unwrap();
    db.write(|w| {
        w.save_entry(&Entry::new(
            &broker,
            d("2023-06-01"),
            vec![EntryPart::new(PartKind::Cash, cad(dec!(500)))],
        ))?;
        Ok(())
    })
    .unwrap();
    let chart = account_chart(&db, &broker.id.to_string()).unwrap();
    let dates: Vec<&str> = chart.points.iter().map(|p| p.date.as_str()).collect();
    assert_eq!(dates, ["2024-01-01", "2025-01-01"]);
}

#[test]
fn the_dashboard_currency_is_remembered() {
    let mut db = Db::open_in_memory().unwrap();
    assert_eq!(dashboard_currency(&db).unwrap(), "CAD");
    set_dashboard_currency(&mut db, "usd").unwrap();
    assert_eq!(dashboard_currency(&db).unwrap(), "USD");
    let e = set_dashboard_currency(&mut db, "EUR").unwrap_err();
    assert_eq!(e.field.as_deref(), Some("display_currency"));
    assert_eq!(dashboard_currency(&db).unwrap(), "USD");
    // A device-only setting is not in the change log.
    let before = db.changes().unwrap().len();
    set_dashboard_currency(&mut db, "CAD").unwrap();
    assert_eq!(db.changes().unwrap().len(), before);
}

#[test]
fn a_snapshot_before_the_first_entry_is_not_a_bar_start() {
    let mut db = full();
    db.write(|w| w.create_checkin(&Checkin::new(d("2023-01-01"))).map(|_| ()))
        .unwrap();
    let s = screen(&db, "all", "CAD");
    let bars = s.trends.last().unwrap();
    // The 2024-01-01 snapshot has no snapshot worth anything before it.
    let dates: Vec<&str> = bars.points.iter().map(|p| p.date.as_str()).collect();
    assert_eq!(dates, ["2025-01-01", "2026-06-01"]);
}

#[test]
fn an_asset_type_below_zero_has_no_share_and_is_not_in_the_ring() {
    let mut db = full();
    let car = Account::new("Car", type_id(&db, "Vehicle"), Currency::CAD);
    db.write(|w| {
        w.create_account(&car)?;
        w.save_entry(&Entry::new(
            &car,
            d("2026-07-01"),
            vec![EntryPart::new(PartKind::Other, cad(dec!(-1000)))],
        ))?;
        Ok(())
    })
    .unwrap();
    let c = screen(&db, "all", "CAD").composition.unwrap();
    let row = c.rows.iter().find(|r| r.type_name == "Vehicle").unwrap();
    assert_eq!((row.share.clone(), row.in_ring), (None, false));
    assert_eq!(c.net_worth.text, "104,600.00");
}

#[test]
fn a_missing_rate_at_the_last_snapshot_is_noted() {
    // Rates only from 2025-01-01: the first snapshot can't be valued, and
    // with the last snapshot also before any rate nothing could be compared.
    let db = build(&[fx("2026-07-01", dec!(1.30))]);
    let s = screen(&db, "1y", "CAD");
    assert_eq!(s.since_last_snapshot, None);
    assert!(
        s.notes
            .contains(&"No USD to CAD rate on or before 2026-06-01.".to_string()),
        "{:?}",
        s.notes
    );
}

// A debt type whose balance is negative is money owed to the owner: it joins
// the ring and the shares. Ring total 105,600 + 4,400 = 110,000.
#[test]
fn a_loan_owed_to_the_owner_is_in_the_ring_with_the_assets() {
    let mut db = full();
    let loan = Account::new("Money lent", type_id(&db, "Loan"), Currency::CAD);
    db.write(|w| {
        w.create_account(&loan)?;
        w.save_entry(&Entry::new(
            &loan,
            d("2026-07-01"),
            vec![EntryPart::new(PartKind::Other, cad(dec!(-4400)))],
        ))?;
        Ok(())
    })
    .unwrap();
    let c = screen(&db, "all", "CAD").composition.unwrap();
    let names: Vec<&str> = c.rows.iter().map(|r| r.type_name.as_str()).collect();
    assert_eq!(names, ["Cash", "Investment", "Property", "Loan"]);
    let row = &c.rows[3];
    assert_eq!(
        (row.value.text.as_str(), row.share.as_deref(), row.in_ring),
        ("4,400.00", Some("4%"), true)
    );
    assert_eq!(c.net_worth.text, "110,000.00");
}

/// `full()` with one more balance saved on 2026-07-01.
fn with_balance(db: &mut Db, name: &str, type_name: &str, amount: rust_decimal::Decimal) {
    let account = Account::new(name, type_id(db, type_name), Currency::CAD);
    db.write(|w| {
        w.create_account(&account)?;
        w.save_entry(&Entry::new(
            &account,
            d("2026-07-01"),
            vec![EntryPart::new(PartKind::Other, cad(amount))],
        ))?;
        Ok(())
    })
    .unwrap();
}

#[test]
fn a_loan_bigger_than_its_asset_leaves_the_ring() {
    let mut db = full();
    with_balance(&mut db, "Second mortgage", "Mortgage", dec!(200000));
    let c = screen(&db, "all", "CAD").composition.unwrap();
    let row = c.rows.iter().find(|r| r.type_name == "Property").unwrap();
    assert_eq!(
        (row.value.text.as_str(), row.in_ring),
        ("-100,000.00", false)
    );
}

// A car loan is in the class "Other", as vehicles are. A card balance is in
// "Cash", but cash is never netted.
#[test]
fn a_debt_comes_off_the_asset_type_in_its_class_and_never_off_cash() {
    let mut db = full();
    with_balance(&mut db, "Car", "Vehicle", dec!(20000));
    with_balance(&mut db, "Car loan", "Loan", dec!(8000));
    with_balance(&mut db, "Visa", "Credit card", dec!(500));
    let c = screen(&db, "all", "CAD").composition.unwrap();
    let row = c.rows.iter().find(|r| r.type_name == "Vehicle").unwrap();
    assert_eq!(row.value.text, "12,000.00");
    let debts: Vec<(&str, &str)> = c
        .rows
        .iter()
        .filter(|r| r.category == "liability")
        .map(|r| (r.type_name.as_str(), r.value.text.as_str()))
        .collect();
    assert_eq!(debts, [("Credit card", "-500.00")]);

    let filtered = |less_loans| {
        accounts_overview_of_type(
            &db,
            d(TODAY_DATE),
            "CAD",
            Grouping::TypeInstitution,
            false,
            Some("Property"),
            less_loans,
        )
        .unwrap()
        .filtered
        .unwrap()
        .total
        .unwrap()
        .text
    };
    assert_eq!(filtered(true), "100,000.00");
    assert_eq!(filtered(false), "250,000.00");
}

// An investment classed as Cash doesn't let a card balance be netted, and a
// Loan row with one loan netted lists only the other.
#[test]
fn cash_class_debts_stay_and_a_partly_netted_row_lists_the_rest() {
    let mut db = full();
    let cash = db
        .asset_classes()
        .unwrap()
        .into_iter()
        .find(|c| c.name == "Cash")
        .unwrap();
    let mut fund = Account::new("Money market", type_id(&db, "Investment"), Currency::CAD);
    fund.asset_class_id = Some(cash.id);
    db.write(|w| {
        w.create_account(&fund)?;
        w.save_entry(&Entry::new(
            &fund,
            d("2026-07-01"),
            vec![EntryPart::new(PartKind::Invested, cad(dec!(30000)))],
        ))?;
        Ok(())
    })
    .unwrap();
    with_balance(&mut db, "Visa", "Credit card", dec!(500));
    with_balance(&mut db, "Car", "Vehicle", dec!(20000));
    with_balance(&mut db, "Car loan", "Loan", dec!(8000));
    with_balance(&mut db, "Money lent", "Loan", dec!(-4400));
    let c = screen(&db, "all", "CAD").composition.unwrap();
    let row = |name: &str| c.rows.iter().find(|r| r.type_name == name).unwrap();
    assert_eq!(row("Credit card").value.text, "-500.00");
    assert_eq!(row("Investment").less_loans, None);
    assert_eq!(
        (row("Loan").value.text.as_str(), row("Loan").partly_netted),
        ("4,400.00", true)
    );
    let list = accounts_overview_of_type(
        &db,
        d(TODAY_DATE),
        "CAD",
        Grouping::TypeInstitution,
        false,
        Some("Loan"),
        true,
    )
    .unwrap();
    assert_eq!(list.filtered.unwrap().total.unwrap().text, "4,400.00");
}

// Cash inside a brokerage, and a money market fund there, count as Cash in the
// ring and in the lists it opens, as Allocation counts them.
#[test]
fn cash_in_investment_accounts_counts_as_cash() {
    let mut db = full();
    let class = |db: &Db, name: &str| {
        db.asset_classes()
            .unwrap()
            .into_iter()
            .find(|c| c.name == name)
            .unwrap()
            .id
    };
    let investment = type_id(&db, "Investment");
    // Given a class of its own, which must not take its cash with it.
    let mut trading = Account::new("Trading", investment, Currency::CAD);
    trading.asset_class_id = Some(class(&db, "US equity"));
    let idle = Account::new("All cash", investment, Currency::CAD);
    let saver = Account::new("Saver", investment, Currency::CAD);
    let fund = Security::new(
        SecurityKind::CashLike,
        Some("MMF"),
        "Money market fund",
        Currency::CAD,
        class(&db, "Cash"),
    );
    let stock = Security::new(
        SecurityKind::Invested,
        Some("EXA"),
        "Example Fund",
        Currency::CAD,
        class(&db, "US equity"),
    );
    db.write(|w| {
        for a in [&trading, &idle, &saver] {
            w.create_account(a)?;
        }
        w.create_security(&fund)?;
        w.create_security(&stock)?;
        w.save_entry(&Entry::new(
            &trading,
            d("2026-07-01"),
            vec![
                EntryPart::new(PartKind::Cash, cad(dec!(4000))),
                EntryPart::new(PartKind::Invested, cad(dec!(6000))),
            ],
        ))?;
        w.save_entry(&Entry::new(
            &idle,
            d("2026-07-01"),
            vec![EntryPart::new(PartKind::Cash, cad(dec!(1000)))],
        ))?;
        let mut e = Entry::new(&saver, d("2026-07-01"), Vec::new());
        e.holdings = vec![
            Holding::new(fund.id, dec!(500)),
            Holding::new(stock.id, dec!(700)),
        ];
        w.save_entry(&e)?;
        Ok(())
    })
    .unwrap();

    let s = screen(&db, "all", "CAD");
    let c = s.composition.clone().unwrap();
    let value = |name: &str| {
        &c.rows
            .iter()
            .find(|r| r.type_name == name)
            .unwrap()
            .value
            .text
    };
    assert_eq!(value("Cash"), "8,500.00");
    assert_eq!(value("Investment"), "9,300.00");
    // 105,600 before, and the 12,200 added: moving cash changes nothing.
    assert_eq!(c.net_worth.text, "117,800.00");

    // The charts say the same, and each date still adds up.
    let last = s.chart.points.last().unwrap();
    let by_type = |name: &str| {
        let i = s.chart.types.iter().position(|t| t.name == name).unwrap();
        last.by_type[i].text.as_str()
    };
    assert_eq!(by_type("Cash"), "8,500.00");
    assert_eq!(by_type("Investment"), "9,300.00");
    assert_eq!(last.net_worth.text, "117,800.00");
    let trend = |name: &str| {
        let t = s.trends.iter().find(|t| t.title == name).unwrap();
        t.latest.as_ref().unwrap().text.as_str()
    };
    assert_eq!(trend("Cash"), "8,500.00");
    assert_eq!(trend("Investment"), "9,300.00");

    let ledger = Ledger::load(&db).unwrap();
    let allocation = ledger.allocation(d(TODAY_DATE), Currency::CAD).unwrap();
    let cash = class(&db, "Cash");
    let in_cash_class = allocation
        .rows
        .iter()
        .find(|r| r.top.class == AllocationClass::Class(cash))
        .unwrap();
    assert_eq!(Amount::new(in_cash_class.top.amount).text, "8,500.00");

    let list = |name: &str| {
        accounts_overview_of_type(
            &db,
            d(TODAY_DATE),
            "CAD",
            Grouping::TypeInstitution,
            false,
            Some(name),
            false,
        )
        .unwrap()
    };
    let rows = |o: &AccountsOverview| {
        o.sections
            .iter()
            .flat_map(|s| &s.subsections)
            .flat_map(|s| &s.accounts)
            .map(|a| {
                (
                    a.name.clone(),
                    a.share.as_ref().unwrap().text.clone(),
                    a.partial.as_ref().map(|p| p.whole.text.clone()),
                )
            })
            .collect::<Vec<_>>()
    };
    let row = |name: &str, share: &str, whole: Option<&str>| {
        (
            name.to_string(),
            share.to_string(),
            whole.map(str::to_string),
        )
    };

    let cash_list = list("Cash");
    assert_eq!(
        cash_list
            .filtered
            .as_ref()
            .unwrap()
            .total
            .as_ref()
            .unwrap()
            .text,
        "8,500.00"
    );
    assert_eq!(cash_list.sections.len(), 1);
    assert_eq!(
        rows(&cash_list),
        [
            row("All cash", "1,000.00", None),
            row("Chequing", "3,000.00", None),
            row("Saver", "500.00", Some("1,200.00")),
            row("Trading", "4,000.00", Some("10,000.00")),
        ]
    );

    let invested = list("Investment");
    assert_eq!(
        invested
            .filtered
            .as_ref()
            .unwrap()
            .total
            .as_ref()
            .unwrap()
            .text,
        "9,300.00"
    );
    assert_eq!(
        rows(&invested),
        [
            row("Brokerage", "2,600.00", None),
            row("Saver", "700.00", Some("1,200.00")),
            row("Trading", "6,000.00", Some("10,000.00")),
        ]
    );
}

// A Cash account given another class keeps it: only cash held in other types'
// accounts is moved. A card balance stays where it is.
#[test]
fn a_cash_account_with_a_class_of_its_own_keeps_it() {
    let mut db = full();
    let fixed = db
        .asset_classes()
        .unwrap()
        .into_iter()
        .find(|c| c.name == "Fixed income")
        .unwrap()
        .id;
    let mut term = Account::new("Term deposit", type_id(&db, "Cash"), Currency::CAD);
    term.asset_class_id = Some(fixed);
    db.write(|w| {
        w.create_account(&term)?;
        w.save_entry(&Entry::new(
            &term,
            d("2026-07-01"),
            vec![EntryPart::new(PartKind::Cash, cad(dec!(700)))],
        ))?;
        Ok(())
    })
    .unwrap();
    let ledger = Ledger::load(&db).unwrap();
    let allocation = ledger.allocation(d(TODAY_DATE), Currency::CAD).unwrap();
    let row = allocation
        .rows
        .iter()
        .find(|r| r.top.class == AllocationClass::Class(fixed))
        .unwrap();
    assert_eq!(Amount::new(row.top.amount).text, "700.00");
}

// All the cash sits in a brokerage: the Type menu still offers Cash.
#[test]
fn the_type_menu_offers_cash_held_only_in_another_type() {
    let mut db = Db::open_in_memory().unwrap();
    let broker = Account::new("Brokerage", type_id(&db, "Investment"), Currency::CAD);
    db.write(|w| {
        w.create_account(&broker)?;
        w.save_entry(&Entry::new(
            &broker,
            d("2026-07-01"),
            vec![EntryPart::new(PartKind::Cash, cad(dec!(900)))],
        ))?;
        Ok(())
    })
    .unwrap();
    let list = accounts_overview_of_type(
        &db,
        d(TODAY_DATE),
        "CAD",
        Grouping::TypeInstitution,
        false,
        Some("Cash"),
        false,
    )
    .unwrap();
    assert_eq!(list.type_names, ["Cash", "Investment"]);
    assert_eq!(list.filtered.unwrap().total.unwrap().text, "900.00");
}

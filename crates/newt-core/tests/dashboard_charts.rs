//! Spec 024: the dashboard's extra chart cards and Choose charts. All data is
//! made up.
//!
//! Fixture: rates 1 USD = 1.25 CAD on 2024-01-01 and 1.30 CAD on 2025-01-01;
//! check-ins on 2024-01-01, 2025-01-01 and 2026-06-01; today is 2026-12-20.
//!
//! | Account | Type | Entries |
//! | Chequing | Cash | 2024-01-01: 1,000; 2025-01-01: 2,000; 2026-06-01: 3,000 |
//! | 12 Main St. | Property | 2024-01-01: 500,000, 50% yours, book 400,000 |
//! | Car | Vehicle | 2024-01-01: 20,000, book 30,000; 2026-06-01: 15,000, book 30,000 |
//! | Mortgage | Mortgage | 2024-01-01: 300,000, 50% yours |
//!
//! The house is worth 250,000 to you, book value 200,000 (appreciation +50,000).

mod support;

use newt_core::model::*;
use newt_core::screens::*;
use newt_core::{Currency, Db, Money, Ownership, Queries};
use rust_decimal::dec;
use support::fixture::*;
use support::holdings::*;

const TODAY: &str = "2026-12-20";

fn fx(date: &str, rate: rust_decimal::Decimal) -> FxRate {
    FxRate::new(
        d(date),
        Currency::USD,
        Currency::CAD,
        rate,
        FxSource::Import,
    )
}

fn build() -> Db {
    let mut db = Db::open_in_memory().unwrap();
    let chequing = Account::new("Chequing", type_id(&db, "Cash"), Currency::CAD);
    let house = Account::new("12 Main St.", type_id(&db, "Property"), Currency::CAD);
    let car = Account::new("Car", type_id(&db, "Vehicle"), Currency::CAD);
    let mortgage = Account::new("Mortgage", type_id(&db, "Mortgage"), Currency::CAD);
    db.write(|w| {
        for a in [&chequing, &house, &car, &mortgage] {
            w.create_account(a)?;
        }
        w.save_fx_rate(&fx("2024-01-01", dec!(1.25)))?;
        w.save_fx_rate(&fx("2025-01-01", dec!(1.30)))?;
        for date in ["2024-01-01", "2025-01-01", "2026-06-01"] {
            w.create_checkin(&Checkin::new(d(date)))?;
        }
        let part = |m: Money| vec![EntryPart::new(PartKind::Other, m)];
        for (date, amount) in [
            ("2024-01-01", dec!(1000)),
            ("2025-01-01", dec!(2000)),
            ("2026-06-01", dec!(3000)),
        ] {
            w.save_entry(&Entry::new(
                &chequing,
                d(date),
                vec![EntryPart::new(PartKind::Cash, cad(amount))],
            ))?;
        }
        let mut e = Entry::new(&house, d("2024-01-01"), part(cad(dec!(500000))));
        e.ownership = Ownership::new(dec!(0.5)).unwrap();
        e.book_value = Some(dec!(400000));
        w.save_entry(&e)?;
        for (date, value) in [("2024-01-01", dec!(20000)), ("2026-06-01", dec!(15000))] {
            let mut e = Entry::new(&car, d(date), part(cad(value)));
            e.book_value = Some(dec!(30000));
            w.save_entry(&e)?;
        }
        let mut e = Entry::new(&mortgage, d("2024-01-01"), part(cad(dec!(300000))));
        e.ownership = Ownership::new(dec!(0.5)).unwrap();
        w.save_entry(&e)?;
        Ok(())
    })
    .unwrap();
    db
}

fn screen(db: &Db, range: &str, currency: &str) -> DashboardScreen {
    dashboard_screen(db, range, range, currency, d(TODAY)).unwrap()
}

fn key_of(db: &Db, type_name: &str) -> String {
    format!("type:{}", type_id(db, type_name))
}

#[test]
fn yearly_growth_has_a_bar_per_snapshot_with_a_yearly_figure() {
    let db = build();
    let s = screen(&db, "all", "CAD");
    let yoy = s.extra_charts.yoy.expect("yoy card");
    // 2024-01-01 is the first snapshot: no year before. 2026-06-01 has no
    // snapshot a year earlier either, but its date one year back (2025-06-01)
    // is after the first snapshot, so it has a figure.
    let dates: Vec<&str> = yoy.bars.iter().map(|b| b.date.as_str()).collect();
    assert_eq!(dates, ["2025-01-01", "2026-06-01"]);
    for bar in &yoy.bars {
        assert!(bar.text.ends_with('%'));
        assert!(bar.text.starts_with(if bar.positive { '+' } else { '-' }));
        assert_eq!(bar.positive, !bar.percent.starts_with('-'));
    }
    assert!(
        yoy.summary
            .ends_with("over the year before the last snapshot")
    );
    // The figure is the ledger's: change over the year, signed.
    let g = s.growth.unwrap();
    assert_eq!(
        yoy.bars.last().unwrap().change.text,
        g.over_year.unwrap().text
    );
}

#[test]
fn a_range_limits_the_bars() {
    let db = build();
    let s = screen(&db, "1y", "CAD");
    let yoy = s.extra_charts.yoy.unwrap();
    let dates: Vec<&str> = yoy.bars.iter().map(|b| b.date.as_str()).collect();
    assert_eq!(dates, ["2026-06-01"]);
}

#[test]
fn assets_and_appreciation_split_book_value_from_gain() {
    let db = build();
    let s = screen(&db, "all", "CAD");
    let card = s.extra_charts.appreciation.expect("appreciation card");
    let first = &card.points[0];
    assert_eq!(first.date, "2024-01-01");
    // House 200,000 book, +50,000; car 30,000 book, -10,000.
    assert_eq!(first.book_value.amount, "230000");
    assert_eq!(first.appreciation.amount, "40000");
    assert_eq!(first.total.amount, "270000");
    let last = card.points.last().unwrap();
    assert_eq!(last.date, TODAY);
    // The car is now worth 15,000: appreciation 50,000 - 15,000.
    assert_eq!(last.appreciation.amount, "35000");
    assert_eq!(last.total.amount, "265000");
    assert_eq!(card.summary, "Worth 265,000.00 CAD now.");
}

#[test]
fn appreciation_can_be_negative() {
    let mut db = Db::open_in_memory().unwrap();
    let car = Account::new("Car", type_id(&db, "Vehicle"), Currency::CAD);
    db.write(|w| {
        w.create_account(&car)?;
        w.create_checkin(&Checkin::new(d("2026-01-01")))?;
        let mut e = Entry::new(
            &car,
            d("2026-01-01"),
            vec![EntryPart::new(PartKind::Other, cad(dec!(15000)))],
        );
        e.book_value = Some(dec!(30000));
        w.save_entry(&e)
    })
    .unwrap();
    let s = screen(&db, "all", "CAD");
    let card = s.extra_charts.appreciation.unwrap();
    assert_eq!(card.points[0].appreciation.amount, "-15000");
    assert_eq!(card.points[0].book_value.amount, "30000");
}

#[test]
fn no_book_values_means_no_appreciation_card() {
    let mut db = Db::open_in_memory().unwrap();
    let a = Account::new("Chequing", type_id(&db, "Cash"), Currency::CAD);
    db.write(|w| {
        w.create_account(&a)?;
        w.create_checkin(&Checkin::new(d("2026-01-01")))?;
        w.save_entry(&Entry::new(
            &a,
            d("2026-01-01"),
            vec![EntryPart::new(PartKind::Cash, cad(dec!(100)))],
        ))
    })
    .unwrap();
    let s = screen(&db, "all", "CAD");
    assert!(s.extra_charts.appreciation.is_none());
    let choice = s
        .chart_choices
        .iter()
        .find(|c| c.key == "appreciation")
        .unwrap();
    assert!(!choice.has_data);
    assert!(choice.shown);
}

/// A brokerage with equity and cash, as in the allocation tests.
fn with_brokerage(mut db: Db) -> Db {
    let a = Account::new("Brokerage", type_id(&db, "Investment"), Currency::CAD);
    let eq = make_security(
        &mut db,
        SecurityKind::Invested,
        "EXC",
        Currency::CAD,
        "Canadian equity",
    );
    let cash = ensure_cash(&mut db, Currency::CAD);
    db.write(|w| {
        w.create_account(&a)?;
        for date in ["2025-01-01", "2026-06-01"] {
            let mut e = Entry::new(&a, d(date), Vec::new());
            e.holdings = vec![holding(&eq, dec!(30000)), holding(&cash, dec!(10000))];
            w.save_entry(&e)?;
        }
        Ok(())
    })
    .unwrap();
    db
}

fn pie_of(s: &DashboardScreen) -> &ClassPie {
    s.extra_charts.allocation_pie.as_ref().expect("pie")
}

#[test]
fn the_pie_has_a_slice_per_positive_class_and_adds_up() {
    let db = with_brokerage(build());
    let s = screen(&db, "all", "CAD");
    let pie = pie_of(&s);
    assert!(pie.missing_rate.is_none());
    let sum: rust_decimal::Decimal = pie
        .slices
        .iter()
        .map(|x| x.amount.amount.parse::<rust_decimal::Decimal>().unwrap())
        .sum();
    assert_eq!(pie.total.amount, sum.normalize().to_string());
    let labels: Vec<&str> = pie.slices.iter().map(|x| x.label.as_str()).collect();
    assert!(labels.contains(&"Equities"));
    assert!(labels.contains(&"Cash"));
    // Slices are of the pie and add up to one.
    let shares: rust_decimal::Decimal = pie
        .slices
        .iter()
        .map(|x| x.share.parse::<rust_decimal::Decimal>().unwrap())
        .sum();
    assert!((shares - dec!(1)).abs() < dec!(0.0000001));
    // Unclassified, when present, is last and has no colour.
    if let Some(i) = pie.slices.iter().position(|x| x.label == "Unclassified") {
        assert_eq!(i, pie.slices.len() - 1);
        assert_eq!(pie.slices[i].color_index, None);
    }
    for slice in pie.slices.iter().filter(|x| x.label != "Unclassified") {
        assert!(slice.color_index.is_some());
    }
    // The pie agrees with the allocation tab.
    let tab = allocation_screen(&db, None, "CAD", d(TODAY)).unwrap();
    for slice in &pie.slices {
        let line = tab.rows.iter().find(|l| l.label == slice.label).unwrap();
        assert_eq!(line.amount.amount, slice.amount.amount);
    }
}

#[test]
fn a_class_below_zero_is_named_and_left_out_of_the_pie() {
    let mut db = Db::open_in_memory().unwrap();
    // Debt with no assets in its class: it lands in Unclassified, below zero.
    let mut loan = Account::new("Loan", type_id(&db, "Mortgage"), Currency::CAD);
    loan.asset_class_id = Some(class(&db, "Real estate").id);
    let cash = Account::new("Chequing", type_id(&db, "Cash"), Currency::CAD);
    db.write(|w| {
        w.create_account(&loan)?;
        w.create_account(&cash)?;
        w.create_checkin(&Checkin::new(d("2026-01-01")))?;
        w.save_entry(&Entry::new(
            &loan,
            d("2026-01-01"),
            vec![EntryPart::new(PartKind::Other, cad(dec!(12000)))],
        ))?;
        w.save_entry(&Entry::new(
            &cash,
            d("2026-01-01"),
            vec![EntryPart::new(PartKind::Cash, cad(dec!(50000)))],
        ))
    })
    .unwrap();
    let s = screen(&db, "all", "CAD");
    let pie = pie_of(&s);
    let allocation = allocation_screen(&db, None, "CAD", d(TODAY)).unwrap();
    let negative: Vec<&AllocationLine> = allocation
        .rows
        .iter()
        .filter(|l| l.depth == 0 && l.amount.amount.starts_with('-'))
        .collect();
    assert!(!negative.is_empty(), "the fixture has a class below zero");
    let note = pie.excluded.as_ref().expect("a note");
    assert!(note.starts_with("Not shown (debts exceed assets):"));
    for line in negative {
        assert!(note.contains(&line.label));
        assert!(!pie.slices.iter().any(|x| x.label == line.label));
    }
    assert!(pie.slices.iter().all(|x| !x.amount.amount.starts_with('-')));
}

#[test]
fn the_pie_ignores_the_range() {
    let db = with_brokerage(build());
    let one = screen(&db, "1y", "CAD");
    let all = screen(&db, "all", "CAD");
    assert_eq!(pie_of(&one), pie_of(&all));
}

#[test]
fn a_missing_rate_today_shows_a_note_on_the_pie_only() {
    let mut db = Db::open_in_memory().unwrap();
    let a = Account::new("USD savings", type_id(&db, "Cash"), Currency::USD);
    let b = Account::new("Chequing", type_id(&db, "Cash"), Currency::CAD);
    db.write(|w| {
        w.create_account(&a)?;
        w.create_account(&b)?;
        w.create_checkin(&Checkin::new(d("2026-01-01")))?;
        w.save_entry(&Entry::new(
            &a,
            d("2026-01-01"),
            vec![EntryPart::new(PartKind::Cash, usd(dec!(100)))],
        ))?;
        w.save_entry(&Entry::new(
            &b,
            d("2026-01-01"),
            vec![EntryPart::new(PartKind::Cash, cad(dec!(100)))],
        ))
    })
    .unwrap();
    let s = screen(&db, "all", "CAD");
    let pie = pie_of(&s);
    assert!(pie.slices.is_empty());
    assert!(pie.missing_rate.as_ref().unwrap().contains("USD to CAD"));
    // The trend cards are unaffected (nothing to draw without a rate, no error).
    assert!(s.chart_choices.iter().any(|c| c.key == "allocation-pie"));
}

#[test]
fn allocation_over_time_columns_add_up_and_use_each_dates_classes() {
    let db = with_brokerage(build());
    let s = screen(&db, "all", "CAD");
    let card = s
        .extra_charts
        .allocation_time
        .expect("allocation over time");
    assert_eq!(card.left_out, 0);
    // One column per snapshot with net worth above zero.
    let dates: Vec<&str> = card.columns.iter().map(|c| c.date.as_str()).collect();
    assert_eq!(dates, ["2024-01-01", "2025-01-01", "2026-06-01"]);
    for column in &card.columns {
        assert_eq!(column.shares.len(), card.classes.len());
        assert_eq!(column.amounts.len(), card.classes.len());
        let total: rust_decimal::Decimal = column
            .shares
            .iter()
            .map(|x| x.parse::<rust_decimal::Decimal>().unwrap())
            .sum();
        assert!((total - dec!(1)).abs() < dec!(0.0000001), "{total}");
    }
    // The first snapshot predates the brokerage, so it has no equities.
    let equities = card
        .classes
        .iter()
        .position(|c| c.label == "Equities")
        .unwrap();
    assert_eq!(card.columns[0].shares[equities], "0");
    assert_ne!(card.columns[2].shares[equities], "0");
    // The last column agrees with the allocation tab for that date.
    let tab = allocation_screen(&db, Some("2026-06-01"), "CAD", d(TODAY)).unwrap();
    for (i, class) in card.classes.iter().enumerate() {
        let line = tab.rows.iter().find(|l| l.label == class.label).unwrap();
        assert_eq!(line.amount.amount, card.columns[2].amounts[i].amount);
    }
    assert!(
        card.summary
            .starts_with("Largest at the last snapshot, 2026-06-01: ")
    );
    // Unclassified, when present, is the last class and grey.
    if let Some(i) = card.classes.iter().position(|c| c.label == "Unclassified") {
        assert_eq!(i, card.classes.len() - 1);
        assert_eq!(card.classes[i].color_index, None);
    }
}

#[test]
fn allocation_over_time_follows_the_range_and_leaves_out_missing_rates() {
    let db = with_brokerage(build());
    let s = screen(&db, "1y", "CAD");
    let card = s.extra_charts.allocation_time.unwrap();
    let dates: Vec<&str> = card.columns.iter().map(|c| c.date.as_str()).collect();
    assert_eq!(dates, ["2026-06-01"]);

    // A USD entry at the first snapshot with no rate: that column is left out.
    let mut db = Db::open_in_memory().unwrap();
    let usd_acct = Account::new("USD savings", type_id(&db, "Cash"), Currency::USD);
    let cad_acct = Account::new("Chequing", type_id(&db, "Cash"), Currency::CAD);
    db.write(|w| {
        w.create_account(&usd_acct)?;
        w.create_account(&cad_acct)?;
        w.create_checkin(&Checkin::new(d("2024-01-01")))?;
        w.create_checkin(&Checkin::new(d("2026-01-01")))?;
        w.save_entry(&Entry::new(
            &usd_acct,
            d("2024-01-01"),
            vec![EntryPart::new(PartKind::Cash, usd(dec!(100)))],
        ))?;
        w.save_entry(&Entry::new(
            &cad_acct,
            d("2026-01-01"),
            vec![EntryPart::new(PartKind::Cash, cad(dec!(100)))],
        ))?;
        w.save_fx_rate(&fx("2025-06-01", dec!(1.3)))
    })
    .unwrap();
    let s = screen(&db, "all", "CAD");
    let card = s.extra_charts.allocation_time.unwrap();
    assert_eq!(card.left_out, 1);
    assert_eq!(card.columns.len(), 1);
    assert!(
        s.notes
            .iter()
            .any(|n| n.contains("left out of Allocation over time"))
    );
}

#[test]
fn the_currency_switch_changes_the_amounts() {
    let db = with_brokerage(build());
    let cad_screen = screen(&db, "all", "CAD");
    let usd_screen = screen(&db, "all", "USD");
    let a = cad_screen.extra_charts.appreciation.unwrap();
    let b = usd_screen.extra_charts.appreciation.clone().unwrap();
    assert_eq!(b.points[0].total.currency, "USD");
    assert_ne!(a.points[0].total.amount, b.points[0].total.amount);
    assert_eq!(pie_of(&usd_screen).total.currency, "USD");
}

#[test]
fn choices_list_every_card_in_carousel_order() {
    let db = build();
    let s = screen(&db, "all", "CAD");
    let keys: Vec<&str> = s.chart_choices.iter().map(|c| c.key.as_str()).collect();
    let tail = &keys[keys.len() - 6..];
    assert_eq!(
        tail,
        [
            "debt",
            "snapshot-changes",
            "yoy",
            "appreciation",
            "allocation-pie",
            "allocation-time"
        ]
    );
    assert!(
        keys[..keys.len() - 6]
            .iter()
            .all(|k| k.starts_with("type:"))
    );
    assert!(s.chart_choices.iter().all(|c| c.shown));
    let cash = key_of(&db, "Cash");
    assert!(s.trends.iter().any(|t| t.key == cash));
    assert!(s.chart_choices.iter().any(|c| c.key == cash && c.has_data));
    // An asset type with no entries is listed but has no data.
    let stocks = s
        .chart_choices
        .iter()
        .filter(|c| c.key.starts_with("type:") && !c.has_data)
        .count();
    assert!(stocks > 0);
}

#[test]
fn hiding_cards_removes_them_and_survives_a_reload() {
    let mut db = with_brokerage(build());
    let cash = key_of(&db, "Cash");
    set_dashboard_hidden_charts(
        &mut db,
        &[
            cash.clone(),
            "yoy".to_string(),
            "allocation-pie".to_string(),
        ],
    )
    .unwrap();
    let s = screen(&db, "all", "CAD");
    assert!(!s.trends.iter().any(|t| t.key == cash));
    assert!(s.extra_charts.yoy.is_none());
    assert!(s.extra_charts.allocation_pie.is_none());
    assert!(s.extra_charts.appreciation.is_some());
    for key in [cash.as_str(), "yoy", "allocation-pie"] {
        let c = s.chart_choices.iter().find(|c| c.key == key).unwrap();
        assert!(!c.shown, "{key}");
        // Hidden cards keep their data flag so the panel can show them.
        assert!(c.has_data, "{key}");
    }
    // Showing one again.
    set_dashboard_hidden_charts(&mut db, &["yoy".to_string()]).unwrap();
    let s = screen(&db, "all", "CAD");
    assert!(s.trends.iter().any(|t| t.key == cash));
    assert!(s.extra_charts.yoy.is_none());
}

#[test]
fn unknown_and_duplicate_keys_are_dropped_when_saving() {
    let mut db = build();
    set_dashboard_hidden_charts(
        &mut db,
        &[
            "yoy".to_string(),
            "yoy".to_string(),
            "type:gone".to_string(),
            "nonsense".to_string(),
        ],
    )
    .unwrap();
    let saved = db
        .local_setting("dashboard_hidden_charts")
        .unwrap()
        .unwrap();
    assert_eq!(saved, r#"["yoy"]"#);
}

#[test]
fn an_unreadable_setting_hides_nothing_and_new_types_show_by_default() {
    let mut db = build();
    db.write(|w| w.set_local_setting("dashboard_hidden_charts", "not json"))
        .unwrap();
    let s = screen(&db, "all", "CAD");
    assert!(s.chart_choices.iter().all(|c| c.shown));
    // A stored key for a type that no longer exists is ignored.
    db.write(|w| w.set_local_setting("dashboard_hidden_charts", r#"["type:gone"]"#))
        .unwrap();
    let s = screen(&db, "all", "CAD");
    assert!(s.chart_choices.iter().all(|c| c.shown));
}

#[test]
fn hiding_every_card_leaves_nothing_in_the_carousel() {
    let mut db = with_brokerage(build());
    let s = screen(&db, "all", "CAD");
    let all: Vec<String> = s.chart_choices.iter().map(|c| c.key.clone()).collect();
    set_dashboard_hidden_charts(&mut db, &all).unwrap();
    let s = screen(&db, "all", "CAD");
    assert!(s.trends.is_empty());
    assert!(s.extra_charts.yoy.is_none());
    assert!(s.extra_charts.appreciation.is_none());
    assert!(s.extra_charts.allocation_pie.is_none());
    assert!(s.extra_charts.allocation_time.is_none());
    assert!(s.chart_choices.iter().all(|c| !c.shown));
    // The headline and the big chart are unaffected.
    assert!(s.net_worth.is_some());
    assert!(!s.chart.points.is_empty());
}

#[test]
fn the_hidden_setting_is_never_logged() {
    let mut db = build();
    let before = changes_len(&db);
    set_dashboard_hidden_charts(&mut db, &["yoy".to_string()]).unwrap();
    assert_eq!(changes_len(&db), before);
}

#[test]
fn an_early_missing_rate_leaves_out_only_the_snapshots_that_need_it() {
    let mut db = Db::open_in_memory().unwrap();
    let usd_acct = Account::new("USD savings", type_id(&db, "Cash"), Currency::USD);
    db.write(|w| {
        w.create_account(&usd_acct)?;
        for date in ["2022-01-01", "2024-01-01", "2025-01-01", "2026-01-01"] {
            w.create_checkin(&Checkin::new(d(date)))?;
        }
        for (date, v) in [
            ("2022-01-01", dec!(100)),
            ("2024-01-01", dec!(200)),
            ("2025-01-01", dec!(300)),
            ("2026-01-01", dec!(330)),
        ] {
            w.save_entry(&Entry::new(
                &usd_acct,
                d(date),
                vec![EntryPart::new(PartKind::Cash, usd(v))],
            ))?;
        }
        w.save_fx_rate(&fx("2023-06-01", dec!(1)))
    })
    .unwrap();
    let s = screen(&db, "all", "CAD");
    let yoy = s.extra_charts.yoy.expect("later snapshots still have bars");
    let dates: Vec<&str> = yoy.bars.iter().map(|b| b.date.as_str()).collect();
    assert_eq!(dates, ["2025-01-01", "2026-01-01"]);
    assert_eq!(yoy.bars[0].text, "+50.0%");
    assert_eq!(yoy.bars[1].text, "+10.0%");
    assert_eq!(yoy.bars[1].change.text, "+30.00");
    assert_eq!(yoy.summary, "10.0% over the year before the last snapshot");
    assert!(s.notes.iter().any(|n| n.contains("Year-over-year growth")));
}

#[test]
fn a_falling_year_is_a_red_bar_and_a_tiny_change_follows_its_text() {
    let mut db = Db::open_in_memory().unwrap();
    let a = Account::new("Chequing", type_id(&db, "Cash"), Currency::CAD);
    db.write(|w| {
        w.create_account(&a)?;
        for (date, v) in [
            ("2024-01-01", dec!(1000000)),
            ("2025-01-01", dec!(900000)),
            ("2026-01-01", dec!(899900)),
        ] {
            w.create_checkin(&Checkin::new(d(date)))?;
            w.save_entry(&Entry::new(
                &a,
                d(date),
                vec![EntryPart::new(PartKind::Cash, cad(v))],
            ))?;
        }
        Ok(())
    })
    .unwrap();
    let s = screen(&db, "all", "CAD");
    let bars = s.extra_charts.yoy.unwrap().bars;
    assert_eq!(bars[0].text, "-10.0%");
    assert!(!bars[0].positive);
    // Rounds to zero: shown as +0.0% and drawn green, like its text.
    assert_eq!(bars[1].text, "+0.0%");
    assert!(bars[1].positive);
}

#[test]
fn hover_values_are_on_until_switched_off_and_the_choice_is_stored() {
    let mut db = build();
    assert!(screen(&db, "all", "CAD").hover_values);
    set_dashboard_hover_values(&mut db, false).unwrap();
    assert!(!screen(&db, "all", "CAD").hover_values);
    set_dashboard_hover_values(&mut db, true).unwrap();
    assert!(screen(&db, "all", "CAD").hover_values);
}

#[test]
fn the_charts_screen_shows_the_cards_hidden_on_the_dashboard() {
    let mut db = build();
    let every = screen(&db, "all", "CAD");
    let keys: Vec<String> = every.chart_choices.iter().map(|c| c.key.clone()).collect();
    set_dashboard_hidden_charts(&mut db, &keys).unwrap();
    assert!(screen(&db, "all", "CAD").trends.is_empty());

    let charts = charts_screen(&db, "all", "all", "CAD", d(TODAY)).unwrap();
    assert_eq!(charts.trends, every.trends);
    assert_eq!(charts.extra_charts, every.extra_charts);
    assert_eq!(charts.notes, every.notes);
}

#[test]
fn allocation_over_time_uses_the_past_mix_and_marks_those_dates() {
    let mut db = build();
    // Money NeWT can't place: invested, with no holdings and no class.
    let broker = Account::new("Brokerage", type_id(&db, "Investment"), Currency::CAD);
    let entry = Entry::new(
        &broker,
        d("2024-01-01"),
        vec![EntryPart::new(PartKind::Invested, cad(dec!(5000)))],
    );
    let emptied = Entry::new(
        &broker,
        d("2025-01-01"),
        vec![EntryPart::new(PartKind::Invested, cad(dec!(0)))],
    );
    db.write(|w| {
        w.create_account(&broker)?;
        w.save_entry(&entry)?;
        w.save_entry(&emptied)
    })
    .unwrap();
    let before = screen(&db, "all", "CAD")
        .extra_charts
        .allocation_time
        .unwrap();
    assert!(before.columns.iter().all(|c| !c.estimated));

    let mix = newt_core::past_mix::PastMixPeriod {
        from: d("2024-01-01"),
        to: d("2024-06-30"),
        shares: vec![(class(&db, "Equities").id, dec!(1))],
    };
    db.write(|w| w.replace_past_mix(&[mix])).unwrap();
    let after = screen(&db, "all", "CAD")
        .extra_charts
        .allocation_time
        .unwrap();
    let marked: Vec<bool> = after.columns.iter().map(|c| c.estimated).collect();
    assert_eq!(marked, [true, false, false]);
    assert!(after.classes.iter().any(|c| c.label == "Equities"));
    let total = |c: &HistoryColumn| {
        c.amounts
            .iter()
            .map(|a| a.amount.parse::<rust_decimal::Decimal>().unwrap())
            .sum::<rust_decimal::Decimal>()
    };
    for (was, is) in before.columns.iter().zip(&after.columns) {
        assert_eq!(total(was), total(is));
    }

    // The summary marks the share when the last snapshot is estimated too.
    assert!(!after.summary.contains('≈'));
    let mix = newt_core::past_mix::PastMixPeriod {
        from: d("2026-01-01"),
        to: d("2026-06-30"),
        shares: vec![(class(&db, "Equities").id, dec!(1))],
    };
    let more = Entry::new(
        &broker,
        d("2026-06-01"),
        vec![EntryPart::new(PartKind::Invested, cad(dec!(900000)))],
    );
    db.write(|w| {
        w.save_entry(&more)?;
        w.replace_past_mix(&[mix])
    })
    .unwrap();
    let last = screen(&db, "all", "CAD")
        .extra_charts
        .allocation_time
        .unwrap();
    assert!(last.summary.contains("Equities ≈ "), "{}", last.summary);
}

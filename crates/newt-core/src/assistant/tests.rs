use chrono::NaiveDate;
use rust_decimal::Decimal;
use serde_json::{Value, json};
use tempfile::TempDir;

use super::*;
use crate::db::Db;
use crate::goals::goal_sets;
use crate::model::{Account, Entry, EntryPart, FxRate, FxSource, PartKind};
use crate::money::{Currency, Money, Ownership};
use crate::retirement::sources;
use crate::screens::{
    Amount, account_detail, allocation_screen, dashboard_screen, income_screen, milestones_screen,
    retirement_screen, series_screen,
};
use crate::store::Queries;

fn day(y: i32, m: u32, d: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(y, m, d).unwrap()
}

fn today() -> NaiveDate {
    day(2026, 6, 15)
}

fn sample() -> (TempDir, Db) {
    let folder = tempfile::tempdir().unwrap();
    let db = crate::sample::create_at(&folder.path().join("sample.db"), today()).unwrap();
    (folder, db)
}

fn ok(db: &Db, name: &str, input: Value) -> Value {
    let outcome = run_tool(db, name, &input, today());
    assert!(!outcome.is_error, "{name}: {}", outcome.content);
    assert!(!outcome.summary.is_empty());
    serde_json::from_str(&outcome.content).unwrap()
}

/// A screen's amount, to the cent, as a lookup writes it.
fn cents(amount: &Amount) -> Value {
    let value: Decimal = amount.amount.parse().unwrap();
    json!(value.round_dp(2).normalize().to_string())
}

fn decimal(value: &Value) -> Decimal {
    value["amount"].as_str().unwrap().parse().unwrap()
}

fn entry(account: &Account, date: NaiveDate, amount: i64) -> Entry {
    let value = Money::new(Decimal::from(amount), account.currency);
    Entry::new(account, date, vec![EntryPart::new(PartKind::Cash, value)])
}

fn account_id(db: &Db, name: &str) -> String {
    let account = db.accounts().unwrap().into_iter().find(|a| a.name == name);
    account.unwrap().id.to_string()
}

#[test]
fn net_worth_and_history_match_the_dashboard() {
    let (_folder, db) = sample();
    let screen = dashboard_screen(&db, "all", "all", "CAD", today()).unwrap();
    let total = cents(screen.net_worth.as_ref().unwrap());

    for split in [
        "type",
        "category",
        "institution",
        "tax_treatment",
        "currency",
        "account",
    ] {
        let result = ok(&db, "net_worth", json!({ "split_by": split }));
        assert_eq!(result["net_worth"]["amount"], total, "{split}");
        let sum: Decimal = result["split"]
            .as_array()
            .unwrap()
            .iter()
            .map(|r| decimal(&r["net"]))
            .sum();
        // Each row is rounded to the cent on its own.
        assert!((sum - decimal(&result["net_worth"])).abs() < Decimal::new(20, 2));
    }

    let history = ok(&db, "net_worth_history", Value::Null);
    let points = history["points"].as_array().unwrap();
    let last = points.last().unwrap();
    assert_eq!(last["date"], json!(today().to_string()));
    assert_eq!(last["net_worth"]["amount"], total);
    let change = decimal(&last["net_worth"]) - decimal(&points[points.len() - 2]["net_worth"]);
    assert!((change - decimal(&last["change"])).abs() <= Decimal::new(1, 2));

    // A range keeps the change from the point before it.
    let ranged = ok(&db, "net_worth_history", json!({ "from": "2026-01-01" }));
    let first = &ranged["points"][0];
    assert_eq!(first["date"], json!("2026-01-31"));
    assert!(first["change"].is_object());
}

#[test]
fn accounts_history_and_holdings_match_the_account_screens() {
    let (_folder, db) = sample();
    let list = ok(&db, "list_accounts", json!({}));
    let accounts = list["accounts"].as_array().unwrap();
    assert_eq!(accounts.len(), db.accounts().unwrap().len());
    let all = ok(&db, "holdings", json!({}));
    let mut with_holdings = 0;
    for account in accounts {
        let id = account["id"].as_str().unwrap();
        let screen = account_detail(&db, id, "CAD", today()).unwrap();
        let history = ok(&db, "account_history", json!({ "account_id": id }));
        let entries = history["entries"].as_array().unwrap();
        assert_eq!(entries.len(), screen.entries.len());
        let newest = &screen.entries[0];
        assert_eq!(
            decimal(&entries.last().unwrap()["balance"]).abs(),
            decimal(&json!({ "amount": cents(newest.total.as_ref().unwrap()) }))
        );
        if account["closed_on"].is_null() {
            assert_eq!(
                decimal(&account["balance"]),
                decimal(&entries.last().unwrap()["balance"])
            );
        }
        let held = ok(&db, "holdings", json!({ "account_id": id }));
        let rows = held["holdings"].as_array().unwrap();
        if account["has_holdings"] == json!(true) {
            with_holdings += 1;
            assert_eq!(rows.len(), newest.holdings.len());
            for (row, screen) in rows.iter().zip(&newest.holdings) {
                assert_eq!(row["value"]["amount"], cents(&screen.value));
            }
            let in_all = all["holdings"].as_array().unwrap();
            assert!(rows.iter().all(|r| in_all.contains(r)));
        }
    }
    assert!(with_holdings > 0);
}

#[test]
fn the_other_lookups_match_their_screens() {
    let (_folder, db) = sample();

    let screen = allocation_screen(&db, None, "CAD", today()).unwrap();
    let result = ok(&db, "allocation", json!({}));
    let rows = result["classes"].as_array().unwrap();
    assert_eq!(rows.len(), screen.rows.len());
    for (row, line) in rows.iter().zip(&screen.rows) {
        assert_eq!(row["class"], json!(line.label));
        assert_eq!(row["amount"]["amount"], cents(&line.amount));
    }

    let screen = milestones_screen(&db, today()).unwrap();
    let series = series_screen(&db, today()).unwrap();
    let result = ok(&db, "targets", json!({}));
    let milestones = result["milestones"].as_array().unwrap();
    assert_eq!(milestones.len(), screen.columns.len());
    assert!(!milestones.is_empty());
    assert_eq!(
        milestones.last().unwrap()["target_net_worth"],
        json!(screen.columns[0].target)
    );
    assert_eq!(
        result["series"].as_array().unwrap().len(),
        series.series.len()
    );

    let screen = income_screen(&db, today()).unwrap();
    let result = ok(&db, "income", json!({}));
    let years = result["years"].as_array().unwrap();
    assert_eq!(years.len(), screen.columns.len());
    let gross = screen.rows.iter().position(|r| r.label == "Gross").unwrap();
    assert_eq!(
        years.last().unwrap()["figures"]["Gross income: Gross"],
        json!(screen.rows[gross].cells[0].text)
    );
    let one = ok(&db, "income", json!({ "from_year": 2025, "to_year": 2025 }));
    assert_eq!(one["years"].as_array().unwrap().len(), 1);

    let screen = retirement_screen(&db, today()).unwrap();
    let result = ok(&db, "retirement", json!({}));
    assert_eq!(
        result["levels"].as_array().unwrap().len(),
        screen.levels.len()
    );
    assert_eq!(
        result["sources"].as_array().unwrap().len(),
        screen.sources.len()
    );
    assert_eq!(result["net_worth"], json!(screen.net_worth));
}

#[test]
fn no_result_holds_account_digits_or_notes() {
    let (_folder, mut db) = sample();
    let accounts = db.accounts().unwrap();
    let entries = db.entries().unwrap();
    db.write(|w| {
        for mut account in accounts.clone() {
            account.number_hint = Some("9876".into());
            account.notes = Some("PRIVATE-NOTE".into());
            w.update_account(&account)?;
        }
        for account in &accounts {
            let mut newest = entries
                .iter()
                .filter(|e| e.account_id == account.id)
                .max_by_key(|e| e.date)
                .unwrap()
                .clone();
            newest.notes = Some("PRIVATE-NOTE".into());
            w.save_entry(&newest)?;
        }
        Ok(())
    })
    .unwrap();
    let mut source = sources(&db).unwrap().remove(0);
    source.note = Some("PRIVATE-NOTE".into());
    let mut milestone = goal_sets(&db).unwrap().pop().unwrap();
    milestone.notes = Some("PRIVATE-NOTE".into());
    let mut targets = db.target_sets().unwrap().remove(0);
    targets.notes = Some("PRIVATE-NOTE".into());
    db.write(|w| {
        w.save_source(&source)?;
        w.save_goal_set(&milestone)?;
        w.save_target_set(&targets)?;
        Ok(())
    })
    .unwrap();
    let id = account_id(&db, "Chequing");
    for tool in tool_definitions() {
        // Not a lookup: it returns a count, and drafts_tests covers it.
        if tool.name == "propose_entries" {
            continue;
        }
        let input = if tool.name == "account_history" {
            json!({ "account_id": id })
        } else {
            json!({})
        };
        let outcome = run_tool(&db, tool.name, &input, today());
        assert!(!outcome.is_error, "{}", outcome.content);
        for secret in [
            "PRIVATE-NOTE",
            "9876\"",
            "\"9876",
            "number_hint",
            "\"notes\"",
        ] {
            assert!(!outcome.content.contains(secret), "{}: {secret}", tool.name);
        }
    }
}

#[test]
fn a_long_list_keeps_the_newest_500_and_says_so() {
    let (_folder, mut db) = sample();
    let kind = db.accounts().unwrap()[0].type_id;
    let account = Account::new("Daily", kind, Currency::CAD);
    db.write(|w| {
        w.create_account(&account)?;
        for n in 0..600 {
            let date = day(2024, 1, 1) + chrono::Duration::days(n);
            w.save_entry(&entry(&account, date, n))?;
        }
        Ok(())
    })
    .unwrap();
    let result = ok(
        &db,
        "account_history",
        json!({ "account_id": account.id.to_string() }),
    );
    let entries = result["entries"].as_array().unwrap();
    assert_eq!(entries.len(), MAX_ROWS);
    assert_eq!(entries[0]["balance"]["amount"], json!("100"));
    assert_eq!(entries[499]["balance"]["amount"], json!("599"));
    assert_eq!(
        result["entries_cut"],
        json!("Only the newest 500 of 600 rows of entries are here.")
    );
}

#[test]
fn a_missing_rate_is_said_and_never_fetched() {
    let folder = tempfile::tempdir().unwrap();
    let mut db = crate::files::create_new(&folder.path().join("new.db")).unwrap();
    let kind = db.account_types().unwrap()[0].id;
    let account = Account::new("US cash", kind, Currency::USD);
    db.write(|w| {
        w.create_account(&account)?;
        w.save_entry(&entry(&account, day(2026, 1, 31), 100))?;
        Ok(())
    })
    .unwrap();

    for name in ["net_worth", "allocation"] {
        let result = ok(&db, name, json!({ "currency": "CAD" }));
        let text = result["missing_rate"].as_str().unwrap();
        assert!(text.contains("USD to CAD"), "{name}: {text}");
    }
    let history = ok(&db, "net_worth_history", json!({}));
    assert!(history["points"][0]["missing_rate"].is_string());
    let list = ok(&db, "list_accounts", json!({}));
    assert!(list["missing_rates"].is_array());
    assert!(db.fx_rates().unwrap().is_empty());

    db.write(|w| {
        w.save_fx_rate(&FxRate::new(
            day(2026, 1, 1),
            Currency::USD,
            Currency::CAD,
            Decimal::new(125, 2),
            FxSource::Manual,
        ))
        .map(|_| ())
    })
    .unwrap();
    let result = ok(&db, "net_worth", json!({ "currency": "CAD" }));
    assert_eq!(
        result["net_worth"],
        json!({ "amount": "125", "currency": "CAD" })
    );
}

#[test]
fn bad_input_is_an_outcome_that_says_what_was_wrong() {
    let (_folder, db) = sample();
    let cases = [
        ("delete_account", json!({}), "no lookup"),
        ("net_worth", json!([1]), "object"),
        ("net_worth", json!({ "day": "2026-01-01" }), "no input"),
        ("net_worth", json!({ "date": "June" }), "YYYY-MM-DD"),
        ("net_worth", json!({ "date": "2027-01-01" }), "after today"),
        ("net_worth", json!({ "currency": "EUR" }), "CAD or USD"),
        ("net_worth", json!({ "split_by": "colour" }), "split"),
        (
            "net_worth_history",
            json!({ "from": "2026-02-01", "to": "2026-01-01" }),
            "after",
        ),
        ("account_history", json!({}), "needed"),
        ("account_history", json!({ "to": "2027-01-01" }), "needed"),
        (
            "net_worth_history",
            json!({ "to": "2027-01-01" }),
            "after today",
        ),
        (
            "net_worth_history",
            json!({ "from": "+12000-01-01" }),
            "YYYY-MM-DD",
        ),
        (
            "account_history",
            json!({ "account_id": "nope" }),
            "no account",
        ),
        (
            "holdings",
            json!({ "account_id": "01890000-0000-7000-8000-000000000000" }),
            "no account",
        ),
        ("income", json!({ "from_year": "2025" }), "year"),
    ];
    for (name, input, expected) in cases {
        let outcome = run_tool(&db, name, &input, today());
        assert!(outcome.is_error, "{name} {input}");
        assert!(outcome.content.contains(expected), "{}", outcome.content);
    }
}

#[test]
fn definitions_and_instructions_hold_no_data() {
    let tools = tool_definitions();
    assert_eq!(tools.len(), 10);
    for tool in &tools {
        assert_eq!(tool.input_schema["type"], json!("object"));
        assert!(!tool.description.is_empty());
    }
    let text = instructions(today(), Currency::USD);
    assert!(text.contains("2026-06-15") && text.contains("USD"));
    assert!(!text.contains('{'));
}

#[test]
fn a_part_owned_debt_is_negative_and_earlier_dates_have_no_figures() {
    let folder = tempfile::tempdir().unwrap();
    let mut db = crate::files::create_new(&folder.path().join("new.db")).unwrap();
    let mortgage = db
        .account_types()
        .unwrap()
        .into_iter()
        .find(|t| t.name == "Mortgage")
        .unwrap();
    let mut account = Account::new("Half a mortgage", mortgage.id, Currency::CAD);
    account.default_ownership = Ownership::new(Decimal::new(5, 1)).unwrap();
    db.write(|w| {
        w.create_account(&account)?;
        w.save_entry(&entry(&account, day(2026, 1, 31), 1000))?;
        Ok(())
    })
    .unwrap();

    let id = account.id.to_string();
    let list = ok(&db, "list_accounts", json!({}));
    assert_eq!(list["accounts"][0]["balance"]["amount"], json!("-1000"));
    let history = ok(
        &db,
        "account_history",
        json!({ "account_id": id.to_uppercase() }),
    );
    assert_eq!(history["entries"][0]["balance"]["amount"], json!("-1000"));
    assert_eq!(history["entries"][0]["your_share"]["amount"], json!("-500"));
    let worth = ok(&db, "net_worth", json!({}));
    assert_eq!(worth["net_worth"]["amount"], json!("-500"));
    let held = ok(&db, "holdings", json!({}));
    assert!(held["note"].is_string());

    for name in ["net_worth", "allocation"] {
        let result = ok(&db, name, json!({ "date": "2025-12-31" }));
        assert!(result["no_data"].as_str().unwrap().contains("2026-01-31"));
        assert!(result.get("net_worth").is_none());
    }
}

#[test]
fn an_estimated_past_allocation_says_so() {
    let mut db = Db::open_in_memory().unwrap();
    let date = day(2024, 3, 31);
    let types = db.account_types().unwrap();
    let investment = types.iter().find(|t| t.name == "Investment").unwrap();
    let account = Account::new("Brokerage", investment.id, Currency::CAD);
    let value = Money::new(Decimal::from(1000), Currency::CAD);
    let parts = vec![EntryPart::new(PartKind::Invested, value)];
    let classes = db.asset_classes().unwrap();
    let us = classes.iter().find(|c| c.name == "US equity").unwrap().id;
    let mix = crate::past_mix::PastMixPeriod {
        from: day(2024, 1, 1),
        to: day(2024, 6, 30),
        shares: vec![(us, Decimal::ONE)],
    };
    db.write(|w| {
        w.create_account(&account)?;
        w.save_entry(&Entry::new(&account, date, parts))?;
        w.replace_past_mix(&[mix])
    })
    .unwrap();
    let result = ok(&db, "allocation", json!({ "date": "2024-03-31" }));
    let rows = result["classes"].as_array().unwrap();
    assert!(!rows.is_empty());
    assert!(
        rows.iter().all(|r| r["estimated"] == json!(true)),
        "{rows:?}"
    );
}

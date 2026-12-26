//! Draft entries (spec 039). All data is made up.

use chrono::NaiveDate;
use rust_decimal::Decimal;
use serde_json::{Value, json};
use tempfile::TempDir;

use super::*;
use crate::db::Db;
use crate::model::{Account, Category, Entry, EntryPart, PartKind};
use crate::money::{Currency, Money, Ownership};
use crate::screens::{DraftBasis, DraftEntry, DraftPick, LineChoice, draft_form, draft_row};
use crate::screens::{DraftRow, save_drafts, undo_drafts};
use crate::store::Queries;

fn day(y: i32, m: u32, d: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(y, m, d).unwrap()
}

fn today() -> NaiveDate {
    day(2026, 6, 15)
}

/// A new database with one account of the first asset type whose balances are
/// `kind`, holding `amount` CAD on 2026-05-31, half owned.
fn one(kind: PartKind, amount: i64) -> (TempDir, Db, Account) {
    let folder = tempfile::tempdir().unwrap();
    let mut db = crate::files::create_new(&folder.path().join("new.db")).unwrap();
    let account_type = db
        .account_types()
        .unwrap()
        .into_iter()
        .find(|t| t.category == Category::Asset && t.default_part_kind == kind)
        .unwrap();
    let account = Account::new("Example Savings", account_type.id, Currency::CAD);
    db.write(|w| w.create_account(&account)).unwrap();
    let mut entry = Entry::new(&account, day(2026, 5, 31), vec![cash(kind, amount)]);
    entry.ownership = Ownership::new(Decimal::new(5, 1)).unwrap();
    db.write(|w| w.save_entry(&entry)).unwrap();
    (folder, db, account)
}

fn cash(kind: PartKind, amount: i64) -> EntryPart {
    EntryPart::new(kind, Money::new(Decimal::from(amount), Currency::CAD))
}

fn propose(db: &Db, drafts: Value) -> ToolOutcome {
    run_tool(db, "propose_entries", &json!({ "drafts": drafts }), today())
}

fn drafted(db: &Db, drafts: Value) -> Vec<DraftEntry> {
    let outcome = propose(db, drafts);
    assert!(!outcome.is_error, "{}", outcome.content);
    outcome.drafts
}

fn balance(account: &Account, date: &str, amount: &str, currency: &str) -> Value {
    json!({
        "account_id": account.id.to_string(),
        "date": date,
        "balance": { "amount": amount, "currency": currency },
    })
}

fn rows(db: &Db, drafts: Vec<DraftEntry>) -> (Vec<DraftRow>, Vec<(DraftEntry, DraftBasis)>) {
    drafts
        .into_iter()
        .map(|d| {
            let (row, basis) = draft_row(db, &d).unwrap();
            (row, (d, basis))
        })
        .unzip()
}

fn pick(row: u32) -> DraftPick {
    DraftPick {
        row,
        lines: Vec::new(),
    }
}

fn entries(db: &Db, account: &Account) -> Vec<Entry> {
    let mut list = db.entries_for_account(account.id).unwrap();
    list.sort_by_key(|e| e.date);
    list
}

fn totals(e: &Entry) -> Decimal {
    e.parts.iter().map(|p| p.value.amount).sum()
}

#[test]
fn drafting_writes_nothing_and_ok_saves_with_the_ownership_kept() {
    let (_folder, mut db, account) = one(PartKind::Cash, 1000);
    let drafts = drafted(
        &db,
        json!([balance(&account, "2026-06-10", "1,500.00", "CAD")]),
    );
    let (card, kept) = rows(&db, drafts);
    assert_eq!(entries(&db, &account).len(), 1);
    assert_eq!(card[0].current[0].text, "1,000.00");
    assert_eq!(card[0].drafted[0].text, "1,500.00");
    assert_eq!(card[0].change.as_ref().unwrap().text, "+500.00");
    assert!(card[0].blocked.is_none() && card[0].replaces.is_empty());

    let undo = save_drafts(&mut db, &kept, &[pick(0)]).unwrap();
    let saved = entries(&db, &account);
    assert_eq!(saved.len(), 2);
    assert_eq!(totals(&saved[1]), Decimal::from(1500));
    assert_eq!(saved[1].ownership.value(), Decimal::new(5, 1));

    assert!(undo_drafts(&mut db, &undo).unwrap().is_empty());
    assert_eq!(entries(&db, &account).len(), 1);
}

#[test]
fn a_replaced_entry_is_shown_and_put_back_by_undo() {
    let (_folder, mut db, account) = one(PartKind::Cash, 1000);
    let drafts = drafted(&db, json!([balance(&account, "2026-05-31", "900", "CAD")]));
    let (card, kept) = rows(&db, drafts);
    assert_eq!(card[0].replaces[0].text, "1,000.00");

    let undo = save_drafts(&mut db, &kept, &[pick(0)]).unwrap();
    assert_eq!(totals(&entries(&db, &account)[0]), Decimal::from(900));
    assert!(undo_drafts(&mut db, &undo).unwrap().is_empty());
    let back = entries(&db, &account);
    assert_eq!(back.len(), 1);
    assert_eq!(totals(&back[0]), Decimal::from(1000));
}

#[test]
fn undo_leaves_an_entry_changed_since_and_names_it() {
    let (_folder, mut db, account) = one(PartKind::Cash, 1000);
    let drafts = drafted(&db, json!([balance(&account, "2026-06-10", "1500", "CAD")]));
    let (_, kept) = rows(&db, drafts);
    let undo = save_drafts(&mut db, &kept, &[pick(0)]).unwrap();
    let mut changed = entries(&db, &account).pop().unwrap();
    changed.parts = vec![cash(PartKind::Cash, 1600)];
    db.write(|w| w.save_entry(&changed)).unwrap();

    let left = undo_drafts(&mut db, &undo).unwrap();
    assert_eq!(left.len(), 1);
    assert!(
        left[0].starts_with("Example Savings on 2026-06-10"),
        "{left:?}"
    );
    assert_eq!(totals(&entries(&db, &account)[1]), Decimal::from(1600));
}

#[test]
fn a_row_changed_after_the_card_is_not_saved() {
    let (_folder, mut db, account) = one(PartKind::Cash, 1000);
    let drafts = drafted(&db, json!([balance(&account, "2026-06-10", "1500", "CAD")]));
    let (shown, kept) = rows(&db, drafts);
    assert!(!crate::screens::drafts_changed(&db, &kept, &shown, &[pick(0)]).unwrap());
    let typed = Entry::new(&account, day(2026, 6, 10), vec![cash(PartKind::Cash, 7)]);
    db.write(|w| w.save_entry(&typed)).unwrap();

    assert!(crate::screens::drafts_changed(&db, &kept, &shown, &[pick(0)]).unwrap());
    let error = save_drafts(&mut db, &kept, &[pick(0)]).unwrap_err();
    assert!(error.message.contains("changed"), "{}", error.message);
    assert_eq!(totals(&entries(&db, &account)[1]), Decimal::from(7));
}

#[test]
fn rows_that_would_lose_or_mislead_cannot_be_ticked() {
    let (_folder, mut db, account) = one(PartKind::Cash, 1000);
    let drafts = drafted(&db, json!([balance(&account, "2026-06-10", "5", "USD")]));
    let (card, kept) = rows(&db, drafts);
    assert_eq!(
        card[0].blocked.as_deref(),
        Some("The statement is in USD and this account is in CAD.")
    );
    assert!(save_drafts(&mut db, &kept, &[pick(0)]).is_err());

    let mut split = Entry::new(&account, day(2026, 6, 1), vec![cash(PartKind::Cash, 1)]);
    split.parts.push(cash(PartKind::Invested, 2));
    db.write(|w| w.save_entry(&split)).unwrap();
    let drafts = drafted(&db, json!([balance(&account, "2026-06-10", "5", "CAD")]));
    let (card, _) = rows(&db, drafts);
    assert!(
        card[0]
            .blocked
            .as_ref()
            .unwrap()
            .contains("several balances")
    );
    assert_eq!(entries(&db, &account).len(), 2);
}

#[test]
fn a_bad_draft_goes_back_to_the_model_and_none_is_recorded() {
    let (_folder, db, account) = one(PartKind::Cash, 1000);
    let good = balance(&account, "2026-06-10", "5", "CAD");
    for (bad, says) in [
        (balance(&account, "2027-01-01", "5", "CAD"), "after today"),
        (balance(&account, "June", "5", "CAD"), "YYYY-MM-DD"),
        (balance(&account, "2026-06-10", "lots", "CAD"), "number"),
        (balance(&account, "2026-06-10", "5", "dollars"), "3-letter"),
        (json!({ "account_id": "nope" }), "account ID"),
        (json!({ "account_id": account.id.to_string() }), "either"),
        (
            json!({ "account_id": account.id.to_string(), "holdings": { "holdings": [
                { "kind": "cash", "currency": "CAD", "value": 5.5 }
            ] } }),
            "as a string",
        ),
    ] {
        let outcome = propose(&db, json!([good, bad]));
        assert!(outcome.is_error && outcome.drafts.is_empty(), "{says}");
        assert!(outcome.content.contains(says), "{}", outcome.content);
    }
}

#[test]
fn no_date_means_today_and_a_later_draft_replaces_an_earlier_one() {
    let (_folder, db, account) = one(PartKind::Cash, 1000);
    let undated = |amount: &str| {
        json!({
            "account_id": account.id.to_string(),
            "balance": { "amount": amount, "currency": "CAD" },
        })
    };
    let drafts = drafted(&db, json!([undated("1"), undated("2")]));
    assert_eq!(drafts.len(), 1);
    let (card, _) = rows(&db, drafts);
    assert!(card[0].date_missing);
    assert_eq!(card[0].date, "2026-06-15");
    assert_eq!(card[0].drafted[0].text, "2.00");
}

#[test]
fn holdings_need_a_class_for_a_new_security_then_save_and_undo() {
    let (_folder, mut db, account) = one(PartKind::Invested, 1000);
    let drafts = drafted(
        &db,
        json!([{
            "account_id": account.id.to_string(),
            "date": "2026-06-10",
            "holdings": { "statement_total": "1300.00", "holdings": [
                { "symbol": "EXA", "name": "Example Fund", "kind": "invested",
                  "currency": "CAD", "value": "1200.00" },
                { "kind": "cash", "currency": "CAD", "value": "100.00" }
            ] }
        }]),
    );
    let (card, kept) = rows(&db, drafts);
    assert!(card[0].holdings && card[0].blocked.is_none());
    assert_eq!(card[0].drafted[0].text, "1,300.00");
    assert_eq!(
        card[0].note,
        "Statement total 1300 CAD".replace("1300", "1,300.00")
    );
    assert_eq!(card[0].lines[0].status, "new");
    let securities = db.securities().unwrap().len();

    let error = save_drafts(&mut db, &kept, &[pick(0)]).unwrap_err();
    assert!(error.message.contains("Pick a class"), "{}", error.message);
    assert_eq!(db.securities().unwrap().len(), securities);
    assert_eq!(entries(&db, &account).len(), 1);

    let class_id = db.asset_classes().unwrap()[0].id.to_string();
    let picks = DraftPick {
        row: 0,
        lines: vec![LineChoice {
            position: 1,
            security_id: String::new(),
            class_id,
        }],
    };
    let undo = save_drafts(&mut db, &kept, &[picks]).unwrap();
    let saved = entries(&db, &account).pop().unwrap();
    assert_eq!(saved.holdings.len(), 2);
    assert_eq!(totals(&saved), Decimal::from(1300));
    assert_eq!(saved.ownership.value(), Decimal::new(5, 1));

    // A plain balance would now wipe the holdings.
    let drafts = drafted(&db, json!([balance(&account, "2026-06-12", "5", "CAD")]));
    let (card, _) = rows(&db, drafts);
    assert!(card[0].blocked.as_ref().unwrap().contains("holdings"));

    assert!(undo_drafts(&mut db, &undo).unwrap().is_empty());
    assert_eq!(entries(&db, &account).len(), 1);
    // The new security stays.
    assert!(db.securities().unwrap().len() > securities);
}

#[test]
fn edit_fills_the_entry_form_with_the_draft() {
    let (_folder, db, account) = one(PartKind::Cash, 1000);
    let drafts = drafted(&db, json!([balance(&account, "2026-06-10", "1500", "CAD")]));
    let edit = draft_form(&db, &drafts[0], today()).unwrap();
    assert_eq!(edit.paste, None);
    assert_eq!(edit.form.input.id, "");
    assert_eq!(edit.form.input.date, "2026-06-10");
    assert_eq!(edit.form.input.ownership, "50");
    assert_eq!(edit.form.input.balances[0].amount, "1500");

    // The same date opens the entry that would be replaced.
    let drafts = drafted(&db, json!([balance(&account, "2026-05-31", "900", "CAD")]));
    let edit = draft_form(&db, &drafts[0], today()).unwrap();
    assert!(!edit.form.input.id.is_empty());
    assert_eq!(edit.form.input.balances[0].amount, "900");
}

#[test]
fn an_entry_that_cannot_be_totalled_still_says_it_would_be_replaced() {
    let (_folder, mut db, account) = one(PartKind::Cash, 1000);
    let mut foreign = entries(&db, &account).remove(0);
    let dollars = Money::new(Decimal::from(40), Currency::USD);
    foreign.parts = vec![EntryPart::new(PartKind::Cash, dollars)];
    db.write(|w| w.save_entry(&foreign)).unwrap();
    let drafts = drafted(&db, json!([balance(&account, "2026-05-31", "9", "CAD")]));
    let (card, _) = rows(&db, drafts);
    assert_eq!(card[0].replaces[0].text, "40.00");
    assert_eq!(card[0].current[0].currency, "USD");
    assert!(card[0].change.is_none());
}

#[test]
fn a_comma_is_only_ever_a_thousands_separator() {
    let (_folder, db, account) = one(PartKind::Cash, 1000);
    for amount in ["1 234,56", "1.234,56", "12,5"] {
        let outcome = propose(&db, json!([balance(&account, "2026-06-10", amount, "CAD")]));
        assert!(outcome.is_error, "{amount}");
        let holdings = json!({
            "account_id": account.id.to_string(),
            "holdings": { "holdings": [ { "kind": "cash", "currency": "CAD", "value": amount } ] },
        });
        assert!(propose(&db, json!([holdings])).is_error, "{amount}");
    }
    let drafts = drafted(
        &db,
        json!([balance(&account, "2026-06-10", "1,234,567.8", "CAD")]),
    );
    let (card, _) = rows(&db, drafts);
    assert_eq!(card[0].drafted[0].text, "1,234,567.80");
}

#[test]
fn accounts_that_disagree_about_a_new_security_save_nothing() {
    let (_folder, mut db, account) = one(PartKind::Invested, 1000);
    let other = Account::new("Example Brokerage", account.type_id, Currency::CAD);
    db.write(|w| w.create_account(&other)).unwrap();
    let draft = |id: &Account, currency: &str| {
        json!({
            "account_id": id.id.to_string(),
            "date": "2026-06-10",
            "holdings": { "holdings": [
                { "symbol": "EXA", "name": "Example Fund", "kind": "invested",
                  "currency": currency, "value": "10" }
            ] },
        })
    };
    let drafts = drafted(&db, json!([draft(&account, "CAD"), draft(&other, "USD")]));
    let (_, kept) = rows(&db, drafts);
    let class_id = db.asset_classes().unwrap()[0].id.to_string();
    let picks = |row| DraftPick {
        row,
        lines: vec![LineChoice {
            position: 1,
            security_id: String::new(),
            class_id: class_id.clone(),
        }],
    };
    let securities = db.securities().unwrap().len();
    let error = save_drafts(&mut db, &kept, &[picks(0), picks(1)]).unwrap_err();
    assert!(error.message.contains("differently"), "{}", error.message);
    assert_eq!(db.securities().unwrap().len(), securities);
    assert_eq!(entries(&db, &account).len(), 1);
    assert_eq!(entries(&db, &other).len(), 0);

    // Where they agree, it is made once.
    let drafts = drafted(&db, json!([draft(&account, "CAD"), draft(&other, "CAD")]));
    let (_, kept) = rows(&db, drafts);
    let undo = save_drafts(&mut db, &kept, &[picks(0), picks(1)]).unwrap();
    assert_eq!(db.securities().unwrap().len(), securities + 1);
    assert!(undo_drafts(&mut db, &undo).unwrap().is_empty());
    assert_eq!(entries(&db, &other).len(), 0);
}

//! `propose_entries`, the one tool that isn't a lookup (spec 039): it checks
//! the model's drafts and hands them back for the review card. It takes `&Db`,
//! so it can't write.

use chrono::NaiveDate;
use serde_json::{Map, Value, json};

use crate::db::Db;
use crate::ids::AccountId;
use crate::model::Category;
use crate::money::{Currency, parse_decimal};
use crate::screens::{DraftEntry, DraftFigure, read_pasted_holdings};
use crate::store::Queries;

pub(super) const PROPOSE: &str = "propose_entries";

pub(super) const DESCRIPTION: &str = "Draft balances or holdings from a statement or figures the \
user gave, for the user to review. Nothing is saved until the user presses OK on the card NeWT \
shows. Get account IDs from list_accounts. Each draft has either `balance` or `holdings`, never \
both. Give a debt's balance as the positive amount owed. Write every amount as a string, with a \
period for decimals. Leave \
`date` out when the statement has none. Don't draft for an account that isn't listed: tell the \
user which balances you couldn't place.";

pub(super) fn input_schema() -> Value {
    let text = |description: &str| json!({ "type": "string", "description": description });
    let line = json!({
        "type": "object",
        "properties": {
            "symbol": text("Ticker as printed; leave out if none."),
            "exchange": text("Only if the statement names one."),
            "name": text("Name of the fund or stock; leave out for cash."),
            "kind": { "type": "string", "enum": ["invested", "cash_like", "cash"] },
            "currency": text("3-letter code."),
            "value": text("Market value in that currency."),
            "units": text("Units held, if shown."),
            "cost": text("Total cost basis of the position, if shown. Not a per-unit price."),
            "class": text(
                "Guess: Canadian equity, US equity, International equity, Fixed income, \
                 Real estate, Cash or Other."
            ),
        },
        "required": ["kind", "currency", "value"],
    });
    json!({
        "type": "object",
        "properties": {
            "drafts": {
                "type": "array",
                "items": {
                    "type": "object",
                    "properties": {
                        "account_id": text("An ID from list_accounts."),
                        "date": text("The statement's date, as YYYY-MM-DD."),
                        "balance": {
                            "type": "object",
                            "properties": {
                                "amount": text("The whole balance of the account."),
                                "currency": text("3-letter code."),
                            },
                            "required": ["amount", "currency"],
                        },
                        "holdings": {
                            "type": "object",
                            "description": "Every holding in the account. `cash` is a cash \
                                balance, `cash_like` a money market fund.",
                            "properties": {
                                "statement_total": text("The account's total on the statement."),
                                "holdings": { "type": "array", "items": line },
                            },
                            "required": ["holdings"],
                        },
                    },
                    "required": ["account_id"],
                },
            },
        },
        "required": ["drafts"],
        "additionalProperties": false,
    })
}

fn only_keys(object: &Map<String, Value>, keys: &[&str]) -> Result<(), String> {
    match object.keys().find(|k| !keys.contains(&k.as_str())) {
        Some(k) => Err(format!("There is no input called \"{k}\".")),
        None => Ok(()),
    }
}

/// Whether every comma in `text` separates thousands, so that `1 234,56` or
/// `1.234,56` is never read as another number.
fn plain_commas(text: &str) -> bool {
    let (whole, fraction) = text.split_once('.').unwrap_or((text, ""));
    let mut groups = whole.split(',').skip(1);
    !fraction.contains(',')
        && groups.all(|g| g.chars().take_while(char::is_ascii_digit).count() == 3)
}

const COMMAS: &str = "Write decimals with a period, such as 1234.56.";

/// Amounts must arrive as text: a JSON number would pass through a float.
fn no_numbers(value: &Value) -> Result<(), String> {
    match value {
        Value::Number(_) => Err("Write every amount and number of units as a string.".into()),
        Value::Array(list) => list.iter().try_for_each(no_numbers),
        Value::Object(map) => map.iter().try_for_each(|(key, v)| {
            let amount = matches!(key.as_str(), "value" | "units" | "cost" | "statement_total");
            match v.as_str() {
                Some(text) if amount && !plain_commas(text) => Err(COMMAS.to_string()),
                _ => no_numbers(v),
            }
        }),
        _ => Ok(()),
    }
}

fn text<'a>(object: &'a Map<String, Value>, key: &str) -> Option<&'a str> {
    object
        .get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|t| !t.is_empty())
}

fn read_one(db: &Db, value: &Value, today: NaiveDate) -> Result<DraftEntry, String> {
    const UNREADABLE: &str = "NeWT couldn't read the database.";
    let draft = value.as_object().ok_or("A draft must be an object.")?;
    only_keys(draft, &["account_id", "date", "balance", "holdings"])?;
    let account_id: AccountId = text(draft, "account_id")
        .ok_or("A draft needs an account_id.")?
        .parse()
        .map_err(|_| "That isn't an account ID from list_accounts.")?;
    let account = db
        .account(account_id)
        .map_err(|_| "There is no account with that ID.")?;
    let name = &account.name;
    let date = text(draft, "date")
        .map(|d| {
            NaiveDate::parse_from_str(d, "%Y-%m-%d")
                .map_err(|_| format!("{name}: give the date as YYYY-MM-DD."))
        })
        .transpose()?;
    let date_missing = date.is_none();
    let date = date.unwrap_or(today);
    if date > today {
        return Err(format!("{name}: the date can't be after today."));
    }
    if account.closed_on.is_some_and(|c| date >= c) {
        return Err(format!("{name} was closed by that date."));
    }
    let figure = match (draft.get("balance"), draft.get("holdings")) {
        (Some(balance), None) => {
            let balance = balance.as_object().ok_or("`balance` must be an object.")?;
            only_keys(balance, &["amount", "currency"])?;
            let amount = text(balance, "amount")
                .ok_or_else(|| format!("{name}: give the amount as a string."))?;
            if !plain_commas(amount) {
                return Err(format!("{name}: {COMMAS}"));
            }
            let amount: String = amount
                .chars()
                .filter(|c| !matches!(c, ',' | ' ' | '$'))
                .collect();
            let amount = parse_decimal("amount", &amount)
                .map_err(|_| format!("{name}: the amount doesn't read as a number."))?;
            let currency = text(balance, "currency")
                .and_then(|c| Currency::new(&c.to_uppercase()).ok())
                .ok_or_else(|| format!("{name}: give a 3-letter currency code."))?;
            DraftFigure::Balance { amount, currency }
        }
        (None, Some(holdings)) => {
            let mut holdings = holdings
                .as_object()
                .ok_or("`holdings` must be an object.")?
                .clone();
            no_numbers(&Value::Object(holdings.clone()))?;
            let category = db
                .account_type(account.type_id)
                .map_err(|_| UNREADABLE)?
                .category;
            if category != Category::Asset {
                return Err(format!("{name} is a debt: draft a balance."));
            }
            holdings.insert("newt_holdings".to_string(), json!(1));
            let json = Value::Object(holdings).to_string();
            let review = read_pasted_holdings(db, &account_id.to_string(), &json, &[], "")
                .map_err(|_| UNREADABLE)?;
            let mut problems = review.problems;
            problems.extend(
                review
                    .lines
                    .iter()
                    .filter(|l| l.status == "problem")
                    .map(|l| format!("line {}: {}", l.position, l.message)),
            );
            if !problems.is_empty() {
                return Err(format!("{name}: {}", problems.join(" ")));
            }
            DraftFigure::Holdings { json }
        }
        _ => return Err(format!("{name}: give either `balance` or `holdings`.")),
    };
    Ok(DraftEntry {
        account_id,
        date,
        date_missing,
        figure,
    })
}

/// Checks every draft. One that is wrong means none is recorded, so the model
/// sends the whole list again.
pub(super) fn propose(db: &Db, input: &Value, today: NaiveDate) -> Result<Vec<DraftEntry>, String> {
    let fields = input.as_object().ok_or("The input must be an object.")?;
    only_keys(fields, &["drafts"])?;
    let list = fields
        .get("drafts")
        .and_then(Value::as_array)
        .filter(|l| !l.is_empty())
        .ok_or("Give a list of drafts.")?;
    if list.len() > super::MAX_ROWS {
        return Err("That is too many drafts at once.".to_string());
    }
    let mut drafts = Vec::new();
    let mut problems = Vec::new();
    for value in list {
        match read_one(db, value, today) {
            Ok(draft) => add(&mut drafts, draft),
            Err(problem) => problems.push(problem),
        }
    }
    if problems.is_empty() {
        Ok(drafts)
    } else {
        Err(format!("Nothing was drafted. {}", problems.join(" ")))
    }
}

/// Adds a draft, replacing an earlier one for the same account and date.
pub fn add(drafts: &mut Vec<DraftEntry>, draft: DraftEntry) {
    match drafts
        .iter_mut()
        .find(|d| d.account_id == draft.account_id && d.date == draft.date)
    {
        Some(old) => *old = draft,
        None => drafts.push(draft),
    }
}

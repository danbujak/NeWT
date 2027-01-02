//! The nine lookups, and how Claude is told about them and about drafting.

use std::collections::{BTreeMap, HashMap};

use chrono::{Datelike, NaiveDate};
use rust_decimal::Decimal;
use serde_json::{Map, Value, json};

use super::{MAX_ROWS, drafts};
use crate::calc::{Ledger, RollupBy, RollupKey};
use crate::db::Db;
use crate::error::Error;
use crate::model::Account;
use crate::money::{Currency, Money};
use crate::screens::percent_of_fraction;
use crate::screens::{
    Amount, DraftEntry, Grouping, IncomeTableRowKind, ScreenError, account_detail,
    accounts_overview_on, allocation_screen, dashboard_currency, history_dates, holding_rows,
    income_screen, milestones_screen, retirement_screen, series_screen, simulation_screen,
};
use crate::store::Queries;

/// A lookup as the model is told about it.
#[derive(Clone, Debug, PartialEq)]
pub struct ToolDefinition {
    pub name: &'static str,
    pub description: &'static str,
    /// The JSON Schema of its input.
    pub input_schema: Value,
}

/// What one lookup gave.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ToolOutcome {
    /// The JSON to send to the model.
    pub content: String,
    /// One plain line saying what was looked up, for the pane.
    pub summary: String,
    pub is_error: bool,
    /// What `propose_entries` drafted, for the review card. Nothing is saved.
    pub drafts: Vec<DraftEntry>,
}

fn object(properties: Value, required: &[&str]) -> Value {
    json!({
        "type": "object",
        "properties": properties,
        "required": required,
        "additionalProperties": false,
    })
}

fn date_field(description: &str) -> Value {
    json!({ "type": "string", "description": format!("{description}, as YYYY-MM-DD.") })
}

fn currency_field() -> Value {
    json!({
        "type": "string",
        "enum": ["CAD", "USD"],
        "description": "Defaults to the user's display currency."
    })
}

/// The lookups, in the order they are sent.
pub fn tool_definitions() -> Vec<ToolDefinition> {
    let tool = |name, description, input_schema| ToolDefinition {
        name,
        description,
        input_schema,
    };
    vec![
        tool(
            "list_accounts",
            "Every account: ID, name, institution, type, category (asset or liability), tax \
             treatment, currency, ownership percent, whether it is closed, its latest balance \
             and date, and whether it has holdings. The balance is the whole account, before the \
             ownership share, in the account's own currency; a debt's is negative; a closed \
             account has none.",
            object(json!({}), &[]),
        ),
        tool(
            "net_worth",
            "Net worth, assets and liabilities on a date, split one way. Debts count \
             against it. Split by type, cash held inside an investment account counts with \
             that account's type; use allocation for all cash.",
            object(
                json!({
                    "date": date_field("Defaults to today"),
                    "currency": currency_field(),
                    "split_by": {
                        "type": "string",
                        "enum": ["type", "category", "institution", "tax_treatment", "currency", "account"],
                        "description": "Defaults to type."
                    },
                }),
                &[],
            ),
        ),
        tool(
            "net_worth_history",
            "Net worth at each saved snapshot and today, with the change from the one before. \
             Use it for how net worth changed over time.",
            object(
                json!({
                    "from": date_field("First date wanted; defaults to the start"),
                    "to": date_field("Last date wanted; defaults to today"),
                    "currency": currency_field(),
                }),
                &[],
            ),
        ),
        tool(
            "account_history",
            "One account's entries: the date, the whole balance in the account's currency and \
             the user's share in the display currency. A debt's amounts are negative.",
            object(
                json!({
                    "account_id": { "type": "string", "description": "An ID from list_accounts." },
                    "from": date_field("First date wanted; defaults to the start"),
                    "to": date_field("Last date wanted; defaults to today"),
                }),
                &["account_id"],
            ),
        ),
        tool(
            "holdings",
            "The securities and values held on a date, in each security's own currency, for \
             one account or all. Values are the whole holding, before the ownership share. Only \
             itemised holdings are listed: an account that holds just a balance isn't here.",
            object(
                json!({
                    "account_id": {
                        "type": "string",
                        "description": "An ID from list_accounts; leave out for all accounts."
                    },
                    "date": date_field("Defaults to today"),
                }),
                &[],
            ),
        ),
        tool(
            "allocation",
            "Net worth by asset class on a date, with the targets in force then and the \
             amount to move to reach each (positive means buy). A row with \"within\" is part of \
             that class: its shares, target amount and move are measured against what that class holds, \
             so its moves only rearrange that class and are not added to the class's own move.",
            object(
                json!({ "date": date_field("Defaults to today"), "currency": currency_field() }),
                &[],
            ),
        ),
        tool(
            "targets",
            "The net worth milestones (target and actual, by asset class) and the user's \
             series of planned or compared figures. In the display currency. A milestone's date is \
             when its target is for; actual_from says when its actual figures are from. goal is \
             the step to the target from where the milestone before left off, and a percentage \
             in summary is of that step, not of the whole net worth target.",
            object(json!({}), &[]),
        ),
        tool(
            "income",
            "The yearly income figures, in the display currency.",
            object(
                json!({
                    "from_year": { "type": "integer", "description": "Defaults to the first." },
                    "to_year": { "type": "integer", "description": "Defaults to the last." },
                }),
                &[],
            ),
        ),
        tool(
            "retirement",
            "The retirement income levels, how far each is covered, and the sources that pay \
             them, pensions and other income by age, and the saved retirement plans and simulation \
             results. In the display currency, except a plan's amounts, which say their own.",
            object(json!({}), &[]),
        ),
        tool(drafts::PROPOSE, drafts::DESCRIPTION, drafts::input_schema()),
    ]
}

/// What the pane says while the lookup `name` runs, after "Looking up ".
pub fn looking_line(name: &str) -> &'static str {
    match name {
        "list_accounts" => "your accounts",
        "net_worth" => "net worth",
        "net_worth_history" => "net worth over time",
        "account_history" => "one account's history",
        "holdings" => "holdings",
        "allocation" => "allocation",
        "targets" => "targets",
        "income" => "income",
        "retirement" => "retirement",
        drafts::PROPOSE => "what to draft",
        _ => "your figures",
    }
}

/// Why a lookup gave nothing: a line for the model to act on.
struct Failed(String);

/// What the model is told when the database fails: the error's own text can
/// hold paths and SQL.
const UNREADABLE: &str = "NeWT couldn't read the database.";

impl From<Error> for Failed {
    fn from(e: Error) -> Self {
        match e {
            Error::Invalid { message, .. } => Failed(message.to_string()),
            _ => Failed(UNREADABLE.to_string()),
        }
    }
}

impl From<ScreenError> for Failed {
    fn from(e: ScreenError) -> Self {
        // The input is checked here first, so a screen reader only fails on
        // what it reads; a message beside a field is one written for a person.
        match e.field {
            Some(_) => Failed(e.message),
            None => Failed(UNREADABLE.to_string()),
        }
    }
}

type Looked = Result<(String, Value), Failed>;

/// Runs the lookup `name`. A wrong name or input is an outcome with
/// `is_error`, saying what was wrong so the model can ask again.
pub fn run_tool(db: &Db, name: &str, input: &Value, today: NaiveDate) -> ToolOutcome {
    if name == drafts::PROPOSE {
        return propose(db, input, today);
    }
    match look_up(db, name, input, today) {
        Ok((summary, content)) => ToolOutcome {
            content: content.to_string(),
            summary,
            is_error: false,
            drafts: Vec::new(),
        },
        Err(Failed(message)) => ToolOutcome {
            content: json!({ "error": message }).to_string(),
            summary: "A lookup failed".to_string(),
            is_error: true,
            drafts: Vec::new(),
        },
    }
}

fn propose(db: &Db, input: &Value, today: NaiveDate) -> ToolOutcome {
    match drafts::propose(db, input, today) {
        Ok(drafts) => ToolOutcome {
            content: json!({
                "drafted": drafts.len(),
                "note": "Shown to the user to review. Nothing is saved until they press OK.",
            })
            .to_string(),
            summary: match drafts.len() {
                1 => "Drafted 1 entry to review".to_string(),
                n => format!("Drafted {n} entries to review"),
            },
            is_error: false,
            drafts,
        },
        Err(problem) => ToolOutcome {
            content: json!({ "error": problem }).to_string(),
            summary: "A draft was sent back to be corrected".to_string(),
            is_error: true,
            drafts: Vec::new(),
        },
    }
}

fn look_up(db: &Db, name: &str, input: &Value, today: NaiveDate) -> Looked {
    let Some(definition) = tool_definitions().into_iter().find(|t| t.name == name) else {
        return Err(Failed(format!("There is no lookup called \"{name}\".")));
    };
    let input = Input::read(input, &definition.input_schema)?;
    match name {
        "list_accounts" => list_accounts(db, today),
        "net_worth" => net_worth(db, &input, today),
        "net_worth_history" => net_worth_history(db, &input, today),
        "account_history" => account_history(db, &input, today),
        "holdings" => holdings(db, &input, today),
        "allocation" => allocation(db, &input, today),
        "targets" => targets(db, today),
        "income" => income(db, &input, today),
        _ => retirement(db, today),
    }
}

// ---------------------------------------------------------------------------
// Input.

struct Input<'a>(Option<&'a Map<String, Value>>);

impl<'a> Input<'a> {
    fn read(input: &'a Value, schema: &Value) -> Result<Self, Failed> {
        let fields = match input {
            Value::Null => return Ok(Input(None)),
            Value::Object(fields) => fields,
            _ => return Err(Failed("The input must be an object.".to_string())),
        };
        if let Some(unknown) = fields
            .keys()
            .find(|k| schema["properties"].get(k.as_str()).is_none())
        {
            return Err(Failed(format!("There is no input called \"{unknown}\".")));
        }
        Ok(Input(Some(fields)))
    }

    fn get(&self, key: &str) -> Option<&'a Value> {
        self.0.and_then(|f| f.get(key)).filter(|v| !v.is_null())
    }

    fn text(&self, key: &str) -> Result<Option<&'a str>, Failed> {
        match self.get(key) {
            None => Ok(None),
            Some(Value::String(s)) => Ok(Some(s.trim()).filter(|s| !s.is_empty())),
            Some(_) => Err(Failed(format!("\"{key}\" must be text."))),
        }
    }

    fn date(&self, key: &str) -> Result<Option<NaiveDate>, Failed> {
        self.text(key)?
            .map(|t| {
                NaiveDate::parse_from_str(t, "%Y-%m-%d")
                    .ok()
                    .filter(|d| (1..=9999).contains(&d.year()))
                    .ok_or_else(|| Failed(format!("\"{key}\" must be a date as YYYY-MM-DD.")))
            })
            .transpose()
    }

    /// A date to value things on: today unless given, never later.
    fn as_of(&self, today: NaiveDate) -> Result<NaiveDate, Failed> {
        let date = self.date("date")?.unwrap_or(today);
        if date > today {
            return Err(Failed(format!("\"date\" can't be after today, {today}.")));
        }
        Ok(date)
    }

    /// `from` and `to`, neither of them after today.
    fn range(&self, today: NaiveDate) -> Result<(Option<NaiveDate>, Option<NaiveDate>), Failed> {
        let (from, to) = (self.date("from")?, self.date("to")?);
        for (key, date) in [("from", from), ("to", to)] {
            if date.is_some_and(|d| d > today) {
                return Err(Failed(format!("\"{key}\" can't be after today, {today}.")));
            }
        }
        if from.zip(to).is_some_and(|(f, t)| f > t) {
            return Err(Failed("\"from\" is after \"to\".".to_string()));
        }
        Ok((from, to))
    }

    fn year(&self, key: &str) -> Result<Option<i32>, Failed> {
        self.get(key)
            .map(|v| {
                v.as_i64()
                    .and_then(|y| i32::try_from(y).ok())
                    .ok_or_else(|| Failed(format!("\"{key}\" must be a year, such as 2025.")))
            })
            .transpose()
    }

    fn currency(&self, db: &Db) -> Result<Currency, Failed> {
        match self.text("currency")? {
            None => display_currency(db),
            Some("CAD") => Ok(Currency::CAD),
            Some("USD") => Ok(Currency::USD),
            Some(_) => Err(Failed("\"currency\" must be CAD or USD.".to_string())),
        }
    }
}

fn display_currency(db: &Db) -> Result<Currency, Failed> {
    Currency::new(&dashboard_currency(db)?).map_err(Failed::from)
}

// ---------------------------------------------------------------------------
// Output.

/// An amount to the cent, as a string.
fn cents(amount: Decimal) -> String {
    let rounded = amount.round_dp(2).normalize();
    if rounded.is_zero() {
        "0".to_string()
    } else {
        rounded.to_string()
    }
}

fn money(m: Money) -> Value {
    json!({ "amount": cents(m.amount), "currency": m.currency.to_string() })
}

fn shown(a: &Amount) -> Result<Value, Failed> {
    let amount: Decimal = a
        .amount
        .parse()
        .map_err(|_| Failed("An amount couldn't be read.".to_string()))?;
    Ok(json!({ "amount": cents(amount), "currency": a.currency }))
}

fn maybe(a: Option<&Amount>) -> Result<Value, Failed> {
    a.map_or(Ok(Value::Null), shown)
}

fn missing_rate(pairs: &[(Currency, Currency)], date: NaiveDate) -> String {
    let pairs: Vec<String> = pairs.iter().map(|(f, t)| format!("{f} to {t}")).collect();
    format!("No {} rate on or before {date}.", pairs.join(" or "))
}

/// Puts `rows`, oldest first, into `out` under `key`: only the newest
/// [`MAX_ROWS`], with a line saying so when some were left out.
fn put_rows(out: &mut Value, key: &str, mut rows: Vec<Value>) {
    let total = rows.len();
    if total > MAX_ROWS {
        rows.drain(..total - MAX_ROWS);
        out[format!("{key}_cut")] = json!(format!(
            "Only the newest {MAX_ROWS} of {total} rows of {key} are here."
        ));
    }
    out[key] = Value::Array(rows);
}

/// Says so when no balance was entered on or before `date`, so that a zero
/// total doesn't read as a net worth of zero.
fn no_data(ledger: &Ledger, date: NaiveDate) -> Option<String> {
    match ledger.entry_dates().first() {
        Some(first) if *first <= date => None,
        Some(first) => Some(format!(
            "No balances on or before {date}; the first is {first}."
        )),
        None => Some("No balances have been entered.".to_string()),
    }
}

/// The account with this ID, however its letters are cased.
fn find_account(db: &Db, id: &str) -> Result<Account, Failed> {
    db.accounts()?
        .into_iter()
        .find(|a| a.id.to_string().eq_ignore_ascii_case(id))
        .ok_or_else(|| Failed("There is no account with that ID. Use list_accounts.".to_string()))
}

fn span(from: Option<NaiveDate>, to: NaiveDate) -> String {
    match from {
        Some(from) => format!("from {from} to {to}"),
        None => format!("up to {to}"),
    }
}

// ---------------------------------------------------------------------------
// The lookups.

fn list_accounts(db: &Db, today: NaiveDate) -> Looked {
    let currency = display_currency(db)?;
    // The Accounts screen's own rows, so the balances are the ones it shows.
    let overview = accounts_overview_on(
        db,
        today,
        today,
        &currency.to_string(),
        Grouping::TypeInstitution,
        true,
    )?;
    let ledger = Ledger::load(db)?;
    let general = db.general_securities()?;
    let ids: HashMap<String, _> = db
        .accounts()?
        .into_iter()
        .map(|a| (a.id.to_string(), a.id))
        .collect();
    let mut rows: Vec<_> = overview
        .sections
        .iter()
        .flat_map(|s| &s.subsections)
        .flat_map(|s| &s.accounts)
        .chain(&overview.closed)
        .collect();
    rows.sort_by_cached_key(|r| (r.closed_on.is_none(), r.name.to_lowercase()));
    let rows = rows
        .into_iter()
        .map(|r| {
            let has_holdings = ids
                .get(&r.id)
                .and_then(|id| ledger.latest_entry(*id, today))
                .is_some_and(|e| {
                    e.holdings
                        .iter()
                        .any(|h| !general.contains_key(&h.security_id))
                });
            Ok(json!({
                "id": r.id,
                "name": r.name,
                "institution": r.institution,
                "type": r.type_name,
                "category": r.category,
                "tax_treatment": r.tax_treatment,
                "currency": r.currency,
                "ownership_percent": r.ownership_percent,
                "closed_on": r.closed_on,
                "balance": maybe(r.balance.as_ref())?,
                "balance_date": r.updated_on,
                "has_holdings": has_holdings,
            }))
        })
        .collect::<Result<Vec<_>, Failed>>()?;
    let mut out = json!({ "as_of": today.to_string() });
    if !overview.missing_rates.is_empty() {
        out["missing_rates"] = json!(overview.missing_rates);
    }
    // Closed accounts come first, so a cut drops them before open ones.
    put_rows(&mut out, "accounts", rows);
    Ok(("Accounts and their latest balances".to_string(), out))
}

fn net_worth(db: &Db, input: &Input, today: NaiveDate) -> Looked {
    let date = input.as_of(today)?;
    let currency = input.currency(db)?;
    let (by, words) = match input.text("split_by")?.unwrap_or("type") {
        "type" => (RollupBy::AccountType, "type"),
        "category" => (RollupBy::Category, "category"),
        "institution" => (RollupBy::Institution, "institution"),
        "tax_treatment" => (RollupBy::TaxTreatment, "tax treatment"),
        "currency" => (RollupBy::Currency, "currency"),
        "account" => (RollupBy::Account, "account"),
        _ => return Err(Failed("That isn't a way to split net worth.".to_string())),
    };
    let summary = format!("Net worth by {words} on {date}, {currency}");
    let mut out = json!({ "date": date.to_string(), "currency": currency.to_string() });
    let ledger = Ledger::load(db)?;
    if let Some(why) = no_data(&ledger, date) {
        out["no_data"] = json!(why);
        return Ok((summary, out));
    }
    let valuation = match ledger.net_worth(date, currency) {
        Ok(v) => v,
        Err(Error::MissingFxRates { pairs, .. }) => {
            out["missing_rate"] = json!(missing_rate(&pairs, date));
            return Ok((summary, out));
        }
        Err(e) => return Err(e.into()),
    };
    let types: HashMap<_, _> = db
        .account_types()?
        .into_iter()
        .map(|t| (t.id, t.name))
        .collect();
    let treatments: HashMap<_, _> = db
        .tax_treatments()?
        .into_iter()
        .map(|t| (t.id, t.name))
        .collect();
    let accounts: HashMap<_, _> = db.accounts()?.into_iter().map(|a| (a.id, a.name)).collect();
    let rows = valuation
        .rollup(by)
        .into_iter()
        .map(|(key, total)| {
            let name = match key {
                RollupKey::AccountType(id) => types.get(&id).cloned(),
                RollupKey::Category(c) => Some(c.to_string()),
                RollupKey::Institution(name) => name,
                RollupKey::TaxTreatment(id) => id.and_then(|id| treatments.get(&id).cloned()),
                RollupKey::Currency(c) => Some(c.to_string()),
                RollupKey::Account(id) => accounts.get(&id).cloned(),
                _ => None,
            };
            json!({
                "name": name.unwrap_or_else(|| "Not set".to_string()),
                "net": money(total),
            })
        })
        .collect();
    out["net_worth"] = money(valuation.net_worth);
    out["assets"] = money(valuation.assets());
    out["liabilities_owed"] = money(valuation.liabilities());
    put_rows(&mut out, "split", rows);
    Ok((summary, out))
}

fn net_worth_history(db: &Db, input: &Input, today: NaiveDate) -> Looked {
    let (from, to) = input.range(today)?;
    let to = to.unwrap_or(today);
    let currency = input.currency(db)?;
    let ledger = Ledger::load(db)?;
    let entry_dates = ledger.entry_dates();
    let mut dates = history_dates(&entry_dates, ledger.checkin_dates(), today);
    if entry_dates.first().is_some_and(|first| *first <= today) {
        dates.insert(today);
    }
    let mut before: Option<Money> = None;
    let mut rows = Vec::new();
    for date in dates.into_iter().take_while(|d| *d <= to) {
        // The point before the range is still valued, for the first change.
        let wanted = from.is_none_or(|f| date >= f);
        match ledger.net_worth(date, currency) {
            Ok(v) => {
                if wanted {
                    rows.push(json!({
                        "date": date.to_string(),
                        "net_worth": money(v.net_worth),
                        "change": before.map(|b| money(v.net_worth - b)),
                    }));
                }
                before = Some(v.net_worth);
            }
            Err(Error::MissingFxRates { pairs, .. }) => {
                if wanted {
                    rows.push(json!({
                        "date": date.to_string(),
                        "missing_rate": missing_rate(&pairs, date),
                    }));
                }
                before = None;
            }
            Err(e) => return Err(e.into()),
        }
    }
    let mut out = json!({ "currency": currency.to_string() });
    put_rows(&mut out, "points", rows);
    Ok((
        format!("Net worth history {}, {currency}", span(from, to)),
        out,
    ))
}

fn account_history(db: &Db, input: &Input, today: NaiveDate) -> Looked {
    let id = input
        .text("account_id")?
        .ok_or_else(|| Failed("\"account_id\" is needed.".to_string()))?;
    let (from, to) = input.range(today)?;
    let to = to.unwrap_or(today);
    let currency = display_currency(db)?;
    let id = find_account(db, id)?.id.to_string();
    let detail = account_detail(db, &id, &currency.to_string(), today)?;
    let (first, last) = (from.map(|d| d.to_string()), to.to_string());
    // A debt's balance is negative here, as it is everywhere else.
    let owed = detail.category == "liability";
    let signed = |a: &Amount| -> Result<Value, Failed> {
        let mut value = shown(a)?;
        if owed && let Some(text) = value["amount"].as_str() {
            let negated = match text.strip_prefix('-') {
                Some(rest) => rest.to_string(),
                None if text == "0" => text.to_string(),
                None => format!("-{text}"),
            };
            value["amount"] = json!(negated);
        }
        Ok(value)
    };
    let rows = detail
        .entries
        .iter()
        .rev()
        .filter(|e| first.as_ref().is_none_or(|f| &e.date >= f) && e.date <= last)
        .map(|e| {
            let balances = e
                .balances
                .iter()
                .map(|b| signed(&b.amount))
                .collect::<Result<Vec<_>, Failed>>()?;
            let mut row = json!({
                "date": e.date,
                "balance": e.total.as_ref().map(&signed).transpose()?,
                "ownership_percent": e.ownership_percent,
                "your_share": maybe(e.share.as_ref())?,
            });
            if e.total.is_none() {
                row["parts"] = json!(balances);
            }
            Ok(row)
        })
        .collect::<Result<Vec<_>, Failed>>()?;
    let mut out = json!({
        "account": detail.name,
        "category": detail.category,
        "currency": detail.currency,
        "closed_on": detail.closed_on,
    });
    if !detail.missing_rates.is_empty() {
        out["missing_rates"] = json!(detail.missing_rates);
    }
    put_rows(&mut out, "entries", rows);
    Ok((
        format!("Entries of {} {}", detail.name, span(from, to)),
        out,
    ))
}

fn holdings(db: &Db, input: &Input, today: NaiveDate) -> Looked {
    let date = input.as_of(today)?;
    let mut accounts = db.accounts()?;
    let mut whose = "all accounts".to_string();
    if let Some(id) = input.text("account_id")? {
        let account = find_account(db, id)?;
        whose.clone_from(&account.name);
        accounts = vec![account];
    }
    let ledger = Ledger::load(db)?;
    // Oldest entry first, so a cut keeps the newest.
    let mut held: Vec<_> = accounts
        .iter()
        .filter(|a| a.closed_on.is_none_or(|closed| closed > date))
        .filter_map(|a| Some((a, ledger.latest_entry(a.id, date)?)))
        .collect();
    held.sort_by_key(|(a, e)| (e.date, a.name.to_lowercase()));
    let mut rows = Vec::new();
    for (account, entry) in held {
        for h in holding_rows(db, entry)? {
            rows.push(json!({
                "account": account.name,
                "account_id": account.id.to_string(),
                "entry_date": entry.date.to_string(),
                "ownership_percent": crate::screens::percent_text(entry.ownership.value()),
                "symbol": h.symbol,
                "name": h.name,
                "class": h.class_label,
                "kind": h.kind_label,
                "value": shown(&h.value)?,
                "quantity": h.quantity,
                "cost": h.cost.as_ref().map(shown).transpose()?,
            }));
        }
    }
    let mut out = json!({ "date": date.to_string() });
    if rows.is_empty() {
        out["note"] = json!(
            "No itemised holdings on this date. An account may still have a balance, or be \
             closed: see account_history."
        );
    }
    put_rows(&mut out, "holdings", rows);
    Ok((format!("Holdings of {whose} on {date}"), out))
}

fn allocation(db: &Db, input: &Input, today: NaiveDate) -> Looked {
    let date = input.as_of(today)?;
    let currency = input.currency(db)?;
    let summary = format!("Allocation by asset class on {date}, {currency}");
    if let Some(why) = no_data(&Ledger::load(db)?, date) {
        let out = json!({ "date": date.to_string(), "no_data": why });
        return Ok((summary, out));
    }
    let screen = allocation_screen(db, Some(&date.to_string()), &currency.to_string(), today)?;
    let rows = screen
        .rows
        .iter()
        .map(|r| {
            Ok(json!({
                "class": r.label,
                "within": r.parent_label,
                "amount": shown(&r.amount)?,
                "share": r.share_text,
                "target_share": r.target_share_text,
                "target_amount": maybe(r.target_amount.as_ref())?,
                "to_move": maybe(r.to_move.as_ref())?,
                // Includes money placed by the past asset mix (spec 040).
                "estimated": r.estimated,
            }))
        })
        .collect::<Result<Vec<_>, Failed>>()?;
    let mut out = json!({
        "date": screen.date,
        "currency": screen.currency,
        "net_worth": maybe(screen.net_worth.as_ref())?,
        "targets_from": screen.targets.map(|t| t.effective_on),
    });
    if let Some(missing) = screen.missing_rate {
        out["missing_rate"] = json!(missing);
    }
    put_rows(&mut out, "classes", rows);
    Ok((summary, out))
}

fn targets(db: &Db, today: NaiveDate) -> Looked {
    let screen = milestones_screen(db, today)?;
    // Newest first on the screen.
    let milestones = screen
        .columns
        .iter()
        .enumerate()
        .rev()
        .map(|(i, c)| {
            let classes: Vec<Value> = screen
                .rows
                .iter()
                .filter_map(|r| {
                    let cell = r.cells.get(i)?;
                    Some(json!({
                        "row": r.label,
                        "target": cell.target,
                        "actual": cell.actual,
                        "actual_minus_target": cell.gap,
                        "estimated": cell.estimated,
                        "target_estimated": cell.target_estimated,
                    }))
                })
                .collect();
            // A milestone still to come is measured with today's figures.
            let actual_from = if c.date >= today.to_string() {
                "today"
            } else {
                c.source.as_str()
            };
            json!({
                "date": c.date,
                "actual_from": actual_from,
                "target_net_worth": c.target,
                "goal": c.change,
                "summary": c.headline,
                "figures": classes,
            })
        })
        .collect();
    let mut earlier: Vec<Value> = screen.earlier.iter().flat_map(|e| {
        e.rows.iter().filter(|r| !r.heading).flat_map(|r| {
            e.dates.iter().zip(&r.cells).rev().map(|(date, cell)| {
                json!({ "date": date, "row": r.label, "target": cell.target, "actual": cell.actual })
            })
        })
    })
    .collect();
    // By date, so a cut drops the oldest and not whole buckets.
    earlier.sort_by(|a, b| a["date"].as_str().cmp(&b["date"].as_str()));
    let series = series_screen(db, today)?;
    let mut points = Vec::new();
    for s in &series.series {
        for row in &s.rows {
            points.push((
                row.date.clone(),
                json!({ "series": s.name, "date": row.date, "value": maybe(row.value.as_ref())? }),
            ));
        }
    }
    points.sort_by(|a, b| a.0.cmp(&b.0));
    let summaries: Vec<Value> = series
        .series
        .iter()
        .map(|s| json!({ "name": s.name, "summary": s.summary }))
        .collect();
    let mut out = json!({ "currency": screen.currency });
    if let Some(missing) = screen.missing_rate {
        out["missing_rate"] = json!(missing);
    }
    if let Some(note) = series.note {
        out["series_note"] = json!(note);
    }
    put_rows(&mut out, "milestones", milestones);
    put_rows(&mut out, "earlier_bucket_targets", earlier);
    put_rows(&mut out, "series", summaries);
    put_rows(
        &mut out,
        "series_points",
        points.into_iter().map(|(_, v)| v).collect(),
    );
    Ok((
        format!("Net worth milestones and series, {}", screen.currency),
        out,
    ))
}

fn income(db: &Db, input: &Input, today: NaiveDate) -> Looked {
    let (from, to) = (input.year("from_year")?, input.year("to_year")?);
    if from.zip(to).is_some_and(|(f, t)| f > t) {
        return Err(Failed("\"from_year\" is after \"to_year\".".to_string()));
    }
    let screen = income_screen(db, today)?;
    let mut years = BTreeMap::new();
    for (i, column) in screen.columns.iter().enumerate() {
        if from.is_some_and(|f| column.year < f) || to.is_some_and(|t| column.year > t) {
            continue;
        }
        // The screen's labels repeat under each heading, so name both.
        let mut heading = "";
        let mut figures = Map::new();
        for row in &screen.rows {
            if row.kind == IncomeTableRowKind::Heading {
                // Each counts every year up to this one, whatever range was
                // asked for.
                heading = match row.label.as_str() {
                    "Added up over all years shown" => "Total since the first year",
                    other => other,
                };
                continue;
            }
            let Some(cell) = row.cells.get(i).filter(|c| !c.text.is_empty()) else {
                continue;
            };
            let label = if heading.is_empty() {
                row.label.clone()
            } else {
                format!("{heading}: {}", row.label)
            };
            figures.insert(label, json!(cell.text));
        }
        years.insert(
            column.year,
            json!({
                "year": column.year,
                "year_not_over": column.year == today.year(),
                "figures": figures,
            }),
        );
    }
    let summary = match (years.keys().next(), years.keys().next_back()) {
        (Some(a), Some(b)) if a != b => format!("Yearly income {a} to {b}, {}", screen.currency),
        (Some(a), _) => format!("Income for {a}, {}", screen.currency),
        _ => format!("Yearly income, {}", screen.currency),
    };
    let mut out = json!({ "currency": screen.currency });
    if let Some(note) = screen.note {
        out["note"] = json!(note);
    }
    put_rows(&mut out, "years", years.into_values().collect());
    Ok((summary, out))
}

fn retirement(db: &Db, today: NaiveDate) -> Looked {
    let screen = retirement_screen(db, today)?;
    // Without a rate the screen leaves typed amounts in their own currency,
    // so they can't be given as the display currency.
    let converted = screen.missing_rate.is_none();
    let levels: Vec<Value> = screen
        .levels
        .iter()
        .map(|l| {
            json!({
                "name": l.name,
                "income_a_year": converted.then_some(&l.income),
                "income_a_month": l.monthly.as_ref().filter(|_| converted),
                "status": l.status,
            })
        })
        .collect();
    let steps: Vec<Value> = screen
        .steps
        .iter()
        .map(|s| {
            json!({
                "way": s.name,
                "detail": s.detail,
                "pays_a_year": s.total,
                "more_than_the_way_before": s.added,
            })
        })
        .collect();
    let sources: Vec<Value> = screen
        .sources
        .iter()
        .map(|s| {
            json!({
                "name": s.name,
                "value": s.value,
                "total_return_percent": s.total_rate,
                "cash_yield_percent": s.cash_rate,
            })
        })
        .collect();
    let milestones: Vec<Value> = screen
        .milestones
        .iter()
        .map(|m| {
            json!({ "name": m.name, "net_worth_required": m.required, "percent_reached": m.pct })
        })
        .collect();
    let mut out = json!({
        "currency": screen.currency,
        "net_worth": screen.net_worth,
        "net_worth_in_no_source": screen.unplaced,
        "income_from_sources": steps,
        "with_pensions_still_to_start": screen.current.as_ref().and_then(|c| c.later.as_ref()).map(
            |l| json!({ "from_age": l.age, "pays_a_year": l.yearly }),
        ),
        "milestones": milestones,
    });
    if let Some(missing) = screen.missing_rate {
        out["missing_rate"] = json!(missing);
    }
    if !screen.milestone_note.is_empty() {
        out["milestone_note"] = json!(screen.milestone_note);
    }
    put_rows(&mut out, "levels", levels);
    put_rows(&mut out, "sources", sources);
    // Typed figures: what counts today is already in the pay above.
    let incomes: Vec<Value> = screen
        .incomes
        .iter()
        .map(|i| {
            json!({
                "name": i.name,
                "amount_a_year": i.amount,
                "from_age": i.start_age,
                "until_age": i.end_age,
                "rises_with_inflation": i.indexed,
                "counted_today": i.counts,
            })
        })
        .collect();
    put_rows(&mut out, "pensions_and_other_income", incomes);
    // Saved plans and results (spec 048). A plan's amounts are as typed.
    let plans = crate::retirement_plans::plans(db)?
        .iter()
        .map(|p| {
            let typed = |m: crate::money::Money| {
                json!({ "amount": m.amount.to_string(), "currency": m.currency.to_string() })
            };
            json!({
                "name": p.name,
                "retire_at_age": p.retire_age,
                "money_must_last_to_age": p.last_age,
                "must_have_spending_a_year": p.must.map(typed),
                "nice_to_have_a_year": typed(p.nice),
                "saving_a_year": p.saving.map(typed),
                "tax_rate_percent": percent_of_fraction(p.tax_rate),
                "cuts_spending_when_savings_fall": p.cut_on,
            })
        })
        .collect();
    put_rows(&mut out, "plans", plans);
    let results = simulation_screen(db, "", today)?
        .saved
        .into_iter()
        .map(|r| {
            json!({
                "date": r.date,
                "plan": r.plan,
                "savings_then": r.savings,
                "chance_money_lasts": r.chance,
                "chance_without_spending_cuts": r.chance_without_cuts,
            })
        })
        .collect();
    put_rows(&mut out, "saved_simulation_results", results);
    Ok((
        format!("Retirement levels and sources, {}", screen.currency),
        out,
    ))
}

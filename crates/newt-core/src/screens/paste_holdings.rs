//! Paste holdings (spec 020): reading the JSON an LLM made from a statement,
//! matching each line to a security, and filling an entry's holding lines.
//!
//! NeWT makes no LLM call. The owner pastes a statement into their own LLM
//! with [`holdings_paste_prompt`], then pastes the answer here. Reading is
//! read-only ([`read_pasted_holdings`]); only [`apply_pasted_holdings`]
//! writes, and only the securities that are new.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use super::*;
use crate::db::Db;
use crate::ids::{AccountId, AssetClassId, SecurityId};
use crate::model::{AssetClass, Category, Security, SecurityKind};
use crate::store::Queries;

const PROMPT: &str = include_str!("paste_holdings_prompt.txt");

/// The prompt the owner pastes into their LLM, above the statement.
pub fn holdings_paste_prompt() -> String {
    PROMPT.to_string()
}

/// One line of the review.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct PasteLine {
    /// The line's place in the paste, from 1.
    pub position: u32,
    /// `matched`, `new`, `choose` or `problem`.
    pub status: String,
    /// The matched security, when there is one.
    pub security_id: Option<String>,
    /// The matched security as the entry form labels it; for a new security,
    /// its name and ticker from the paste.
    pub label: String,
    /// The securities a `choose` line can be, labelled with their exchange.
    pub candidates: Vec<SecurityChoice>,
    pub kind: String,
    pub symbol: String,
    pub exchange: String,
    pub name: String,
    pub currency: String,
    pub value: Option<Amount>,
    pub units: Option<String>,
    /// The class a matched security has, or a new one's suggested class.
    pub class_id: Option<String>,
    pub class_label: String,
    /// Why the line is a problem, or "Combined 2 lines", or empty.
    pub message: String,
    pub combined: u32,
}

/// A holding in the current lines that the paste doesn't list.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct RemovedHolding {
    pub label: String,
    pub value: Option<Amount>,
}

/// What a paste says, before anything is filled in.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct PasteReview {
    pub lines: Vec<PasteLine>,
    pub as_of: Option<String>,
    /// A warning when `as_of` differs from the entry's date, else empty.
    pub as_of_note: String,
    pub statement_total: Option<Amount>,
    pub statement_total_note: String,
    pub removed: Vec<RemovedHolding>,
    /// Errors about the whole paste (not JSON, wrong version, no holdings).
    pub problems: Vec<String>,
    /// Every live class, labelled "Equities / US equity".
    pub class_choices: Vec<ListChoice>,
    /// False while any line is a problem or the paste couldn't be read.
    pub can_fill: bool,
}

/// What the owner chose for one line.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct LineChoice {
    pub position: u32,
    /// Which security a `choose` line is; empty otherwise.
    pub security_id: String,
    /// The class of a `new` line; empty otherwise.
    pub class_id: String,
}

/// What the screen sends to fill the form.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct PasteApply {
    pub text: String,
    pub choices: Vec<LineChoice>,
}

/// The lines to put in the form.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct PasteApplied {
    pub holdings: Vec<HoldingInput>,
    /// Refreshed, because new securities may have been made.
    pub security_choices: Vec<SecurityChoice>,
    /// The statement total as a decimal string, when the paste had a usable one.
    pub statement_total: Option<String>,
}

// ---------------------------------------------------------------------------
// Reading the text

/// One pasted line, read but not yet matched.
#[derive(Clone, Debug)]
struct Parsed {
    position: u32,
    kind: SecurityKind,
    symbol: Option<String>,
    exchange: Option<String>,
    name: Option<String>,
    currency: Currency,
    value: Decimal,
    units: Option<Decimal>,
    class: Option<String>,
}

/// A line that couldn't be read, with what was readable of it.
#[derive(Clone, Debug)]
struct Unreadable {
    position: u32,
    message: String,
    symbol: Option<String>,
    name: Option<String>,
    currency: Option<String>,
}

struct Pasted {
    as_of: Option<String>,
    statement_total: Option<Value>,
    lines: Vec<Result<Parsed, Unreadable>>,
}

/// Finds the JSON in whatever was pasted (fences and chat around it are
/// ignored) and parses it.
fn extract_json(text: &str) -> Result<Value, String> {
    let start = text.find(['{', '[']);
    let end = text.rfind(['}', ']']);
    let (Some(start), Some(end)) = (start, end) else {
        return Err(
            "No JSON was found in the paste. Ask the LLM to return only the JSON.".to_string(),
        );
    };
    if end < start {
        return Err(
            "No JSON was found in the paste. Ask the LLM to return only the JSON.".to_string(),
        );
    }
    serde_json::from_str::<Value>(&text[start..=end]).map_err(|e| {
        let line = e.line() + text[..start].matches('\n').count();
        let message = e.to_string();
        let what = message
            .rsplit_once(" at line ")
            .map_or(message.as_str(), |(m, _)| m);
        format!(
            "The paste isn't valid JSON: {what} at line {line}, column {}. Ask the LLM to return only the JSON.",
            e.column()
        )
    })
}

/// A field's text: a string trimmed, or a number as written. `None` when
/// absent or empty.
fn field_text(object: &Map<String, Value>, key: &str) -> Option<String> {
    match object.get(key)? {
        Value::String(s) => {
            let t = s.trim();
            (!t.is_empty()).then(|| t.to_string())
        }
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    }
}

/// An amount as pasted: thousands separators, spaces and a leading or
/// trailing currency symbol are dropped.
fn read_amount(text: &str) -> Option<Decimal> {
    let cleaned: String = text
        .chars()
        .filter(|c| !matches!(c, '$' | '€' | '£' | '¥'))
        .collect();
    parse_amount("value", &cleaned).ok()
}

fn read_pasted_json(text: &str) -> Result<Pasted, String> {
    let root = extract_json(text)?;
    let (as_of, statement_total, list) = match root {
        Value::Array(list) => (None, None, list),
        Value::Object(object) => {
            match object.get("newt_holdings") {
                Some(Value::Number(n)) if n.to_string() == "1" => {}
                Some(Value::Number(n)) => {
                    return Err(format!(
                        "This paste is from a newer version of NeWT's format ({n}). Update NeWT, or ask the LLM for version 1."
                    ));
                }
                _ => {
                    return Err("The paste has no \"newt_holdings\": 1 at the top. Ask the LLM to follow the prompt.".to_string());
                }
            }
            let list = match object.get("holdings") {
                Some(Value::Array(list)) => list.clone(),
                _ => return Err("The paste has no \"holdings\" list.".to_string()),
            };
            (
                field_text(&object, "as_of"),
                object.get("statement_total").cloned(),
                list,
            )
        }
        _ => return Err("The paste isn't a JSON object.".to_string()),
    };
    if list.is_empty() {
        return Err("No holdings were found in the paste.".to_string());
    }
    let lines = list
        .iter()
        .enumerate()
        .map(|(i, v)| parse_line(i as u32 + 1, v))
        .collect();
    Ok(Pasted {
        as_of,
        statement_total,
        lines,
    })
}

fn parse_line(position: u32, value: &Value) -> Result<Parsed, Unreadable> {
    let Value::Object(o) = value else {
        return Err(Unreadable {
            position,
            message: "This line isn't a JSON object.".into(),
            symbol: None,
            name: None,
            currency: None,
        });
    };
    let symbol = field_text(o, "symbol");
    let name = field_text(o, "name");
    let currency_text = field_text(o, "currency");
    let fail = |message: String| Unreadable {
        position,
        message,
        symbol: symbol.clone(),
        name: name.clone(),
        currency: currency_text.clone(),
    };
    let kind = match field_text(o, "kind").map(|k| k.to_lowercase()).as_deref() {
        Some("invested") => SecurityKind::Invested,
        Some("cash_like") => SecurityKind::CashLike,
        Some("cash") => SecurityKind::Currency,
        Some(other) => {
            return Err(fail(format!(
                "The kind \"{other}\" isn't one of invested, cash_like or cash."
            )));
        }
        None => return Err(fail("This line has no kind.".into())),
    };
    let currency = match &currency_text {
        None => return Err(fail("This line has no currency.".into())),
        Some(c) if c.len() == 3 => Currency::new(&c.to_uppercase()).map_err(|_| {
            fail(format!(
                "\"{c}\" isn't a 3-letter currency code such as CAD or USD."
            ))
        })?,
        Some(c) => {
            return Err(fail(format!(
                "\"{c}\" isn't a 3-letter currency code such as CAD or USD."
            )));
        }
    };
    let value = match field_text(o, "value") {
        None => return Err(fail("This line has no value.".into())),
        Some(v) => read_amount(&v)
            .ok_or_else(|| fail(format!("The value \"{v}\" doesn't read as an amount.")))?,
    };
    let units = match field_text(o, "units") {
        None => None,
        Some(u) => match read_amount(&u) {
            Some(q) if q >= Decimal::ZERO => Some(q),
            _ => {
                return Err(fail(format!(
                    "The units \"{u}\" don't read as a number of zero or more."
                )));
            }
        },
    };
    if kind != SecurityKind::Currency && symbol.is_none() && name.is_none() {
        return Err(fail(
            "This line has no symbol or name to tell what the holding is.".into(),
        ));
    }
    Ok(Parsed {
        position,
        kind,
        symbol: if kind == SecurityKind::Currency {
            None
        } else {
            symbol.clone()
        },
        exchange: field_text(o, "exchange"),
        name: if kind == SecurityKind::Currency {
            None
        } else {
            name.clone().or_else(|| symbol.clone())
        },
        currency,
        value,
        units: if kind == SecurityKind::Currency {
            None
        } else {
            units
        },
        class: field_text(o, "class"),
    })
}

// ---------------------------------------------------------------------------
// Matching

enum Found {
    /// A security, or `None` for cash in a currency that has none yet.
    Matched(Option<SecurityId>),
    New,
    Choose(Vec<SecurityId>),
    Problem(String),
}

fn norm(text: &str) -> String {
    text.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

fn security_label(s: &Security) -> String {
    match (&s.symbol, s.kind) {
        (_, SecurityKind::Currency) => s.name.clone(),
        (None, _) => format!("{} ({})", s.name, s.currency),
        (Some(symbol), _) => format!("{symbol} · {} ({})", s.name, s.currency),
    }
}

fn find_security(securities: &[Security], line: &Parsed) -> Found {
    if line.kind == SecurityKind::Currency {
        return Found::Matched(
            securities
                .iter()
                .find(|s| s.kind == SecurityKind::Currency && s.currency == line.currency)
                .map(|s| s.id),
        );
    }
    let found = if let Some(symbol) = &line.symbol {
        let with_symbol: Vec<&Security> = securities
            .iter()
            .filter(|s| {
                s.kind != SecurityKind::Currency
                    && s.symbol.as_deref().is_some_and(|x| norm(x) == norm(symbol))
            })
            .collect();
        match &line.exchange {
            Some(exchange) => {
                let same = with_symbol.iter().find(|s| {
                    s.exchange
                        .as_deref()
                        .is_some_and(|e| norm(e) == norm(exchange))
                });
                let blank: Vec<_> = with_symbol
                    .iter()
                    .filter(|s| s.exchange.is_none())
                    .collect();
                return match (same, blank.as_slice()) {
                    (Some(s), _) => check_agrees(s, line),
                    (None, [only]) => check_agrees(only, line),
                    _ => Found::New,
                };
            }
            None => match with_symbol.as_slice() {
                [only] => return check_agrees(only, line),
                [] => None,
                many => return Found::Choose(many.iter().map(|s| s.id).collect()),
            },
        }
    } else {
        None
    };
    found
        .or_else(|| {
            let name = norm(line.name.as_deref()?);
            securities
                .iter()
                .find(|s| s.kind == line.kind && norm(&s.name) == name)
        })
        .map_or(Found::New, |s| check_agrees(s, line))
}

fn check_agrees(s: &Security, line: &Parsed) -> Found {
    if s.currency != line.currency || s.kind != line.kind {
        let label = s.symbol.clone().unwrap_or_else(|| s.name.clone());
        let what = if s.currency != line.currency {
            format!(
                "{label} is a {} security in NeWT but the paste says {}.",
                s.currency, line.currency
            )
        } else {
            format!("{label} is a different kind of holding in NeWT than the paste says.")
        };
        return Found::Problem(format!(
            "{what} Fix the paste, or edit the security on Settings."
        ));
    }
    Found::Matched(Some(s.id))
}

#[derive(PartialEq, Eq, Hash)]
enum Key {
    Security(SecurityId),
    Cash(Currency),
    New(String, String, String, &'static str),
}

/// One line of the review, after matching and combining.
struct Merged {
    line: Parsed,
    found: Found,
    combined: u32,
}

fn match_lines(securities: &[Security], pasted: &Pasted) -> (Vec<Merged>, Vec<Unreadable>) {
    let mut merged: Vec<Merged> = Vec::new();
    let mut at: HashMap<Key, usize> = HashMap::new();
    let mut unreadable = Vec::new();
    for entry in &pasted.lines {
        let line = match entry {
            Ok(line) => line,
            Err(u) => {
                unreadable.push(u.clone());
                continue;
            }
        };
        let found = find_security(securities, line);
        let key = match &found {
            Found::Matched(Some(id)) => Some(Key::Security(*id)),
            Found::Matched(None) => Some(Key::Cash(line.currency)),
            Found::New => Some(Key::New(
                norm(line.symbol.as_deref().unwrap_or("")),
                norm(line.exchange.as_deref().unwrap_or("")),
                if line.symbol.is_some() {
                    String::new()
                } else {
                    norm(line.name.as_deref().unwrap_or(""))
                },
                line.kind.as_str(),
            )),
            _ => None,
        };
        if let Some(key) = key {
            if let Some(&i) = at.get(&key) {
                let first = &mut merged[i];
                if first.line.currency != line.currency {
                    let message = format!(
                        "This is the same holding as line {} but in {}, not {}.",
                        first.line.position, line.currency, first.line.currency
                    );
                    merged.push(Merged {
                        line: line.clone(),
                        found: Found::Problem(message),
                        combined: 1,
                    });
                    continue;
                }
                first.line.value += line.value;
                first.line.units = first.line.units.zip(line.units).map(|(a, b)| a + b);
                first.combined += 1;
                continue;
            }
            at.insert(key, merged.len());
        }
        merged.push(Merged {
            line: line.clone(),
            found,
            combined: 1,
        });
    }
    (merged, unreadable)
}

/// The class a hint names: a full label, then a top-level name, then a
/// second-level name only one class has.
fn pick_class(classes: &[AssetClass], hint: &str) -> Option<AssetClassId> {
    let hint = norm(hint);
    if hint.is_empty() {
        return None;
    }
    let by_label: Vec<_> = classes
        .iter()
        .filter(|c| norm(&class_label(classes, c.id)) == hint)
        .collect();
    if let [only] = by_label.as_slice() {
        return Some(only.id);
    }
    let top: Vec<_> = classes
        .iter()
        .filter(|c| c.parent_id.is_none() && norm(&c.name) == hint)
        .collect();
    if let [only] = top.as_slice() {
        return Some(only.id);
    }
    let child: Vec<_> = classes
        .iter()
        .filter(|c| c.parent_id.is_some() && norm(&c.name) == hint)
        .collect();
    match child.as_slice() {
        [only] => Some(only.id),
        _ => None,
    }
}

fn cash_class(classes: &[AssetClass]) -> Option<AssetClassId> {
    classes
        .iter()
        .find(|c| c.parent_id.is_none() && c.name.eq_ignore_ascii_case("cash"))
        .map(|c| c.id)
}

// ---------------------------------------------------------------------------
// The review

struct Reading {
    review: PasteReview,
    merged: Vec<Merged>,
    /// Review line index to merged index, for the readable lines.
    index: Vec<Option<usize>>,
}

fn whole_paste_problem(db: &Db, problem: String) -> ScreenResult<Reading> {
    let classes = db.asset_classes()?;
    Ok(Reading {
        review: PasteReview {
            lines: Vec::new(),
            as_of: None,
            as_of_note: String::new(),
            statement_total: None,
            statement_total_note: String::new(),
            removed: Vec::new(),
            problems: vec![problem],
            class_choices: class_choices(&classes),
            can_fill: false,
        },
        merged: Vec::new(),
        index: Vec::new(),
    })
}

fn read(
    db: &Db,
    account_id: &str,
    text: &str,
    current: &[HoldingInput],
    date: &str,
) -> ScreenResult<Reading> {
    let account = db.account(parse_id::<AccountId>("account_id", account_id)?)?;
    if db.account_type(account.type_id)?.category != Category::Asset {
        return Err(ScreenError::general(
            "Only an asset account can have holdings.",
        ));
    }
    let pasted = match read_pasted_json(text) {
        Ok(p) => p,
        Err(problem) => return whole_paste_problem(db, problem),
    };
    let securities = db.securities()?;
    let classes = db.asset_classes()?;
    let cash = cash_class(&classes);
    let (merged, unreadable) = match_lines(&securities, &pasted);
    let by_id: HashMap<SecurityId, &Security> = securities.iter().map(|s| (s.id, s)).collect();
    let choices = security_choices(db)?;

    let mut lines: Vec<(u32, PasteLine, Option<usize>)> = Vec::new();
    for (i, m) in merged.iter().enumerate() {
        let l = &m.line;
        let mut line = PasteLine {
            position: l.position,
            status: "matched".into(),
            security_id: None,
            label: String::new(),
            candidates: Vec::new(),
            kind: l.kind.as_str().into(),
            symbol: l.symbol.clone().unwrap_or_default(),
            exchange: l.exchange.clone().unwrap_or_default(),
            name: l.name.clone().unwrap_or_default(),
            currency: l.currency.to_string(),
            value: Some(Amount::new(Money::new(l.value, l.currency))),
            units: l.units.map(|u| u.normalize().to_string()),
            class_id: None,
            class_label: String::new(),
            message: if m.combined > 1 {
                format!("Combined {} lines", m.combined)
            } else {
                String::new()
            },
            combined: m.combined,
        };
        match &m.found {
            Found::Matched(id) => {
                match id.and_then(|id| by_id.get(&id)) {
                    Some(s) => {
                        line.security_id = Some(s.id.to_string());
                        line.label = security_label(s);
                        line.class_id = Some(s.asset_class_id.to_string());
                        line.class_label = class_label(&classes, s.asset_class_id);
                    }
                    None => {
                        // Cash in a currency with no cash security yet: made on Fill.
                        line.label = format!("{} cash", l.currency);
                        line.class_id = cash.map(|c| c.to_string());
                        line.class_label =
                            cash.map(|c| class_label(&classes, c)).unwrap_or_default();
                    }
                }
            }
            Found::New => {
                line.status = "new".into();
                line.label = match (&l.symbol, &l.name) {
                    (Some(s), Some(n)) if s != n => format!("{s} · {n} ({})", l.currency),
                    (_, Some(n)) => format!("{n} ({})", l.currency),
                    _ => l.currency.to_string(),
                };
                let suggestion = l.class.as_deref().and_then(|c| pick_class(&classes, c)).or(
                    if l.kind == SecurityKind::CashLike {
                        cash
                    } else {
                        None
                    },
                );
                line.class_id = suggestion.map(|c| c.to_string());
                line.class_label = suggestion
                    .map(|c| class_label(&classes, c))
                    .unwrap_or_default();
            }
            Found::Choose(ids) => {
                line.status = "choose".into();
                line.label = format!(
                    "{} (several listings)",
                    l.symbol.clone().unwrap_or_default()
                );
                line.candidates = ids
                    .iter()
                    .filter_map(|id| choices.iter().find(|c| c.id == id.to_string()))
                    .map(|c| {
                        let exchange = by_id
                            .values()
                            .find(|s| s.id.to_string() == c.id)
                            .and_then(|s| s.exchange.clone());
                        SecurityChoice {
                            label: match exchange {
                                Some(e) => format!("{} · {e}", c.label),
                                None => c.label.clone(),
                            },
                            ..c.clone()
                        }
                    })
                    .collect();
            }
            Found::Problem(message) => {
                line.status = "problem".into();
                line.message = message.clone();
                line.label = l
                    .symbol
                    .clone()
                    .or_else(|| l.name.clone())
                    .unwrap_or_default();
            }
        }
        lines.push((l.position, line, Some(i)));
    }
    for u in &unreadable {
        lines.push((
            u.position,
            PasteLine {
                position: u.position,
                status: "problem".into(),
                security_id: None,
                label: u
                    .symbol
                    .clone()
                    .or_else(|| u.name.clone())
                    .unwrap_or_default(),
                candidates: Vec::new(),
                kind: String::new(),
                symbol: u.symbol.clone().unwrap_or_default(),
                exchange: String::new(),
                name: u.name.clone().unwrap_or_default(),
                currency: u.currency.clone().unwrap_or_default(),
                value: None,
                units: None,
                class_id: None,
                class_label: String::new(),
                message: u.message.clone(),
                combined: 1,
            },
            None,
        ));
    }
    lines.sort_by_key(|(position, _, _)| *position);
    let index: Vec<Option<usize>> = lines.iter().map(|(_, _, i)| *i).collect();
    let lines: Vec<PasteLine> = lines.into_iter().map(|(_, l, _)| l).collect();

    // What the current lines have that the paste doesn't.
    let in_paste: Vec<String> = lines.iter().filter_map(|l| l.security_id.clone()).collect();
    let removed = current
        .iter()
        .filter(|h| !h.security_id.trim().is_empty() && !in_paste.contains(&h.security_id))
        .map(|h| RemovedHolding {
            label: choices
                .iter()
                .find(|c| c.id == h.security_id)
                .map(|c| c.label.clone())
                .unwrap_or_else(|| "Unknown security".into()),
            value: by_id
                .get(&h.security_id.parse::<SecurityId>().unwrap_or_default())
                .zip(read_amount(&h.value))
                .map(|(s, v)| Amount::new(Money::new(v, s.currency))),
        })
        .collect();

    let as_of_note = match &pasted.as_of {
        Some(as_of) if as_of.trim() != date.trim() => format!(
            "The paste is dated {as_of}; this entry is dated {}.",
            date.trim()
        ),
        _ => String::new(),
    };
    let (statement_total, statement_total_note) = match &pasted.statement_total {
        None | Some(Value::Null) => (None, String::new()),
        Some(v) => {
            let text = match v {
                Value::String(s) => Some(s.trim().to_string()),
                Value::Number(n) => Some(n.to_string()),
                _ => None,
            };
            match text.as_deref().and_then(read_amount) {
                Some(total) => (
                    Some(Amount::new(Money::new(total, account.currency))),
                    String::new(),
                ),
                None => (
                    None,
                    "The statement total in the paste couldn't be read, so it wasn't filled in."
                        .to_string(),
                ),
            }
        }
    };
    let can_fill = !lines.is_empty() && lines.iter().all(|l| l.status != "problem");
    Ok(Reading {
        review: PasteReview {
            lines,
            as_of: pasted.as_of.clone(),
            as_of_note,
            statement_total,
            statement_total_note,
            removed,
            problems: Vec::new(),
            class_choices: class_choices(&classes),
            can_fill,
        },
        merged,
        index,
    })
}

/// Reads a paste for the entry of account `account_id` dated `date`, against
/// the lines the form has now. Writes nothing.
pub fn read_pasted_holdings(
    db: &Db,
    account_id: &str,
    text: &str,
    current: &[HoldingInput],
    date: &str,
) -> ScreenResult<PasteReview> {
    Ok(read(db, account_id, text, current, date)?.review)
}

/// Creates the new securities the owner gave a class, in one write, and
/// returns the lines to put in the form.
pub fn apply_pasted_holdings(
    db: &mut Db,
    account_id: &str,
    input: &PasteApply,
) -> ScreenResult<PasteApplied> {
    let reading = read(db, account_id, &input.text, &[], "")?;
    if let Some(problem) = reading.review.problems.first() {
        return Err(ScreenError::general(problem.clone()));
    }
    let classes = db.asset_classes()?;
    let securities = db.securities()?;

    // Where each line's security comes from.
    enum Source {
        Existing(SecurityId),
        Cash(Currency),
        Create(Box<Security>),
    }
    let mut sources: Vec<(usize, Source)> = Vec::new();
    for (n, line) in reading.review.lines.iter().enumerate() {
        let field = |name: &str| format!("lines.{n}.{name}");
        let Some(m) = reading.index[n].map(|i| &reading.merged[i]) else {
            return Err(ScreenError::field(
                field("problem"),
                format!("Line {}: {}", line.position, line.message),
            ));
        };
        let choice = input.choices.iter().find(|c| c.position == line.position);
        match (&m.found, line.status.as_str()) {
            (_, "problem") => {
                return Err(ScreenError::field(
                    field("problem"),
                    format!("Line {}: {}", line.position, line.message),
                ));
            }
            (Found::Matched(Some(id)), _) => sources.push((n, Source::Existing(*id))),
            (Found::Matched(None), _) => sources.push((n, Source::Cash(m.line.currency))),
            (Found::Choose(ids), _) => {
                let picked = choice
                    .and_then(|c| c.security_id.trim().parse::<SecurityId>().ok())
                    .filter(|id| ids.contains(id));
                let Some(id) = picked else {
                    return Err(ScreenError::field(
                        field("security"),
                        "Pick which security this is.",
                    ));
                };
                let s = securities.iter().find(|s| s.id == id);
                if let Some(s) = s
                    && (s.currency != m.line.currency || s.kind != m.line.kind)
                {
                    return Err(ScreenError::field(
                        field("security"),
                        format!(
                            "{} doesn't match the pasted currency or kind.",
                            security_label(s)
                        ),
                    ));
                }
                sources.push((n, Source::Existing(id)));
            }
            (Found::New, _) => {
                let class_id = choice
                    .and_then(|c| c.class_id.trim().parse::<AssetClassId>().ok())
                    .filter(|id| classes.iter().any(|c| c.id == *id));
                let Some(class_id) = class_id else {
                    return Err(ScreenError::field(field("class"), "Pick a class."));
                };
                let l = &m.line;
                let mut s = Security::new(
                    l.kind,
                    l.symbol.as_deref(),
                    l.name.clone().unwrap_or_default(),
                    l.currency,
                    class_id,
                );
                s.exchange = l.exchange.clone();
                sources.push((n, Source::Create(Box::new(s))));
            }
            (Found::Problem(_), _) => unreachable!("problem lines return above"),
        }
    }

    let ids: Vec<SecurityId> = db
        .write(|w| {
            let mut ids = Vec::new();
            for (_, source) in &sources {
                ids.push(match source {
                    Source::Existing(id) => *id,
                    Source::Cash(currency) => w.ensure_currency_security(*currency)?,
                    Source::Create(s) => w.create_security(s)?,
                });
            }
            Ok(ids)
        })
        .map_err(|e| {
            let mut e = ScreenError::from(e);
            e.field = None;
            e
        })?;

    let mut seen = std::collections::HashSet::new();
    let mut holdings = Vec::new();
    for ((n, _), id) in sources.iter().zip(&ids) {
        let line = &reading.review.lines[*n];
        if !seen.insert(*id) {
            return Err(ScreenError::general(format!(
                "Line {} is the same security as an earlier line. Merge them in the paste.",
                line.position
            )));
        }
        let value = line
            .value
            .as_ref()
            .map(|v| v.amount.clone())
            .unwrap_or_default();
        holdings.push(HoldingInput {
            security_id: id.to_string(),
            value,
            quantity: line.units.clone().unwrap_or_default(),
        });
    }
    Ok(PasteApplied {
        holdings,
        security_choices: security_choices(db)?,
        statement_total: reading.review.statement_total.map(|t| t.amount),
    })
}

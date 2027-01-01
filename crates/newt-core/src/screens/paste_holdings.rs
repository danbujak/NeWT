//! Paste holdings (spec 020): reading the JSON an LLM made from a statement,
//! matching each line to a security, and filling an entry's holding lines.
//!
//! NeWT makes no LLM call. The owner pastes a statement into their own LLM
//! with [`holdings_paste_prompt`], then pastes the answer here. Reading is
//! read-only ([`read_pasted_holdings`]); only [`apply_pasted_holdings`]
//! writes, and only the securities that are new.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};
use serde_json::value::RawValue;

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
    /// The total cost, when the paste gives one (spec 047).
    pub cost: Option<Amount>,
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
    cost: Option<Decimal>,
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
    statement_total: Option<String>,
    lines: Vec<Result<Parsed, Unreadable>>,
}

pub(super) type Fields = std::collections::HashMap<String, Box<RawValue>>;

/// Finds the JSON in whatever was pasted (fences and chat around it are
/// ignored) and returns it unparsed. A bare list is used only when it really
/// is a list of objects; otherwise the object starts at the first `{`. What
/// follows the JSON value is ignored.
pub(super) fn extract_json(text: &str) -> Result<Box<RawValue>, String> {
    let none =
        || "No JSON was found in the paste. Ask the LLM to return only the JSON.".to_string();
    let object = text.find('{');
    let list = text
        .match_indices('[')
        .map(|(i, _)| i)
        .find(|&i| text[i + 1..].trim_start().starts_with('{'))
        .filter(|&i| object.is_none_or(|o| i < o));
    let Some(start) = list.or(object) else {
        return Err(none());
    };
    let mut values =
        serde_json::Deserializer::from_str(&text[start..]).into_iter::<Box<RawValue>>();
    match values.next() {
        Some(Ok(value)) => Ok(value),
        Some(Err(e)) => Err(json_error(text, start, &e)),
        None => Err(none()),
    }
}

fn json_error(text: &str, start: usize, e: &serde_json::Error) -> String {
    let line = e.line() + text[..start].matches('\n').count();
    let message = e.to_string();
    let what = message
        .rsplit_once(" at line ")
        .map_or(message.as_str(), |(m, _)| m);
    format!(
        "The paste isn't valid JSON: {what} at line {line}, column {}. Ask the LLM to return only the JSON.",
        e.column()
    )
}

/// A field's text: a string trimmed, or a number exactly as written (never
/// turned into a float). `None` when absent, empty or another kind of value.
pub(super) fn field_text(object: &Fields, key: &str) -> Option<String> {
    let raw = object.get(key)?.get().trim();
    if raw.starts_with('"') {
        let t: String = serde_json::from_str(raw).ok()?;
        let t = t.trim();
        (!t.is_empty()).then(|| t.to_string())
    } else if raw.starts_with(|c: char| c.is_ascii_digit() || c == '-') {
        Some(raw.to_string())
    } else {
        None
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
    let json = root.get();
    let bad = |e: serde_json::Error| format!("The paste isn't valid JSON: {e}.");
    let (as_of, statement_total, list) = if json.starts_with('[') {
        let list: Vec<Box<RawValue>> = serde_json::from_str(json).map_err(bad)?;
        (None, None, list)
    } else {
        let object: Fields = serde_json::from_str(json).map_err(bad)?;
        match field_text(&object, "newt_holdings").as_deref() {
            Some("1") => {}
            Some(other) => {
                return Err(format!(
                    "This paste is from a newer version of NeWT's format ({other}). Update NeWT, or ask the LLM for version 1."
                ));
            }
            None => {
                return Err("The paste has no \"newt_holdings\": 1 at the top. Ask the LLM to follow the prompt.".to_string());
            }
        }
        let list: Vec<Box<RawValue>> = match object.get("holdings") {
            Some(raw) if raw.get().trim_start().starts_with('[') => {
                serde_json::from_str(raw.get()).map_err(bad)?
            }
            _ => return Err("The paste has no \"holdings\" list.".to_string()),
        };
        (
            field_text(&object, "as_of"),
            object
                .get("statement_total")
                .map(|_| field_text(&object, "statement_total").unwrap_or_default()),
            list,
        )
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

fn parse_line(position: u32, value: &RawValue) -> Result<Parsed, Unreadable> {
    let Ok(o) = serde_json::from_str::<Fields>(value.get()) else {
        return Err(Unreadable {
            position,
            message: "This line isn't a JSON object.".into(),
            symbol: None,
            name: None,
            currency: None,
        });
    };
    let o = &o;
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
    let mut kind = match field_text(o, "kind").map(|k| k.to_lowercase()).as_deref() {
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
    // A money market balance the statement doesn't name is plain cash.
    if kind == SecurityKind::CashLike && symbol.is_none() && name.is_none() {
        kind = SecurityKind::Currency;
    }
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
    let units = match field_text(o, "units").filter(|_| kind != SecurityKind::Currency) {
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
    let cost = match field_text(o, "cost").filter(|_| kind != SecurityKind::Currency) {
        None => None,
        Some(c) => match read_amount(&c) {
            Some(amount) if amount >= Decimal::ZERO => Some(amount),
            _ => {
                return Err(fail(format!(
                    "The cost \"{c}\" doesn't read as an amount of zero or more."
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
        cost,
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
    /// Why, and the security the line matched, when it matched one.
    Problem(String, Option<SecurityId>),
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
                many => {
                    let mut agreeing: Vec<&&Security> = many
                        .iter()
                        .filter(|s| s.currency == line.currency && s.kind == line.kind)
                        .collect();
                    if agreeing.is_empty() {
                        agreeing = many
                            .iter()
                            .filter(|s| {
                                s.currency == line.currency && kinds_agree(s.kind, line.kind)
                            })
                            .collect();
                    }
                    return match agreeing.as_slice() {
                        [] => check_agrees(many[0], line),
                        [only] => check_agrees(only, line),
                        several => Found::Choose(several.iter().map(|s| s.id).collect()),
                    };
                }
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

/// Whether a paste's kind can stand for a saved one. A statement can't say
/// whether the owner counts a fund as cash, so those two agree.
fn kinds_agree(saved: SecurityKind, pasted: SecurityKind) -> bool {
    use SecurityKind::{CashLike, Invested};
    saved == pasted || matches!((saved, pasted), (Invested, CashLike) | (CashLike, Invested))
}

fn check_agrees(s: &Security, line: &Parsed) -> Found {
    if s.currency != line.currency || !kinds_agree(s.kind, line.kind) {
        let label = s.symbol.clone().unwrap_or_else(|| s.name.clone());
        let what = if s.currency != line.currency {
            format!(
                "{label} is a {} security in NeWT but the paste says {}.",
                s.currency, line.currency
            )
        } else {
            format!("{label} is a different kind of holding in NeWT than the paste says.")
        };
        return Found::Problem(
            format!("{what} Fix the paste, or edit the security on Settings."),
            Some(s.id),
        );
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
        // A matched security keeps the kind it was saved with.
        let mut line = line.clone();
        if let Found::Matched(Some(id)) = &found
            && let Some(s) = securities.iter().find(|s| s.id == *id)
        {
            line.kind = s.kind;
        }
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
                        found: Found::Problem(message, None),
                        combined: 1,
                    });
                    continue;
                }
                first.line.value += line.value;
                first.line.units = first.line.units.zip(line.units).map(|(a, b)| a + b);
                first.line.cost = first.line.cost.zip(line.cost).map(|(a, b)| a + b);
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

/// A statement often leaves the cost out. A line for a security the account
/// already holds, in the same number of units, keeps that holding's cost
/// (spec 047).
fn keep_costs(db: &Db, account: AccountId, merged: &mut [Merged]) -> ScreenResult<()> {
    let Some(latest) = db
        .entries_for_account(account)?
        .into_iter()
        .max_by_key(|e| e.date)
    else {
        return Ok(());
    };
    for m in merged.iter_mut() {
        let Found::Matched(Some(id)) = &m.found else {
            continue;
        };
        if m.line.cost.is_none() && m.line.units.is_some() {
            m.line.cost = latest
                .holdings
                .iter()
                .find(|h| h.security_id == *id && h.quantity == m.line.units)
                .and_then(|h| h.cost);
        }
    }
    Ok(())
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
    let (mut merged, unreadable) = match_lines(&securities, &pasted);
    keep_costs(db, account.id, &mut merged)?;
    let by_id: HashMap<SecurityId, &Security> = securities.iter().map(|s| (s.id, s)).collect();
    let mut choices = security_choices(db, account.currency)?;
    super::entries::add_general_choices(&mut choices, current);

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
            cost: l.cost.map(|c| Amount::new(Money::new(c, l.currency))),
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
                        // Cash in a currency with no cash security yet: made on Accept.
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
            Found::Problem(message, _) => {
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
                cost: None,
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
    let mut in_paste: Vec<String> = lines.iter().filter_map(|l| l.security_id.clone()).collect();
    for m in &merged {
        match &m.found {
            Found::Choose(ids) => in_paste.extend(ids.iter().map(|id| id.to_string())),
            Found::Problem(_, Some(id)) => in_paste.push(id.to_string()),
            _ => {}
        }
    }
    let removed = current
        .iter()
        .filter(|h| !h.security_id.trim().is_empty() && !in_paste.contains(&h.security_id))
        .map(|h| RemovedHolding {
            label: choices
                .iter()
                .find(|c| c.id == h.security_id)
                .map(|c| c.label.clone())
                .unwrap_or_else(|| "Unknown security".into()),
            value: choices
                .iter()
                .find(|c| c.id == h.security_id)
                .and_then(|c| Currency::new(&c.currency).ok())
                .or_else(|| {
                    by_id
                        .get(&h.security_id.parse::<SecurityId>().unwrap_or_default())
                        .map(|s| s.currency)
                })
                .zip(read_amount(&h.value))
                .map(|(currency, v)| Amount::new(Money::new(v, currency))),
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
        None => (None, String::new()),
        Some(text) => match read_amount(text) {
            Some(total) => (
                Some(Amount::new(Money::new(total, account.currency))),
                String::new(),
            ),
            None => (None, "Couldn't read the statement total.".to_string()),
        },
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

/// Where a planned line's security comes from.
enum Source {
    Existing(SecurityId),
    Cash(Currency),
    Create(Box<Security>),
}

/// One holding to fill: lines resolved to the same security are added
/// together, as the reader does for lines it matched itself.
struct Row {
    source: Source,
    value: Decimal,
    units: Option<Decimal>,
    cost: Option<Decimal>,
    position: u32,
}

/// A paste checked against the database and the owner's choices, before
/// anything is written.
pub(super) struct Plan {
    account: Currency,
    review: PasteReview,
    rows: Vec<Row>,
}

pub(super) fn plan_pasted(db: &Db, account_id: &str, input: &PasteApply) -> ScreenResult<Plan> {
    let reading = read(db, account_id, &input.text, &[], "")?;
    if let Some(problem) = reading.review.problems.first() {
        return Err(ScreenError::general(problem.clone()));
    }
    let classes = db.asset_classes()?;

    let mut rows: Vec<Row> = Vec::new();
    for (n, line) in reading.review.lines.iter().enumerate() {
        let field = |name: &str| format!("lines.{n}.{name}");
        let at = |text: &str| format!("Line {}: {text}", line.position);
        let Some(m) = reading.index[n].map(|i| &reading.merged[i]) else {
            return Err(ScreenError::field(field("problem"), at(&line.message)));
        };
        let choice = input.choices.iter().find(|c| c.position == line.position);
        let source = match (&m.found, line.status.as_str()) {
            (_, "problem") => {
                return Err(ScreenError::field(field("problem"), at(&line.message)));
            }
            (Found::Matched(Some(id)), _) => Source::Existing(*id),
            (Found::Matched(None), _) => Source::Cash(m.line.currency),
            (Found::Choose(ids), _) => {
                let picked = choice
                    .and_then(|c| c.security_id.trim().parse::<SecurityId>().ok())
                    .filter(|id| ids.contains(id));
                let Some(id) = picked else {
                    return Err(ScreenError::field(
                        field("security"),
                        at("Pick which security this is."),
                    ));
                };
                Source::Existing(id)
            }
            (Found::New, _) => {
                let class_id = choice
                    .and_then(|c| c.class_id.trim().parse::<AssetClassId>().ok())
                    .filter(|id| classes.iter().any(|c| c.id == *id));
                let Some(class_id) = class_id else {
                    return Err(ScreenError::field(field("class"), at("Pick a class.")));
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
                Source::Create(Box::new(s))
            }
            (Found::Problem(..), _) => unreachable!("problem lines return above"),
        };
        if let Source::Existing(id) = &source
            && let Some(row) = rows
                .iter_mut()
                .find(|r| matches!(&r.source, Source::Existing(other) if other == id))
        {
            row.value += m.line.value;
            row.units = row.units.zip(m.line.units).map(|(a, b)| a + b);
            row.cost = row.cost.zip(m.line.cost).map(|(a, b)| a + b);
            continue;
        }
        rows.push(Row {
            source,
            value: m.line.value,
            units: m.line.units,
            cost: m.line.cost,
            position: line.position,
        });
    }

    let account = db
        .account(parse_id::<AccountId>("account_id", account_id)?)?
        .currency;
    Ok(Plan {
        account,
        review: reading.review,
        rows,
    })
}

/// Whether two new securities would be taken for the same one.
fn same_security(a: &Security, b: &Security) -> bool {
    match (&a.symbol, &b.symbol) {
        (Some(x), Some(y)) if norm(x) == norm(y) => match (&a.exchange, &b.exchange) {
            (Some(x), Some(y)) => norm(x) == norm(y),
            _ => true,
        },
        (Some(_), Some(_)) => false,
        _ => norm(&a.name) == norm(&b.name) && a.kind == b.kind,
    }
}

/// Makes every new security the plans need, in one write, and returns each
/// plan's holding lines. A security two plans list is made once; if they
/// disagree about it, nothing is made.
pub(super) fn create_planned(db: &mut Db, plans: &[Plan]) -> ScreenResult<Vec<Vec<HoldingInput>>> {
    let failed_at = std::cell::Cell::new((0usize, 0usize));
    let ids: Vec<Vec<SecurityId>> = db
        .write(|w| {
            let mut made: Vec<(&Security, SecurityId)> = Vec::new();
            let mut ids = Vec::new();
            for (p, plan) in plans.iter().enumerate() {
                let mut of_plan = Vec::new();
                for (i, row) in plan.rows.iter().enumerate() {
                    failed_at.set((p, i));
                    of_plan.push(match &row.source {
                        Source::Existing(id) => *id,
                        Source::Cash(currency) => w.ensure_currency_security(*currency)?,
                        Source::Create(s) => {
                            match made.iter().find(|(m, _)| same_security(m, s)) {
                                Some((m, id))
                                    if m.currency == s.currency
                                        && m.kind == s.kind
                                        && m.asset_class_id == s.asset_class_id =>
                                {
                                    *id
                                }
                                Some(_) => {
                                    return Err(crate::Error::invalid(
                                        "securities",
                                        format!(
                                            "Two accounts list {} differently (currency, kind or class). Make them agree, or tick one at a time.",
                                            s.symbol.as_deref().unwrap_or(&s.name)
                                        ),
                                    ));
                                }
                                None => {
                                    let id = w.create_security(s)?;
                                    made.push((s, id));
                                    id
                                }
                            }
                        }
                    });
                }
                ids.push(of_plan);
            }
            Ok(ids)
        })
        .map_err(|e| {
            let e = ScreenError::from(e);
            let (p, i) = failed_at.get();
            let position = plans[p].rows[i].position;
            let n = plans[p]
                .review
                .lines
                .iter()
                .position(|l| l.position == position)
                .unwrap_or(0);
            ScreenError::field(
                format!("lines.{n}.class"),
                format!("Line {position}: {}", e.message),
            )
        })?;
    Ok(plans
        .iter()
        .zip(&ids)
        .map(|(plan, ids)| {
            plan.rows
                .iter()
                .zip(ids)
                .map(|(row, id)| HoldingInput {
                    security_id: id.to_string(),
                    value: row.value.normalize().to_string(),
                    quantity: row
                        .units
                        .map(|u| u.normalize().to_string())
                        .unwrap_or_default(),
                    cost: row
                        .cost
                        .map(|c| c.normalize().to_string())
                        .unwrap_or_default(),
                })
                .collect()
        })
        .collect())
}

/// Creates the new securities the owner gave a class, in one write, and
/// returns the lines to put in the form.
pub fn apply_pasted_holdings(
    db: &mut Db,
    account_id: &str,
    input: &PasteApply,
) -> ScreenResult<PasteApplied> {
    let plan = plan_pasted(db, account_id, input)?;
    let holdings = create_planned(db, std::slice::from_ref(&plan))?.remove(0);
    Ok(PasteApplied {
        holdings,
        security_choices: security_choices(db, plan.account)?,
        statement_total: plan.review.statement_total.map(|t| t.amount),
    })
}

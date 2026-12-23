//! Sort holdings (spec 029): a prompt the owner copies into their own AI chat,
//! reading its answer, and saving the chosen buckets in one write.
//!
//! NeWT makes no LLM call. The prompt names the buckets and the unsorted
//! items, and never holds an amount, units, ownership or an account number.
//! Reading an answer writes nothing; only [`save_sorting`] does.

use std::collections::BTreeMap;

use chrono::NaiveDate;
use serde::{Deserialize, Serialize};
use serde_json::value::RawValue;

use super::paste_holdings::{Fields, extract_json, field_text};
use super::*;
use crate::calc::Ledger;
use crate::db::Db;
use crate::error::Error;
use crate::goals::{Bucket, Item, assignments, buckets};
use crate::ids::{AccountId, BucketId, SecurityId};
use crate::model::SecurityKind;
use crate::store::Queries;

/// An item with a value today that is in no bucket.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct SortItem {
    /// Its number in the prompt, from 1.
    pub number: u32,
    pub kind: ItemKind,
    pub id: String,
    pub label: String,
    /// A security's symbol, or an account's institution and whether this is
    /// only its cash.
    pub detail: String,
    /// The accounts it is in: "TFSA, RRSP".
    pub accounts: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct SortScreen {
    /// Why nothing can be listed, when a rate is missing.
    pub missing_rate: Option<String>,
    pub buckets: Vec<BucketRow>,
    /// Group names in use, offered when editing a bucket.
    pub groups: Vec<String>,
    /// For the bucket editor.
    pub rates: RatesInput,
    pub items: Vec<SortItem>,
    /// The text to copy. Empty without buckets or items.
    pub prompt: String,
}

/// What the answer says about one item.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct SortAnswer {
    pub kind: ItemKind,
    pub id: String,
    /// Empty when the item couldn't be filled.
    pub bucket_id: String,
    /// Why it wasn't filled, else empty.
    pub note: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct SortReading {
    /// Why nothing could be read, else `None`.
    pub error: Option<String>,
    /// Lines of the answer that belong to no item.
    pub problems: Vec<String>,
    /// The items the answer mentions.
    pub answers: Vec<SortAnswer>,
}

/// One dropdown as saved. An empty `bucket_id` leaves the item unsorted.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct SortChoice {
    pub kind: ItemKind,
    pub id: String,
    pub bucket_id: String,
}

/// An unsorted item and the line that describes it in the prompt.
struct Found {
    item: SortItem,
    /// The name as the prompt gives it, which the answer repeats.
    name: String,
    facts: Vec<String>,
}

/// A name as it goes in the prompt: without the account's last digits, or any
/// number long enough to be an account number, even one written in pieces
/// (`1234-567-890`). Only whole numbers are dropped, so "401k" stays.
fn without_numbers(name: &str, hint: Option<&str>) -> String {
    let chars: Vec<char> = name.chars().collect();
    let digit = |i: usize| chars.get(i).is_some_and(char::is_ascii_digit);
    let mut out = String::new();
    let mut i = 0;
    while i < chars.len() {
        if !digit(i) {
            out.push(chars[i]);
            i += 1;
            continue;
        }
        // Digits, and single spaces or hyphens between them.
        let mut end = i + 1;
        while digit(end) || (matches!(chars.get(end), Some(' ' | '-')) && digit(end + 1)) {
            end += 1;
        }
        let run: String = chars[i..end].iter().collect();
        if run.chars().filter(char::is_ascii_digit).count() < 6 {
            // A piece that is the last digits goes by itself.
            let mut piece = String::new();
            for c in run.chars().map(Some).chain([None]) {
                match c {
                    Some(c) if c.is_ascii_digit() => piece.push(c),
                    separator => {
                        if Some(piece.as_str()) != hint {
                            out.push_str(&piece);
                        }
                        piece.clear();
                        out.extend(separator);
                    }
                }
            }
        }
        i = end;
    }
    let out = out.replace("()", "");
    let out = out.split_whitespace().collect::<Vec<_>>().join(" ");
    if out.is_empty() {
        "Account".to_string()
    } else {
        out
    }
}

fn quoted(text: &str) -> String {
    serde_json::Value::from(text).to_string()
}

/// The unsorted items on `today`, numbered as the prompt numbers them.
fn unsorted_items(db: &Db, today: NaiveDate) -> Result<Vec<Found>, Error> {
    let ledger = Ledger::load(db)?;
    let code = super::dashboard_currency(db).map_err(|e| Error::Corrupt(e.message))?;
    let split = ledger.split_by_item(today, Currency::new(&code)?)?;
    let sorted = assignments(db)?;
    let accounts = db.accounts()?;
    let securities = db.securities()?;
    let types = db.account_types()?;
    let groups = db.groups()?;
    let classes = db.asset_classes()?;

    let holders = holder_names(&ledger, &split.valuation, today, &accounts);

    let mut found = Vec::new();
    for item in split.values.keys().filter(|i| !sorted.contains_key(i)) {
        let (kind, id, label, detail, held, name, facts) = match item {
            Item::Security(id) => {
                let Some(s) = securities.iter().find(|s| s.id == *id) else {
                    continue;
                };
                let mut facts = Vec::new();
                if let Some(symbol) = &s.symbol {
                    facts.push(format!("symbol: {symbol}"));
                }
                facts.push(
                    match s.kind {
                        SecurityKind::CashLike => "a cash equivalent",
                        _ => "an investment",
                    }
                    .to_string(),
                );
                facts.push(format!(
                    "asset class: {}",
                    class_label(&classes, s.asset_class_id)
                ));
                (
                    ItemKind::Security,
                    id.to_string(),
                    s.name.clone(),
                    s.symbol.clone().unwrap_or_default(),
                    holders.get(id).cloned().unwrap_or_default(),
                    without_numbers(&s.name, None),
                    facts,
                )
            }
            Item::Account(id) => {
                let Some(a) = accounts.iter().find(|a| a.id == *id) else {
                    continue;
                };
                let rest = ledger.holds_beside_cash(*id, today);
                let hint = a.number_hint.as_deref();
                let mut facts = vec![
                    match rest {
                        Some(true) => "the cash in an account",
                        Some(false) => "the part of an account not in a security",
                        None => "an account",
                    }
                    .to_string(),
                ];
                if let Some(i) = &a.institution {
                    facts.push(format!("institution: {}", without_numbers(i, hint)));
                }
                if let Some(t) = types.iter().find(|t| t.id == a.type_id) {
                    facts.push(format!("account type: {}", t.name));
                }
                if let Some(g) = groups.iter().find(|g| Some(g.id) == a.group_id) {
                    facts.push(format!("account group: {}", without_numbers(&g.name, hint)));
                }
                let detail = [
                    a.institution.clone(),
                    rest.map(|cash| {
                        if cash {
                            "cash only"
                        } else {
                            "not in a security"
                        }
                        .to_string()
                    }),
                ]
                .into_iter()
                .flatten()
                .collect::<Vec<_>>()
                .join(", ");
                (
                    ItemKind::Account,
                    id.to_string(),
                    a.name.clone(),
                    detail,
                    a.name.clone(),
                    without_numbers(&a.name, hint),
                    facts,
                )
            }
        };
        found.push(Found {
            item: SortItem {
                number: 0,
                kind,
                id,
                label,
                detail,
                accounts: held,
            },
            name,
            facts,
        });
    }
    // The same order every time, so a copied prompt's numbers still fit.
    found.sort_by(|a, b| {
        (a.item.label.to_lowercase(), &a.item.detail, &a.item.id).cmp(&(
            b.item.label.to_lowercase(),
            &b.item.detail,
            &b.item.id,
        ))
    });
    for (n, f) in (1..).zip(found.iter_mut()) {
        f.item.number = n;
    }
    Ok(found)
}

fn prompt_text(list: &[Bucket], found: &[Found]) -> String {
    let mut text = String::from(
        "Sort the items below into my buckets, for a net worth tracker. Each item goes in one \
bucket. Reply with ONLY a JSON list, with no other text, in this shape:\n\n\
[{\"item\": 1, \"name\": \"the item's name, copied exactly\", \"bucket\": \"a bucket's name, \
copied exactly\"}]\n\nLeave out any item you can't place.\n\nBuckets:\n",
    );
    for b in list {
        text.push_str(&format!("- {}", quoted(&b.name)));
        if !b.group.is_empty() {
            text.push_str(&format!(" (group: {})", b.group));
        }
        if let Some(d) = &b.description {
            text.push_str(&format!(": {d}"));
        }
        text.push('\n');
    }
    text.push_str("\nItems:\n");
    for f in found {
        text.push_str(&format!(
            "{}. {}; {}\n",
            f.item.number,
            quoted(&f.name),
            f.facts.join("; ")
        ));
    }
    text
}

/// The Sort holdings page as of `today`.
pub fn sort_screen(db: &Db, today: NaiveDate) -> ScreenResult<SortScreen> {
    let goals = goals_screen(db, today)?;
    let mut screen = SortScreen {
        missing_rate: goals.missing_rate,
        buckets: goals.buckets,
        groups: goals.groups,
        rates: goals.rates,
        items: Vec::new(),
        prompt: String::new(),
    };
    if screen.missing_rate.is_some() {
        return Ok(screen);
    }
    let found = unsorted_items(db, today)?;
    let list = buckets(db)?;
    if !list.is_empty() && !found.is_empty() {
        screen.prompt = prompt_text(&list, &found);
    }
    screen.items = found.into_iter().map(|f| f.item).collect();
    Ok(screen)
}

/// A name without the differences a chat app makes when copying it: curly
/// quotes, long dashes and the spaces around them, odd or invisible spaces,
/// trademark signs and capitals.
fn plain(text: &str) -> String {
    let mut out = String::new();
    for c in text.chars() {
        match c {
            '‘' | '’' | '‚' | '‛' | '′' | '´' | '`' => out.push('\''),
            '“' | '”' | '„' | '‟' | '″' => out.push('"'),
            '‐' | '‑' | '‒' | '–' | '—' | '―' | '−' | '－' => out.push('-'),
            '…' => out.push_str("..."),
            '\u{ad}' | '\u{200b}'..='\u{200f}' | '\u{2060}' | '\u{feff}' => {}
            '®' | '™' | '©' | '℠' => {}
            _ => out.push(c),
        }
    }
    let spaced = out.split_whitespace().collect::<Vec<_>>().join(" ");
    spaced.replace(" -", "-").replace("- ", "-").to_lowercase()
}

fn same_text(a: &str, b: &str) -> bool {
    plain(a) == plain(b)
}

/// The bucket an answer names: the same name but for capitals, else the only
/// one that matches once copying differences are set aside.
fn bucket_called(known: &[Bucket], said: &str) -> Option<BucketId> {
    if let Some(b) = known
        .iter()
        .find(|b| b.name.to_lowercase() == said.to_lowercase())
    {
        return Some(b.id);
    }
    let mut close = known.iter().filter(|b| same_text(&b.name, said));
    let found = close.next()?;
    close.next().is_none().then_some(found.id)
}

fn answer_list(text: &str) -> Result<Vec<Box<RawValue>>, String> {
    let root = extract_json(text)?;
    let list: Vec<Box<RawValue>> = serde_json::from_str(root.get())
        .map_err(|_| "The answer isn't a JSON list. Ask for only the list.".to_string())?;
    if list.is_empty() {
        return Err("The answer's list is empty.".to_string());
    }
    Ok(list)
}

/// Reads a pasted answer against the unsorted items. Writes nothing.
pub fn read_sort_answer(db: &Db, today: NaiveDate, text: &str) -> ScreenResult<SortReading> {
    let mut reading = SortReading::default();
    let list = match answer_list(text) {
        Ok(list) => list,
        Err(e) => {
            reading.error = Some(e);
            return Ok(reading);
        }
    };
    let found = unsorted_items(db, today)?;
    let known = buckets(db)?;
    // For each item mentioned: the bucket, or why there is none.
    let mut by_number: BTreeMap<u32, Result<BucketId, String>> = BTreeMap::new();
    for (i, raw) in list.iter().enumerate() {
        let line = i + 1;
        let Ok(o) = serde_json::from_str::<Fields>(raw.get()) else {
            reading
                .problems
                .push(format!("Line {line} of the answer isn't a JSON object."));
            continue;
        };
        let number = field_text(&o, "item");
        let Some(f) = number
            .as_deref()
            .and_then(|n| n.parse::<u32>().ok())
            .and_then(|n| found.iter().find(|f| f.item.number == n))
        else {
            reading.problems.push(match number {
                Some(n) => format!("Line {line} of the answer: there is no item {n}."),
                None => format!("Line {line} of the answer has no item number."),
            });
            continue;
        };
        let name = field_text(&o, "name");
        let said = field_text(&o, "bucket");
        let result = match (name, said) {
            (None, _) => Err("The answer gives no name for this number.".to_string()),
            (Some(name), _) if !same_text(&name, &f.name) => Err(format!(
                "The answer has \"{name}\" at number {}. The list may have changed since \
the prompt was copied.",
                f.item.number
            )),
            (_, None) => Err("The answer gives no bucket.".to_string()),
            (_, Some(said)) => bucket_called(&known, &said)
                .ok_or_else(|| format!("There is no bucket called \"{said}\".")),
        };
        by_number
            .entry(f.item.number)
            .and_modify(|old| {
                if *old != result {
                    *old = Err("The answer lists this item twice, differently.".to_string());
                }
            })
            .or_insert(result);
    }
    for (number, result) in by_number {
        let item = &found[number as usize - 1].item;
        let (bucket_id, note) = match result {
            Ok(id) => (id.to_string(), String::new()),
            Err(why) => (String::new(), why),
        };
        reading.answers.push(SortAnswer {
            kind: item.kind,
            id: item.id.clone(),
            bucket_id,
            note,
        });
    }
    Ok(reading)
}

/// Puts each chosen item in its bucket, in one write. Returns how many.
pub fn save_sorting(db: &mut Db, choices: &[SortChoice]) -> ScreenResult<u32> {
    let mut chosen: Vec<(Item, BucketId)> = Vec::new();
    for c in choices {
        let Some(bucket) = optional_id::<BucketId>("bucket_id", &c.bucket_id)? else {
            continue;
        };
        let item = match c.kind {
            ItemKind::Security => Item::Security(parse_id::<SecurityId>("id", &c.id)?),
            ItemKind::Account => Item::Account(parse_id::<AccountId>("id", &c.id)?),
        };
        chosen.push((item, bucket));
    }
    if !chosen.is_empty() {
        db.write(|w| {
            for (item, bucket) in &chosen {
                w.set_bucket(*item, Some(*bucket))?;
            }
            Ok(())
        })?;
    }
    Ok(chosen.len() as u32)
}

#[cfg(test)]
mod tests {
    use super::{same_text, without_numbers};

    #[test]
    fn harmless_differences_in_a_copied_name_still_match() {
        assert!(same_text("Kids’ fund – “A”", "kids' fund - \"A\""));
        assert!(same_text("Example—Growth®", "Example - Growth"));
        assert!(same_text("Example\u{a0}Fund\u{200b}", "Example Fund"));
        assert!(!same_text("Example Fund", "Example Funds"));
    }

    #[test]
    fn account_numbers_are_left_out_of_names() {
        assert_eq!(without_numbers("Chequing (1234)", Some("1234")), "Chequing");
        assert_eq!(without_numbers("Savings 00123456", None), "Savings");
        assert_eq!(
            without_numbers("2045 Target Fund", None),
            "2045 Target Fund"
        );
    }
}

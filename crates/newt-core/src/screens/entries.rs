//! The entry form: one balance for one account on one date, added or edited
//! on its own, outside a check-in.

use serde::{Deserialize, Serialize};

use super::*;
use crate::db::Db;
use crate::ids::AccountId;
use crate::model::{Category, Entry, EntryPart, PartKind};
use crate::store::Queries;
use rust_decimal::Decimal;

/// The entry form's fields, as typed.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct EntryInput {
    /// Empty for a new entry.
    pub id: String,
    pub account_id: String,
    pub date: String,
    /// A percentage: `100`, `50`.
    pub ownership: String,
    /// Asset accounts only; empty for none.
    pub book_value: String,
    pub notes: String,
    /// At least one, unless the entry is entered as holdings.
    pub parts: Vec<PartInput>,
    /// What the account held, for an entry in holdings mode (spec 019). When
    /// not empty, `parts` is ignored: the core writes the parts from these.
    pub holdings: Vec<HoldingInput>,
}

/// One holding row of the entry form, as typed.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct HoldingInput {
    pub security_id: String,
    /// In the security's currency; may be negative (a margin cash balance).
    pub value: String,
    /// Optional units, for reference only. Empty for none.
    pub quantity: String,
}

/// A security the holdings table can pick.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct SecurityChoice {
    pub id: String,
    /// "EXA · Example US Equity ETF (USD)", or "CAD cash".
    pub label: String,
    pub currency: String,
    /// `invested`, `cash_like` or `currency`.
    pub kind: String,
}

/// What an entry's parts will be, worked out from typed holdings.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct HoldingsPreview {
    pub parts: Vec<HoldingsPartPreview>,
    /// "Balance: Invested 14,000.00 USD, Cash 1,000.00 CAD", or empty when no
    /// row is complete yet.
    pub summary: String,
    /// "2 holdings have no value yet", or empty.
    pub note: String,
}

/// One part of the preview.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct HoldingsPartPreview {
    pub kind_label: String,
    pub amount: Amount,
}

/// One part row of the entry form.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct PartInput {
    /// `cash`, `invested` or `other`.
    pub kind: String,
    pub currency: String,
    pub amount: String,
}

/// The entry form, filled in, and what it should show.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct EntryForm {
    pub input: EntryInput,
    /// Book value is shown for asset accounts only.
    pub book_value_allowed: bool,
    pub account_name: String,
    pub account_currency: String,
    /// `parts` or `holdings`: how the form opens (spec 019).
    pub mode: String,
    /// True for asset accounts: a liability's entries never have holdings.
    pub can_use_holdings: bool,
    pub security_choices: Vec<SecurityChoice>,
    /// Empty part rows (the latest entry's kinds and currencies, or the
    /// type's default kind in the account's currency), for switching an
    /// entry from holdings back to parts.
    pub default_parts: Vec<PartInput>,
}

/// An entry as the entry form's fields, for editing it or putting it back
/// as it was.
pub fn entry_input(e: &Entry) -> EntryInput {
    EntryInput {
        id: e.id.to_string(),
        account_id: e.account_id.to_string(),
        date: e.date.to_string(),
        ownership: percent_text(e.ownership.value()),
        book_value: e.book_value.map(|b| b.to_string()).unwrap_or_default(),
        notes: e.notes.clone().unwrap_or_default(),
        parts: e
            .parts
            .iter()
            .map(|p| PartInput {
                kind: p.kind.to_string(),
                currency: p.value.currency.to_string(),
                amount: p.value.amount.to_string(),
            })
            .collect(),
        holdings: e
            .holdings
            .iter()
            .map(|h| HoldingInput {
                security_id: h.security_id.to_string(),
                value: h.value.to_string(),
                quantity: h.quantity.map(|q| q.to_string()).unwrap_or_default(),
            })
            .collect(),
    }
}

/// Every live security as a choice, ordered by class then name.
pub fn security_choices(db: &Db) -> ScreenResult<Vec<SecurityChoice>> {
    let classes = db.asset_classes()?;
    let order: std::collections::HashMap<_, _> = class_choices(&classes)
        .into_iter()
        .enumerate()
        .map(|(i, c)| (c.value, i))
        .collect();
    let mut securities = db.securities()?;
    securities.sort_by_cached_key(|s| {
        (
            order
                .get(&s.asset_class_id.to_string())
                .copied()
                .unwrap_or(usize::MAX),
            s.name.to_lowercase(),
        )
    });
    Ok(securities
        .into_iter()
        .map(|s| SecurityChoice {
            id: s.id.to_string(),
            label: match (&s.symbol, s.kind) {
                (_, crate::model::SecurityKind::Currency) => s.name.clone(),
                (None, _) => format!("{} ({})", s.name, s.currency),
                (Some(symbol), _) => format!("{symbol} · {} ({})", s.name, s.currency),
            },
            currency: s.currency.to_string(),
            kind: s.kind.as_str().to_string(),
        })
        .collect())
}

/// The entry form for account `account_id`: filled with entry `entry_id`, or
/// for a new entry dated `today`, with the kinds and currencies of the
/// account's latest entry and empty amounts (so an old balance can't be
/// saved again by accident).
pub fn entry_form(
    db: &Db,
    account_id: &str,
    entry_id: Option<&str>,
    today: chrono::NaiveDate,
) -> ScreenResult<EntryForm> {
    let account = db.account(parse_id::<AccountId>("account_id", account_id)?)?;
    let account_type = db.account_type(account.type_id)?;
    let latest_entry = db
        .entries_for_account(account.id)?
        .into_iter()
        .max_by_key(|e| e.date);
    let default_parts: Vec<PartInput> = match &latest_entry {
        Some(e) if !e.parts.is_empty() => e
            .parts
            .iter()
            .map(|p| PartInput {
                kind: p.kind.to_string(),
                currency: p.value.currency.to_string(),
                amount: String::new(),
            })
            .collect(),
        _ => vec![PartInput {
            kind: account_type.default_part_kind.to_string(),
            currency: account.currency.to_string(),
            amount: String::new(),
        }],
    };
    let input = match entry_id {
        Some(id) => {
            let e = db.entry(super::accounts::entry_id(id)?)?;
            if e.account_id != account.id {
                return Err(ScreenError::general(
                    "that entry belongs to another account",
                ));
            }
            entry_input(&e)
        }
        None => {
            let latest = latest_entry;
            // A new entry starts from the latest entry's holdings, with empty
            // values, as parts start with empty amounts.
            let holdings: Vec<HoldingInput> = latest
                .as_ref()
                .map(|e| {
                    e.holdings
                        .iter()
                        .map(|h| HoldingInput {
                            security_id: h.security_id.to_string(),
                            value: String::new(),
                            quantity: String::new(),
                        })
                        .collect()
                })
                .unwrap_or_default();
            let parts = if holdings.is_empty() {
                default_parts.clone()
            } else {
                Vec::new()
            };
            EntryInput {
                id: String::new(),
                account_id: account.id.to_string(),
                date: today.to_string(),
                ownership: percent_text(account.default_ownership.value()),
                book_value: String::new(),
                notes: String::new(),
                parts,
                holdings,
            }
        }
    };
    let asset = account_type.category == Category::Asset;
    Ok(EntryForm {
        mode: if input.holdings.is_empty() {
            "parts"
        } else {
            "holdings"
        }
        .to_string(),
        input,
        book_value_allowed: asset,
        account_name: account.name,
        account_currency: account.currency.to_string(),
        can_use_holdings: asset,
        default_parts,
        security_choices: if asset {
            security_choices(db)?
        } else {
            Vec::new()
        },
    })
}

/// Saves the entry form and returns the entry's ID. A new entry has no
/// check-in; an edited one keeps its check-in and ID. Unlike the core's
/// `save_entry`, a new entry on a date that already has one is refused
/// rather than merged into it.
pub fn save_entry(db: &mut Db, input: &EntryInput) -> ScreenResult<String> {
    let entry = build_entry(db, input)?;
    let id = db.write(|w| w.save_entry(&entry))?;
    Ok(id.to_string())
}

/// Reads and checks an entry form into the core entry it saves, without
/// writing. Update all uses it to put an entry back in the same write that
/// clears holdings.
pub(super) fn build_entry(db: &Db, input: &EntryInput) -> ScreenResult<Entry> {
    let account = db.account(parse_id::<AccountId>("account_id", &input.account_id)?)?;
    let date = parse_date("date", &input.date)?;
    let ownership = parse_percent("ownership", &input.ownership)?;
    let book_value = optional_amount("book_value", &input.book_value)?;
    let holdings = parse_holdings(db, &input.holdings)?;
    if input.parts.is_empty() && holdings.is_empty() {
        return Err(ScreenError::field(
            "parts",
            "an entry needs at least one part",
        ));
    }
    let mut parts = Vec::with_capacity(input.parts.len());
    // In holdings mode the core writes the parts from the holdings.
    let typed_parts = if holdings.is_empty() {
        &input.parts[..]
    } else {
        &[]
    };
    for (i, p) in typed_parts.iter().enumerate() {
        let kind = PartKind::parse(p.kind.trim()).map_err(|_| {
            ScreenError::field(format!("parts.{i}.kind"), "choose cash, invested or other")
        })?;
        let currency = parse_currency(&format!("parts.{i}.currency"), &p.currency)?;
        let amount = parse_amount(&format!("parts.{i}.amount"), &p.amount)?;
        parts.push(EntryPart::new(kind, Money::new(amount, currency)));
    }

    let same_day = db.entry_on(account.id, date)?;
    let existing: Option<crate::ids::EntryId> = optional_id("id", &input.id)?;
    let entry = match existing {
        None => {
            if same_day.is_some() {
                return Err(ScreenError::field(
                    "date",
                    format!("this account already has an entry on {date}: edit that one instead"),
                ));
            }
            let mut e = Entry::new(&account, date, parts);
            e.ownership = ownership;
            e
        }
        Some(id) => {
            let old = db.entry(id)?;
            if old.account_id != account.id {
                return Err(ScreenError::general(
                    "that entry belongs to another account",
                ));
            }
            if same_day.is_some_and(|other| other.id != old.id) {
                return Err(ScreenError::field(
                    "date",
                    format!(
                        "this account already has an entry on {date}: edit or delete that one first"
                    ),
                ));
            }
            Entry {
                date,
                ownership,
                parts,
                ..old
            }
        }
    };
    let entry = Entry {
        book_value,
        notes: optional_text(&input.notes),
        holdings,
        ..entry
    };
    Ok(entry)
}

/// Parses the holdings rows: a security on every row and none twice, a value
/// in each, and units that are not negative and not on cash.
fn parse_holdings(db: &Db, rows: &[HoldingInput]) -> ScreenResult<Vec<crate::model::Holding>> {
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::with_capacity(rows.len());
    for (i, row) in rows.iter().enumerate() {
        let field = |name: &str| format!("holdings.{i}.{name}");
        if row.security_id.trim().is_empty() {
            return Err(ScreenError::field(field("security"), "choose a security"));
        }
        let id: crate::ids::SecurityId = parse_id(&field("security"), &row.security_id)?;
        let security = db
            .security(id)
            .map_err(|_| ScreenError::field(field("security"), "that security no longer exists"))?;
        if !seen.insert(id) {
            return Err(ScreenError::field(
                field("security"),
                format!("{} is listed twice: combine its holdings", security.name),
            ));
        }
        let value = parse_amount(&field("value"), &row.value)?;
        let quantity = optional_amount(&field("quantity"), &row.quantity)?;
        if let Some(q) = quantity {
            if q < Decimal::ZERO {
                return Err(ScreenError::field(
                    field("quantity"),
                    "units can't be negative",
                ));
            }
            if security.kind == crate::model::SecurityKind::Currency {
                return Err(ScreenError::field(field("quantity"), "cash has no units"));
            }
        }
        let mut holding = crate::model::Holding::new(id, value);
        holding.quantity = quantity;
        out.push(holding);
    }
    Ok(out)
}

/// What the entry's parts will be from the typed holdings, using the same
/// grouping the core saves with. Rows with no readable value, or no security,
/// are left out and counted in the note.
pub fn holdings_preview(
    db: &Db,
    account_id: &str,
    rows: &[HoldingInput],
) -> ScreenResult<HoldingsPreview> {
    let _account = db.account(parse_id::<AccountId>("account_id", account_id)?)?;
    let mut complete = Vec::new();
    let mut incomplete = 0;
    for row in rows {
        let usable = row
            .security_id
            .trim()
            .parse::<crate::ids::SecurityId>()
            .ok()
            .filter(|id| db.security(*id).is_ok())
            .zip(parse_amount("value", &row.value).ok());
        match usable {
            Some((id, value)) => complete.push(crate::model::Holding::new(id, value)),
            None => incomplete += 1,
        }
    }
    let parts = crate::holdings::parts_from_holdings(db, &complete)?;
    let kind_label = |k: PartKind| match k {
        PartKind::Cash => "Cash",
        PartKind::Invested => "Invested",
        PartKind::Other => "Other",
    };
    let mut ordered = parts;
    ordered.sort_by_key(|p| {
        (
            match p.kind {
                PartKind::Invested => 0,
                PartKind::Cash => 1,
                PartKind::Other => 2,
            },
            p.value.currency.to_string(),
        )
    });
    let previews: Vec<HoldingsPartPreview> = ordered
        .iter()
        .map(|p| HoldingsPartPreview {
            kind_label: kind_label(p.kind).to_string(),
            amount: Amount::new(p.value),
        })
        .collect();
    let summary = if previews.is_empty() {
        String::new()
    } else {
        format!(
            "Balance: {}",
            previews
                .iter()
                .map(|p| format!("{} {} {}", p.kind_label, p.amount.text, p.amount.currency))
                .collect::<Vec<_>>()
                .join(", ")
        )
    };
    Ok(HoldingsPreview {
        parts: previews,
        summary,
        note: match incomplete {
            0 => String::new(),
            1 => "1 holding is incomplete".to_string(),
            n => format!("{n} holdings are incomplete"),
        },
    })
}

/// Deletes every live holding of entry `id` in one write, leaving its parts
/// as they are: the entry becomes a plain entry (spec 019).
pub fn clear_entry_holdings(db: &mut Db, id: &str) -> ScreenResult<()> {
    let entry = db.entry(super::accounts::entry_id(id)?)?;
    db.write(|w| {
        for h in &entry.holdings {
            w.soft_delete_row("entry_holdings", &h.id.to_string())?;
        }
        Ok(())
    })?;
    Ok(())
}

/// Deletes entry `id` and its parts.
pub fn delete_entry(db: &mut Db, id: &str) -> ScreenResult<()> {
    let id = super::accounts::entry_id(id)?;
    db.write(|w| w.delete_entry(id))?;
    Ok(())
}

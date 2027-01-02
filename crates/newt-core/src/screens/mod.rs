//! What the app's screens read and what its forms send (specs 007, 010, 013, 014 and 019).
//!
//! The desktop app's Tauri commands are one-line calls into this module, so
//! every rule stays in the core:
//!
//! - **Reads** return plain structs shaped for one screen, with amounts
//!   already converted and formatted ([`Amount`]).
//! - **Writes** take a form's fields as typed text, parse them, and save
//!   through [`Db::write`](crate::Db::write), so every write is logged.
//! - **Errors** come back as [`ScreenError`], naming the form field the
//!   message belongs beside.
//!
//! The structs derive `serde` traits, and `specta::Type` with the `specta`
//! feature, so `tauri-specta` can generate their TypeScript types.

mod accounts;
mod allocation;
mod assessed;
mod dashboard;
mod dashboard_charts;
mod drafts;
mod entries;
mod groups;
mod history;
mod holding_solve;
mod income;
mod income_lines;
mod inline_balance;
mod lists;
mod milestones;
mod paste_holdings;
mod plan;
mod projection;
mod retirement;
mod securities;
mod series;
mod settings;
mod simulation;
mod snapshot;
mod snapshots;
mod targets;
mod today_rate;
mod untaxed;
mod update_all;
mod why;

pub(crate) use accounts::holding_rows;
pub use accounts::*;
pub use allocation::*;
pub use assessed::*;
pub(crate) use dashboard::history_dates;
pub use dashboard::*;
pub use dashboard_charts::*;
pub use drafts::*;
pub use entries::*;
pub use groups::*;
pub use history::*;
pub use holding_solve::*;
pub use income::*;
pub use income_lines::*;
pub use inline_balance::*;
pub use lists::*;
pub use milestones::*;
pub use paste_holdings::*;
pub use plan::*;
pub use projection::*;
pub use retirement::*;
pub use securities::*;
pub use series::*;
pub use settings::*;
pub use simulation::*;
pub use snapshot::*;
pub use snapshots::*;
pub use targets::*;
pub use today_rate::*;
pub use untaxed::*;
pub(crate) use update_all::parse_screen_date;
pub use update_all::*;
pub use why::*;

use std::collections::BTreeMap;
use std::str::FromStr;

use chrono::NaiveDate;
use rust_decimal::Decimal;
use serde::Serialize;

use crate::db::Db;
use crate::error::Error;
use crate::money::{Currency, Money, Ownership};
use crate::store::Queries;

/// The result of a screen call.
pub type ScreenResult<T> = std::result::Result<T, ScreenError>;

/// An error to show on a screen.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, thiserror::Error)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[error("{message}")]
pub struct ScreenError {
    /// The form field the message belongs beside, for example `name` or
    /// `balances.1.amount`. `None` for an error about the whole form or screen.
    pub field: Option<String>,
    pub message: String,
}

impl ScreenError {
    pub fn new(field: Option<&str>, message: impl Into<String>) -> Self {
        ScreenError {
            field: field.map(str::to_string),
            message: message.into(),
        }
    }

    /// An error about one field.
    pub fn field(field: impl Into<String>, message: impl Into<String>) -> Self {
        ScreenError {
            field: Some(field.into()),
            message: message.into(),
        }
    }

    /// An error about the whole screen.
    pub fn general(message: impl Into<String>) -> Self {
        ScreenError {
            field: None,
            message: message.into(),
        }
    }
}

impl From<Error> for ScreenError {
    fn from(error: Error) -> Self {
        match error {
            Error::Invalid { field, message } => ScreenError::field(field, message),
            other => ScreenError::general(other.to_string()),
        }
    }
}

/// An amount of money for display.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct Amount {
    /// The exact amount, as a decimal string (`-1234.5`).
    pub amount: String,
    /// The ISO currency code.
    pub currency: String,
    /// Rounded to cents with thousands separators: `-1,234.50`.
    pub text: String,
}

impl Amount {
    pub fn new(money: Money) -> Self {
        Amount {
            amount: money.amount.normalize().to_string(),
            currency: money.currency.to_string(),
            text: money_text(money.amount),
        }
    }
}

/// An amount rounded to cents, with thousands separators: `-1,234.50`.
/// Zero is never shown with a minus sign.
pub fn money_text(amount: Decimal) -> String {
    let cents = amount.round_dp(2);
    let text = cents.abs().to_string();
    let (whole, fraction) = text.split_once('.').unwrap_or((&text, ""));
    let mut grouped = String::new();
    for (i, c) in whole.chars().enumerate() {
        if i > 0 && (whole.len() - i) % 3 == 0 {
            grouped.push(',');
        }
        grouped.push(c);
    }
    let sign = if cents.is_sign_negative() && !cents.is_zero() {
        "-"
    } else {
        ""
    };
    format!("{sign}{grouped}.{fraction:0<2}")
}

/// An ownership share as a percentage, without trailing zeros: `50`, `33.5`.
pub fn percent_text(ownership: Decimal) -> String {
    (ownership * Decimal::ONE_HUNDRED).normalize().to_string()
}

/// Today's date on this computer.
pub fn today() -> NaiveDate {
    chrono::Local::now().date_naive()
}

/// The date and time now on this computer.
pub fn now_local() -> chrono::NaiveDateTime {
    chrono::Local::now().naive_local()
}

/// An amount with its sign shown: `+250.00`, `-12.00`.
pub(super) fn signed_amount(money: Money) -> Amount {
    let mut amount = Amount::new(money);
    if money.amount > Decimal::ZERO {
        amount.text = format!("+{}", amount.text);
    }
    amount
}

/// The notes on net worth as a whole (the spreadsheet's History notes), by
/// date. Notes on one account are left out.
pub(super) fn history_notes(db: &Db) -> ScreenResult<BTreeMap<NaiveDate, Vec<String>>> {
    let mut notes: BTreeMap<NaiveDate, Vec<String>> = BTreeMap::new();
    for note in db.annotations()? {
        if note.account_id.is_none() {
            notes.entry(note.date).or_default().push(note.text);
        }
    }
    Ok(notes)
}

/// "No USD to CAD rate on or before 2026-12-20." (several pairs: "No USD to
/// CAD or EUR to CAD rate on or before ...").
pub(super) fn missing_rate_note(pairs: &[(Currency, Currency)], date: NaiveDate) -> String {
    format!(
        "No {} rate on or before {date}.",
        pair_texts(pairs).join(" or ")
    )
}

/// A display currency for the dashboard: CAD or USD only.
pub(super) fn dashboard_currency_code(field: &str, text: &str) -> ScreenResult<Currency> {
    match text.trim().to_uppercase().as_str() {
        "CAD" => Ok(Currency::CAD),
        "USD" => Ok(Currency::USD),
        _ => Err(ScreenError::field(field, "Pick CAD or USD.")),
    }
}

/// A fraction as a whole percent: `0.1234` is `12%`. Rounds half away from
/// zero; a result of zero never shows a minus sign.
pub(super) fn whole_percent(fraction: Decimal) -> String {
    let percent = (fraction * Decimal::ONE_HUNDRED)
        .round_dp_with_strategy(0, rust_decimal::RoundingStrategy::MidpointAwayFromZero);
    if percent.is_zero() {
        "0%".to_string()
    } else {
        format!("{}%", percent.normalize())
    }
}

/// "USD to CAD" for each missing pair, in order.
fn pair_texts(pairs: &[(Currency, Currency)]) -> Vec<String> {
    pairs
        .iter()
        .map(|(from, to)| format!("{from} to {to}"))
        .collect()
}

// ---------------------------------------------------------------------------
// Parsing typed text. Each takes the name of the form field, so an error
// shows in the right place.

/// Text with surrounding spaces removed; `None` when nothing is left.
fn optional_text(text: &str) -> Option<String> {
    let trimmed = text.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_string())
}

/// "Equities / US equity" for a second-level class, the name for a top-level
/// one. Every screen labels classes this way.
pub fn class_label(classes: &[crate::model::AssetClass], id: crate::ids::AssetClassId) -> String {
    let Some(class) = classes.iter().find(|c| c.id == id) else {
        return "Unknown class".to_string();
    };
    match class
        .parent_id
        .and_then(|p| classes.iter().find(|c| c.id == p))
    {
        Some(parent) => format!("{} / {}", parent.name, class.name),
        None => class.name.clone(),
    }
}

/// Every class as a choice, as a tree (a top-level class, then its children),
/// labelled with [`class_label`].
pub fn class_choices(classes: &[crate::model::AssetClass]) -> Vec<ListChoice> {
    let mut out = Vec::new();
    for top in classes.iter().filter(|c| c.parent_id.is_none()) {
        out.push(top);
        out.extend(classes.iter().filter(|c| c.parent_id == Some(top.id)));
    }
    out.into_iter()
        .map(|c| ListChoice {
            value: c.id.to_string(),
            label: class_label(classes, c.id),
        })
        .collect()
}

/// A typed amount. Thousands separators and spaces are allowed (`12,500.00`).
fn parse_amount(field: &str, text: &str) -> ScreenResult<Decimal> {
    let plain: String = text
        .chars()
        .filter(|c| *c != ',' && !c.is_whitespace())
        .collect();
    if plain.is_empty() {
        return Err(ScreenError::field(field, "enter an amount"));
    }
    crate::money::parse_decimal("amount", &plain)
        .map_err(|_| ScreenError::field(field, format!("\"{}\" is not a number", text.trim())))
}

fn optional_amount(field: &str, text: &str) -> ScreenResult<Option<Decimal>> {
    if text.trim().is_empty() {
        Ok(None)
    } else {
        parse_amount(field, text).map(Some)
    }
}

/// A typed ownership percentage (`50` for half).
fn parse_percent(field: &str, text: &str) -> ScreenResult<Ownership> {
    let percent = parse_amount(field, text.trim().trim_end_matches('%'))
        .map_err(|_| ScreenError::field(field, "enter a percentage, for example 100 or 50"))?;
    Ownership::new(percent / Decimal::ONE_HUNDRED)
        .map_err(|_| ScreenError::field(field, "must be more than 0 and at most 100"))
}

fn parse_date(field: &str, text: &str) -> ScreenResult<NaiveDate> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Err(ScreenError::field(field, "enter a date"));
    }
    NaiveDate::parse_from_str(trimmed, "%Y-%m-%d")
        .map_err(|_| ScreenError::field(field, "enter a date as YYYY-MM-DD"))
}

fn optional_date(field: &str, text: &str) -> ScreenResult<Option<NaiveDate>> {
    if text.trim().is_empty() {
        Ok(None)
    } else {
        parse_date(field, text).map(Some)
    }
}

fn parse_currency(field: &str, text: &str) -> ScreenResult<Currency> {
    Currency::new(&text.trim().to_uppercase())
        .map_err(|_| ScreenError::field(field, "enter a 3-letter currency code such as CAD or USD"))
}

fn parse_id<T: FromStr>(field: &str, text: &str) -> ScreenResult<T> {
    text.trim()
        .parse()
        .map_err(|_| ScreenError::field(field, "choose one from the list"))
}

/// An ID that may be empty, for "none" or "new".
fn optional_id<T: FromStr>(field: &str, text: &str) -> ScreenResult<Option<T>> {
    match text.trim() {
        "" => Ok(None),
        id => parse_id(field, id).map(Some),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rust_decimal::dec;

    #[test]
    fn money_text_groups_thousands_and_rounds_to_cents() {
        assert_eq!(money_text(dec!(1234567.891)), "1,234,567.89");
        assert_eq!(money_text(dec!(-1234.5)), "-1,234.50");
        assert_eq!(money_text(dec!(12)), "12.00");
        assert_eq!(money_text(dec!(-0.001)), "0.00");
        assert_eq!(money_text(dec!(999)), "999.00");
    }

    #[test]
    fn typed_amounts_allow_separators_but_nothing_else() {
        assert_eq!(parse_amount("a", "12,500.00").unwrap(), dec!(12500.00));
        assert_eq!(parse_amount("a", " 1 000 ").unwrap(), dec!(1000));
        assert_eq!(parse_amount("a", "-5").unwrap(), dec!(-5));
        let err = parse_amount("parts.0.amount", "12k").unwrap_err();
        assert_eq!(err.field.as_deref(), Some("parts.0.amount"));
        assert_eq!(
            parse_amount("a", "").unwrap_err().message,
            "enter an amount"
        );
    }

    #[test]
    fn percentages_become_fractions() {
        assert_eq!(parse_percent("o", "50").unwrap().value(), dec!(0.5));
        assert_eq!(parse_percent("o", "100%").unwrap().value(), dec!(1));
        assert!(parse_percent("o", "0").is_err());
        assert!(parse_percent("o", "101").is_err());
        assert!(parse_percent("o", "half").is_err());
        assert_eq!(percent_text(dec!(0.335)), "33.5");
        assert_eq!(percent_text(dec!(1.0000)), "100");
    }

    #[test]
    fn missing_rate_notes_name_every_pair() {
        let date = NaiveDate::from_ymd_opt(2026, 12, 20).unwrap();
        let usd = (Currency::USD, Currency::CAD);
        let eur = (Currency::new("EUR").unwrap(), Currency::CAD);
        assert_eq!(
            missing_rate_note(&[usd], date),
            "No USD to CAD rate on or before 2026-12-20."
        );
        assert_eq!(
            missing_rate_note(&[usd, eur], date),
            "No USD to CAD or EUR to CAD rate on or before 2026-12-20."
        );
    }

    #[test]
    fn dashboard_currencies_are_cad_or_usd() {
        assert_eq!(
            dashboard_currency_code("c", " usd ").unwrap(),
            Currency::USD
        );
        assert_eq!(dashboard_currency_code("c", "CAD").unwrap(), Currency::CAD);
        let err = dashboard_currency_code("display_currency", "EUR").unwrap_err();
        assert_eq!(err.field.as_deref(), Some("display_currency"));
        assert_eq!(err.message, "Pick CAD or USD.");
    }

    #[test]
    fn whole_percent_rounds_half_away_from_zero() {
        assert_eq!(whole_percent(dec!(0.1234)), "12%");
        assert_eq!(whole_percent(dec!(0.125)), "13%");
        assert_eq!(whole_percent(dec!(-0.125)), "-13%");
        assert_eq!(whole_percent(dec!(-0.001)), "0%");
        assert_eq!(whole_percent(dec!(1)), "100%");
    }

    #[test]
    fn dates_and_currencies_parse() {
        assert_eq!(
            parse_date("d", "2026-03-31").unwrap(),
            NaiveDate::from_ymd_opt(2026, 3, 31).unwrap()
        );
        assert!(parse_date("d", "31/03/2026").is_err());
        assert_eq!(parse_currency("c", " usd ").unwrap(), Currency::USD);
        assert!(parse_currency("c", "dollars").is_err());
    }
}

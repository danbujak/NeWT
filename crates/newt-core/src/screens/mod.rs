//! What the app's screens read and what its forms send (specs 007 and 010).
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
mod entries;
mod groups;
mod snapshot;
mod update_all;

pub use accounts::*;
pub use entries::*;
pub use groups::*;
pub use snapshot::*;
pub use update_all::*;

use std::str::FromStr;

use chrono::NaiveDate;
use rust_decimal::Decimal;
use serde::Serialize;

use crate::error::Error;
use crate::money::{Currency, Money, Ownership};

/// The result of a screen call.
pub type ScreenResult<T> = std::result::Result<T, ScreenError>;

/// An error to show on a screen.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, thiserror::Error)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[error("{message}")]
pub struct ScreenError {
    /// The form field the message belongs beside, for example `name` or
    /// `parts.1.amount`. `None` for an error about the whole form or screen.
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

//! What the AI chat may see of the database (spec 039): its instructions and
//! the read-only lookups.
//!
//! A language model gets no figure except through [`run_tool`]. It takes
//! `&Db`, so a lookup can't write. Each figure comes from the same code the
//! screens use. Account digits and notes are never part of a result.

mod tools;

#[cfg(test)]
mod tests;

use chrono::NaiveDate;

use crate::money::Currency;

pub use tools::{ToolDefinition, ToolOutcome, run_tool, tool_definitions};

/// A list in a result is cut to this many rows, the newest kept.
pub const MAX_ROWS: usize = 500;

const INSTRUCTIONS: &str = include_str!("instructions.txt");

/// The fixed instructions sent with every request. They hold no figures and no
/// names: only the date and the display currency are filled in.
pub fn instructions(today: NaiveDate, currency: Currency) -> String {
    INSTRUCTIONS
        .replace("{today}", &today.to_string())
        .replace("{currency}", &currency.to_string())
}

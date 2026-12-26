//! What the AI chat may see of the database (spec 039): its instructions and
//! the read-only lookups, and the drafts it may propose.
//!
//! A language model gets no figure except through [`run_tool`]. It takes
//! `&Db`, so neither a lookup nor a draft can write. Each figure comes from the same code the
//! screens use. Account digits and notes are never part of a result.

mod attachments;
mod choices;
mod cost;
mod drafts;
mod tools;

#[cfg(test)]
mod attachments_tests;
#[cfg(test)]
mod drafts_tests;

#[cfg(test)]
mod tests;

use chrono::NaiveDate;

use crate::money::Currency;

pub use attachments::{
    Attachment, AttachmentError, FileInfo, FileKind, MAX_FILE_BYTES, MAX_FILES, file_infos,
    read_files,
};
pub use choices::{
    Connection, MODELS, Model, PRICES_DATE, claude_path, connection, model, set_claude_path,
    set_connection, set_model,
};
pub use cost::{Tokens, about_usd, request_cost};
pub use drafts::add as add_draft;
pub use tools::{ToolDefinition, ToolOutcome, looking_line, run_tool, tool_definitions};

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

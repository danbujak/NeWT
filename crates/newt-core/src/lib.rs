//! NeWT's core library.
//!
//! Every rule in NeWT lives in this crate. The desktop app (`app/src-tauri`)
//! and the command-line tool (`newt-cli`) only call into it.
//!
//! - [`money`]: `Currency`, `Money` and `Ownership`, exact and always valid.
//! - [`model`]: the records NeWT stores (spec 001).
//! - [`db`]: opening `newt.db`, migrations, and the single write path that
//!   logs every write in the `changes` table.
//! - `convert`: moving an older database's balances into holdings (spec 027).
//! - [`assistant`]: what the AI chat may look up (spec 039).
//! - [`backup`]: backups, restore and the daily backup (spec 008).
//! - [`calc`]: net worth as of a date, rollups, appreciation and growth
//!   metrics.
//! - [`fx`]: USD to CAD rates fetched from the Bank of Canada.
//! - [`goals`]: goal buckets and what is in them (spec 029).
//! - [`goals_import`]: bringing over past goal figures from a file.
//! - [`import`]: the spreadsheet history import.
//! - [`merge`]: folding one account into another (spec 018).
//! - [`past_mix`], [`past_mix_import`]: the share of net worth in each asset
//!   class over past date ranges (spec 040).
//! - [`rename`]: renaming accounts in bulk from a file (spec 016).
//! - [`restate`]: old CAD figures of USD accounts restated as USD (spec 034).
//! - [`retirement`]: income levels and the sources that pay them (spec 031).
//! - [`retirement_plans`], [`simulation`], [`market_history`]: saved plans and
//!   how often the money lasts under them (spec 048).
//! - [`series`]: typed lines plotted beside net worth (spec 033).
//! - [`store`]: create, read, update and delete for each record, with the
//!   validation rules.
//! - [`files`]: opening, creating and saving database files the user picks (specs 021, 025).
//! - [`recent`]: the recently opened databases of this computer (spec 025).
//! - [`sample`]: the made-up sample database (spec 020).
//! - [`screens`]: what the app's screens read and its forms send (spec 007).

pub mod assessments;
pub mod assistant;
pub mod backup;
pub mod bank_change;
pub mod beneficiaries;
pub mod calc;
mod convert;
pub mod db;
pub mod error;
pub mod estate;
pub mod export;
pub mod files;
pub mod fx;
pub mod goals;
pub mod goals_import;
mod holdings;
pub mod ids;
pub mod import;
pub mod income;
pub mod income_flow;
pub mod income_import;
pub mod income_lines;
pub mod income_rows;
pub mod income_sections;
pub mod market_history;
pub mod merge;
pub mod model;
pub mod money;
pub mod past_mix;
pub mod past_mix_import;
pub mod plan;
pub mod recent;
pub mod rename;
pub mod report;
pub mod restate;
pub mod retirement;
mod retirement_carry;
pub mod retirement_incomes;
pub mod retirement_plans;
pub mod sample;
pub mod screens;
mod seed;
pub mod series;
pub mod simulation;
pub mod store;

pub use calc::Ledger;
pub use db::{Db, Writer};
pub use error::{Error, Result};
pub use money::{Currency, Money, Ownership};
/// Exact decimal numbers, re-exported so callers use the same version.
pub use rust_decimal::Decimal;
pub use seed::{STARTING_ACCOUNT_TYPES, STARTING_TAX_TREATMENTS};
pub use store::Queries;

/// The version of NeWT, shared by every crate in the workspace.
///
/// It comes from `[workspace.package] version` in the top-level `Cargo.toml`.
pub fn version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_is_the_workspace_version() {
        assert_eq!(version(), "0.1.0");
    }
}

//! Renaming accounts in bulk (spec 016): a file lists each account's current
//! name and the name it should have. Each rename goes through the same write
//! path as the Edit account form, so it is logged and keeps the account's ID,
//! entries and notes.

use serde::Deserialize;

use crate::db::Writer;
use crate::error::{Error, Result};
use crate::store::Queries;

/// The whole rename file.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RenameFile {
    #[serde(default, rename = "rename")]
    pub renames: Vec<Rename>,
}

/// One account's new name.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rename {
    /// The account's current name.
    pub from: String,
    /// Its new name.
    pub to: String,
    /// Only the account with this institution, to tell apart accounts that
    /// share a name.
    pub institution: Option<String>,
    /// Only the account with these last 4 digits.
    pub number_hint: Option<String>,
}

/// What a bulk rename did.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RenameReport {
    pub renamed: usize,
    /// Already had the new name, so nothing was written.
    pub unchanged: usize,
}

impl RenameFile {
    /// Reads a rename file's text.
    pub fn parse(text: &str) -> Result<RenameFile> {
        toml::from_str(text).map_err(|e| Error::Import(format!("the rename file: {e}")))
    }
}

/// Applies `renames` in one write: all of them or none. Each must match
/// exactly one open or closed live account (by its current name, narrowed by
/// institution and last 4 digits when given), or already have the new name.
pub fn rename_accounts(w: &mut Writer<'_>, renames: &[Rename]) -> Result<RenameReport> {
    let mut accounts = w.accounts()?;
    let mut report = RenameReport::default();
    for r in renames {
        if r.to.trim().is_empty() {
            return Err(Error::Import(format!(
                "\"{}\" can't be renamed to nothing",
                r.from
            )));
        }
        let fits = |a: &crate::model::Account, name: &str| {
            a.name == name
                && r.institution
                    .as_deref()
                    .is_none_or(|i| a.institution.as_deref() == Some(i))
                && r.number_hint
                    .as_deref()
                    .is_none_or(|h| a.number_hint.as_deref() == Some(h))
        };
        let found: Vec<usize> = accounts
            .iter()
            .enumerate()
            .filter(|(_, a)| fits(a, &r.from))
            .map(|(i, _)| i)
            .collect();
        match found.as_slice() {
            [i] => {
                accounts[*i].name = r.to.trim().to_string();
                w.update_account(&accounts[*i])?;
                report.renamed += 1;
            }
            [] if accounts.iter().any(|a| fits(a, &r.to)) => report.unchanged += 1,
            [] => {
                return Err(Error::Import(format!(
                    "no account is named \"{}\"{}",
                    r.from,
                    describe(r)
                )));
            }
            _ => {
                return Err(Error::Import(format!(
                    "more than one account is named \"{}\"{}: add its institution or last 4 digits to the rename",
                    r.from,
                    describe(r)
                )));
            }
        }
    }
    Ok(report)
}

fn describe(r: &Rename) -> String {
    let mut parts = Vec::new();
    parts.extend(r.institution.clone());
    parts.extend(r.number_hint.as_ref().map(|h| format!("({h})")));
    if parts.is_empty() {
        String::new()
    } else {
        format!(" with {}", parts.join(" "))
    }
}

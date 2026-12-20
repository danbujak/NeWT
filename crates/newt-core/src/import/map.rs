//! The import map: which spreadsheet names belong to which NeWT account.
//!
//! Account names drifted over the years ("12 Main" and "12 Main St."), so
//! the person importing confirms the matching in a map file kept outside the
//! repository. [`propose_map`] writes a first draft from the workbook.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use chrono::NaiveDate;
use serde::{Deserialize, Serialize};

use super::workbook::{RowType, SheetRow, Workbook};
use crate::error::{Error, Result};
use crate::money::{Currency, parse_decimal};
use rust_decimal::Decimal;

/// The whole map file.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub struct ImportMap {
    #[serde(default, rename = "account")]
    pub accounts: Vec<MappedAccount>,
    /// Fixes for rows that are wrong in the spreadsheet itself.
    #[serde(default, rename = "correction", skip_serializing_if = "Vec::is_empty")]
    pub corrections: Vec<Correction>,
    /// Differences from the History tab that the person importing has
    /// checked and accepts.
    #[serde(default, rename = "accepted", skip_serializing_if = "Vec::is_empty")]
    pub accepted: Vec<AcceptedDifference>,
}

/// A fix for one spreadsheet row, applied before importing: either drop the
/// row (`skip`) or replace its Amount (`new_amount`, in the row's currency).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Correction {
    /// The snapshot's date, YYYY-MM-DD.
    pub date: String,
    /// The row's Name.
    pub row: String,
    /// The row's Type, for example "Investment".
    #[serde(rename = "type")]
    pub row_type: String,
    /// The row's Amount as the spreadsheet has it, to pick the right row.
    pub amount: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub skip: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub new_amount: Option<String>,
    /// Why, for the person reading the file later.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

/// A checked difference between NeWT and one History row.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AcceptedDifference {
    /// The History row's date, YYYY-MM-DD.
    pub date: String,
    /// NeWT minus History, exactly as `newt import --check` prints it.
    /// Left out, it accepts a History row that no snapshot matches.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub difference: Option<String>,
    /// Why it is accepted.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

fn map_date(what: &str, text: &str) -> Result<NaiveDate> {
    text.trim().parse().map_err(|_| {
        Error::Import(format!(
            "{what} in the map: \"{text}\" is not a YYYY-MM-DD date"
        ))
    })
}

fn map_amount(what: &str, text: &str) -> Result<Decimal> {
    parse_decimal("amount", text.trim())
        .map_err(|_| Error::Import(format!("{what} in the map: \"{text}\" is not a number")))
}

/// One NeWT account and the spreadsheet names that belong to it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MappedAccount {
    /// The account's name in NeWT.
    pub name: String,
    /// An account type by name, for example "Investment".
    #[serde(rename = "type")]
    pub type_name: String,
    /// The account's main currency, for example "CAD".
    pub currency: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub institution: Option<String>,
    /// A tax treatment by name, for example "TFSA".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tax_treatment: Option<String>,
    /// Last 4 digits of the account number.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub number_hint: Option<String>,
    /// Every name this account has had in the spreadsheet.
    pub rows: Vec<String>,
    /// For an asset whose Balance column holds a loan: the loan account's name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub loan_name: Option<String>,
    /// The loan account's type, for example "Mortgage".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub loan_type: Option<String>,
    /// The account's notes, for example earlier names or numbers. Left out,
    /// the account's notes aren't changed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notes: Option<String>,
    /// Dated notes about the account, for example "Converted from another
    /// card". Each becomes a note on the account on that date.
    #[serde(default, rename = "note", skip_serializing_if = "Vec::is_empty")]
    pub dated_notes: Vec<DatedNote>,
}

/// A note about one account on one date.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DatedNote {
    /// YYYY-MM-DD.
    pub date: String,
    pub text: String,
}

impl ImportMap {
    /// Reads a map file's text.
    pub fn parse(text: &str) -> Result<ImportMap> {
        let map: ImportMap =
            toml::from_str(text).map_err(|e| Error::Import(format!("the map file: {e}")))?;
        map.check()?;
        Ok(map)
    }

    /// Checks the map on its own: names present, no spreadsheet name in two
    /// accounts, valid currencies, and loan fields given together.
    pub fn check(&self) -> Result<()> {
        let mut seen: HashMap<&str, &str> = HashMap::new();
        let mut names = BTreeSet::new();
        for a in &self.accounts {
            if a.name.trim().is_empty() {
                return Err(Error::Import("an account in the map has no name".into()));
            }
            for name in std::iter::once(&a.name).chain(a.loan_name.iter()) {
                if !names.insert(name.as_str()) {
                    return Err(Error::Import(format!(
                        "two accounts in the map are named \"{name}\""
                    )));
                }
            }
            Currency::new(&a.currency)
                .map_err(|e| Error::Import(format!("\"{}\" in the map: {e}", a.name)))?;
            if a.loan_name.is_some() != a.loan_type.is_some() {
                return Err(Error::Import(format!(
                    "\"{}\" in the map: give both loan_name and loan_type, or neither",
                    a.name
                )));
            }
            if a.rows.is_empty() {
                return Err(Error::Import(format!(
                    "\"{}\" in the map lists no spreadsheet rows",
                    a.name
                )));
            }
            let mut seen_notes = BTreeSet::new();
            for n in &a.dated_notes {
                map_date(&format!("a note on \"{}\"", a.name), &n.date)?;
                if !seen_notes.insert((n.date.trim(), n.text.trim())) {
                    return Err(Error::Import(format!(
                        "\"{}\" in the map has the same note twice",
                        a.name
                    )));
                }
                if n.text.trim().is_empty() {
                    return Err(Error::Import(format!(
                        "a note on \"{}\" in the map has no text",
                        a.name
                    )));
                }
            }
            for row in &a.rows {
                if let Some(other) = seen.insert(row.as_str(), a.name.as_str()) {
                    return Err(Error::Import(format!(
                        "the spreadsheet name \"{row}\" is listed under both \"{other}\" and \"{}\"",
                        a.name
                    )));
                }
            }
        }
        for c in &self.corrections {
            let what = format!("the correction for \"{}\" on {}", c.row, c.date);
            map_date(&what, &c.date)?;
            map_amount(&what, &c.amount)?;
            RowType::parse(&c.row_type)
                .ok_or_else(|| Error::Import(format!("{what}: unknown type \"{}\"", c.row_type)))?;
            match (&c.new_amount, c.skip) {
                (Some(n), false) => {
                    map_amount(&what, n)?;
                }
                (None, true) => {}
                _ => {
                    return Err(Error::Import(format!(
                        "{what}: give either skip = true or new_amount"
                    )));
                }
            }
        }
        for a in &self.accepted {
            let what = format!("the accepted difference on {}", a.date);
            map_date(&what, &a.date)?;
            if let Some(d) = &a.difference {
                map_amount(&what, d)?;
            }
        }
        Ok(())
    }

    /// Applies the corrections to `workbook`. Each must match a row: the
    /// snapshot date, Name, Type and Amount all equal. When identical rows
    /// match, only the first is changed.
    pub fn apply_corrections(&self, workbook: &mut Workbook) -> Result<()> {
        for c in &self.corrections {
            let what = format!("the correction for \"{}\" on {}", c.row, c.date);
            let date = map_date(&what, &c.date)?;
            let amount = map_amount(&what, &c.amount)?;
            let row_type = RowType::parse(&c.row_type)
                .ok_or_else(|| Error::Import(format!("{what}: unknown type \"{}\"", c.row_type)))?;
            let snapshot = workbook
                .snapshots
                .iter_mut()
                .find(|s| s.date == date)
                .ok_or_else(|| Error::Import(format!("{what}: no snapshot has that date")))?;
            let i = snapshot
                .rows
                .iter()
                .position(|r| r.name == c.row && r.row_type == row_type && r.amount == amount)
                .ok_or_else(|| {
                    Error::Import(format!(
                        "{what}: no {} row with that name and an Amount of {amount}",
                        row_type.as_str()
                    ))
                })?;
            match &c.new_amount {
                Some(n) => {
                    let row = &mut snapshot.rows[i];
                    row.amount = map_amount(&what, n)?;
                    row.amount_cad = None;
                }
                None => {
                    snapshot.rows.remove(i);
                }
            }
        }
        Ok(())
    }

    /// Whether the map accepts the difference in `comparison`, compared to
    /// the cent, or accepts that no snapshot matches its History row.
    pub fn accepts(&self, comparison: &super::Comparison) -> bool {
        let difference = comparison.difference().map(|d| d.round_dp(2));
        self.accepted.iter().any(|a| {
            let accepted = match &a.difference {
                Some(text) => parse_decimal("amount", text.trim()).ok(),
                None => None,
            };
            a.date.trim().parse::<NaiveDate>().ok() == Some(comparison.history_date)
                && accepted == difference
        })
    }

    /// Which account (by index) each spreadsheet name belongs to.
    pub fn by_row_name(&self) -> HashMap<&str, usize> {
        self.accounts
            .iter()
            .enumerate()
            .flat_map(|(i, a)| a.rows.iter().map(move |r| (r.as_str(), i)))
            .collect()
    }

    /// Spreadsheet names in the workbook that the map doesn't list.
    pub fn unmapped(&self, workbook: &Workbook) -> Vec<String> {
        let known = self.by_row_name();
        let missing: BTreeSet<String> = workbook
            .snapshots
            .iter()
            .flat_map(|s| s.rows.iter())
            .filter(|r| !known.contains_key(r.name.as_str()))
            .map(|r| r.name.clone())
            .collect();
        missing.into_iter().collect()
    }

    /// The map as TOML.
    pub fn to_toml(&self) -> Result<String> {
        toml::to_string(self).map_err(|e| Error::Import(format!("writing the map: {e}")))
    }
}

/// A key that matches spreadsheet names differing only in case, punctuation,
/// spacing, or a trailing street word ("12 Main" and "12 Main St.").
/// Digits in brackets are kept, so "(1234)" and "(5678)" stay apart.
fn match_key(name: &str) -> String {
    let lower = name.to_lowercase();
    let mut words: Vec<String> = lower
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(str::to_string)
        .collect();
    while words
        .last()
        .is_some_and(|w| ["rd", "road", "st", "street", "ave", "avenue"].contains(&w.as_str()))
        && words.len() > 1
    {
        words.pop();
    }
    words.concat()
}

/// The name without account numbers in brackets, and the last 4 digits of
/// the last such number: "Example Savings (123456)" gives
/// ("Example Savings", Some("3456")).
fn split_number(name: &str) -> (String, Option<String>) {
    let mut clean = String::new();
    let mut hint = None;
    let mut rest = name;
    while let Some(open) = rest.find('(') {
        let Some(close) = rest[open..].find(')') else {
            break;
        };
        let inside = &rest[open + 1..open + close];
        clean.push_str(&rest[..open]);
        let digits: Vec<&str> = inside
            .split(|c: char| !c.is_ascii_digit())
            .filter(|d| !d.is_empty())
            .collect();
        let only_numbers = inside
            .chars()
            .all(|c| c.is_ascii_digit() || c == '/' || c == ' ' || c == '-');
        if only_numbers {
            if let Some(last) = digits.last() {
                hint = Some(last[last.len().saturating_sub(4)..].to_string());
            }
        } else {
            clean.push_str(&rest[open..open + close + 1]);
        }
        rest = &rest[open + close + 1..];
    }
    clean.push_str(rest);
    let clean = clean.split_whitespace().collect::<Vec<_>>().join(" ");
    (clean, hint)
}

fn tax_treatment_for(sub_type: Option<&str>) -> Option<String> {
    match sub_type? {
        "TFSA" => Some("TFSA".into()),
        "RRSP" => Some("RRSP".into()),
        "Unregistered" | "Crypto" => Some("Unregistered".into()),
        "401k" => Some("401k".into()),
        "IRA" => Some("IRA".into()),
        _ => None,
    }
}

/// A first draft of the map: names that differ only in case, punctuation or
/// a trailing street word are put together, and each account's type, tax
/// treatment, currency and institution come from its rows (the newest
/// wins). The person importing checks and edits it before importing.
pub fn propose_map(workbook: &Workbook) -> ImportMap {
    struct Seen<'a> {
        rows: Vec<(NaiveDate, &'a SheetRow)>,
    }
    let mut groups: BTreeMap<String, Seen<'_>> = BTreeMap::new();
    for snapshot in &workbook.snapshots {
        for row in &snapshot.rows {
            groups
                .entry(match_key(&row.name))
                .or_insert_with(|| Seen { rows: Vec::new() })
                .rows
                .push((snapshot.date, row));
        }
    }
    let has_currency_column: BTreeSet<NaiveDate> = workbook
        .snapshots
        .iter()
        .filter(|s| s.usd_cad.is_some())
        .map(|s| s.date)
        .collect();

    let mut accounts: Vec<MappedAccount> = groups
        .into_values()
        .map(|seen| {
            let rows = &seen.rows;
            let newest = |keep: &dyn Fn(&SheetRow) -> bool| {
                rows.iter().rev().find(|(_, r)| keep(r)).map(|(_, r)| *r)
            };
            let latest = rows.last().map(|(_, r)| *r);
            let types: BTreeSet<RowType> = rows.iter().map(|(_, r)| r.row_type).collect();
            let sub = |t: RowType| newest(&|r| r.row_type == t).and_then(|r| r.sub_type.clone());
            let type_name = if types.contains(&RowType::Asset) {
                match sub(RowType::Asset).as_deref() {
                    Some("Property") => "Property",
                    Some("Vehicle") => "Vehicle",
                    _ => "Other asset",
                }
            } else if types.contains(&RowType::Credit) {
                match sub(RowType::Credit).as_deref() {
                    Some("LOC") => "Line of credit",
                    Some("Credit Card") => "Credit card",
                    _ => "Loan",
                }
            } else if types.contains(&RowType::Investment) {
                "Investment"
            } else if types.contains(&RowType::Cash) {
                "Cash"
            } else {
                "Property"
            };
            let currency = rows
                .iter()
                .rev()
                .find(|(d, _)| has_currency_column.contains(d))
                .map_or(Currency::CAD, |(_, r)| r.currency);
            let tax_treatment = newest(&|r| {
                matches!(r.row_type, RowType::Investment | RowType::Cash)
                    && tax_treatment_for(r.sub_type.as_deref()).is_some()
            })
            .and_then(|r| tax_treatment_for(r.sub_type.as_deref()));
            let latest_name = latest.map(|r| r.name.clone()).unwrap_or_default();
            let (name, number_hint) = split_number(&latest_name);
            let has_loan = rows
                .iter()
                .any(|(_, r)| r.row_type == RowType::Asset && !r.balance.is_zero());
            let (loan_name, loan_type) = if has_loan {
                let loan_type = if type_name == "Property" {
                    "Mortgage"
                } else {
                    "Loan"
                };
                (
                    Some(format!("{name} {}", loan_type.to_lowercase())),
                    Some(loan_type.to_string()),
                )
            } else {
                (None, None)
            };
            let names: BTreeSet<String> = rows.iter().map(|(_, r)| r.name.clone()).collect();
            MappedAccount {
                name,
                type_name: type_name.to_string(),
                currency: currency.to_string(),
                institution: newest(&|r| r.institution.is_some())
                    .and_then(|r| r.institution.clone()),
                tax_treatment,
                number_hint,
                rows: names.into_iter().collect(),
                loan_name,
                loan_type,
                notes: None,
                dated_notes: Vec::new(),
            }
        })
        .collect();
    // Two groups can clean up to the same name: keep names unique.
    let mut used: HashMap<String, usize> = HashMap::new();
    for a in &mut accounts {
        let n = used.entry(a.name.clone()).or_insert(0);
        *n += 1;
        if *n > 1 {
            a.name = format!("{} ({})", a.name, n);
            if let (Some(_), Some(t)) = (&a.loan_name, &a.loan_type) {
                a.loan_name = Some(format!("{} {}", a.name, t.to_lowercase()));
            }
        }
    }
    accounts.sort_by(|a, b| (&a.type_name, &a.name).cmp(&(&b.type_name, &b.name)));
    ImportMap {
        accounts,
        ..ImportMap::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accounts_that_clean_to_one_name_get_unique_loan_names() {
        use super::super::workbook::Snapshot;
        use rust_decimal::dec;
        let house = |name: &str| SheetRow {
            name: name.into(),
            row_type: RowType::Asset,
            sub_type: Some("Property".into()),
            institution: None,
            amount: dec!(300000),
            amount_cad: None,
            currency: Currency::CAD,
            balance: dec!(-100000),
            ownership: Decimal::ONE,
        };
        let book = Workbook {
            snapshots: vec![Snapshot {
                sheet: "Archive".into(),
                date: NaiveDate::from_ymd_opt(2020, 1, 1).unwrap(),
                usd_cad: None,
                rows: vec![house("12 Main (1111)"), house("12 Main (2222)")],
            }],
            ..Workbook::default()
        };
        let map = propose_map(&book);
        map.check().unwrap();
        let loans: BTreeSet<_> = map
            .accounts
            .iter()
            .filter_map(|a| a.loan_name.clone())
            .collect();
        assert_eq!(
            loans,
            ["12 Main mortgage", "12 Main (2) mortgage"]
                .map(String::from)
                .into_iter()
                .collect()
        );
    }

    #[test]
    fn match_key_ignores_case_punctuation_and_street_words() {
        assert_eq!(match_key("12 Main St."), match_key("12 Main"));
        assert_eq!(match_key("12 main st"), match_key("12 Main Street"));
        assert_ne!(
            match_key("Example Taxable (1111)"),
            match_key("Example Taxable (2222)")
        );
        assert_eq!(match_key("St"), "st");
    }

    #[test]
    fn split_number_keeps_only_the_last_four_digits() {
        assert_eq!(
            split_number("Example Savings (123456)"),
            ("Example Savings".to_string(), Some("3456".to_string()))
        );
        assert_eq!(
            split_number("Example 401(k) (1111/22222)"),
            ("Example 401(k)".to_string(), Some("2222".to_string()))
        );
        assert_eq!(
            split_number("Example Card ()"),
            ("Example Card".to_string(), None)
        );
        assert_eq!(split_number("Plain"), ("Plain".to_string(), None));
    }
}

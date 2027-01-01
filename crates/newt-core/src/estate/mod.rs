//! The estate summary (spec 042): every open account, who it goes to and about
//! what it is worth, for an executor or estate planner. [`summary`] gathers
//! what it says and [`write_pdf`] lays it out.

use std::collections::HashMap;
use std::fs;
use std::path::Path;

use chrono::NaiveDate;
use rust_decimal::{Decimal, RoundingStrategy};

use crate::beneficiaries::{Beneficiary, all_beneficiaries};
use crate::calc::Ledger;
use crate::db::Db;
use crate::error::{Error, Result};
use crate::money::{Currency, Money};
use crate::store::Queries;

pub(crate) mod pdf;
mod widths;

/// The heading for accounts with no institution.
const NO_INSTITUTION: &str = "Other";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EstateSummary {
    pub date: NaiveDate,
    pub currency: Currency,
    /// Your share of everything owned.
    pub assets: Money,
    /// Your share of everything owed, as a positive amount.
    pub debts: Money,
    pub net_worth: Money,
    /// By institution, in name order, accounts without one last.
    pub institutions: Vec<EstateInstitution>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EstateInstitution {
    pub name: String,
    /// The accounts' shares added up, negative when more is owed than owned.
    pub total: Money,
    pub accounts: Vec<EstateAccount>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EstateAccount {
    pub name: String,
    /// The last 4 digits of the account number, at most.
    pub number_hint: Option<String>,
    pub type_name: String,
    pub tax_treatment: Option<String>,
    /// Your share as a fraction of 1.
    pub ownership: Decimal,
    pub beneficiaries: Vec<Beneficiary>,
    /// Your share, negative for a debt. `None` when the account has no entry.
    pub value: Option<Money>,
}

/// What the summary says on `date`, with values in `currency`. Fails when an
/// exchange rate is missing rather than leaving an account out of a total.
pub fn summary(db: &Db, date: NaiveDate, currency: Currency) -> Result<EstateSummary> {
    let valuation = Ledger::load(db)?.net_worth(date, currency)?;
    let values: HashMap<_, _> = valuation
        .accounts()
        .into_iter()
        .map(|v| (v.account_id, v))
        .collect();
    let types: HashMap<_, _> = db.account_types()?.into_iter().map(|t| (t.id, t)).collect();
    let treatments: HashMap<_, _> = db
        .tax_treatments()?
        .into_iter()
        .map(|t| (t.id, t.name))
        .collect();
    let mut beneficiaries = all_beneficiaries(db)?;

    let mut accounts = db.accounts()?;
    accounts.retain(|a| a.closed_on.is_none_or(|closed| closed > date));
    accounts.sort_by_key(|a| a.name.to_lowercase());

    let mut institutions: Vec<EstateInstitution> = Vec::new();
    for account in accounts {
        let value = values.get(&account.id);
        let institution = account
            .institution
            .clone()
            .unwrap_or_else(|| NO_INSTITUTION.to_string());
        let at = match institutions.iter().position(|i| i.name == institution) {
            Some(at) => at,
            None => {
                institutions.push(EstateInstitution {
                    name: institution,
                    total: Money::zero(currency),
                    accounts: Vec::new(),
                });
                institutions.len() - 1
            }
        };
        if let Some(v) = value {
            institutions[at].total.amount += v.net.amount;
        }
        institutions[at].accounts.push(EstateAccount {
            name: account.name,
            number_hint: account.number_hint,
            type_name: types
                .get(&account.type_id)
                .map(|t| t.name.clone())
                .unwrap_or_default(),
            tax_treatment: account
                .tax_treatment_id
                .and_then(|id| treatments.get(&id).cloned()),
            ownership: value.map_or(account.default_ownership.value(), |v| v.ownership),
            beneficiaries: beneficiaries.remove(&account.id).unwrap_or_default(),
            value: value.map(|v| v.net),
        });
    }
    institutions.sort_by_key(|i| (i.name == NO_INSTITUTION, i.name.to_lowercase()));

    Ok(EstateSummary {
        date,
        currency,
        assets: valuation.assets(),
        debts: valuation.liabilities(),
        net_worth: valuation.net_worth,
        institutions,
    })
}

/// An amount in whole units with thousands separators: `-$1,235`.
fn whole(amount: Decimal) -> String {
    let rounded = amount.round_dp_with_strategy(0, RoundingStrategy::MidpointAwayFromZero);
    let digits = rounded.abs().normalize().to_string();
    let mut grouped = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            grouped.push(',');
        }
        grouped.push(c);
    }
    let sign = if rounded < Decimal::ZERO { "-" } else { "" };
    format!("{sign}${grouped}")
}

/// Writes the summary as a PDF at `path`, replacing any file there.
pub fn write_pdf(summary: &EstateSummary, path: &Path) -> Result<()> {
    fs::write(path, pdf::render(summary)).map_err(|source| Error::Io {
        path: path.display().to_string(),
        source,
    })
}

#[cfg(test)]
mod tests {
    use rust_decimal::dec;

    use super::whole;

    #[test]
    fn whole_dollars() {
        assert_eq!(whole(dec!(0)), "$0");
        assert_eq!(whole(dec!(999.5)), "$1,000");
        assert_eq!(whole(dec!(-1234567.49)), "-$1,234,567");
        assert_eq!(whole(dec!(-0.4)), "$0");
    }
}

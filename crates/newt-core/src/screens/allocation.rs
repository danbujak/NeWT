//! The allocation tab (spec 022): net worth split by asset class on a date.
//!
//! The arithmetic is [`Ledger::allocation`]'s (spec 018). This module chooses
//! the dates on offer, flattens the rows for the screen and words the shares,
//! so the UI only maps fields.

use chrono::NaiveDate;
use rust_decimal::{Decimal, RoundingStrategy};
use serde::Serialize;

use super::*;
use crate::calc::{Allocation, AllocationClass, ClassAmount, Ledger};
use crate::db::Db;
use crate::error::Error;
use crate::model::AssetClass;

/// Everything the allocation tab shows.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct AllocationScreen {
    /// The date shown.
    pub date: String,
    pub is_today: bool,
    pub currency: String,
    /// Today first, then snapshot dates newest first.
    pub dates: Vec<DateChoice>,
    /// `None` when a rate is missing on the date (see `missing_rate`).
    pub net_worth: Option<Amount>,
    /// The message naming the missing rates; then there are no rows.
    pub missing_rate: Option<String>,
    /// Each top-level class followed by its second-level classes, Unclassified last.
    pub rows: Vec<AllocationLine>,
    pub has_unclassified: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct DateChoice {
    /// `""` for Today, otherwise `YYYY-MM-DD`.
    pub value: String,
    pub label: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct AllocationLine {
    /// A class name, "(not split)" or "Unclassified".
    pub label: String,
    /// 0 for a top-level class, 1 for a second-level class.
    pub depth: u8,
    /// The top-level class a second-level line sits under.
    pub parent_label: Option<String>,
    pub amount: Amount,
    /// The exact fraction as a decimal string; `None` when it is not shown.
    pub share: Option<String>,
    /// "62.5%", rounded to one decimal here; `None` when it is not shown.
    pub share_text: Option<String>,
}

/// A fraction as a percentage with one decimal: `0.625` is `62.5%`.
fn share_text(fraction: Decimal) -> String {
    let percent = (fraction * Decimal::ONE_HUNDRED)
        .round_dp_with_strategy(1, RoundingStrategy::MidpointAwayFromZero);
    let percent = if percent.is_zero() {
        Decimal::ZERO
    } else {
        percent
    };
    format!("{percent:.1}%")
}

fn class_name(classes: &[AssetClass], class: AllocationClass) -> String {
    let name_of = |id| {
        classes
            .iter()
            .find(|c| c.id == id)
            .map_or_else(|| "Unknown class".to_string(), |c| c.name.clone())
    };
    match class {
        AllocationClass::Class(id) => name_of(id),
        AllocationClass::NotSplit(_) => "(not split)".to_string(),
        AllocationClass::Unclassified => "Unclassified".to_string(),
    }
}

fn line(
    classes: &[AssetClass],
    item: &ClassAmount,
    depth: u8,
    parent_label: Option<&str>,
) -> AllocationLine {
    AllocationLine {
        label: class_name(classes, item.class),
        depth,
        parent_label: parent_label.map(str::to_string),
        amount: Amount::new(item.amount),
        share: item.share.map(|s| s.normalize().to_string()),
        share_text: item.share.map(share_text),
    }
}

fn flatten(allocation: &Allocation) -> Vec<AllocationLine> {
    let classes = &allocation.classes;
    let mut lines = Vec::new();
    for row in &allocation.rows {
        let top = line(classes, &row.top, 0, None);
        let parent = top.label.clone();
        lines.push(top);
        for child in &row.children {
            lines.push(line(classes, child, 1, Some(&parent)));
        }
    }
    lines
}

/// The allocation on `date` (`None` is today, otherwise `YYYY-MM-DD`, today or
/// earlier) in `display_currency` (CAD or USD).
pub fn allocation_screen(
    db: &Db,
    date: Option<&str>,
    display_currency: &str,
    today: NaiveDate,
) -> ScreenResult<AllocationScreen> {
    let currency = dashboard_currency_code("display_currency", display_currency)?;
    let chosen = match date.map(str::trim).filter(|d| !d.is_empty()) {
        None => today,
        Some(text) => {
            let parsed = NaiveDate::parse_from_str(text, "%Y-%m-%d")
                .map_err(|_| ScreenError::field("date", "Use a date like 2026-12-31."))?;
            if parsed > today {
                return Err(ScreenError::field("date", "Pick today or an earlier date."));
            }
            parsed
        }
    };
    let ledger = Ledger::load(db)?;
    let mut dates = vec![DateChoice {
        value: String::new(),
        label: "Today".to_string(),
    }];
    dates.extend(
        ledger
            .checkin_dates()
            .iter()
            .rev()
            .filter(|d| **d <= today)
            .map(|d| DateChoice {
                value: d.to_string(),
                label: d.to_string(),
            }),
    );
    let allocation = match ledger.allocation(chosen, currency) {
        Ok(a) => a,
        Err(Error::MissingFxRates { pairs, .. }) => {
            // The dates stay on offer so another one can be picked.
            return Ok(AllocationScreen {
                date: chosen.to_string(),
                is_today: chosen == today,
                currency: currency.to_string(),
                dates,
                net_worth: None,
                missing_rate: Some(missing_rate_note(&pairs, chosen)),
                rows: Vec::new(),
                has_unclassified: false,
            });
        }
        Err(other) => return Err(other.into()),
    };
    let rows = flatten(&allocation);
    let has_unclassified = allocation
        .rows
        .iter()
        .any(|r| r.top.class == AllocationClass::Unclassified);
    Ok(AllocationScreen {
        date: chosen.to_string(),
        is_today: chosen == today,
        currency: currency.to_string(),
        dates,
        net_worth: Some(Amount::new(allocation.net_worth)),
        missing_rate: None,
        rows,
        has_unclassified,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use rust_decimal::dec;

    #[test]
    fn shares_round_to_one_decimal_half_away_from_zero() {
        assert_eq!(share_text(dec!(0.625)), "62.5%");
        assert_eq!(share_text(Decimal::ONE / Decimal::from(3)), "33.3%");
        assert_eq!(share_text(dec!(0.12345)), "12.3%");
        assert_eq!(share_text(dec!(0.00049)), "0.0%");
        assert_eq!(share_text(dec!(0.0005)), "0.1%");
    }
}

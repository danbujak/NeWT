//! The dashboard's four chart cards beyond the trends (spec 024): yearly
//! growth, assets and appreciation, the allocation pie and the allocation
//! over time.
//!
//! Every number is a [`Ledger`] result (`history`, `net_worth`, `allocation`);
//! this module only picks dates, rounds for text and words the summaries.

use chrono::NaiveDate;
use rust_decimal::Decimal;
use serde::Serialize;

use super::allocation::{class_name, share_text};
use super::*;
use crate::calc::{AllocationClass, Ledger, Valuation};
use crate::error::Error;
use crate::money::Currency;

/// The four extra cards; each is `None` when hidden or without data.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct ExtraCharts {
    pub yoy: Option<YoyChart>,
    pub appreciation: Option<AppreciationChart>,
    pub allocation_pie: Option<ClassPie>,
    pub allocation_time: Option<ClassHistory>,
}

/// One bar per snapshot with a yearly percentage.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct YoyChart {
    pub bars: Vec<YoyBar>,
    pub summary: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct YoyBar {
    pub date: String,
    /// The percentage as a decimal string, one decimal: `12.3`.
    pub percent: String,
    /// `+12.3%`.
    pub text: String,
    /// The change in amount over the year, signed.
    pub change: Amount,
    /// Zero or more: drawn green.
    pub positive: bool,
}

/// Book value and appreciation at each point of the big chart.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct AppreciationChart {
    pub points: Vec<AppreciationPoint>,
    pub summary: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct AppreciationPoint {
    pub date: String,
    pub book_value: Amount,
    /// Signed: below zero when an asset is worth less than it cost.
    pub appreciation: Amount,
    pub total: Amount,
}

/// Today's allocation by top-level class.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct ClassPie {
    pub currency: String,
    /// The slices added up (the pie's middle).
    pub total: Amount,
    pub slices: Vec<ClassSlice>,
    /// Classes left out because they are below zero.
    pub excluded: Option<String>,
    /// A rate is missing today: the note instead of the pie.
    pub missing_rate: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct ClassSlice {
    pub label: String,
    pub amount: Amount,
    /// The exact fraction of the pie, as a decimal string.
    pub share: String,
    /// `62.5%`.
    pub share_text: String,
    /// Position among the top-level classes; `None` is Unclassified (grey).
    pub color_index: Option<u32>,
}

/// One stacked column per snapshot, one segment per top-level class.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct ClassHistory {
    pub classes: Vec<HistoryClass>,
    pub columns: Vec<HistoryColumn>,
    /// Snapshots left out for a missing rate.
    pub left_out: u32,
    pub summary: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct HistoryClass {
    pub label: String,
    pub color_index: Option<u32>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct HistoryColumn {
    pub date: String,
    /// Exact fractions of net worth, in the order of `classes`; zero where a
    /// class has no value on the date.
    pub shares: Vec<String>,
    /// `62.5%`, in the same order.
    pub share_texts: Vec<String>,
    pub amounts: Vec<Amount>,
    /// Some of it was placed by the past asset mix (spec 040).
    pub estimated: bool,
}

pub(super) fn percent_text(fraction: Decimal) -> (String, String) {
    let percent = (fraction * Decimal::ONE_HUNDRED)
        .round_dp_with_strategy(1, rust_decimal::RoundingStrategy::MidpointAwayFromZero);
    let percent = if percent.is_zero() {
        Decimal::ZERO
    } else {
        percent
    };
    (format!("{percent:.1}"), format!("{percent:+.1}%"))
}

fn with_currency(amount: &Amount) -> String {
    format!("{} {}", amount.text, amount.currency)
}

/// Yearly growth bars for the snapshots in `[start, today]`. A snapshot that
/// needs a missing rate is left out and counted in a note.
pub(super) fn yoy_chart(
    ledger: &Ledger,
    currency: Currency,
    start: Option<NaiveDate>,
    today: NaiveDate,
    notes: &mut Vec<String>,
) -> ScreenResult<Option<YoyChart>> {
    let mut bars: Vec<YoyBar> = Vec::new();
    let mut left_out = 0u32;
    for &d in ledger
        .checkin_dates()
        .iter()
        .filter(|d| **d <= today && start.is_none_or(|s| **d >= s))
    {
        match ledger.yearly_change(d, currency) {
            Ok(Some((change, Some(p)))) => {
                let (percent, text) = percent_text(p);
                bars.push(YoyBar {
                    date: d.to_string(),
                    positive: !text.starts_with('-'),
                    percent,
                    text,
                    change: signed_amount(change),
                });
            }
            Ok(_) => {}
            Err(Error::MissingFxRates { .. }) => left_out += 1,
            Err(other) => return Err(other.into()),
        }
    }
    if left_out > 0 {
        notes.push(format!(
            "{left_out} {} left out of Year-over-year growth: no exchange rate.",
            if left_out == 1 {
                "snapshot"
            } else {
                "snapshots"
            }
        ));
    }
    let Some(last) = bars.last() else {
        return Ok(None);
    };
    let figure = last.text.trim_start_matches('+');
    let summary = if Some(last.date.as_str())
        == ledger
            .checkin_dates()
            .iter()
            .rev()
            .find(|d| **d <= today)
            .map(|d| d.to_string())
            .as_deref()
    {
        format!("{figure} over the year before the last snapshot")
    } else {
        format!(
            "{figure} over the year before the snapshot on {}",
            last.date
        )
    };
    Ok(Some(YoyChart { bars, summary }))
}

/// Book value plus appreciation at each of the big chart's points.
pub(super) fn appreciation_chart(
    points: &[(NaiveDate, Valuation)],
    today: NaiveDate,
) -> Option<AppreciationChart> {
    if points.iter().all(|(_, v)| v.book_lines.is_empty()) {
        return None;
    }
    let rows: Vec<AppreciationPoint> = points
        .iter()
        .map(|(date, v)| {
            let book = v.book_value();
            let appreciation = v.appreciation();
            AppreciationPoint {
                date: date.to_string(),
                book_value: Amount::new(book),
                appreciation: signed_amount(appreciation),
                total: Amount::new(book + appreciation),
            }
        })
        .collect();
    let last = rows.last()?;
    let summary = format!(
        "Worth {} {}.",
        with_currency(&last.total),
        if last.date == today.to_string() {
            "now".to_string()
        } else {
            format!("on {}", last.date)
        },
    );
    Some(AppreciationChart {
        points: rows,
        summary,
    })
}

/// The top-level classes' ids in sort order, for colours.
fn top_positions(classes: &[crate::model::AssetClass]) -> Vec<crate::ids::AssetClassId> {
    classes
        .iter()
        .filter(|c| c.parent_id.is_none())
        .map(|c| c.id)
        .collect()
}

fn color_index(positions: &[crate::ids::AssetClassId], class: AllocationClass) -> Option<u32> {
    match class {
        AllocationClass::Class(id) | AllocationClass::NotSplit(id) => positions
            .iter()
            .position(|p| *p == id)
            .and_then(|i| u32::try_from(i).ok()),
        AllocationClass::Unclassified => None,
    }
}

/// Today's allocation as a pie. `None` when there is nothing to show.
pub(super) fn class_pie(
    ledger: &Ledger,
    currency: Currency,
    today: NaiveDate,
) -> ScreenResult<Option<ClassPie>> {
    let allocation = match ledger.allocation(today, currency) {
        Ok(a) => a,
        Err(Error::MissingFxRates { pairs, .. }) => {
            return Ok(Some(ClassPie {
                currency: currency.to_string(),
                total: Amount::new(Money::zero(currency)),
                slices: Vec::new(),
                excluded: None,
                missing_rate: Some(missing_rate_note(&pairs, today)),
            }));
        }
        Err(other) => return Err(other.into()),
    };
    let positions = top_positions(&allocation.classes);
    let zero = Decimal::ZERO;
    let positive: Vec<_> = allocation
        .rows
        .iter()
        .filter(|r| r.top.amount.amount > zero)
        .collect();
    let negative: Vec<String> = allocation
        .rows
        .iter()
        .filter(|r| r.top.amount.amount < zero)
        .map(|r| {
            format!(
                "{} ({} {})",
                class_name(&allocation.classes, r.top.class),
                Amount::new(r.top.amount).text,
                currency
            )
        })
        .collect();
    let total: Decimal = positive.iter().map(|r| r.top.amount.amount).sum();
    if positive.is_empty() {
        return Ok(None);
    }
    let slices = positive
        .iter()
        .map(|r| {
            let fraction = r.top.amount.amount.checked_div(total).unwrap_or(zero);
            ClassSlice {
                label: class_name(&allocation.classes, r.top.class),
                amount: Amount::new(r.top.amount),
                share: fraction.normalize().to_string(),
                share_text: share_text(fraction),
                color_index: color_index(&positions, r.top.class),
            }
        })
        .collect();
    let excluded = (!negative.is_empty())
        .then(|| format!("Not shown (debts exceed assets): {}.", negative.join(", ")));
    Ok(Some(ClassPie {
        currency: currency.to_string(),
        total: Amount::new(Money::new(total, currency)),
        slices,
        excluded,
        missing_rate: None,
    }))
}

/// The allocation at each snapshot in `[start, today]`, as stacked columns,
/// with past dates filled from the past mix (spec 040).
/// The note for dates left out (if any) goes to `notes`.
pub(super) fn class_history(
    ledger: &Ledger,
    currency: Currency,
    start: Option<NaiveDate>,
    today: NaiveDate,
    notes: &mut Vec<String>,
) -> ScreenResult<Option<ClassHistory>> {
    let mut allocations = Vec::new();
    let mut left_out = 0u32;
    let mut missing: Vec<String> = Vec::new();
    for &d in ledger
        .checkin_dates()
        .iter()
        .filter(|d| **d <= today && start.is_none_or(|s| **d >= s))
    {
        match ledger.allocation_with_past_mix(d, currency, today) {
            Ok(a) => {
                if a.net_worth.amount > Decimal::ZERO && !a.rows.is_empty() {
                    allocations.push(a);
                }
            }
            Err(Error::MissingFxRates { pairs, .. }) => {
                left_out += 1;
                let text = pairs
                    .iter()
                    .map(|(f, t)| format!("no {f} to {t} rate on or before {d}"))
                    .collect::<Vec<_>>()
                    .join(" or ");
                missing.push(text);
            }
            Err(other) => return Err(other.into()),
        }
    }
    if left_out > 0 {
        notes.push(format!(
            "{left_out} {} left out of Allocation over time: {}.",
            if left_out == 1 {
                "snapshot"
            } else {
                "snapshots"
            },
            missing.join("; ")
        ));
    }
    if allocations.is_empty() {
        return Ok(None);
    }
    let positions = top_positions(&allocations[0].classes);
    // Classes with value on any date, in class order, Unclassified last.
    let mut classes: Vec<(AllocationClass, String)> = Vec::new();
    for a in &allocations {
        for r in &a.rows {
            if !classes.iter().any(|(c, _)| *c == r.top.class) {
                classes.push((r.top.class, class_name(&a.classes, r.top.class)));
            }
        }
    }
    classes.sort_by_key(|(c, _)| color_index(&positions, *c).unwrap_or(u32::MAX));
    let columns: Vec<HistoryColumn> = allocations
        .iter()
        .map(|a| {
            let mut shares = Vec::new();
            let mut share_texts = Vec::new();
            let mut amounts = Vec::new();
            for (class, _) in &classes {
                match a.rows.iter().find(|r| r.top.class == *class) {
                    Some(r) => {
                        let fraction = r.top.share.unwrap_or(Decimal::ZERO);
                        shares.push(fraction.normalize().to_string());
                        share_texts.push(share_text(fraction));
                        amounts.push(Amount::new(r.top.amount));
                    }
                    None => {
                        shares.push("0".to_string());
                        share_texts.push(share_text(Decimal::ZERO));
                        amounts.push(Amount::new(Money::zero(currency)));
                    }
                }
            }
            HistoryColumn {
                date: a.date.to_string(),
                shares,
                share_texts,
                amounts,
                estimated: a.rows.iter().any(|r| r.top.estimated),
            }
        })
        .collect();
    let last = &allocations[allocations.len() - 1];
    let mut parts: Vec<(Decimal, String)> = last
        .rows
        .iter()
        .filter(|r| !r.top.amount.amount.is_zero())
        .map(|r| {
            let share = r.top.share.unwrap_or(Decimal::ZERO);
            let mark = if r.top.estimated { "≈ " } else { "" };
            (
                share,
                format!(
                    "{} {mark}{}",
                    class_name(&last.classes, r.top.class),
                    share_text(share)
                ),
            )
        })
        .collect();
    parts.sort_by_key(|p| std::cmp::Reverse(p.0));
    // One short line: the largest class at the last snapshot.
    let largest = parts.into_iter().next().map(|(_, t)| t).unwrap_or_default();
    let summary = format!("Largest at the last snapshot, {}: {largest}", last.date);
    Ok(Some(ClassHistory {
        classes: classes
            .iter()
            .map(|(c, label)| HistoryClass {
                label: label.clone(),
                color_index: color_index(&positions, *c),
            })
            .collect(),
        columns,
        left_out,
        summary,
    }))
}

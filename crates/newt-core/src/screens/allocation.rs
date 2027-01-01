//! The allocation tab (spec 022): net worth split by asset class on a date.
//!
//! The arithmetic is [`Ledger::allocation`]'s (spec 018). This module chooses
//! the dates on offer, flattens the rows for the screen and words the shares,
//! so the UI only maps fields.

use std::cmp::Reverse;
use std::collections::{BTreeMap, HashMap};

use chrono::NaiveDate;
use rust_decimal::{Decimal, RoundingStrategy};
use serde::Serialize;

use super::*;
use crate::calc::{
    Allocation, AllocationClass, AllocationSource, ClassAmount, Ledger, TargetComparison,
    compare_with_targets,
};
use crate::db::Db;
use crate::error::Error;
use crate::ids::{AccountId, AssetClassId, SecurityId};
use crate::model::{AssetClass, TargetSet};
use crate::store::Queries;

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
    /// The set in force on the date (spec 023); `None` before the first set.
    pub targets: Option<TargetsInForce>,
    /// Every live set, newest first, whatever date is shown.
    pub target_sets: Vec<TargetSetRow>,
    /// True when a set is in force and a top-level class with value (or
    /// Unclassified) has no target, so the amounts to move don't add up to zero.
    pub has_untargeted_value: bool,
}

/// The target set a date is compared with.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct TargetsInForce {
    pub effective_on: String,
    pub notes: Option<String>,
}

/// One saved set in the target history.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct TargetSetRow {
    pub id: String,
    pub effective_on: String,
    pub notes: Option<String>,
    /// "Equities 75%, Real estate 15%, Cash 10%".
    pub summary: String,
    pub in_force_today: bool,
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
    /// "75.0%": the class's target, a share of the parent at the second
    /// level; `None` without a target or without a set in force.
    pub target_share_text: Option<String>,
    /// The target in money: the target share of net worth, or at the second
    /// level of what the parent holds (of its target amount when it holds
    /// nothing). `None` without a target, or when that base can't be used
    /// (net worth, or a parent without a target, zero or negative).
    pub target_amount: Option<Amount>,
    /// How close the amount is to the target, for the bar; `None` without a
    /// target amount.
    pub gauge: Option<TargetGauge>,
    /// Target amount minus amount: positive means buy, negative sell. `None`
    /// without a target amount.
    pub to_move: Option<Amount>,
    /// The accounts and holdings that make up `amount`, by account name and
    /// then largest first. A top-level class counts those of the classes below it.
    pub parts: Vec<ClassPart>,
    /// The amount includes money placed by the past asset mix (spec 040).
    pub estimated: bool,
}

/// One account's, or one of its holdings', part of a class.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct ClassPart {
    pub account_id: String,
    pub account: String,
    /// The holding's ticker, or its name without one; `None` for a balance
    /// that isn't listed as a holding.
    pub holding: Option<String>,
    pub amount: Amount,
    pub estimated: bool,
}

/// Where a class stands against its target.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum TargetStatus {
    /// Below 75% of the target amount.
    Far,
    /// From 75% up to 95% of it.
    Near,
    /// From 95% up to 102% of it.
    On,
    Over,
}

/// The bar for a class with a target.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct TargetGauge {
    /// The amount over the target amount, from 0 to 1.5, as a decimal
    /// string: 1 is a full bar, more runs past the end.
    pub fill: String,
    /// On target is from 5% under the target amount to 2% over it.
    pub status: TargetStatus,
    /// "93% of target".
    pub text: String,
    /// How far from the target, shown beside the bar: "7% under",
    /// "12% over" or "On target" (rounded to a whole percent).
    pub off: String,
}

pub(super) fn gauge(actual: Decimal, target: Decimal) -> TargetGauge {
    let longest = Decimal::new(15, 1);
    let status = if actual > target * Decimal::new(102, 2) {
        TargetStatus::Over
    } else if actual < target * Decimal::new(75, 2) {
        TargetStatus::Far
    } else if actual < target * Decimal::new(95, 2) {
        TargetStatus::Near
    } else {
        TargetStatus::On
    };
    // A zero target has no ratio: full when nothing is held, else past the end.
    let ratio = actual.checked_div(target);
    let fill = match ratio {
        Some(r) => r.clamp(Decimal::ZERO, longest),
        None if actual > Decimal::ZERO => longest,
        None if actual < Decimal::ZERO => Decimal::ZERO,
        None => Decimal::ONE,
    };
    // Rounded once, so the words beside the bar and its label always agree.
    let percent = ratio.map(|r| {
        (r * Decimal::ONE_HUNDRED)
            .round_dp_with_strategy(0, RoundingStrategy::MidpointAwayFromZero)
            .normalize()
    });
    let text = match percent {
        Some(p) => format!("{p}% of target"),
        None => "Target is zero".to_string(),
    };
    let off = match percent.map(|p| p - Decimal::ONE_HUNDRED) {
        Some(d) if d.is_zero() => "On target".to_string(),
        Some(d) if d.is_sign_negative() => format!("{}% under", d.abs()),
        Some(d) => format!("{d}% over"),
        None if actual.is_zero() => "On target".to_string(),
        None => "Target is zero".to_string(),
    };
    TargetGauge {
        off,
        fill: fill.normalize().to_string(),
        status,
        text,
    }
}

/// A fraction as a percentage with one decimal: `0.625` is `62.5%`.
pub(super) fn share_text(fraction: Decimal) -> String {
    let percent = (fraction * Decimal::ONE_HUNDRED)
        .round_dp_with_strategy(1, RoundingStrategy::MidpointAwayFromZero);
    let percent = if percent.is_zero() {
        Decimal::ZERO
    } else {
        percent
    };
    format!("{percent:.1}%")
}

pub(super) fn class_name(classes: &[AssetClass], class: AllocationClass) -> String {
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
        target_share_text: None,
        target_amount: None,
        gauge: None,
        to_move: None,
        parts: Vec::new(),
        estimated: item.estimated,
    }
}

/// Which sources a line counts.
#[derive(Clone, Copy)]
enum Counted {
    /// A class and the classes below it.
    Class(AssetClassId),
    /// Only what is placed on the class itself, for its "(not split)".
    Only(AssetClassId),
    Unclassified,
}

/// The parts of one line.
fn parts(
    allocation: &Allocation,
    counted: Counted,
    accounts: &HashMap<AccountId, String>,
    securities: &HashMap<SecurityId, String>,
) -> Vec<ClassPart> {
    let classes = &allocation.classes;
    let belongs = |source: &AllocationSource| match (counted, source.class) {
        (Counted::Class(id), AllocationClass::Class(of)) => {
            of == id
                || classes
                    .iter()
                    .any(|c| c.id == of && c.parent_id == Some(id))
        }
        (Counted::Only(id), AllocationClass::Class(of)) => of == id,
        (Counted::Unclassified, AllocationClass::Unclassified) => true,
        _ => false,
    };
    // A top-level class can have one holding's value on two classes below it.
    let mut totals: BTreeMap<(AccountId, Option<SecurityId>), (Money, bool)> = BTreeMap::new();
    for source in allocation.sources.iter().filter(|s| belongs(s)) {
        let total = totals
            .entry((source.account_id, source.security_id))
            .or_insert((Money::new(Decimal::ZERO, allocation.currency), false));
        total.0.amount += source.amount.amount;
        total.1 |= source.estimated;
    }
    let mut found: Vec<(Decimal, ClassPart)> = totals
        .into_iter()
        // Balances on two classes below can cancel out.
        .filter(|(_, (total, _))| !total.amount.is_zero())
        .map(|((account_id, security_id), (total, estimated))| {
            let part = ClassPart {
                account_id: account_id.to_string(),
                account: accounts.get(&account_id).cloned().unwrap_or_default(),
                holding: security_id.and_then(|id| securities.get(&id).cloned()),
                amount: Amount::new(total),
                estimated,
            };
            (total.amount, part)
        })
        .collect();
    // One account's parts stay together, even if two accounts share a name.
    found.sort_by_cached_key(|(value, part)| {
        (
            part.account.to_lowercase(),
            part.account_id.clone(),
            Reverse(*value),
            part.holding.clone(),
        )
    });
    found.into_iter().map(|(_, part)| part).collect()
}

/// A line with the class it stands for (`None` for "(not split)" and Unclassified).
type Keyed = (Option<AssetClassId>, AllocationLine);

fn key(item: &ClassAmount) -> Option<AssetClassId> {
    match item.class {
        AllocationClass::Class(id) => Some(id),
        _ => None,
    }
}

/// The lines in order, with a zero line added for each class that has a
/// target but no value, in its sort position.
fn flatten(allocation: &Allocation, comparison: &TargetComparison) -> Vec<Keyed> {
    let classes = &allocation.classes;
    let position = |id: AssetClassId| classes.iter().position(|c| c.id == id);
    let has_target = |id: AssetClassId| comparison.lines.iter().any(|t| t.class == id);
    let zero_line = |id: AssetClassId, depth: u8, parent: Option<&str>| -> Keyed {
        let name = class_name(classes, AllocationClass::Class(id));
        let share = comparison
            .lines
            .iter()
            .find(|t| t.class == id)
            .and_then(|t| t.actual_share);
        (
            Some(id),
            AllocationLine {
                label: name,
                depth,
                parent_label: parent.map(str::to_string),
                amount: Amount::new(Money::new(Decimal::ZERO, allocation.currency)),
                share: share.map(|s| s.normalize().to_string()),
                share_text: share.map(share_text),
                target_share_text: None,
                target_amount: None,
                gauge: None,
                to_move: None,
                parts: Vec::new(),
                estimated: false,
            },
        )
    };
    let mut lines: Vec<Keyed> = Vec::new();
    let emit_top = |lines: &mut Vec<Keyed>, top_id: AssetClassId| {
        let row = allocation
            .rows
            .iter()
            .find(|r| r.top.class == AllocationClass::Class(top_id));
        let (top_line, children) = match row {
            Some(row) => (
                (Some(top_id), line(classes, &row.top, 0, None)),
                row.children.iter().collect::<Vec<_>>(),
            ),
            None => (zero_line(top_id, 0, None), Vec::new()),
        };
        let parent = top_line.1.label.clone();
        lines.push(top_line);
        let mut kids: Vec<Keyed> = children
            .iter()
            .map(|c| (key(c), line(classes, c, 1, Some(&parent))))
            .collect();
        for child in classes.iter().filter(|c| c.parent_id == Some(top_id)) {
            if !has_target(child.id) || kids.iter().any(|(k, _)| *k == Some(child.id)) {
                continue;
            }
            let at = kids
                .iter()
                .position(|(k, _)| k.is_none_or(|k| position(k) > position(child.id)))
                .unwrap_or(kids.len());
            kids.insert(at, zero_line(child.id, 1, Some(&parent)));
        }
        // "(not split)" with no class beside it only repeats the parent.
        if kids.iter().any(|(k, _)| k.is_some()) {
            lines.extend(kids);
        }
    };
    for top in classes.iter().filter(|c| c.parent_id.is_none()) {
        let in_rows = allocation
            .rows
            .iter()
            .any(|r| r.top.class == AllocationClass::Class(top.id));
        if in_rows || has_target(top.id) {
            emit_top(&mut lines, top.id);
        }
    }
    for row in &allocation.rows {
        if !matches!(row.top.class, AllocationClass::Class(_)) {
            let top = line(classes, &row.top, 0, None);
            let parent = top.label.clone();
            lines.push((None, top));
            for child in &row.children {
                lines.push((None, line(classes, child, 1, Some(&parent))));
            }
        }
    }
    lines
}

/// The set's top-level shares in class order: "Equities 75%, Cash 10%".
fn summary(set: &TargetSet, classes: &[AssetClass]) -> String {
    classes
        .iter()
        .filter(|c| c.parent_id.is_none())
        .filter_map(|c| {
            set.lines
                .iter()
                .find(|l| l.asset_class_id == c.id)
                .map(|l| {
                    format!(
                        "{} {}%",
                        c.name,
                        super::targets::percent_of_fraction(l.share.value())
                    )
                })
        })
        .collect::<Vec<_>>()
        .join(", ")
}

fn target_set_rows(db: &Db, today: NaiveDate) -> ScreenResult<Vec<TargetSetRow>> {
    let classes = db.asset_classes()?;
    let in_force = db.target_set_in_force(today)?.map(|s| s.id);
    Ok(db
        .target_sets()?
        .iter()
        .rev()
        .map(|s| TargetSetRow {
            id: s.id.to_string(),
            effective_on: s.effective_on.to_string(),
            notes: s.notes.clone(),
            summary: summary(s, &classes),
            in_force_today: Some(s.id) == in_force,
        })
        .collect())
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
    let target_sets = target_set_rows(db, today)?;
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
    let allocation = match ledger.allocation_with_past_mix(chosen, currency, today) {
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
                targets: None,
                target_sets,
                has_untargeted_value: false,
            });
        }
        Err(other) => return Err(other.into()),
    };
    let set = db.target_set_in_force(chosen)?;
    let comparison = compare_with_targets(&allocation, set.as_ref());
    let mut keyed = flatten(&allocation, &comparison);
    for (id, line) in &mut keyed {
        let Some(row) = id.and_then(|id| comparison.lines.iter().find(|t| t.class == id)) else {
            continue;
        };
        line.target_share_text = Some(share_text(row.target_share.value()));
        line.target_amount = row.target_amount.map(Amount::new);
        line.to_move = row.to_move.map(Amount::new);
        line.gauge = row
            .target_amount
            .map(|t| gauge(row.actual_amount.amount, t.amount));
    }
    // Moves only exist against a positive net worth, so the note only matters then.
    let has_untargeted_value = set.is_some()
        && allocation.net_worth.amount > Decimal::ZERO
        && allocation.rows.iter().any(|r| {
            !r.top.amount.amount.is_zero()
                && match r.top.class {
                    AllocationClass::Class(id) => !comparison.lines.iter().any(|t| t.class == id),
                    _ => true,
                }
        });
    let accounts: HashMap<AccountId, String> =
        db.accounts()?.into_iter().map(|a| (a.id, a.name)).collect();
    let securities: HashMap<SecurityId, String> = db
        .securities()?
        .into_iter()
        .map(|s| (s.id, s.symbol.unwrap_or(s.name)))
        .collect();
    let mut top = None;
    let rows = keyed
        .into_iter()
        .map(|(id, mut line)| {
            if line.depth == 0 {
                top = id;
            }
            let counted = match (id, top) {
                (Some(id), _) => Counted::Class(id),
                (None, Some(top)) => Counted::Only(top),
                (None, None) => Counted::Unclassified,
            };
            line.parts = parts(&allocation, counted, &accounts, &securities);
            line
        })
        .collect();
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
        targets: set.map(|s| TargetsInForce {
            effective_on: s.effective_on.to_string(),
            notes: s.notes,
        }),
        target_sets,
        has_untargeted_value,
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

    #[test]
    fn the_bar_is_coloured_by_closeness_and_capped() {
        let at = |actual| {
            let g = gauge(actual, dec!(1000));
            (g.fill, g.status)
        };
        assert_eq!(at(dec!(500)), ("0.5".to_string(), TargetStatus::Far));
        assert_eq!(at(dec!(749.99)).1, TargetStatus::Far);
        assert_eq!(at(dec!(750)).1, TargetStatus::Near);
        assert_eq!(at(dec!(949.99)).1, TargetStatus::Near);
        assert_eq!(at(dec!(950)), ("0.95".to_string(), TargetStatus::On));
        assert_eq!(at(dec!(1020)), ("1.02".to_string(), TargetStatus::On));
        assert_eq!(at(dec!(1020.01)).1, TargetStatus::Over);
        assert_eq!(at(dec!(4000)), ("1.5".to_string(), TargetStatus::Over));
        assert_eq!(at(dec!(-10)), ("0".to_string(), TargetStatus::Far));
        assert_eq!(gauge(dec!(0), dec!(0)).status, TargetStatus::On);
        assert_eq!(gauge(dec!(5), dec!(0)).fill, "1.5");
        let off = |actual| gauge(actual, dec!(1000)).off;
        assert_eq!(off(dec!(930)), "7% under");
        assert_eq!(off(dec!(1120)), "12% over");
        assert_eq!(off(dec!(1004)), "On target");
        assert_eq!(off(dec!(995)), "On target");
        assert_eq!(off(dec!(994)), "1% under");
        assert_eq!(off(dec!(4000)), "300% over");
        assert_eq!(gauge(dec!(0), dec!(0)).off, "On target");
        assert_eq!(gauge(dec!(5), dec!(0)).off, "Target is zero");
    }
}

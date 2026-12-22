//! Setting allocation targets (spec 023): the editor's reads and writes.
//!
//! Shares are typed as percents ("62.5") and stored as exact fractions
//! (`0.625`). The sums the editor shows while typing and the sums `save_targets`
//! enforces come from the same function ([`group_totals`]), so they cannot
//! differ. The storage rules themselves stay in [`Writer::save_target_set`].

use std::collections::{HashMap, HashSet};

use chrono::NaiveDate;
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};

use super::*;
use crate::db::Db;
use crate::ids::{AssetClassId, TargetSetId};
use crate::model::{AssetClass, Share, TargetLine, TargetSet};
use crate::store::Queries;

/// The editor's content for one effective date.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct TargetEditor {
    /// `YYYY-MM-DD`.
    pub effective_on: String,
    /// The live set with exactly that date, when there is one: Save edits it.
    pub editing_id: Option<String>,
    pub notes: Option<String>,
    /// Every live class in sort order, each second-level class after its parent.
    pub classes: Vec<TargetClassRow>,
    pub check: TargetsCheck,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct TargetClassRow {
    pub class_id: String,
    pub name: String,
    /// 0 for a top-level class, 1 for a second-level class.
    pub depth: u8,
    /// The target as a percent without trailing zeros ("62.5"); `None` for no target.
    pub percent: Option<String>,
}

/// The editor's fields, as typed.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct TargetsInput {
    pub effective_on: String,
    pub notes: Option<String>,
    pub shares: Vec<TargetShareInput>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct TargetShareInput {
    pub class_id: String,
    /// A percent such as "60" or "62.5"; blank means no target.
    pub percent: String,
}

/// What the editor shows beside the inputs while the owner types.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct TargetsCheck {
    /// The top level first, then each class that has children with shares.
    pub groups: Vec<GroupTotal>,
    /// Text that is not a usable percent, against its class.
    pub row_errors: Vec<RowError>,
    /// True when Save would be accepted (the date aside).
    pub ok: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct GroupTotal {
    /// "Top level" or "Within Equities".
    pub label: String,
    /// "100.0%".
    pub total_text: String,
    pub ok: bool,
    /// Why the group is not ok, worded in percents.
    pub problem: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct RowError {
    pub class_id: String,
    pub message: String,
}

/// Parses "62.5" into the exact fraction `0.625`: a number from 0 to 100 with
/// at most two decimals.
pub fn parse_target_percent(text: &str) -> Result<Decimal, String> {
    let text = text.trim();
    let bad = || "Use a number from 0 to 100 with at most two decimals, like 62.5.".to_string();
    let (whole, fraction) = text.split_once('.').unwrap_or((text, ""));
    let digits = |s: &str| s.chars().all(|c| c.is_ascii_digit());
    if text.is_empty()
        || !digits(whole)
        || !digits(fraction)
        || (whole.is_empty() && fraction.is_empty())
    {
        return Err(bad());
    }
    if fraction.len() > 2 {
        return Err(bad());
    }
    let percent: Decimal = text.parse().map_err(|_| bad())?;
    if percent > Decimal::ONE_HUNDRED {
        return Err(bad());
    }
    Ok(percent / Decimal::ONE_HUNDRED)
}

/// A stored fraction as a percent without trailing zeros: `0.625` is "62.5".
pub fn percent_of_fraction(fraction: Decimal) -> String {
    (fraction * Decimal::ONE_HUNDRED).normalize().to_string()
}

/// A total as a percent with at least one decimal: "100.0%", "99.95%".
fn total_text(fraction: Decimal) -> String {
    let percent = (fraction * Decimal::ONE_HUNDRED).normalize();
    let places = usize::try_from(percent.scale()).unwrap_or(1).max(1);
    format!("{percent:.places$}%")
}

struct Parsed {
    shares: HashMap<AssetClassId, Decimal>,
    row_errors: Vec<RowError>,
}

fn parse_shares(classes: &[AssetClass], input: &[TargetShareInput]) -> Parsed {
    let mut shares = HashMap::new();
    let mut row_errors = Vec::new();
    let mut seen = HashSet::new();
    for item in input {
        let error = |message: &str| RowError {
            class_id: item.class_id.clone(),
            message: message.to_string(),
        };
        let Ok(id) = item.class_id.trim().parse::<AssetClassId>() else {
            row_errors.push(error("This asset class doesn't exist."));
            continue;
        };
        if !classes.iter().any(|c| c.id == id) {
            row_errors.push(error("This asset class doesn't exist."));
            continue;
        }
        if !seen.insert(id) {
            row_errors.push(error("This asset class is listed twice."));
            continue;
        }
        if item.percent.trim().is_empty() {
            continue;
        }
        match parse_target_percent(&item.percent) {
            Ok(fraction) => {
                shares.insert(id, fraction);
            }
            Err(message) => row_errors.push(RowError {
                class_id: item.class_id.clone(),
                message,
            }),
        }
    }
    Parsed { shares, row_errors }
}

/// The group sums and whether each one is right (rule 6 of spec 017, worded
/// in percents). Shared by `check_targets` and `save_targets`.
fn group_totals(
    classes: &[AssetClass],
    shares: &HashMap<AssetClassId, Decimal>,
) -> Vec<GroupTotal> {
    let top_sum: Decimal = classes
        .iter()
        .filter(|c| c.parent_id.is_none())
        .filter_map(|c| shares.get(&c.id))
        .sum();
    let top_ok = top_sum == Decimal::ONE;
    let mut groups = vec![GroupTotal {
        label: "Top level".to_string(),
        total_text: total_text(top_sum),
        ok: top_ok,
        problem: (!top_ok).then(|| {
            format!(
                "The top-level targets add up to {}, not 100%.",
                total_text(top_sum)
            )
        }),
    }];
    for parent in classes.iter().filter(|c| c.parent_id.is_none()) {
        let children: Vec<Decimal> = classes
            .iter()
            .filter(|c| c.parent_id == Some(parent.id))
            .filter_map(|c| shares.get(&c.id).copied())
            .collect();
        if children.is_empty() {
            continue;
        }
        let sum: Decimal = children.iter().sum();
        let has_own = shares.contains_key(&parent.id);
        let problem = if !has_own {
            Some(format!(
                "{} needs a target of its own to have targets below it.",
                parent.name
            ))
        } else if sum != Decimal::ONE {
            Some(format!(
                "The targets within {} add up to {}, not 100%.",
                parent.name,
                total_text(sum)
            ))
        } else {
            None
        };
        groups.push(GroupTotal {
            label: format!("Within {}", parent.name),
            total_text: total_text(sum),
            ok: problem.is_none(),
            problem,
        });
    }
    groups
}

fn check(classes: &[AssetClass], input: &[TargetShareInput]) -> (TargetsCheck, Parsed) {
    let parsed = parse_shares(classes, input);
    let groups = group_totals(classes, &parsed.shares);
    let ok = parsed.row_errors.is_empty() && groups.iter().all(|g| g.ok);
    (
        TargetsCheck {
            groups,
            row_errors: parsed.row_errors.clone(),
            ok,
        },
        parsed,
    )
}

fn effective_date(text: &str, today: NaiveDate) -> ScreenResult<NaiveDate> {
    let date = NaiveDate::parse_from_str(text.trim(), "%Y-%m-%d")
        .map_err(|_| ScreenError::field("effective_on", "Use a date like 2026-12-31."))?;
    if date > today {
        return Err(ScreenError::field(
            "effective_on",
            "Pick today or an earlier date.",
        ));
    }
    Ok(date)
}

/// Classes as the editor lists them: each top-level class, then its children.
fn ordered(classes: &[AssetClass]) -> Vec<(&AssetClass, u8)> {
    let mut out = Vec::new();
    for top in classes.iter().filter(|c| c.parent_id.is_none()) {
        out.push((top, 0));
        for child in classes.iter().filter(|c| c.parent_id == Some(top.id)) {
            out.push((child, 1));
        }
    }
    out
}

/// The editor for `effective_on` (`None` is today): the set with exactly that
/// date when there is one, otherwise the set in force on it as a starting point.
pub fn target_editor(
    db: &Db,
    effective_on: Option<&str>,
    today: NaiveDate,
) -> ScreenResult<TargetEditor> {
    let date = match effective_on.map(str::trim).filter(|d| !d.is_empty()) {
        None => today,
        Some(text) => effective_date(text, today)?,
    };
    let classes = db.asset_classes()?;
    let exact = db
        .target_sets()?
        .into_iter()
        .find(|s| s.effective_on == date);
    let editing_id = exact.as_ref().map(|s| s.id.to_string());
    let notes = exact.as_ref().and_then(|s| s.notes.clone());
    let source = match exact {
        Some(set) => Some(set),
        None => db.target_set_in_force(date)?,
    };
    let percent_of = |id: AssetClassId| {
        source.as_ref().and_then(|s| {
            s.lines
                .iter()
                .find(|l| l.asset_class_id == id)
                .map(|l| percent_of_fraction(l.share.value()))
        })
    };
    let rows: Vec<TargetClassRow> = ordered(&classes)
        .into_iter()
        .map(|(c, depth)| TargetClassRow {
            class_id: c.id.to_string(),
            name: c.name.clone(),
            depth,
            percent: percent_of(c.id),
        })
        .collect();
    let inputs: Vec<TargetShareInput> = rows
        .iter()
        .map(|r| TargetShareInput {
            class_id: r.class_id.clone(),
            percent: r.percent.clone().unwrap_or_default(),
        })
        .collect();
    let (check, _) = check(&classes, &inputs);
    Ok(TargetEditor {
        effective_on: date.to_string(),
        editing_id,
        notes,
        classes: rows,
        check,
    })
}

/// The group totals for what is typed. A wrong sum is reported, not an error.
pub fn check_targets(db: &Db, input: &TargetsInput) -> ScreenResult<TargetsCheck> {
    let classes = db.asset_classes()?;
    Ok(check(&classes, &input.shares).0)
}

/// Saves the shares as a set effective on the date: a new set, or the live set
/// with that date edited in place. Returns the set's ID.
pub fn save_targets(db: &mut Db, input: &TargetsInput, today: NaiveDate) -> ScreenResult<String> {
    let date = effective_date(&input.effective_on, today)?;
    let classes = db.asset_classes()?;
    let (check, parsed) = check(&classes, &input.shares);
    if let Some(e) = check.row_errors.first() {
        return Err(ScreenError::field(
            format!("shares.{}", e.class_id),
            e.message.clone(),
        ));
    }
    if let Some(problem) = check.groups.iter().find_map(|g| g.problem.clone()) {
        return Err(ScreenError::field("shares", problem));
    }
    let mut lines = Vec::new();
    for (class, _) in ordered(&classes) {
        if let Some(fraction) = parsed.shares.get(&class.id) {
            lines.push(TargetLine::new(class.id, Share::new(*fraction)?));
        }
    }
    let id: TargetSetId = db
        .target_sets()?
        .into_iter()
        .find(|s| s.effective_on == date)
        .map_or_else(TargetSetId::new, |s| s.id);
    let notes = input
        .notes
        .as_deref()
        .map(str::trim)
        .filter(|n| !n.is_empty())
        .map(str::to_string);
    let set = TargetSet {
        id,
        effective_on: date,
        notes,
        lines,
    };
    let saved = db
        .write(|w| w.save_target_set(&set))
        .map_err(|e| match ScreenError::from(e) {
            ScreenError {
                field: Some(f),
                message,
            } if f == "lines" => ScreenError::field("shares", message),
            other => other,
        })?;
    Ok(saved.to_string())
}

/// Deletes a set; the dates it covered fall back to the set before it.
pub fn delete_targets(db: &mut Db, id: &str) -> ScreenResult<()> {
    let id: TargetSetId = id
        .trim()
        .parse()
        .map_err(|_| ScreenError::general("these targets no longer exist"))?;
    db.write(|w| w.delete_target_set(id)).map_err(|e| match e {
        crate::error::Error::NotFound { .. } => {
            ScreenError::general("these targets no longer exist")
        }
        other => other.into(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use rust_decimal::dec;

    #[test]
    fn percents_round_trip_exactly() {
        assert_eq!(parse_target_percent("62.5").unwrap(), dec!(0.625));
        assert_eq!(parse_target_percent(" 60 ").unwrap(), dec!(0.6));
        assert_eq!(parse_target_percent("0.05").unwrap(), dec!(0.0005));
        assert_eq!(parse_target_percent("100").unwrap(), Decimal::ONE);
        assert_eq!(parse_target_percent("0").unwrap(), Decimal::ZERO);
        assert_eq!(parse_target_percent(".5").unwrap(), dec!(0.005));
        assert_eq!(percent_of_fraction(dec!(0.625)), "62.5");
        assert_eq!(percent_of_fraction(dec!(0.60)), "60");
        assert_eq!(percent_of_fraction(Decimal::ONE), "100");
    }

    #[test]
    fn bad_percents_are_refused() {
        for bad in [
            "", "-1", "100.01", "101", "1.234", "abc", "1e2", ".", "5%", "1,5", "+5",
        ] {
            assert!(
                parse_target_percent(bad).is_err(),
                "{bad:?} should be refused"
            );
        }
    }

    #[test]
    fn totals_keep_the_decimals_that_matter() {
        assert_eq!(total_text(Decimal::ONE), "100.0%");
        assert_eq!(total_text(dec!(0.9995)), "99.95%");
        assert_eq!(total_text(Decimal::ZERO), "0.0%");
    }
}

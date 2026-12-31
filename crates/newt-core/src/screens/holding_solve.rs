//! Units, price per unit and total value on a holding line (spec 019): any two
//! give the third. The price is only ever shown; it isn't stored.

use rust_decimal::{Decimal, RoundingStrategy};
use serde::{Deserialize, Serialize};

/// One of the three related boxes of a holding line.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "lowercase")]
pub enum HoldingField {
    Units,
    Price,
    Total,
}

/// A box worked out from the other two, and what to put in it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct HoldingSolved {
    pub field: HoldingField,
    pub value: String,
}

/// Works out one box after `edited` was typed in. `target` keeps the box chosen
/// at the start of the typing, so that a half-typed number can't change which
/// one is written. With nothing edited, only an empty price is filled in.
/// `None` when there isn't enough to go on, or the answer would be negative.
pub fn solve_holding(
    edited: Option<HoldingField>,
    target: Option<HoldingField>,
    units: &str,
    price: &str,
    total: &str,
) -> Option<HoldingSolved> {
    use HoldingField::{Price, Total, Units};
    let filled = |text: &str| !text.trim().is_empty();
    let number = |text: &str| super::parse_amount("holding", text).ok();
    let target = match (target, edited) {
        (Some(t), _) => t,
        (None, None) if !filled(price) => Price,
        (None, None) => return None,
        (None, Some(Units)) if filled(price) => Total,
        (None, Some(Units)) => Price,
        (None, Some(Price)) if filled(units) || !filled(total) => Total,
        (None, Some(Price)) => Units,
        (None, Some(Total)) if filled(units) || !filled(price) => Price,
        (None, Some(Total)) => Units,
    };
    if edited == Some(target) {
        return None;
    }
    let value = match target {
        Total => number(units)?
            .checked_mul(number(price)?)?
            .round_dp_with_strategy(2, RoundingStrategy::MidpointAwayFromZero),
        Price => number(total)?.checked_div(number(units)?)?.round_dp(8),
        Units => number(total)?.checked_div(number(price)?)?.round_dp(8),
    };
    // A total may be negative (margin); units and a price may not.
    if target != Total && value < Decimal::ZERO {
        return None;
    }
    Some(HoldingSolved {
        field: target,
        value: value.normalize().to_string(),
    })
}

#[cfg(test)]
mod tests {
    use super::HoldingField::{Price, Total, Units};
    use super::*;

    fn solve(
        edited: HoldingField,
        units: &str,
        price: &str,
        total: &str,
    ) -> Option<(HoldingField, String)> {
        solve_holding(Some(edited), None, units, price, total).map(|s| (s.field, s.value))
    }

    #[test]
    fn any_two_give_the_third() {
        assert_eq!(solve(Units, "4", "25", ""), Some((Total, "100".into())));
        assert_eq!(solve(Price, "4", "25", ""), Some((Total, "100".into())));
        assert_eq!(solve(Units, "4", "", "1,000"), Some((Price, "250".into())));
        assert_eq!(solve(Total, "4", "", "1,000"), Some((Price, "250".into())));
        assert_eq!(solve(Price, "", "25", "100"), Some((Units, "4".into())));
        assert_eq!(solve(Total, "", "25", "100"), Some((Units, "4".into())));
    }

    #[test]
    fn half_a_cent_rounds_up() {
        assert_eq!(
            solve(Price, "2.5", "10.05", ""),
            Some((Total, "25.13".into()))
        );
    }

    #[test]
    fn with_all_three_the_total_or_else_the_price_moves() {
        assert_eq!(solve(Units, "5", "25", "100"), Some((Total, "125".into())));
        assert_eq!(solve(Price, "4", "30", "100"), Some((Total, "120".into())));
        assert_eq!(solve(Total, "4", "25", "120"), Some((Price, "30".into())));
    }

    #[test]
    fn a_kept_target_is_not_swapped_mid_typing() {
        let s = solve_holding(Some(Units), Some(Price), "12", "900", "1800").unwrap();
        assert_eq!((s.field, s.value.as_str()), (Price, "150"));
    }

    #[test]
    fn a_loaded_line_gets_its_price_only() {
        let s = solve_holding(None, None, "3", "", "100").unwrap();
        assert_eq!((s.field, s.value.as_str()), (Price, "33.33333333"));
        assert_eq!(solve_holding(None, None, "", "", "100"), None);
    }

    #[test]
    fn nothing_from_too_little_or_a_nonsense_answer() {
        assert_eq!(solve(Total, "", "", "100"), None);
        assert_eq!(solve(Units, "0", "", "100"), None);
        assert_eq!(solve(Total, "4", "", "-100"), None);
        assert_eq!(solve(Units, "x", "25", ""), None);
    }
}

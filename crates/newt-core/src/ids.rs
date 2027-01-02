//! One ID type per table, so an `AccountId` can never be passed where an
//! `EntryId` is expected. Every ID is a UUIDv7, which sorts by creation time
//! and can be made on any device without clashing.

use std::fmt;
use std::str::FromStr;

use uuid::Uuid;

use crate::error::{Error, Result};

macro_rules! id_type {
    ($(#[$doc:meta] $name:ident),* $(,)?) => {$(
        #[$doc]
        #[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
        pub struct $name(Uuid);

        impl $name {
            /// A new, unique ID (UUIDv7).
            pub fn new() -> Self {
                $name(Uuid::now_v7())
            }

            pub fn as_uuid(&self) -> Uuid {
                self.0
            }
        }

        impl Default for $name {
            fn default() -> Self {
                Self::new()
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                // Hyphenated lowercase, 36 characters: the form stored in SQLite.
                write!(f, "{}", self.0.hyphenated())
            }
        }

        impl fmt::Debug for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                write!(f, "{}({})", stringify!($name), self.0.hyphenated())
            }
        }

        impl FromStr for $name {
            type Err = Error;
            fn from_str(s: &str) -> Result<Self> {
                Uuid::parse_str(s)
                    .map($name)
                    .map_err(|_| Error::invalid("id", format!("\"{s}\" is not a valid ID")))
            }
        }
    )*};
}

id_type!(
    /// Identifies a row in `assessments`.
    AssessmentId,
    /// Identifies a row in `beneficiaries`.
    BeneficiaryId,
    /// Identifies a row in `account_types`.
    AccountTypeId,
    /// Identifies a row in `tax_treatments`.
    TaxTreatmentId,
    /// Identifies a row in `account_groups`.
    AccountGroupId,
    /// Identifies a row in `accounts`.
    AccountId,
    /// Identifies a row in `checkins`.
    CheckinId,
    /// Identifies a row in `entries`.
    EntryId,
    /// Identifies a row in `entry_parts`.
    EntryPartId,
    /// Identifies a row in `fx_rates`.
    FxRateId,
    /// Identifies a row in `annotations`.
    AnnotationId,
    /// Identifies a row in `changes`.
    ChangeId,
    /// Identifies a row in `asset_classes`.
    AssetClassId,
    /// Identifies a row in `securities`.
    SecurityId,
    /// Identifies a row in `entry_holdings`.
    HoldingId,
    /// Identifies a row in `allocation_targets`.
    TargetSetId,
    /// Identifies a row in `allocation_target_lines`.
    TargetLineId,
    /// Identifies a row in `goal_buckets`.
    BucketId,
    /// Identifies a row in `goal_years`.
    GoalYearId,
    /// Identifies a row in `goal_amounts`.
    GoalAmountId,
    /// Identifies a row in `goal_classes`.
    GoalClassId,
    /// Identifies a row in `retirement_levels`.
    RetirementLevelId,
    /// Identifies a row in `retirement_sources`.
    RetirementSourceId,
    /// Identifies a row in `retirement_incomes`.
    RetirementIncomeId,
    /// Identifies a row in `retirement_plans`.
    RetirementPlanId,
    /// Identifies a row in `retirement_runs`.
    RetirementRunId,
    /// Identifies a row in `plan_steps`.
    PlanStepId,
    /// Identifies a row in `plan_holds`.
    PlanHoldId,
    /// Identifies a row in `series`.
    SeriesId,
    /// Identifies a row in `series_points`.
    SeriesPointId,
    /// Identifies a row in `income_years`.
    IncomeYearId,
    /// Identifies a row in `income_rates`.
    IncomeRateId,
    /// Identifies a row in `income_categories`.
    IncomeCategoryId,
    /// Identifies a row in `income_lines`.
    IncomeLineId,
    /// Identifies a row in `income_sections`.
    IncomeSectionId,
    /// Identifies a row in `past_mix`.
    PastMixId,
);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_are_uuid_v7_and_round_trip_as_text() {
        let id = AccountId::new();
        assert_eq!(id.as_uuid().get_version_num(), 7);
        let text = id.to_string();
        assert_eq!(text.len(), 36);
        assert_eq!(text.parse::<AccountId>().unwrap(), id);
        assert!("not-an-id".parse::<AccountId>().is_err());
    }

    #[test]
    fn later_ids_sort_after_earlier_ones() {
        let first = EntryId::new();
        let second = EntryId::new();
        assert!(second > first);
    }
}

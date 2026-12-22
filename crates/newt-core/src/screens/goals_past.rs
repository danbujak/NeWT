//! "Past years" on the Goals screen (spec 029): each finished year's target,
//! actual and gap per bucket.

use std::collections::{BTreeMap, HashMap};

use chrono::{Datelike, NaiveDate};
use rust_decimal::Decimal;
use serde::Serialize;

use super::goals::{GoalRowKind, same_group, signed_whole, whole};
use super::*;
use crate::calc::Ledger;
use crate::db::Db;
use crate::error::Error;
use crate::goals::{Bucket, GoalYear, Item, sum_of};
use crate::ids::BucketId;
use crate::store::Queries;

/// The finished years that have figures, newest first.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct PastYears {
    pub years: Vec<PastYear>,
    /// The same rows as "This year and next".
    pub rows: Vec<PastRow>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct PastYear {
    pub year: i32,
    /// Where the actuals come from, or why there are none.
    pub source: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct PastRow {
    pub kind: GoalRowKind,
    pub label: String,
    /// A bucket under a group heading.
    pub indented: bool,
    /// One per year, in the order of `PastYears::years`.
    pub cells: Vec<PastCell>,
}

/// One row's figures for a year, in whole dollars. A figure that isn't there is
/// empty.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct PastCell {
    pub target: String,
    pub amount: String,
    /// Actual minus target, always signed.
    pub gap: String,
}

fn cell(target: Option<Decimal>, actual: Option<Decimal>) -> PastCell {
    PastCell {
        target: target.map(whole).unwrap_or_default(),
        amount: actual.map(whole).unwrap_or_default(),
        gap: actual
            .zip(target)
            .map(|(a, t)| signed_whole(a - t))
            .unwrap_or_default(),
    }
}

/// What a finished year ended with.
#[derive(Default)]
struct Actuals {
    buckets: HashMap<BucketId, Decimal>,
    /// Worked out from a snapshot, where a bucket with nothing in it holds 0.
    from_snapshot: bool,
    unsorted: Option<Decimal>,
    net_worth: Option<Decimal>,
}

impl Actuals {
    fn of(&self, id: BucketId) -> Option<Decimal> {
        let empty = self.from_snapshot.then_some(Decimal::ZERO);
        self.buckets.get(&id).copied().or(empty)
    }
}

/// The year's stored actuals if it has any; else its last snapshot, with the
/// buckets items are in now; else nothing. Also says which.
fn actuals(
    ledger: &Ledger,
    sorted: &HashMap<Item, BucketId>,
    goal: &GoalYear,
    snapshot: Option<NaiveDate>,
) -> Result<(Actuals, String), Error> {
    let stored: HashMap<BucketId, Decimal> = goal
        .buckets
        .iter()
        .filter_map(|(id, f)| Some((*id, f.actual?)))
        .collect();
    let mut found = Actuals::default();
    if !stored.is_empty() {
        found.net_worth = sum_of(stored.values().copied());
        found.buckets = stored;
        return Ok((found, "Your figures".to_string()));
    }
    let Some(date) = snapshot else {
        return Ok((found, "No snapshot".to_string()));
    };
    let split = match ledger.split_by_item(date, Currency::CAD) {
        Ok(split) => split,
        Err(Error::MissingFxRates { date, pairs }) => {
            return Ok((found, missing_rate_note(&pairs, date)));
        }
        Err(e) => return Err(e),
    };
    found.from_snapshot = true;
    found.net_worth = Some(split.valuation.net_worth.amount);
    for (item, value) in &split.values {
        match sorted.get(item) {
            Some(bucket) => *found.buckets.entry(*bucket).or_default() += *value,
            None => *found.unsorted.get_or_insert_default() += *value,
        }
    }
    // Items that cancel out leave nothing to show.
    found.unsorted = found.unsorted.filter(|v| !v.is_zero());
    Ok((found, format!("Snapshot of {date}")))
}

pub(super) fn past_years(
    db: &Db,
    ledger: &Ledger,
    list: &[Bucket],
    sorted: &HashMap<Item, BucketId>,
    goals: &BTreeMap<i32, GoalYear>,
    this_year: i32,
) -> ScreenResult<Option<PastYears>> {
    // Oldest first, so each year keeps its last one.
    let snapshots: BTreeMap<i32, NaiveDate> = db
        .checkins()?
        .into_iter()
        .map(|c| (c.date.year(), c.date))
        .collect();
    let mut years = Vec::new();
    let mut found: Vec<(&GoalYear, Actuals)> = Vec::new();
    for (year, goal) in goals.range(..this_year).rev() {
        let (got, source) = actuals(ledger, sorted, goal, snapshots.get(year).copied())?;
        years.push(PastYear {
            year: *year,
            source,
        });
        found.push((goal, got));
    }
    if years.is_empty() {
        return Ok(None);
    }

    let target = |g: &GoalYear, id: BucketId| g.buckets.get(&id).and_then(|f| f.target);
    let row = |kind, label: &str, indented, cells| PastRow {
        kind,
        label: label.to_string(),
        indented,
        cells,
    };
    let mut rows = Vec::new();
    for (i, b) in list.iter().enumerate() {
        let starts = i == 0 || !same_group(&list[i - 1], b);
        if starts && !b.group.is_empty() {
            let group = || list.iter().filter(|o| same_group(o, b));
            let cells = found
                .iter()
                .map(|(goal, got)| {
                    cell(
                        sum_of(group().filter_map(|o| target(goal, o.id))),
                        sum_of(group().filter_map(|o| got.of(o.id))),
                    )
                })
                .collect();
            rows.push(row(GoalRowKind::Group, &b.group, false, cells));
        }
        let cells = found
            .iter()
            .map(|(goal, got)| cell(target(goal, b.id), got.of(b.id)))
            .collect();
        rows.push(row(
            GoalRowKind::Bucket,
            &b.name,
            !b.group.is_empty(),
            cells,
        ));
    }
    if found.iter().any(|(_, got)| got.unsorted.is_some()) {
        let cells = found
            .iter()
            .map(|(_, got)| cell(None, got.unsorted))
            .collect();
        rows.push(row(
            GoalRowKind::Unsorted,
            "Not in a bucket yet",
            false,
            cells,
        ));
    }
    let cells = found
        .iter()
        .map(|(goal, got)| cell(goal.net_worth_goal(), got.net_worth))
        .collect();
    rows.push(row(GoalRowKind::NetWorth, "Net worth", false, cells));
    Ok(Some(PastYears { years, rows }))
}

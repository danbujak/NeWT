//! The one table of the Goals screen (spec 029): each goal set as a column,
//! newest on the left, with today between those to come and those passed.

use std::collections::{BTreeMap, HashMap};

use chrono::{Months, NaiveDate};
use rust_decimal::Decimal;

use super::goals::{
    GoalCell, GoalColumn, GoalColumnKind, GoalRow, GoalRowKind, IncomeKind, IncomeRow, same_group,
    signed_whole, whole,
};
use super::*;
use crate::calc::Ledger;
use crate::db::Db;
use crate::error::Error;
use crate::goals::{Bucket, GoalSet, Income, Item, Rates, sum_of};
use crate::ids::BucketId;
use crate::store::Queries;

/// What there is today.
pub(super) struct Now {
    pub date: NaiveDate,
    pub buckets: HashMap<BucketId, Decimal>,
    pub unsorted: Option<Decimal>,
    pub net_worth: Decimal,
    pub rent: Option<Decimal>,
}

/// What a column's actuals are.
#[derive(Clone, Default)]
struct Actuals {
    buckets: HashMap<BucketId, Decimal>,
    /// Worked out from values, where a bucket with nothing in it holds 0.
    complete: bool,
    unsorted: Option<Decimal>,
    net_worth: Option<Decimal>,
    rent: Option<Decimal>,
}

impl Actuals {
    fn of(&self, id: BucketId) -> Option<Decimal> {
        let empty = self.complete.then_some(Decimal::ZERO);
        self.buckets.get(&id).copied().or(empty)
    }
}

/// A column with the figures behind it.
pub(super) struct Column<'a> {
    pub column: GoalColumn,
    /// None for the Today column.
    set: Option<&'a GoalSet>,
    /// For a future set, today's: its gaps are against them.
    actuals: Actuals,
}

/// A past set's stored actuals if it has any; else the last snapshot in the
/// twelve months up to its date, with the buckets items are in now; else
/// nothing. Also says which.
fn past_actuals(
    ledger: &Ledger,
    sorted: &HashMap<Item, BucketId>,
    set: &GoalSet,
    snapshots: &[NaiveDate],
    currency: Currency,
) -> Result<(Actuals, String), Error> {
    let mut found = Actuals {
        rent: set.rent_actual,
        ..Default::default()
    };
    let stored: HashMap<BucketId, Decimal> = set
        .buckets
        .iter()
        .filter_map(|(id, f)| Some((*id, f.actual?)))
        .collect();
    if !stored.is_empty() {
        found.net_worth = sum_of(stored.values().copied());
        found.buckets = stored;
        return Ok((found, "Your figures".to_string()));
    }
    let start = set.date.checked_sub_months(Months::new(12));
    let snapshot = snapshots
        .iter()
        .copied()
        .filter(|d| *d <= set.date && start.is_none_or(|s| *d > s))
        .max();
    let Some(date) = snapshot else {
        return Ok((found, "No snapshot".to_string()));
    };
    let split = match ledger.split_by_item(date, currency) {
        Ok(split) => split,
        Err(Error::MissingFxRates { date, pairs }) => {
            return Ok((found, missing_rate_note(&pairs, date)));
        }
        Err(e) => return Err(e),
    };
    found.complete = true;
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

/// Every goal set, newest first, with today before the newest one that has passed.
pub(super) fn columns<'a>(
    db: &Db,
    ledger: &Ledger,
    sorted: &HashMap<Item, BucketId>,
    sets: &'a [GoalSet],
    now: Now,
    currency: Currency,
) -> ScreenResult<Vec<Column<'a>>> {
    let snapshots: Vec<NaiveDate> = db.checkins()?.into_iter().map(|c| c.date).collect();
    let today = Actuals {
        buckets: now.buckets,
        complete: true,
        unsorted: now.unsorted,
        net_worth: Some(now.net_worth),
        rent: now.rent,
    };
    let column = |date: NaiveDate, kind, source| GoalColumn {
        date: date.to_string(),
        kind,
        source,
    };
    let mut found = Vec::new();
    for set in sets.iter().filter(|g| g.date < now.date) {
        let (actuals, source) = past_actuals(ledger, sorted, set, &snapshots, currency)?;
        found.push(Column {
            column: column(set.date, GoalColumnKind::Past, source),
            set: Some(set),
            actuals,
        });
    }
    found.push(Column {
        column: column(now.date, GoalColumnKind::Today, String::new()),
        set: None,
        actuals: today.clone(),
    });
    for set in sets.iter().filter(|g| g.date >= now.date) {
        found.push(Column {
            column: column(set.date, GoalColumnKind::Future, String::new()),
            set: Some(set),
            actuals: today.clone(),
        });
    }
    found.reverse();
    Ok(found)
}

fn cell(kind: GoalColumnKind, target: Option<Decimal>, actual: Option<Decimal>) -> GoalCell {
    GoalCell {
        target: target.map(whole).unwrap_or_default(),
        amount: actual
            .filter(|_| kind != GoalColumnKind::Future)
            .map(whole)
            .unwrap_or_default(),
        gap: actual
            .zip(target)
            .map(|(a, t)| signed_whole(a - t))
            .unwrap_or_default(),
        target_share: None,
    }
}

fn target_of(set: Option<&GoalSet>, id: BucketId) -> Option<Decimal> {
    set?.buckets.get(&id)?.target
}

/// `part` of `total` as a percentage, when the total is above zero.
fn share_of(part: Option<Decimal>, total: Option<Decimal>) -> Option<String> {
    let total = total.filter(|t| *t > Decimal::ZERO)?;
    part?.checked_div(total).map(whole_percent)
}

/// Groups, their buckets, what is unsorted and net worth.
pub(super) fn bucket_table(list: &[Bucket], columns: &[Column]) -> Vec<GoalRow> {
    let row = |kind, label: &str, indented, cells| GoalRow {
        kind,
        label: label.to_string(),
        indented,
        bucket_id: String::new(),
        share: None,
        cells,
    };
    let mut rows = Vec::new();
    for (i, b) in list.iter().enumerate() {
        let starts = i == 0 || !same_group(&list[i - 1], b);
        if starts && !b.group.is_empty() {
            let group = || list.iter().filter(|o| same_group(o, b));
            let mut share = None;
            let cells = columns
                .iter()
                .map(|c| {
                    let target = sum_of(group().filter_map(|o| target_of(c.set, o.id)));
                    let actual = sum_of(group().filter_map(|o| c.actuals.of(o.id)));
                    if c.column.kind == GoalColumnKind::Today {
                        share = share_of(actual, c.actuals.net_worth);
                    }
                    GoalCell {
                        target_share: share_of(target, c.set.and_then(GoalSet::net_worth_goal)),
                        ..cell(c.column.kind, target, actual)
                    }
                })
                .collect();
            rows.push(GoalRow {
                share,
                ..row(GoalRowKind::Group, &b.group, false, cells)
            });
        }
        let cells = columns
            .iter()
            .map(|c| cell(c.column.kind, target_of(c.set, b.id), c.actuals.of(b.id)))
            .collect();
        rows.push(GoalRow {
            bucket_id: b.id.to_string(),
            ..row(GoalRowKind::Bucket, &b.name, !b.group.is_empty(), cells)
        });
    }
    if columns.iter().any(|c| c.actuals.unsorted.is_some()) {
        let cells = columns
            .iter()
            .map(|c| cell(c.column.kind, None, c.actuals.unsorted))
            .collect();
        rows.push(row(
            GoalRowKind::Unsorted,
            "Not in a bucket yet",
            false,
            cells,
        ));
    }
    let cells = columns
        .iter()
        .map(|c| {
            let target = c.set.and_then(GoalSet::net_worth_goal);
            cell(c.column.kind, target, c.actuals.net_worth)
        })
        .collect();
    rows.push(row(GoalRowKind::NetWorth, "Net worth", false, cells));
    rows
}

/// "A", "A and B", "A, B and C".
fn listed(names: &[&str]) -> String {
    match names {
        [first @ .., last] if !first.is_empty() => format!("{} and {last}", first.join(", ")),
        _ => names.concat(),
    }
}

/// One income line's target and actual in each column.
type Figures = Vec<(Option<Decimal>, Option<Decimal>)>;

/// Retirement income (spec 029): rent, then each rate times the buckets that
/// count at it, then their sum. A rate with no bucket has no line.
pub(super) fn income_table(list: &[Bucket], columns: &[Column], rates: Rates) -> Vec<IncomeRow> {
    let rent: Figures = columns
        .iter()
        .map(|c| (c.set.and_then(|g| g.rent_target), c.actuals.rent))
        .collect();
    let mut lines = vec![(IncomeKind::Rent, "Net rental income".to_string(), rent)];
    for (way, rate) in [
        (Income::Income, rates.income),
        (Income::Withdrawal, rates.withdrawal),
    ] {
        let counted: BTreeMap<BucketId, &str> = list
            .iter()
            .filter(|b| b.income == way)
            .map(|b| (b.id, b.name.as_str()))
            .collect();
        if counted.is_empty() {
            continue;
        }
        let names: Vec<&str> = list
            .iter()
            .filter(|b| b.income == way)
            .map(|b| b.name.as_str())
            .collect();
        let figures = columns
            .iter()
            .map(|c| {
                let target = sum_of(counted.keys().filter_map(|id| target_of(c.set, *id)));
                let actual = sum_of(counted.keys().filter_map(|id| c.actuals.of(*id)));
                (target.map(|t| t * rate), actual.map(|a| a * rate))
            })
            .collect();
        let label = format!(
            "Income from {} ({}% a year)",
            listed(&names),
            percent_of_fraction(rate)
        );
        lines.push((IncomeKind::Rate, label, figures));
    }
    let total: Figures = (0..columns.len())
        .map(|i| {
            (
                sum_of(lines.iter().filter_map(|(_, _, f)| f[i].0)),
                sum_of(lines.iter().filter_map(|(_, _, f)| f[i].1)),
            )
        })
        .collect();
    lines.push((IncomeKind::Total, "Retirement income".to_string(), total));
    lines
        .into_iter()
        .map(|(kind, label, figures)| IncomeRow {
            kind,
            label,
            cells: columns
                .iter()
                .zip(figures)
                .map(|(c, (target, actual))| cell(c.column.kind, target, actual))
                .collect(),
        })
        .collect()
}

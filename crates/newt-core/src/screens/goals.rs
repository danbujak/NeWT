//! The Goals screen (spec 029): each bucket against this year's and next
//! year's targets, what is in each bucket, and editing buckets and targets.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use chrono::{Datelike, NaiveDate};
use rust_decimal::{Decimal, RoundingStrategy};
use serde::{Deserialize, Serialize};

use super::*;
use crate::calc::Ledger;
use crate::db::Db;
use crate::error::Error;
use crate::goals::{Bucket, GoalYear, Item, assignments, buckets, goal_years, in_range, sum_of};
use crate::ids::{AccountId, BucketId, SecurityId};
use crate::store::Queries;

/// What a row of the bucket table is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum GoalRowKind {
    /// A group's total.
    Group,
    Bucket,
    Unsorted,
    NetWorth,
}

/// One row of "This year and next". A figure that isn't there is empty.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct GoalRow {
    pub kind: GoalRowKind,
    pub label: String,
    /// A bucket under a group heading.
    pub indented: bool,
    /// Today's actual, in whole dollars: `12,500`.
    pub amount: String,
    /// This year's target.
    pub target: String,
    /// Actual minus target, always signed: `+500`, `-200`.
    pub gap: String,
    /// Next year's target.
    pub next_target: String,
    /// Next year's target minus today's actual, not below zero.
    pub still_to_go: String,
    /// A group's share of net worth: `58%`.
    pub share: Option<String>,
    /// The share this year's targets give the group.
    pub target_share: Option<String>,
}

/// A year after next.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct FurtherYear {
    pub year: i32,
    /// Net worth target.
    pub target: String,
    pub still_to_go: String,
}

/// A bucket's typed target, as plain digits for a form field.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct BucketTarget {
    pub bucket_id: String,
    pub target: String,
}

/// One year's targets, as typed: what Edit targets reads and sends.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct TargetsForm {
    pub year: String,
    /// Used only while no bucket has a target.
    pub net_worth_target: String,
    pub buckets: Vec<BucketTarget>,
}

/// One bucket, for editing and for the dropdowns.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct BucketRow {
    pub id: String,
    pub name: String,
    pub group: String,
    pub description: String,
    /// Can't move further up or down.
    pub first: bool,
    pub last: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum ItemKind {
    Security,
    Account,
}

/// Something with a value today that can be in a bucket.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct GoalItem {
    pub kind: ItemKind,
    pub id: String,
    pub label: String,
    /// A security's symbol, or an account's institution and whether this is
    /// only its cash.
    pub detail: String,
    /// Whole dollars.
    pub amount: String,
    /// Empty for no bucket.
    pub bucket_id: String,
}

/// Items with a value today that are in no bucket.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct Unsorted {
    pub count: u32,
    /// Whole dollars.
    pub total: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct GoalsScreen {
    /// Always CAD.
    pub currency: String,
    pub this_year: i32,
    pub next_year: i32,
    /// Whether this year or next has any target.
    pub has_targets: bool,
    /// Years after next with a net worth target, oldest first.
    pub further: Vec<FurtherYear>,
    /// Every year with figures, and this year and next, oldest first.
    pub years: Vec<TargetsForm>,
    /// Why there are no amounts, when a rate is missing.
    pub missing_rate: Option<String>,
    /// Empty without buckets, or when a rate is missing.
    pub rows: Vec<GoalRow>,
    pub unsorted: Option<Unsorted>,
    pub buckets: Vec<BucketRow>,
    /// Group names in use, offered when editing a bucket.
    pub groups: Vec<String>,
    /// What has a value today: unsorted first, then by bucket.
    pub items: Vec<GoalItem>,
}

/// The bucket form's fields, as typed.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct BucketInput {
    /// Empty for a new bucket.
    pub id: String,
    pub name: String,
    pub group: String,
    pub description: String,
}

fn whole(amount: Decimal) -> String {
    let rounded = amount.round_dp_with_strategy(0, RoundingStrategy::MidpointAwayFromZero);
    let text = money_text(rounded);
    text.strip_suffix(".00").unwrap_or(&text).to_string()
}

fn signed_whole(amount: Decimal) -> String {
    let text = whole(amount);
    if text.starts_with('-') {
        text
    } else {
        format!("+{text}")
    }
}

/// A target or actual for a form field: `12500.5`.
fn typed(amount: Option<Decimal>) -> String {
    amount.map_or_else(String::new, |a| a.normalize().to_string())
}

/// `part` of `total` as a percentage, when the total is above zero.
fn share_of(part: Option<Decimal>, total: Option<Decimal>) -> Option<String> {
    let total = total.filter(|t| *t > Decimal::ZERO)?;
    part?.checked_div(total).map(whole_percent)
}

/// A row of the bucket table, from today's actual and the two targets.
fn goal_row(
    kind: GoalRowKind,
    label: impl Into<String>,
    actual: Decimal,
    target: Option<Decimal>,
    next_target: Option<Decimal>,
) -> GoalRow {
    GoalRow {
        kind,
        label: label.into(),
        indented: false,
        amount: whole(actual),
        target: target.map(whole).unwrap_or_default(),
        gap: target.map(|t| signed_whole(actual - t)).unwrap_or_default(),
        next_target: next_target.map(whole).unwrap_or_default(),
        still_to_go: next_target
            .map(|t| whole((t - actual).max(Decimal::ZERO)))
            .unwrap_or_default(),
        share: None,
        target_share: None,
    }
}

fn targets_form(goal: &GoalYear) -> TargetsForm {
    TargetsForm {
        year: goal.year.to_string(),
        net_worth_target: typed(goal.net_worth_target),
        buckets: goal
            .buckets
            .iter()
            .filter(|(_, f)| f.target.is_some())
            .map(|(id, f)| BucketTarget {
                bucket_id: id.to_string(),
                target: typed(f.target),
            })
            .collect(),
    }
}

fn same_group(a: &Bucket, b: &Bucket) -> bool {
    a.group.to_lowercase() == b.group.to_lowercase()
}

fn bucket_rows(list: &[Bucket]) -> Vec<BucketRow> {
    list.iter()
        .enumerate()
        .map(|(i, b)| BucketRow {
            id: b.id.to_string(),
            name: b.name.clone(),
            group: b.group.clone(),
            description: b.description.clone().unwrap_or_default(),
            // The first of an ungrouped or first group can't go up.
            first: i == 0,
            last: i + 1 == list.len(),
        })
        .collect()
}

/// The Goals screen as of `today`.
pub fn goals_screen(db: &Db, today: NaiveDate) -> ScreenResult<GoalsScreen> {
    let list = buckets(db)?;
    let mut groups: Vec<String> = Vec::new();
    for b in &list {
        if !b.group.is_empty() && !groups.iter().any(|g| g.eq_ignore_ascii_case(&b.group)) {
            groups.push(b.group.clone());
        }
    }
    let this_year = today.year();
    let next_year = this_year + 1;
    let goals: BTreeMap<i32, GoalYear> = goal_years(db)?.into_iter().map(|g| (g.year, g)).collect();
    let now = goals.get(&this_year);
    let next = goals.get(&next_year);
    let mut years: BTreeSet<i32> = goals.keys().copied().collect();
    years.extend([this_year, next_year]);
    let mut screen = GoalsScreen {
        this_year,
        next_year,
        has_targets: [now, next]
            .into_iter()
            .flatten()
            .any(|g| g.net_worth_goal().is_some()),
        further: Vec::new(),
        years: years
            .into_iter()
            .map(|year| {
                goals.get(&year).map_or_else(
                    || TargetsForm {
                        year: year.to_string(),
                        ..Default::default()
                    },
                    targets_form,
                )
            })
            .collect(),
        currency: Currency::CAD.to_string(),
        missing_rate: None,
        rows: Vec::new(),
        unsorted: None,
        buckets: bucket_rows(&list),
        groups,
        items: Vec::new(),
    };
    let ledger = Ledger::load(db)?;
    let split = match ledger.split_by_item(today, Currency::CAD) {
        Ok(split) => split,
        Err(Error::MissingFxRates { date, pairs }) => {
            screen.missing_rate = Some(missing_rate_note(&pairs, date));
            return Ok(screen);
        }
        Err(e) => return Err(e.into()),
    };
    let sorted = assignments(db)?;
    let mut totals: HashMap<BucketId, Decimal> = HashMap::new();
    let mut loose = Decimal::ZERO;
    let mut loose_count = 0u32;
    for (item, value) in &split.values {
        match sorted.get(item) {
            Some(bucket) => *totals.entry(*bucket).or_default() += *value,
            None => {
                loose += *value;
                loose_count += 1;
            }
        }
    }
    if loose_count > 0 {
        screen.unsorted = Some(Unsorted {
            count: loose_count,
            total: whole(loose),
        });
    }

    let net_worth = split.valuation.net_worth.amount;
    let goal_of = |year: Option<&GoalYear>, id: BucketId| {
        year.and_then(|g| g.buckets.get(&id)).and_then(|f| f.target)
    };
    let net_target = now.and_then(GoalYear::net_worth_goal);
    let next_net_target = next.and_then(GoalYear::net_worth_goal);
    screen.further = goals
        .range(next_year + 1..)
        .filter_map(|(year, g)| {
            let target = g.net_worth_goal()?;
            Some(FurtherYear {
                year: *year,
                target: whole(target),
                still_to_go: whole((target - net_worth).max(Decimal::ZERO)),
            })
        })
        .collect();
    if !list.is_empty() {
        let of = |b: &Bucket| totals.get(&b.id).copied().unwrap_or_default();
        for (i, b) in list.iter().enumerate() {
            let starts = i == 0 || !same_group(&list[i - 1], b);
            if starts && !b.group.is_empty() {
                let group = || list.iter().filter(|o| same_group(o, b));
                let total: Decimal = group().map(of).sum();
                let target = sum_of(group().filter_map(|o| goal_of(now, o.id)));
                let next_target = sum_of(group().filter_map(|o| goal_of(next, o.id)));
                let mut row = goal_row(GoalRowKind::Group, &b.group, total, target, next_target);
                row.share = share_of(Some(total), Some(net_worth));
                row.target_share = share_of(target, net_target);
                screen.rows.push(row);
            }
            let mut row = goal_row(
                GoalRowKind::Bucket,
                &b.name,
                of(b),
                goal_of(now, b.id),
                goal_of(next, b.id),
            );
            row.indented = !b.group.is_empty();
            screen.rows.push(row);
        }
        if !loose.is_zero() {
            screen.rows.push(goal_row(
                GoalRowKind::Unsorted,
                "Not in a bucket yet",
                loose,
                None,
                None,
            ));
        }
        screen.rows.push(goal_row(
            GoalRowKind::NetWorth,
            "Net worth",
            net_worth,
            net_target,
            next_net_target,
        ));
    }

    let accounts = db.accounts()?;
    let securities = db.securities()?;
    let order: HashMap<BucketId, usize> = list.iter().enumerate().map(|(i, b)| (b.id, i)).collect();
    let mut items: Vec<(usize, GoalItem)> = Vec::new();
    for (item, value) in &split.values {
        let (kind, id, label, detail) = match item {
            Item::Security(id) => {
                let Some(s) = securities.iter().find(|s| s.id == *id) else {
                    continue;
                };
                (
                    ItemKind::Security,
                    id.to_string(),
                    s.name.clone(),
                    s.symbol.clone().unwrap_or_default(),
                )
            }
            Item::Account(id) => {
                let Some(a) = accounts.iter().find(|a| a.id == *id) else {
                    continue;
                };
                let holds = ledger
                    .latest_entry(*id, today)
                    .is_some_and(|e| !e.holdings.is_empty());
                let detail = [
                    a.institution.clone(),
                    holds.then(|| "cash only".to_string()),
                ]
                .into_iter()
                .flatten()
                .collect::<Vec<_>>()
                .join(", ");
                (ItemKind::Account, id.to_string(), a.name.clone(), detail)
            }
        };
        let bucket = sorted.get(item);
        let place = bucket.and_then(|b| order.get(b)).map_or(0, |i| i + 1);
        items.push((
            place,
            GoalItem {
                kind,
                id,
                label,
                detail,
                amount: whole(*value),
                bucket_id: bucket.map(ToString::to_string).unwrap_or_default(),
            },
        ));
    }
    items.sort_by(|a, b| {
        (a.0, a.1.label.to_lowercase(), &a.1.detail).cmp(&(
            b.0,
            b.1.label.to_lowercase(),
            &b.1.detail,
        ))
    });
    screen.items = items.into_iter().map(|(_, item)| item).collect();
    Ok(screen)
}

/// Adds or changes a bucket and returns its ID. A new one goes last.
pub fn save_bucket(db: &mut Db, input: &BucketInput) -> ScreenResult<String> {
    let id: Option<BucketId> = optional_id("id", &input.id)?;
    let list = buckets(db)?;
    let old = id.and_then(|id| list.iter().find(|b| b.id == id));
    let mut group = input.group.trim().to_string();
    // Use the spelling of a group already there.
    if let Some(found) = list
        .iter()
        .find(|b| Some(b.id) != id && b.group.eq_ignore_ascii_case(&group))
    {
        group = found.group.clone();
    }
    let bucket = Bucket {
        id: id.unwrap_or_default(),
        name: input.name.trim().to_string(),
        group,
        description: optional_text(&input.description),
        sort_order: old.map_or_else(
            || list.iter().map(|b| b.sort_order).max().unwrap_or(0) + 1,
            |b| b.sort_order,
        ),
    };
    db.write(|w| match id {
        Some(_) => w.update_bucket(&bucket),
        None => w.create_bucket(&bucket).map(|_| ()),
    })?;
    Ok(bucket.id.to_string())
}

/// Deletes a bucket; what was in it becomes unsorted.
pub fn delete_bucket(db: &mut Db, id: &str) -> ScreenResult<()> {
    let id: BucketId = parse_id("id", id)?;
    db.write(|w| w.delete_bucket(id))?;
    Ok(())
}

/// Moves a bucket one place `up` or `down` within its group. At the top or
/// bottom of its group, the whole group moves past its neighbour.
pub fn move_bucket(db: &mut Db, id: &str, direction: &str) -> ScreenResult<()> {
    let id: BucketId = parse_id("id", id)?;
    let up = match direction {
        "up" => true,
        "down" => false,
        _ => return Err(ScreenError::field("direction", "choose up or down")),
    };
    // Ungrouped buckets each stand alone, so they move past one another.
    let mut blocks: Vec<Vec<Bucket>> = Vec::new();
    for b in buckets(db)? {
        match blocks.last_mut() {
            Some(block) if !b.group.is_empty() && same_group(&block[0], &b) => block.push(b),
            _ => blocks.push(vec![b]),
        }
    }
    let Some((i, j)) = blocks
        .iter()
        .enumerate()
        .find_map(|(i, block)| block.iter().position(|b| b.id == id).map(|j| (i, j)))
    else {
        return Err(ScreenError::general("that bucket no longer exists"));
    };
    if up && j > 0 {
        blocks[i].swap(j, j - 1);
    } else if !up && j + 1 < blocks[i].len() {
        blocks[i].swap(j, j + 1);
    } else if up && i > 0 {
        blocks.swap(i, i - 1);
    } else if !up && i + 1 < blocks.len() {
        blocks.swap(i, i + 1);
    }
    let list: Vec<Bucket> = blocks.into_iter().flatten().collect();
    db.write(|w| {
        for (n, b) in (1..).zip(list.iter()) {
            if b.sort_order != n {
                w.update_bucket(&Bucket {
                    sort_order: n,
                    ..b.clone()
                })?;
            }
        }
        Ok(())
    })?;
    Ok(())
}

/// A typed target, or `None` when empty.
fn goal_amount(field: &str, text: &str) -> ScreenResult<Option<Decimal>> {
    let amount = optional_amount(field, text)?;
    if amount.is_some_and(|a| !in_range(a)) {
        return Err(ScreenError::field(field, "that amount is too large"));
    }
    Ok(amount)
}

/// Saves one year's targets in one write. Stored actuals and rent, which this
/// form doesn't hold, are left as they are.
pub fn save_goal_targets(db: &mut Db, form: &TargetsForm) -> ScreenResult<()> {
    let year: i32 = form
        .year
        .trim()
        .parse()
        .ok()
        .filter(|y| (1900..=2200).contains(y))
        .ok_or_else(|| ScreenError::field("year", "enter a year such as 2027"))?;
    let mut goal = goal_years(db)?
        .into_iter()
        .find(|g| g.year == year)
        .unwrap_or_else(|| GoalYear::new(year));
    for figures in goal.buckets.values_mut() {
        figures.target = None;
    }
    for b in &form.buckets {
        let id: BucketId = parse_id("buckets", &b.bucket_id)?;
        let target = goal_amount(&format!("buckets.{}", b.bucket_id), &b.target)?;
        goal.buckets.entry(id).or_default().target = target;
    }
    // The total counts only while no bucket has a target.
    goal.net_worth_target = if goal.buckets.values().any(|f| f.target.is_some()) {
        None
    } else {
        goal_amount("net_worth_target", &form.net_worth_target)?
    };
    db.write(|w| w.save_goal_year(&goal))?;
    Ok(())
}

/// Puts a security or an account in a bucket; an empty `bucket_id` is none.
pub fn set_item_bucket(db: &mut Db, kind: ItemKind, id: &str, bucket_id: &str) -> ScreenResult<()> {
    let item = match kind {
        ItemKind::Security => Item::Security(parse_id::<SecurityId>("id", id)?),
        ItemKind::Account => Item::Account(parse_id::<AccountId>("id", id)?),
    };
    let bucket: Option<BucketId> = optional_id("bucket_id", bucket_id)?;
    db.write(|w| w.set_bucket(item, bucket))?;
    Ok(())
}

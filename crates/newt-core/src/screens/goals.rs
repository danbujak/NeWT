//! The Goals screen (spec 029): each bucket against this year's and next
//! year's targets, what is in each bucket, and editing buckets and targets.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use chrono::{Datelike, NaiveDate};
use rust_decimal::{Decimal, RoundingStrategy};
use serde::{Deserialize, Serialize};

use super::*;
use crate::calc::{Ledger, Valuation};
use crate::db::Db;
use crate::error::Error;
use crate::goals::{
    Bucket, GoalYear, Income, Item, Rates, assignments, buckets, goal_years, in_range, rates,
    sum_of,
};
use crate::ids::{AccountId, BucketId, SecurityId};
use crate::model::Account;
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

/// One line of "Yearly income". A figure that isn't there is empty.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct IncomeRow {
    pub label: String,
    /// Retirement income, the sum of the lines above.
    pub total: bool,
    /// This year's target, in whole dollars.
    pub target: String,
    /// What today's figures pay.
    pub amount: String,
    /// `amount` minus `target`, always signed.
    pub gap: String,
    pub next_target: String,
}

/// The two rates as percents: "6", "4.5".
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct RatesInput {
    pub income: String,
    pub withdrawal: String,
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
    /// The stored actual. Read and saved for finished years only.
    pub actual: String,
}

/// One year's figures, as typed: what Edit targets reads and sends.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct TargetsForm {
    pub year: String,
    /// Used only while no bucket has a target.
    pub net_worth_target: String,
    /// Net rental income in the year.
    pub rent_target: String,
    /// Net rental income, now or in a finished year. Read and saved for this year
    /// and earlier ones.
    pub rent_actual: String,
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
    pub income: Income,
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
    /// The accounts it is in: "TFSA, RRSP".
    pub accounts: String,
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
    /// Empty without a finished year that has figures, and when `rows` is.
    pub past: Option<PastYears>,
    /// Empty when `rows` is.
    pub income: Vec<IncomeRow>,
    /// Whether any bucket counts toward retirement income.
    pub has_income_buckets: bool,
    pub rates: RatesInput,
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
    pub income: Income,
}

pub(super) fn rates_input(rates: Rates) -> RatesInput {
    RatesInput {
        income: percent_of_fraction(rates.income),
        withdrawal: percent_of_fraction(rates.withdrawal),
    }
}

/// "A", "A and B", "A, B and C".
fn listed(names: &[&str]) -> String {
    match names {
        [first @ .., last] if !first.is_empty() => format!("{} and {last}", first.join(", ")),
        _ => names.concat(),
    }
}

fn income_row(
    label: String,
    target: Option<Decimal>,
    amount: Option<Decimal>,
    next_target: Option<Decimal>,
) -> IncomeRow {
    IncomeRow {
        label,
        total: false,
        target: target.map(whole).unwrap_or_default(),
        amount: amount.map(whole).unwrap_or_default(),
        gap: target
            .zip(amount)
            .map(|(t, a)| signed_whole(a - t))
            .unwrap_or_default(),
        next_target: next_target.map(whole).unwrap_or_default(),
    }
}

/// Retirement income (spec 029): rent, then each rate times the buckets that
/// count at it, then their sum. A rate with no bucket has no line.
fn income_rows(
    list: &[Bucket],
    totals: &HashMap<BucketId, Decimal>,
    rates: Rates,
    now: Option<&GoalYear>,
    next: Option<&GoalYear>,
) -> Vec<IncomeRow> {
    let rent = [
        now.and_then(|g| g.rent_target),
        now.and_then(|g| g.rent_actual),
        next.and_then(|g| g.rent_target),
    ];
    let mut lines = vec![("Net rental income".to_string(), rent)];
    for (way, rate) in [
        (Income::Income, rates.income),
        (Income::Withdrawal, rates.withdrawal),
    ] {
        let counted: Vec<&Bucket> = list.iter().filter(|b| b.income == way).collect();
        if counted.is_empty() {
            continue;
        }
        let names: Vec<&str> = counted.iter().map(|b| b.name.as_str()).collect();
        let targets = |year: Option<&GoalYear>| {
            sum_of(
                counted
                    .iter()
                    .filter_map(|b| year?.buckets.get(&b.id)?.target),
            )
            .map(|t| t * rate)
        };
        let actual: Decimal = counted.iter().filter_map(|b| totals.get(&b.id)).sum();
        lines.push((
            format!(
                "Income from {} ({}% a year)",
                listed(&names),
                percent_of_fraction(rate)
            ),
            [targets(now), Some(actual * rate), targets(next)],
        ));
    }
    let [target, amount, next_target] =
        [0, 1, 2].map(|i| sum_of(lines.iter().filter_map(|(_, figures)| figures[i])));
    let mut rows: Vec<IncomeRow> = lines
        .into_iter()
        .map(|(label, [target, amount, next])| income_row(label, target, amount, next))
        .collect();
    rows.push(IncomeRow {
        total: true,
        ..income_row("Retirement income".to_string(), target, amount, next_target)
    });
    rows
}

pub(super) fn whole(amount: Decimal) -> String {
    let rounded = amount.round_dp_with_strategy(0, RoundingStrategy::MidpointAwayFromZero);
    let text = money_text(rounded);
    text.strip_suffix(".00").unwrap_or(&text).to_string()
}

pub(super) fn signed_whole(amount: Decimal) -> String {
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
        rent_target: typed(goal.rent_target),
        rent_actual: typed(goal.rent_actual),
        buckets: goal
            .buckets
            .iter()
            .filter(|(_, f)| f.target.is_some() || f.actual.is_some())
            .map(|(id, f)| BucketTarget {
                bucket_id: id.to_string(),
                target: typed(f.target),
                actual: typed(f.actual),
            })
            .collect(),
    }
}

pub(super) fn same_group(a: &Bucket, b: &Bucket) -> bool {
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
            income: b.income,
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
        past: None,
        income: Vec::new(),
        has_income_buckets: list.iter().any(|b| b.income != Income::None),
        rates: rates_input(rates(db)?),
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
        screen.income = income_rows(&list, &totals, rates(db)?, now, next);
        screen.past = past_years(db, &ledger, &list, &sorted, &goals, this_year)?;
    }

    let accounts = db.accounts()?;
    let securities = db.securities()?;
    let holders = holder_names(&ledger, &split.valuation, today, &accounts);
    let order: HashMap<BucketId, usize> = list.iter().enumerate().map(|(i, b)| (b.id, i)).collect();
    let mut items: Vec<(usize, GoalItem)> = Vec::new();
    for (item, value) in &split.values {
        let (kind, id, label, detail, held) = match item {
            Item::Security(id) => {
                let Some(s) = securities.iter().find(|s| s.id == *id) else {
                    continue;
                };
                (
                    ItemKind::Security,
                    id.to_string(),
                    s.name.clone(),
                    s.symbol.clone().unwrap_or_default(),
                    holders.get(&s.id).cloned().unwrap_or_default(),
                )
            }
            Item::Account(id) => {
                let Some(a) = accounts.iter().find(|a| a.id == *id) else {
                    continue;
                };
                let cash_only = ledger.holds_beside_cash(*id, today);
                let detail = [
                    a.institution.clone(),
                    cash_only.map(|cash| {
                        if cash {
                            "cash only"
                        } else {
                            "not in a security"
                        }
                        .to_string()
                    }),
                ]
                .into_iter()
                .flatten()
                .collect::<Vec<_>>()
                .join(", ");
                (
                    ItemKind::Account,
                    id.to_string(),
                    a.name.clone(),
                    detail,
                    a.name.clone(),
                )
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
                accounts: held,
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

/// The accounts each security is in, by name: "RRSP, TFSA".
pub(super) fn holder_names(
    ledger: &Ledger,
    valuation: &Valuation,
    today: NaiveDate,
    accounts: &[Account],
) -> HashMap<SecurityId, String> {
    let mut holders: HashMap<SecurityId, Vec<AccountId>> = HashMap::new();
    for line in &valuation.lines {
        for (security, _) in ledger.holding_pieces(line, today) {
            let held = holders.entry(security.id).or_default();
            if !held.contains(&line.account_id) {
                held.push(line.account_id);
            }
        }
    }
    holders
        .into_iter()
        .map(|(security, ids)| {
            let mut names: Vec<&str> = ids
                .iter()
                .filter_map(|id| accounts.iter().find(|a| a.id == *id))
                .map(|a| a.name.as_str())
                .collect();
            names.sort_by_key(|n| n.to_lowercase());
            (security, names.join(", "))
        })
        .collect()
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
        income: input.income,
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

/// A typed target, or `None` when empty. A pasted `$` is allowed.
fn goal_amount(field: &str, text: &str) -> ScreenResult<Option<Decimal>> {
    let text = text.trim();
    // A `$` with nothing after it is kept, so it is refused and not read as empty.
    let text = match (text.strip_prefix("-$"), text.strip_prefix('$')) {
        (Some(rest), _) => format!("-{rest}"),
        (None, Some(rest)) if !rest.is_empty() => rest.to_string(),
        _ => text.to_string(),
    };
    let amount = optional_amount(field, &text)?;
    if amount.is_some_and(|a| !in_range(a)) {
        return Err(ScreenError::field(field, "that amount is too large"));
    }
    Ok(amount)
}

/// Saves both rates in one write. Each is a percent from 0 to 100.
pub fn save_goal_rates(db: &mut Db, input: &RatesInput) -> ScreenResult<()> {
    let rate = |field: &str, text: &str| {
        let text = text.trim();
        let text = text.strip_suffix('%').unwrap_or(text);
        parse_target_percent(text).map_err(|message| ScreenError::field(field, message))
    };
    let rates = Rates {
        income: rate("income", &input.income)?,
        withdrawal: rate("withdrawal", &input.withdrawal)?,
    };
    db.write(|w| w.set_rates(rates))?;
    Ok(())
}

/// Saves one year's figures in one write. The stored bucket actuals are read
/// only for a year before `today`'s, and the rent actual only up to it; the
/// others are left as they are.
pub fn save_goal_targets(db: &mut Db, form: &TargetsForm, today: NaiveDate) -> ScreenResult<()> {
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
    goal.rent_target = goal_amount("rent_target", &form.rent_target)?;
    let finished = year < today.year();
    if year <= today.year() {
        goal.rent_actual = goal_amount("rent_actual", &form.rent_actual)?;
    }
    for figures in goal.buckets.values_mut() {
        figures.target = None;
    }
    for b in &form.buckets {
        let id: BucketId = parse_id("buckets", &b.bucket_id)?;
        let target = goal_amount(&format!("buckets.{}", b.bucket_id), &b.target)?;
        let figures = goal.buckets.entry(id).or_default();
        figures.target = target;
        if finished {
            figures.actual = goal_amount(&format!("actuals.{}", b.bucket_id), &b.actual)?;
        }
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

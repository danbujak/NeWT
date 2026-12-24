//! The Goals screen (spec 029): every goal set in one table, what is in each
//! bucket, and editing buckets and goals.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use chrono::{Datelike, NaiveDate};
use rust_decimal::{Decimal, RoundingStrategy};
use serde::{Deserialize, Serialize};

use super::goals_table::{Now, bucket_table, columns, income_table};
use super::*;
use crate::calc::{Ledger, Valuation};
use crate::db::Db;
use crate::error::Error;
use crate::goals::{
    Bucket, GoalSet, Income, Item, Rates, Slot, assignments, buckets, figure_in, goal_sets,
    in_range, rates, rent_now,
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

/// Where a column of the table stands against today.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum GoalColumnKind {
    /// A goal set whose date has passed: target, actual and gap.
    Past,
    /// What there is today.
    Today,
    /// A goal set from today on: target and gap against today.
    Future,
}

/// One column of the table: a goal set, or today.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct GoalColumn {
    /// The goal set's date; today's for the Today column.
    pub date: String,
    pub kind: GoalColumnKind,
    /// For a past set, where its actuals come from, or why there are none.
    pub source: String,
}

/// One row's figures in one column, in whole dollars. A figure that isn't
/// there is empty.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct GoalCell {
    pub target: String,
    /// The actual: stored or from a snapshot for a past set, today's for the
    /// Today column, empty for a future set.
    pub amount: String,
    /// Actual minus target, always signed; against today for a future set.
    pub gap: String,
    /// The share of net worth this set's targets give a group.
    pub target_share: Option<String>,
}

/// One row of the bucket table.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct GoalRow {
    pub kind: GoalRowKind,
    pub label: String,
    /// A bucket under a group heading.
    pub indented: bool,
    /// Set for a bucket row.
    pub bucket_id: String,
    /// A group's share of net worth today: `58%`.
    pub share: Option<String>,
    /// One per column.
    pub cells: Vec<GoalCell>,
}

/// What a yearly income line is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum IncomeKind {
    Rent,
    Rate,
    /// Retirement income, the sum of the lines above.
    Total,
}

/// One line of yearly income.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct IncomeRow {
    pub kind: IncomeKind,
    pub label: String,
    /// One per column.
    pub cells: Vec<GoalCell>,
}

/// The two rates as percents: "6", "4.5".
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct RatesInput {
    pub income: String,
    pub withdrawal: String,
}

/// A bucket's typed figures, as plain digits for a form field.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct BucketTarget {
    pub bucket_id: String,
    pub target: String,
    /// The stored actual. Read and saved for past sets only.
    pub actual: String,
}

/// One goal set as typed.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct SetForm {
    /// The date it is stored under; empty for a new set.
    pub was: String,
    /// `2027-12-31`.
    pub date: String,
    /// Used only while no bucket has a target.
    pub net_worth_target: String,
    /// Net rental income in the year up to the date.
    pub rent_target: String,
    /// Read and saved for past sets only.
    pub rent_actual: String,
    pub buckets: Vec<BucketTarget>,
}

/// Everything edited in the table, saved in one write.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct GoalsEdit {
    /// The sets that stay or are new.
    pub sets: Vec<SetForm>,
    /// Dates of the sets to remove.
    pub deleted: Vec<String>,
    /// Today's net rental income for a year.
    pub rent_now: String,
    /// The currency the figures were shown in: `CAD` or `USD`.
    pub currency: String,
    /// The sets as the table first showed them. A figure sent back unchanged
    /// from these keeps what is stored.
    pub shown: Vec<SetForm>,
    pub shown_rent: String,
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
    /// The currency of every amount here (spec 032).
    pub currency: String,
    /// Today's date; a set dated before it has passed.
    pub today: String,
    /// Why there are no amounts, when a rate is missing.
    pub missing_rate: Option<String>,
    /// The table's columns, newest first. Empty when `rows` is.
    pub columns: Vec<GoalColumn>,
    /// Empty without buckets, or when a rate is missing.
    pub rows: Vec<GoalRow>,
    /// Empty when `rows` is.
    pub income: Vec<IncomeRow>,
    /// The goal sets as typed, oldest first.
    pub sets: Vec<SetForm>,
    /// Today's net rental income, as typed.
    pub rent_now: String,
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

fn set_form(set: &GoalSet) -> SetForm {
    SetForm {
        was: set.date.to_string(),
        date: set.date.to_string(),
        net_worth_target: typed(set.net_worth_target),
        rent_target: typed(set.rent_target),
        rent_actual: typed(set.rent_actual),
        buckets: set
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

/// The goal sets and today's rent, converted into `currency`.
fn shown_figures(
    ledger: &Ledger,
    stored: &[GoalSet],
    rent: Option<Money>,
    currency: Currency,
    today: NaiveDate,
) -> Option<(Vec<GoalSet>, Option<Decimal>)> {
    let sets = stored
        .iter()
        .map(|g| g.in_currency(ledger, currency, today))
        .collect::<Option<_>>()?;
    let rent = match rent {
        Some(figure) => Some(figure_in(ledger, figure, currency, today, today)?),
        None => None,
    };
    Some((sets, rent))
}

/// The Goals screen as of `today`, in the dashboard's currency.
pub fn goals_screen(db: &Db, today: NaiveDate) -> ScreenResult<GoalsScreen> {
    screen_of(db, today, goal_sets(db)?, rent_now(db)?)
}

/// The Goals screen as it would be after saving `edit`, without writing: what
/// the table shows while it is being typed in. Refuses what
/// [`save_goals`] would refuse.
pub fn preview_goals(db: &Db, edit: &GoalsEdit, today: NaiveDate) -> ScreenResult<GoalsScreen> {
    let read = read_edit(db, edit, today)?;
    let mut sets = read.stored;
    let replaced: BTreeSet<NaiveDate> = read.sent.iter().filter_map(|e| e.was).collect();
    sets.retain(|g| !read.deleted.contains(&g.date) && !replaced.contains(&g.date));
    sets.extend(read.sent.into_iter().map(|e| e.set));
    sets.sort_by_key(|g| g.date);
    screen_of(db, today, sets, read.rent)
}

/// The screen showing these goal sets (oldest first) and this rent.
fn screen_of(
    db: &Db,
    today: NaiveDate,
    stored: Vec<GoalSet>,
    rent: Option<Money>,
) -> ScreenResult<GoalsScreen> {
    let list = buckets(db)?;
    let mut groups: Vec<String> = Vec::new();
    for b in &list {
        if !b.group.is_empty() && !groups.iter().any(|g| g.eq_ignore_ascii_case(&b.group)) {
            groups.push(b.group.clone());
        }
    }
    let currency = dashboard_currency_code("display_currency", &dashboard_currency(db)?)?;
    let ledger = Ledger::load(db)?;
    let shown = shown_figures(&ledger, &stored, rent, currency, today);
    let missing_rate = shown
        .is_none()
        .then(|| missing_rate_note(&[(Currency::USD, Currency::CAD)], today));
    let (sets, now_rent) = shown.unwrap_or_default();
    let mut screen = GoalsScreen {
        currency: currency.to_string(),
        today: today.to_string(),
        missing_rate,
        columns: Vec::new(),
        rows: Vec::new(),
        income: Vec::new(),
        sets: sets.iter().map(set_form).collect(),
        rent_now: typed(now_rent),
        has_income_buckets: list.iter().any(|b| b.income != Income::None),
        rates: rates_input(rates(db)?),
        unsorted: None,
        buckets: bucket_rows(&list),
        groups,
        items: Vec::new(),
    };
    if screen.missing_rate.is_some() {
        return Ok(screen);
    }
    let split = match ledger.split_by_item(today, currency) {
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

    if !list.is_empty() {
        let now = Now {
            date: today,
            buckets: totals,
            unsorted: (!loose.is_zero()).then_some(loose),
            net_worth: split.valuation.net_worth.amount,
            rent: now_rent,
        };
        let columns = columns(db, &ledger, &sorted, &sets, now, currency)?;
        screen.rows = bucket_table(&list, &columns);
        screen.income = income_table(&list, &columns, rates(db)?);
        screen.columns = columns.into_iter().map(|c| c.column).collect();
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

fn date_field(field: &str, text: &str) -> ScreenResult<NaiveDate> {
    text.trim()
        .parse::<NaiveDate>()
        .ok()
        .filter(|d| (1900..=2200).contains(&d.year()))
        .ok_or_else(|| ScreenError::field(field, "enter a date such as 2027-12-31"))
}

/// One sent set, checked: its date before the edit and as it would be stored.
struct Edited {
    was: Option<NaiveDate>,
    set: GoalSet,
}

fn edited(
    form: &SetForm,
    index: usize,
    stored: &[GoalSet],
    shown: &[SetForm],
    usd: bool,
    today: NaiveDate,
) -> ScreenResult<Edited> {
    let field = |name: &str| format!("sets.{index}.{name}");
    let date = date_field(&field("date"), &form.date)?;
    let was = match form.was.as_str() {
        "" => None,
        text => Some(date_field(&field("date"), text)?),
    };
    // Start from what is stored, so figures not shown are kept.
    let mut set = was
        .and_then(|w| stored.iter().find(|g| g.date == w))
        .cloned()
        .unwrap_or_else(|| GoalSet::new(date));
    let shown = shown
        .iter()
        .find(|f| !form.was.is_empty() && f.was == form.was);
    // Read like a typed figure, so "1000.0" and "1000" are the same.
    // `None` for a set the table didn't show: everything sent is new.
    let was_shown = |slot: Slot| -> Option<Option<Decimal>> {
        let shown = shown?;
        let bucket = |id: BucketId| shown.buckets.iter().find(|b| b.bucket_id == id.to_string());
        let text = match slot {
            Slot::NetWorth => Some(&shown.net_worth_target),
            Slot::RentTarget => Some(&shown.rent_target),
            Slot::RentActual => Some(&shown.rent_actual),
            Slot::Target(id) => bucket(id).map(|b| &b.target),
            Slot::Actual(id) => bucket(id).map(|b| &b.actual),
        };
        Some(text.and_then(|t| goal_amount("shown", t).ok().flatten()))
    };
    set.date = date;
    // A figure sent back as it was shown keeps its stored value and currency.
    let put = |set: &mut GoalSet, slot: Slot, value: Option<Decimal>| {
        if was_shown(slot) != Some(value) {
            set.set(slot, value, usd);
        }
    };
    let past = date < today;
    let value = goal_amount(&field("rent_target"), &form.rent_target)?;
    put(&mut set, Slot::RentTarget, value);
    if past {
        let value = goal_amount(&field("rent_actual"), &form.rent_actual)?;
        put(&mut set, Slot::RentActual, value);
    }
    let mut targets: BTreeMap<BucketId, Option<Decimal>> =
        set.buckets.keys().map(|id| (*id, None)).collect();
    for b in &form.buckets {
        let id: BucketId = parse_id(&field("buckets"), &b.bucket_id)?;
        let target = goal_amount(&field(&format!("buckets.{}", b.bucket_id)), &b.target)?;
        targets.insert(id, target);
        if past {
            let actual = goal_amount(&field(&format!("actuals.{}", b.bucket_id)), &b.actual)?;
            put(&mut set, Slot::Actual(id), actual);
        }
    }
    for (id, target) in targets {
        put(&mut set, Slot::Target(id), target);
    }
    // The total counts only while no bucket has a target.
    if set.buckets.values().any(|f| f.target.is_some()) {
        set.set(Slot::NetWorth, None, usd);
    } else {
        let value = goal_amount(&field("net_worth_target"), &form.net_worth_target)?;
        put(&mut set, Slot::NetWorth, value);
    }
    Ok(Edited { was, set })
}

/// A [`GoalsEdit`] read and checked against what is stored.
struct ReadEdit {
    stored: Vec<GoalSet>,
    rent: Option<Money>,
    deleted: BTreeSet<NaiveDate>,
    sent: Vec<Edited>,
}

fn read_edit(db: &Db, edit: &GoalsEdit, today: NaiveDate) -> ScreenResult<ReadEdit> {
    let currency = dashboard_currency_code("currency", &edit.currency)?;
    let usd = currency == Currency::USD;
    let stored = goal_sets(db)?;
    let old_rent = rent_now(db)?;
    let typed_rent = goal_amount("rent_now", &edit.rent_now)?;
    let rent = if typed_rent == goal_amount("rent_now", &edit.shown_rent)? {
        old_rent
    } else {
        typed_rent.map(|v| Money::new(v, currency))
    };
    let deleted: BTreeSet<NaiveDate> = edit
        .deleted
        .iter()
        .map(|d| date_field("deleted", d))
        .collect::<ScreenResult<_>>()?;
    let sent: Vec<Edited> = edit
        .sets
        .iter()
        .enumerate()
        .map(|(i, f)| edited(f, i, &stored, &edit.shown, usd, today))
        .collect::<ScreenResult<_>>()?;
    // No two sets may end up on one date.
    let replaced: BTreeSet<NaiveDate> = sent.iter().filter_map(|e| e.was).collect();
    let mut taken: BTreeSet<NaiveDate> = stored
        .iter()
        .map(|g| g.date)
        .filter(|d| !deleted.contains(d) && !replaced.contains(d))
        .collect();
    for (i, e) in sent.iter().enumerate() {
        if !taken.insert(e.set.date) {
            return Err(ScreenError::field(
                format!("sets.{i}.date"),
                format!("there is already a milestone for {}", e.set.date),
            ));
        }
    }
    Ok(ReadEdit {
        stored,
        rent,
        deleted,
        sent,
    })
}

/// Saves everything edited in the table in one write. Stored actuals are read
/// only for a set dated before `today`; a later set's are left as they are.
/// A changed figure is stored in the currency the table showed.
pub fn save_goals(db: &mut Db, edit: &GoalsEdit, today: NaiveDate) -> ScreenResult<()> {
    let ReadEdit {
        rent,
        deleted,
        sent,
        ..
    } = read_edit(db, edit, today)?;
    // Move in an order that frees each date before it is taken.
    let mut moves: Vec<(NaiveDate, NaiveDate)> = sent
        .iter()
        .filter_map(|e| Some((e.was?, e.set.date)))
        .filter(|(was, to)| was != to)
        .collect();
    let mut ordered = Vec::new();
    while !moves.is_empty() {
        let Some(i) = moves
            .iter()
            .position(|(_, to)| !moves.iter().any(|(from, _)| from == to))
        else {
            return Err(ScreenError::general("swap two dates in two saves"));
        };
        ordered.push(moves.remove(i));
    }
    db.write(|w| {
        for date in &deleted {
            w.delete_goal_set(*date)?;
        }
        for (from, to) in &ordered {
            w.move_goal_set(*from, *to)?;
        }
        for e in &sent {
            w.save_goal_set(&e.set)?;
        }
        w.set_rent_now(rent)
    })?;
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

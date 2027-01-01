//! Net worth milestones (spec 037): a date and a net worth, with what each
//! asset class should then hold worked out from the target allocation.
//!
//! The arithmetic is [`Ledger::allocation`]'s for what there is (with the past
//! mix for passed milestones, spec 040), and the target
//! set's shares for what there should be, so this screen and Allocation agree.

use std::collections::{BTreeMap, HashMap, HashSet};

use chrono::{Datelike, Months, NaiveDate};
use rust_decimal::{Decimal, RoundingStrategy};
use serde::{Deserialize, Serialize};

use super::allocation::{class_name, gauge};
use super::*;
use crate::calc::{Allocation, AllocationClass, Ledger, compare_with_targets};
use crate::db::Db;
use crate::error::Error;
use crate::goals::{
    ClassFigures, GoalSet, Slot, buckets, figure_in, goal_sets, in_range, rent_now, sum_of,
};
use crate::ids::AssetClassId;
use crate::model::{AssetClass, TargetSet};
use crate::store::Queries;

/// Where a milestone stands against today.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum MilestoneKind {
    /// Its date has passed.
    Past,
    /// The earliest dated today or later.
    Next,
    /// Any other still to come.
    Later,
}

/// What a row of the table is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum MilestoneRowKind {
    /// A top-level asset class.
    Class,
    /// A second-level class, or "(not split)".
    Part,
    Unclassified,
    NetWorth,
}

/// One milestone's heading and typed fields.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct MilestoneColumn {
    pub date: String,
    pub kind: MilestoneKind,
    /// The net worth target, as "$1,234,567"; empty without one.
    pub target: String,
    /// The goal: what the target adds to the net worth reached at the
    /// milestone before it (its target, while still to come): "+$50,000 from
    /// Dec 2026". Empty for the earliest, or when there is nothing to add to.
    pub change: String,
    /// "53% of goal · 4 years left", or "200% of goal", where the goal is
    /// the step up from the milestone before. Without such a step, "$500 to
    /// go" or "$500 over target"; for a passed one with nothing to compare,
    /// the source.
    pub headline: String,
    /// The share of the goal reached, 0 to 1, for a bar.
    pub progress: Option<String>,
    /// For a passed one, where its actuals come from.
    pub source: String,
    /// The typed net worth, as plain digits for a form field.
    pub net_worth: String,
    /// The sum of earlier typed bucket targets, which counts while no net
    /// worth is typed.
    pub bucket_sum: String,
    pub notes: String,
    /// Whether deleting it would delete earlier typed targets too.
    pub has_typed_targets: bool,
}

/// One row's figures in one column, in whole dollars. A figure that isn't
/// there is empty.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct MilestoneCell {
    pub target: String,
    pub actual: String,
    /// Actual minus target, always signed.
    pub gap: String,
    /// Allocation's bar, for a class of the next milestone.
    pub gauge: Option<TargetGauge>,
    /// The actual (and so the gap) is an estimate: recorded as one, or
    /// including money placed by the past asset mix (spec 040).
    pub estimated: bool,
    /// The target was recorded as an estimate.
    pub target_estimated: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct MilestoneRow {
    /// Stays the same while the row does, so a field in it keeps its focus.
    pub id: String,
    pub kind: MilestoneRowKind,
    pub label: String,
    /// "50%", or "60% of Equities", from the targets in force today.
    pub share: Option<String>,
    /// One per column.
    pub cells: Vec<MilestoneCell>,
}

/// A figure typed before milestones followed the target allocation.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct EarlierCell {
    pub target: String,
    pub actual: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct EarlierRow {
    pub label: String,
    /// A group's name on a line of its own, without figures.
    pub heading: bool,
    /// One per date.
    pub cells: Vec<EarlierCell>,
}

/// The bucket and rental figures, read only.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct EarlierTargets {
    /// Newest first.
    pub dates: Vec<String>,
    pub rows: Vec<EarlierRow>,
    /// Today's net rental income as typed, or empty.
    pub rent_now: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct MilestonesScreen {
    /// The currency of every amount here (spec 032).
    pub currency: String,
    /// Why there are no amounts, when a rate is missing.
    pub missing_rate: Option<String>,
    /// Whether the allocation tab has a target set in force today.
    pub has_targets: bool,
    /// Newest first.
    pub columns: Vec<MilestoneColumn>,
    /// The classes, then net worth. Empty without milestones.
    pub rows: Vec<MilestoneRow>,
    pub earlier: Option<EarlierTargets>,
}

/// The one milestone being edited.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct MilestoneEdit {
    /// The date it is stored under; empty for a new one.
    pub was: String,
    /// `2027-12-31`.
    pub date: String,
    pub net_worth: String,
    pub notes: String,
    /// The currency the figures were shown in: `CAD` or `USD`.
    pub currency: String,
    /// The net worth field as first shown. Sent back unchanged, the stored
    /// figure and its currency stay.
    pub shown_net_worth: String,
}

/// Whole dollars: `1,234,567`.
pub(super) fn whole(amount: Decimal) -> String {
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

/// Whole dollars with the sign ahead of the `$`: `$5,000`, `-$5,000`.
fn dollars(text: &str) -> String {
    match text.split_at_checked(1) {
        Some((sign @ ("+" | "-"), rest)) => format!("{sign}${rest}"),
        _ => format!("${text}"),
    }
}

/// How far `actual` has got towards `goal`: the share of the step up from
/// `start`, where the milestone before left off (never below zero), and that as
/// words. A first
/// milestone, or one that doesn't go up, has no step, so the words are the
/// amount still to go or over, and the share is of the whole target.
fn towards(
    actual: Decimal,
    at_today: Decimal,
    goal: Decimal,
    start: Option<Decimal>,
    past: bool,
) -> Option<(Decimal, String)> {
    if let Some(start) = start.filter(|s| *s < goal) {
        let share = (at_today - start)
            .checked_div(goal - start)?
            .max(Decimal::ZERO);
        return Some((share, format!("{} of goal", reached(share))));
    }
    let share = actual.checked_div(goal)?;
    let gap = dollars(&whole((actual - goal).abs()));
    let words = if actual > goal {
        format!("{gap} over target")
    } else if actual == goal {
        "Target reached".to_string()
    } else if past {
        format!("{gap} short")
    } else {
        format!("{gap} to go")
    };
    Some((share, words))
}

/// What `goal` adds to where the milestone before it left off: "+$50,000 from
/// Dec 2026".
fn change_from(start: Option<(NaiveDate, Decimal)>, goal: Option<Decimal>) -> String {
    start
        .zip(goal)
        .map(|((from, start), goal)| {
            format!(
                "{} from {}",
                dollars(&signed_whole(goal - start)),
                from.format("%b %Y")
            )
        })
        .unwrap_or_default()
}

/// A figure for a form field: `12500.5`.
fn typed(amount: Option<Decimal>) -> String {
    amount.map_or_else(String::new, |a| a.normalize().to_string())
}

/// Rounds `exact` amounts to whole dollars that add up to `total`. Each is
/// rounded down, and the dollars left over go to the largest amounts.
fn whole_split(total: Decimal, exact: &[Decimal]) -> Vec<Decimal> {
    let mut parts: Vec<Decimal> = exact.iter().map(Decimal::floor).collect();
    let mut left = total - parts.iter().copied().sum::<Decimal>();
    let mut order: Vec<usize> = (0..exact.len()).collect();
    order.sort_by(|a, b| exact[*b].cmp(&exact[*a]));
    for i in order {
        if left < Decimal::ONE {
            break;
        }
        parts[i] += Decimal::ONE;
        left -= Decimal::ONE;
    }
    parts
}

fn share_in(set: &TargetSet, id: AssetClassId) -> Option<Decimal> {
    set.lines
        .iter()
        .find(|l| l.asset_class_id == id)
        .map(|l| l.share.value())
}

/// What each class with a share should hold of `net_worth`, by Allocation's
/// calculation ([`compare_with_targets`]), in whole dollars that add up to the
/// parent's amount and to net worth.
fn class_targets(
    current: &Allocation,
    set: &TargetSet,
    net_worth: Decimal,
) -> HashMap<AssetClassId, Decimal> {
    let mut found = HashMap::new();
    let total = net_worth.round_dp_with_strategy(0, RoundingStrategy::MidpointAwayFromZero);
    // As on Allocation, there is nothing to split unless it is above zero.
    if total <= Decimal::ZERO {
        return found;
    }
    // An allocation of the milestone's net worth with nothing placed yet.
    let wanted = Allocation {
        date: current.date,
        currency: current.currency,
        net_worth: Money::new(total, current.currency),
        rows: Vec::new(),
        classes: current.classes.clone(),
        sources: Vec::new(),
    };
    let exact: HashMap<AssetClassId, Decimal> = compare_with_targets(&wanted, Some(set))
        .lines
        .iter()
        .filter_map(|l| Some((l.class, l.target_amount?.amount)))
        .collect();
    let mut split = |parent: Option<AssetClassId>, total: Decimal| {
        let (ids, amounts): (Vec<AssetClassId>, Vec<Decimal>) = wanted
            .classes
            .iter()
            .filter(|c| c.parent_id == parent)
            .filter_map(|c| Some((c.id, *exact.get(&c.id)?)))
            .unzip();
        let parts = whole_split(total, &amounts);
        found.extend(ids.iter().copied().zip(parts.iter().copied()));
        ids.into_iter().zip(parts).collect::<Vec<_>>()
    };
    for (top, amount) in split(None, total) {
        split(Some(top), amount);
    }
    found
}

/// What there is, by class.
#[derive(Default)]
struct Actuals {
    /// `None` when there is nothing to read the classes from, so a class that
    /// isn't listed is unknown rather than empty.
    classes: Option<HashMap<AllocationClass, Decimal>>,
    net_worth: Option<Decimal>,
    /// The classes whose amount includes money placed by the past mix.
    estimated: HashSet<AllocationClass>,
    /// The date whose exchange rate the amounts were converted at.
    rate_date: NaiveDate,
}

impl Actuals {
    fn of(allocation: &Allocation) -> Self {
        let classes = allocation
            .rows
            .iter()
            .flat_map(|r| std::iter::once(&r.top).chain(&r.children))
            .map(|c| (c.class, c.amount.amount))
            .collect();
        let estimated = allocation
            .rows
            .iter()
            .flat_map(|r| std::iter::once(&r.top).chain(&r.children))
            .filter(|c| c.estimated)
            .map(|c| c.class)
            .collect();
        Actuals {
            classes: Some(classes),
            net_worth: Some(allocation.net_worth.amount),
            estimated,
            rate_date: allocation.date,
        }
    }

    /// The net worth at today's rate, as targets are converted, so a goal is
    /// the same share in either currency.
    fn net_worth_at_today(
        &self,
        ledger: &Ledger,
        currency: Currency,
        today: NaiveDate,
    ) -> Option<Decimal> {
        let shown = self.net_worth?;
        let home = figure_in(
            ledger,
            Money::new(shown, currency),
            Currency::CAD,
            self.rate_date,
            today,
        );
        let now = home
            .and_then(|h| figure_in(ledger, Money::new(h, Currency::CAD), currency, today, today));
        Some(now.unwrap_or(shown))
    }

    fn class(&self, class: AllocationClass) -> Option<Decimal> {
        let found = self.classes.as_ref()?;
        Some(found.get(&class).copied().unwrap_or_default())
    }

    fn holds(&self, class: AllocationClass) -> bool {
        self.class(class).is_some_and(|v| !v.is_zero())
    }
}

/// The figures behind one column.
struct Figures {
    kind: MilestoneKind,
    actuals: Actuals,
    targets: HashMap<AssetClassId, Decimal>,
    goal: Option<Decimal>,
    /// What a passed one recorded by class, shown in place of working it out.
    recorded: Option<BTreeMap<AssetClassId, ClassFigures>>,
}

/// One cell from a target and an actual.
fn cell(
    target: Option<Decimal>,
    actual: Option<Decimal>,
    bar: bool,
    estimated: bool,
) -> MilestoneCell {
    let both = actual.zip(target);
    MilestoneCell {
        target: target.map(whole).unwrap_or_default(),
        actual: actual.map(whole).unwrap_or_default(),
        gap: both.map(|(a, t)| signed_whole(a - t)).unwrap_or_default(),
        gauge: both.filter(|_| bar).map(|(a, t)| gauge(a, t)),
        estimated,
        target_estimated: false,
    }
}

/// A passed milestone's classes come from the last snapshot in the twelve
/// months up to its date, with the past mix filling what is Unclassified
/// (spec 040); its net worth from that, or else from the stored bucket
/// actuals. Also says which.
fn past_actuals(
    ledger: &Ledger,
    set: &GoalSet,
    snapshots: &[NaiveDate],
    currency: Currency,
    today: NaiveDate,
) -> Result<(Actuals, String), Error> {
    let stored = Actuals {
        classes: None,
        net_worth: set
            .buckets
            .values()
            .filter_map(|f| f.actual)
            .reduce(|a, b| a + b),
        estimated: HashSet::new(),
        rate_date: set.date,
    };
    let start = set.date.checked_sub_months(Months::new(12));
    let snapshot = snapshots
        .iter()
        .copied()
        .filter(|d| *d <= set.date && start.is_none_or(|s| *d > s))
        .max();
    let Some(date) = snapshot else {
        return Ok((stored, "No snapshot".to_string()));
    };
    match ledger.allocation_with_past_mix(date, currency, today) {
        Ok(a) => Ok((Actuals::of(&a), format!("Snapshot of {date}"))),
        Err(Error::MissingFxRates { date, pairs }) => Ok((stored, missing_rate_note(&pairs, date))),
        Err(e) => Err(e),
    }
}

/// The share reached as a percentage. Short of the target never reads 100%.
fn reached(ratio: Decimal) -> String {
    let mut percent = (ratio * Decimal::ONE_HUNDRED)
        .round_dp_with_strategy(0, RoundingStrategy::MidpointAwayFromZero);
    if ratio < Decimal::ONE && percent >= Decimal::ONE_HUNDRED {
        percent = Decimal::from(99);
    }
    format!("{}%", percent.normalize())
}

fn counted(n: i64, unit: &str) -> String {
    format!("{n} {unit}{} left", if n == 1 { "" } else { "s" })
}

/// The time from `today` to `date`: days under two months, months under two
/// years, whole years after that.
fn time_left(today: NaiveDate, date: NaiveDate) -> String {
    let days = (date - today).num_days();
    if days <= 0 {
        return "today".to_string();
    }
    if days < 60 {
        return counted(days, "day");
    }
    let mut months = i64::from(date.year() - today.year()) * 12 + i64::from(date.month())
        - i64::from(today.month());
    if date.day() < today.day() {
        months -= 1;
    }
    if months < 24 {
        counted(months, "month")
    } else {
        counted(months / 12, "year")
    }
}

/// Every milestone with its figures in `currency`; `None` when a rate is missing.
fn converted(
    ledger: &Ledger,
    stored: &[GoalSet],
    currency: Currency,
    today: NaiveDate,
) -> Option<Vec<GoalSet>> {
    stored
        .iter()
        .map(|g| g.in_currency(ledger, currency, today))
        .collect()
}

/// The milestones as of `today`, in the dashboard's currency.
pub fn milestones_screen(db: &Db, today: NaiveDate) -> ScreenResult<MilestonesScreen> {
    screen_of(db, today, goal_sets(db)?)
}

/// The screen showing these milestones (oldest first).
fn screen_of(db: &Db, today: NaiveDate, stored: Vec<GoalSet>) -> ScreenResult<MilestonesScreen> {
    let currency = dashboard_currency_code("display_currency", &dashboard_currency(db)?)?;
    let ledger = Ledger::load(db)?;
    let mut screen = MilestonesScreen {
        currency: currency.to_string(),
        missing_rate: None,
        has_targets: db.target_set_in_force(today)?.is_some(),
        columns: Vec::new(),
        rows: Vec::new(),
        earlier: None,
    };
    let rent = rent_now(db)?
        .map(|r| figure_in(&ledger, r, currency, today, today))
        .map_or(Ok(None), |r| r.map(Some).ok_or(()));
    let (Some(sets), Ok(rent)) = (converted(&ledger, &stored, currency, today), rent) else {
        screen.missing_rate = Some(missing_rate_note(&[(Currency::USD, Currency::CAD)], today));
        return Ok(screen);
    };
    screen.earlier = earlier(db, &sets, rent)?;
    if sets.is_empty() {
        return Ok(screen);
    }
    let current = match ledger.allocation(today, currency) {
        Ok(a) => a,
        Err(Error::MissingFxRates { date, pairs }) => {
            screen.missing_rate = Some(missing_rate_note(&pairs, date));
            return Ok(screen);
        }
        Err(e) => return Err(e.into()),
    };
    let classes = &current.classes;
    let now = Actuals::of(&current);
    let force = db.target_set_in_force(today)?;
    let snapshots: Vec<NaiveDate> = db.checkins()?.into_iter().map(|c| c.date).collect();
    let next = sets.iter().map(|g| g.date).filter(|d| *d >= today).min();

    // What each milestone has, before any is measured from the one before it.
    let mut found_sets = Vec::new();
    // Newest first.
    for set in sets.iter().rev() {
        let kind = if set.date < today {
            MilestoneKind::Past
        } else if Some(set.date) == next {
            MilestoneKind::Next
        } else {
            MilestoneKind::Later
        };
        let goal = set.net_worth_goal();
        let recorded =
            (kind == MilestoneKind::Past && !set.classes.is_empty()).then(|| set.classes.clone());
        let (actuals, source, then) = if let Some(recorded) = &recorded {
            let top = |c: &AssetClass| c.parent_id.is_none();
            let actuals = Actuals {
                classes: None,
                net_worth: sum_of(set.buckets.values().filter_map(|f| f.actual)).or_else(|| {
                    sum_of(
                        classes
                            .iter()
                            .filter(|c| top(c))
                            .filter_map(|c| recorded.get(&c.id)?.actual),
                    )
                }),
                estimated: HashSet::new(),
                rate_date: set.date,
            };
            (actuals, String::new(), None)
        } else if kind == MilestoneKind::Past {
            let (actuals, source) = past_actuals(&ledger, set, &snapshots, currency, today)?;
            (actuals, source, db.target_set_in_force(set.date)?)
        } else {
            let actuals = Actuals {
                classes: now.classes.clone(),
                net_worth: now.net_worth,
                estimated: HashSet::new(),
                rate_date: today,
            };
            (actuals, String::new(), force.clone())
        };
        found_sets.push((set, kind, goal, recorded, actuals, source, then));
    }
    // A passed milestone leaves off at what it reached, or else at its target;
    // one still to come can only be its target.
    let left_off: Vec<Option<(NaiveDate, Decimal)>> = found_sets
        .iter()
        .map(|(set, kind, goal, _, actuals, ..)| {
            let reached = (*kind == MilestoneKind::Past)
                .then(|| actuals.net_worth_at_today(&ledger, currency, today))
                .flatten();
            Some((set.date, reached.or(*goal)?))
        })
        .collect();

    let mut figures: Vec<Figures> = Vec::new();
    for (i, (set, kind, goal, recorded, actuals, source, then)) in
        found_sets.into_iter().enumerate()
    {
        let start = left_off.get(i + 1).copied().flatten();
        let found = actuals
            .net_worth
            .zip(goal.filter(|g| *g > Decimal::ZERO))
            .and_then(|(a, g)| {
                let at_today = actuals.net_worth_at_today(&ledger, currency, today)?;
                let past = kind == MilestoneKind::Past;
                towards(a, at_today, g, start.map(|(_, s)| s), past)
            });
        let (ratio, words) = found.unzip();
        let headline = if kind == MilestoneKind::Past {
            words.unwrap_or_else(|| {
                if source.is_empty() {
                    "Nothing to compare".to_string()
                } else {
                    source.clone()
                }
            })
        } else {
            let left = time_left(today, set.date);
            words.map_or_else(|| left.clone(), |w| format!("{w} · {left}"))
        };
        let progress = ratio.map(|r| r.clamp(Decimal::ZERO, Decimal::ONE).normalize().to_string());
        let targets = goal
            .zip(then)
            .map(|(g, t)| class_targets(&current, &t, g))
            .unwrap_or_default();
        screen.columns.push(MilestoneColumn {
            date: set.date.to_string(),
            kind,
            target: goal.map(|g| dollars(&whole(g))).unwrap_or_default(),
            change: change_from(start, goal),
            headline,
            progress,
            source,
            net_worth: typed(set.net_worth_target),
            bucket_sum: typed(set.bucket_target_sum()),
            notes: set.notes.clone().unwrap_or_default(),
            has_typed_targets: !set.classes.is_empty()
                || set
                    .buckets
                    .values()
                    .any(|f| f.target.is_some() || f.actual.is_some())
                || set.rent_target.is_some()
                || set.rent_actual.is_some(),
        });
        figures.push(Figures {
            kind,
            actuals,
            targets,
            goal,
            recorded,
        });
    }

    let shown = |id: Option<AssetClassId>, class: AllocationClass| {
        figures.iter().any(|f| {
            f.actuals.holds(class)
                || id.is_some_and(|id| {
                    f.targets.contains_key(&id)
                        || f.recorded.as_ref().is_some_and(|r| r.contains_key(&id))
                })
        })
    };
    let row = |kind, class: AllocationClass, id: Option<AssetClassId>, share: Option<String>| {
        MilestoneRow {
            id: format!("{class:?}"),
            kind,
            label: class_name(classes, class),
            share,
            cells: figures
                .iter()
                .map(|f| match &f.recorded {
                    Some(r) => {
                        let found = id.and_then(|id| r.get(&id).copied()).unwrap_or_default();
                        MilestoneCell {
                            target_estimated: found.estimated,
                            ..cell(found.target, found.actual, false, found.estimated)
                        }
                    }
                    None => cell(
                        id.and_then(|id| f.targets.get(&id).copied()),
                        f.actuals.class(class),
                        f.kind == MilestoneKind::Next,
                        f.actuals.estimated.contains(&class),
                    ),
                })
                .collect(),
        }
    };
    let share_of = |id: AssetClassId| {
        force
            .as_ref()
            .and_then(|s| share_in(s, id))
            .map(|s| format!("{}%", percent_of_fraction(s)))
    };
    for top in classes.iter().filter(|c| c.parent_id.is_none()) {
        let top_class = AllocationClass::Class(top.id);
        let kids: Vec<&AssetClass> = classes
            .iter()
            .filter(|c| c.parent_id == Some(top.id))
            .filter(|c| shown(Some(c.id), AllocationClass::Class(c.id)))
            .collect();
        let not_split = AllocationClass::NotSplit(top.id);
        let loose = shown(None, not_split);
        if !shown(Some(top.id), top_class) && kids.is_empty() && !loose {
            continue;
        }
        // "(not split)" with no class beside it only repeats the parent.
        let split = !kids.is_empty();
        screen.rows.push(row(
            MilestoneRowKind::Class,
            top_class,
            Some(top.id),
            share_of(top.id),
        ));
        for kid in kids {
            let share = share_of(kid.id).map(|s| format!("{s} of {}", top.name));
            screen.rows.push(row(
                MilestoneRowKind::Part,
                AllocationClass::Class(kid.id),
                Some(kid.id),
                share,
            ));
        }
        if loose && split {
            screen
                .rows
                .push(row(MilestoneRowKind::Part, not_split, None, None));
        }
    }
    if shown(None, AllocationClass::Unclassified) {
        screen.rows.push(row(
            MilestoneRowKind::Unclassified,
            AllocationClass::Unclassified,
            None,
            None,
        ));
    }
    screen.rows.push(MilestoneRow {
        id: "net_worth".to_string(),
        kind: MilestoneRowKind::NetWorth,
        label: "Net worth".to_string(),
        share: None,
        cells: figures
            .iter()
            .map(|f| MilestoneCell {
                target: f.goal.map(whole).unwrap_or_default(),
                actual: f.actuals.net_worth.map(whole).unwrap_or_default(),
                gap: f
                    .actuals
                    .net_worth
                    .zip(f.goal)
                    .map(|(a, g)| signed_whole(a - g))
                    .unwrap_or_default(),
                gauge: None,
                // The mix never changes net worth.
                estimated: false,
                target_estimated: false,
            })
            .collect(),
    });
    Ok(screen)
}

/// The bucket and rental figures typed earlier, or `None` when there are none.
fn earlier(
    db: &Db,
    sets: &[GoalSet],
    rent: Option<Decimal>,
) -> ScreenResult<Option<EarlierTargets>> {
    let typed_in = |g: &GoalSet| {
        g.rent_target.is_some()
            || g.rent_actual.is_some()
            || g.buckets
                .values()
                .any(|f| f.target.is_some() || f.actual.is_some())
    };
    let with: Vec<&GoalSet> = sets.iter().rev().filter(|g| typed_in(g)).collect();
    if with.is_empty() && rent.is_none() {
        return Ok(None);
    }
    let cell = |target: Option<Decimal>, actual: Option<Decimal>| EarlierCell {
        target: target.map(whole).unwrap_or_default(),
        actual: actual.map(whole).unwrap_or_default(),
    };
    let mut rows = Vec::new();
    let mut group = String::new();
    for b in buckets(db)? {
        let cells: Vec<EarlierCell> = with
            .iter()
            .map(|g| cell(g.get(Slot::Target(b.id)), g.get(Slot::Actual(b.id))))
            .collect();
        if cells.iter().all(|c| *c == EarlierCell::default()) {
            continue;
        }
        if !b.group.is_empty() && !b.group.eq_ignore_ascii_case(&group) {
            rows.push(EarlierRow {
                label: b.group.clone(),
                heading: true,
                cells: Vec::new(),
            });
        }
        group = b.group.clone();
        rows.push(EarlierRow {
            label: b.name,
            heading: false,
            cells,
        });
    }
    let rents: Vec<EarlierCell> = with
        .iter()
        .map(|g| cell(g.rent_target, g.rent_actual))
        .collect();
    if rents.iter().any(|c| *c != EarlierCell::default()) {
        rows.push(EarlierRow {
            label: "Net rental income".to_string(),
            heading: false,
            cells: rents,
        });
    }
    Ok(Some(EarlierTargets {
        dates: with.iter().map(|g| g.date.to_string()).collect(),
        rows,
        rent_now: rent.map(whole).unwrap_or_default(),
    }))
}

/// A typed net worth, or `None` when empty. A pasted `$` is allowed.
fn net_worth_typed(field: &str, text: &str) -> ScreenResult<Option<Decimal>> {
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

fn date_field(field: &str, text: &str) -> ScreenResult<NaiveDate> {
    text.trim()
        .parse::<NaiveDate>()
        .ok()
        .filter(|d| (1900..=2200).contains(&d.year()))
        .ok_or_else(|| ScreenError::field(field, "enter a date such as 2027-12-31"))
}

/// An edit read and checked against what is stored.
struct Edited {
    stored: Vec<GoalSet>,
    was: Option<NaiveDate>,
    /// The milestone as it would be saved.
    set: GoalSet,
    /// What it had for a net worth before.
    had_goal: bool,
}

fn read_edit(db: &Db, edit: &MilestoneEdit) -> ScreenResult<Edited> {
    let currency = dashboard_currency_code("currency", &edit.currency)?;
    let stored = goal_sets(db)?;
    let date = date_field("date", &edit.date)?;
    let was = match edit.was.as_str() {
        "" => None,
        text => Some(date_field("date", text)?),
    };
    if Some(date) != was && stored.iter().any(|g| g.date == date) {
        return Err(ScreenError::field(
            "date",
            format!("there is already a milestone for {date}"),
        ));
    }
    // Start from what is stored, so figures not shown are kept.
    let old = was.and_then(|w| stored.iter().find(|g| g.date == w));
    let had_goal = old.is_some_and(|g| g.net_worth_goal().is_some());
    let mut set = old.cloned().unwrap_or_else(|| GoalSet::new(date));
    set.date = date;
    let value = net_worth_typed("net_worth", &edit.net_worth)?;
    let shown = net_worth_typed("net_worth", &edit.shown_net_worth)
        .ok()
        .flatten();
    if old.is_none() || value != shown {
        set.set(Slot::NetWorth, value, currency == Currency::USD);
    }
    set.notes = Some(edit.notes.trim().to_string()).filter(|n| !n.is_empty());
    Ok(Edited {
        stored,
        was,
        set,
        had_goal,
    })
}

/// The screen as it would be after saving `edit`, without writing: what the
/// table shows while it is being typed in.
pub fn preview_milestone(
    db: &Db,
    edit: &MilestoneEdit,
    today: NaiveDate,
) -> ScreenResult<MilestonesScreen> {
    let Edited {
        stored: mut sets,
        was,
        set,
        ..
    } = read_edit(db, edit)?;
    sets.retain(|g| Some(g.date) != was && g.date != set.date);
    sets.push(set);
    sets.sort_by_key(|g| g.date);
    screen_of(db, today, sets)
}

/// Saves one milestone in one write. A changed net worth is stored in the
/// currency the table showed.
pub fn save_milestone(db: &mut Db, edit: &MilestoneEdit) -> ScreenResult<()> {
    let Edited {
        was, set, had_goal, ..
    } = read_edit(db, edit)?;
    if set.net_worth_goal().is_none() && (was.is_none() || had_goal) {
        return Err(ScreenError::field("net_worth", "enter a net worth"));
    }
    db.write(|w| {
        if let Some(was) = was {
            w.move_goal_set(was, set.date)?;
        }
        w.save_goal_set(&set)
    })?;
    Ok(())
}

/// Deletes a milestone, with any figures typed for its date.
pub fn delete_milestone(db: &mut Db, date: &str) -> ScreenResult<()> {
    let date = date_field("date", date)?;
    db.write(|w| w.delete_goal_set(date))?;
    Ok(())
}

//! The Retirement screen (spec 031): the levels and how far each is covered,
//! what today's money pays a year four ways, the sources behind it, and the
//! pensions and other income paid on top (spec 043).

use std::collections::{HashMap, HashSet};

use chrono::{Datelike, NaiveDate};
use rust_decimal::{Decimal, RoundingStrategy};
use serde::{Deserialize, Serialize};

use super::milestones::whole;
use super::projection::year_field;
use super::*;
use crate::calc::Ledger;
use crate::db::Db;
use crate::error::Error;
use crate::goals::figure_in;
use crate::ids::{
    AccountId, AssetClassId, RetirementIncomeId, RetirementLevelId, RetirementSourceId,
};
use crate::retirement::{
    Level, Source, SourceKind, Standing, Way, class_sources, desired_income, home_accounts, levels,
    moved_classes, sources, standing,
};
use crate::retirement_incomes::{Income, incomes, inflation};
use crate::store::Queries;

const WAY_NAMES: [&str; 4] = [
    "Cash income only",
    "+ Investments",
    "+ Real Estate",
    "+ Primary Residence",
];

/// A level's status words, by the first way that covers it.
const STATUSES: [&str; 5] = [
    "Cash Only",
    "RE Bonus",
    "With Real Estate",
    "With Residence",
    "Not Started",
];

/// How far one way of counting pays a level.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct WayProgress {
    /// The status a level gets when this is the first way to pay it.
    pub name: String,
    /// Whole percent, from 0 to 100, rounded down.
    pub pct: String,
}

/// One level card.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct LevelCard {
    pub id: String,
    pub name: String,
    /// Whole dollars.
    pub income: String,
    pub monthly: Option<String>,
    /// The typed values, for the form.
    pub form: LevelInput,
    /// `None` without amounts to judge by.
    pub status: Option<String>,
    /// 0 (cash only) to 4 (not started), for its colour.
    pub rank: u8,
    /// One per way; empty without sources or amounts.
    pub progress: Vec<WayProgress>,
}

/// A level's fields, as typed. An empty ID adds a level.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct LevelInput {
    pub id: String,
    pub name: String,
    pub income: String,
    pub monthly: String,
}

/// A pension or other income's fields, as typed. An empty ID adds one.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct IncomeInput {
    pub id: String,
    pub name: String,
    pub amount: String,
    /// The currency of `amount`.
    pub currency: String,
    pub start_age: String,
    /// Empty for an income that doesn't stop.
    pub end_age: String,
    pub indexed: bool,
}

/// One pension or other income in the table.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct IncomeRow {
    pub id: String,
    pub name: String,
    /// In the currency it was typed in.
    pub amount: String,
    pub start_age: u32,
    pub end_age: Option<u32>,
    pub indexed: bool,
    /// What it counts as in the age shown, in today's money and the screen's
    /// currency. `None` when it isn't being paid then.
    pub counts: Option<String>,
    pub form: IncomeInput,
}

/// One bar of "What your money pays a year".
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct PayStep {
    pub name: String,
    /// Which rates on which sources make it up.
    pub detail: String,
    pub total: String,
    /// What it adds to the step before; empty for the first.
    pub added: String,
    /// Widths on the chart's axis, as percents. Both include the other
    /// income, which is the first `extra_pct` of the bar.
    pub extra_pct: String,
    pub before_pct: String,
    pub total_pct: String,
    /// The net worth the desired income needs, and the share of the pay it
    /// would use.
    pub required: Option<String>,
    pub used: Option<String>,
}

/// A level's line on the chart.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct LevelMark {
    pub name: String,
    pub amount: String,
    pub pct: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct Milestone {
    pub name: String,
    pub required: String,
    /// How far net worth is toward it, as a percent, at most 100.
    pub pct: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct SourceRow {
    pub id: String,
    pub name: String,
    pub note: String,
    pub kind: SourceKind,
    pub value: String,
    /// The value beside the largest source's, as a percent.
    pub bar_pct: String,
    /// Percents, as typed.
    pub total_rate: String,
    pub cash_rate: String,
    /// Which of the four ways count it.
    pub counted: Vec<bool>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct PlacedClass {
    pub id: String,
    pub name: String,
    /// The class it is under, for a second-level class. One in no source of
    /// its own counts with it.
    pub parent: Option<String>,
    /// Empty for no source of its own.
    pub source_id: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct HomeChoice {
    pub id: String,
    pub name: String,
    pub is_home: bool,
}

/// What the money would pay if the owner retired today without selling the
/// home: the "+ Real Estate" way.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct CurrentIncome {
    pub yearly: String,
    /// A twelfth of the year, before tax.
    pub monthly: String,
    /// What cash income alone pays a year.
    pub cash: String,
    /// The part from the sources, and the part from pensions and other
    /// income when there is some.
    pub savings: String,
    pub pensions: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct RetirementScreen {
    /// The currency of every amount here (spec 032).
    pub currency: String,
    /// Why there are no amounts, when a rate is missing.
    pub missing_rate: Option<String>,
    pub levels: Vec<LevelCard>,
    /// None without sources or amounts.
    pub current: Option<CurrentIncome>,
    /// Empty without sources.
    pub steps: Vec<PayStep>,
    pub marks: Vec<LevelMark>,
    /// As typed, with separators.
    pub desired_income: String,
    pub milestones: Vec<Milestone>,
    /// What to say when there is no milestone.
    pub milestone_note: String,
    pub net_worth: Option<String>,
    pub sources: Vec<SourceRow>,
    /// Net worth in no source, when there is some.
    pub unplaced: Option<String>,
    /// The asset classes, each top one followed by those under it.
    pub classes: Vec<PlacedClass>,
    /// Classes whose money counts differently since sources are made of
    /// classes (spec 037), until the sources are saved.
    pub moved: Vec<String>,
    /// Accounts that can be the home: those with a balance of their own.
    pub accounts: Vec<HomeChoice>,
    /// Pensions and other income, earliest start first.
    pub incomes: Vec<IncomeRow>,
    /// What they count as together; `None` without one or without amounts.
    pub income_total: Option<String>,
    /// The later ages at which what is paid changes.
    pub ages: Vec<u32>,
    /// The one of `ages` shown; `None` is today.
    pub age: Option<u32>,
    /// The year of birth as saved (shared with the projection), or empty.
    pub birth_year: String,
    /// Inflation a year as a percent.
    pub inflation: String,
}

/// A source's fields, as typed.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct SourceForm {
    /// Empty for a new source.
    pub id: String,
    /// What `ClassPlace` calls it: the ID, or any text unique in the form.
    pub key: String,
    pub name: String,
    pub note: String,
    pub kind: Option<SourceKind>,
    pub total_rate: String,
    pub cash_rate: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct ClassPlace {
    pub class_id: String,
    /// A source's key; empty for none.
    pub source: String,
}

/// The whole Sources form, saved in one write. Sources left out are deleted.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct SourcesEdit {
    pub sources: Vec<SourceForm>,
    pub classes: Vec<ClassPlace>,
    /// The accounts that are the home.
    pub home: Vec<String>,
}

fn round(value: Decimal, places: u32) -> Decimal {
    value.round_dp_with_strategy(places, RoundingStrategy::MidpointAwayFromZero)
}

/// `part` of `whole` as a percent with two decimals, from 0 to 100.
fn pct(part: Decimal, whole: Decimal) -> String {
    if whole <= Decimal::ZERO {
        return "0".to_string();
    }
    let share = part
        .checked_div(whole)
        .map_or(Decimal::ONE, |s| s.clamp(Decimal::ZERO, Decimal::ONE));
    round(share * Decimal::ONE_HUNDRED, 2)
        .normalize()
        .to_string()
}

/// `pays` as a whole percent of `income`, from 0 to 100. Rounded down, so
/// only a level paid in full shows 100.
fn progress(pays: Decimal, income: Decimal) -> String {
    pays.max(Decimal::ZERO)
        .checked_mul(Decimal::ONE_HUNDRED)
        .and_then(|p| p.checked_div(income))
        .map_or(Decimal::ONE_HUNDRED, |p| p.min(Decimal::ONE_HUNDRED))
        .floor()
        .normalize()
        .to_string()
}

/// `$1.25M`, `$500k`, `$950`.
fn short(value: Decimal) -> String {
    let thousand = Decimal::ONE_THOUSAND;
    let million = thousand * thousand;
    let sign = if value < Decimal::ZERO { "-" } else { "" };
    let value = value.abs();
    if value >= million - Decimal::from(500) {
        format!("{sign}${}M", round(value / million, 2).normalize())
    } else if value >= thousand {
        format!("{sign}${}k", round(value / thousand, 0).normalize())
    } else {
        format!("{sign}${}", round(value, 0).normalize())
    }
}

fn dollars(value: Decimal) -> String {
    let text = whole(value);
    match text.strip_prefix('-') {
        Some(rest) => format!("-${rest}"),
        None => format!("${text}"),
    }
}

/// "A", "A and B", "A, B and C".
fn and_list(names: &[&str]) -> String {
    match names {
        [] => String::new(),
        [one] => (*one).to_string(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    }
}

/// "4% on A and B ($700k), 5% on C ($100k)": the sources with a rate and a
/// value, those sharing a rate together.
fn made_of<'a>(
    of: impl Iterator<Item = &'a Source>,
    now: &Standing,
    rate: fn(&Source) -> Decimal,
) -> String {
    let mut groups: Vec<(Decimal, Vec<&str>, Decimal)> = Vec::new();
    for s in of {
        let (rate, value) = (rate(s), now.value(s.id));
        if rate.is_zero() || value <= Decimal::ZERO {
            continue;
        }
        match groups.iter_mut().find(|(r, _, _)| *r == rate) {
            Some((_, names, sum)) => {
                names.push(&s.name);
                *sum += value;
            }
            None => groups.push((rate, vec![&s.name], value)),
        }
    }
    groups
        .iter()
        .map(|(rate, names, sum)| {
            format!(
                "{}% on {} ({})",
                percent_of_fraction(*rate),
                and_list(names),
                short(*sum)
            )
        })
        .collect::<Vec<_>>()
        .join(", ")
}

fn detail(way: Way, list: &[Source], now: &Standing) -> String {
    let of_kind = |kind: SourceKind| list.iter().filter(move |s| s.kind == kind);
    let text = match way {
        Way::CashIncome => made_of(
            list.iter().filter(|s| s.kind != SourceKind::Residence),
            now,
            |s| s.cash_rate,
        ),
        Way::Investments => {
            let mut text = made_of(of_kind(SourceKind::Investment), now, |s| s.total_rate);
            if !text.is_empty() {
                text.push_str(" in place of their cash income.");
                if of_kind(SourceKind::RealEstate).any(|s| !s.cash_rate.is_zero()) {
                    text.push_str(" No rent counted.");
                }
            }
            text
        }
        Way::RealEstate => {
            let mut text = made_of(of_kind(SourceKind::RealEstate), now, |s| s.total_rate);
            let paid: Vec<String> = of_kind(SourceKind::RealEstate)
                .filter(|s| !s.cash_rate.is_zero() && s.cash_rate < s.total_rate)
                .map(|s| format!("{}%", percent_of_fraction(s.cash_rate)))
                .collect();
            if let ([one], false) = (paid.as_slice(), text.is_empty()) {
                text.push_str(&format!("; {one} of that is paid out as cash."));
            }
            text
        }
        Way::Residence => {
            let mut text = made_of(of_kind(SourceKind::Residence), now, |s| s.total_rate);
            if !text.is_empty() {
                text = format!("Sell the home and invest it: {text}");
            }
            text
        }
    };
    if text.is_empty() {
        match way {
            Way::Residence => "No home picked.".to_string(),
            Way::RealEstate => "Nothing in real estate with a rate.".to_string(),
            _ => "No source with a rate.".to_string(),
        }
    } else {
        text
    }
}

/// A level with its figures in `currency`, or as they are typed when a rate
/// is missing. The second value says whether a rate was missing.
fn level_in(ledger: &Ledger, l: &Level, currency: Currency, today: NaiveDate) -> (Level, bool) {
    let mut missing = false;
    let mut shown = |figure: Money| {
        let amount = figure_in(ledger, figure, currency, today, today).unwrap_or_else(|| {
            missing = true;
            figure.amount
        });
        Money::new(amount, currency)
    };
    let level = Level {
        income: shown(l.income),
        monthly: l.monthly.map(&mut shown),
        ..l.clone()
    };
    (level, missing)
}

fn level_card(l: &Level, rank: Option<usize>) -> LevelCard {
    let typed = |d: Decimal| d.normalize().to_string();
    LevelCard {
        id: l.id.to_string(),
        name: l.name.clone(),
        income: dollars(l.income.amount),
        monthly: l.monthly.map(|m| dollars(m.amount)),
        form: LevelInput {
            id: l.id.to_string(),
            name: l.name.clone(),
            income: typed(l.income.amount),
            monthly: l.monthly.map(|m| typed(m.amount)).unwrap_or_default(),
        },
        status: rank.map(|r| STATUSES[r].to_string()),
        rank: rank.map_or(4, |r| r as u8),
        progress: Vec::new(),
    }
}

fn placed_classes(
    db: &Db,
    placed: &HashMap<AssetClassId, RetirementSourceId>,
) -> ScreenResult<Vec<PlacedClass>> {
    let all = db.asset_classes()?;
    let row = |c: &crate::model::AssetClass, parent: Option<&str>| PlacedClass {
        id: c.id.to_string(),
        name: c.name.clone(),
        parent: parent.map(str::to_string),
        source_id: placed
            .get(&c.id)
            .map(ToString::to_string)
            .unwrap_or_default(),
    };
    let mut list = Vec::new();
    for top in all.iter().filter(|c| c.parent_id.is_none()) {
        list.push(row(top, None));
        list.extend(
            all.iter()
                .filter(|c| c.parent_id == Some(top.id))
                .map(|c| row(c, Some(&top.name))),
        );
    }
    Ok(list)
}

fn birth_year(db: &Db) -> ScreenResult<String> {
    Ok(db.setting("projection_birth_year")?.unwrap_or_default())
}

/// The age reached this year, as the projection counts it.
fn age_now(birth_year: &str, today: NaiveDate) -> Option<u32> {
    let born: i32 = birth_year.parse().ok()?;
    u32::try_from(today.year() - born).ok()
}

/// An amount with its currency said when it isn't the screen's.
fn own_amount(amount: Money, shown_in: Currency) -> String {
    let text = dollars(amount.amount);
    match amount.currency {
        c if c == shown_in => text,
        Currency::USD => format!("US{text}"),
        _ => format!("C{text}"),
    }
}

fn income_row(i: &Income, shown_in: Currency, counts: Option<Decimal>) -> IncomeRow {
    IncomeRow {
        id: i.id.to_string(),
        name: i.name.clone(),
        amount: own_amount(i.amount, shown_in),
        start_age: i.start_age,
        end_age: i.end_age,
        indexed: i.indexed,
        counts: counts.map(dollars),
        form: IncomeInput {
            id: i.id.to_string(),
            name: i.name.clone(),
            amount: i.amount.amount.normalize().to_string(),
            currency: i.amount.currency.to_string(),
            start_age: i.start_age.to_string(),
            end_age: i.end_age.map(|a| a.to_string()).unwrap_or_default(),
            indexed: i.indexed,
        },
    }
}

/// The Retirement screen as of `today`.
pub fn retirement_screen(db: &Db, today: NaiveDate) -> ScreenResult<RetirementScreen> {
    retirement_screen_at(db, today, None)
}

/// The Retirement screen with the pensions and other income paid at `age`
/// (spec 043), or today's when `age` is `None` or not one of the screen's
/// `ages`. What the money pays is today's either way.
pub fn retirement_screen_at(
    db: &Db,
    today: NaiveDate,
    age: Option<u32>,
) -> ScreenResult<RetirementScreen> {
    let list = sources(db)?;
    let currency = dashboard_currency_code("display_currency", &dashboard_currency(db)?)?;
    let placed = class_sources(db)?;
    let at_home = home_accounts(db)?;
    let ledger = Ledger::load(db)?;
    let mut unconverted = false;
    let mut all_levels: Vec<Level> = levels(db)?
        .iter()
        .map(|l| {
            let (level, missing) = level_in(&ledger, l, currency, today);
            unconverted |= missing;
            level
        })
        .collect();
    all_levels.sort_by(|a, b| (a.income.amount, &a.name).cmp(&(b.income.amount, &b.name)));
    let desired = desired_income(db)?.map(|figure| {
        figure_in(&ledger, figure, currency, today, today).unwrap_or_else(|| {
            unconverted = true;
            figure.amount
        })
    });
    let income_list = incomes(db)?;
    let inflation_rate = inflation(db)?;
    let born = birth_year(db)?;
    let current_age = age_now(&born, today);
    let mut ages: Vec<u32> = income_list
        .iter()
        .flat_map(|i| [Some(i.start_age), i.end_age])
        .flatten()
        .filter(|a| current_age.is_some_and(|now| *a > now))
        .collect();
    ages.sort_unstable();
    ages.dedup();
    let age = age.filter(|a| ages.contains(a));
    // What each income counts as at the age shown.
    let counted: Vec<Option<Decimal>> = income_list
        .iter()
        .map(|i| {
            let at = age.or(current_age)?;
            if !i.paid_at(at) {
                return None;
            }
            // Unrounded: only the total paid is rounded.
            let amount = match ledger.convert(today, i.amount, currency) {
                _ if i.amount.currency == currency => i.amount.amount,
                Some(converted) => converted.amount,
                None => {
                    unconverted = true;
                    i.amount.amount
                }
            };
            let years = at.saturating_sub(current_age.unwrap_or(at));
            Some(i.todays_value(amount, years, inflation_rate))
        })
        .collect();
    let extra: Decimal = counted.iter().flatten().copied().sum();
    let mut screen = RetirementScreen {
        incomes: income_list
            .iter()
            .zip(&counted)
            .map(|(i, c)| income_row(i, currency, *c))
            .collect(),
        income_total: None,
        ages,
        age,
        birth_year: born,
        inflation: percent_of_fraction(inflation_rate),

        currency: currency.to_string(),
        missing_rate: None,
        levels: all_levels.iter().map(|l| level_card(l, None)).collect(),
        current: None,
        steps: Vec::new(),
        marks: Vec::new(),
        desired_income: desired.map(whole).unwrap_or_default(),
        milestones: Vec::new(),
        milestone_note: String::new(),
        net_worth: None,
        sources: Vec::new(),
        unplaced: None,
        classes: placed_classes(db, &placed)?,
        moved: moved_classes(db)?,
        accounts: db
            .accounts()?
            .into_iter()
            .filter(|a| {
                at_home.contains(&a.id)
                    || (a.closed_on.is_none() && ledger.holds_beside_cash(a.id, today).is_none())
            })
            .map(|a| HomeChoice {
                id: a.id.to_string(),
                name: a.name,
                is_home: at_home.contains(&a.id),
            })
            .collect(),
    };
    if unconverted {
        screen.missing_rate = Some(missing_rate_note(&[(Currency::USD, Currency::CAD)], today));
        screen.sources = source_rows(&list, None);
        screen.incomes.iter_mut().for_each(|r| r.counts = None);
        return Ok(screen);
    }
    let mut now = match standing(db, &ledger, &list, today, currency) {
        Ok(now) => now,
        Err(Error::MissingFxRates { date, pairs }) => {
            screen.missing_rate = Some(missing_rate_note(&pairs, date));
            screen.sources = source_rows(&list, None);
            screen.incomes.iter_mut().for_each(|r| r.counts = None);
            return Ok(screen);
        }
        Err(e) => return Err(e.into()),
    };
    now.extra = extra;
    // Whether there is anything that pays.
    let paying = !list.is_empty() || !income_list.is_empty();
    screen.income_total = (!income_list.is_empty()).then(|| dollars(extra));
    let net_worth = now.valuation.net_worth.amount;
    screen.net_worth = Some(dollars(net_worth));
    screen.unplaced = (!round(now.unplaced, 0).is_zero()).then(|| dollars(now.unplaced));
    screen.sources = source_rows(&list, Some(&now));
    if paying {
        screen.levels = all_levels
            .iter()
            .map(|l| {
                let rank = now
                    .covers(&list, l.income.amount)
                    .map_or(4, |way| way as usize);
                LevelCard {
                    progress: Way::ALL
                        .iter()
                        .zip(STATUSES)
                        .map(|(way, name)| WayProgress {
                            name: name.to_string(),
                            pct: progress(now.pays(&list, *way), l.income.amount),
                        })
                        .collect(),
                    ..level_card(l, Some(rank))
                }
            })
            .collect();
    }

    let pays: Vec<Decimal> = Way::ALL.iter().map(|w| now.pays(&list, *w)).collect();
    let highest = all_levels
        .iter()
        .map(|l| l.income.amount)
        .chain(pays.iter().copied())
        .max()
        .unwrap_or_default();
    // Room at the right for the last label.
    let axis = highest * Decimal::new(106, 2);
    screen.marks = all_levels
        .iter()
        .map(|l| LevelMark {
            name: l.name.clone(),
            amount: short(l.income.amount),
            pct: pct(l.income.amount, axis),
        })
        .collect();
    if paying {
        let yearly = now.pays(&list, Way::RealEstate);
        screen.current = Some(CurrentIncome {
            savings: dollars(now.from_sources(&list, Way::RealEstate)),
            pensions: (!extra.is_zero()).then(|| dollars(extra)),
            yearly: dollars(yearly),
            monthly: dollars(yearly / Decimal::from(12)),
            cash: dollars(now.pays(&list, Way::CashIncome)),
        });
        let mut before = extra;
        for (i, way) in Way::ALL.into_iter().enumerate() {
            let total = pays[i];
            let required = desired.and_then(|d| now.required(&list, way, d));
            screen.steps.push(PayStep {
                name: WAY_NAMES[i].to_string(),
                detail: match (i, extra.is_zero()) {
                    (0, false) => format!(
                        "Pensions and other income {}. {}",
                        short(extra),
                        detail(way, &list, &now)
                    ),
                    _ => detail(way, &list, &now),
                },
                total: dollars(total),
                added: if i == 0 && extra.is_zero() {
                    String::new()
                } else if i == 0 {
                    format!("+{} pensions, +{}", dollars(extra), dollars(total - extra))
                } else if total < before {
                    format!("-{}", dollars(before - total))
                } else {
                    format!("+{}", dollars(total - before))
                },
                extra_pct: pct(extra, axis),
                before_pct: pct(before.min(total), axis),
                total_pct: pct(total, axis),
                required: required.map(short),
                used: required
                    .and(desired)
                    .map(|d| format!("{:.2}%", round(d / total * Decimal::ONE_HUNDRED, 2))),
            });
            before = total;
        }
    }

    // The next level out of reach altogether, and the next that cash income
    // alone doesn't pay.
    let next = |way: Way, beyond: &dyn Fn(&Level) -> bool, suffix: &str| {
        let level = all_levels.iter().find(|l| beyond(l))?;
        let required = now.required(&list, way, level.income.amount)?;
        Some(Milestone {
            name: format!("{}{suffix}", level.name),
            required: short(required),
            pct: pct(net_worth, required),
        })
    };
    if paying {
        screen.milestones = [
            next(
                Way::Residence,
                &|l| now.covers(&list, l.income.amount).is_none(),
                "",
            ),
            next(
                Way::CashIncome,
                &|l| now.pays(&list, Way::CashIncome) < l.income.amount,
                " - Cash Only",
            ),
        ]
        .into_iter()
        .flatten()
        .collect();
    }
    if screen.milestones.is_empty() {
        let cash = now.pays(&list, Way::CashIncome);
        screen.milestone_note = if all_levels.is_empty() {
            "No levels yet."
        } else if all_levels.iter().all(|l| l.income.amount <= cash) {
            "Nothing left to reach."
        } else if extra.is_zero() {
            "No source pays anything yet."
        } else {
            "Your sources pay nothing yet."
        }
        .to_string();
    }
    Ok(screen)
}

fn source_rows(list: &[Source], now: Option<&Standing>) -> Vec<SourceRow> {
    let value = |s: &Source| now.map_or(Decimal::ZERO, |n| n.value(s.id));
    let largest = list.iter().map(value).max().unwrap_or_default();
    list.iter()
        .map(|s| SourceRow {
            id: s.id.to_string(),
            name: s.name.clone(),
            note: s.note.clone().unwrap_or_default(),
            kind: s.kind,
            value: now.map_or_else(String::new, |_| dollars(value(s))),
            bar_pct: pct(value(s), largest),
            total_rate: percent_of_fraction(s.total_rate),
            cash_rate: percent_of_fraction(s.cash_rate),
            counted: Way::ALL.iter().map(|w| w.counts(s.kind)).collect(),
        })
        .collect()
}

/// A typed amount, with `$` and separators allowed; empty is `None`.
pub(super) fn money_field(field: &str, text: &str) -> ScreenResult<Option<Decimal>> {
    optional_amount(field, &text.trim().replacen('$', "", 1))
}

/// A typed rate as a fraction; empty counts as zero.
fn rate_field(field: &str, text: &str) -> ScreenResult<Decimal> {
    let text = text.trim().trim_end_matches('%');
    let Some(percent) = optional_amount(field, text)? else {
        return Ok(Decimal::ZERO);
    };
    if percent < Decimal::ZERO || percent > Decimal::ONE_HUNDRED || percent.normalize().scale() > 2
    {
        return Err(ScreenError::field(
            field,
            "use a percent from 0 to 100, with at most two decimals",
        ));
    }
    Ok(percent / Decimal::ONE_HUNDRED)
}

/// What to store for a typed field: the stored figure when the text is what
/// the screen showed, else the new amount in the screen's currency.
pub(super) fn kept(
    typed: Option<Decimal>,
    shown: Option<Decimal>,
    stored: Option<Money>,
    currency: Currency,
) -> Option<Money> {
    if typed == shown && stored.is_some() {
        stored
    } else {
        typed.map(|amount| Money::new(amount, currency))
    }
}

/// Adds or changes a level. `shown` is the form as it was opened, in
/// `currency`: a figure left unchanged from it is stored as before.
pub fn save_retirement_level(
    db: &mut Db,
    input: &LevelInput,
    shown: &LevelInput,
    currency: &str,
) -> ScreenResult<()> {
    let currency = dashboard_currency_code("currency", currency)?;
    let id: Option<RetirementLevelId> = optional_id("id", &input.id)?;
    let old = levels(db)?.into_iter().find(|l| Some(l.id) == id);
    let income = money_field("income", &input.income)?
        .ok_or_else(|| ScreenError::field("income", "enter an amount"))?;
    let income = kept(
        Some(income),
        money_field("income", &shown.income)?,
        old.as_ref().map(|l| l.income),
        currency,
    )
    .ok_or_else(|| ScreenError::field("income", "enter an amount"))?;
    let level = Level {
        id: id.unwrap_or_default(),
        name: input.name.trim().to_string(),
        income,
        monthly: kept(
            money_field("monthly", &input.monthly)?,
            money_field("monthly", &shown.monthly)?,
            old.as_ref().and_then(|l| l.monthly),
            currency,
        ),
    };
    db.write(|w| w.save_level(&level))?;
    Ok(())
}

pub fn delete_retirement_level(db: &mut Db, id: &str) -> ScreenResult<()> {
    let id: RetirementLevelId = parse_id("id", id)?;
    db.write(|w| w.delete_level(id))?;
    Ok(())
}

/// Saves the desired income typed in `currency`, unless it is what was shown.
pub fn save_desired_income(
    db: &mut Db,
    text: &str,
    shown: &str,
    currency: &str,
) -> ScreenResult<()> {
    let currency = dashboard_currency_code("currency", currency)?;
    let income = kept(
        money_field("desired_income", text)?,
        money_field("desired_income", shown)?,
        desired_income(db)?,
        currency,
    );
    db.write(|w| w.set_desired_income(income))?;
    Ok(())
}

/// Adds or changes a pension or other income.
pub fn save_retirement_income(db: &mut Db, input: &IncomeInput) -> ScreenResult<()> {
    let currency = dashboard_currency_code("currency", &input.currency)?;
    let id: Option<RetirementIncomeId> = optional_id("id", &input.id)?;
    let amount = money_field("amount", &input.amount)?
        .ok_or_else(|| ScreenError::field("amount", "enter an amount"))?;
    let age = |field: &str, text: &str| -> ScreenResult<Option<u32>> {
        match text.trim() {
            "" => Ok(None),
            t => t
                .parse()
                .map(Some)
                .map_err(|_| ScreenError::field(field, "use an age in whole years")),
        }
    };
    let income = Income {
        id: id.unwrap_or_default(),
        name: input.name.trim().to_string(),
        amount: Money::new(amount, currency),
        start_age: age("start_age", &input.start_age)?
            .ok_or_else(|| ScreenError::field("start_age", "enter an age"))?,
        end_age: age("end_age", &input.end_age)?,
        indexed: input.indexed,
    };
    db.write(|w| w.save_retirement_income(&income))?;
    Ok(())
}

pub fn delete_retirement_income(db: &mut Db, id: &str) -> ScreenResult<()> {
    let id: RetirementIncomeId = parse_id("id", id)?;
    db.write(|w| w.delete_retirement_income(id))?;
    Ok(())
}

/// Saves the year of birth (empty removes it) and inflation (empty keeps the
/// saved rate).
pub fn save_retirement_assumptions(
    db: &mut Db,
    born: &str,
    inflation_percent: &str,
    today: NaiveDate,
) -> ScreenResult<()> {
    let born = year_field("birth_year", born, today)?.map_or_else(String::new, |y| y.to_string());
    let text = inflation_percent.trim().trim_end_matches('%');
    let rate = optional_amount("inflation", text)?.map(|p| p / Decimal::ONE_HUNDRED);
    let changed = birth_year(db)? != born;
    db.write(|w| {
        if changed {
            w.set_setting("projection_birth_year", &born)?;
        }
        rate.map_or(Ok(()), |r| w.set_retirement_inflation(r))
    })?;
    Ok(())
}

/// Saves the Sources form: the sources, where each asset class goes and the home.
pub fn save_retirement_sources(db: &mut Db, edit: &SourcesEdit) -> ScreenResult<()> {
    let mut keys: HashMap<&str, RetirementSourceId> = HashMap::new();
    let mut new_sources = Vec::new();
    for (n, (i, form)) in (1..).zip(edit.sources.iter().enumerate()) {
        let id: Option<RetirementSourceId> = optional_id("id", &form.id)?;
        let id = id.unwrap_or_default();
        if keys.insert(form.key.as_str(), id).is_some() {
            return Err(ScreenError::general("two sources have the same key"));
        }
        new_sources.push(Source {
            id,
            name: form.name.trim().to_string(),
            note: optional_text(&form.note),
            kind: form.kind.unwrap_or(SourceKind::Investment),
            total_rate: rate_field(&format!("sources.{i}.total_rate"), &form.total_rate)?,
            cash_rate: rate_field(&format!("sources.{i}.cash_rate"), &form.cash_rate)?,
            sort_order: n,
        });
    }
    let kept: HashSet<RetirementSourceId> = new_sources.iter().map(|s| s.id).collect();
    let gone: Vec<RetirementSourceId> = sources(db)?
        .into_iter()
        .map(|s| s.id)
        .filter(|id| !kept.contains(id))
        .collect();
    let mut places: Vec<(AssetClassId, Option<RetirementSourceId>)> = Vec::new();
    for place in &edit.classes {
        let class = parse_id("class_id", &place.class_id)?;
        let source = match place.source.as_str() {
            "" => None,
            // A source removed from the form takes its classes with it.
            key => keys.get(key).copied(),
        };
        places.push((class, source));
    }
    let home: HashSet<AccountId> = edit
        .home
        .iter()
        .map(|id| parse_id("home", id))
        .collect::<ScreenResult<_>>()?;
    db.write(|w| {
        gone.iter().try_for_each(|id| w.delete_source(*id))?;
        // The home's kind moves freely: every other source stops being it
        // first.
        for source in new_sources
            .iter()
            .filter(|s| s.kind != SourceKind::Residence)
        {
            w.save_source(source)?;
        }
        for source in new_sources
            .iter()
            .filter(|s| s.kind == SourceKind::Residence)
        {
            w.save_source(source)?;
        }
        places
            .iter()
            .try_for_each(|(c, s)| w.set_class_source(*c, *s))?;
        w.clear_moved_classes()?;
        w.set_home(&home)
    })?;
    Ok(())
}

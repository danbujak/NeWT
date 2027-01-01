//! The dashboard and the account chart (spec 011).
//!
//! Everything the dashboard shows is worked out here, so the screen only maps
//! fields: net worth today, the composition by account type, the points of the
//! large chart, the trend cards and the notes about missing FX rates. The
//! arithmetic itself is [`Ledger`]'s (spec 005); this module chooses dates and
//! words the results.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use chrono::NaiveDate;
use rust_decimal::Decimal;
use serde::Serialize;

use super::accounts::entry_total;
use super::*;
use crate::calc::{
    CashInAccount, Ledger, NettedLoan, RollupBy, RollupKey, Valuation, years_before,
};
use crate::db::Db;
use crate::error::Error;
use crate::ids::{AccountId, AccountTypeId};
use crate::model::Category;
use crate::store::Queries;

/// The `local_settings` key that remembers the dashboard's currency.
pub const DASHBOARD_CURRENCY_KEY: &str = "dashboard_currency";

/// The `local_settings` key that remembers the hidden chart cards (spec 024):
/// a JSON list of card keys.
pub const DASHBOARD_HIDDEN_CHARTS_KEY: &str = "dashboard_hidden_charts";

/// The `local_settings` key for the net worth chart's "Hover values" switch.
pub const DASHBOARD_HOVER_VALUES_KEY: &str = "dashboard_hover_values";

/// Everything the dashboard shows.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct DashboardScreen {
    pub today: String,
    pub display_currency: String,
    /// The large chart's range: `1y`, `3y`, `5y` or `all`, as asked.
    pub range: String,
    /// The range of the Trends cards, chosen apart from `range`.
    pub trends_range: String,
    /// Any live account, open or closed.
    pub has_accounts: bool,
    /// Any live entry on or before today.
    pub has_entries: bool,
    /// "Your net worth is up 12% over the last year", or "Dashboard".
    pub title: String,
    pub last_snapshot: Option<String>,
    /// `None` when today's valuation is missing a rate.
    pub net_worth: Option<Amount>,
    /// Signed; `None` with no snapshot or a missing rate.
    pub since_last_snapshot: Option<Amount>,
    /// `None` only when there is no snapshot.
    pub growth: Option<GrowthFigures>,
    /// `None` when today's valuation is missing a rate.
    pub composition: Option<Composition>,
    /// What has not been taxed yet (spec 047); `None` with nothing to show or
    /// a missing rate.
    pub untaxed: Option<Untaxed>,
    pub chart: NetWorthChart,
    /// The shown trend cards.
    pub trends: Vec<Trend>,
    /// The four extra cards (spec 024).
    pub extra_charts: ExtraCharts,
    /// Every card in carousel order, for the Choose charts panel.
    pub chart_choices: Vec<ChartChoice>,
    /// Whether hovering the large chart pops up its values.
    pub hover_values: bool,
    /// Today's missing pairs, as "USD to CAD".
    pub missing_rates: Vec<String>,
    /// The sentences the screen shows, in order.
    pub notes: Vec<String>,
}

/// One card of the Trends carousel, for the Choose charts panel.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct ChartChoice {
    /// `type:<id>`, `debt`, `snapshot-changes`, `yoy`, `appreciation`,
    /// `allocation-pie` or `allocation-time`.
    pub key: String,
    pub title: String,
    /// Not hidden by the owner.
    pub shown: bool,
    /// There is something to draw now.
    pub has_data: bool,
}

/// The four growth figures at the last snapshot, all signed.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct GrowthFigures {
    /// The last snapshot.
    pub date: String,
    pub since_previous: Option<Amount>,
    pub over_year: Option<Amount>,
    pub per_month_2y: Option<Amount>,
    pub per_month_all_time: Option<Amount>,
    /// A rate was missing: every figure is `None` and shows "Unavailable".
    pub unavailable: bool,
}

/// What today's net worth is made of.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct Composition {
    /// Asset types, then liability types that are owed to the owner, then the
    /// other liability types; each with a value other than zero.
    pub rows: Vec<CompositionRow>,
    pub net_worth: Amount,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct CompositionRow {
    pub type_name: String,
    /// `asset` or `liability`.
    pub category: String,
    /// Negative for liabilities.
    pub value: Amount,
    /// What `value` is left of, when loans were taken off this asset type.
    pub less_loans: Option<LessLoans>,
    /// Some of this debt type's accounts are counted against assets, so are
    /// not in `value`.
    pub partly_netted: bool,
    /// "42%", for the types in the ring only.
    pub share: Option<String>,
    /// A positive value, something owned or owed to the owner: drawn in the
    /// ring.
    pub in_ring: bool,
}

/// The two figures behind a row that had loans taken off it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct LessLoans {
    /// What the assets of this type are worth.
    pub assets: Amount,
    /// What is owed against them, as a positive amount.
    pub owed: Amount,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct NetWorthChart {
    /// Types shown, in list order.
    pub types: Vec<ChartType>,
    /// Oldest first.
    pub points: Vec<ChartPoint>,
    /// Dates left out for missing rates.
    pub left_out: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct ChartType {
    pub name: String,
    /// `asset` or `liability`.
    pub category: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct ChartPoint {
    pub date: String,
    pub net_worth: Amount,
    /// In the order of `NetWorthChart::types`; zero where a type has no value.
    pub by_type: Vec<Amount>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct Trend {
    /// `type:<account type id>`, `debt` or `snapshot-changes`.
    pub key: String,
    /// A type name, "Total debt" or "Change at each snapshot".
    pub title: String,
    /// `line` or `bars`.
    pub kind: String,
    /// For the colour; `None` for total debt and bars.
    pub type_name: Option<String>,
    /// The value at the last point; `None` for bars.
    pub latest: Option<Amount>,
    pub points: Vec<TrendPoint>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct TrendPoint {
    pub date: String,
    /// For bars, the signed change.
    pub value: Amount,
    /// Bars only: the snapshot before.
    pub since: Option<String>,
}

/// The account screen's chart.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct AccountChart {
    pub currency: String,
    /// A liability account.
    pub owed: bool,
    pub has_book_value: bool,
    /// Oldest first.
    pub points: Vec<AccountChartPoint>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct AccountChartPoint {
    pub date: String,
    /// The entry's total in the account's currency, before ownership, positive.
    pub value: Amount,
    pub book_value: Option<Amount>,
}

/// Values net worth on dates, remembering each answer, and which pairs were
/// missing where.
struct Valuer<'a> {
    ledger: &'a Ledger,
    currency: Currency,
    cache: HashMap<NaiveDate, Option<Valuation>>,
    missing: BTreeMap<(Currency, Currency), NaiveDate>,
}

impl<'a> Valuer<'a> {
    fn new(ledger: &'a Ledger, currency: Currency) -> Self {
        Valuer {
            ledger,
            currency,
            cache: HashMap::new(),
            missing: BTreeMap::new(),
        }
    }

    /// The valuation on `date`, or `None` when a rate is missing.
    fn on(&mut self, date: NaiveDate) -> ScreenResult<Option<&Valuation>> {
        if !self.cache.contains_key(&date) {
            let found = match self.ledger.net_worth(date, self.currency) {
                Ok(v) => Some(v),
                Err(Error::MissingFxRates { pairs, .. }) => {
                    for pair in pairs {
                        let latest = self.missing.entry(pair).or_insert(date);
                        *latest = (*latest).max(date);
                    }
                    None
                }
                Err(other) => return Err(other.into()),
            };
            self.cache.insert(date, found);
        }
        Ok(self.cache[&date].as_ref())
    }
}

fn parse_range(field: &str, range: &str) -> ScreenResult<Option<u32>> {
    match range {
        "1y" => Ok(Some(1)),
        "3y" => Ok(Some(3)),
        "5y" => Ok(Some(5)),
        "all" => Ok(None),
        _ => Err(ScreenError::field(field, "Pick 1Y, 3Y, 5Y or All.")),
    }
}

fn type_value(rollup: &[(RollupKey, Money)], id: AccountTypeId) -> Decimal {
    rollup
        .iter()
        .find(|(k, _)| *k == RollupKey::AccountType(id))
        .map(|(_, m)| m.amount)
        .unwrap_or(Decimal::ZERO)
}

/// The dates net worth over time is drawn on: each snapshot up to today. A
/// date between snapshots has only the balances entered so far, so it could
/// show a change that never happened. History from before the first snapshot
/// (or all of it, with none) has only its entry dates to go by. Nothing is
/// before the first entry, and today is left for the caller to add.
pub(crate) fn history_dates(
    entry_dates: &BTreeSet<NaiveDate>,
    checkin_dates: &[NaiveDate],
    today: NaiveDate,
) -> BTreeSet<NaiveDate> {
    let Some(&first) = entry_dates.iter().next() else {
        return BTreeSet::new();
    };
    let snapshots: BTreeSet<NaiveDate> = checkin_dates
        .iter()
        .copied()
        .filter(|d| *d >= first && *d <= today)
        .collect();
    let mut dates: BTreeSet<NaiveDate> = entry_dates
        .iter()
        .copied()
        .filter(|d| *d <= today && snapshots.first().is_none_or(|s| d < s))
        .collect();
    dates.extend(snapshots);
    dates
}

/// The points of a chart over the last `years` (`None` is all of history):
/// each date drawn, with the date it is valued on. They are [`history_dates`]
/// and today. When there is history before the range, its start is a point
/// too, valued on the last snapshot up to then, so that it is no half-entered
/// date either.
fn chart_dates(
    entry_dates: &BTreeSet<NaiveDate>,
    checkin_dates: &[NaiveDate],
    years: Option<u32>,
    today: NaiveDate,
) -> BTreeMap<NaiveDate, NaiveDate> {
    let Some(&first) = entry_dates.iter().next() else {
        return BTreeMap::new();
    };
    if first > today {
        return BTreeMap::new();
    }
    let mut dates: BTreeMap<NaiveDate, NaiveDate> =
        history_dates(entry_dates, checkin_dates, today)
            .into_iter()
            .chain([today])
            .map(|d| (d, d))
            .collect();
    if let Some(start) = years.and_then(|n| years_before(today, n)) {
        dates.retain(|d, _| *d >= start);
        if first < start {
            let snapshot = checkin_dates
                .iter()
                .copied()
                .filter(|d| *d >= first && *d <= start)
                .max();
            dates.entry(start).or_insert(snapshot.unwrap_or(start));
        }
    }
    dates
}

/// The valuations on the dates that have their rates.
fn value_dates(
    valuer: &mut Valuer,
    dates: &BTreeMap<NaiveDate, NaiveDate>,
) -> ScreenResult<Vec<(NaiveDate, Valuation)>> {
    let mut points = Vec::new();
    for (&date, &valued_on) in dates {
        if let Some(v) = valuer.on(valued_on)? {
            points.push((date, v.clone()));
        }
    }
    Ok(points)
}

/// The account types with a value on some point, in list order.
fn types_with_value<'a>(
    types: &'a [crate::model::AccountType],
    rollups: &[Vec<(RollupKey, Money)>],
) -> Vec<&'a crate::model::AccountType> {
    types
        .iter()
        .filter(|t| rollups.iter().any(|r| !type_value(r, t.id).is_zero()))
        .collect()
}

/// Each point's totals by type, with the cash in other accounts counted as
/// Cash, as in What it's made of.
pub(super) fn rollups_of(
    ledger: &Ledger,
    points: &[(NaiveDate, Valuation)],
) -> Vec<Vec<(RollupKey, Money)>> {
    points
        .iter()
        .map(|(_, v)| {
            let mut rollup = v.rollup(RollupBy::AccountType);
            for cash in ledger.cash_in_accounts(v) {
                let mut add = |id, amount| {
                    let key = RollupKey::AccountType(id);
                    match rollup.iter_mut().find(|(k, _)| *k == key) {
                        Some((_, m)) => m.amount += amount,
                        None => rollup.push((key, Money::new(amount, v.currency))),
                    }
                };
                add(cash.from_type, -cash.net);
                add(cash.to_type, cash.net);
            }
            rollup
        })
        .collect()
}

/// The dashboard as of `today`, in `display_currency` (CAD or USD). `range`
/// is the large chart's and `trends_range` the Trends cards' (each `1y`,
/// `3y`, `5y` or `all`).
pub fn dashboard_screen(
    db: &Db,
    range: &str,
    trends_range: &str,
    display_currency: &str,
    today: NaiveDate,
) -> ScreenResult<DashboardScreen> {
    let hidden = hidden_charts(db)?;
    screen(db, range, trends_range, display_currency, today, &hidden)
}

/// What the Charts screen draws under the projection: as [`dashboard_screen`],
/// with every card, the ones hidden on the dashboard too.
pub fn charts_screen(
    db: &Db,
    range: &str,
    trends_range: &str,
    display_currency: &str,
    today: NaiveDate,
) -> ScreenResult<DashboardScreen> {
    let none = BTreeSet::new();
    screen(db, range, trends_range, display_currency, today, &none)
}

fn screen(
    db: &Db,
    range: &str,
    trends_range: &str,
    display_currency: &str,
    today: NaiveDate,
    hidden: &BTreeSet<String>,
) -> ScreenResult<DashboardScreen> {
    let currency = dashboard_currency_code("display_currency", display_currency)?;
    let range_years = parse_range("range", range)?;
    let trends_years = parse_range("trends_range", trends_range)?;
    let ledger = Ledger::load(db)?;
    let mut types = db.account_types()?;
    types.sort_by(|a, b| (a.sort_order, &a.name).cmp(&(b.sort_order, &b.name)));
    let mut notes = Vec::new();
    let mut valuer = Valuer::new(&ledger, currency);

    let entry_dates: BTreeSet<NaiveDate> = ledger.entry_dates();
    let has_entries = entry_dates.iter().any(|d| *d <= today);
    let has_accounts = !db.accounts()?.is_empty();

    // Today.
    let mut net_worth = None;
    let mut composition = None;
    let mut untaxed = None;
    let mut missing_rates = Vec::new();
    match ledger.net_worth(today, currency) {
        Ok(v) => {
            net_worth = Some(Amount::new(v.net_worth));
            untaxed = super::untaxed::untaxed(db, &ledger, &v)?;
            composition = Some(build_composition(
                &types,
                &ledger.netted_loans(&v)?,
                &ledger.cash_in_accounts(&v),
                &v,
                currency,
            ));
        }
        Err(Error::MissingFxRates { pairs, .. }) => {
            missing_rates = pair_texts(&pairs);
            notes.push(missing_rate_note(&pairs, today));
        }
        Err(other) => return Err(other.into()),
    }

    // The last snapshot and what has moved since.
    let last_snapshot = ledger
        .checkin_dates()
        .iter()
        .rev()
        .find(|d| **d <= today)
        .copied();
    let since_last_snapshot = match (last_snapshot, net_worth.as_ref()) {
        (Some(snapshot), Some(_)) => {
            let now = valuer.on(today)?.map(|v| v.net_worth);
            match ledger.net_worth(snapshot, currency) {
                Ok(then) => now.map(|now| signed_amount(now - then.net_worth)),
                Err(Error::MissingFxRates { pairs, .. }) => {
                    notes.push(missing_rate_note(&pairs, snapshot));
                    None
                }
                Err(other) => return Err(other.into()),
            }
        }
        _ => None,
    };

    // Growth at the last snapshot.
    let mut title = "Dashboard".to_string();
    let growth = match ledger.growth(today, currency) {
        Ok(Some(row)) => {
            if let Some(p) = row.yoy_percent {
                // Up or down is decided on the rounded figure, so "0%" is up.
                let percent = whole_percent(p.abs());
                let way = if p < Decimal::ZERO && percent != "0%" {
                    "down"
                } else {
                    "up"
                };
                title = format!("Your net worth is {way} {percent} over the last year");
            }
            Some(GrowthFigures {
                date: row.date.to_string(),
                since_previous: row.change_since_previous.map(signed_amount),
                over_year: row.yoy_change.map(signed_amount),
                per_month_2y: row.avg_monthly_2y.map(signed_amount),
                per_month_all_time: row.avg_monthly_since_start.map(signed_amount),
                unavailable: false,
            })
        }
        Ok(None) => None,
        Err(Error::MissingFxRates { date, pairs }) => {
            notes.push(format!(
                "Growth figures need a {} rate on or before {date}.",
                pair_texts(&pairs).join(" or ")
            ));
            last_snapshot.map(|d| GrowthFigures {
                date: d.to_string(),
                since_previous: None,
                over_year: None,
                per_month_2y: None,
                per_month_all_time: None,
                unavailable: true,
            })
        }
        Err(other) => return Err(other.into()),
    };

    // Each range's dates, and the values on them.
    let first_entry = entry_dates.iter().next().copied();
    let checkin_dates = ledger.checkin_dates();
    let dates = chart_dates(&entry_dates, checkin_dates, range_years, today);
    let trend_dates = chart_dates(&entry_dates, checkin_dates, trends_years, today);
    let points = value_dates(&mut valuer, &dates)?;
    let trend_points = value_dates(&mut valuer, &trend_dates)?;

    // One note for the dates either range leaves out.
    let asked: BTreeSet<NaiveDate> = dates
        .values()
        .chain(trend_dates.values())
        .copied()
        .collect();
    let mut left_out_of_either = 0u32;
    for &date in &asked {
        if valuer.on(date)?.is_none() {
            left_out_of_either += 1;
        }
    }
    if left_out_of_either > 0 {
        let clauses: Vec<String> = valuer
            .missing
            .iter()
            .filter(|(_, d)| asked.contains(d))
            .map(|((from, to), d)| format!("no {from} to {to} rate on or before {d}"))
            .collect();
        notes.push(format!(
            "{left_out_of_either} {} left out: {}.",
            if left_out_of_either == 1 {
                "date"
            } else {
                "dates"
            },
            clauses.join("; ")
        ));
    }
    let left_out = (dates.len() - points.len()) as u32;

    // The large chart, with its types in list order.
    let rollups = rollups_of(&ledger, &points);
    let shown = types_with_value(&types, &rollups);
    let chart_points: Vec<ChartPoint> = points
        .iter()
        .zip(&rollups)
        .map(|((date, v), r)| ChartPoint {
            date: date.to_string(),
            net_worth: Amount::new(v.net_worth),
            by_type: shown
                .iter()
                .map(|t| Amount::new(Money::new(type_value(r, t.id), currency)))
                .collect(),
        })
        .collect();

    // Trends.
    let mut trends = Vec::new();
    let trend_rollups = rollups_of(&ledger, &trend_points);
    let trend_types = types_with_value(&types, &trend_rollups);
    for t in &trend_types {
        if t.category != Category::Asset {
            continue;
        }
        let values: Vec<(NaiveDate, Money)> = trend_points
            .iter()
            .zip(&trend_rollups)
            .map(|((d, _), r)| (*d, Money::new(type_value(r, t.id), currency)))
            .collect();
        trends.push(line_trend(
            format!("type:{}", t.id),
            &t.name,
            Some(t.name.clone()),
            &values,
        ));
    }
    if trend_types
        .iter()
        .any(|t| t.category == Category::Liability)
    {
        let values: Vec<(NaiveDate, Money)> = trend_points
            .iter()
            .map(|(d, v)| (*d, v.liabilities()))
            .collect();
        trends.push(line_trend("debt".to_string(), "Total debt", None, &values));
    }
    let range_start = trend_dates.keys().next().copied();
    let all_checkins = checkin_dates;
    let mut bars = Vec::new();
    for (i, &d) in all_checkins.iter().enumerate() {
        if i == 0 || d > today || range_start.is_none_or(|s| d < s) {
            continue;
        }
        let p = all_checkins[i - 1];
        // A snapshot before the first entry is worth nothing, not a start.
        if first_entry.is_none_or(|f| p < f) {
            continue;
        }
        let now = valuer.on(d)?.map(|v| v.net_worth);
        let then = valuer.on(p)?.map(|v| v.net_worth);
        if let (Some(now), Some(then)) = (now, then) {
            bars.push(TrendPoint {
                date: d.to_string(),
                value: signed_amount(now - then),
                since: Some(p.to_string()),
            });
        }
    }
    if !bars.is_empty() {
        trends.push(Trend {
            key: "snapshot-changes".to_string(),
            title: "Change at each snapshot".to_string(),
            kind: "bars".to_string(),
            type_name: None,
            latest: None,
            points: bars,
        });
    }

    // The four extra cards, then without the hidden ones.
    let mut chart_notes: Vec<String> = Vec::new();
    let mut extra = ExtraCharts {
        yoy: yoy_chart(&ledger, currency, range_start, today, &mut chart_notes)?,
        appreciation: appreciation_chart(&trend_points, today),
        allocation_pie: if has_entries {
            class_pie(&ledger, currency, today)?
        } else {
            None
        },
        allocation_time: class_history(&ledger, currency, range_start, today, &mut chart_notes)?,
    };
    let mut chart_choices = Vec::new();
    let mut choice = |key: String, title: &str, has_data: bool| {
        chart_choices.push(ChartChoice {
            shown: !hidden.contains(&key),
            key,
            title: title.to_string(),
            has_data,
        });
    };
    for t in types.iter().filter(|t| t.category == Category::Asset) {
        let key = format!("type:{}", t.id);
        let has = trends.iter().any(|x| x.key == key);
        choice(key, &t.name, has);
    }
    choice(
        "debt".to_string(),
        "Total debt",
        trends.iter().any(|x| x.key == "debt"),
    );
    choice(
        "snapshot-changes".to_string(),
        "Change at each snapshot",
        trends.iter().any(|x| x.key == "snapshot-changes"),
    );
    choice(
        "yoy".to_string(),
        "Year-over-year growth",
        extra.yoy.is_some(),
    );
    choice(
        "appreciation".to_string(),
        "Assets and appreciation",
        extra.appreciation.is_some(),
    );
    choice(
        "allocation-pie".to_string(),
        "Allocation by class",
        extra.allocation_pie.is_some(),
    );
    choice(
        "allocation-time".to_string(),
        "Allocation over time",
        extra.allocation_time.is_some(),
    );
    trends.retain(|t| !hidden.contains(&t.key));
    if !hidden.contains("yoy") || !hidden.contains("allocation-time") {
        // Notes belong to cards that show; one note per card.
        for n in &chart_notes {
            let yoy_note = n.contains("Year-over-year");
            if (yoy_note && !hidden.contains("yoy"))
                || (!yoy_note && !hidden.contains("allocation-time"))
            {
                notes.push(n.clone());
            }
        }
    }
    if hidden.contains("yoy") {
        extra.yoy = None;
    }
    if hidden.contains("appreciation") {
        extra.appreciation = None;
    }
    if hidden.contains("allocation-pie") {
        extra.allocation_pie = None;
    }
    if hidden.contains("allocation-time") {
        extra.allocation_time = None;
    }

    let mut seen = BTreeSet::new();
    notes.retain(|n| seen.insert(n.clone()));

    Ok(DashboardScreen {
        today: today.to_string(),
        display_currency: currency.to_string(),
        range: range.to_string(),
        trends_range: trends_range.to_string(),
        has_accounts,
        has_entries,
        title,
        last_snapshot: last_snapshot.map(|d| d.to_string()),
        net_worth,
        since_last_snapshot,
        growth,
        composition,
        untaxed,
        chart: NetWorthChart {
            types: shown
                .iter()
                .map(|t| ChartType {
                    name: t.name.clone(),
                    category: t.category.to_string(),
                })
                .collect(),
            points: chart_points,
            left_out,
        },
        trends,
        extra_charts: extra,
        chart_choices,
        // On unless it was switched off here.
        hover_values: db.local_setting(DASHBOARD_HOVER_VALUES_KEY)?.as_deref() != Some("false"),
        missing_rates,
        notes,
    })
}

fn line_trend(
    key: String,
    title: &str,
    type_name: Option<String>,
    values: &[(NaiveDate, Money)],
) -> Trend {
    Trend {
        key,
        title: title.to_string(),
        kind: "line".to_string(),
        type_name,
        latest: values.last().map(|(_, m)| Amount::new(*m)),
        points: values
            .iter()
            .map(|(d, m)| TrendPoint {
                date: d.to_string(),
                value: Amount::new(*m),
                since: None,
            })
            .collect(),
    }
}

fn build_composition(
    types: &[crate::model::AccountType],
    loans: &[NettedLoan],
    cash: &[CashInAccount],
    v: &Valuation,
    currency: Currency,
) -> Composition {
    let rollup = v.rollup(RollupBy::AccountType);
    // What is owed against each asset type, as a positive amount.
    let owed_on = |t: &crate::model::AccountType| -> Decimal {
        -loans
            .iter()
            .filter(|l| l.asset_type == t.id)
            .map(|l| l.net)
            .sum::<Decimal>()
    };
    // Cash in other accounts joins the Cash row.
    let cash_moved = |t: &crate::model::AccountType| -> Decimal {
        cash.iter()
            .map(|c| {
                if c.to_type == t.id {
                    c.net
                } else if c.from_type == t.id {
                    -c.net
                } else {
                    Decimal::ZERO
                }
            })
            .sum()
    };
    // Loans leave their own type's row and come off the asset's.
    let value_of = |t: &crate::model::AccountType| {
        let moved_out: Decimal = loans
            .iter()
            .filter(|l| l.loan_type == t.id)
            .map(|l| l.net)
            .sum();
        type_value(&rollup, t.id) + cash_moved(t) - moved_out - owed_on(t)
    };
    // A liability type with a positive value is money owed to the owner, so it
    // counts with the assets.
    let ring_total: Decimal = types
        .iter()
        .map(&value_of)
        .filter(|x| *x > Decimal::ZERO)
        .sum();
    let mut rows = Vec::new();
    for category in [Category::Asset, Category::Liability] {
        for t in types.iter().filter(|t| t.category == category) {
            let value = value_of(t);
            let owed = owed_on(t);
            // A loan as large as its asset still shows, at zero.
            if value.is_zero() && owed.is_zero() {
                continue;
            }
            let in_ring = value > Decimal::ZERO;
            rows.push(CompositionRow {
                type_name: t.name.clone(),
                category: category.to_string(),
                value: Amount::new(Money::new(value, currency)),
                less_loans: (!owed.is_zero()).then(|| LessLoans {
                    assets: Amount::new(Money::new(value + owed, currency)),
                    owed: Amount::new(Money::new(owed, currency)),
                }),
                partly_netted: loans.iter().any(|l| l.loan_type == t.id),
                share: (in_ring && ring_total > Decimal::ZERO)
                    .then(|| whole_percent(value / ring_total)),
                in_ring,
            });
        }
    }
    // Stable, so each set keeps the type list's order.
    rows.sort_by_key(|r| !r.in_ring);
    Composition {
        rows,
        net_worth: Amount::new(v.net_worth),
    }
}

/// The account screen's chart: one point per entry, in the account's own
/// currency.
pub fn account_chart(db: &Db, id: &str) -> ScreenResult<AccountChart> {
    let id: AccountId = parse_id("id", id)?;
    let account = db.account(id)?;
    let account_type = db
        .account_types()?
        .into_iter()
        .find(|t| t.id == account.type_id)
        .ok_or_else(|| Error::Corrupt(format!("account {} has an unknown type", account.id)))?;
    let ledger = Ledger::load(db)?;
    let mut entries = db.entries_for_account(id)?;
    entries.sort_by_key(|e| e.date);
    let mut missing = BTreeSet::new();
    let mut points = Vec::new();
    for e in &entries {
        let Some(total) = entry_total(
            &ledger,
            e,
            e.date,
            Decimal::ONE,
            account.currency,
            &mut missing,
        ) else {
            continue;
        };
        points.push(AccountChartPoint {
            date: e.date.to_string(),
            value: Amount::new(total),
            book_value: e
                .book_value
                .map(|b| Amount::new(Money::new(b, account.currency))),
        });
    }
    Ok(AccountChart {
        currency: account.currency.to_string(),
        owed: account_type.category == Category::Liability,
        has_book_value: points.iter().any(|p| p.book_value.is_some()),
        points,
    })
}

/// The dashboard's remembered currency: `CAD` unless `USD` was chosen.
pub fn dashboard_currency(db: &Db) -> ScreenResult<String> {
    Ok(match db.local_setting(DASHBOARD_CURRENCY_KEY)?.as_deref() {
        Some("USD") => "USD".to_string(),
        _ => "CAD".to_string(),
    })
}

/// Remembers the dashboard's currency on this computer.
pub fn set_dashboard_currency(db: &mut Db, currency: &str) -> ScreenResult<()> {
    let code = dashboard_currency_code("display_currency", currency)?;
    db.write(|w| w.set_local_setting(DASHBOARD_CURRENCY_KEY, &code.to_string()))?;
    Ok(())
}

/// Remembers the "Hover values" switch on this computer.
pub fn set_dashboard_hover_values(db: &mut Db, on: bool) -> ScreenResult<()> {
    db.write(|w| w.set_local_setting(DASHBOARD_HOVER_VALUES_KEY, &on.to_string()))?;
    Ok(())
}

/// The card keys the owner has hidden on this computer. Missing or unreadable
/// means nothing is hidden.
fn hidden_charts(db: &Db) -> ScreenResult<BTreeSet<String>> {
    Ok(db
        .local_setting(DASHBOARD_HIDDEN_CHARTS_KEY)?
        .and_then(|text| serde_json::from_str::<Vec<String>>(&text).ok())
        .unwrap_or_default()
        .into_iter()
        .collect())
}

/// Every card key the dashboard can produce now.
fn known_chart_keys(db: &Db) -> ScreenResult<BTreeSet<String>> {
    let mut keys: BTreeSet<String> = db
        .account_types()?
        .iter()
        .filter(|t| t.category == Category::Asset)
        .map(|t| format!("type:{}", t.id))
        .collect();
    for key in [
        "debt",
        "snapshot-changes",
        "yoy",
        "appreciation",
        "allocation-pie",
        "allocation-time",
    ] {
        keys.insert(key.to_string());
    }
    Ok(keys)
}

/// Remembers which chart cards are hidden on this computer. Keys that match no
/// card are dropped and duplicates removed.
pub fn set_dashboard_hidden_charts(db: &mut Db, hidden: &[String]) -> ScreenResult<()> {
    let known = known_chart_keys(db)?;
    let keep: BTreeSet<&String> = hidden.iter().filter(|k| known.contains(*k)).collect();
    let text =
        serde_json::to_string(&keep).map_err(|e| Error::Corrupt(format!("hidden charts: {e}")))?;
    db.write(|w| w.set_local_setting(DASHBOARD_HIDDEN_CHARTS_KEY, &text))?;
    Ok(())
}

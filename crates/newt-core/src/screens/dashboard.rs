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
use crate::calc::{Ledger, RollupBy, RollupKey, Valuation, years_before};
use crate::db::Db;
use crate::error::Error;
use crate::ids::{AccountId, AccountTypeId};
use crate::model::Category;
use crate::store::Queries;

/// The `local_settings` key that remembers the dashboard's currency.
pub const DASHBOARD_CURRENCY_KEY: &str = "dashboard_currency";

/// Everything the dashboard shows.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct DashboardScreen {
    pub today: String,
    pub display_currency: String,
    /// `1y`, `3y`, `5y` or `all`, as asked.
    pub range: String,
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
    pub chart: NetWorthChart,
    pub trends: Vec<Trend>,
    /// Today's missing pairs, as "USD to CAD".
    pub missing_rates: Vec<String>,
    /// The sentences the screen shows, in order.
    pub notes: Vec<String>,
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
    /// The sum of the positive asset types (the ring's middle).
    pub assets_total: Amount,
    /// Asset types, then liability types, each with a value other than zero.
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
    /// "42%", for positive asset types only.
    pub share: Option<String>,
    /// A positive asset type: drawn in the ring.
    pub in_ring: bool,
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
    /// A type name, "Total debt" or "Change at each snapshot".
    pub title: String,
    /// `line` or `bars`.
    pub kind: String,
    /// For the colour; `None` for total debt and bars.
    pub type_name: Option<String>,
    /// `None` for bars.
    pub summary: Option<TrendSummary>,
    pub points: Vec<TrendPoint>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct TrendSummary {
    pub latest: Amount,
    /// Signed: the last point minus the first.
    pub change: Amount,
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

fn parse_range(range: &str) -> ScreenResult<Option<u32>> {
    match range {
        "1y" => Ok(Some(1)),
        "3y" => Ok(Some(3)),
        "5y" => Ok(Some(5)),
        "all" => Ok(None),
        _ => Err(ScreenError::field("range", "Pick 1Y, 3Y, 5Y or All.")),
    }
}

fn type_value(rollup: &[(RollupKey, Money)], id: AccountTypeId) -> Decimal {
    rollup
        .iter()
        .find(|(k, _)| *k == RollupKey::AccountType(id))
        .map(|(_, m)| m.amount)
        .unwrap_or(Decimal::ZERO)
}

/// The dashboard as of `today`, in `display_currency` (CAD or USD), charting
/// `range` (`1y`, `3y`, `5y` or `all`).
pub fn dashboard_screen(
    db: &Db,
    range: &str,
    display_currency: &str,
    today: NaiveDate,
) -> ScreenResult<DashboardScreen> {
    let currency = dashboard_currency_code("display_currency", display_currency)?;
    let range_years = parse_range(range)?;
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
    let mut missing_rates = Vec::new();
    match ledger.net_worth(today, currency) {
        Ok(v) => {
            net_worth = Some(Amount::new(v.net_worth));
            composition = Some(build_composition(&types, &v, currency));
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

    // The chart's dates.
    let first_entry = entry_dates.iter().next().copied();
    let mut dates: BTreeSet<NaiveDate> = BTreeSet::new();
    if let Some(first) = first_entry {
        let start = range_years.and_then(|n| years_before(today, n));
        dates.extend(entry_dates.iter().copied());
        dates.extend(ledger.checkin_dates().iter().copied());
        dates.insert(today);
        dates.retain(|d| *d >= first && *d <= today);
        if let Some(start) = start {
            dates.retain(|d| *d >= start);
            if first < start {
                dates.insert(start);
            }
        }
    }

    // Values at each date.
    let mut points: Vec<(NaiveDate, Valuation)> = Vec::new();
    let mut left_out = 0u32;
    for &date in &dates {
        match valuer.on(date)? {
            Some(v) => points.push((date, v.clone())),
            None => left_out += 1,
        }
    }
    if left_out > 0 {
        let clauses: Vec<String> = valuer
            .missing
            .iter()
            .filter(|(_, d)| dates.contains(d))
            .map(|((from, to), d)| format!("no {from} to {to} rate on or before {d}"))
            .collect();
        notes.push(format!(
            "{left_out} {} left out: {}.",
            if left_out == 1 { "date" } else { "dates" },
            clauses.join("; ")
        ));
    }

    // Types shown, in list order.
    let rollups: Vec<Vec<(RollupKey, Money)>> = points
        .iter()
        .map(|(_, v)| v.rollup(RollupBy::AccountType))
        .collect();
    let shown: Vec<&crate::model::AccountType> = types
        .iter()
        .filter(|t| rollups.iter().any(|r| !type_value(r, t.id).is_zero()))
        .collect();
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
    for t in &shown {
        if t.category != Category::Asset {
            continue;
        }
        let values: Vec<(NaiveDate, Money)> = points
            .iter()
            .zip(&rollups)
            .map(|((d, _), r)| (*d, Money::new(type_value(r, t.id), currency)))
            .collect();
        trends.push(line_trend(&t.name, Some(t.name.clone()), &values));
    }
    if shown.iter().any(|t| t.category == Category::Liability) {
        let values: Vec<(NaiveDate, Money)> =
            points.iter().map(|(d, v)| (*d, v.liabilities())).collect();
        trends.push(line_trend("Total debt", None, &values));
    }
    let range_start = dates.iter().next().copied();
    let all_checkins = ledger.checkin_dates();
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
            title: "Change at each snapshot".to_string(),
            kind: "bars".to_string(),
            type_name: None,
            summary: None,
            points: bars,
        });
    }

    let mut seen = BTreeSet::new();
    notes.retain(|n| seen.insert(n.clone()));

    Ok(DashboardScreen {
        today: today.to_string(),
        display_currency: currency.to_string(),
        range: range.to_string(),
        has_accounts,
        has_entries,
        title,
        last_snapshot: last_snapshot.map(|d| d.to_string()),
        net_worth,
        since_last_snapshot,
        growth,
        composition,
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
        missing_rates,
        notes,
    })
}

fn line_trend(title: &str, type_name: Option<String>, values: &[(NaiveDate, Money)]) -> Trend {
    let summary = match (values.first(), values.last()) {
        (Some((_, first)), Some((_, last))) => Some(TrendSummary {
            latest: Amount::new(*last),
            change: signed_amount(*last - *first),
        }),
        _ => None,
    };
    Trend {
        title: title.to_string(),
        kind: "line".to_string(),
        type_name,
        summary,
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
    v: &Valuation,
    currency: Currency,
) -> Composition {
    let rollup = v.rollup(RollupBy::AccountType);
    let value_of = |t: &crate::model::AccountType| type_value(&rollup, t.id);
    let assets_total: Decimal = types
        .iter()
        .filter(|t| t.category == Category::Asset)
        .map(value_of)
        .filter(|x| *x > Decimal::ZERO)
        .sum();
    let mut rows = Vec::new();
    for category in [Category::Asset, Category::Liability] {
        for t in types.iter().filter(|t| t.category == category) {
            let value = value_of(t);
            if value.is_zero() {
                continue;
            }
            let in_ring = category == Category::Asset && value > Decimal::ZERO;
            rows.push(CompositionRow {
                type_name: t.name.clone(),
                category: category.to_string(),
                value: Amount::new(Money::new(value, currency)),
                share: (in_ring && assets_total > Decimal::ZERO)
                    .then(|| whole_percent(value / assets_total)),
                in_ring,
            });
        }
    }
    Composition {
        assets_total: Amount::new(Money::new(assets_total, currency)),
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

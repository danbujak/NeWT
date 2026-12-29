//! The projection chart (spec 030): net worth carried forward, with and
//! without further saving, beside history, the milestones, the series and a
//! typed target.

use chrono::{Datelike, NaiveDate};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};

use super::dashboard::history_dates;
use super::*;
use crate::calc::{Ledger, years_before};
use crate::db::Db;
use crate::error::Error;
use crate::goals::{GoalSet, figure_in, goal_sets, in_range, parse_figure};
use crate::store::Queries;

/// The fields' `settings` keys, in the order of [`ProjectionInput::fields`].
const KEYS: [&str; 4] = [
    "projection_target",
    "projection_saving",
    "projection_growth",
    "projection_birth_year",
];

/// How far ahead a target is looked for.
const MOST_YEARS: i32 = 100;

/// The shortest history a trend is drawn from: a yearly figure read from less
/// is mostly noise.
const TREND_DAYS: i64 = 365;

/// The shortest history the trend may curve over.
const CURVE_DAYS: i64 = 730;

/// The fields as typed. Amounts are in the display currency and growth is a percent. Empty means
/// not set.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct ProjectionInput {
    pub target: String,
    pub saving: String,
    pub growth: String,
    pub birth_year: String,
}

impl ProjectionInput {
    fn fields(&mut self) -> [&mut String; 4] {
        [
            &mut self.target,
            &mut self.saving,
            &mut self.growth,
            &mut self.birth_year,
        ]
    }
}

/// The fields, read.
struct Fields {
    target: Option<Decimal>,
    saving: Option<Decimal>,
    /// Fractions, not percents.
    growth: Option<Decimal>,
    birth_year: Option<i32>,
}

impl Fields {
    fn growth(&self) -> Decimal {
        self.growth.unwrap_or(Decimal::new(6, 2))
    }

    /// The stored text of each field, in the order of [`KEYS`].
    fn stored(&self) -> [String; 4] {
        let n = |v: Option<Decimal>| v.map_or_else(String::new, |v| v.normalize().to_string());
        let y = |v: Option<i32>| v.map_or_else(String::new, |v| v.to_string());
        [
            n(self.target),
            n(self.saving),
            n(self.growth),
            y(self.birth_year),
        ]
    }
}

fn amount_field(field: &str, text: &str) -> ScreenResult<Option<Decimal>> {
    let text = text.trim().replacen('$', "", 1);
    let amount = optional_amount(field, &text)?;
    if amount.is_some_and(|a| !in_range(a)) {
        return Err(ScreenError::field(field, "that amount is too large"));
    }
    Ok(amount)
}

fn growth_field(field: &str, text: &str) -> ScreenResult<Option<Decimal>> {
    let text = text.trim();
    let text = text.strip_suffix('%').unwrap_or(text);
    let Some(percent) = optional_amount(field, text)? else {
        return Ok(None);
    };
    if percent < Decimal::from(-50) || percent > Decimal::ONE_HUNDRED {
        return Err(ScreenError::field(field, "use a percent from -50 to 100"));
    }
    Ok(Some(percent / Decimal::ONE_HUNDRED))
}

pub(super) fn year_field(field: &str, text: &str, today: NaiveDate) -> ScreenResult<Option<i32>> {
    let text = text.trim();
    if text.is_empty() {
        return Ok(None);
    }
    match text.parse::<i32>() {
        Ok(y) if (1900..=today.year()).contains(&y) => Ok(Some(y)),
        _ => Err(ScreenError::field(
            field,
            format!("use a year from 1900 to {}", today.year()),
        )),
    }
}

fn read_input(input: &ProjectionInput, today: NaiveDate) -> ScreenResult<Fields> {
    let target = amount_field("target", &input.target)?;
    if target.is_some_and(|t| t <= Decimal::ZERO) {
        return Err(ScreenError::field("target", "use an amount above zero"));
    }
    Ok(Fields {
        target,
        saving: amount_field("saving", &input.saving)?,
        growth: growth_field("growth", &input.growth)?,
        birth_year: year_field("birth_year", &input.birth_year, today)?,
    })
}

/// An exact amount with thousands separators, never rounded.
pub(super) fn grouped(value: Decimal) -> String {
    let value = value.normalize();
    let whole = money_text(value.trunc().abs());
    let whole = whole.strip_suffix(".00").unwrap_or(&whole);
    let plain = value.abs().to_string();
    let fraction = plain.find('.').map_or("", |i| &plain[i..]);
    let sign = if value < Decimal::ZERO { "-" } else { "" };
    format!("{sign}{whole}{fraction}")
}

/// Where the amounts are in [`KEYS`] and [`ProjectionInput::fields`].
const AMOUNTS: [usize; 2] = [0, 1];

/// The stored fields, amounts in CAD, as the command line shows them.
pub fn projection_input(db: &Db) -> ScreenResult<ProjectionInput> {
    projection_input_in(db, Currency::CAD, today())
}

/// The stored fields as the screen shows them in `currency`. An amount typed
/// in that currency is exact; another is converted at the latest rate, or
/// left as its number when there is no rate (the screen says so).
fn projection_input_in(
    db: &Db,
    currency: Currency,
    today: NaiveDate,
) -> ScreenResult<ProjectionInput> {
    let ledger = Ledger::load(db)?;
    let mut input = ProjectionInput::default();
    for (i, (key, field)) in KEYS.iter().zip(input.fields()).enumerate() {
        *field = db.setting(key)?.unwrap_or_default();
        if AMOUNTS.contains(&i) && !field.is_empty() {
            // Amounts are shown with thousands separators, which typing
            // accepts too.
            let figure = parse_figure(field)?;
            let value = figure_in(&ledger, figure, currency, today, today);
            *field = grouped(value.unwrap_or(figure.amount));
        }
    }
    // Rates are stored as fractions and typed as percents.
    if let Ok(fraction) = crate::money::parse_decimal("rate", &input.growth) {
        input.growth = (fraction * Decimal::ONE_HUNDRED).normalize().to_string();
    }
    if input.growth.is_empty() {
        input.growth = "6".to_string();
    }
    Ok(input)
}

/// Saves the fields that changed, in one write. A refused field keeps its
/// stored value and is reported once the others are saved. `shown` is what the
/// screen held before typing: an amount unchanged from it is left as stored,
/// and a changed one is stored in `currency`.
pub fn save_projection(
    db: &mut Db,
    input: &ProjectionInput,
    shown: &ProjectionInput,
    currency: &str,
    today: NaiveDate,
) -> ScreenResult<()> {
    let currency = dashboard_currency_code("currency", currency)?;
    let mut typed = input.clone();
    let mut accepted = projection_input_in(db, currency, today)?;
    let mut shown = shown.clone();
    let mut refused = None;
    for (i, value) in typed.fields().into_iter().enumerate() {
        // Each value is checked among fields already accepted.
        let mut tried = accepted.clone();
        tried.fields()[i].clone_from(value);
        match read_input(&tried, today) {
            Ok(_) => accepted = tried,
            Err(error) => {
                refused.get_or_insert(error);
            }
        }
    }
    let new = read_input(&accepted, today)?.stored();
    // Read the same way as what was typed, so "3,000" and "3000" are the same.
    let old = shown
        .fields()
        .into_iter()
        .map(|text| amount_field("shown", text).ok().flatten())
        .collect::<Vec<_>>();
    let mut changed = Vec::new();
    for (i, (key, mut value)) in KEYS.into_iter().zip(new).enumerate() {
        if AMOUNTS.contains(&i) {
            let typed_amount = amount_field("typed", typed.fields()[i]).ok().flatten();
            if typed_amount == old[i] {
                continue;
            }
            if currency == Currency::USD && !value.is_empty() {
                value = format!("USD {value}");
            }
        }
        if db.setting(key)?.unwrap_or_default() != value {
            changed.push((key, value));
        }
    }
    if !changed.is_empty() {
        db.write(|w| changed.iter().try_for_each(|(k, v)| w.set_setting(k, v)))?;
    }
    refused.map_or(Ok(()), Err)
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct ProjectionPoint {
    pub date: String,
    pub value: Amount,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct SeriesLinePoint {
    pub date: String,
    pub value: Amount,
    /// A typed point, not one where the line is cut at the chart's edge.
    pub typed: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct SeriesLine {
    pub name: String,
    /// The number of its `--s-type-` colour.
    pub color: u8,
    pub points: Vec<SeriesLinePoint>,
}

/// A line's name in the chart's legend, which switches it on and off.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct LegendEntry {
    /// A built-in line's key, or a series' ID.
    pub key: String,
    pub name: String,
    pub shown: bool,
    /// The number of a series' `--s-type-` colour.
    pub color: Option<u8>,
}

/// The chart's lines, already cut to the dates it shows. A line switched off
/// is empty.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct ProjectionChart {
    /// The first and last date of the time axis.
    pub from: String,
    pub to: String,
    /// For the age under each year on the time axis. `None` when not typed.
    pub birth_year: Option<i32>,
    /// Every line there is, switched on or not.
    pub legend: Vec<LegendEntry>,
    pub actual: Vec<ProjectionPoint>,
    /// Today's figure carried along the curve fitted to history.
    pub trend: Vec<ProjectionPoint>,
    pub saving: Vec<ProjectionPoint>,
    pub coast: Vec<ProjectionPoint>,
    pub goals: Vec<ProjectionPoint>,
    /// The series switched on (spec 033).
    pub series: Vec<SeriesLine>,
    pub target: Option<Amount>,
    /// The top of the amount axis, in the display currency. `None` when no
    /// figure is above zero, and the chart picks its own.
    pub top: Option<String>,
    /// The target is above the top of the axis.
    pub target_above: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct ProjectionScreen {
    pub display_currency: String,
    /// The stored fields, or the typed ones when previewing.
    pub input: ProjectionInput,
    /// `None` when today's valuation is missing a rate.
    pub today_value: Option<Amount>,
    /// "2041 · age 51", "Already there", and so on. `None` without a target
    /// or today's figure.
    pub reach_saving: Option<String>,
    pub reach_coast: Option<String>,
    /// The same along the trend line. "Under a year of history" when there is
    /// no trend.
    pub reach_trend: Option<String>,
    /// `None` when there is nothing to draw.
    pub chart: Option<ProjectionChart>,
    pub note: Option<String>,
}

/// The same month and day `years` later; 29 February becomes the 28th.
pub(super) fn years_after(date: NaiveDate, years: i32) -> Option<NaiveDate> {
    let year = date.year() + years;
    date.with_year(year)
        .or_else(|| NaiveDate::from_ymd_opt(year, 2, 28))
}

/// `start` carried forward a year at a time, the start included. `saving` is
/// added each year and grows by `raise` after it. It ends early if the figures
/// grow past what can be stored.
pub(super) fn carried(
    start: Decimal,
    mut saving: Decimal,
    growth: Decimal,
    raise: Decimal,
    from: NaiveDate,
    years: i32,
) -> Vec<(NaiveDate, Decimal)> {
    let mut points = vec![(from, start)];
    let mut value = start;
    for n in 1..=years {
        let next = value
            .checked_mul(Decimal::ONE + growth)
            .and_then(|v| v.checked_add(saving))
            .filter(|v| in_range(*v));
        let (Some(next), Some(date)) = (next, years_after(from, n)) else {
            break;
        };
        value = next.round_dp(6);
        points.push((date, value));
        // Past what can be stored, the next value ends the line anyway.
        saving = saving
            .checked_mul(Decimal::ONE + raise)
            .filter(|v| in_range(*v))
            .map_or(saving, |v| v.round_dp(6));
    }
    points
}

/// The line through `points`, ending exactly at `from` and `to` where it
/// crosses them, as the chart would draw it.
fn cut(
    points: &[(NaiveDate, Decimal)],
    from: NaiveDate,
    to: NaiveDate,
) -> Vec<(NaiveDate, Decimal)> {
    let at = |edge: NaiveDate| {
        points.windows(2).find_map(|w| {
            let ((a, start), (b, end)) = (w[0], w[1]);
            if !(a < edge && edge < b) {
                return None;
            }
            let part = Decimal::from((edge - a).num_days()) / Decimal::from((b - a).num_days());
            let rise = end.checked_sub(start)?.checked_mul(part)?;
            Some((edge, start.checked_add(rise)?.round_dp(6)))
        })
    };
    at(from)
        .into_iter()
        .chain(
            points
                .iter()
                .copied()
                .filter(|(d, _)| *d >= from && *d <= to),
        )
        .chain(at(to))
        .collect()
}

/// The curve through history: how much is added after `n` more years is
/// `slope × n + bend × n²`.
#[derive(Clone, Copy, Debug)]
struct Curve {
    slope: Decimal,
    bend: Decimal,
}

/// The least-squares curve through history, of the form
/// `a + slope × years + bend × years²` with years counted from `today`. It is
/// a straight line when history is under [`CURVE_DAYS`] long or has nothing in
/// the middle third of its span (bunched dates fix a wild curve), when it does
/// not speed up (a curve bending down would
/// turn around and fall) or is falling today. `None` when the history is
/// shorter than [`TREND_DAYS`].
fn fit_curve(history: &[(NaiveDate, Decimal)], today: NaiveDate) -> Option<Curve> {
    let first = history.first()?.0;
    let span = (history.last()?.0 - first).num_days();
    if span < TREND_DAYS {
        return None;
    }
    let spread_out = span >= CURVE_DAYS
        && history.iter().any(|&(date, _)| {
            let day = (date - first).num_days();
            day * 3 >= span && day * 3 <= span * 2
        });
    let count = Decimal::from(history.len() as u64);
    let points: Vec<[Decimal; 3]> = history
        .iter()
        .map(|&(date, value)| {
            let years = Decimal::from((date - today).num_days()) / Decimal::new(36525, 2);
            [years, years * years, value]
        })
        .collect();
    let mut mean = [Decimal::ZERO; 3];
    for point in &points {
        for (sum, v) in mean.iter_mut().zip(point) {
            *sum = sum.checked_add(*v)?;
        }
    }
    let mean = mean.map(|sum| sum / count);
    // Sums about the means, with u = years, w = years² and v = value:
    // u·u, u·w, w·w, u·v and w·v.
    let mut sums = [Decimal::ZERO; 5];
    for point in &points {
        let [u, w, v] = [0, 1, 2].map(|i| point[i] - mean[i]);
        let terms = [(u, u), (u, w), (w, w), (u, v), (w, v)];
        for (sum, (a, b)) in sums.iter_mut().zip(terms) {
            *sum = sum.checked_add(a.checked_mul(b)?)?;
        }
    }
    let [uu, uw, ww, uv, wv] = sums;
    let straight = Curve {
        slope: uv.checked_div(uu)?,
        bend: Decimal::ZERO,
    };
    let curved = || {
        let ratio = uw.checked_div(uu)?;
        let spread = ww.checked_sub(ratio.checked_mul(uw)?)?;
        let bend = wv
            .checked_sub(ratio.checked_mul(uv)?)?
            .checked_div(spread)?;
        let slope = uv.checked_sub(bend.checked_mul(uw)?)?.checked_div(uu)?;
        Some(Curve { slope, bend })
    };
    Some(
        spread_out
            .then(curved)
            .flatten()
            .filter(|c| c.bend > Decimal::ZERO && c.slope >= Decimal::ZERO)
            .unwrap_or(straight),
    )
}

/// `start` carried along `curve` a year at a time, the start included. It ends
/// early if the figures grow past what can be stored.
fn along(start: Decimal, curve: Curve, from: NaiveDate, years: i32) -> Vec<(NaiveDate, Decimal)> {
    let mut points = vec![(from, start)];
    for n in 1..=years {
        let t = Decimal::from(n);
        let value = curve
            .bend
            .checked_mul(t)
            .and_then(|v| v.checked_add(curve.slope))
            .and_then(|v| v.checked_mul(t))
            .and_then(|v| v.checked_add(start))
            .filter(|v| in_range(*v));
        let (Some(value), Some(date)) = (value, years_after(from, n)) else {
            break;
        };
        points.push((date, value.round_dp(6)));
    }
    points
}

/// The years until the first point at or above `target`.
fn years_to(points: &[(NaiveDate, Decimal)], target: Decimal) -> Option<i32> {
    points
        .iter()
        .position(|(_, v)| *v >= target)
        .map(|n| n as i32)
}

fn reach_text(years: Option<i32>, today: NaiveDate, birth_year: Option<i32>) -> String {
    match years {
        None => format!("Not within {MOST_YEARS} years"),
        Some(0) => "Already there".to_string(),
        Some(n) => {
            let year = today.year() + n;
            match birth_year {
                Some(born) => format!("{year} · age {}", year - born),
                None => year.to_string(),
            }
        }
    }
}

/// A round number at or above `highest`, for the top of the axis.
fn axis_top(highest: Decimal) -> Option<Decimal> {
    if highest <= Decimal::ZERO {
        return None;
    }
    let mut unit = Decimal::ONE;
    while unit * Decimal::TEN < highest {
        unit *= Decimal::TEN;
    }
    [10, 12, 15, 20, 25, 30, 40, 50, 60, 80, 100]
        .into_iter()
        .map(|tenths| unit * Decimal::new(tenths, 1))
        .find(|top| *top >= highest)
}

/// The screen as of `today`. `range` is how many years ahead the chart looks:
/// `1`, `3`, `5`, `10` or `20`. `typed` previews
/// fields without saving them.
pub fn projection_screen(
    db: &Db,
    range: &str,
    typed: Option<&ProjectionInput>,
    today: NaiveDate,
) -> ScreenResult<ProjectionScreen> {
    let years = match range {
        "1" => 1,
        "3" => 3,
        "5" => 5,
        "10" => 10,
        "20" => 20,
        _ => return Err(ScreenError::field("range", "Pick 1, 3, 5, 10 or 20 years.")),
    };
    let currency = dashboard_currency_code("display_currency", &dashboard_currency(db)?)?;
    let input = match typed {
        Some(input) => input.clone(),
        None => projection_input_in(db, currency, today)?,
    };
    let fields = read_input(&input, today)?;
    let ledger = Ledger::load(db)?;
    let mut screen = ProjectionScreen {
        display_currency: currency.to_string(),
        input,
        today_value: None,
        reach_saving: None,
        reach_coast: None,
        reach_trend: None,
        chart: None,
        note: None,
    };
    let lines = chart_series(db, &ledger, currency, today)?;
    let off = hidden_lines(db)?;
    let on = |key: &str| !off.iter().any(|k| k == key);

    let show = |value: Decimal| Amount::new(Money::new(value, currency));
    let start = match ledger.net_worth(today, currency) {
        Ok(v) => {
            screen.today_value = Some(Amount::new(v.net_worth));
            v.net_worth.amount
        }
        Err(Error::MissingFxRates { pairs, .. }) => {
            screen.note = Some(missing_rate_note(&pairs, today));
            return Ok(screen);
        }
        Err(other) => return Err(other.into()),
    };
    // Stored figures may need the rate even when net worth doesn't.
    let goals: Option<Vec<GoalSet>> = goal_sets(db)?
        .iter()
        .map(|g| g.in_currency(&ledger, currency, today))
        .collect();
    let mut unconverted = goals.is_none();
    for (key, i) in KEYS.iter().zip(0..) {
        if AMOUNTS.contains(&i)
            && let Some(text) = db.setting(key)?.filter(|t| !t.is_empty())
        {
            let figure = parse_figure(&text)?;
            unconverted |= figure_in(&ledger, figure, currency, today, today).is_none();
        }
    }
    if unconverted {
        screen.note = Some(missing_rate_note(&[(Currency::USD, Currency::CAD)], today));
        return Ok(screen);
    }

    let saving = fields.saving.unwrap_or_default();
    let growth = fields.growth();
    let none = Decimal::ZERO;
    let with_saving = carried(start, saving, growth, none, today, MOST_YEARS);
    let coasting = carried(start, none, growth, none, today, MOST_YEARS);
    if let Some(target) = fields.target {
        let text = |points| reach_text(years_to(points, target), today, fields.birth_year);
        screen.reach_saving = Some(text(&with_saving));
        screen.reach_coast = Some(text(&coasting));
    }

    // History.
    let entry_dates = ledger.entry_dates();
    let first_entry = entry_dates.iter().next().copied();
    let mut dates = history_dates(&entry_dates, ledger.checkin_dates(), today);
    let recorded_today = dates.contains(&today);
    if first_entry.is_some_and(|f| f <= today) {
        dates.insert(today);
    }

    // As many years back as ahead, but not before there is anything to show.
    let first_point = lines.iter().filter_map(|l| l.points.first()).map(|p| p.0);
    let earliest = first_entry
        .into_iter()
        .chain(first_point)
        .min()
        .unwrap_or(today)
        .min(today);
    let from = years_before(today, years).map_or(earliest, |back| back.max(earliest));
    let to = years_after(today, years as i32).unwrap_or(today);
    let shown = |date: NaiveDate| date >= from && date <= to;

    let mut highest = Decimal::MIN;
    let mut line = |points: Vec<(NaiveDate, Decimal)>| -> Vec<ProjectionPoint> {
        points
            .into_iter()
            .filter(|(d, _)| shown(*d))
            .map(|(d, v)| {
                highest = highest.max(v);
                ProjectionPoint {
                    date: d.to_string(),
                    value: show(v),
                }
            })
            .collect()
    };

    let when = |key: &str, points| if on(key) { points } else { Vec::new() };
    let saving_line = line(when("saving", with_saving));
    let coast_line = line(when("coast", coasting));
    let goals: Vec<(NaiveDate, Decimal)> = goals
        .unwrap_or_default()
        .iter()
        .filter_map(|g| Some(g.date).zip(g.net_worth_goal()))
        .collect();
    let any_goals = !goals.is_empty();
    let goal_line = line(when("goals", goals));

    let mut history = Vec::new();
    let mut actual = Vec::new();
    let mut left_out = 0;
    // The trend is fitted to all of history, whatever the chart shows.
    for date in dates {
        match ledger.net_worth(date, currency) {
            Ok(v) => {
                // Today without figures of its own is the last ones carried
                // forward, which would flatten the trend as time passes.
                if date != today || recorded_today {
                    history.push((date, v.net_worth.amount));
                }
                if !on("actual") || !shown(date) {
                    continue;
                }
                actual.push((date, v.net_worth.amount));
            }
            Err(Error::MissingFxRates { .. }) => left_out += i32::from(shown(date)),
            Err(other) => return Err(other.into()),
        }
    }
    // Nothing typed goes into this: only history.
    let curve = fit_curve(&history, today);
    let mut trend = curve.map_or_else(Vec::new, |c| along(start, c, today, MOST_YEARS));
    if let Some(target) = fields.target {
        screen.reach_trend = Some(match curve {
            Some(_) => reach_text(years_to(&trend, target), today, fields.birth_year),
            None => "Under a year of history".to_string(),
        });
    }
    // The chart stops where its year switch does; the reach year looks further.
    trend.truncate(years as usize + 1);
    let actual_line = line(actual);
    let trend_line = line(when("trend", trend));

    let series_lines: Vec<SeriesLine> = lines
        .iter()
        .filter(|l| on(&l.key))
        .map(|l| {
            let points = cut(&l.points, from, to)
                .into_iter()
                .map(|(d, v)| {
                    highest = highest.max(v);
                    SeriesLinePoint {
                        date: d.to_string(),
                        value: show(v),
                        typed: l.typed && l.points.iter().any(|p| p.0 == d),
                    }
                })
                .collect();
            SeriesLine {
                name: l.name.clone(),
                color: l.color,
                points,
            }
        })
        .collect();

    if left_out > 0 {
        screen.note = Some(format!(
            "{left_out} {} left out: no exchange rate.",
            if left_out == 1 { "date" } else { "dates" }
        ));
    }

    if lines.iter().any(|l| l.missing && on(&l.key)) {
        let text = "Some series points are left out: no exchange rate.";
        screen.note = Some(match screen.note.take() {
            Some(note) => format!("{note} {text}"),
            None => text.to_string(),
        });
    }

    let target = fields.target.map(show);
    // With nothing else to scale the chart, the target does.
    if highest <= Decimal::ZERO {
        highest = fields.target.unwrap_or_default();
    }
    let top = axis_top(highest.max(Decimal::ZERO));
    let target_above = fields
        .target
        .zip(top)
        .is_some_and(|(target, top)| target > top);

    let entry = |key: &str, name: String, color: Option<u8>| LegendEntry {
        key: key.to_string(),
        name,
        shown: on(key),
        color,
    };
    let mut legend = vec![entry("actual", "Actual".to_string(), None)];
    if curve.is_some() {
        legend.push(entry("trend", "Trend".to_string(), None));
    }
    legend.extend([
        entry("saving", "Still saving".to_string(), None),
        entry("coast", "Coast".to_string(), None),
    ]);
    if any_goals {
        legend.push(entry("goals", "Milestones".to_string(), None));
    }
    legend.extend(
        lines
            .iter()
            .map(|l| entry(&l.key, l.name.clone(), Some(l.color))),
    );

    screen.chart = Some(ProjectionChart {
        legend,
        birth_year: fields.birth_year,
        from: from.to_string(),
        to: to.to_string(),
        actual: actual_line,
        trend: trend_line,
        saving: saving_line,
        coast: coast_line,
        goals: goal_line,
        series: series_lines,
        target,
        top: top.map(|t| t.normalize().to_string()),
        target_above,
    });
    Ok(screen)
}

#[cfg(test)]
mod tests {
    use super::*;
    use rust_decimal::dec;

    fn day(text: &str) -> NaiveDate {
        text.parse().unwrap()
    }

    #[test]
    fn carries_forward_a_year_at_a_time() {
        let points = carried(
            dec!(1000),
            dec!(100),
            dec!(0.1),
            dec!(0),
            day("2028-02-29"),
            2,
        );
        assert_eq!(
            points,
            vec![
                (day("2028-02-29"), dec!(1000)),
                (day("2029-02-28"), dec!(1200)),
                (day("2030-02-28"), dec!(1420)),
            ]
        );
        assert_eq!(years_to(&points, dec!(1200)), Some(1));
        assert_eq!(years_to(&points, dec!(1000)), Some(0));
        assert_eq!(years_to(&points, dec!(2000)), None);
    }

    #[test]
    fn a_raised_saving_grows_each_year() {
        let points = carried(dec!(0), dec!(100), dec!(0), dec!(0.1), day("2025-01-01"), 3);
        let values: Vec<Decimal> = points.iter().map(|p| p.1).collect();
        assert_eq!(values, [dec!(0), dec!(100), dec!(210), dec!(331)]);
    }

    #[test]
    fn a_line_is_cut_at_the_edges() {
        let points = carried(dec!(100), dec!(100), dec!(0), dec!(0), day("2025-01-01"), 3);
        assert_eq!(
            cut(&points, day("2025-07-02"), day("2026-01-01")),
            vec![
                (day("2025-07-02"), dec!(149.863014)),
                (day("2026-01-01"), dec!(200)),
            ]
        );
    }

    #[test]
    fn stops_before_the_figures_grow_too_large() {
        let points = carried(
            dec!(1000000),
            dec!(0),
            dec!(1),
            dec!(0),
            day("2026-01-01"),
            100,
        );
        assert!(points.len() < 40);
    }

    #[test]
    fn amounts_are_grouped_without_rounding() {
        assert_eq!(grouped(dec!(0.001)), "0.001");
        assert_eq!(grouped(dec!(-1234567.5)), "-1,234,567.5");
        assert_eq!(grouped(dec!(3000)), "3,000");
    }

    /// A point each new year from 2021, ending the day before `today`.
    fn yearly(values: &[Decimal]) -> Vec<(NaiveDate, Decimal)> {
        (2021..)
            .zip(values)
            .map(|(year, v)| (day(&format!("{year}-01-01")), *v))
            .collect()
    }

    #[test]
    fn a_speeding_up_history_is_followed_by_a_curve() {
        // 1,000 + 100 t + 50 t², t in years.
        let history = yearly(&[dec!(1000), dec!(1150), dec!(1400), dec!(1750), dec!(2200)]);
        let curve = fit_curve(&history, day("2025-01-01")).unwrap();
        // Years of 365 and 366 days leave the figures a little off.
        assert!((curve.bend - dec!(50)).abs() < dec!(1));
        assert!((curve.slope - dec!(500)).abs() < dec!(3));
        let points = along(dec!(2200), curve, day("2025-01-01"), 2);
        assert!((points[1].1 - dec!(2750)).abs() < dec!(5));
        assert!((points[2].1 - dec!(3400)).abs() < dec!(10));
    }

    #[test]
    fn a_slowing_or_falling_history_is_followed_by_a_straight_line() {
        let slowing = yearly(&[dec!(1000), dec!(1400), dec!(1700), dec!(1900), dec!(2000)]);
        let curve = fit_curve(&slowing, day("2025-01-01")).unwrap();
        assert_eq!(curve.bend, dec!(0));
        assert_eq!(curve.slope.round(), dec!(250));
        let falling = yearly(&[dec!(3000), dec!(2000), dec!(1200), dec!(600), dec!(200)]);
        let curve = fit_curve(&falling, day("2025-01-01")).unwrap();
        assert_eq!(curve.bend, dec!(0));
        assert!(curve.slope < dec!(0));
    }

    #[test]
    fn two_dates_give_a_straight_line() {
        let history = yearly(&[dec!(1000), dec!(2000)]);
        let curve = fit_curve(&history, day("2022-01-01")).unwrap();
        assert_eq!(curve.bend, dec!(0));
        assert!((curve.slope - dec!(1000)).abs() < dec!(2));
    }

    #[test]
    fn short_or_bunched_history_does_not_curve() {
        let two = [
            (day("2024-01-01"), dec!(1000)),
            (day("2025-03-11"), dec!(2000)),
        ];
        let bunched = [
            (day("2023-01-01"), dec!(10000)),
            (day("2026-01-01"), dec!(12000)),
            (day("2026-01-08"), dec!(12500)),
        ];
        let short = [
            (day("2025-01-01"), dec!(1000)),
            (day("2025-08-01"), dec!(1100)),
            (day("2026-06-01"), dec!(1900)),
        ];
        for history in [&two[..], &bunched[..], &short[..]] {
            let curve = fit_curve(history, day("2026-06-01")).unwrap();
            assert_eq!(curve.bend, dec!(0));
        }
    }

    #[test]
    fn a_long_history_of_large_figures_fits() {
        let history: Vec<_> = (0..1500)
            .map(|week| {
                let date = day("2000-01-01") + chrono::Days::new(7 * week);
                (date, dec!(500000000) + Decimal::from(week * week))
            })
            .collect();
        assert!(fit_curve(&history, day("2029-01-01")).unwrap().bend > dec!(0));
    }

    #[test]
    fn no_curve_from_under_a_year() {
        let short = [
            (day("2025-01-01"), dec!(1000)),
            (day("2025-12-31"), dec!(1100)),
        ];
        assert!(fit_curve(&short, day("2026-01-01")).is_none());
        assert!(fit_curve(&short[..1], day("2026-01-01")).is_none());
    }

    #[test]
    fn the_axis_top_is_round() {
        assert_eq!(axis_top(dec!(920000)), Some(dec!(1000000)));
        assert_eq!(axis_top(dec!(1000001)), Some(dec!(1200000)));
        assert_eq!(axis_top(dec!(0)), None);
    }

    #[test]
    fn reach_is_worded() {
        let today = day("2026-06-30");
        assert_eq!(reach_text(Some(5), today, Some(1980)), "2031 · age 51");
        assert_eq!(reach_text(Some(5), today, None), "2031");
        assert_eq!(reach_text(Some(0), today, None), "Already there");
        assert_eq!(reach_text(None, today, None), "Not within 100 years");
    }
}

//! Why net worth changed between two dates (spec 041): the change split into
//! exchange rate, market prices, property, and money in or out. NeWT stores
//! balances, not transactions, so money in and out is what is left once the
//! other causes are taken out, and the parts always add up to the change.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use chrono::NaiveDate;
use rust_decimal::Decimal;
use serde::Serialize;

use super::update_all::parse_screen_date;
use super::*;
use crate::calc::{Ledger, Line, Valuation};
use crate::db::Db;
use crate::error::Error;
use crate::ids::{AccountId, SecurityId};
use crate::model::{Account, Category, Entry, PartKind, SecurityKind};
use crate::store::Queries;

/// The "Why it changed" screen.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct WhyScreen {
    pub display_currency: String,
    pub today: String,
    /// `None` when there is no snapshot before `to` to compare with.
    pub from: Option<String>,
    pub to: String,
    /// Snapshot dates before today, newest first.
    pub from_choices: Vec<String>,
    /// Today and every snapshot date, newest first.
    pub to_choices: Vec<String>,
    /// Net worth on `from` and `to`, and the difference. `None` without a
    /// `from` or with a missing exchange rate.
    pub start: Option<Amount>,
    pub end: Option<Amount>,
    pub change: Option<Amount>,
    /// Only causes that moved something. Their amounts add up to `change`.
    pub causes: Vec<Cause>,
    /// Where net worth on `from` and on `to` sit along the bars, as
    /// percentages from the left.
    pub start_at: String,
    pub end_at: String,
    /// The scale under the bars.
    pub ticks: Vec<Tick>,
    /// Why nothing can be shown, such as a missing exchange rate.
    pub note: Option<String>,
}

/// One reason net worth moved.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct Cause {
    pub label: String,
    pub detail: String,
    pub amount: Amount,
    /// Worked out from unit prices, not exact.
    pub estimated: bool,
    /// The bar's left edge and width, as percentages: each bar starts where
    /// the one above ended.
    pub bar_left: String,
    pub bar_width: String,
    /// The running total before and after this cause, where the lines joining
    /// the bars go.
    pub bar_from: String,
    pub bar_to: String,
    /// What each account added, largest first.
    pub accounts: Vec<CauseAccount>,
}

/// A round net worth marked on the scale.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct Tick {
    /// Percentage from the left.
    pub at: String,
    pub label: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct CauseAccount {
    pub id: String,
    pub name: String,
    pub amount: Amount,
}

/// The causes, in the order they are listed.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
enum Kind {
    Market,
    Exchange,
    Removed,
    Added,
    Values,
    Money,
    Unsplit,
}

type Split = BTreeMap<Kind, BTreeMap<AccountId, Decimal>>;

/// Splits the change in net worth from `from` to `to`. With no `to`, today;
/// with no `from`, the last snapshot before `to`.
pub fn why_screen(
    db: &Db,
    today: NaiveDate,
    from: Option<&str>,
    to: Option<&str>,
    display_currency: &str,
) -> ScreenResult<WhyScreen> {
    let display = parse_currency("display_currency", display_currency)?;
    let ledger = Ledger::load(db)?;
    let to = match to {
        Some(text) => parse_screen_date(text, today)?,
        None => today,
    };
    let snapshots: Vec<NaiveDate> = ledger.checkin_dates().to_vec();
    let from = match from {
        Some(text) => Some(parse_screen_date(text, today)?),
        None => snapshots.iter().rev().find(|d| **d < to).copied(),
    };
    if from.is_some_and(|from| from >= to) {
        return Err(ScreenError::field(
            "from",
            "Pick a date before the end date.",
        ));
    }

    let newest = |dates: BTreeSet<NaiveDate>| -> Vec<String> {
        dates.iter().rev().map(|d| d.to_string()).collect()
    };
    let mut screen = WhyScreen {
        display_currency: display.to_string(),
        today: today.to_string(),
        from: from.map(|d| d.to_string()),
        to: to.to_string(),
        from_choices: newest(snapshots.iter().filter(|d| **d < today).copied().collect()),
        to_choices: newest(snapshots.iter().copied().chain([today]).collect()),
        start: None,
        end: None,
        change: None,
        causes: Vec::new(),
        start_at: "0".to_string(),
        end_at: "0".to_string(),
        ticks: Vec::new(),
        note: None,
    };
    let Some(from) = from else {
        screen.note = Some("No earlier snapshot to compare with.".to_string());
        return Ok(screen);
    };

    let values = ledger
        .net_worth(from, display)
        .and_then(|a| Ok((a, ledger.net_worth(to, display)?)));
    let (before, after) = match values {
        Ok(v) => v,
        Err(Error::MissingFxRates { date, pairs }) => {
            screen.note = Some(missing_rate_note(&pairs, date));
            return Ok(screen);
        }
        Err(other) => return Err(other.into()),
    };
    let change = after.net_worth - before.net_worth;
    screen.start = Some(Amount::new(before.net_worth));
    screen.end = Some(Amount::new(after.net_worth));
    screen.change = Some(signed_amount(change));

    let accounts: HashMap<AccountId, Account> =
        db.accounts()?.into_iter().map(|a| (a.id, a)).collect();
    let split = split_change(db, &ledger, &accounts, &before, &after)?;
    let rates = rate_text(&ledger, &before, &after);
    draw(
        &mut screen,
        causes(split, &accounts, &rates),
        before.net_worth,
        after.net_worth,
    );
    Ok(screen)
}

/// One account's side of the comparison.
#[derive(Default)]
struct Side<'a> {
    lines: Vec<&'a Line>,
    entry: Option<&'a Entry>,
}

impl Side<'_> {
    fn net(&self) -> Decimal {
        self.lines.iter().map(|l| l.net.amount).sum()
    }

    /// What the account's parts of one kind come to, in the display currency.
    fn of(&self, kind: PartKind) -> Decimal {
        self.lines
            .iter()
            .filter(|l| l.kind == kind)
            .map(|l| l.net.amount)
            .sum()
    }
}

fn sides<'a>(ledger: &'a Ledger, v: &'a Valuation) -> HashMap<AccountId, Side<'a>> {
    let mut sides: HashMap<AccountId, Side<'a>> = HashMap::new();
    for line in &v.lines {
        let side = sides.entry(line.account_id).or_default();
        side.lines.push(line);
        side.entry = ledger.latest_entry(line.account_id, v.date);
    }
    sides
}

/// Units and value of each security held as units, in its own currency.
fn units(
    entry: Option<&Entry>,
    invested: &HashSet<SecurityId>,
) -> BTreeMap<SecurityId, (Decimal, Decimal)> {
    let mut held: BTreeMap<SecurityId, (Decimal, Decimal)> = BTreeMap::new();
    let without: HashSet<SecurityId> = entry
        .iter()
        .flat_map(|e| &e.holdings)
        .filter(|h| h.quantity.is_none_or(|q| q <= Decimal::ZERO))
        .map(|h| h.security_id)
        .collect();
    for h in entry.iter().flat_map(|e| &e.holdings) {
        if let Some(q) = h.quantity
            && !without.contains(&h.security_id)
            && invested.contains(&h.security_id)
        {
            let at = held.entry(h.security_id).or_default();
            at.0 += q;
            at.1 += h.value;
        }
    }
    held
}

/// What each account added to the change, by cause.
fn split_change(
    db: &Db,
    ledger: &Ledger,
    accounts: &HashMap<AccountId, Account>,
    before: &Valuation,
    after: &Valuation,
) -> ScreenResult<Split> {
    // General securities are not in `securities()`, so they never have units.
    let securities: HashMap<_, _> = db.securities()?.into_iter().map(|s| (s.id, s)).collect();
    let invested: HashSet<SecurityId> = securities
        .values()
        .filter(|s| s.kind == SecurityKind::Invested)
        .map(|s| s.id)
        .collect();
    let old = sides(ledger, before);
    let new = sides(ledger, after);
    let ids: BTreeSet<AccountId> = old.keys().chain(new.keys()).copied().collect();
    let empty = Side::default();

    // Property and vehicles that left or arrived, and their types.
    let asset = |side: &Side| {
        side.lines.iter().any(|l| l.category == Category::Asset)
            && !side.of(PartKind::Other).is_zero()
    };
    let moved = |from: &HashMap<AccountId, Side>, to: &HashMap<AccountId, Side>| {
        from.iter()
            .filter(|(id, side)| {
                asset(side) && to.get(id).is_none_or(|s| s.of(PartKind::Other).is_zero())
            })
            .map(|(id, _)| *id)
            .collect::<HashSet<_>>()
    };
    let removed = moved(&old, &new);
    let added = moved(&new, &old);
    // Loans paid off or taken out along with them.
    let loans_with = |v: &Valuation,
                      assets: &HashSet<AccountId>,
                      other: &HashMap<AccountId, Side>|
     -> ScreenResult<HashSet<AccountId>> {
        let types: HashSet<_> = assets
            .iter()
            // Not an account that only has some such value among its money.
            .filter(|id| {
                old.get(id)
                    .into_iter()
                    .chain(new.get(id))
                    .all(|s| s.lines.iter().all(|l| l.kind == PartKind::Other))
            })
            .filter_map(|id| accounts.get(id).map(|a| a.type_id))
            .collect();
        Ok(ledger
            .netted_loans(v)?
            .into_iter()
            .filter(|l| types.contains(&l.asset_type))
            .map(|l| l.account_id)
            .filter(|id| other.get(id).is_none_or(|s| s.net().is_zero()))
            .collect())
    };
    let paid_off = loans_with(before, &removed, &new)?;
    let taken_out = loans_with(after, &added, &old)?;

    let mut split: Split = BTreeMap::new();
    for id in ids {
        let a = old.get(&id).unwrap_or(&empty);
        let b = new.get(&id).unwrap_or(&empty);
        let mut rest = b.net() - a.net();
        let mut add = |kind: Kind, amount: Decimal| {
            *split.entry(kind).or_default().entry(id).or_default() += amount;
        };
        // A line's amount at the end date's rate, signed as it counts.
        let at_end = |line: &Line| {
            let sign = match line.category {
                Category::Asset => Decimal::ONE,
                Category::Liability => Decimal::NEGATIVE_ONE,
            };
            ledger
                .convert(after.date, line.amount, after.currency)
                .map(|m| sign * m.amount * line.ownership)
        };

        // What the new rate did to what was held at the start.
        let exchange: Decimal = a
            .lines
            .iter()
            .filter(|l| l.amount.currency != before.currency)
            .filter_map(|l| Some(at_end(l)? - l.net.amount))
            .sum::<Decimal>()
            .round_dp(6);
        add(Kind::Exchange, exchange);
        rest -= exchange;

        if paid_off.contains(&id) {
            add(Kind::Removed, rest);
            continue;
        }
        if taken_out.contains(&id) {
            add(Kind::Added, rest);
            continue;
        }
        if a.lines
            .iter()
            .chain(&b.lines)
            .any(|l| l.category == Category::Liability)
        {
            add(Kind::Money, rest);
            continue;
        }
        let values = b.of(PartKind::Other)
            - (a.of(PartKind::Other) + {
                // The rate's part of it is already counted.
                a.lines
                    .iter()
                    .filter(|l| l.kind == PartKind::Other)
                    .filter_map(|l| Some(at_end(l)? - l.net.amount))
                    .sum::<Decimal>()
            });
        let values_kind = if removed.contains(&id) {
            Kind::Removed
        } else if added.contains(&id) {
            Kind::Added
        } else {
            Kind::Values
        };
        add(values_kind, values.round_dp(6));
        rest -= values.round_dp(6);

        // Price moves of what is held in units on both dates.
        let was = units(a.entry, &invested);
        let is = units(b.entry, &invested);
        let own = a.entry.map_or(Decimal::ZERO, |e| e.ownership.value());
        let own_new = b.entry.map_or(Decimal::ZERO, |e| e.ownership.value());
        let in_display = |date, amount, security: &SecurityId| {
            let money = Money::new(amount, securities[security].currency);
            ledger
                .convert(date, money, after.currency)
                .map_or(Decimal::ZERO, |m| m.amount)
        };
        let mut market = Decimal::ZERO;
        for (security, (q0, v0)) in &was {
            let Some((q1, v1)) = is.get(security) else {
                continue;
            };
            let price_change = *v1 / *q1 - *v0 / *q0;
            market += in_display(after.date, *q0 * price_change * own, security);
        }
        add(Kind::Market, market.round_dp(6));
        rest -= market.round_dp(6);

        // What units account for on one date: securities held in units on
        // both, or bought or sold outright. One held on both but with units on
        // only one is not covered.
        let covered = |held: &BTreeMap<SecurityId, (Decimal, Decimal)>,
                       other: &BTreeMap<SecurityId, (Decimal, Decimal)>,
                       other_entry: Option<&Entry>,
                       own: Decimal| {
            held.iter()
                .filter(|(s, _)| {
                    other.contains_key(s)
                        || !other_entry
                            .is_some_and(|e| e.holdings.iter().any(|h| h.security_id == **s))
                })
                .map(|(s, (_, v))| in_display(after.date, *v * own, s))
                .sum::<Decimal>()
        };
        // The other investments: price and new money can't be told apart,
        // unless there were none on one of the dates.
        let new_invested = b.of(PartKind::Invested);
        if !a.of(PartKind::Invested).is_zero() && !new_invested.is_zero() {
            let old_at_end: Decimal = a
                .lines
                .iter()
                .filter(|l| l.kind == PartKind::Invested)
                .filter_map(|l| at_end(l))
                .sum();
            let unsplit = ((new_invested - covered(&is, &was, a.entry, own_new))
                - (old_at_end - covered(&was, &is, b.entry, own)))
            .round_dp(6);
            add(Kind::Unsplit, unsplit);
            rest -= unsplit;
        }
        add(Kind::Money, rest);
    }
    Ok(split)
}

/// "USD to CAD 1.3600 → 1.3900" for each foreign currency held at the start.
fn rate_text(ledger: &Ledger, before: &Valuation, after: &Valuation) -> String {
    let foreign: BTreeSet<Currency> = before
        .lines
        .iter()
        .map(|l| l.amount.currency)
        .filter(|c| *c != before.currency)
        .collect();
    foreign
        .into_iter()
        .filter_map(|c| {
            let was = ledger.fx().rate(before.date, c, before.currency)?;
            let is = ledger.fx().rate(after.date, c, after.currency)?;
            Some(format!(
                "{c} to {} {} → {}",
                before.currency,
                was.rate.round_dp(4),
                is.rate.round_dp(4)
            ))
        })
        .collect::<Vec<_>>()
        .join(", ")
}

/// A row before its bar is placed.
struct Row {
    kind: Kind,
    label: &'static str,
    detail: String,
    total: Decimal,
    accounts: Vec<(AccountId, String, Decimal)>,
}

/// The causes that moved something, in order.
fn causes(split: Split, accounts: &HashMap<AccountId, Account>, rates: &str) -> Vec<Row> {
    let shown = |d: &Decimal| !d.round_dp(2).is_zero();
    let name = |id: &AccountId| {
        accounts
            .get(id)
            .map_or_else(String::new, |a| a.name.clone())
    };
    let mut found: Vec<Row> = Vec::new();
    for (kind, by_account) in split {
        let total: Decimal = by_account.values().copied().sum();
        if !shown(&total) {
            continue;
        }
        let mut each: Vec<(AccountId, Decimal)> =
            by_account.into_iter().filter(|(_, v)| shown(v)).collect();
        each.sort_by(|x, y| {
            y.1.abs()
                .cmp(&x.1.abs())
                .then_with(|| name(&x.0).cmp(&name(&y.0)))
        });
        let (label, detail) = match kind {
            Kind::Market => ("Market prices", "From the units held on both dates"),
            Kind::Exchange => ("Exchange rate", rates),
            Kind::Removed => ("Sold or removed", "Property or vehicles, with their loans"),
            Kind::Added => ("Bought or added", "Property or vehicles, with their loans"),
            Kind::Values => ("Property and vehicle values", "As you updated them"),
            Kind::Money => (
                "Money in and out",
                "Pay, sale money and dividends, less spending. Moves between accounts cancel",
            ),
            Kind::Unsplit => (
                "Investments without units",
                "Growth and new money can't be told apart",
            ),
        };
        found.push(Row {
            kind,
            label,
            detail: detail.to_string(),
            total,
            accounts: each.into_iter().map(|(id, v)| (id, name(&id), v)).collect(),
        });
    }

    found
}

/// The step between ticks: 1, 2 or 5 times a power of ten, the smallest that
/// covers `span` in four.
fn tick_step(span: Decimal) -> Decimal {
    let mut unit = Decimal::ONE;
    loop {
        for times in [1, 2, 5] {
            let step = unit * Decimal::from(times);
            if step * Decimal::from(4) >= span {
                return step;
            }
        }
        unit *= Decimal::TEN;
    }
}

/// "$3.95M", "$950k" or "$500", with as many places as the step needs.
fn tick_label(value: Decimal, step: Decimal) -> String {
    let sign = if value < Decimal::ZERO { "-" } else { "" };
    let value = value.abs();
    let (unit, suffix) = [(1_000_000, "M"), (1_000, "k")]
        .into_iter()
        .map(|(u, s)| (Decimal::from(u), s))
        .find(|(unit, _)| value >= *unit)
        .unwrap_or((Decimal::ONE, ""));
    let places = (step / unit).normalize().scale();
    let shown = value / unit;
    format!("{sign}${shown:.0$}{suffix}", places as usize)
}

/// Places the bars and the scale. The scale runs between round net worths
/// around everything the running total passes through.
fn draw(screen: &mut WhyScreen, rows: Vec<Row>, start: Money, end: Money) {
    let currency = start.currency;
    let (start, end) = (start.amount, end.amount);
    let (mut low, mut high, mut at) = (start.min(end), start.max(end), start);
    for row in &rows {
        at += row.total;
        low = low.min(at);
        high = high.max(at);
    }
    let step = tick_step(if high > low { high - low } else { Decimal::ONE });
    let first = (low / step).floor() * step;
    let mut last = (high / step).ceil() * step;
    if last <= first {
        last = first + step;
    }
    let span = last - first;
    let percent = |v: Decimal| (v * Decimal::ONE_HUNDRED / span).round_dp(2).normalize();
    let place = |v: Decimal| percent(v - first).to_string();

    screen.start_at = place(start);
    screen.end_at = place(end);
    let mut tick = first;
    while tick <= last {
        screen.ticks.push(Tick {
            at: place(tick),
            label: tick_label(tick, step),
        });
        tick += step;
    }
    let signed = |v: Decimal| signed_amount(Money::new(v, currency));
    let mut at = start;
    screen.causes = rows
        .into_iter()
        .map(|row| {
            let from = at;
            at += row.total;
            Cause {
                label: row.label.to_string(),
                detail: row.detail,
                amount: signed(row.total),
                estimated: row.kind == Kind::Market,
                bar_left: place(from.min(at)),
                bar_width: percent(row.total.abs()).to_string(),
                bar_from: place(from),
                bar_to: place(at),
                accounts: row
                    .accounts
                    .into_iter()
                    .map(|(id, name, v)| CauseAccount {
                        id: id.to_string(),
                        name,
                        amount: signed(v),
                    })
                    .collect(),
            }
        })
        .collect();
}

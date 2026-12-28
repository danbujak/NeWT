//! The History screen (spec 028): every balance entry of every account in one
//! table, a column per account and a row per date, with bulk delete and undo.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use chrono::NaiveDate;
use rust_decimal::Decimal;
use serde::Serialize;

use super::accounts::signed;
use super::dashboard::history_dates;
use super::*;
use crate::calc::Ledger;
use crate::db::Db;
use crate::error::Error;
use crate::ids::{AccountId, EntryId};
use crate::model::{Account, Category, Entry};
use crate::store::Queries;

/// The History screen.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct HistoryScreen {
    pub today: String,
    /// The display currency, which the net worth column is in.
    pub currency: String,
    /// Columns, in display order.
    pub accounts: Vec<HistoryAccount>,
    /// Newest first.
    pub rows: Vec<HistoryRow>,
}

/// One column.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct HistoryAccount {
    pub id: String,
    pub name: String,
    pub institution: Option<String>,
    /// Last 4 digits.
    pub number_hint: Option<String>,
    pub currency: String,
    pub closed: bool,
}

/// One date.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct HistoryRow {
    pub date: String,
    /// A live check-in is on this date.
    pub snapshot: bool,
    /// The History notes on this date.
    pub notes: Vec<String>,
    /// Net worth on this date in the display currency, such as `12,000.00`.
    /// `None` when an exchange rate is missing.
    pub net_worth: Option<String>,
    /// The net worth charts draw this date (spec 011), or it has a snapshot or
    /// is today. Otherwise its check-in can be half entered.
    pub settled: bool,
    /// One list per account column; empty when the account has no entry.
    pub cells: Vec<Vec<HistoryCell>>,
}

/// One entry.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct HistoryCell {
    pub entry_id: String,
    /// `12,000.00`, or `10,000.00 CAD + 500.00 USD` when the entry has lines
    /// in more than one currency.
    pub balance: String,
    /// The change from the account's previous entry, one per currency. Empty
    /// for the account's first entry.
    pub changes: Vec<HistoryChange>,
    pub notes: Option<String>,
    /// The entry has a check-in (from the import).
    pub linked_to_snapshot: bool,
}

/// How much a balance moved since the account's previous entry.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct HistoryChange {
    /// `+2,000.00`, `-650.00` or `0.00`, with the currency code after it when
    /// either entry has lines in more than one currency or another currency.
    pub text: String,
    pub direction: ChangeDirection,
}

/// Which way a balance moved. A debt is a negative balance, so paying it down
/// is `Up`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum ChangeDirection {
    Up,
    Down,
    Same,
}

/// What deleting a selection would do, worked out without writing.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct DeleteCheck {
    pub entries: u32,
    pub dates: u32,
    pub accounts: u32,
    pub linked_to_snapshots: u32,
    /// Dates of snapshots whose net worth would change.
    pub snapshots_changed: Vec<String>,
    /// Names of accounts left with no entry at all.
    pub accounts_emptied: Vec<String>,
}

/// An entry's signed balance in each of its currencies, the account's own
/// currency first. An entry with no lines is zero in the account's currency.
type Balances = BTreeMap<(bool, String), Decimal>;

fn balances(account: &Account, category: Category, e: &Entry) -> Balances {
    let mut by_currency = Balances::new();
    for part in &e.parts {
        let money = signed(category, part.value);
        let other = part.value.currency != account.currency;
        *by_currency
            .entry((other, part.value.currency.to_string()))
            .or_default() += money.amount;
    }
    if by_currency.is_empty() {
        by_currency.insert((false, account.currency.to_string()), Decimal::ZERO);
    }
    by_currency
}

/// The balance as the Accounts list shows it.
fn balance_text(by_currency: &Balances) -> String {
    let many = by_currency.len() > 1;
    by_currency
        .iter()
        .map(|((_, code), amount)| {
            if many {
                format!("{} {code}", money_text(*amount))
            } else {
                money_text(*amount)
            }
        })
        .collect::<Vec<_>>()
        .join(" + ")
}

/// The change from `before` to `now`, currency by currency. A currency only one
/// side has counts as zero on the other.
fn changes(before: &Balances, now: &Balances) -> Vec<HistoryChange> {
    let currencies: BTreeSet<&(bool, String)> = before.keys().chain(now.keys()).collect();
    let name = currencies.len() > 1 || currencies.iter().any(|(other, _)| *other);
    currencies
        .into_iter()
        .map(|key| {
            let zero = Decimal::ZERO;
            // Rounded as the balances are shown, so the change matches them.
            let amount = now.get(key).unwrap_or(&zero).round_dp(2)
                - before.get(key).unwrap_or(&zero).round_dp(2);
            let (sign, direction) = if amount.is_zero() {
                ("", ChangeDirection::Same)
            } else if amount.is_sign_positive() {
                ("+", ChangeDirection::Up)
            } else {
                ("", ChangeDirection::Down)
            };
            let mut text = format!("{sign}{}", money_text(amount));
            if name {
                text = format!("{text} {}", key.1);
            }
            HistoryChange { text, direction }
        })
        .collect()
}

fn parse_entry_ids(ids: &[String]) -> ScreenResult<Vec<EntryId>> {
    if ids.is_empty() {
        return Err(ScreenError::general("select at least one entry"));
    }
    let mut out = Vec::new();
    for id in ids {
        let id: EntryId = id
            .trim()
            .parse()
            .map_err(|_| ScreenError::general("this entry no longer exists"))?;
        if !out.contains(&id) {
            out.push(id);
        }
    }
    Ok(out)
}

fn parse_display(code: &str) -> ScreenResult<Currency> {
    Currency::new(&code.trim().to_uppercase()).map_err(|_| {
        ScreenError::field(
            "display_currency",
            "enter a 3-letter currency code such as CAD",
        )
    })
}

/// The table: every entry of every account, and net worth on each date.
pub fn history_screen(
    db: &Db,
    today: NaiveDate,
    display_currency: &str,
) -> ScreenResult<HistoryScreen> {
    let display = parse_display(display_currency)?;
    let entries = db.entries()?;
    let ledger = Ledger::with_entries(db, entries.clone())?;
    let types: HashMap<_, _> = db.account_types()?.into_iter().map(|t| (t.id, t)).collect();
    let groups: HashMap<_, _> = db.groups()?.into_iter().map(|g| (g.id, g.name)).collect();
    let checkins: BTreeSet<NaiveDate> = db.checkins()?.into_iter().map(|c| c.date).collect();
    let history_notes = history_notes(db)?;

    // Each account's entries, oldest first, judged against the whole history.
    let mut by_account: HashMap<AccountId, Vec<Entry>> = HashMap::new();
    for entry in entries {
        by_account.entry(entry.account_id).or_default().push(entry);
    }

    let mut accounts = db.accounts()?;
    accounts.sort_by_cached_key(|a| {
        let (order, type_name) = types
            .get(&a.type_id)
            .map_or((i64::MAX, String::new()), |t| {
                (t.sort_order, t.name.clone())
            });
        let group = a.group_id.and_then(|g| groups.get(&g)).cloned();
        (
            order,
            type_name,
            group.is_none(),
            group.unwrap_or_default().to_lowercase(),
            a.sort_order,
            a.name.to_lowercase(),
            a.id,
        )
    });

    let mut columns: Vec<(&Account, Category)> = Vec::new();
    let mut closed_columns: Vec<(&Account, Category)> = Vec::new();
    for account in &accounts {
        let category = types
            .get(&account.type_id)
            .ok_or_else(|| Error::Corrupt(format!("account {} has an unknown type", account.id)))?
            .category;
        if account.closed_on.is_none() {
            columns.push((account, category));
        } else if by_account.contains_key(&account.id) {
            closed_columns.push((account, category));
        }
    }
    columns.extend(closed_columns);

    let mut rows: BTreeMap<NaiveDate, Vec<Vec<HistoryCell>>> = BTreeMap::new();
    for (col, (account, category)) in columns.iter().enumerate() {
        let mut list = by_account.get(&account.id).cloned().unwrap_or_default();
        list.sort_by_key(|e| (e.date, e.id));
        let mut previous: Option<Balances> = None;
        for entry in &list {
            let now = balances(account, *category, entry);
            let change = previous
                .as_ref()
                .map_or_else(Vec::new, |b| changes(b, &now));
            rows.entry(entry.date)
                .or_insert_with(|| vec![Vec::new(); columns.len()])[col]
                .push(HistoryCell {
                    entry_id: entry.id.to_string(),
                    balance: balance_text(&now),
                    changes: change,
                    notes: entry.notes.clone(),
                    linked_to_snapshot: entry.checkin_id.is_some(),
                });
            previous = Some(now);
        }
    }

    let checkin_list: Vec<NaiveDate> = checkins.iter().copied().collect();
    let drawn = history_dates(&ledger.entry_dates(), &checkin_list, today);
    let mut out = Vec::with_capacity(rows.len());
    for (date, cells) in rows.into_iter().rev() {
        let net_worth = match ledger.net_worth(date, display) {
            Ok(v) => Some(money_text(v.net_worth.amount)),
            Err(Error::MissingFxRates { .. }) => None,
            Err(other) => return Err(other.into()),
        };
        out.push(HistoryRow {
            date: date.to_string(),
            snapshot: checkins.contains(&date),
            notes: history_notes.get(&date).cloned().unwrap_or_default(),
            net_worth,
            settled: date == today || checkins.contains(&date) || drawn.contains(&date),
            cells,
        });
    }

    Ok(HistoryScreen {
        today: today.to_string(),
        currency: display.to_string(),
        accounts: columns
            .iter()
            .map(|(a, _)| HistoryAccount {
                id: a.id.to_string(),
                name: a.name.clone(),
                institution: a.institution.clone(),
                number_hint: a.number_hint.clone(),
                currency: a.currency.to_string(),
                closed: a.closed_on.is_some(),
            })
            .collect(),
        rows: out,
    })
}

/// What deleting these entries would do. Writes nothing.
pub fn check_delete_entries(
    db: &Db,
    ids: &[String],
    display_currency: &str,
) -> ScreenResult<DeleteCheck> {
    let ids = parse_entry_ids(ids)?;
    let display = parse_display(display_currency)?;
    let all = db.entries()?;
    let mut picked: Vec<&Entry> = Vec::new();
    for id in &ids {
        picked.push(
            all.iter()
                .find(|e| e.id == *id)
                .ok_or_else(|| ScreenError::general("this entry no longer exists"))?,
        );
    }
    let picked_ids: HashSet<EntryId> = ids.iter().copied().collect();
    let dates: BTreeSet<NaiveDate> = picked.iter().map(|e| e.date).collect();
    let account_ids: BTreeSet<AccountId> = picked.iter().map(|e| e.account_id).collect();
    let linked = picked.iter().filter(|e| e.checkin_id.is_some()).count() as u32;

    let mut emptied: Vec<String> = Vec::new();
    for account in db.accounts()? {
        if account_ids.contains(&account.id)
            && all
                .iter()
                .filter(|e| e.account_id == account.id)
                .all(|e| picked_ids.contains(&e.id))
        {
            emptied.push(account.name);
        }
    }
    emptied.sort();

    let before = Ledger::load(db)?;
    let after = before.clone().without_entries(&picked_ids);
    let earliest = dates.iter().next().copied();
    let mut changed = Vec::new();
    for date in before
        .checkin_dates()
        .iter()
        .filter(|d| Some(**d) >= earliest)
    {
        let was = before.net_worth(*date, display).ok().map(|v| v.net_worth);
        let now = after.net_worth(*date, display).ok().map(|v| v.net_worth);
        let differs = match (was, now) {
            (None, None) => false,
            (a, b) => a != b,
        };
        if differs {
            changed.push(date.to_string());
        }
    }

    Ok(DeleteCheck {
        entries: picked.len() as u32,
        dates: dates.len() as u32,
        accounts: account_ids.len() as u32,
        linked_to_snapshots: linked,
        snapshots_changed: changed,
        accounts_emptied: emptied,
    })
}

/// Deletes the entries (with holdings and parts) in one write. All or
/// nothing. Returns the IDs deleted, for Undo.
pub fn delete_entries(db: &mut Db, ids: &[String]) -> ScreenResult<Vec<String>> {
    let ids = parse_entry_ids(ids)?;
    for id in &ids {
        db.entry(*id)
            .map_err(|_| ScreenError::general("this entry no longer exists"))?;
    }
    db.write(|w| {
        for id in &ids {
            w.delete_entry(*id)?;
        }
        Ok(())
    })?;
    Ok(ids.iter().map(|i| i.to_string()).collect())
}

/// Undoes [`delete_entries`]: restores each entry that is deleted and whose
/// account is live (and free on that date) in one write. Returns the count
/// restored.
pub fn restore_entries(db: &mut Db, ids: &[String]) -> ScreenResult<u32> {
    let ids = parse_entry_ids(ids)?;
    let restored = db.write(|w| {
        let mut count = 0u32;
        for id in &ids {
            match w.restore_entry(*id) {
                Ok(()) => count += 1,
                // Not deleted, its account gone, or the date taken again:
                // skipped before anything is written for that entry.
                Err(Error::NotFound { .. } | Error::Invalid { .. }) => {}
                Err(other) => return Err(other),
            }
        }
        Ok(count)
    })?;
    Ok(restored)
}

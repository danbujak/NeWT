//! The History screen (spec 028): every balance entry of every account in one
//! table, a column per account and a row per date, with bulk delete and undo.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use chrono::NaiveDate;
use rust_decimal::Decimal;
use serde::Serialize;

use super::accounts::signed;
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
    /// The start of the range shown, `None` for all.
    pub from: Option<String>,
    /// The date of the oldest entry in the database.
    pub earliest: Option<String>,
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
    pub same_as_previous: bool,
    pub holdings: bool,
    pub notes: Option<String>,
    /// The entry has a check-in (from the import).
    pub linked_to_snapshot: bool,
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

/// The balance an entry stands for, to compare two entries: its lines by kind
/// and currency, holdings by security, ownership and book value.
type Signature = (
    Vec<(String, String, Decimal)>,
    Vec<(String, Decimal)>,
    Decimal,
    Option<Decimal>,
);

fn signature(e: &Entry) -> Signature {
    let mut parts: Vec<_> = e
        .parts
        .iter()
        .map(|p| {
            (
                p.kind.to_string(),
                p.value.currency.to_string(),
                p.value.amount,
            )
        })
        .collect();
    parts.sort();
    let mut holdings: Vec<_> = e
        .holdings
        .iter()
        .map(|h| (h.security_id.to_string(), h.value))
        .collect();
    holdings.sort();
    (parts, holdings, e.ownership.value(), e.book_value)
}

/// The entry's balance as the Accounts list shows it: the account's own
/// currency first, any other currency after it.
fn balance_text(account: &Account, category: Category, e: &Entry) -> String {
    let mut by_currency: BTreeMap<(bool, String), Decimal> = BTreeMap::new();
    for part in &e.parts {
        let money = signed(category, part.value);
        let own = part.value.currency != account.currency;
        *by_currency
            .entry((own, part.value.currency.to_string()))
            .or_default() += money.amount;
    }
    if by_currency.is_empty() {
        return money_text(Decimal::ZERO);
    }
    let many = by_currency.len() > 1;
    by_currency
        .into_iter()
        .map(|((_, code), amount)| {
            if many {
                format!("{} {code}", money_text(amount))
            } else {
                money_text(amount)
            }
        })
        .collect::<Vec<_>>()
        .join(" + ")
}

fn parse_from(text: &str) -> ScreenResult<NaiveDate> {
    NaiveDate::parse_from_str(text.trim(), "%Y-%m-%d")
        .map_err(|_| ScreenError::field("from", "enter a date such as 2026-01-31"))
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

/// The start of the range the screen opens with: the same day a year before
/// `today`.
pub fn default_history_from(today: NaiveDate) -> NaiveDate {
    crate::calc::years_before(today, 1).unwrap_or(today)
}

/// The table for what the screen asked: everything when `all`, else from
/// `from`, else the last 12 months.
pub fn history_for(
    db: &Db,
    from: Option<&str>,
    all: bool,
    today: NaiveDate,
) -> ScreenResult<HistoryScreen> {
    if all {
        return history_screen(db, None, today);
    }
    let start = match from.filter(|t| !t.trim().is_empty()) {
        Some(text) => text.to_string(),
        None => default_history_from(today).to_string(),
    };
    history_screen(db, Some(&start), today)
}

/// The table, from `from` (or all of history when `None`).
pub fn history_screen(
    db: &Db,
    from: Option<&str>,
    today: NaiveDate,
) -> ScreenResult<HistoryScreen> {
    let from_date = from
        .filter(|t| !t.trim().is_empty())
        .map(parse_from)
        .transpose()?;
    let types: HashMap<_, _> = db.account_types()?.into_iter().map(|t| (t.id, t)).collect();
    let groups: HashMap<_, _> = db.groups()?.into_iter().map(|g| (g.id, g.name)).collect();
    let checkins: BTreeSet<NaiveDate> = db.checkins()?.into_iter().map(|c| c.date).collect();

    // Each account's entries, oldest first, judged against the whole history.
    let mut by_account: HashMap<AccountId, Vec<Entry>> = HashMap::new();
    for entry in db.entries()? {
        by_account.entry(entry.account_id).or_default().push(entry);
    }
    let earliest = by_account
        .values()
        .flat_map(|l| l.iter().map(|e| e.date))
        .min();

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
        let has_entry_in_range = by_account
            .get(&account.id)
            .is_some_and(|l| l.iter().any(|e| from_date.is_none_or(|f| e.date >= f)));
        if account.closed_on.is_none() {
            columns.push((account, category));
        } else if has_entry_in_range {
            closed_columns.push((account, category));
        }
    }
    columns.extend(closed_columns);

    let mut rows: BTreeMap<NaiveDate, Vec<Vec<HistoryCell>>> = BTreeMap::new();
    for (col, (account, category)) in columns.iter().enumerate() {
        let mut list = by_account.get(&account.id).cloned().unwrap_or_default();
        list.sort_by_key(|e| (e.date, e.id));
        let mut previous: Option<Signature> = None;
        for entry in &list {
            let sig = signature(entry);
            let same = previous.as_ref() == Some(&sig);
            previous = Some(sig);
            if from_date.is_some_and(|f| entry.date < f) {
                continue;
            }
            rows.entry(entry.date)
                .or_insert_with(|| vec![Vec::new(); columns.len()])[col]
                .push(HistoryCell {
                    entry_id: entry.id.to_string(),
                    balance: balance_text(account, *category, entry),
                    same_as_previous: same,
                    holdings: !entry.holdings.is_empty(),
                    notes: entry.notes.clone(),
                    linked_to_snapshot: entry.checkin_id.is_some(),
                });
        }
    }

    Ok(HistoryScreen {
        today: today.to_string(),
        from: from_date.map(|d| d.to_string()),
        earliest: earliest.map(|d| d.to_string()),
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
        rows: rows
            .into_iter()
            .rev()
            .map(|(date, cells)| HistoryRow {
                date: date.to_string(),
                snapshot: checkins.contains(&date),
                cells,
            })
            .collect(),
    })
}

/// What deleting these entries would do. Writes nothing.
pub fn check_delete_entries(
    db: &Db,
    ids: &[String],
    display_currency: &str,
) -> ScreenResult<DeleteCheck> {
    let ids = parse_entry_ids(ids)?;
    let display = Currency::new(&display_currency.trim().to_uppercase()).map_err(|_| {
        ScreenError::field(
            "display_currency",
            "enter a 3-letter currency code such as CAD",
        )
    })?;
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

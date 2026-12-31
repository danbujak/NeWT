//! Merging one account into another with its history (specs 017 and 018),
//! for example folding an account that only held a brokerage's cash into the
//! brokerage's main account.
//!
//! The merge runs in one write. Before it commits, it computes net worth and
//! the totals by part kind on every merge date and check-in date, before and
//! after, and fails (so nothing is saved) if any of them moved.

use std::collections::{BTreeMap, BTreeSet};

use chrono::NaiveDate;
use rust_decimal::Decimal;

use crate::calc::{Ledger, RollupBy, RollupKey};
use crate::db::Writer;
use crate::error::{Error, Result};
use crate::ids::{AccountId, CheckinId};
use crate::model::{Account, Annotation, Entry, EntryPart, PartKind};
use crate::money::{Currency, Money};
use crate::store::Queries;

/// The target's parts on one merge date.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MergedDate {
    pub date: NaiveDate,
    /// The target's parts in force on the date before the merge (empty when
    /// it had no entry yet).
    pub before: Vec<Money>,
    /// Its parts after the merge: its own plus the source's.
    pub after: Vec<Money>,
}

/// What a merge did (or, for a dry run, would do).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MergeReport {
    pub dates: Vec<MergedDate>,
    pub entries_added: usize,
    pub entries_updated: usize,
    pub entries_deleted: usize,
    /// True when the target has a book value on some date: it was kept as it
    /// is, so that account's appreciation goes up by the cash merged in.
    pub target_has_book_value: bool,
}

/// Finds the one live account called `name`, narrowed by institution and last
/// 4 digits when given, the way a rename file does.
pub fn find_account(
    q: &impl Queries,
    name: &str,
    institution: Option<&str>,
    number_hint: Option<&str>,
) -> Result<Account> {
    let mut found: Vec<Account> = q
        .accounts()?
        .into_iter()
        .filter(|a| {
            a.name == name
                && institution.is_none_or(|i| a.institution.as_deref() == Some(i))
                && number_hint.is_none_or(|h| a.number_hint.as_deref() == Some(h))
        })
        .collect();
    match found.len() {
        1 => Ok(found.remove(0)),
        0 => Err(Error::invalid(
            "account",
            format!("no account is named \"{name}\""),
        )),
        _ => Err(Error::invalid(
            "account",
            format!(
                "more than one account is named \"{name}\": add its institution or last 4 digits"
            ),
        )),
    }
}

/// Runs the whole merge, checks included, and throws the write away: what
/// [`merge_accounts`] would do, with nothing saved.
pub fn preview_merge(
    db: &mut crate::db::Db,
    source: AccountId,
    target: AccountId,
) -> Result<MergeReport> {
    let mut kept: Option<MergeReport> = None;
    let outcome = db.write(|w| {
        kept = Some(merge_accounts(w, source, target)?);
        Err::<(), _>(Error::invalid("dry_run", "nothing was saved"))
    });
    match (kept, outcome) {
        (Some(report), _) => Ok(report),
        (None, Err(e)) => Err(e),
        (None, Ok(())) => Err(Error::invalid("dry_run", "the merge did not run")),
    }
}

/// Folds `source` into `target` in the current write (spec 017, "Merging one
/// account into another", with the details settled in spec 018).
pub fn merge_accounts(
    w: &mut Writer<'_>,
    source: AccountId,
    target: AccountId,
) -> Result<MergeReport> {
    if source == target {
        return Err(Error::invalid(
            "merge",
            "an account can't be merged into itself",
        ));
    }
    let source_account = w.account(source)?;
    let target_account = w.account(target)?;
    if w.account_type(source_account.type_id)?.category
        != w.account_type(target_account.type_id)?.category
    {
        return Err(Error::invalid(
            "merge",
            "the two accounts must both be assets or both be liabilities",
        ));
    }
    let source_entries = w.entries_for_account(source)?;
    let target_entries = w.entries_for_account(target)?;
    if source_entries
        .iter()
        .chain(&target_entries)
        .any(|e| !e.holdings.is_empty())
    {
        return Err(Error::invalid(
            "merge",
            "an account with holdings can't be merged: merge before entering holdings",
        ));
    }
    if source_entries.iter().any(|e| e.book_value.is_some()) {
        return Err(Error::invalid(
            "merge",
            "the account being merged has a cost basis, so it can't be merged",
        ));
    }

    let mut dates: BTreeSet<NaiveDate> = source_entries
        .iter()
        .chain(&target_entries)
        .map(|e| e.date)
        .collect();
    dates.extend(source_account.closed_on);
    // The day the target closes: the source's value would vanish then.
    dates.extend(target_account.closed_on);

    let latest = |list: &[Entry], date: NaiveDate| -> Option<usize> {
        list.partition_point(|e| e.date <= date).checked_sub(1)
    };
    let source_counts = |date: NaiveDate| source_account.closed_on.is_none_or(|c| date < c);

    // Work out every target entry first, so a refusal writes nothing.
    struct Plan {
        entry: Entry,
        existed: bool,
        before: Vec<Money>,
    }
    let mut plans: Vec<Plan> = Vec::new();
    let mut target_has_book_value = false;
    for &date in &dates {
        let t = latest(&target_entries, date).map(|i| &target_entries[i]);
        let s = latest(&source_entries, date)
            .map(|i| &source_entries[i])
            .filter(|_| source_counts(date));
        if target_account.closed_on.is_some_and(|c| c <= date) {
            if s.is_some() {
                return Err(Error::invalid(
                    "merge",
                    format!(
                        "the account being merged into closed on or before {date}, while the other still counts"
                    ),
                ));
            }
            continue;
        }
        let Some(ownership) = (match (t, s) {
            (Some(t), Some(s)) if t.ownership != s.ownership => {
                return Err(Error::invalid(
                    "merge",
                    format!("the two accounts' ownership differs on {date}"),
                ));
            }
            (Some(t), _) => Some(t.ownership),
            (None, Some(s)) => Some(s.ownership),
            // The source closed before the target's first entry: end what
            // the earlier merged entries held.
            (None, None) => plans.last().map(|p: &Plan| p.entry.ownership),
        }) else {
            continue;
        };
        let mut sums: BTreeMap<(PartKind, Currency), Decimal> = BTreeMap::new();
        for part in t.iter().flat_map(|t| &t.parts) {
            *sums.entry((part.kind, part.value.currency)).or_default() += part.value.amount;
        }
        for part in s.iter().flat_map(|s| &s.parts) {
            if !part.value.amount.is_zero() {
                *sums.entry((part.kind, part.value.currency)).or_default() += part.value.amount;
            }
        }
        if t.is_none()
            && s.is_none()
            && let Some(prev) = plans.last()
        {
            if prev.entry.parts.iter().all(|p| p.value.amount.is_zero()) {
                continue;
            }
            for part in &prev.entry.parts {
                sums.entry((part.kind, part.value.currency)).or_default();
            }
        }
        if sums.is_empty() {
            // Nothing but zeros: keep them, so the entry still ends what the
            // source held before.
            for part in s.iter().flat_map(|s| &s.parts) {
                sums.entry((part.kind, part.value.currency)).or_default();
            }
        }
        let parts: Vec<EntryPart> = sums
            .into_iter()
            .map(|((kind, currency), amount)| EntryPart::new(kind, Money::new(amount, currency)))
            .collect();
        let before: Vec<Money> = t
            .iter()
            .flat_map(|t| t.parts.iter().map(|p| p.value))
            .collect();
        let own_today = target_entries.iter().find(|e| e.date == date);
        let source_today = source_entries.iter().find(|e| e.date == date);
        let book_value = t.and_then(|t| t.book_value);
        target_has_book_value |= book_value.is_some();
        let notes = match (
            own_today.and_then(|e| e.notes.clone()),
            source_today.and_then(|e| e.notes.clone()),
        ) {
            (Some(a), Some(b)) => Some(format!("{a} / {b}")),
            (a, b) => a.or(b),
        };
        let mut entry = match own_today {
            Some(own) => own.clone(),
            None => Entry::new(&target_account, date, Vec::new()),
        };
        if own_today.is_none() {
            let checkin: Option<CheckinId> = source_today.and_then(|e| e.checkin_id);
            entry.checkin_id = checkin;
        }
        entry.ownership = ownership;
        entry.book_value = book_value;
        entry.notes = notes;
        entry.parts = parts;
        plans.push(Plan {
            existed: own_today.is_some(),
            entry,
            before,
        });
    }

    // Net worth and the totals by part kind, before anything is written.
    let mut check_dates: BTreeSet<NaiveDate> = dates.clone();
    check_dates.extend(w.checkins()?.into_iter().map(|c| c.date));
    let mut currencies = vec![target_account.currency];
    if target_account.currency != Currency::CAD {
        currencies.push(Currency::CAD);
    }
    let before = snapshot_totals(&Ledger::load(&*w)?, &check_dates, &currencies)?;

    let mut report = MergeReport {
        target_has_book_value,
        ..MergeReport::default()
    };
    for plan in plans {
        let unchanged = plan.existed
            && target_entries
                .iter()
                .find(|e| e.date == plan.entry.date)
                .is_some_and(|old| same_entry(old, &plan.entry));
        report.dates.push(MergedDate {
            date: plan.entry.date,
            before: plan.before,
            after: plan.entry.parts.iter().map(|p| p.value).collect(),
        });
        if unchanged {
            continue;
        }
        w.save_entry(&plan.entry)?;
        if plan.existed {
            report.entries_updated += 1;
        } else {
            report.entries_added += 1;
        }
    }
    for entry in &source_entries {
        w.delete_entry(entry.id)?;
        report.entries_deleted += 1;
    }
    let annotations: Vec<Annotation> = w
        .annotations()?
        .into_iter()
        .filter(|a| a.account_id == Some(source))
        .collect();
    for note in annotations {
        w.update_annotation(&Annotation {
            account_id: Some(target),
            ..note
        })?;
    }
    let mut merged = target_account.clone();
    if let Some(notes) = source_account.notes.as_deref().filter(|n| !n.is_empty()) {
        let added = format!("Merged from {}: {notes}", source_account.name);
        merged.notes = Some(match merged.notes.take() {
            Some(old) if !old.is_empty() => format!("{old}\n{added}"),
            _ => added,
        });
    }
    w.move_assessments(source, target)?;
    w.move_beneficiaries(source, target)?;
    w.move_plan_account(source, Some(target))?;
    if merged.group_id.is_none() {
        merged.group_id = source_account.group_id;
    }
    w.update_account(&merged)?;
    w.soft_delete_row("accounts", &source.to_string())?;
    w.set_setting("accounts_merged", "true")?;

    let after = snapshot_totals(&Ledger::load(&*w)?, &check_dates, &currencies)?;
    for (key, was) in &before {
        if after.get(key) != Some(was) {
            let (date, currency) = key;
            return Err(Error::invalid(
                "merge",
                format!(
                    "the merge would change net worth or a total by kind on {date} in {currency}; nothing was saved"
                ),
            ));
        }
    }
    Ok(report)
}

fn same_entry(old: &Entry, new: &Entry) -> bool {
    let key = |e: &Entry| {
        let mut parts: Vec<_> = e
            .parts
            .iter()
            .map(|p| (p.kind, p.value.currency, p.value.amount))
            .collect();
        parts.sort();
        parts
    };
    key(old) == key(new)
        && old.ownership == new.ownership
        && old.book_value == new.book_value
        && old.notes == new.notes
}

/// Smaller than this counts as the same: each valuation line is rounded to 10
/// decimal places, so adding two parts first can differ in the last digit.
const TOLERANCE: Decimal = Decimal::from_parts(1, 0, 0, false, 6);

/// Net worth and the totals by part kind on each date, in each currency.
/// A date with a missing FX rate is left out (it would be missing both before
/// and after the merge).
fn snapshot_totals(
    ledger: &Ledger,
    dates: &BTreeSet<NaiveDate>,
    currencies: &[Currency],
) -> Result<TotalsKey> {
    let mut out = BTreeMap::new();
    for &date in dates {
        for &currency in currencies {
            match ledger.net_worth(date, currency) {
                Ok(v) => {
                    let totals = v
                        .rollup(RollupBy::PartKind)
                        .into_iter()
                        .map(|(k, m)| (k, m.amount))
                        .collect();
                    out.insert((date, currency), Rounded::new(v.net_worth.amount, totals));
                }
                Err(Error::MissingFxRates { .. }) => {}
                Err(other) => return Err(other),
            }
        }
    }
    Ok(out)
}

type TotalsKey = BTreeMap<(NaiveDate, Currency), Rounded>;

/// Totals compared to within [`TOLERANCE`].
#[derive(Clone, Debug)]
struct Rounded {
    net_worth: Decimal,
    by_kind: Vec<(RollupKey, Decimal)>,
}

impl Rounded {
    fn new(net_worth: Decimal, by_kind: Vec<(RollupKey, Decimal)>) -> Self {
        Rounded { net_worth, by_kind }
    }
}

impl PartialEq for Rounded {
    fn eq(&self, other: &Self) -> bool {
        let close = |a: Decimal, b: Decimal| (a - b).abs() < TOLERANCE;
        // A kind with nothing in it is the same as a kind that isn't listed.
        let kinds: BTreeSet<&RollupKey> = self
            .by_kind
            .iter()
            .chain(&other.by_kind)
            .map(|(k, _)| k)
            .collect();
        let get = |list: &[(RollupKey, Decimal)], key: &RollupKey| {
            list.iter()
                .find(|(k, _)| k == key)
                .map_or(Decimal::ZERO, |(_, v)| *v)
        };
        close(self.net_worth, other.net_worth)
            && kinds
                .into_iter()
                .all(|k| close(get(&self.by_kind, k), get(&other.by_kind, k)))
    }
}

impl Eq for Rounded {}

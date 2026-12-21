//! Writing a workbook's snapshots into the database, following the map.
//!
//! The whole import runs inside one write, so it is saved completely or not
//! at all. Running it again with the same workbook and map changes nothing:
//! accounts are found by name, check-ins by date, entries by account and
//! date, FX rates by date and pair, and annotations by date and text.

use std::collections::{BTreeMap, HashMap, HashSet};

use chrono::NaiveDate;
use rust_decimal::Decimal;

use super::map::ImportMap;
use super::workbook::{RowType, Workbook};
use crate::db::Writer;
use crate::error::{Error, Result};
use crate::ids::*;
use crate::model::*;
use crate::money::{Currency, Money, Ownership};
use crate::store::Queries;

/// What an import did.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ImportReport {
    pub snapshots: usize,
    pub accounts_created: usize,
    pub checkins_created: usize,
    pub entries_saved: usize,
    pub fx_rates_saved: usize,
    pub annotations_created: usize,
    /// Entries an earlier import wrote that this one no longer produces,
    /// after a change to the map or its corrections.
    pub entries_removed: usize,
    /// Accounts an earlier import created that the map no longer names.
    pub accounts_removed: usize,
    /// Rows in the change log the import added: 0 when nothing was new.
    pub changes_written: usize,
    pub warnings: Vec<String>,
}

/// One NeWT account the import writes to: a mapped account, or the loan
/// account of a mapped asset.
struct Target {
    account: Account,
    /// The entry built for the snapshot being processed.
    entry: Option<PendingEntry>,
    /// The snapshots (by index) this account appears in.
    present: Vec<usize>,
    /// Found among the existing accounts (to update), not new.
    existed: bool,
    /// Its name before this import, when it existed.
    old_name: Option<String>,
}

struct PendingEntry {
    ownership: Decimal,
    book_value: Option<Decimal>,
    parts: BTreeMap<(PartKind, Currency), Decimal>,
    /// The row types and currencies added so far, to report a row listed
    /// twice.
    row_types: Vec<(RowType, Currency)>,
}

impl PendingEntry {
    fn new(ownership: Decimal) -> Self {
        PendingEntry {
            ownership,
            book_value: None,
            parts: BTreeMap::new(),
            row_types: Vec::new(),
        }
    }
}

/// True when the database has holdings or a merged account: the import then
/// refuses to write (spec 018), though `--check` can still compare.
pub fn import_is_blocked(q: &impl Queries) -> Result<bool> {
    Ok(q.has_any_holding_row()? || q.setting("accounts_merged")?.is_some())
}

/// Imports `workbook` into the database through `w`, following `map`.
pub fn import_workbook(
    w: &mut Writer<'_>,
    workbook: &Workbook,
    map: &ImportMap,
) -> Result<ImportReport> {
    map.check()?;
    if import_is_blocked(&*w)? {
        return Err(Error::Import(
            "This database has holdings or merged accounts, so the spreadsheet import can't write to it. Use --check, or import into a new database."
                .to_string(),
        ));
    }
    let mut corrected = workbook.clone();
    map.apply_corrections(&mut corrected)?;
    let workbook = &corrected;
    let unmapped = map.unmapped(workbook);
    if !unmapped.is_empty() {
        return Err(Error::Import(format!(
            "these spreadsheet names aren't in the map: {}",
            unmapped
                .iter()
                .map(|n| format!("\"{n}\""))
                .collect::<Vec<_>>()
                .join(", ")
        )));
    }
    let changes_before = w.changes()?.len();
    let mut report = ImportReport {
        snapshots: workbook.snapshots.len(),
        warnings: workbook.warnings.clone(),
        ..ImportReport::default()
    };

    // Look up the lists by name.
    let types: HashMap<String, AccountType> = w
        .account_types()?
        .into_iter()
        .map(|t| (t.name.clone(), t))
        .collect();
    let treatments: HashMap<String, TaxTreatmentId> = w
        .tax_treatments()?
        .into_iter()
        .map(|t| (t.name.clone(), t.id))
        .collect();
    let type_named = |name: &str| {
        types.get(name).cloned().ok_or_else(|| {
            Error::Import(format!(
                "the map names the account type \"{name}\", which isn't in NeWT's list"
            ))
        })
    };
    let existing: Vec<Account> = w.accounts()?;
    let mut groups: Vec<AccountGroup> = w.groups()?;
    let (matched_accounts, matched_loans) = match_existing(map, &existing)?;

    // Build the target accounts (not saved yet: closing dates come first).
    let mut targets: Vec<Target> = Vec::new();
    let mut loan_of: HashMap<usize, usize> = HashMap::new();
    // The target index of each map account (loan targets sit between them).
    let mut target_of: Vec<usize> = Vec::with_capacity(map.accounts.len());
    for (i, mapped) in map.accounts.iter().enumerate() {
        let account_type = type_named(&mapped.type_name)?;
        let found = matched_accounts[i].map(|e| existing[e].clone());
        let existed = found.is_some();
        let old_name = found.as_ref().map(|a| a.name.clone());
        let mut account =
            found.unwrap_or_else(|| Account::new(&mapped.name, account_type.id, Currency::CAD));
        account.name = mapped.name.clone();
        account.type_id = account_type.id;
        account.currency = Currency::new(&mapped.currency)?;
        account.institution = mapped.institution.clone();
        account.number_hint = mapped.number_hint.clone();
        if mapped.notes.is_some() {
            account.notes = mapped.notes.clone();
        }
        account.tax_treatment_id = match &mapped.tax_treatment {
            Some(name) => Some(*treatments.get(name).ok_or_else(|| {
                Error::Import(format!(
                    "the map names the tax treatment \"{name}\", which isn't in NeWT's list"
                ))
            })?),
            None => None,
        };
        let t = targets.len();
        target_of.push(t);
        targets.push(Target {
            account,
            entry: None,
            present: Vec::new(),
            existed,
            old_name,
        });
        if let (Some(loan_name), Some(loan_type)) = (&mapped.loan_name, &mapped.loan_type) {
            let loan_type = type_named(loan_type)?;
            let found = matched_loans[i].map(|e| existing[e].clone());
            let existed = found.is_some();
            let old_name = found.as_ref().map(|a| a.name.clone());
            let mut loan =
                found.unwrap_or_else(|| Account::new(loan_name, loan_type.id, Currency::CAD));
            loan.name = loan_name.clone();
            loan.type_id = loan_type.id;
            loan.currency = Currency::CAD;
            loan.institution = mapped.institution.clone();
            loan.number_hint = mapped.number_hint.clone();
            loan_of.insert(t, targets.len());
            targets.push(Target {
                account: loan,
                entry: None,
                present: Vec::new(),
                existed,
                old_name,
            });
        }
    }
    let row_index = map.by_row_name();

    // First pass: build every snapshot's entries in memory and check them.
    let mut built: Vec<Vec<(usize, PendingEntry)>> = Vec::new();
    for (s, snapshot) in workbook.snapshots.iter().enumerate() {
        for row in &snapshot.rows {
            let Some(&t) = row_index.get(row.name.as_str()).map(|&i| &target_of[i]) else {
                continue;
            };
            let where_ = format!("{} ({}), \"{}\"", snapshot.sheet, snapshot.date, row.name);
            let account_name = targets[t].account.name.clone();
            let account_currency = targets[t].account.currency;
            let category = types
                .values()
                .find(|ty| ty.id == targets[t].account.type_id)
                .map_or(Category::Asset, |ty| ty.category);
            let entry = targets[t]
                .entry
                .get_or_insert_with(|| PendingEntry::new(row.ownership));
            if entry.ownership != row.ownership {
                return Err(Error::Import(format!(
                    "{where_}: rows for one account have different ownership ({} and {})",
                    entry.ownership, row.ownership
                )));
            }
            // Two rows of one type and currency for one account in one snapshot are added
            // together, as the spreadsheet's own totals do, and reported:
            // usually a row was copied, or two names in the map both appear.
            if entry.row_types.contains(&(row.row_type, row.currency)) {
                report.warnings.push(format!(
                    "{where_}: more than one {} row in {} for \"{account_name}\"; they were added together",
                    row.row_type.as_str(),
                    row.currency
                ));
            }
            entry.row_types.push((row.row_type, row.currency));
            let add =
                |entry: &mut PendingEntry, kind: PartKind, currency: Currency, amount: Decimal| {
                    *entry.parts.entry((kind, currency)).or_insert(Decimal::ZERO) += amount;
                };
            let mut loan_balance = None;
            let mut credit_limit = None;
            match row.row_type {
                RowType::Cash => add(entry, PartKind::Cash, row.currency, row.amount),
                RowType::Investment => add(entry, PartKind::Invested, row.currency, row.amount),
                RowType::Appreciation => add(entry, PartKind::Other, row.currency, row.amount),
                RowType::Asset => {
                    add(entry, PartKind::Other, row.currency, row.amount);
                    if row.currency == account_currency {
                        entry.book_value =
                            Some(entry.book_value.unwrap_or(Decimal::ZERO) + row.amount);
                    } else {
                        report.warnings.push(format!(
                            "{where_}: the book value is in {}, not the account's {account_currency}, so it wasn't kept",
                            row.currency
                        ));
                    }
                    loan_balance = Some(row.balance);
                }
                RowType::Credit => {
                    add(entry, PartKind::Other, Currency::CAD, -row.balance);
                    if category == Category::Liability {
                        credit_limit = Some(
                            (row.amount > Decimal::ZERO && row.currency == account_currency)
                                .then_some(row.amount),
                        );
                    }
                }
            }
            if let Some(limit) = credit_limit {
                targets[t].account.credit_limit = limit;
            }
            if let Some(balance) = loan_balance {
                match loan_of.get(&t) {
                    Some(&l) => {
                        let loan = targets[l]
                            .entry
                            .get_or_insert_with(|| PendingEntry::new(row.ownership));
                        *loan
                            .parts
                            .entry((PartKind::Other, Currency::CAD))
                            .or_insert(Decimal::ZERO) -= balance;
                    }
                    None if !balance.is_zero() => {
                        return Err(Error::Import(format!(
                            "{where_}: the Balance column holds a loan, but the map gives this account no loan_name and loan_type"
                        )));
                    }
                    None => {}
                }
            }
        }
        let mut entries = Vec::new();
        for (t, target) in targets.iter_mut().enumerate() {
            if let Some(entry) = target.entry.take() {
                target.present.push(s);
                entries.push((t, entry));
            }
        }
        built.push(entries);
    }

    // Closing dates: an account missing from every snapshot after its last
    // one closes on the first snapshot it is missing from.
    let last = workbook.snapshots.len().checked_sub(1);
    for (t, target) in targets.iter_mut().enumerate() {
        target.account.closed_on = match (target.present.last(), last) {
            (Some(&seen), Some(last)) if seen < last => Some(workbook.snapshots[seen + 1].date),
            _ => None,
        };
        // Ownership for new entries follows the latest row.
        if let Some(&seen) = target.present.last() {
            let ownership = built[seen]
                .iter()
                .find(|(i, _)| *i == t)
                .map(|(_, e)| e.ownership);
            if let Some(o) = ownership {
                target.account.default_ownership = Ownership::new(o)?;
            }
        }
    }

    // An account missing from a snapshot between two it appears in gets a
    // zero entry there, so its older balance doesn't carry forward.
    let in_gap = |target: &Target, s: usize| {
        target.present.first().is_some_and(|&f| f < s)
            && target.present.last().is_some_and(|&l| l > s)
            && !target.present.contains(&s)
    };

    // Remove what an earlier import wrote that this one no longer produces
    // (after the map or its corrections changed), before saving accounts,
    // so that a closing date can move earlier.
    let mut produced: HashSet<(AccountId, NaiveDate)> = HashSet::new();
    for (s, snapshot) in workbook.snapshots.iter().enumerate() {
        for (t, target) in targets.iter().enumerate() {
            if target.present.contains(&s) || in_gap(target, s) {
                produced.insert((targets[t].account.id, snapshot.date));
            }
        }
    }
    let snapshot_dates: HashSet<NaiveDate> = workbook.snapshots.iter().map(|s| s.date).collect();
    let names_by_id: HashMap<AccountId, &str> =
        existing.iter().map(|a| (a.id, a.name.as_str())).collect();
    let mut emptied: Vec<AccountId> = Vec::new();
    for checkin in w.checkins()? {
        if !snapshot_dates.contains(&checkin.date) {
            continue;
        }
        for entry in w.entries_for_checkin(checkin.id)? {
            let keep = produced.contains(&(entry.account_id, entry.date));
            if !keep {
                w.delete_entry(entry.id)?;
                report.entries_removed += 1;
                if !emptied.contains(&entry.account_id) {
                    emptied.push(entry.account_id);
                }
            }
        }
    }
    let target_ids: HashSet<AccountId> = targets.iter().map(|t| t.account.id).collect();
    for id in emptied {
        let Some(&name) = names_by_id.get(&id) else {
            continue;
        };
        if !target_ids.contains(&id) && w.entries_for_account(id)?.is_empty() {
            w.delete_account(id)?;
            report.accounts_removed += 1;
            report.warnings.push(format!(
                "\"{name}\" is no longer in the map and all its entries came from the import, so it was deleted"
            ));
        }
    }

    // Groups for assets with a loan: keep the asset's own group (renamed
    // with the asset when the import named it), else reuse or create one.
    // Groups the assets already own count as used first, so a new asset
    // with the same name can't take one of them.
    let mut used_groups: HashSet<AccountGroupId> = loan_of
        .keys()
        .filter_map(|&asset| targets[asset].account.group_id)
        .collect();
    let mut loan_pairs: Vec<(usize, usize)> = loan_of.iter().map(|(&a, &l)| (a, l)).collect();
    loan_pairs.sort_unstable();
    for (asset, loan) in loan_pairs {
        let name = targets[asset].account.name.clone();
        let old_name = targets[asset].old_name.clone();
        let own = targets[asset]
            .account
            .group_id
            .and_then(|id| groups.iter().position(|g| g.id == id));
        let group = match own {
            Some(i) => {
                if old_name.as_deref() == Some(groups[i].name.as_str()) && groups[i].name != name {
                    groups[i].name = name;
                    w.update_group(&groups[i])?;
                }
                groups[i].id
            }
            None => {
                match groups
                    .iter()
                    .find(|g| g.name == name && !used_groups.contains(&g.id))
                {
                    Some(g) => g.id,
                    None => {
                        let group = AccountGroup {
                            id: AccountGroupId::new(),
                            name,
                            notes: None,
                        };
                        let id = w.create_group(&group)?;
                        groups.push(group);
                        id
                    }
                }
            }
        };
        used_groups.insert(group);
        targets[asset].account.group_id = Some(group);
        targets[loan].account.group_id = Some(group);
    }

    // Account names that still include their institution.
    for target in &targets {
        if let Some(institution) = &target.account.institution
            && super::map::name_includes_institution(&target.account.name, institution)
        {
            report.warnings.push(format!(
                "\"{}\" includes its institution \"{institution}\"; account names leave it out (spec 015)",
                target.account.name
            ));
        }
    }

    // Save the accounts.
    for target in &targets {
        if target.existed {
            w.update_account(&target.account)?;
        } else {
            w.create_account(&target.account)?;
            report.accounts_created += 1;
        }
    }

    // Check-ins, FX rates and entries, snapshot by snapshot.
    let mut checkins: HashMap<NaiveDate, CheckinId> =
        w.checkins()?.into_iter().map(|c| (c.date, c.id)).collect();
    for (s, snapshot) in workbook.snapshots.iter().enumerate() {
        let checkin = match checkins.get(&snapshot.date) {
            Some(id) => *id,
            None => {
                let mut c = Checkin::new(snapshot.date);
                c.notes = Some(format!("Imported from the {} tab", snapshot.sheet));
                let id = w.create_checkin(&c)?;
                checkins.insert(snapshot.date, id);
                report.checkins_created += 1;
                id
            }
        };
        if let Some(rate) = snapshot.usd_cad {
            w.save_fx_rate(&FxRate::new(
                snapshot.date,
                Currency::USD,
                Currency::CAD,
                rate,
                FxSource::Import,
            ))?;
            report.fx_rates_saved += 1;
        }
        let mut written: Vec<usize> = Vec::new();
        for (t, pending) in &built[s] {
            let account = &targets[*t].account;
            let mut entry = Entry::new(
                account,
                snapshot.date,
                pending
                    .parts
                    .iter()
                    .map(|((kind, currency), amount)| {
                        EntryPart::new(*kind, Money::new(*amount, *currency))
                    })
                    .collect(),
            );
            entry.ownership = Ownership::new(pending.ownership)?;
            entry.book_value = pending.book_value;
            entry.checkin_id = Some(checkin);
            w.save_entry(&entry)?;
            report.entries_saved += 1;
            written.push(*t);
        }
        // Zero entries for gaps.
        for (t, target) in targets.iter().enumerate() {
            if in_gap(target, s) && !written.contains(&t) {
                let kind = types
                    .values()
                    .find(|ty| ty.id == target.account.type_id)
                    .map_or(PartKind::Other, |ty| ty.default_part_kind);
                let mut entry = Entry::new(
                    &target.account,
                    snapshot.date,
                    vec![EntryPart::new(kind, Money::zero(target.account.currency))],
                );
                entry.checkin_id = Some(checkin);
                w.save_entry(&entry)?;
                report.entries_saved += 1;
            }
        }
    }

    // History tab notes become annotations, dated as the matching snapshot
    // (History dates are rounded to the month).
    let notes = w.annotations()?;
    let dates: Vec<NaiveDate> = workbook.snapshots.iter().map(|s| s.date).collect();
    let matched = super::match_history(&dates, &workbook.history);
    for (line, snapshot_date) in workbook.history.iter().zip(matched) {
        let Some(text) = &line.notes else {
            continue;
        };
        let date = snapshot_date.unwrap_or(line.date);
        if notes
            .iter()
            .any(|n| n.date == date && n.account_id.is_none() && &n.text == text)
        {
            continue;
        }
        w.create_annotation(&Annotation::new(date, None, text.clone()))?;
        report.annotations_created += 1;
    }

    // Dated notes from the map become notes on their accounts.
    let notes = w.annotations()?;
    for (i, mapped) in map.accounts.iter().enumerate() {
        let account_id = targets[target_of[i]].account.id;
        for note in &mapped.dated_notes {
            let date: NaiveDate =
                note.date.trim().parse().map_err(|_| {
                    Error::Import(format!("a note on \"{}\": bad date", mapped.name))
                })?;
            let text = note.text.trim();
            if notes
                .iter()
                .any(|n| n.date == date && n.account_id == Some(account_id) && n.text == text)
            {
                continue;
            }
            w.create_annotation(&Annotation::new(date, Some(account_id), text))?;
            report.annotations_created += 1;
        }
    }

    report.changes_written = w.changes()?.len() - changes_before;
    Ok(report)
}

/// Which existing account each map account and loan account is: two passes,
/// exact name, institution and number hint first, then by name or previous
/// name. Returns indexes into `existing`, per map account.
#[allow(clippy::type_complexity)]
fn match_existing(
    map: &ImportMap,
    existing: &[Account],
) -> Result<(Vec<Option<usize>>, Vec<Option<usize>>)> {
    struct Wanted<'a> {
        name: &'a str,
        institution: Option<&'a str>,
        hint: Option<&'a str>,
        previous: &'a [String],
    }
    let mut wanted: Vec<(usize, bool, Wanted<'_>)> = Vec::new();
    for (i, m) in map.accounts.iter().enumerate() {
        wanted.push((
            i,
            false,
            Wanted {
                name: &m.name,
                institution: m.institution.as_deref(),
                hint: m.number_hint.as_deref(),
                previous: &m.previous_names,
            },
        ));
        if let Some(loan) = &m.loan_name {
            wanted.push((
                i,
                true,
                Wanted {
                    name: loan,
                    institution: m.institution.as_deref(),
                    hint: m.number_hint.as_deref(),
                    previous: &m.loan_previous_names,
                },
            ));
        }
    }
    let mut taken = vec![false; existing.len()];
    let mut found: Vec<Option<usize>> = vec![None; wanted.len()];
    for (k, (_, _, want)) in wanted.iter().enumerate() {
        if let Some(e) = existing.iter().enumerate().position(|(e, a)| {
            !taken[e]
                && a.name == want.name
                && a.institution.as_deref() == want.institution
                && a.number_hint.as_deref() == want.hint
        }) {
            taken[e] = true;
            found[k] = Some(e);
        }
    }
    for (k, (_, _, want)) in wanted.iter().enumerate() {
        if found[k].is_some() {
            continue;
        }
        let candidates: Vec<usize> = existing
            .iter()
            .enumerate()
            .filter(|(e, a)| {
                !taken[*e]
                    && ((a.name == want.name
                        && (a.institution.is_none()
                            || want.institution.is_none()
                            || a.institution.as_deref() == want.institution))
                        || want.previous.contains(&a.name))
            })
            .map(|(e, _)| e)
            .collect();
        match candidates.as_slice() {
            [] => {}
            [e] => {
                taken[*e] = true;
                found[k] = Some(*e);
            }
            many => {
                let list = many
                    .iter()
                    .map(|&e| {
                        let a = &existing[e];
                        let mut parts: Vec<String> = Vec::new();
                        parts.extend(a.institution.clone());
                        parts.extend(a.number_hint.as_ref().map(|h| format!("ending {h}")));
                        if parts.is_empty() {
                            format!("\"{}\"", a.name)
                        } else {
                            format!("\"{}\" ({})", a.name, parts.join(", "))
                        }
                    })
                    .collect::<Vec<_>>()
                    .join(" and ");
                return Err(Error::Import(format!(
                    "\"{}\" in the map could be {list}; add the institution or number hint in the map so they can be told apart",
                    want.name
                )));
            }
        }
    }
    let mut accounts = vec![None; map.accounts.len()];
    let mut loans = vec![None; map.accounts.len()];
    for (k, (i, is_loan, _)) in wanted.iter().enumerate() {
        if *is_loan {
            loans[*i] = found[k];
        } else {
            accounts[*i] = found[k];
        }
    }
    Ok((accounts, loans))
}

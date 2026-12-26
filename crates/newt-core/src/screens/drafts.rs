//! The chat's draft entries (spec 039): what the review card shows, saving the
//! rows the user OKs, and undoing that save. Nothing here is reachable by a
//! lookup: a draft is only saved by the user's OK on the card.

use std::collections::BTreeSet;

use chrono::NaiveDate;
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};

use super::accounts::entry_total;
use super::entries::{
    EntryForm, EntryInput, add_general_choices, balances_as_holdings, build_entry, convert_usd_cad,
    form_input, write_entry,
};
use super::*;
use crate::calc::Ledger;
use crate::db::Db;
use crate::ids::{AccountId, EntryId};
use crate::model::{Account, Category, Entry, PartKind};
use crate::store::Queries;

/// What a draft says the account held.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DraftFigure {
    Balance {
        amount: Decimal,
        currency: Currency,
    },
    /// A holdings list in the spec 020 format.
    Holdings {
        json: String,
    },
}

/// One entry the chat proposes. Nothing is stored until it is saved.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DraftEntry {
    pub account_id: AccountId,
    pub date: NaiveDate,
    /// The statement gave no date, so `date` is today.
    pub date_missing: bool,
    pub figure: DraftFigure,
}

/// What the account held when a row was last shown, so that a row the user
/// didn't see in its present state isn't saved.
#[derive(Clone, Debug)]
pub struct DraftBasis {
    same_day: Option<Entry>,
    current: Option<Entry>,
    latest: Option<Entry>,
}

impl DraftBasis {
    fn same_as(&self, other: &DraftBasis) -> bool {
        let of = |e: &Option<Entry>| e.as_ref().map(|e| (e.id, e.date, snapshot(e)));
        of(&self.same_day) == of(&other.same_day)
            && of(&self.current) == of(&other.current)
            && of(&self.latest) == of(&other.latest)
    }
}

/// One row of the review card.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct DraftRow {
    pub account_id: String,
    pub account_name: String,
    pub date: String,
    pub date_missing: bool,
    /// The account's balance on or before the draft's date: one amount in its
    /// currency, one for each currency when there is no rate, or none.
    pub current: Vec<Amount>,
    pub current_date: Option<String>,
    /// The drafted balance: one amount, or one for each currency when there is
    /// no rate to add them up.
    pub drafted: Vec<Amount>,
    pub change: Option<Amount>,
    /// The balance of the entry of this date that saving would replace, as
    /// `current`; empty when there is none.
    pub replaces: Vec<Amount>,
    pub holdings: bool,
    pub lines: Vec<PasteLine>,
    /// Holdings the account has now that the draft doesn't list.
    pub removed: Vec<RemovedHolding>,
    /// The statement's own total, or empty.
    pub note: String,
    /// Why the row can't be ticked.
    pub blocked: Option<String>,
}

/// A ticked row, with what the user chose for its new or unclear securities.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct DraftPick {
    pub row: u32,
    pub lines: Vec<LineChoice>,
}

/// What it takes to take one saved row back.
#[derive(Clone, Debug, PartialEq)]
pub struct DraftUndo {
    pub entry_id: String,
    account_name: String,
    date: NaiveDate,
    previous: Option<EntryInput>,
    /// The entry as it was saved, to leave a later change alone.
    saved: Snapshot,
}

/// What of an entry says whether it changed: part IDs can differ between
/// two reads of the same entry.
type Snapshot = (EntryInput, Option<Decimal>);

fn snapshot(e: &Entry) -> Snapshot {
    let mut input = super::entries::entry_input(e);
    input
        .holdings
        .sort_by(|a, b| a.security_id.cmp(&b.security_id));
    input
        .balances
        .sort_by(|a, b| (&a.kind, &a.currency).cmp(&(&b.kind, &b.currency)));
    (input, e.book_value)
}

/// The entry form for one row, for Edit.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct DraftForm {
    pub form: EntryForm,
    /// The drafted holdings, to start at the review step of Paste holdings.
    pub paste: Option<String>,
}

/// The account's entries a draft is compared with.
fn basis(db: &Db, draft: &DraftEntry) -> ScreenResult<DraftBasis> {
    let entries = db.entries_for_account(draft.account_id)?;
    let newest = |limit: Option<NaiveDate>| {
        entries
            .iter()
            .filter(|e| limit.is_none_or(|l| e.date <= l))
            .max_by_key(|e| e.date)
            .cloned()
    };
    Ok(DraftBasis {
        same_day: db.entry_on(draft.account_id, draft.date)?,
        current: newest(Some(draft.date)),
        latest: newest(None),
    })
}

/// Why the row can't be ticked, or `None`.
fn blocked(account: &Account, draft: &DraftEntry, basis: &DraftBasis) -> Option<String> {
    if account.closed_on.is_some_and(|c| draft.date >= c) {
        return Some("The account was closed by this date.".to_string());
    }
    let DraftFigure::Balance { currency, .. } = draft.figure else {
        return None;
    };
    let entries = [&basis.same_day, &basis.current, &basis.latest];
    if entries
        .iter()
        .copied()
        .flatten()
        .any(|e| !e.holdings.is_empty())
    {
        return Some(
            "This account lists its holdings, and one balance would replace them.".to_string(),
        );
    }
    if entries.iter().copied().flatten().any(|e| e.parts.len() > 1) {
        return Some(
            "This account has several balances, and one balance would replace them.".to_string(),
        );
    }
    (currency != account.currency).then(|| {
        format!(
            "The statement is in {currency} and this account is in {}.",
            account.currency
        )
    })
}

/// The holdings rows the account has in `entry`.
fn current_holdings(db: &Db, entry: Option<&Entry>) -> ScreenResult<Vec<HoldingInput>> {
    match entry {
        Some(e) => Ok(form_input(db, e)?.holdings),
        None => Ok(Vec::new()),
    }
}

/// One row of the card for `draft`, and what it was compared with.
pub fn draft_row(db: &Db, draft: &DraftEntry) -> ScreenResult<(DraftRow, DraftBasis)> {
    let account = db.account(draft.account_id)?;
    let account_id = account.id.to_string();
    let ledger = Ledger::load(db)?;
    let basis = basis(db, draft)?;
    let total = |e: &Entry| {
        entry_total(
            &ledger,
            e,
            e.date,
            Decimal::ONE,
            account.currency,
            &mut BTreeSet::new(),
        )
    };
    let current = basis.current.as_ref().and_then(total);
    // Without a rate, an entry still shows: each of its currencies on its own.
    let amounts = |e: &Entry| match total(e) {
        Some(sum) => vec![Amount::new(sum)],
        None => {
            let mut sums: std::collections::BTreeMap<Currency, Decimal> = Default::default();
            for part in &e.parts {
                *sums.entry(part.value.currency).or_default() += part.value.amount;
            }
            sums.iter()
                .map(|(c, v)| Amount::new(Money::new(*v, *c)))
                .collect()
        }
    };
    let mut row = DraftRow {
        account_id: account_id.clone(),
        account_name: account.name.clone(),
        date: draft.date.to_string(),
        date_missing: draft.date_missing,
        current: basis.current.as_ref().map(amounts).unwrap_or_default(),
        current_date: basis.current.as_ref().map(|e| e.date.to_string()),
        drafted: Vec::new(),
        change: None,
        replaces: basis.same_day.as_ref().map(amounts).unwrap_or_default(),
        holdings: false,
        lines: Vec::new(),
        removed: Vec::new(),
        note: String::new(),
        blocked: blocked(&account, draft, &basis),
    };
    let drafted = match &draft.figure {
        DraftFigure::Balance { amount, currency } => Some(Money::new(*amount, *currency)),
        DraftFigure::Holdings { json } => {
            row.holdings = true;
            let now = current_holdings(db, basis.current.as_ref())?;
            let review = read_pasted_holdings(db, &account_id, json, &now, &row.date)?;
            let rate = db
                .fx_rate_in_force(draft.date, Currency::USD, Currency::CAD)?
                .map(|r| r.rate);
            let mut sums: std::collections::BTreeMap<Currency, Decimal> = Default::default();
            for line in &review.lines {
                if let Some(value) = &line.value {
                    let currency = parse_currency("currency", &value.currency)?;
                    *sums.entry(currency).or_default() += parse_amount("value", &value.amount)?;
                }
            }
            let sum: Option<Decimal> = sums
                .iter()
                .map(|(c, v)| convert_usd_cad(*v, *c, account.currency, rate))
                .sum();
            if sum.is_none() {
                row.drafted = sums
                    .iter()
                    .map(|(c, v)| Amount::new(Money::new(*v, *c)))
                    .collect();
            }
            if let Some(stated) = &review.statement_total {
                row.note = format!("Statement total {} {}", stated.text, stated.currency);
            }
            row.lines = review.lines;
            row.removed = review.removed;
            sum.map(|s| Money::new(s, account.currency))
        }
    };
    if let Some(drafted) = drafted {
        row.drafted = vec![Amount::new(drafted)];
        row.change = current
            .filter(|c| c.currency == drafted.currency)
            .map(|c| super::signed_amount(Money::new(drafted.amount - c.amount, drafted.currency)));
    }
    Ok((row, basis))
}

/// The classes a new security in a draft can be given.
pub fn draft_class_choices(db: &Db) -> ScreenResult<Vec<ListChoice>> {
    Ok(class_choices(&db.asset_classes()?))
}

/// Whether any picked row now differs from what the card `shown` said: its
/// entries, or anything else on the row, such as a security or a rate.
pub fn drafts_changed(
    db: &Db,
    drafts: &[(DraftEntry, DraftBasis)],
    shown: &[DraftRow],
    picks: &[DraftPick],
) -> ScreenResult<bool> {
    for pick in picks {
        let (draft, seen) = picked(drafts, pick)?;
        // A row that can no longer be worked out has changed too.
        let Ok((row, now)) = draft_row(db, draft) else {
            return Ok(true);
        };
        let mut shown = shown.get(pick.row as usize).cloned();
        // Set on the card when a newer one covers the row, not by the data.
        if let Some(shown) = &mut shown {
            shown.blocked.clone_from(&row.blocked);
        }
        if !now.same_as(seen) || shown.as_ref() != Some(&row) {
            return Ok(true);
        }
    }
    Ok(false)
}

fn picked<'a>(
    drafts: &'a [(DraftEntry, DraftBasis)],
    pick: &DraftPick,
) -> ScreenResult<&'a (DraftEntry, DraftBasis)> {
    drafts
        .get(pick.row as usize)
        .ok_or_else(|| ScreenError::general("That row isn't on the card."))
}

/// Saves the ticked rows: every new security in one write (spec 020), then
/// every entry in one write. Each entry keeps the account's ownership and cost basis.
pub fn save_drafts(
    db: &mut Db,
    drafts: &[(DraftEntry, DraftBasis)],
    picks: &[DraftPick],
) -> ScreenResult<Vec<DraftUndo>> {
    if picks.is_empty() {
        return Err(ScreenError::general("Tick a row first."));
    }
    // Everything that can refuse a row is checked before anything is written.
    let mut rows = BTreeSet::new();
    for pick in picks {
        let (draft, seen) = picked(drafts, pick)?;
        let account = db.account(draft.account_id)?;
        if !rows.insert(pick.row) {
            return Err(ScreenError::general("A row is ticked twice."));
        }
        if !basis(db, draft)?.same_as(seen) {
            return Err(ScreenError::general(format!(
                "{} changed since the card was made.",
                account.name
            )));
        }
        if let Some(why) = blocked(&account, draft, seen) {
            return Err(ScreenError::general(format!("{}: {why}", account.name)));
        }
        let (row, _) = draft_row(db, draft)?;
        for line in &row.lines {
            let choice = pick.lines.iter().find(|c| c.position == line.position);
            let missing = match line.status.as_str() {
                "problem" => Some(line.message.clone()),
                "new" if choice.is_none_or(|c| c.class_id.is_empty()) => {
                    Some(format!("Pick a class for {}.", line.label))
                }
                "choose" if choice.is_none_or(|c| c.security_id.is_empty()) => {
                    Some(format!("Pick which security {} is.", line.label))
                }
                _ => None,
            };
            if let Some(why) = missing {
                return Err(ScreenError::general(format!("{}: {why}", account.name)));
            }
        }
    }

    // Every paste is matched before any security is made, so that one row's
    // new security can't change how another row reads.
    let mut plans = Vec::new();
    for pick in picks {
        let (draft, _) = picked(drafts, pick)?;
        if let DraftFigure::Holdings { json } = &draft.figure {
            let input = PasteApply {
                text: json.clone(),
                choices: pick.lines.clone(),
            };
            plans.push(plan_pasted(db, &draft.account_id.to_string(), &input)?);
        }
    }
    let mut made = create_planned(db, &plans)?.into_iter();

    let mut prepared = Vec::new();
    for pick in picks {
        let (draft, seen) = picked(drafts, pick)?;
        let account = db.account(draft.account_id)?;
        let account_id = account.id.to_string();
        let holdings = match &draft.figure {
            DraftFigure::Holdings { .. } => made.next(),
            DraftFigure::Balance { .. } => None,
        };
        let mut input = match &seen.same_day {
            Some(e) => form_input(db, e)?,
            None => EntryInput {
                account_id,
                date: draft.date.to_string(),
                ownership: percent_text(
                    seen.current
                        .as_ref()
                        .map_or(account.default_ownership, |e| e.ownership)
                        .value(),
                ),
                ..EntryInput::default()
            },
        };
        match (&draft.figure, holdings) {
            (_, Some(holdings)) => {
                input.balances = Vec::new();
                input.holdings = holdings;
            }
            (DraftFigure::Balance { amount, currency }, None) => {
                input.holdings = Vec::new();
                input.balances = vec![BalanceInput {
                    kind: kind_of(db, &account, seen)?.to_string(),
                    currency: currency.to_string(),
                    amount: amount.to_string(),
                }];
            }
            (DraftFigure::Holdings { .. }, None) => unreachable!("planned above"),
        }
        let previous = seen.same_day.as_ref().map(super::entries::entry_input);
        prepared.push((build_entry(db, &input)?, previous, account.name, draft.date));
    }

    let ids: Vec<EntryId> = db.write(|w| {
        prepared
            .iter()
            .map(|(entry, ..)| write_entry(w, entry))
            .collect()
    })?;
    prepared
        .into_iter()
        .zip(ids)
        .map(|((_, previous, account_name, date), id)| {
            Ok(DraftUndo {
                entry_id: id.to_string(),
                account_name,
                date,
                previous,
                saved: snapshot(&db.entry(id)?),
            })
        })
        .collect()
}

/// The kind of a drafted balance: the account's own, or its type's.
fn kind_of(db: &Db, account: &Account, basis: &DraftBasis) -> ScreenResult<PartKind> {
    let own = basis
        .same_day
        .as_ref()
        .or(basis.current.as_ref())
        .and_then(|e| e.parts.first())
        .map(|p| p.kind);
    Ok(match own {
        Some(kind) => kind,
        None => db.account_type(account.type_id)?.default_part_kind,
    })
}

/// Takes a saved batch back: added entries are removed and replaced ones put
/// back. An entry changed since is left alone and named in the result.
pub fn undo_drafts(db: &mut Db, undo: &[DraftUndo]) -> ScreenResult<Vec<String>> {
    let mut left = Vec::new();
    let mut remove = Vec::new();
    let mut restore = Vec::new();
    for row in undo {
        let id = super::accounts::entry_id(&row.entry_id)?;
        let unchanged = matches!(db.entry(id), Ok(now) if snapshot(&now) == row.saved);
        let note = |why: &str| format!("{} on {} {why}", row.account_name, row.date);
        if !unchanged {
            left.push(note("changed since, so it was left as it is."));
            continue;
        }
        match &row.previous {
            // Such as an account closed since: the rest is still undone.
            Some(previous) => match build_entry(db, previous) {
                Ok(built) => restore.push(built),
                Err(e) => left.push(note(&format!("was left as it is: {}", e.message))),
            },
            None => remove.push(id),
        }
    }
    db.write(|w| {
        for id in &remove {
            w.delete_entry(*id)?;
        }
        for built in &restore {
            write_entry(w, built)?;
        }
        Ok(())
    })?;
    Ok(left)
}

/// The entry form for one row, filled with the drafted figures.
pub fn draft_form(db: &Db, draft: &DraftEntry, today: NaiveDate) -> ScreenResult<DraftForm> {
    let account = db.account(draft.account_id)?;
    let account_id = account.id.to_string();
    let basis = basis(db, draft)?;
    let id = basis.same_day.as_ref().map(|e| e.id.to_string());
    let mut form = entry_form(db, &account_id, id.as_deref(), today)?;
    if id.is_none() {
        form.input.date = draft.date.to_string();
        if let Some(current) = &basis.current {
            form.input.ownership = percent_text(current.ownership.value());
        }
    }
    let paste = match &draft.figure {
        DraftFigure::Holdings { json } => Some(json.clone()),
        DraftFigure::Balance { amount, currency } => {
            let holds = [&basis.same_day, &basis.current, &basis.latest]
                .iter()
                .copied()
                .flatten()
                .any(|e| !e.holdings.is_empty() || e.parts.len() > 1);
            // A balance never replaces holdings or several balances unseen:
            // the form then opens as it is.
            if !holds && db.account_type(account.type_id)?.category == Category::Asset
                || !holds && form.input.holdings.is_empty()
            {
                form.input.holdings = Vec::new();
                form.input.balances = vec![BalanceInput {
                    kind: kind_of(db, &account, &basis)?.to_string(),
                    currency: currency.to_string(),
                    amount: amount.to_string(),
                }];
                form.mode = "balance".to_string();
                balances_as_holdings(&mut form);
                add_general_choices(&mut form.security_choices, &form.input.holdings);
                let code = currency.to_string();
                if !form.currencies.contains(&code) {
                    form.currencies.push(code);
                }
            }
            None
        }
    };
    Ok(DraftForm { form, paste })
}

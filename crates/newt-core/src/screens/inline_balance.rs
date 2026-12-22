//! Updating one balance from the Accounts list (spec 026).
//!
//! The list's Update button opens a one-box editor. Saving it writes one
//! entry dated today with no check-in, keeping the account's ownership and
//! book value, or "Balance unchanged" when the amount wasn't touched on a
//! stale account. Undo reuses spec 010's [`undo_update_row`].

use chrono::NaiveDate;
use serde::Serialize;

use super::update_all::{Context, RowUndo, row_write_error, save_unchanged_row, undo_update_row};
use super::*;
use crate::db::Db;
use crate::model::{Entry, EntryPart, PartKind};
use crate::store::Queries;

/// What a save from the list did.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct InlineSaved {
    /// False when nothing was written: the amount was untouched and the
    /// account was already updated since the last snapshot. The box just
    /// closes.
    pub saved: bool,
    /// Present when `saved` is true.
    pub undo: Option<RowUndo>,
}

/// Saves `amount` as the account's balance, dated `today`.
pub fn save_inline_balance(
    db: &mut Db,
    account_id: &str,
    amount: &str,
    today: NaiveDate,
    display_currency: &str,
) -> ScreenResult<InlineSaved> {
    let context = Context::load(db, "", today, display_currency)?;
    let account = context.account(account_id)?;
    let latest = account.latest.as_ref();
    if latest.is_some_and(|e| {
        e.parts.len() > 1
            || !e.holdings.is_empty()
            || e.parts
                .iter()
                .any(|p| p.value.currency != account.account.currency)
    }) {
        return Err(ScreenError::general(
            "this account has several parts or holdings: use its page",
        ));
    }
    let value = parse_amount("amount", amount)?;
    let stored = latest.and_then(|e| e.parts.first()).map(|p| p.value);
    if stored.is_some_and(|m| m.amount == value) {
        if !context.stale(account) {
            return Ok(InlineSaved {
                saved: false,
                undo: None,
            });
        }
        let saved = save_unchanged_row(db, "", account_id, today, display_currency)?;
        return Ok(InlineSaved {
            saved: true,
            undo: Some(saved.undo),
        });
    }
    let (kind, currency) = match stored {
        Some(m) => (
            latest
                .and_then(|e| e.parts.first())
                .map_or(PartKind::Cash, |p| p.kind),
            m.currency,
        ),
        None => (
            account.account_type.default_part_kind,
            account.account.currency,
        ),
    };
    let mut entry = Entry::new(
        &account.account,
        today,
        vec![EntryPart::new(kind, crate::Money::new(value, currency))],
    );
    if let Some(e) = latest {
        entry.ownership = e.ownership;
        entry.book_value = e.book_value;
    }
    let account_id = account.account.id;
    let (entry_id, previous) = db
        .write(|w| {
            let same_day = w.entry_on(account_id, today)?;
            let previous = same_day.as_ref().map(super::entries::entry_input);
            if let Some(old) = same_day {
                entry.id = old.id;
                entry.notes = old.notes;
                entry.checkin_id = old.checkin_id;
            }
            let id = w.save_entry(&entry)?;
            Ok((id, previous))
        })
        .map_err(row_write_error)?;
    Ok(InlineSaved {
        saved: true,
        undo: Some(RowUndo {
            entry_id: entry_id.to_string(),
            previous,
        }),
    })
}

/// Puts back what [`save_inline_balance`] wrote.
pub fn undo_inline_balance(
    db: &mut Db,
    undo: &RowUndo,
    today: NaiveDate,
    display_currency: &str,
) -> ScreenResult<()> {
    undo_update_row(db, "", undo, today, display_currency).map(|_| ())
}

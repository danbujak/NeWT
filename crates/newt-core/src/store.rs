//! Create, read, update and delete for every record, with the rules from
//! spec 001 ("Rules the core enforces") and spec 004.
//!
//! Writes are methods on [`Writer`] (get one from [`Db::write`]); each checks
//! its rules before writing and fails without writing anything if one is
//! broken. Reads are methods of the [`Queries`] trait, which both [`Db`] and
//! [`Writer`] implement, so a write can read its own transaction's rows.

use std::collections::HashSet;
use std::str::FromStr;

use chrono::NaiveDate;
use rusqlite::types::Value;
use rusqlite::{Connection, OptionalExtension, Params};
use rust_decimal::Decimal;

use crate::db::{Columns, Db, Val, Writer};
use crate::error::{Error, Result};
use crate::ids::*;
use crate::model::*;
use crate::money::{Currency, Ownership, parse_decimal};

// ---------------------------------------------------------------------------
// Columns of each record (everything but `id` and `deleted_at`).

fn account_type_columns(t: &AccountType) -> Columns {
    vec![
        ("name", Val::text(&t.name)),
        ("category", Val::text(t.category)),
        ("default_part_kind", Val::text(t.default_part_kind)),
        ("sort_order", Val::Int(t.sort_order)),
        ("default_asset_class_id", Val::opt(t.default_asset_class_id)),
    ]
}

fn tax_treatment_columns(t: &TaxTreatment) -> Columns {
    vec![
        ("name", Val::text(&t.name)),
        ("tax_class", Val::text(t.tax_class)),
        ("sort_order", Val::Int(t.sort_order)),
    ]
}

fn group_columns(g: &AccountGroup) -> Columns {
    vec![
        ("name", Val::text(&g.name)),
        ("notes", Val::opt(g.notes.as_ref())),
    ]
}

fn account_columns(a: &Account) -> Columns {
    vec![
        ("name", Val::text(&a.name)),
        ("institution", Val::opt(a.institution.as_ref())),
        ("type_id", Val::text(a.type_id)),
        ("tax_treatment_id", Val::opt(a.tax_treatment_id)),
        ("group_id", Val::opt(a.group_id)),
        ("currency", Val::text(a.currency)),
        ("default_ownership", Val::text(a.default_ownership)),
        ("credit_limit", Val::opt(a.credit_limit)),
        ("number_hint", Val::opt(a.number_hint.as_ref())),
        ("opened_on", Val::opt(a.opened_on)),
        ("closed_on", Val::opt(a.closed_on)),
        ("notes", Val::opt(a.notes.as_ref())),
        ("sort_order", Val::Int(a.sort_order)),
        ("asset_class_id", Val::opt(a.asset_class_id)),
        (
            "classify_by_holdings",
            Val::Int(i64::from(a.classify_by_holdings)),
        ),
    ]
}

fn checkin_columns(c: &Checkin) -> Columns {
    vec![
        ("date", Val::text(c.date)),
        ("notes", Val::opt(c.notes.as_ref())),
    ]
}

fn entry_columns(e: &Entry) -> Columns {
    vec![
        ("account_id", Val::text(e.account_id)),
        ("date", Val::text(e.date)),
        ("checkin_id", Val::opt(e.checkin_id)),
        ("ownership", Val::text(e.ownership)),
        ("book_value", Val::opt(e.book_value.map(unsigned_zero))),
        ("notes", Val::opt(e.notes.as_ref())),
    ]
}

/// Zero is stored as `0`, never `-0`, so a value that only changed the sign
/// of zero (for example after negating a zero balance) isn't a change.
fn unsigned_zero(mut d: Decimal) -> Decimal {
    if d.is_zero() {
        d.set_sign_positive(true);
    }
    d
}

fn fx_columns(r: &FxRate) -> Columns {
    vec![
        ("date", Val::text(r.date)),
        ("from_currency", Val::text(r.from)),
        ("to_currency", Val::text(r.to)),
        ("rate", Val::text(r.rate)),
        ("source", Val::text(r.source)),
    ]
}

fn annotation_columns(a: &Annotation) -> Columns {
    vec![
        ("date", Val::text(a.date)),
        ("account_id", Val::opt(a.account_id)),
        ("text", Val::text(&a.text)),
    ]
}

// ---------------------------------------------------------------------------
// Small checks shared by several writes.

fn required_name(field: &'static str, name: &str) -> Result<()> {
    if name.trim().is_empty() {
        Err(Error::invalid(field, "must not be empty"))
    } else {
        Ok(())
    }
}

fn check_number_hint(hint: &Option<String>) -> Result<()> {
    match hint {
        Some(h) if h.is_empty() || h.len() > 4 || !h.chars().all(|c| c.is_ascii_digit()) => {
            Err(Error::invalid(
                "number_hint",
                "keep only the last 4 digits of an account number (1 to 4 digits)",
            ))
        }
        _ => Ok(()),
    }
}

fn check_parts(parts: &[EntryPart]) -> Result<()> {
    if parts.is_empty() {
        return Err(Error::invalid("balances", "an entry needs a balance"));
    }
    let mut seen = HashSet::new();
    for part in parts {
        if !seen.insert((part.kind, part.value.currency)) {
            return Err(Error::invalid(
                "balances",
                format!(
                    "two balances are both {} in {}: combine them into one",
                    part.kind, part.value.currency
                ),
            ));
        }
    }
    Ok(())
}

/// Why parts can't be written on their own for an entry with holdings.
pub(crate) const FROM_HOLDINGS: &str =
    "This entry's balance comes from its holdings; change the holdings instead.";

// ---------------------------------------------------------------------------
// Writes.

impl Writer<'_> {
    // --- account types -----------------------------------------------------

    pub fn create_account_type(&mut self, t: &AccountType) -> Result<AccountTypeId> {
        required_name("name", &t.name)?;
        self.check_type_class(t)?;
        self.unique_name("account_types", &t.name, None)?;
        self.insert_row(
            "account_types",
            "id",
            &t.id.to_string(),
            account_type_columns(t),
        )?;
        Ok(t.id)
    }

    pub fn update_account_type(&mut self, t: &AccountType) -> Result<()> {
        let old = self.account_type(t.id)?;
        required_name("name", &t.name)?;
        self.check_type_class(t)?;
        self.unique_name("account_types", &t.name, Some(&t.id.to_string()))?;
        if t.category == Category::Liability && old.category == Category::Asset {
            let with_book: i64 = self.conn().query_row(
                "SELECT COUNT(*) FROM entries e JOIN accounts a ON a.id = e.account_id
                 WHERE a.type_id = ?1 AND a.deleted_at IS NULL
                   AND e.deleted_at IS NULL AND e.book_value IS NOT NULL",
                [t.id.to_string()],
                |row| row.get(0),
            )?;
            if with_book > 0 {
                return Err(Error::invalid(
                    "category",
                    "entries of accounts of this type have a cost basis, which only assets can have",
                ));
            }
        }
        if t.category == Category::Liability && old.category == Category::Asset {
            let with_holdings: i64 = self.conn().query_row(
                "SELECT COUNT(*) FROM entry_holdings h
                 JOIN entries e ON e.id = h.entry_id JOIN accounts a ON a.id = e.account_id
                 JOIN securities s ON s.id = h.security_id AND s.general = 0
                 WHERE a.type_id = ?1 AND a.deleted_at IS NULL
                   AND e.deleted_at IS NULL AND h.deleted_at IS NULL",
                [t.id.to_string()],
                |row| row.get(0),
            )?;
            if with_holdings > 0 {
                return Err(Error::invalid(
                    "category",
                    "entries of accounts of this type have holdings, which only assets can have",
                ));
            }
        }
        if t.category == Category::Asset && old.category == Category::Liability {
            let with_limit: i64 = self.conn().query_row(
                "SELECT COUNT(*) FROM accounts WHERE type_id = ?1 AND credit_limit IS NOT NULL AND deleted_at IS NULL",
                [t.id.to_string()],
                |row| row.get(0),
            )?;
            if with_limit > 0 {
                return Err(Error::invalid(
                    "category",
                    "accounts of this type have a credit limit, which only liabilities can have",
                ));
            }
        }
        self.update_row(
            "account_types",
            "id",
            &t.id.to_string(),
            &account_type_columns(&old),
            &account_type_columns(t),
        )?;
        Ok(())
    }

    fn check_type_class(&self, t: &AccountType) -> Result<()> {
        if let Some(c) = t.default_asset_class_id {
            self.asset_class(c).map_err(|_| {
                Error::invalid("default_asset_class_id", "the asset class doesn't exist")
            })?;
        }
        Ok(())
    }

    pub fn delete_account_type(&mut self, id: AccountTypeId) -> Result<()> {
        self.account_type(id)?;
        self.not_in_use("accounts", "type_id", &id.to_string(), "account type")?;
        self.soft_delete_row("account_types", &id.to_string())
    }

    // --- tax treatments ----------------------------------------------------

    pub fn create_tax_treatment(&mut self, t: &TaxTreatment) -> Result<TaxTreatmentId> {
        required_name("name", &t.name)?;
        self.unique_name("tax_treatments", &t.name, None)?;
        self.insert_row(
            "tax_treatments",
            "id",
            &t.id.to_string(),
            tax_treatment_columns(t),
        )?;
        Ok(t.id)
    }

    pub fn update_tax_treatment(&mut self, t: &TaxTreatment) -> Result<()> {
        let old = self.tax_treatment(t.id)?;
        required_name("name", &t.name)?;
        self.unique_name("tax_treatments", &t.name, Some(&t.id.to_string()))?;
        self.update_row(
            "tax_treatments",
            "id",
            &t.id.to_string(),
            &tax_treatment_columns(&old),
            &tax_treatment_columns(t),
        )?;
        Ok(())
    }

    pub fn delete_tax_treatment(&mut self, id: TaxTreatmentId) -> Result<()> {
        self.tax_treatment(id)?;
        self.not_in_use(
            "accounts",
            "tax_treatment_id",
            &id.to_string(),
            "tax treatment",
        )?;
        self.soft_delete_row("tax_treatments", &id.to_string())
    }

    // --- groups ------------------------------------------------------------

    pub fn create_group(&mut self, g: &AccountGroup) -> Result<AccountGroupId> {
        required_name("name", &g.name)?;
        self.insert_row("account_groups", "id", &g.id.to_string(), group_columns(g))?;
        Ok(g.id)
    }

    pub fn update_group(&mut self, g: &AccountGroup) -> Result<()> {
        let old = self.group(g.id)?;
        required_name("name", &g.name)?;
        self.update_row(
            "account_groups",
            "id",
            &g.id.to_string(),
            &group_columns(&old),
            &group_columns(g),
        )?;
        Ok(())
    }

    pub fn delete_group(&mut self, id: AccountGroupId) -> Result<()> {
        self.group(id)?;
        self.not_in_use("accounts", "group_id", &id.to_string(), "group")?;
        self.soft_delete_row("account_groups", &id.to_string())
    }

    // --- accounts ----------------------------------------------------------

    pub fn create_account(&mut self, a: &Account) -> Result<AccountId> {
        self.check_account(a)?;
        self.insert_row("accounts", "id", &a.id.to_string(), account_columns(a))?;
        Ok(a.id)
    }

    /// Saves changes to an account. Closing an account is an update that sets
    /// `closed_on`; it is rejected while the account has entries dated on or
    /// after that day.
    pub fn update_account(&mut self, a: &Account) -> Result<()> {
        let old = self.account(a.id)?;
        self.check_account(a)?;
        if a.type_id != old.type_id && self.account_type(a.type_id)?.category != Category::Asset {
            let with_book: i64 = self.conn().query_row(
                "SELECT COUNT(*) FROM entries WHERE account_id = ?1 AND deleted_at IS NULL AND book_value IS NOT NULL",
                [a.id.to_string()],
                |row| row.get(0),
            )?;
            if with_book > 0 {
                return Err(Error::invalid(
                    "type_id",
                    "the account's entries have a cost basis, which only asset accounts can have",
                ));
            }
            let with_holdings: i64 = self.conn().query_row(
                "SELECT COUNT(*) FROM entry_holdings h JOIN entries e ON e.id = h.entry_id
                 JOIN securities s ON s.id = h.security_id AND s.general = 0
                 WHERE e.account_id = ?1 AND e.deleted_at IS NULL AND h.deleted_at IS NULL",
                [a.id.to_string()],
                |row| row.get(0),
            )?;
            if with_holdings > 0 {
                return Err(Error::invalid(
                    "type_id",
                    "the account's entries have holdings, which only asset accounts can have",
                ));
            }
        }
        if let Some(closed) = a.closed_on {
            let later: i64 = self.conn().query_row(
                "SELECT COUNT(*) FROM entries WHERE account_id = ?1 AND date >= ?2 AND deleted_at IS NULL",
                [a.id.to_string(), closed.to_string()],
                |row| row.get(0),
            )?;
            if later > 0 {
                return Err(Error::invalid(
                    "closed_on",
                    "the account has entries on or after this date: delete them or close it later",
                ));
            }
        }
        self.update_row(
            "accounts",
            "id",
            &a.id.to_string(),
            &account_columns(&old),
            &account_columns(a),
        )?;
        Ok(())
    }

    /// Deletes an account entered by mistake, with its entries, annotations,
    /// assessed values and beneficiaries; the plan stops naming it. To retire a real account, close it instead.
    pub fn delete_account(&mut self, id: AccountId) -> Result<()> {
        self.account(id)?;
        for entry in self.entries_for_account(id)? {
            self.delete_entry(entry.id)?;
        }
        for note in self.annotations()? {
            if note.account_id == Some(id) {
                self.soft_delete_row("annotations", &note.id.to_string())?;
            }
        }
        self.delete_assessments_of(id)?;
        self.delete_beneficiaries_of(id)?;
        self.move_plan_account(id, None)?;
        self.soft_delete_row("accounts", &id.to_string())
    }

    fn check_account(&self, a: &Account) -> Result<()> {
        required_name("name", &a.name)?;
        let account_type = self
            .account_type(a.type_id)
            .map_err(|_| Error::invalid("type_id", "the account type doesn't exist"))?;
        if let Some(t) = a.tax_treatment_id {
            self.tax_treatment(t).map_err(|_| {
                Error::invalid("tax_treatment_id", "the tax treatment doesn't exist")
            })?;
        }
        if let Some(g) = a.group_id {
            self.group(g)
                .map_err(|_| Error::invalid("group_id", "the group doesn't exist"))?;
        }
        if let Some(c) = a.asset_class_id {
            self.asset_class(c)
                .map_err(|_| Error::invalid("asset_class_id", "the asset class doesn't exist"))?;
        }
        if a.credit_limit.is_some() && account_type.category != Category::Liability {
            return Err(Error::invalid(
                "credit_limit",
                "only liability accounts can have a credit limit",
            ));
        }
        check_number_hint(&a.number_hint)?;
        if let (Some(opened), Some(closed)) = (a.opened_on, a.closed_on)
            && closed < opened
        {
            return Err(Error::invalid(
                "closed_on",
                "an account can't close before it opened",
            ));
        }
        Ok(())
    }

    // --- check-ins ---------------------------------------------------------

    pub fn create_checkin(&mut self, c: &Checkin) -> Result<CheckinId> {
        self.insert_row("checkins", "id", &c.id.to_string(), checkin_columns(c))?;
        Ok(c.id)
    }

    pub fn update_checkin(&mut self, c: &Checkin) -> Result<()> {
        let old = self.checkin(c.id)?;
        self.update_row(
            "checkins",
            "id",
            &c.id.to_string(),
            &checkin_columns(&old),
            &checkin_columns(c),
        )?;
        Ok(())
    }

    /// Deletes a check-in that no live entry belongs to.
    pub fn delete_checkin(&mut self, id: CheckinId) -> Result<()> {
        self.checkin(id)?;
        self.not_in_use("entries", "checkin_id", &id.to_string(), "check-in")?;
        self.soft_delete_row("checkins", &id.to_string())
    }

    // --- entries -----------------------------------------------------------

    /// Saves an entry and its balance, and returns the ID it was saved under.
    ///
    /// - If `e.id` is a live entry, that entry is updated (its date may move,
    ///   unless another live entry already has that account and date).
    /// - Otherwise, if the account already has a live entry on `e.date`, that
    ///   entry is updated: saving a second entry for the same day is an edit
    ///   of the first, and the first entry's ID is returned.
    /// - Otherwise a new entry is inserted with `e.id`.
    ///
    /// The balance is stored as holdings (spec 027): `e.holdings` when it has
    /// any, else one general holding for each of `e.parts`. Either kind
    /// replaces what was stored, except that a plain balance can't be written
    /// over real holdings.
    pub fn save_entry(&mut self, e: &Entry) -> Result<EntryId> {
        let derived;
        let e = if e.holdings.is_empty() {
            e
        } else {
            let mut checked = self.entry_with_holding_parts(e)?;
            // General balances alone are a plain balance, not holdings.
            let general = self.general_securities()?;
            if checked
                .holdings
                .iter()
                .all(|h| general.contains_key(&h.security_id))
            {
                checked.holdings.clear();
            }
            derived = checked;
            &derived
        };
        let account = self
            .account(e.account_id)
            .map_err(|_| Error::invalid("account_id", "the account doesn't exist"))?;
        if let Some(closed) = account.closed_on
            && e.date >= closed
        {
            return Err(Error::invalid(
                "date",
                format!(
                    "the account closed on {closed}, so it can't have an entry on or after that day"
                ),
            ));
        }
        if let Some(c) = e.checkin_id {
            self.checkin(c)
                .map_err(|_| Error::invalid("checkin_id", "the check-in doesn't exist"))?;
        }
        if e.book_value.is_some() && self.account_type(account.type_id)?.category != Category::Asset
        {
            return Err(Error::invalid(
                "book_value",
                "only asset accounts can have a cost basis",
            ));
        }
        check_parts(&e.parts)?;

        let same_day = self.entry_on(e.account_id, e.date)?;
        let existing = match self.entry(e.id) {
            Ok(found) => {
                if found.account_id != e.account_id {
                    return Err(Error::invalid(
                        "account_id",
                        "an entry can't move to another account: delete it and add a new one",
                    ));
                }
                if let Some(other) = &same_day
                    && other.id != found.id
                {
                    return Err(Error::invalid(
                        "date",
                        format!("the account already has an entry on {}", e.date),
                    ));
                }
                Some(found)
            }
            Err(Error::NotFound { .. }) => same_day,
            Err(other) => return Err(other),
        };
        if e.holdings.is_empty()
            && existing
                .as_ref()
                .is_some_and(|old| !old.holdings.is_empty())
        {
            return Err(Error::invalid("holdings", FROM_HOLDINGS));
        }

        // With real holdings, they are the balance and there are no general ones.
        let balances: &[EntryPart] = if e.holdings.is_empty() { &e.parts } else { &[] };
        match existing {
            None => {
                self.insert_row("entries", "id", &e.id.to_string(), entry_columns(e))?;
                self.save_balances(e.id, balances)?;
                self.save_holdings(e.id, &[], &e.holdings)?;
                Ok(e.id)
            }
            Some(old) => {
                let id = old.id;
                // General rows listed beside real holdings are matched with
                // them; otherwise they are the plain balance.
                let mixed = !old.holdings.is_empty() && !e.holdings.is_empty();
                let mut new = e.clone();
                new.id = id;
                self.update_row(
                    "entries",
                    "id",
                    &id.to_string(),
                    &entry_columns(&old),
                    &entry_columns(&new),
                )?;
                if !mixed {
                    self.save_balances(id, balances)?;
                }
                self.save_holdings(id, &old.holdings, &e.holdings)?;
                Ok(id)
            }
        }
    }

    /// Deletes an entry and its holdings. They all get the same
    /// delete mark, so [`Self::restore_entry`] can bring back exactly them.
    pub fn delete_entry(&mut self, id: EntryId) -> Result<()> {
        self.entry(id)?;
        let mark = crate::db::now_timestamp();
        for holding in self.live_holding_ids(id)? {
            self.soft_delete_row_at("entry_holdings", &holding, mark.clone())?;
        }
        self.soft_delete_row_at("entries", &id.to_string(), mark)
    }

    /// Every live holding of an entry, real and general.
    fn live_holding_ids(&self, id: EntryId) -> Result<Vec<String>> {
        let mut stmt = self.conn().prepare(
            "SELECT id FROM entry_holdings WHERE entry_id = ?1 AND deleted_at IS NULL ORDER BY id",
        )?;
        let ids = stmt
            .query_map([id.to_string()], |r| r.get::<_, String>(0))?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        Ok(ids)
    }

    /// Undoes [`Self::delete_entry`]: makes the entry live again with the
    /// holdings deleted along with it (those carrying the same
    /// delete mark; ones removed earlier by an edit stay deleted). A snapshot
    /// link to a check-in that is no longer live is cleared.
    ///
    /// Fails when the entry isn't deleted, its account isn't live, or the
    /// account has another live entry on the same date.
    pub fn restore_entry(&mut self, id: EntryId) -> Result<()> {
        let key = id.to_string();
        let (account, date, checkin, mark): (String, String, Option<String>, String) = self
            .conn()
            .query_row(
                "SELECT account_id, date, checkin_id, deleted_at FROM entries
                 WHERE id = ?1 AND deleted_at IS NOT NULL",
                [&key],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
            .map_err(|_| Error::not_found("entries", id))?;
        let account_id: AccountId = account
            .parse()
            .map_err(|_| Error::invalid("account_id", "the stored account ID is unreadable"))?;
        self.account(account_id)
            .map_err(|_| Error::invalid("account_id", "the entry's account no longer exists"))?;
        let date_parsed: NaiveDate = date
            .parse()
            .map_err(|_| Error::invalid("date", "the stored date is unreadable"))?;
        if self.entry_on(account_id, date_parsed)?.is_some() {
            return Err(Error::invalid(
                "date",
                format!("the account already has an entry on {date}"),
            ));
        }
        let children: Vec<String> = {
            let mut stmt = self.conn().prepare(
                "SELECT id FROM entry_holdings WHERE entry_id = ?1 AND deleted_at = ?2 ORDER BY id",
            )?;
            stmt.query_map([&key, &mark], |r| r.get::<_, String>(0))?
                .collect::<std::result::Result<Vec<_>, _>>()?
        };
        for child in &children {
            let gone: bool = self.conn().query_row(
                "SELECT EXISTS (SELECT 1 FROM entry_holdings h
                 JOIN securities s ON s.id = h.security_id
                 WHERE h.id = ?1 AND s.deleted_at IS NOT NULL)",
                [child],
                |r| r.get(0),
            )?;
            if gone {
                return Err(Error::invalid(
                    "holdings",
                    "a security this entry holds has since been deleted",
                ));
            }
        }
        self.restore_row("entries", &key)?;
        for child in children {
            self.restore_row("entry_holdings", &child)?;
        }
        let stale_link = match checkin {
            Some(c) => !c
                .parse::<CheckinId>()
                .ok()
                .is_some_and(|c| self.checkin(c).is_ok()),
            None => false,
        };
        if stale_link {
            let old = self.entry(id)?;
            let mut new = old.clone();
            new.checkin_id = None;
            self.update_row(
                "entries",
                "id",
                &key,
                &entry_columns(&old),
                &entry_columns(&new),
            )?;
        }
        Ok(())
    }

    // --- FX rates ----------------------------------------------------------

    /// Saves an FX rate and returns the ID it was saved under. A live rate for
    /// the same date and pair is edited rather than duplicated, keeping its ID.
    pub fn save_fx_rate(&mut self, r: &FxRate) -> Result<FxRateId> {
        if r.rate <= Decimal::ZERO {
            return Err(Error::invalid("rate", "an FX rate must be more than 0"));
        }
        if r.from == r.to {
            return Err(Error::invalid(
                "to_currency",
                "an FX rate converts between two different currencies",
            ));
        }
        let existing = self.fx_rate_on(r.date, r.from, r.to)?;
        match existing {
            None => {
                self.insert_row("fx_rates", "id", &r.id.to_string(), fx_columns(r))?;
                Ok(r.id)
            }
            Some(old) => {
                let mut new = r.clone();
                new.id = old.id;
                self.update_row(
                    "fx_rates",
                    "id",
                    &old.id.to_string(),
                    &fx_columns(&old),
                    &fx_columns(&new),
                )?;
                Ok(old.id)
            }
        }
    }

    pub fn delete_fx_rate(&mut self, id: FxRateId) -> Result<()> {
        self.soft_delete_row("fx_rates", &id.to_string())
    }

    // --- annotations -------------------------------------------------------

    pub fn create_annotation(&mut self, a: &Annotation) -> Result<AnnotationId> {
        self.check_annotation(a)?;
        self.insert_row(
            "annotations",
            "id",
            &a.id.to_string(),
            annotation_columns(a),
        )?;
        Ok(a.id)
    }

    pub fn update_annotation(&mut self, a: &Annotation) -> Result<()> {
        let old = self
            .annotations()?
            .into_iter()
            .find(|n| n.id == a.id)
            .ok_or_else(|| Error::not_found("annotations", a.id))?;
        self.check_annotation(a)?;
        self.update_row(
            "annotations",
            "id",
            &a.id.to_string(),
            &annotation_columns(&old),
            &annotation_columns(a),
        )?;
        Ok(())
    }

    pub fn delete_annotation(&mut self, id: AnnotationId) -> Result<()> {
        self.soft_delete_row("annotations", &id.to_string())
    }

    fn check_annotation(&self, a: &Annotation) -> Result<()> {
        required_name("text", &a.text)?;
        if let Some(account) = a.account_id {
            self.account(account)
                .map_err(|_| Error::invalid("account_id", "the account doesn't exist"))?;
        }
        Ok(())
    }

    // --- settings ----------------------------------------------------------

    /// Sets a synced setting, such as `display_currency`. Logged like any write.
    pub fn set_setting(&mut self, key: &str, value: &str) -> Result<()> {
        required_name("key", key)?;
        let new = vec![("value", Val::text(value))];
        match self.setting(key)? {
            None => self.insert_row("settings", "key", key, new),
            Some(old) => self
                .update_row(
                    "settings",
                    "key",
                    key,
                    &vec![("value", Val::text(old))],
                    &new,
                )
                .map(|_| ()),
        }
    }

    /// Sets a value that belongs to this device only. Not logged and never synced.
    pub fn set_local_setting(&mut self, key: &str, value: &str) -> Result<()> {
        required_name("key", key)?;
        if key == "device_id" {
            return Err(Error::invalid("key", "the device ID never changes"));
        }
        self.conn().execute(
            "INSERT INTO local_settings (key, value) VALUES (?1, ?2)
             ON CONFLICT (key) DO UPDATE SET value = excluded.value",
            [key, value],
        )?;
        Ok(())
    }

    /// Removes a device-only value. Not logged.
    pub fn delete_local_setting(&mut self, key: &str) -> Result<()> {
        required_name("key", key)?;
        if key == "device_id" {
            return Err(Error::invalid("key", "the device ID can't be removed"));
        }
        self.conn()
            .execute("DELETE FROM local_settings WHERE key = ?1", [key])?;
        Ok(())
    }

    // --- helpers -----------------------------------------------------------

    pub(crate) fn unique_name(
        &self,
        table: &'static str,
        name: &str,
        except_id: Option<&str>,
    ) -> Result<()> {
        let clash: Option<String> = self
            .conn()
            .query_row(
                &format!("SELECT id FROM {table} WHERE name = ?1 AND deleted_at IS NULL"),
                [name],
                |row| row.get(0),
            )
            .optional()?;
        match clash {
            Some(id) if Some(id.as_str()) != except_id => Err(Error::invalid(
                "name",
                format!("\"{name}\" is already in the list"),
            )),
            _ => Ok(()),
        }
    }

    pub(crate) fn not_in_use(
        &self,
        table: &'static str,
        column: &'static str,
        id: &str,
        what: &'static str,
    ) -> Result<()> {
        let users: i64 = self.conn().query_row(
            &format!("SELECT COUNT(*) FROM {table} WHERE {column} = ?1 AND deleted_at IS NULL"),
            [id],
            |row| row.get(0),
        )?;
        if users > 0 {
            Err(Error::invalid(
                "id",
                format!("this {what} is still used by {users} {table}"),
            ))
        } else {
            Ok(())
        }
    }
}

// ---------------------------------------------------------------------------
// Reads.

/// Reading records. Implemented by [`Db`] and by [`Writer`]. Only live rows
/// (not soft deleted) are returned; asking for a deleted or unknown ID gives
/// [`Error::NotFound`].
pub trait Queries: sealed::Connected {
    fn account_types(&self) -> Result<Vec<AccountType>> {
        rows(
            self.connection(),
            &format!(
                "SELECT {ACCOUNT_TYPE_COLUMNS} FROM account_types
                 WHERE deleted_at IS NULL ORDER BY sort_order, name"
            ),
            [],
        )?
        .iter()
        .map(read_account_type)
        .collect()
    }

    /// Every account type's name in the order the types were created (their
    /// IDs are UUIDv7), with deleted ones as `None` so they keep their place.
    fn account_type_names_by_creation(&self) -> Result<Vec<Option<String>>> {
        let mut statement = self.connection().prepare(
            "SELECT CASE WHEN deleted_at IS NULL THEN name END
             FROM account_types ORDER BY id",
        )?;
        let names = statement.query_map([], |r| r.get(0))?;
        Ok(names.collect::<rusqlite::Result<_>>()?)
    }

    fn account_type(&self, id: AccountTypeId) -> Result<AccountType> {
        one(
            rows(
                self.connection(),
                &format!(
                    "SELECT {ACCOUNT_TYPE_COLUMNS} FROM account_types
                     WHERE id = ?1 AND deleted_at IS NULL"
                ),
                [id.to_string()],
            )?,
            "account_types",
            id,
            read_account_type,
        )
    }

    fn tax_treatments(&self) -> Result<Vec<TaxTreatment>> {
        rows(
            self.connection(),
            "SELECT id, name, tax_class, sort_order FROM tax_treatments
             WHERE deleted_at IS NULL ORDER BY sort_order, name",
            [],
        )?
        .iter()
        .map(read_tax_treatment)
        .collect()
    }

    fn tax_treatment(&self, id: TaxTreatmentId) -> Result<TaxTreatment> {
        one(
            rows(
                self.connection(),
                "SELECT id, name, tax_class, sort_order FROM tax_treatments
                 WHERE id = ?1 AND deleted_at IS NULL",
                [id.to_string()],
            )?,
            "tax_treatments",
            id,
            read_tax_treatment,
        )
    }

    fn groups(&self) -> Result<Vec<AccountGroup>> {
        rows(
            self.connection(),
            "SELECT id, name, notes FROM account_groups WHERE deleted_at IS NULL ORDER BY name",
            [],
        )?
        .iter()
        .map(read_group)
        .collect()
    }

    fn group(&self, id: AccountGroupId) -> Result<AccountGroup> {
        one(
            rows(
                self.connection(),
                "SELECT id, name, notes FROM account_groups WHERE id = ?1 AND deleted_at IS NULL",
                [id.to_string()],
            )?,
            "account_groups",
            id,
            read_group,
        )
    }

    /// Every live account, open or closed.
    fn accounts(&self) -> Result<Vec<Account>> {
        rows(
            self.connection(),
            &format!("SELECT {ACCOUNT_COLUMNS} FROM accounts WHERE deleted_at IS NULL ORDER BY sort_order, name"),
            [],
        )?
        .iter()
        .map(read_account)
        .collect()
    }

    fn account(&self, id: AccountId) -> Result<Account> {
        one(
            rows(
                self.connection(),
                &format!(
                    "SELECT {ACCOUNT_COLUMNS} FROM accounts WHERE id = ?1 AND deleted_at IS NULL"
                ),
                [id.to_string()],
            )?,
            "accounts",
            id,
            read_account,
        )
    }

    /// Every live check-in, oldest first.
    fn checkins(&self) -> Result<Vec<Checkin>> {
        rows(
            self.connection(),
            "SELECT id, date, notes FROM checkins WHERE deleted_at IS NULL ORDER BY date, id",
            [],
        )?
        .iter()
        .map(read_checkin)
        .collect()
    }

    fn checkin(&self, id: CheckinId) -> Result<Checkin> {
        one(
            rows(
                self.connection(),
                "SELECT id, date, notes FROM checkins WHERE id = ?1 AND deleted_at IS NULL",
                [id.to_string()],
            )?,
            "checkins",
            id,
            read_checkin,
        )
    }

    /// Every live entry with its parts, ordered by date, then account.
    fn entries(&self) -> Result<Vec<Entry>> {
        load_entries(self.connection(), "", [])
    }

    /// One account's live entries, oldest first.
    fn entries_for_account(&self, account: AccountId) -> Result<Vec<Entry>> {
        load_entries(
            self.connection(),
            "AND e.account_id = ?1",
            [account.to_string()],
        )
    }

    /// The live entries saved by one check-in.
    fn entries_for_checkin(&self, checkin: CheckinId) -> Result<Vec<Entry>> {
        load_entries(
            self.connection(),
            "AND e.checkin_id = ?1",
            [checkin.to_string()],
        )
    }

    fn entry(&self, id: EntryId) -> Result<Entry> {
        load_entries(self.connection(), "AND e.id = ?1", [id.to_string()])?
            .pop()
            .ok_or_else(|| Error::not_found("entries", id))
    }

    /// The account's live entry on exactly `date`, if there is one.
    fn entry_on(&self, account: AccountId, date: NaiveDate) -> Result<Option<Entry>> {
        Ok(load_entries(
            self.connection(),
            "AND e.account_id = ?1 AND e.date = ?2",
            [account.to_string(), date.to_string()],
        )?
        .pop())
    }

    /// Every live FX rate, oldest first.
    fn fx_rates(&self) -> Result<Vec<FxRate>> {
        rows(
            self.connection(),
            "SELECT id, date, from_currency, to_currency, rate, source FROM fx_rates
             WHERE deleted_at IS NULL ORDER BY date, from_currency, to_currency",
            [],
        )?
        .iter()
        .map(read_fx)
        .collect()
    }

    /// The rate a date uses for exactly this pair: the latest live rate
    /// stored on or before `date`, with its own date and source, for the tag
    /// screens show beside a rate (spec 009). Doesn't look at the opposite pair.
    fn fx_rate_in_force(
        &self,
        date: NaiveDate,
        from: Currency,
        to: Currency,
    ) -> Result<Option<FxRate>> {
        rows(
            self.connection(),
            "SELECT id, date, from_currency, to_currency, rate, source FROM fx_rates
             WHERE date <= ?1 AND from_currency = ?2 AND to_currency = ?3 AND deleted_at IS NULL
             ORDER BY date DESC LIMIT 1",
            [date.to_string(), from.to_string(), to.to_string()],
        )?
        .first()
        .map(read_fx)
        .transpose()
    }

    /// The live rate stored for exactly this date and pair, if any.
    fn fx_rate_on(&self, date: NaiveDate, from: Currency, to: Currency) -> Result<Option<FxRate>> {
        rows(
            self.connection(),
            "SELECT id, date, from_currency, to_currency, rate, source FROM fx_rates
             WHERE date = ?1 AND from_currency = ?2 AND to_currency = ?3 AND deleted_at IS NULL",
            [date.to_string(), from.to_string(), to.to_string()],
        )?
        .first()
        .map(read_fx)
        .transpose()
    }

    /// Every live annotation, oldest first.
    fn annotations(&self) -> Result<Vec<Annotation>> {
        rows(
            self.connection(),
            "SELECT id, date, account_id, text FROM annotations
             WHERE deleted_at IS NULL ORDER BY date, id",
            [],
        )?
        .iter()
        .map(|r| {
            Ok(Annotation {
                id: r.parse(0)?,
                date: r.parse(1)?,
                account_id: r.parse_opt(2)?,
                text: r.text(3)?,
            })
        })
        .collect()
    }

    /// Every live asset class, ordered by sort order, then name.
    fn asset_classes(&self) -> Result<Vec<AssetClass>> {
        crate::holdings::asset_classes(self.connection())
    }

    fn asset_class(&self, id: AssetClassId) -> Result<AssetClass> {
        crate::holdings::asset_class(self.connection(), id)
    }

    /// The kind and currency of each general security (spec 027), which
    /// [`Self::securities`] leaves out.
    fn general_securities(
        &self,
    ) -> Result<std::collections::HashMap<SecurityId, (PartKind, crate::Currency)>> {
        crate::holdings::general_keys(self.connection())
    }

    /// The past asset mix (spec 040), oldest range first.
    fn past_mix(&self) -> Result<Vec<crate::past_mix::PastMixPeriod>> {
        crate::past_mix::periods(self.connection())
    }

    /// Every live security, ordered by name.
    fn securities(&self) -> Result<Vec<Security>> {
        crate::holdings::securities(self.connection())
    }

    fn security(&self, id: SecurityId) -> Result<Security> {
        crate::holdings::security(self.connection(), id)
    }

    /// The live `currency` security for `currency`, if there is one.
    fn currency_security(&self, currency: Currency) -> Result<Option<Security>> {
        crate::holdings::currency_security(self.connection(), currency)
    }

    /// Every live target set with its live lines, oldest first.
    fn target_sets(&self) -> Result<Vec<TargetSet>> {
        crate::holdings::target_sets(self.connection())
    }

    /// The latest live target set with `effective_on` on or before `date`.
    fn target_set_in_force(&self, date: NaiveDate) -> Result<Option<TargetSet>> {
        Ok(self
            .target_sets()?
            .into_iter()
            .rfind(|t| t.effective_on <= date))
    }

    /// True when `entry_holdings` has any row of a real security, live or deleted.
    fn has_any_holding_row(&self) -> Result<bool> {
        crate::holdings::has_any_holding_row(self.connection())
    }

    /// True when `asset_classes` has ever had a row, live or deleted.
    fn has_ever_had_asset_class(&self) -> Result<bool> {
        crate::holdings::has_ever_had_asset_class(self.connection())
    }

    fn setting(&self, key: &str) -> Result<Option<String>> {
        Ok(self
            .connection()
            .query_row("SELECT value FROM settings WHERE key = ?1", [key], |row| {
                row.get(0)
            })
            .optional()?)
    }

    /// Every synced setting, by key.
    fn settings(&self) -> Result<Vec<(String, String)>> {
        rows(
            self.connection(),
            "SELECT key, value FROM settings ORDER BY key",
            [],
        )?
        .iter()
        .map(|r| Ok((r.text(0)?, r.text(1)?)))
        .collect()
    }

    /// Every device-only value, by key, including `device_id`.
    fn local_settings(&self) -> Result<Vec<(String, String)>> {
        rows(
            self.connection(),
            "SELECT key, value FROM local_settings ORDER BY key",
            [],
        )?
        .iter()
        .map(|r| Ok((r.text(0)?, r.text(1)?)))
        .collect()
    }

    fn local_setting(&self, key: &str) -> Result<Option<String>> {
        Ok(self
            .connection()
            .query_row(
                "SELECT value FROM local_settings WHERE key = ?1",
                [key],
                |row| row.get(0),
            )
            .optional()?)
    }

    /// The whole change log, in the order the changes happened.
    fn changes(&self) -> Result<Vec<Change>> {
        rows(
            self.connection(),
            "SELECT id, at, device_id, table_name, row_id, op, old_values, new_values
             FROM changes ORDER BY at, id",
            [],
        )?
        .iter()
        .map(|r| {
            Ok(Change {
                id: r.parse(0)?,
                at: r.text(1)?,
                device_id: r.text(2)?,
                table_name: r.text(3)?,
                row_id: r.text(4)?,
                op: ChangeOp::parse(&r.text(5)?).map_err(corrupt)?,
                old_values: r.opt_text(6)?,
                new_values: r.text(7)?,
            })
        })
        .collect()
    }
}

impl Queries for Db {}
impl Queries for Writer<'_> {}

/// Keeps the raw connection private to the core: code outside `newt-core`
/// can read through `Queries` but can't reach the connection, so it can't
/// write around the logged write path.
mod sealed {
    use rusqlite::Connection;

    use crate::db::{Db, Writer};

    pub trait Connected {
        fn connection(&self) -> &Connection;
    }

    impl Connected for Db {
        fn connection(&self) -> &Connection {
            self.conn()
        }
    }

    impl Connected for Writer<'_> {
        fn connection(&self) -> &Connection {
            self.conn()
        }
    }
}

// ---------------------------------------------------------------------------
// Turning rows back into records.

const ACCOUNT_COLUMNS: &str = "id, name, institution, type_id, tax_treatment_id, group_id, currency, \
     default_ownership, credit_limit, number_hint, opened_on, closed_on, notes, sort_order, \
     asset_class_id, classify_by_holdings";

const ACCOUNT_TYPE_COLUMNS: &str =
    "id, name, category, default_part_kind, sort_order, default_asset_class_id";

/// One row as plain values, so parsing can return NeWT's own errors.
pub(crate) struct Raw(pub(crate) Vec<Value>);

pub(crate) fn corrupt(error: impl std::fmt::Display) -> Error {
    Error::Corrupt(error.to_string())
}

impl Raw {
    pub(crate) fn opt_text(&self, i: usize) -> Result<Option<String>> {
        match self.0.get(i) {
            Some(Value::Null) | None => Ok(None),
            Some(Value::Text(text)) => Ok(Some(text.clone())),
            Some(other) => Err(corrupt(format!("expected text, found {other:?}"))),
        }
    }

    pub(crate) fn text(&self, i: usize) -> Result<String> {
        self.opt_text(i)?
            .ok_or_else(|| corrupt(format!("column {i} is empty")))
    }

    pub(crate) fn opt_int(&self, i: usize) -> Result<Option<i64>> {
        match self.0.get(i) {
            Some(Value::Null) | None => Ok(None),
            _ => self.int(i).map(Some),
        }
    }

    pub(crate) fn int(&self, i: usize) -> Result<i64> {
        match self.0.get(i) {
            Some(Value::Integer(n)) => Ok(*n),
            other => Err(corrupt(format!("expected an integer, found {other:?}"))),
        }
    }

    /// Like [`Self::parse`], for a column that may be empty.
    pub(crate) fn opt_parse<T: FromStr>(&self, i: usize) -> Result<Option<T>>
    where
        T::Err: std::fmt::Display,
    {
        self.opt_text(i)?.map(|_| self.parse(i)).transpose()
    }

    pub(crate) fn parse<T: FromStr>(&self, i: usize) -> Result<T>
    where
        T::Err: std::fmt::Display,
    {
        let text = self.text(i)?;
        text.parse()
            .map_err(|e| corrupt(format!("\"{text}\": {e}")))
    }

    pub(crate) fn parse_opt<T: FromStr>(&self, i: usize) -> Result<Option<T>>
    where
        T::Err: std::fmt::Display,
    {
        match self.opt_text(i)? {
            None => Ok(None),
            Some(text) => text
                .parse()
                .map(Some)
                .map_err(|e| corrupt(format!("\"{text}\": {e}"))),
        }
    }

    pub(crate) fn decimal(&self, i: usize) -> Result<Decimal> {
        let text = self.text(i)?;
        parse_decimal("decimal", &text).map_err(corrupt)
    }

    pub(crate) fn opt_decimal(&self, i: usize) -> Result<Option<Decimal>> {
        match self.opt_text(i)? {
            None => Ok(None),
            Some(text) => parse_decimal("decimal", &text).map(Some).map_err(corrupt),
        }
    }
}

pub(crate) fn rows(conn: &Connection, sql: &str, params: impl Params) -> Result<Vec<Raw>> {
    let mut stmt = conn.prepare(sql)?;
    let width = stmt.column_count();
    let found = stmt
        .query_map(params, |row| {
            (0..width)
                .map(|i| row.get::<_, Value>(i))
                .collect::<rusqlite::Result<Vec<Value>>>()
                .map(Raw)
        })?
        .collect::<rusqlite::Result<Vec<Raw>>>()?;
    Ok(found)
}

pub(crate) fn one<T>(
    mut found: Vec<Raw>,
    table: &'static str,
    id: impl ToString,
    read: impl Fn(&Raw) -> Result<T>,
) -> Result<T> {
    match found.pop() {
        Some(row) => read(&row),
        None => Err(Error::not_found(table, id)),
    }
}

fn read_account_type(r: &Raw) -> Result<AccountType> {
    Ok(AccountType {
        id: r.parse(0)?,
        name: r.text(1)?,
        category: Category::parse(&r.text(2)?).map_err(corrupt)?,
        default_part_kind: PartKind::parse(&r.text(3)?).map_err(corrupt)?,
        sort_order: r.int(4)?,
        default_asset_class_id: r.parse_opt(5)?,
    })
}

fn read_tax_treatment(r: &Raw) -> Result<TaxTreatment> {
    Ok(TaxTreatment {
        id: r.parse(0)?,
        name: r.text(1)?,
        tax_class: TaxClass::parse(&r.text(2)?).map_err(corrupt)?,
        sort_order: r.int(3)?,
    })
}

fn read_group(r: &Raw) -> Result<AccountGroup> {
    Ok(AccountGroup {
        id: r.parse(0)?,
        name: r.text(1)?,
        notes: r.opt_text(2)?,
    })
}

fn read_account(r: &Raw) -> Result<Account> {
    Ok(Account {
        id: r.parse(0)?,
        name: r.text(1)?,
        institution: r.opt_text(2)?,
        type_id: r.parse(3)?,
        tax_treatment_id: r.parse_opt(4)?,
        group_id: r.parse_opt(5)?,
        currency: r.parse(6)?,
        default_ownership: r.parse::<Ownership>(7)?,
        credit_limit: r.opt_decimal(8)?,
        number_hint: r.opt_text(9)?,
        opened_on: r.parse_opt(10)?,
        closed_on: r.parse_opt(11)?,
        notes: r.opt_text(12)?,
        sort_order: r.int(13)?,
        asset_class_id: r.parse_opt(14)?,
        classify_by_holdings: r.int(15)? != 0,
    })
}

fn read_checkin(r: &Raw) -> Result<Checkin> {
    Ok(Checkin {
        id: r.parse(0)?,
        date: r.parse(1)?,
        notes: r.opt_text(2)?,
    })
}

fn read_fx(r: &Raw) -> Result<FxRate> {
    Ok(FxRate {
        id: r.parse(0)?,
        date: r.parse(1)?,
        from: r.parse(2)?,
        to: r.parse(3)?,
        rate: r.decimal(4)?,
        source: FxSource::parse(&r.text(5)?).map_err(corrupt)?,
    })
}

/// Loads live entries matching `filter` (an `AND ...` clause on `e`), each
/// with its live holdings and the balance they add up to.
pub(crate) fn load_entries(
    conn: &Connection,
    filter: &str,
    params: impl Params + Clone,
) -> Result<Vec<Entry>> {
    let mut entries: Vec<Entry> = rows(
        conn,
        &format!(
            "SELECT e.id, e.account_id, e.date, e.checkin_id, e.ownership, e.book_value, e.notes
             FROM entries e WHERE e.deleted_at IS NULL {filter}
             ORDER BY e.date, e.account_id"
        ),
        params.clone(),
    )?
    .iter()
    .map(|r| {
        Ok(Entry {
            id: r.parse(0)?,
            account_id: r.parse(1)?,
            date: r.parse(2)?,
            checkin_id: r.parse_opt(3)?,
            ownership: r.parse::<Ownership>(4)?,
            book_value: r.opt_decimal(5)?,
            parts: Vec::new(),
            notes: r.opt_text(6)?,
            holdings: Vec::new(),
        })
    })
    .collect::<Result<_>>()?;

    let mut balances = crate::holdings::load_balances(conn, filter, params.clone())?;
    let mut holdings = crate::holdings::load_holdings(conn, filter, params)?;
    let securities = crate::holdings::security_keys(conn)?;
    for entry in &mut entries {
        entry.holdings = holdings.remove(&entry.id).unwrap_or_default();
        entry.parts = if entry.holdings.is_empty() {
            balances.remove(&entry.id).unwrap_or_default()
        } else {
            crate::holdings::parts_of(&securities, &entry.holdings)?
        };
    }
    Ok(entries)
}

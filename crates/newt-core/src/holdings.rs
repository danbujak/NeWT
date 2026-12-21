//! Asset classes, securities, holdings and target sets (specs 017 and 018):
//! reading them, and the writes that keep spec 017's rules.
//!
//! Entries with holdings are saved by [`Writer::save_entry`] in `store.rs`,
//! which calls the helpers here to write the parts from the holdings.

use std::collections::{BTreeMap, HashMap, HashSet};

use rusqlite::{Connection, Params};
use rust_decimal::Decimal;

use crate::db::{Columns, Val, Writer};
use crate::error::{Error, Result};
use crate::ids::*;
use crate::model::*;
use crate::money::{Currency, Money};
use crate::store::{FROM_HOLDINGS, Queries, Raw, corrupt, one, rows};

// ---------------------------------------------------------------------------
// Columns.

fn class_columns(c: &AssetClass) -> Columns {
    vec![
        ("name", Val::text(&c.name)),
        ("parent_id", Val::opt(c.parent_id)),
        ("sort_order", Val::Int(c.sort_order)),
    ]
}

fn security_columns(s: &Security) -> Columns {
    vec![
        ("kind", Val::text(s.kind)),
        ("symbol", Val::opt(s.symbol.as_ref())),
        ("exchange", Val::opt(s.exchange.as_ref())),
        ("name", Val::text(&s.name)),
        ("currency", Val::text(s.currency)),
        ("asset_class_id", Val::text(s.asset_class_id)),
        ("notes", Val::opt(s.notes.as_ref())),
    ]
}

fn holding_columns(entry_id: EntryId, h: &Holding) -> Columns {
    vec![
        ("entry_id", Val::text(entry_id)),
        ("security_id", Val::text(h.security_id)),
        ("value", Val::text(zero_unsigned(h.value))),
        ("quantity", Val::opt(h.quantity.map(zero_unsigned))),
    ]
}

fn target_columns(t: &TargetSet) -> Columns {
    vec![
        ("effective_on", Val::text(t.effective_on)),
        ("notes", Val::opt(t.notes.as_ref())),
    ]
}

fn target_line_columns(target_id: TargetSetId, l: &TargetLine) -> Columns {
    vec![
        ("target_id", Val::text(target_id)),
        ("asset_class_id", Val::text(l.asset_class_id)),
        ("share", Val::text(l.share)),
    ]
}

fn zero_unsigned(mut d: Decimal) -> Decimal {
    if d.is_zero() {
        d.set_sign_positive(true);
    }
    d
}

// ---------------------------------------------------------------------------
// Reads.

const CLASS_COLUMNS: &str = "id, name, parent_id, sort_order";
const SECURITY_COLUMNS: &str = "id, kind, symbol, exchange, name, currency, asset_class_id, notes";

fn read_class(r: &Raw) -> Result<AssetClass> {
    Ok(AssetClass {
        id: r.parse(0)?,
        name: r.text(1)?,
        parent_id: r.parse_opt(2)?,
        sort_order: r.int(3)?,
    })
}

fn read_security(r: &Raw) -> Result<Security> {
    Ok(Security {
        id: r.parse(0)?,
        kind: SecurityKind::parse(&r.text(1)?).map_err(corrupt)?,
        symbol: r.opt_text(2)?,
        exchange: r.opt_text(3)?,
        name: r.text(4)?,
        currency: r.parse(5)?,
        asset_class_id: r.parse(6)?,
        notes: r.opt_text(7)?,
    })
}

pub(crate) fn asset_classes(conn: &Connection) -> Result<Vec<AssetClass>> {
    rows(
        conn,
        &format!(
            "SELECT {CLASS_COLUMNS} FROM asset_classes WHERE deleted_at IS NULL
             ORDER BY sort_order, name, id"
        ),
        [],
    )?
    .iter()
    .map(read_class)
    .collect()
}

pub(crate) fn asset_class(conn: &Connection, id: AssetClassId) -> Result<AssetClass> {
    one(
        rows(
            conn,
            &format!(
                "SELECT {CLASS_COLUMNS} FROM asset_classes WHERE id = ?1 AND deleted_at IS NULL"
            ),
            [id.to_string()],
        )?,
        "asset_classes",
        id,
        read_class,
    )
}

pub(crate) fn securities(conn: &Connection) -> Result<Vec<Security>> {
    rows(
        conn,
        &format!(
            "SELECT {SECURITY_COLUMNS} FROM securities WHERE deleted_at IS NULL ORDER BY name, id"
        ),
        [],
    )?
    .iter()
    .map(read_security)
    .collect()
}

pub(crate) fn security(conn: &Connection, id: SecurityId) -> Result<Security> {
    one(
        rows(
            conn,
            &format!(
                "SELECT {SECURITY_COLUMNS} FROM securities WHERE id = ?1 AND deleted_at IS NULL"
            ),
            [id.to_string()],
        )?,
        "securities",
        id,
        read_security,
    )
}

pub(crate) fn currency_security(conn: &Connection, currency: Currency) -> Result<Option<Security>> {
    rows(
        conn,
        &format!(
            "SELECT {SECURITY_COLUMNS} FROM securities
             WHERE kind = 'currency' AND currency = ?1 AND deleted_at IS NULL"
        ),
        [currency.to_string()],
    )?
    .first()
    .map(read_security)
    .transpose()
}

pub(crate) fn target_sets(conn: &Connection) -> Result<Vec<TargetSet>> {
    let mut sets: Vec<TargetSet> = rows(
        conn,
        "SELECT id, effective_on, notes FROM allocation_targets
         WHERE deleted_at IS NULL ORDER BY effective_on, id",
        [],
    )?
    .iter()
    .map(|r| {
        Ok(TargetSet {
            id: r.parse(0)?,
            effective_on: r.parse(1)?,
            notes: r.opt_text(2)?,
            lines: Vec::new(),
        })
    })
    .collect::<Result<_>>()?;
    let mut lines: HashMap<TargetSetId, Vec<TargetLine>> = HashMap::new();
    for r in rows(
        conn,
        "SELECT l.target_id, l.id, l.asset_class_id, l.share
         FROM allocation_target_lines l JOIN allocation_targets t ON t.id = l.target_id
         JOIN asset_classes c ON c.id = l.asset_class_id
         WHERE l.deleted_at IS NULL AND t.deleted_at IS NULL
         ORDER BY c.sort_order, c.name, l.id",
        [],
    )? {
        let target: TargetSetId = r.parse(0)?;
        lines.entry(target).or_default().push(TargetLine {
            id: r.parse(1)?,
            asset_class_id: r.parse(2)?,
            share: Share::new(r.decimal(3)?).map_err(corrupt)?,
        });
    }
    for set in &mut sets {
        set.lines = lines.remove(&set.id).unwrap_or_default();
    }
    Ok(sets)
}

pub(crate) fn has_any_holding_row(conn: &Connection) -> Result<bool> {
    Ok(
        conn.query_row("SELECT EXISTS (SELECT 1 FROM entry_holdings)", [], |row| {
            row.get(0)
        })?,
    )
}

pub(crate) fn has_ever_had_asset_class(conn: &Connection) -> Result<bool> {
    Ok(
        conn.query_row("SELECT EXISTS (SELECT 1 FROM asset_classes)", [], |row| {
            row.get(0)
        })?,
    )
}

/// The live holdings of the live entries matching `filter` (an `AND ...`
/// clause on `e`), by entry, ordered by security name.
pub(crate) fn load_holdings(
    conn: &Connection,
    filter: &str,
    params: impl Params,
) -> Result<HashMap<EntryId, Vec<Holding>>> {
    let mut out: HashMap<EntryId, Vec<Holding>> = HashMap::new();
    for r in rows(
        conn,
        &format!(
            "SELECT h.entry_id, h.id, h.security_id, h.value, h.quantity
             FROM entry_holdings h JOIN entries e ON e.id = h.entry_id
             JOIN securities s ON s.id = h.security_id
             WHERE h.deleted_at IS NULL AND e.deleted_at IS NULL {filter}
             ORDER BY s.name, h.id"
        ),
        params,
    )? {
        let entry_id: EntryId = r.parse(0)?;
        out.entry(entry_id).or_default().push(Holding {
            id: r.parse(1)?,
            security_id: r.parse(2)?,
            value: r.decimal(3)?,
            quantity: r.opt_decimal(4)?,
        });
    }
    Ok(out)
}

/// The parts that `holdings` add up to: one per part kind and currency, each
/// the exact sum of its holdings' values. Saving an entry and the entry
/// form's live preview both use this, so they always agree.
pub(crate) fn parts_from_holdings(
    q: &impl Queries,
    holdings: &[Holding],
) -> Result<Vec<EntryPart>> {
    let mut sums: BTreeMap<(PartKind, Currency), Decimal> = BTreeMap::new();
    for h in holdings {
        let s = q.security(h.security_id)?;
        *sums.entry((s.kind.part_kind(), s.currency)).or_default() += h.value;
    }
    Ok(sums
        .into_iter()
        .map(|((kind, currency), amount)| EntryPart::new(kind, Money::new(amount, currency)))
        .collect())
}

// ---------------------------------------------------------------------------
// Writes.

impl Writer<'_> {
    // --- asset classes -----------------------------------------------------

    pub fn create_asset_class(&mut self, c: &AssetClass) -> Result<AssetClassId> {
        self.check_class(c, None)?;
        self.insert_row("asset_classes", "id", &c.id.to_string(), class_columns(c))?;
        Ok(c.id)
    }

    pub fn update_asset_class(&mut self, c: &AssetClass) -> Result<()> {
        let old = self.asset_class(c.id)?;
        self.check_class(c, Some(c.id))?;
        if c.parent_id != old.parent_id {
            let used: i64 = self.conn().query_row(
                "SELECT COUNT(*) FROM allocation_target_lines
                 WHERE asset_class_id = ?1 AND deleted_at IS NULL",
                [c.id.to_string()],
                |row| row.get(0),
            )?;
            if used > 0 {
                return Err(Error::invalid(
                    "parent_id",
                    "this class is used by a target set, and moving it would change what that set means",
                ));
            }
        }
        self.update_row(
            "asset_classes",
            "id",
            &c.id.to_string(),
            &class_columns(&old),
            &class_columns(c),
        )?;
        Ok(())
    }

    pub fn delete_asset_class(&mut self, id: AssetClassId) -> Result<()> {
        self.asset_class(id)?;
        let key = id.to_string();
        self.not_in_use("asset_classes", "parent_id", &key, "asset class")?;
        self.not_in_use("securities", "asset_class_id", &key, "asset class")?;
        self.not_in_use("accounts", "asset_class_id", &key, "asset class")?;
        self.not_in_use(
            "account_types",
            "default_asset_class_id",
            &key,
            "asset class",
        )?;
        self.not_in_use(
            "allocation_target_lines",
            "asset_class_id",
            &key,
            "asset class",
        )?;
        self.soft_delete_row("asset_classes", &key)
    }

    /// Rule 1 of spec 017: the parent is a live top-level class, a class with
    /// children can't get a parent, and names are unique ignoring case.
    fn check_class(&self, c: &AssetClass, except: Option<AssetClassId>) -> Result<()> {
        if c.name.trim().is_empty() {
            return Err(Error::invalid("name", "must not be empty"));
        }
        let clash: Option<String> = rusqlite::OptionalExtension::optional(self.conn().query_row(
            "SELECT id FROM asset_classes WHERE lower(name) = lower(?1) AND deleted_at IS NULL",
            [c.name.trim()],
            |row| row.get(0),
        ))?;
        if clash.is_some_and(|id| Some(id) != except.map(|e| e.to_string())) {
            return Err(Error::invalid(
                "name",
                format!("\"{}\" is already an asset class", c.name.trim()),
            ));
        }
        if let Some(parent) = c.parent_id {
            if parent == c.id {
                return Err(Error::invalid(
                    "parent_id",
                    "a class can't be its own parent",
                ));
            }
            let parent = self
                .asset_class(parent)
                .map_err(|_| Error::invalid("parent_id", "the parent class doesn't exist"))?;
            if parent.parent_id.is_some() {
                return Err(Error::invalid(
                    "parent_id",
                    "classes have two levels: the parent must be a top-level class",
                ));
            }
            let children: i64 = self.conn().query_row(
                "SELECT COUNT(*) FROM asset_classes WHERE parent_id = ?1 AND deleted_at IS NULL",
                [c.id.to_string()],
                |row| row.get(0),
            )?;
            if children > 0 {
                return Err(Error::invalid(
                    "parent_id",
                    "this class has classes below it, so it can't be moved under another",
                ));
            }
        }
        Ok(())
    }

    // --- securities --------------------------------------------------------

    pub fn create_security(&mut self, s: &Security) -> Result<SecurityId> {
        self.check_security(s, None)?;
        self.insert_row("securities", "id", &s.id.to_string(), security_columns(s))?;
        Ok(s.id)
    }

    pub fn update_security(&mut self, s: &Security) -> Result<()> {
        let old = self.security(s.id)?;
        self.check_security(s, Some(s.id))?;
        if (s.kind != old.kind || s.currency != old.currency) && self.security_has_holdings(s.id)? {
            return Err(Error::invalid(
                "kind",
                "holdings use this security, so its kind and currency can't change",
            ));
        }
        self.update_row(
            "securities",
            "id",
            &s.id.to_string(),
            &security_columns(&old),
            &security_columns(s),
        )?;
        Ok(())
    }

    pub fn delete_security(&mut self, id: SecurityId) -> Result<()> {
        self.security(id)?;
        self.not_in_use("entry_holdings", "security_id", &id.to_string(), "security")?;
        self.soft_delete_row("securities", &id.to_string())
    }

    fn security_has_holdings(&self, id: SecurityId) -> Result<bool> {
        let n: i64 = self.conn().query_row(
            "SELECT COUNT(*) FROM entry_holdings WHERE security_id = ?1 AND deleted_at IS NULL",
            [id.to_string()],
            |row| row.get(0),
        )?;
        Ok(n > 0)
    }

    /// Rule 2 of spec 017.
    fn check_security(&self, s: &Security, except: Option<SecurityId>) -> Result<()> {
        if s.name.trim().is_empty() {
            return Err(Error::invalid("name", "must not be empty"));
        }
        self.asset_class(s.asset_class_id)
            .map_err(|_| Error::invalid("asset_class_id", "the asset class doesn't exist"))?;
        let other = |id: &str| Some(id) != except.map(|e| e.to_string()).as_deref();
        if s.kind == SecurityKind::Currency {
            if s.symbol.is_some() {
                return Err(Error::invalid("symbol", "a currency has no symbol"));
            }
            let taken: Vec<String> = rows(
                self.conn(),
                "SELECT id FROM securities WHERE kind = 'currency' AND currency = ?1 AND deleted_at IS NULL",
                [s.currency.to_string()],
            )?
            .iter()
            .map(|r| r.text(0))
            .collect::<Result<_>>()?;
            if taken.iter().any(|id| other(id)) {
                return Err(Error::invalid(
                    "currency",
                    format!("there is already a cash security in {}", s.currency),
                ));
            }
        }
        if let Some(symbol) = s.symbol.as_deref() {
            if symbol.trim().is_empty() {
                return Err(Error::invalid("symbol", "must not be empty when given"));
            }
            let taken: Vec<String> = rows(
                self.conn(),
                "SELECT id FROM securities
                 WHERE lower(symbol) = lower(?1) AND coalesce(exchange, '') = ?2 AND deleted_at IS NULL",
                [symbol.trim(), s.exchange.as_deref().unwrap_or("")],
            )?
            .iter()
            .map(|r| r.text(0))
            .collect::<Result<_>>()?;
            if taken.iter().any(|id| other(id)) {
                return Err(Error::invalid(
                    "symbol",
                    format!("\"{}\" is already a security", symbol.trim()),
                ));
            }
        }
        Ok(())
    }

    /// The live cash security for `currency`, made (named "CAD cash", in the
    /// live top-level class named Cash) when there isn't one.
    pub(crate) fn ensure_currency_security(&mut self, currency: Currency) -> Result<SecurityId> {
        if let Some(found) = self.currency_security(currency)? {
            return Ok(found.id);
        }
        let cash = self
            .asset_classes()?
            .into_iter()
            .find(|c| c.parent_id.is_none() && c.name.eq_ignore_ascii_case("cash"))
            .ok_or_else(|| {
                Error::invalid(
                    "asset_class_id",
                    format!(
                        "There is no Cash class for the new {currency} cash security; add one first."
                    ),
                )
            })?;
        let security = Security::new(
            SecurityKind::Currency,
            None,
            format!("{currency} cash"),
            currency,
            cash.id,
        );
        self.create_security(&security)
    }

    // --- target sets -------------------------------------------------------

    /// Saves a target set and returns the ID it was saved under. A live set
    /// with `t.id` is edited in place (lines matched by class); otherwise a
    /// new set is added. Rule 6 of spec 017.
    pub fn save_target_set(&mut self, t: &TargetSet) -> Result<TargetSetId> {
        self.check_target_lines(&t.lines)?;
        let sets = self.target_sets()?;
        if sets
            .iter()
            .any(|s| s.effective_on == t.effective_on && s.id != t.id)
        {
            return Err(Error::invalid(
                "effective_on",
                format!("there is already a set of targets from {}", t.effective_on),
            ));
        }
        match sets.into_iter().find(|s| s.id == t.id) {
            None => {
                self.insert_row(
                    "allocation_targets",
                    "id",
                    &t.id.to_string(),
                    target_columns(t),
                )?;
                for line in &t.lines {
                    self.insert_row(
                        "allocation_target_lines",
                        "id",
                        &line.id.to_string(),
                        target_line_columns(t.id, line),
                    )?;
                }
            }
            Some(old) => {
                self.update_row(
                    "allocation_targets",
                    "id",
                    &t.id.to_string(),
                    &target_columns(&old),
                    &target_columns(t),
                )?;
                let mut stored: HashMap<AssetClassId, TargetLine> = old
                    .lines
                    .into_iter()
                    .map(|l| (l.asset_class_id, l))
                    .collect();
                for line in &t.lines {
                    match stored.remove(&line.asset_class_id) {
                        Some(old_line) => {
                            self.update_row(
                                "allocation_target_lines",
                                "id",
                                &old_line.id.to_string(),
                                &target_line_columns(t.id, &old_line),
                                &target_line_columns(t.id, line),
                            )?;
                        }
                        None => self.insert_row(
                            "allocation_target_lines",
                            "id",
                            &line.id.to_string(),
                            target_line_columns(t.id, line),
                        )?,
                    }
                }
                let mut gone: Vec<TargetLine> = stored.into_values().collect();
                gone.sort_by_key(|l| l.id);
                for line in gone {
                    self.soft_delete_row("allocation_target_lines", &line.id.to_string())?;
                }
            }
        }
        Ok(t.id)
    }

    pub fn delete_target_set(&mut self, id: TargetSetId) -> Result<()> {
        let set = self
            .target_sets()?
            .into_iter()
            .find(|s| s.id == id)
            .ok_or_else(|| Error::not_found("allocation_targets", id))?;
        for line in &set.lines {
            self.soft_delete_row("allocation_target_lines", &line.id.to_string())?;
        }
        self.soft_delete_row("allocation_targets", &id.to_string())
    }

    fn check_target_lines(&self, lines: &[TargetLine]) -> Result<()> {
        let classes: HashMap<AssetClassId, AssetClass> = self
            .asset_classes()?
            .into_iter()
            .map(|c| (c.id, c))
            .collect();
        let mut seen = HashSet::new();
        let mut top = Decimal::ZERO;
        let mut children: BTreeMap<AssetClassId, Decimal> = BTreeMap::new();
        for line in lines {
            if !seen.insert(line.asset_class_id) {
                return Err(Error::invalid(
                    "lines",
                    "two lines are for the same asset class",
                ));
            }
            let class = classes
                .get(&line.asset_class_id)
                .ok_or_else(|| Error::invalid("lines", "an asset class doesn't exist"))?;
            match class.parent_id {
                None => top += line.share.value(),
                Some(parent) => *children.entry(parent).or_default() += line.share.value(),
            }
        }
        if top != Decimal::ONE {
            return Err(Error::invalid(
                "lines",
                format!("the targets of the top-level classes add up to {top}, not 1"),
            ));
        }
        for (parent, sum) in children {
            let name = &classes[&parent].name;
            if !seen.contains(&parent) {
                return Err(Error::invalid(
                    "lines",
                    format!("{name} needs a target of its own to have targets below it"),
                ));
            }
            if sum != Decimal::ONE {
                return Err(Error::invalid(
                    "lines",
                    format!("the targets below {name} add up to {sum}, not 1"),
                ));
            }
        }
        Ok(())
    }

    // --- holdings ----------------------------------------------------------

    /// Soft deletes one holding. When others remain on its entry, the
    /// entry's parts are written again from them; when it was the last, the
    /// parts stay as they were and the entry is a plain entry again.
    pub fn delete_holding(&mut self, id: HoldingId) -> Result<()> {
        let entry_id: Option<String> =
            rusqlite::OptionalExtension::optional(self.conn().query_row(
                "SELECT entry_id FROM entry_holdings WHERE id = ?1 AND deleted_at IS NULL",
                [id.to_string()],
                |row| row.get(0),
            ))?;
        let entry_id: EntryId = entry_id
            .ok_or_else(|| Error::not_found("entry_holdings", id))?
            .parse()?;
        let mut entry = self.entry(entry_id)?;
        entry.holdings.retain(|h| h.id != id);
        if entry.holdings.is_empty() {
            return self.soft_delete_row("entry_holdings", &id.to_string());
        }
        entry.parts.clear();
        self.save_entry(&entry)?;
        Ok(())
    }

    /// The parts that `holdings` add up to: one per part kind and currency,
    /// each the exact sum of its holdings' values.
    pub(crate) fn parts_from_holdings(&self, holdings: &[Holding]) -> Result<Vec<EntryPart>> {
        parts_from_holdings(self, holdings)
    }

    /// `e` with its parts worked out from its holdings, after checking rules
    /// 3, 4 and 5 of spec 017.
    pub(crate) fn entry_with_holding_parts(&self, e: &Entry) -> Result<Entry> {
        let account = self
            .account(e.account_id)
            .map_err(|_| Error::invalid("account_id", "the account doesn't exist"))?;
        if self.account_type(account.type_id)?.category != Category::Asset {
            return Err(Error::invalid(
                "holdings",
                "only asset accounts can have holdings",
            ));
        }
        let mut seen = HashSet::new();
        for h in &e.holdings {
            let security = self
                .security(h.security_id)
                .map_err(|_| Error::invalid("holdings", "a holding's security doesn't exist"))?;
            if !seen.insert(h.security_id) {
                return Err(Error::invalid(
                    "holdings",
                    format!("{} is listed twice: combine its holdings", security.name),
                ));
            }
            if let Some(q) = h.quantity {
                if q < Decimal::ZERO {
                    return Err(Error::invalid(
                        "holdings",
                        format!("{}: units can't be negative", security.name),
                    ));
                }
                if security.kind == SecurityKind::Currency {
                    return Err(Error::invalid(
                        "holdings",
                        format!("{}: cash has no units", security.name),
                    ));
                }
            }
        }
        let derived = self.parts_from_holdings(&e.holdings)?;
        if !e.parts.is_empty() {
            let key = |parts: &[EntryPart]| {
                let mut k: Vec<_> = parts
                    .iter()
                    .map(|p| (p.kind, p.value.currency, p.value.amount))
                    .collect();
                k.sort();
                k
            };
            if key(&e.parts) != key(&derived) {
                return Err(Error::invalid("parts", FROM_HOLDINGS));
            }
        }
        let mut out = e.clone();
        out.parts = derived;
        Ok(out)
    }

    /// Saves `new` holdings of an entry, matched to the `old` ones by
    /// security: a match keeps its ID, new ones are inserted, missing ones are
    /// soft deleted.
    pub(crate) fn save_holdings(
        &mut self,
        entry_id: EntryId,
        old: &[Holding],
        new: &[Holding],
    ) -> Result<()> {
        let mut stored: HashMap<SecurityId, &Holding> =
            old.iter().map(|h| (h.security_id, h)).collect();
        for h in new {
            match stored.remove(&h.security_id) {
                Some(old_h) => {
                    self.update_row(
                        "entry_holdings",
                        "id",
                        &old_h.id.to_string(),
                        &holding_columns(entry_id, old_h),
                        &holding_columns(entry_id, h),
                    )?;
                }
                None => self.insert_row(
                    "entry_holdings",
                    "id",
                    &h.id.to_string(),
                    holding_columns(entry_id, h),
                )?,
            }
        }
        let mut gone: Vec<&Holding> = stored.into_values().collect();
        gone.sort_by_key(|h| h.id);
        for h in gone {
            self.soft_delete_row("entry_holdings", &h.id.to_string())?;
        }
        Ok(())
    }
}

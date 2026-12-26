//! The past asset mix (spec 040): for a date range, the share of net worth in
//! each of some asset classes. Ranges don't overlap. [`crate::calc::Ledger`]
//! fills past Unclassified money from it, and the file it comes from is read in
//! [`crate::past_mix_import`].

use std::collections::{BTreeMap, HashMap, HashSet};

use chrono::NaiveDate;
use rust_decimal::Decimal;

use crate::db::{Columns, Db, Val, Writer};
use crate::error::{Error, Result};
use crate::holdings::asset_classes;
use crate::ids::{AssetClassId, PastMixId};
use crate::model::AssetClass;
use crate::store::rows;

/// The mix over one date range, both ends included.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PastMixPeriod {
    pub from: NaiveDate,
    pub to: NaiveDate,
    /// Each class's share of net worth, as a fraction (0.3 is 30%). Ordered by
    /// class ID as read.
    pub shares: Vec<(AssetClassId, Decimal)>,
}

/// Shares are rounded figures, so they need not add up to exactly 1.
const LEAST_TOTAL: Decimal = Decimal::from_parts(97, 0, 0, false, 2);
const MOST_TOTAL: Decimal = Decimal::from_parts(103, 0, 0, false, 2);

/// Every range, oldest first.
pub fn past_mix(db: &Db) -> Result<Vec<PastMixPeriod>> {
    periods(db.conn())
}

pub(crate) fn periods(conn: &rusqlite::Connection) -> Result<Vec<PastMixPeriod>> {
    Ok(periods_of(stored(conn)?))
}

/// One stored row.
struct Row {
    id: PastMixId,
    from: NaiveDate,
    to: NaiveDate,
    class: AssetClassId,
    share: Decimal,
}

fn stored(conn: &rusqlite::Connection) -> Result<Vec<Row>> {
    rows(
        conn,
        "SELECT id, from_date, to_date, asset_class_id, share FROM past_mix
         WHERE deleted_at IS NULL ORDER BY from_date, asset_class_id",
        [],
    )?
    .iter()
    .map(|r| {
        Ok(Row {
            id: r.parse(0)?,
            from: r.parse(1)?,
            to: r.parse(2)?,
            class: r.parse(3)?,
            share: r.parse(4)?,
        })
    })
    .collect()
}

fn periods_of(rows: Vec<Row>) -> Vec<PastMixPeriod> {
    let mut periods: Vec<PastMixPeriod> = Vec::new();
    for row in rows {
        match periods.last_mut() {
            Some(p) if p.from == row.from => p.shares.push((row.class, row.share)),
            _ => periods.push(PastMixPeriod {
                from: row.from,
                to: row.to,
                shares: vec![(row.class, row.share)],
            }),
        }
    }
    periods
}

/// Why `periods` can't be stored, if they can't.
pub(crate) fn check_periods(
    periods: &[PastMixPeriod],
    classes: &[AssetClass],
) -> std::result::Result<(), String> {
    let classes: HashMap<AssetClassId, &AssetClass> = classes.iter().map(|c| (c.id, c)).collect();
    let mut ranges: Vec<(NaiveDate, NaiveDate)> = Vec::new();
    for p in periods {
        let range = format!("{} to {}", p.from, p.to);
        if p.to < p.from {
            return Err(format!("{range}: the range ends before it starts"));
        }
        let mut named = HashSet::new();
        for (id, share) in &p.shares {
            let class = classes
                .get(id)
                .ok_or_else(|| format!("{range}: an asset class doesn't exist"))?;
            if !named.insert(*id) {
                return Err(format!("{range}: {} is named twice", class.name));
            }
            if share.is_sign_negative() && !share.is_zero() {
                return Err(format!("{range}: the share of {} is negative", class.name));
            }
        }
        for (id, _) in &p.shares {
            let class = classes[id];
            if let Some(parent) = class.parent_id.filter(|id| named.contains(id)) {
                return Err(format!(
                    "{range}: names both {} and {}, which is below it",
                    classes[&parent].name, class.name
                ));
            }
        }
        // Checked, so absurd shares are refused rather than overflowing.
        let total = p
            .shares
            .iter()
            .try_fold(Decimal::ZERO, |sum, (_, share)| sum.checked_add(*share));
        if !total.is_some_and(|t| (LEAST_TOTAL..=MOST_TOTAL).contains(&t)) {
            let percent = total.and_then(|t| t.checked_mul(Decimal::ONE_HUNDRED));
            return Err(format!(
                "{range}: the shares add up to {}, not 97 to 103 percent",
                percent.map_or("too much".to_string(), |p| p.normalize().to_string())
            ));
        }
        ranges.push((p.from, p.to));
    }
    ranges.sort();
    for pair in ranges.windows(2) {
        let ((from, to), (next, next_to)) = (pair[0], pair[1]);
        if next <= to {
            return Err(format!(
                "the ranges {from} to {to} and {next} to {next_to} overlap"
            ));
        }
    }
    Ok(())
}

fn row_columns(to: NaiveDate, share: Decimal) -> Columns {
    vec![("to_date", Val::text(to)), ("share", Val::text(share))]
}

impl Writer<'_> {
    /// Replaces every stored range with `periods`. A range and class that is
    /// stored already keeps its row, and nothing is written for one that
    /// doesn't change.
    pub fn replace_past_mix(&mut self, periods: &[PastMixPeriod]) -> Result<()> {
        check_periods(periods, &asset_classes(self.conn())?)
            .map_err(|message| Error::invalid("past_mix", message))?;
        let mut old: BTreeMap<(NaiveDate, AssetClassId), Row> = stored(self.conn())?
            .into_iter()
            .map(|r| ((r.from, r.class), r))
            .collect();
        let mut new: BTreeMap<(NaiveDate, AssetClassId), (NaiveDate, Decimal)> = BTreeMap::new();
        for p in periods {
            for &(class, share) in &p.shares {
                new.insert((p.from, class), (p.to, share));
            }
        }
        for ((from, class), (to, share)) in new {
            match old.remove(&(from, class)) {
                Some(row) => {
                    self.update_row(
                        "past_mix",
                        "id",
                        &row.id.to_string(),
                        &row_columns(row.to, row.share),
                        &row_columns(to, share),
                    )?;
                }
                None => {
                    let mut columns = vec![
                        ("from_date", Val::text(from)),
                        ("asset_class_id", Val::text(class)),
                    ];
                    columns.extend(row_columns(to, share));
                    let id = PastMixId::new().to_string();
                    self.insert_row("past_mix", "id", &id, columns)?;
                }
            }
        }
        for row in old.into_values() {
            self.soft_delete_row("past_mix", &row.id.to_string())?;
        }
        Ok(())
    }
}

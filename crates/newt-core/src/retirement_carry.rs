//! Carrying the placing of goal buckets in retirement sources over to asset
//! classes, once, after migration 0013 (spec 037).

use std::collections::{BTreeSet, HashMap, HashSet};

use rust_decimal::Decimal;

use crate::calc::Ledger;
use crate::db::Db;
use crate::error::Result;
use crate::goals::{Item, assignments};
use crate::ids::{AssetClassId, BucketId, RetirementSourceId};
use crate::model::SecurityKind;
use crate::money::Currency;
use crate::retirement::{MOVED_CLASSES, SourceKind, home_accounts, source_of, sources};
use crate::store::{Queries, rows};

/// Set by migration 0013, in `local_settings`.
const CARRY_FLAG: &str = "carry_bucket_sources";

/// Today's money piece by piece: its class (`None` is Unclassified) and what
/// its bucket said (see [`todays_moves`]).
type Moves = Vec<(
    Option<AssetClassId>,
    Option<Option<RetirementSourceId>>,
    Decimal,
)>;

/// At least 99% of `total`.
fn all_but_a_little(part: Decimal, total: Decimal) -> bool {
    part * Decimal::ONE_HUNDRED >= total * Decimal::from(99)
}

/// Carries the placing of buckets in sources over to asset classes, once,
/// after migration 0013 (spec 037). A class gets a source when at least 99% of
/// its money that was in a bucket was in that one source. Classes with more
/// than 1% counting differently afterwards are noted for the Retirement screen.
pub(crate) fn carry_bucket_sources(db: &mut Db) -> Result<()> {
    if db.local_setting(CARRY_FLAG)?.is_none() {
        return Ok(());
    }
    let classes = db.asset_classes()?;
    let buckets: HashMap<BucketId, Option<RetirementSourceId>> = rows(
        db.conn(),
        "SELECT b.id, s.id FROM goal_buckets b
         LEFT JOIN retirement_sources s
           ON s.id = b.source_id AND s.deleted_at IS NULL AND s.kind != 'residence'
         WHERE b.deleted_at IS NULL",
        [],
    )?
    .iter()
    .map(|r| Ok((r.parse(0)?, r.parse_opt(1)?)))
    .collect::<Result<_>>()?;
    let sorted = assignments(db)?;
    let moves = todays_moves(db, &sorted, &buckets)?;

    // What was in a bucket, by the class it is in now: today's money, else,
    // for a class with none, its securities.
    let mut found: HashMap<AssetClassId, HashMap<Option<RetirementSourceId>, Decimal>> =
        HashMap::new();
    let mut money: HashSet<AssetClassId> = HashSet::new();
    for (class, was, amount) in &moves {
        if let Some(class) = class {
            money.insert(*class);
            if let Some(was) = was {
                *found.entry(*class).or_default().entry(*was).or_default() += amount.abs();
            }
        }
    }
    for security in db.securities()? {
        let was = sorted
            .get(&Item::Security(security.id))
            .and_then(|b| buckets.get(b));
        let class = security.asset_class_id;
        if let (Some(was), false) = (was, money.contains(&class)) {
            found.entry(class).or_default().entry(*was).or_default();
        }
    }
    let only = |id: AssetClassId| -> Option<RetirementSourceId> {
        let held = found.get(&id)?;
        let total: Decimal = held.values().copied().sum();
        let (source, most) = held.iter().max_by_key(|(_, amount)| **amount)?;
        source.filter(|_| held.len() == 1 || all_but_a_little(*most, total))
    };
    let mut placed: HashMap<AssetClassId, RetirementSourceId> = HashMap::new();
    for class in &classes {
        // A second-level class left without a source follows its parent, so a
        // parent is filled only if that moves none of them.
        let follows = classes.iter().any(|child| {
            child.parent_id == Some(class.id)
                && only(child.id).is_none()
                && found.contains_key(&child.id)
        });
        if let Some(source) = only(class.id).filter(|_| !follows) {
            placed.insert(class.id, source);
        }
    }

    let name = |id: Option<AssetClassId>| {
        id.and_then(|id| classes.iter().find(|c| c.id == id))
            .map_or_else(|| "Unclassified".to_string(), |c| c.name.clone())
    };
    // Each class's money, and how much of it counts as it did before.
    let mut kept: HashMap<Option<AssetClassId>, (Decimal, Decimal)> = HashMap::new();
    for (class, was, amount) in &moves {
        let entry = kept.entry(*class).or_default();
        entry.1 += amount.abs();
        // Money in no bucket was in no source.
        if was.flatten() == class.and_then(|c| source_of(&classes, &placed, c)) {
            entry.0 += amount.abs();
        }
    }
    let moved: BTreeSet<String> = kept
        .iter()
        .filter(|(_, (same, total))| !all_but_a_little(*same, *total))
        .map(|(class, _)| name(*class))
        .collect();
    db.write(|w| {
        // In class order, so the change log is the same each time.
        for class in &classes {
            if let Some(source) = placed.get(&class.id) {
                w.set_class_source(class.id, Some(*source))?;
            }
        }
        if !moved.is_empty() {
            let names: Vec<&str> = moved.iter().map(String::as_str).collect();
            w.set_setting(MOVED_CLASSES, &names.join("\n"))?;
        }
        w.delete_local_setting(CARRY_FLAG)
    })
}

/// Each piece of today's money, the home aside: its class now, and the source
/// its bucket was in (`Some(None)` for a bucket in none, `None` for money in
/// no bucket). Nothing of zero is a piece.
fn todays_moves(
    db: &Db,
    sorted: &HashMap<Item, BucketId>,
    buckets: &HashMap<BucketId, Option<RetirementSourceId>>,
) -> Result<Moves> {
    let mut ledger = Ledger::load(db)?;
    // Which class and source money is in doesn't depend on exchange rates, so
    // a missing one mustn't stop the carry-over.
    ledger.at_par(Currency::CAD);
    let date = crate::screens::today();
    let valuation = ledger.net_worth(date, Currency::CAD)?;
    let has_home = sources(db)?.iter().any(|s| s.kind == SourceKind::Residence);
    let at_home = match has_home {
        true => home_accounts(db)?,
        false => Default::default(),
    };
    let was = |item: Item| sorted.get(&item).and_then(|b| buckets.get(b)).copied();
    let mut moves = Moves::new();
    for line in &valuation.lines {
        if at_home.contains(&line.account_id) {
            continue;
        }
        let account = Item::Account(line.account_id);
        let pieces = ledger.place_line(line, date)?;
        match pieces.as_slice() {
            // A balance counted in one class, whatever it holds.
            [(class, None, _)] => {
                for (item, amount) in ledger.split_line(line, date) {
                    if !amount.is_zero() {
                        moves.push((*class, was(item), amount));
                    }
                }
            }
            _ => {
                for (class, security, amount) in pieces {
                    if amount.is_zero() {
                        continue;
                    }
                    let item = security
                        .filter(|id| {
                            ledger
                                .security(*id)
                                .is_some_and(|s| s.kind != SecurityKind::Currency)
                        })
                        .map_or(account, Item::Security);
                    moves.push((class, was(item), amount));
                }
            }
        }
    }
    Ok(moves)
}

#[cfg(test)]
#[path = "retirement_carry_tests.rs"]
mod tests;

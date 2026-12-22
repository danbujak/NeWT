//! Moving the balances of an older database from parts into holdings (spec
//! 027). This is the only code that reads `entry_parts`.
//!
//! [`crate::Db::open`] runs it in one write, after a safety backup, when live
//! parts exist. Everything the calculations say is worked out before and after,
//! and any difference rolls the whole write back.

use std::collections::{BTreeSet, HashMap};

use chrono::NaiveDate;
use rusqlite::{Connection, OptionalExtension};
use rust_decimal::Decimal;

use crate::calc::{Allocation, Ledger, Valuation};
use crate::db::Writer;
use crate::error::{Error, Result};
use crate::ids::{EntryId, EntryPartId};
use crate::model::{Entry, EntryPart, PartKind};
use crate::money::{Currency, Money};
use crate::store::{Queries, load_entries};

/// True when the database has live parts, so it needs converting.
pub(crate) fn is_needed(conn: &Connection) -> Result<bool> {
    let table: Option<i64> = conn
        .query_row(
            "SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'entry_parts'",
            [],
            |row| row.get(0),
        )
        .optional()?;
    if table.is_none() {
        return Ok(false);
    }
    Ok(conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM entry_parts WHERE deleted_at IS NULL)",
        [],
        |row| row.get(0),
    )?)
}

/// The currencies of the live parts of live entries.
pub(crate) fn part_currencies(conn: &Connection) -> Result<Vec<Currency>> {
    let mut stmt = conn.prepare(
        "SELECT DISTINCT p.currency FROM entry_parts p
         JOIN entries e ON e.id = p.entry_id
         WHERE p.deleted_at IS NULL AND e.deleted_at IS NULL ORDER BY p.currency",
    )?;
    let codes = stmt
        .query_map([], |row| row.get::<_, String>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    codes.iter().map(|c| Currency::new(c)).collect()
}

/// A stored part, and the mark it was deleted with.
struct OldPart {
    entry_id: EntryId,
    part: EntryPart,
    deleted_at: Option<String>,
}

/// The parts matching `filter`, an `AND ...` clause on `p` and `e`.
fn old_parts(conn: &Connection, filter: &str) -> Result<Vec<OldPart>> {
    let mut stmt = conn.prepare(&format!(
        "SELECT p.entry_id, p.id, p.kind, p.currency, p.amount, p.deleted_at
         FROM entry_parts p JOIN entries e ON e.id = p.entry_id
         WHERE 1 {filter} ORDER BY e.date, p.entry_id, p.kind, p.currency, p.id"
    ))?;
    let raw = stmt
        .query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
                r.get::<_, Option<String>>(5)?,
            ))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    raw.into_iter()
        .map(|(entry_id, id, kind, currency, amount, deleted_at)| {
            let amount = amount
                .parse()
                .map_err(|_| Error::Corrupt(format!("part {id} has an unreadable amount")))?;
            Ok(OldPart {
                entry_id: entry_id.parse()?,
                part: EntryPart {
                    id: id.parse::<EntryPartId>()?,
                    kind: PartKind::parse(&kind).map_err(|e| Error::Corrupt(e.to_string()))?,
                    value: Money::new(amount, Currency::new(&currency)?),
                },
                deleted_at,
            })
        })
        .collect()
}

/// The live entries as they read before converting: with their stored parts.
/// An entry without any keeps what its holdings say, which matters when an
/// older NeWT, still running, has written parts into a converted file.
fn entries_with_old_parts(conn: &Connection) -> Result<Vec<Entry>> {
    let mut parts: HashMap<EntryId, Vec<EntryPart>> = HashMap::new();
    for old in old_parts(conn, "AND p.deleted_at IS NULL AND e.deleted_at IS NULL")? {
        parts.entry(old.entry_id).or_default().push(old.part);
    }
    let mut entries = load_entries(conn, "", [])?;
    for entry in &mut entries {
        if let Some(stored) = parts.remove(&entry.id) {
            entry.parts = stored;
            crate::holdings::sort_parts(&mut entry.parts);
        }
    }
    Ok(entries)
}

/// An amount by its value alone: "0.00" and "0" are the same figure.
fn plain(amount: Decimal) -> String {
    if amount.is_zero() {
        "0".to_string()
    } else {
        amount.normalize().to_string()
    }
}

fn valuation_text(v: &Valuation) -> String {
    let lines: Vec<String> = v
        .lines
        .iter()
        .map(|l| {
            format!(
                "{} {} {} {} {} {}",
                l.entry_id,
                l.kind,
                l.amount.currency,
                plain(l.amount.amount),
                plain(l.value.amount),
                plain(l.net.amount)
            )
        })
        .collect();
    let books: Vec<String> = v
        .book_lines
        .iter()
        .map(|b| {
            format!(
                "{} {} {}",
                b.entry_id,
                plain(b.book_value.amount),
                plain(b.value.amount)
            )
        })
        .collect();
    format!(
        "{} {} {lines:?} {books:?}",
        v.currency,
        plain(v.net_worth.amount)
    )
}

fn allocation_text(a: &Allocation) -> String {
    let rows: Vec<String> = a
        .rows
        .iter()
        .flat_map(|r| std::iter::once(&r.top).chain(&r.children))
        .map(|c| format!("{:?} {}", c.class, plain(c.amount.amount)))
        .collect();
    format!("{} {rows:?}", a.currency)
}

/// Everything that must not change, as text: every entry's balance by kind and
/// currency, and net worth (with its valuation lines) and allocation on every
/// entry and snapshot date in every currency in use, with the missing rates
/// where there are some.
fn figures(w: &Writer<'_>, entries: Vec<Entry>) -> Result<Vec<String>> {
    let mut out = Vec::new();
    let mut dates: BTreeSet<NaiveDate> = BTreeSet::new();
    let mut currencies: BTreeSet<Currency> = BTreeSet::from([Currency::CAD, Currency::USD]);
    for account in w.accounts()? {
        currencies.insert(account.currency);
    }
    for entry in &entries {
        dates.insert(entry.date);
        let lines: Vec<String> = entry
            .parts
            .iter()
            .map(|p| {
                currencies.insert(p.value.currency);
                format!(
                    "{} {} {}",
                    p.kind,
                    p.value.currency,
                    p.value.amount.normalize()
                )
            })
            .collect();
        out.push(format!("entry {} {} {lines:?}", entry.date, entry.id));
    }
    dates.extend(w.checkins()?.into_iter().map(|c| c.date));
    let ledger = Ledger::with_entries(w, entries)?;
    for &date in &dates {
        for &currency in &currencies {
            out.push(match ledger.net_worth(date, currency) {
                Ok(v) => format!("{date} {}", valuation_text(&v)),
                Err(e) => format!("{date} {currency} {e:?}"),
            });
            out.push(match ledger.allocation(date, currency) {
                Ok(a) => format!("{date} {}", allocation_text(&a)),
                Err(e) => format!("{date} {currency} {e:?}"),
            });
        }
    }
    Ok(out)
}

/// The first place the two sets of figures differ.
fn check(before: &[String], after: &[String]) -> Result<()> {
    if before == after {
        return Ok(());
    }
    let at = before
        .iter()
        .zip(after)
        .find(|(a, b)| a != b)
        .map(|(a, _)| a.chars().take(60).collect::<String>())
        .unwrap_or_else(|| "the number of entries".to_string());
    Err(Error::Conversion(format!(
        "the figures would have changed, first at: {at}"
    )))
}

/// Converts the database, inside the caller's write: brings the schema up to
/// date, turns every part into a general holding, and checks that no figure
/// moved.
pub(crate) fn run(w: &mut Writer<'_>) -> Result<()> {
    crate::db::migrate_within(w.conn())?;
    if !w.has_ever_had_asset_class()? {
        crate::seed::seed_holdings(w)?;
    }
    let before = figures(w, entries_with_old_parts(w.conn())?)?;
    convert_parts(w)?;
    #[cfg(test)]
    tests::kill_point();
    let after = figures(w, w.entries()?)?;
    check(&before, &after)
}

fn convert_parts(w: &mut Writer<'_>) -> Result<()> {
    let mut live: Vec<(EntryId, Vec<EntryPart>)> = Vec::new();
    for old in old_parts(
        w.conn(),
        "AND p.deleted_at IS NULL AND e.deleted_at IS NULL",
    )? {
        match live.last_mut() {
            Some((id, parts)) if *id == old.entry_id => parts.push(old.part),
            _ => live.push((old.entry_id, vec![old.part])),
        }
    }
    for (id, parts) in &live {
        // With real holdings the parts were only their totals.
        if w.entry(*id)?.holdings.is_empty() {
            w.save_balances(*id, parts)?;
        }
    }

    // Deleted entries keep a balance too, so that undoing the delete still
    // works: the parts deleted along with the entry become holdings deleted
    // with the same mark.
    let deleted = old_parts(
        w.conn(),
        "AND e.deleted_at IS NOT NULL AND p.deleted_at = e.deleted_at
         AND NOT EXISTS (SELECT 1 FROM entry_holdings h
                         WHERE h.entry_id = e.id AND h.deleted_at = e.deleted_at)",
    )?;
    for old in deleted {
        let Some(mark) = old.deleted_at else {
            continue;
        };
        let security = w.ensure_general(old.part.kind, old.part.value.currency)?;
        w.insert_deleted_holding(old.entry_id, security, old.part.value.amount, mark)?;
    }

    let remaining: Vec<String> = {
        let mut stmt = w
            .conn()
            .prepare("SELECT id FROM entry_parts WHERE deleted_at IS NULL ORDER BY id")?;
        stmt.query_map([], |row| row.get(0))?
            .collect::<rusqlite::Result<_>>()?
    };
    for id in remaining {
        w.soft_delete_row("entry_parts", &id)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::Db;
    use std::path::Path;

    /// Names the database whose conversion the child process is killed in.
    const KILL_IN: &str = "NEWT_TEST_KILL_CONVERSION";

    /// Stops the process, with the conversion written but not committed, when
    /// the test below asks for it. Like closing the app at that moment.
    pub(super) fn kill_point() {
        if std::env::var_os(KILL_IN).is_some() {
            std::process::abort();
        }
    }

    /// A database from before holdings, with one balance. Made up.
    fn old_database(path: &Path) {
        let conn = Connection::open(path).unwrap();
        // As NeWT leaves a database.
        conn.pragma_update(None, "journal_mode", "WAL").unwrap();
        for sql in [
            include_str!("../migrations/0001_initial.sql"),
            include_str!("../migrations/0002_drop_checkin_draft.sql"),
            include_str!("../migrations/0003_holdings.sql"),
            "CREATE TABLE schema_migrations (
                 version INTEGER PRIMARY KEY NOT NULL, applied_at TEXT NOT NULL
             ) STRICT;
             INSERT INTO schema_migrations VALUES (1, 'x'), (2, 'x'), (3, 'x');
             INSERT INTO account_types (id, name, category, default_part_kind, sort_order)
                 VALUES ('00000000-0000-7000-8000-000000000001', 'Cash', 'asset', 'cash', 1);
             INSERT INTO accounts (id, name, type_id, currency)
                 VALUES ('00000000-0000-7000-8000-000000000002', 'Example Chequing',
                         '00000000-0000-7000-8000-000000000001', 'CAD');
             INSERT INTO entries (id, account_id, date, ownership)
                 VALUES ('00000000-0000-7000-8000-000000000003',
                         '00000000-0000-7000-8000-000000000002', '2026-09-30', '1');
             INSERT INTO entry_parts (id, entry_id, kind, currency, amount)
                 VALUES ('00000000-0000-7000-8000-000000000004',
                         '00000000-0000-7000-8000-000000000003', 'cash', 'CAD', '1000');",
        ] {
            conn.execute_batch(sql).unwrap();
        }
    }

    /// Everything a conversion changes, counted.
    fn counts(path: &Path) -> [i64; 4] {
        let conn = Connection::open(path).unwrap();
        [
            "SELECT MAX(version) FROM schema_migrations",
            "SELECT COUNT(*) FROM entry_parts WHERE deleted_at IS NULL",
            "SELECT COUNT(*) FROM entry_holdings",
            "SELECT COUNT(*) FROM changes",
        ]
        .map(|sql| conn.query_row(sql, [], |row| row.get(0)).unwrap())
    }

    #[test]
    fn a_conversion_killed_part_way_leaves_the_data_unchanged() {
        if let Some(path) = std::env::var_os(KILL_IN) {
            let _ = Db::open(Path::new(&path));
            unreachable!("the conversion should have been killed");
        }
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("newt.db");
        old_database(&path);
        let before = counts(&path);
        assert!(crate::files::needs_update(&path));

        let child = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "convert::tests::a_conversion_killed_part_way_leaves_the_data_unchanged",
            ])
            .env(KILL_IN, &path)
            .output()
            .unwrap();
        assert!(!child.status.success());

        assert_eq!(counts(&path), before);
        // The next start converts it as if nothing had happened.
        drop(Db::open(&path).unwrap());
        assert!(!crate::files::needs_update(&path));
        let after = counts(&path);
        assert_eq!(after[0], crate::db::SCHEMA_VERSION);
        assert_eq!((after[1], after[2]), (0, 1));
    }

    #[test]
    fn a_difference_is_an_error() {
        let same = vec!["a".to_string()];
        assert!(check(&same, &same.clone()).is_ok());
        assert!(matches!(
            check(&same, &["b".to_string()]),
            Err(Error::Conversion(_))
        ));
        assert!(check(&same, &[]).is_err());
    }
}

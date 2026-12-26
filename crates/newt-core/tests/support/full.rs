//! A made-up database with every table filled, for the backup and export
//! tests, and a helper that dumps tables row by row.
#![allow(dead_code)]

use std::path::Path;

use newt_core::Queries;
use newt_core::model::*;
use rusqlite::Connection;
use rusqlite::types::Value;
use rust_decimal::dec;

use super::fixture::{cad, d, fixture_in, type_id};

/// The fixture's accounts and entries, plus a group, a tax treatment, FX rates
/// of each source, a 0.10 balance, a soft deleted entry, an annotation and a
/// synced setting.
pub fn full_db(path: &Path) -> newt_core::Db {
    let fixture = fixture_in(newt_core::Db::open(path).unwrap());
    let mut db = fixture.db;
    let tfsa = db
        .tax_treatments()
        .unwrap()
        .into_iter()
        .find(|t| t.name == "TFSA")
        .unwrap();
    let mut broker = fixture.broker.clone();
    broker.tax_treatment_id = Some(tfsa.id);
    let mut house = fixture.house.clone();
    let group = AccountGroup {
        id: Default::default(),
        name: "12 Main St. and mortgage".into(),
        notes: Some("Property and the loan against it".into()),
    };
    house.group_id = Some(group.id);
    let mortgage = Account::new(
        "Mortgage",
        type_id(&db, "Mortgage"),
        newt_core::Currency::CAD,
    );
    db.write(|w| {
        w.create_group(&group)?;
        w.update_account(&broker)?;
        w.update_account(&house)?;
        w.create_account(&mortgage)?;
        for (date, rate, source) in [
            ("2026-10-31", dec!(1.35), FxSource::Manual),
            ("2026-11-30", dec!(1.4), FxSource::BankOfCanada),
        ] {
            w.save_fx_rate(&FxRate::new(
                d(date),
                newt_core::Currency::USD,
                newt_core::Currency::CAD,
                rate,
                source,
            ))?;
        }
        w.save_entry(&Entry::new(
            &fixture.chequing,
            d("2026-10-31"),
            vec![EntryPart::new(PartKind::Cash, cad(dec!(0.10)))],
        ))?;
        let gone = w.save_entry(&Entry::new(
            &fixture.chequing,
            d("2026-11-30"),
            vec![EntryPart::new(PartKind::Cash, cad(dec!(5)))],
        ))?;
        w.delete_entry(gone)?;
        w.create_annotation(&Annotation::new(
            d("2026-10-01"),
            Some(fixture.chequing.id),
            "Changed banks",
        ))?;
        w.set_setting("base_currency", "CAD")?;
        let cash = w
            .asset_classes()?
            .into_iter()
            .find(|c| c.name == "Cash")
            .unwrap();
        w.set_beneficiaries(
            fixture.chequing.id,
            &[newt_core::beneficiaries::Beneficiary {
                name: "Alex Example".into(),
                relationship: "Spouse".into(),
                percent: rust_decimal::Decimal::ONE_HUNDRED,
            }],
        )?;
        w.replace_past_mix(&[newt_core::past_mix::PastMixPeriod {
            from: d("2020-01-01"),
            to: d("2020-06-30"),
            shares: vec![(cash.id, dec!(1))],
        }])?;
        Ok(())
    })
    .unwrap();
    db
}

/// Every table that is restored (all but `local_settings`), as rows of raw
/// values in primary key order.
pub fn dump(path: &Path) -> Vec<(String, Vec<Vec<Value>>)> {
    dump_tables(path, false)
}

/// Like [`dump`], including `local_settings`.
pub fn dump_with_local(path: &Path) -> Vec<(String, Vec<Vec<Value>>)> {
    dump_tables(path, true)
}

fn dump_tables(path: &Path, with_local: bool) -> Vec<(String, Vec<Vec<Value>>)> {
    let conn = Connection::open(path).unwrap();
    let names: Vec<String> = conn
        .prepare(
            "SELECT name FROM sqlite_master WHERE type = 'table' AND name NOT LIKE 'sqlite_%'
             ORDER BY name",
        )
        .unwrap()
        .query_map([], |row| row.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    names
        .into_iter()
        .filter(|name| with_local || name != "local_settings")
        .map(|name| {
            let mut stmt = conn
                .prepare(&format!("SELECT * FROM {name} ORDER BY 1"))
                .unwrap();
            let width = stmt.column_count();
            let rows = stmt
                .query_map([], |row| {
                    (0..width).map(|i| row.get::<_, Value>(i)).collect()
                })
                .unwrap()
                .collect::<Result<Vec<Vec<Value>>, _>>()
                .unwrap();
            (name, rows)
        })
        .collect()
}

fn is_uuid_at(bytes: &[u8], at: usize) -> bool {
    let Some(candidate) = bytes.get(at..at + 36) else {
        return false;
    };
    candidate.iter().enumerate().all(|(i, b)| match i {
        8 | 13 | 18 | 23 => *b == b'-',
        _ => b.is_ascii_hexdigit(),
    })
}

/// Replaces each ID in `text` with a stable label: the first one seen becomes
/// `id1`, the next `id2`, and so on.
pub fn label_ids(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut seen: Vec<&str> = Vec::new();
    let mut out = String::new();
    let mut i = 0;
    while i < bytes.len() {
        if is_uuid_at(bytes, i) {
            let id = &text[i..i + 36];
            let n = match seen.iter().position(|s| *s == id) {
                Some(n) => n + 1,
                None => {
                    seen.push(id);
                    seen.len()
                }
            };
            out.push_str(&format!("id{n}"));
            i += 36;
        } else {
            let ch = text[i..].chars().next().unwrap();
            out.push(ch);
            i += ch.len_utf8();
        }
    }
    out
}

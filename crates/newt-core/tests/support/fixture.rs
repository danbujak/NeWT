//! The made-up accounts the Update all and Record snapshot tests share.
#![allow(dead_code)]

use chrono::NaiveDate;
use newt_core::model::*;
use newt_core::{Currency, Db, Money, Ownership, Queries};
use rust_decimal::dec;

pub fn d(text: &str) -> NaiveDate {
    text.parse().unwrap()
}

pub const TODAY: &str = "2026-12-20";
pub const CAD: &str = "CAD";

pub fn today_date() -> NaiveDate {
    d(TODAY)
}

/// Made-up accounts, with one check-in on 2026-09-30 at 1 USD = 1.30 CAD:
///
/// | Row | Account | Type | Entry on 2026-09-30 |
/// | 0 | Chequing (Example Bank) | Cash | 1,000 CAD |
/// | 1 | Brokerage (Example Broker) | Investment | cash 100 USD + invested 900 USD |
/// | 2 | 12 Main St. | Property | 600,000 CAD, 50% yours, book value 400,000 |
/// | 3 | Visa | Credit card | none |
///
/// Plus an account closed on 2026-01-01, which Update all leaves out.
/// Net worth on 2026-09-30: 1,000 + 1,000 × 1.30 + 300,000 = 302,300 CAD.
pub struct Fixture {
    pub db: Db,
    pub chequing: Account,
    pub broker: Account,
    pub house: Account,
    pub old: Account,
}

pub fn type_id(db: &Db, name: &str) -> newt_core::ids::AccountTypeId {
    db.account_types()
        .unwrap()
        .into_iter()
        .find(|t| t.name == name)
        .unwrap()
        .id
}

pub fn cad(amount: rust_decimal::Decimal) -> Money {
    Money::new(amount, Currency::CAD)
}

pub fn usd(amount: rust_decimal::Decimal) -> Money {
    Money::new(amount, Currency::USD)
}

pub fn fixture_in(mut db: Db) -> Fixture {
    let mut chequing = Account::new("Chequing", type_id(&db, "Cash"), Currency::CAD);
    chequing.institution = Some("Example Bank".into());
    let mut broker = Account::new("Brokerage", type_id(&db, "Investment"), Currency::USD);
    broker.institution = Some("Example Broker".into());
    let house = Account::new("12 Main St.", type_id(&db, "Property"), Currency::CAD);
    let visa = Account::new("Visa", type_id(&db, "Credit card"), Currency::CAD);
    let mut old = Account::new("Old savings", type_id(&db, "Cash"), Currency::CAD);
    old.closed_on = Some(d("2026-01-01"));
    db.write(|w| {
        for a in [&chequing, &broker, &house, &visa, &old] {
            w.create_account(a)?;
        }
        let checkin = w.create_checkin(&Checkin::new(d("2026-09-30")))?;
        w.save_fx_rate(&FxRate::new(
            d("2026-09-30"),
            Currency::USD,
            Currency::CAD,
            dec!(1.30),
            FxSource::Import,
        ))?;
        let mut e = Entry::new(
            &chequing,
            d("2026-09-30"),
            vec![EntryPart::new(PartKind::Cash, cad(dec!(1000)))],
        );
        e.checkin_id = Some(checkin);
        w.save_entry(&e)?;
        let mut e = Entry::new(
            &broker,
            d("2026-09-30"),
            vec![
                EntryPart::new(PartKind::Cash, usd(dec!(100))),
                EntryPart::new(PartKind::Invested, usd(dec!(900))),
            ],
        );
        e.checkin_id = Some(checkin);
        w.save_entry(&e)?;
        let mut e = Entry::new(
            &house,
            d("2026-09-30"),
            vec![EntryPart::new(PartKind::Other, cad(dec!(600000)))],
        );
        e.checkin_id = Some(checkin);
        e.ownership = Ownership::new(dec!(0.5)).unwrap();
        e.book_value = Some(dec!(400000));
        w.save_entry(&e)?;
        Ok(())
    })
    .unwrap();
    Fixture {
        db,
        chequing,
        broker,
        house,
        old,
    }
}

pub fn fixture() -> Fixture {
    fixture_in(Db::open_in_memory().unwrap())
}

//! Retirement results before and after buckets become asset classes, with
//! made-up round numbers. "Before" is worked out the old way: each piece of
//! money to its bucket, each bucket to its source.

use std::collections::{BTreeMap, HashMap};

use rust_decimal::Decimal;

use super::*;
use crate::goals::{Bucket, Item, buckets};
use crate::ids::{AccountId, AssetClassId, RetirementSourceId};
use crate::model::{
    Account, AssetClass, Entry, EntryPart, Holding, PartKind, Security, SecurityKind,
};
use crate::money::Money;
use crate::retirement::{Level, Source, SourceKind, Way, moved_classes, standing};
use crate::screens;

struct Setup {
    db: Db,
    sources: Vec<Source>,
    /// Which source each bucket was in.
    placed: HashMap<BucketId, RetirementSourceId>,
}

fn source(name: &str, kind: SourceKind, total: i64, sort_order: i64) -> Source {
    Source {
        id: RetirementSourceId::new(),
        name: name.to_string(),
        note: None,
        kind,
        total_rate: Decimal::new(total, 2),
        cash_rate: Decimal::new(total - 1, 2),
        sort_order,
    }
}

/// Stocks, Savings, Property and the home, with no buckets yet.
fn set_up() -> Setup {
    let mut db = Db::open_in_memory().unwrap();
    let sources = vec![
        source("Stocks", SourceKind::Investment, 4, 1),
        source("Savings", SourceKind::Investment, 3, 2),
        source("Property", SourceKind::RealEstate, 5, 3),
        source("Home", SourceKind::Residence, 4, 4),
    ];
    db.write(|w| sources.iter().try_for_each(|s| w.save_source(s)))
        .unwrap();
    Setup {
        db,
        sources,
        placed: HashMap::new(),
    }
}

impl Setup {
    fn class(&self, name: &str) -> AssetClassId {
        let all = self.db.asset_classes().unwrap();
        all.iter().find(|c| c.name == name).unwrap().id
    }

    fn source(&self, name: &str) -> RetirementSourceId {
        self.sources.iter().find(|s| s.name == name).unwrap().id
    }

    /// A bucket in `source` (empty for none) holding `items`.
    fn bucket(&mut self, name: &str, source: &str, items: &[Item]) {
        let bucket = Bucket::new(name, "");
        let id = bucket.id;
        let source = (!source.is_empty()).then(|| self.source(source));
        self.db
            .write(|w| {
                w.create_bucket(&bucket)?;
                items.iter().try_for_each(|i| w.set_bucket(*i, Some(id)))?;
                w.conn().execute(
                    "UPDATE goal_buckets SET source_id = ?1 WHERE id = ?2",
                    rusqlite::params![source.map(|s| s.to_string()), id.to_string()],
                )?;
                Ok(())
            })
            .unwrap();
        if let Some(source) = source {
            self.placed.insert(id, source);
        }
    }

    fn account(&mut self, name: &str, type_name: &str, kind: PartKind, balance: i64) -> AccountId {
        let types = self.db.account_types().unwrap();
        let type_id = types.iter().find(|t| t.name == type_name).unwrap().id;
        let account = Account::new(name, type_id, Currency::CAD);
        let money = Money::new(Decimal::from(balance), Currency::CAD);
        let entry = Entry::new(&account, date(), vec![EntryPart::new(kind, money)]);
        self.db
            .write(|w| {
                w.create_account(&account)?;
                w.save_entry(&entry)
            })
            .unwrap();
        account.id
    }

    fn security(&mut self, symbol: &str, class: &str) -> Security {
        let security = Security::new(
            SecurityKind::Invested,
            Some(symbol),
            symbol,
            Currency::CAD,
            self.class(class),
        );
        self.db.write(|w| w.create_security(&security)).unwrap();
        security
    }

    /// An investment account with these securities and some uninvested cash.
    fn brokerage(&mut self, name: &str, held: &[(&Security, i64)], cash: i64) -> AccountId {
        let types = self.db.account_types().unwrap();
        let type_id = types.iter().find(|t| t.name == "Investment").unwrap().id;
        let account = Account::new(name, type_id, Currency::CAD);
        self.db
            .write(|w| {
                w.create_account(&account)?;
                let mut entry = Entry::new(&account, date(), vec![]);
                entry.holdings = held
                    .iter()
                    .map(|(s, value)| Holding::new(s.id, Decimal::from(*value)))
                    .collect();
                let cash_security = w.ensure_currency_security(Currency::CAD)?;
                entry
                    .holdings
                    .push(Holding::new(cash_security, Decimal::from(cash)));
                w.save_entry(&entry)
            })
            .unwrap();
        account.id
    }

    fn home(&mut self, accounts: &[AccountId]) {
        let home = accounts.iter().copied().collect();
        self.db.write(|w| w.set_home(&home)).unwrap();
    }

    /// Each source's value the old way, by name.
    fn before(&self) -> BTreeMap<String, Decimal> {
        let ledger = Ledger::load(&self.db).unwrap();
        let valuation = ledger.net_worth(screens::today(), Currency::CAD).unwrap();
        let sorted = assignments(&self.db).unwrap();
        let home = home_accounts(&self.db).unwrap();
        let mut values: BTreeMap<String, Decimal> = self
            .sources
            .iter()
            .map(|s| (s.name.clone(), Decimal::ZERO))
            .collect();
        for line in &valuation.lines {
            if home.contains(&line.account_id) {
                *values.get_mut("Home").unwrap() += line.net.amount;
                continue;
            }
            for (item, amount) in ledger.split_line(line, screens::today()) {
                if let Some(id) = sorted.get(&item).and_then(|b| self.placed.get(b)) {
                    let source = self.sources.iter().find(|s| s.id == *id).unwrap();
                    *values.get_mut(&source.name).unwrap() += amount;
                }
            }
        }
        values
    }

    /// Each source's value now, by name.
    fn after(&self) -> BTreeMap<String, Decimal> {
        let ledger = Ledger::load(&self.db).unwrap();
        let now = standing(
            &self.db,
            &ledger,
            &self.sources,
            screens::today(),
            Currency::CAD,
        )
        .unwrap();
        self.sources
            .iter()
            .map(|s| (s.name.clone(), now.value(s.id)))
            .collect()
    }

    /// Runs the carry-over as opening the database after migration 0013 does.
    fn carry(&mut self) {
        self.db
            .write(|w| w.set_local_setting(CARRY_FLAG, "1"))
            .unwrap();
        carry_bucket_sources(&mut self.db).unwrap();
        assert!(self.db.local_setting(CARRY_FLAG).unwrap().is_none());
    }

    fn in_source(&self, class: &str) -> Option<String> {
        let placed = crate::retirement::class_sources(&self.db).unwrap();
        let id = placed.get(&self.class(class))?;
        Some(
            self.sources
                .iter()
                .find(|s| s.id == *id)
                .unwrap()
                .name
                .clone(),
        )
    }

    fn moved(&self) -> Vec<String> {
        moved_classes(&self.db).unwrap()
    }
}

fn date() -> chrono::NaiveDate {
    chrono::NaiveDate::from_ymd_opt(2026, 1, 31).unwrap()
}

fn values(list: &[(&str, i64)]) -> BTreeMap<String, Decimal> {
    list.iter()
        .map(|(n, v)| ((*n).to_string(), Decimal::from(*v)))
        .collect()
}

#[test]
fn matching_classes_give_the_same_values_pay_and_statuses() {
    let mut s = set_up();
    let fund = s.security("EXF", "US equity");
    let bond = s.security("EXB", "Fixed income");
    let broker = s.brokerage("Broker", &[(&fund, 300_000), (&bond, 100_000)], 20_000);
    let bank = s.account("Bank", "Cash", PartKind::Cash, 50_000);
    let card = s.account("Card", "Credit card", PartKind::Other, 5_000);
    let rental = s.account("Rental", "Property", PartKind::Other, 400_000);
    let loan = s.account("Rental loan", "Mortgage", PartKind::Other, 150_000);
    let house = s.account("House", "Property", PartKind::Other, 500_000);
    let car = s.account("Car", "Vehicle", PartKind::Other, 30_000);
    s.home(&[house]);
    s.bucket("Growth", "Stocks", &[Item::Security(fund.id)]);
    s.bucket("Bonds", "Savings", &[Item::Security(bond.id)]);
    let cash = [bank, card, broker].map(Item::Account);
    s.bucket("Cash", "Savings", &cash);
    s.bucket("Rentals", "Property", &[rental, loan].map(Item::Account));
    s.bucket("Car", "", &[Item::Account(car)]);
    let before = s.before();
    assert_eq!(
        before,
        values(&[
            ("Stocks", 300_000),
            ("Savings", 165_000),
            ("Property", 250_000),
            ("Home", 500_000),
        ])
    );

    s.carry();

    assert_eq!(s.after(), before);
    assert!(s.moved().is_empty(), "{:?}", s.moved());
    assert_eq!(s.in_source("US equity").as_deref(), Some("Stocks"));
    assert_eq!(s.in_source("Cash").as_deref(), Some("Savings"));
    assert_eq!(s.in_source("Real estate").as_deref(), Some("Property"));
    assert_eq!(s.in_source("Other"), None);
    // The pay, and so each level's status, follows from the values.
    let level = Level {
        id: Default::default(),
        name: "A".to_string(),
        income: Money::new(Decimal::from(25_000), Currency::CAD),
        monthly: None,
    };
    s.db.write(|w| w.save_level(&level)).unwrap();
    let screen = screens::retirement_screen(&s.db, screens::today()).unwrap();
    let totals: Vec<&str> = screen.steps.iter().map(|w| w.total.as_str()).collect();
    // Cash rates 3%, 2%, 4%; total rates 4%, 3%, 5% and the home at 4%.
    assert_eq!(totals, ["$22,300", "$16,950", "$29,450", "$49,450"]);
    assert_eq!(screen.levels[0].status.as_deref(), Some("With Real Estate"));
    assert_eq!(Way::ALL.len(), screen.steps.len());
}

#[test]
fn a_class_with_money_from_two_sources_is_left_for_the_owner() {
    let mut s = set_up();
    let growth = s.security("EXG", "US equity");
    let dividend = s.security("EXD", "US equity");
    s.brokerage("Broker", &[(&growth, 300_000), (&dividend, 100_000)], 0);
    s.bucket("Growth", "Stocks", &[Item::Security(growth.id)]);
    s.bucket("Dividend", "Savings", &[Item::Security(dividend.id)]);
    let before = s.before();

    s.carry();

    assert_eq!(s.in_source("US equity"), None);
    assert_eq!(s.after()["Stocks"], Decimal::ZERO);
    assert_eq!(s.after()["Savings"], Decimal::ZERO);
    assert_eq!(s.moved(), ["US equity"]);

    // Two classes below Equities, one for each, give the old result back.
    let top = Some(s.class("Equities"));
    for (name, security, source) in [
        ("US growth", &growth, "Stocks"),
        ("US dividend", &dividend, "Savings"),
    ] {
        let class = AssetClass::new(name, top, 9);
        let moved = Security {
            asset_class_id: class.id,
            ..security.clone()
        };
        let source = s.source(source);
        s.db.write(|w| {
            w.create_asset_class(&class)?;
            w.update_security(&moved)?;
            w.set_class_source(class.id, Some(source))
        })
        .unwrap();
    }
    assert_eq!(s.after(), before);
}

#[test]
fn money_in_no_bucket_or_newly_counted_as_cash_is_named() {
    let mut s = set_up();
    let fund = s.security("EXF", "US equity");
    let loose = s.security("EXL", "US equity");
    // The account's cash is in the same bucket as its fund.
    let broker = s.brokerage("Broker", &[(&fund, 300_000), (&loose, 10_000)], 20_000);
    s.bucket(
        "Growth",
        "Stocks",
        &[Item::Security(fund.id), Item::Account(broker)],
    );
    let bank = s.account("Bank", "Cash", PartKind::Cash, 50_000);
    s.bucket("Cash", "Savings", &[Item::Account(bank)]);
    assert_eq!(s.before()["Stocks"], Decimal::from(320_000));

    s.carry();

    // The loose fund now counts with its class. The brokerage cash is in Cash,
    // as on Allocation, whose money was in two sources.
    assert_eq!(s.after()["Stocks"], Decimal::from(310_000));
    assert_eq!(s.after()["Savings"], Decimal::ZERO);
    assert_eq!(s.moved(), ["Cash", "US equity"]);
}

#[test]
fn a_parent_is_not_filled_when_a_class_below_it_would_move() {
    let mut s = set_up();
    let whole = s.security("EXE", "Equities");
    let one = s.security("EX1", "US equity");
    let two = s.security("EX2", "US equity");
    s.brokerage("Broker", &[(&whole, 100), (&one, 200), (&two, 300)], 0);
    s.bucket(
        "A",
        "Stocks",
        &[Item::Security(whole.id), Item::Security(one.id)],
    );
    s.bucket("B", "", &[Item::Security(two.id)]);

    s.carry();

    assert_eq!(s.in_source("Equities"), None);
    assert_eq!(s.in_source("US equity"), None);
    assert_eq!(s.moved(), ["Equities", "US equity"]);
    assert_eq!(buckets(&s.db).unwrap().len(), 2, "buckets are kept");
}

#[test]
fn it_runs_once_and_saving_the_sources_clears_the_note() {
    let mut s = set_up();
    let one = s.security("EX1", "US equity");
    let two = s.security("EX2", "US equity");
    s.brokerage("Broker", &[(&one, 200), (&two, 300)], 0);
    s.bucket("A", "Stocks", &[Item::Security(one.id)]);
    s.bucket("B", "Savings", &[Item::Security(two.id)]);
    s.carry();
    let stocks = s.source("Stocks");
    let class = s.class("US equity");
    s.db.write(|w| w.set_class_source(class, Some(stocks)))
        .unwrap();
    // Without the flag nothing is redone.
    carry_bucket_sources(&mut s.db).unwrap();
    assert_eq!(s.in_source("US equity").as_deref(), Some("Stocks"));

    let edit = screens::SourcesEdit::default();
    screens::save_retirement_sources(&mut s.db, &edit).unwrap();
    assert!(s.moved().is_empty());
}

#[test]
fn empty_balances_and_holdings_have_no_say() {
    let mut s = set_up();
    let fund = s.security("EXF", "US equity");
    let sold = s.security("EXS", "US equity");
    // The brokerage itself is in a bucket, with no cash left in it.
    let broker = s.brokerage("Broker", &[(&fund, 300_000), (&sold, 0)], 0);
    let bank = s.account("Bank", "Cash", PartKind::Cash, 50_000);
    let old = s.account("Old", "Cash", PartKind::Cash, 0);
    s.bucket(
        "Growth",
        "Stocks",
        &[
            Item::Security(fund.id),
            Item::Account(broker),
            Item::Account(old),
        ],
    );
    s.bucket(
        "Cash",
        "Savings",
        &[Item::Account(bank), Item::Security(sold.id)],
    );
    let before = s.before();

    s.carry();

    assert_eq!(s.after(), before);
    assert!(s.moved().is_empty(), "{:?}", s.moved());
}

#[test]
fn a_missing_exchange_rate_does_not_stop_it() {
    let mut s = set_up();
    let types = s.db.account_types().unwrap();
    let type_id = types.iter().find(|t| t.name == "Cash").unwrap().id;
    let account = Account::new("US bank", type_id, Currency::USD);
    let money = Money::new(Decimal::from(100), Currency::USD);
    let entry = Entry::new(
        &account,
        date(),
        vec![EntryPart::new(PartKind::Cash, money)],
    );
    s.db.write(|w| {
        w.create_account(&account)?;
        w.save_entry(&entry)
    })
    .unwrap();
    s.bucket("Cash", "Savings", &[Item::Account(account.id)]);

    s.carry();

    assert_eq!(s.in_source("Cash").as_deref(), Some("Savings"));
    assert!(s.moved().is_empty(), "{:?}", s.moved());
}

#[test]
fn a_few_dollars_do_not_leave_a_class_without_a_source() {
    let mut s = set_up();
    let fund = s.security("EXF", "US equity");
    let broker = s.brokerage("Broker", &[(&fund, 300_000)], 5);
    let bank = s.account("Bank", "Cash", PartKind::Cash, 100_000);
    s.bucket(
        "Growth",
        "Stocks",
        &[Item::Security(fund.id), Item::Account(broker)],
    );
    s.bucket("Cash", "Savings", &[Item::Account(bank)]);

    s.carry();

    assert_eq!(s.in_source("Cash").as_deref(), Some("Savings"));
    assert_eq!(s.after()["Savings"], Decimal::from(100_005));
    assert!(s.moved().is_empty(), "{:?}", s.moved());
}

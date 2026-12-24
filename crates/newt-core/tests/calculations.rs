//! Spec 005: net worth, rollups, appreciation and growth metrics, checked
//! against spec 001's worked examples and spec 005's hand-worked tables.

use chrono::NaiveDate;
use newt_core::calc::{RollupBy, RollupKey};
use newt_core::ids::*;
use newt_core::model::*;
use newt_core::{Currency, Db, Error, Ledger, Money, Ownership, Queries};
use rust_decimal::{Decimal, dec};

const CAD: Currency = Currency::CAD;
const USD: Currency = Currency::USD;

fn d(text: &str) -> NaiveDate {
    text.parse().unwrap()
}

fn money(amount: Decimal, currency: Currency) -> Money {
    Money::new(amount, currency)
}

struct Book {
    db: Db,
}

impl Book {
    fn new() -> Book {
        Book {
            db: Db::open_in_memory().unwrap(),
        }
    }

    fn type_id(&self, name: &str) -> AccountTypeId {
        self.db
            .account_types()
            .unwrap()
            .into_iter()
            .find(|t| t.name == name)
            .unwrap()
            .id
    }

    fn treatment(&self, name: &str) -> TaxTreatmentId {
        self.db
            .tax_treatments()
            .unwrap()
            .into_iter()
            .find(|t| t.name == name)
            .unwrap()
            .id
    }

    fn account(&mut self, name: &str, type_name: &str, currency: Currency) -> Account {
        let account = Account::new(name, self.type_id(type_name), currency);
        self.db.write(|w| w.create_account(&account)).unwrap();
        account
    }

    fn save(&mut self, account: &mut Account) {
        let a = account.clone();
        self.db.write(|w| w.update_account(&a)).unwrap();
    }

    fn entry(&mut self, account: &Account, date: &str, parts: &[(PartKind, Decimal, Currency)]) {
        self.entry_with(account, date, parts, None);
    }

    fn entry_with(
        &mut self,
        account: &Account,
        date: &str,
        parts: &[(PartKind, Decimal, Currency)],
        book_value: Option<Decimal>,
    ) {
        let mut entry = Entry::new(
            account,
            d(date),
            parts
                .iter()
                .map(|(k, a, c)| EntryPart::new(*k, money(*a, *c)))
                .collect(),
        );
        entry.book_value = book_value;
        self.db.write(|w| w.save_entry(&entry)).unwrap();
    }

    fn rate(&mut self, date: &str, usd_to_cad: Decimal) {
        let r = FxRate::new(d(date), USD, CAD, usd_to_cad, FxSource::Manual);
        self.db.write(|w| w.save_fx_rate(&r)).unwrap();
    }

    fn checkin(&mut self, date: &str) {
        let c = Checkin::new(d(date));
        self.db.write(|w| w.create_checkin(&c)).unwrap();
    }

    fn ledger(&self) -> Ledger {
        Ledger::load(&self.db).unwrap()
    }

    fn worth(&self, date: &str, currency: Currency) -> Decimal {
        self.ledger()
            .net_worth(d(date), currency)
            .unwrap()
            .net_worth
            .amount
    }
}

use PartKind::{Cash, Invested, Other};

// ---------------------------------------------------------------------------
// Spec 001's worked examples.

#[test]
fn brokerage_account_with_cash_and_invested_money() {
    let mut b = Book::new();
    let mut tfsa = b.account("Example Broker TFSA", "Investment", CAD);
    tfsa.tax_treatment_id = Some(b.treatment("TFSA"));
    b.save(&mut tfsa);
    b.entry(
        &tfsa,
        "2026-10-01",
        &[(Cash, dec!(2000.00), CAD), (Invested, dec!(48000.00), CAD)],
    );
    let v = b.ledger().net_worth(d("2026-10-01"), CAD).unwrap();
    assert_eq!(v.net_worth, money(dec!(50000.00), CAD));
    let by_kind = v.rollup(RollupBy::PartKind);
    assert_eq!(
        by_kind,
        vec![
            (RollupKey::PartKind(Cash), money(dec!(2000.00), CAD)),
            (RollupKey::PartKind(Invested), money(dec!(48000.00), CAD)),
        ]
    );
}

#[test]
fn brokerage_account_with_cash_in_two_currencies() {
    let mut b = Book::new();
    let mut margin = b.account("Example Broker margin", "Investment", USD);
    margin.institution = Some("Example Broker".into());
    margin.tax_treatment_id = Some(b.treatment("Unregistered"));
    b.save(&mut margin);
    b.entry(
        &margin,
        "2026-10-01",
        &[
            (Cash, dec!(1000.00), USD),
            (Cash, dec!(500.00), CAD),
            (Invested, dec!(20000.00), USD),
        ],
    );
    b.rate("2026-10-01", dec!(1.3500));
    let v = b.ledger().net_worth(d("2026-10-01"), CAD).unwrap();
    assert_eq!(v.net_worth.amount, dec!(28850.00));
    let by_currency = v.rollup(RollupBy::Currency);
    assert_eq!(
        by_currency,
        vec![
            (RollupKey::Currency(CAD), money(dec!(500.00), CAD)),
            (RollupKey::Currency(USD), money(dec!(28350.00), CAD)),
        ]
    );
    assert_eq!(
        v.rollup(RollupBy::Institution),
        vec![(
            RollupKey::Institution(Some("Example Broker".into())),
            money(dec!(28850.00), CAD)
        )]
    );
}

#[test]
fn joint_property_with_a_mortgage() {
    let mut b = Book::new();
    let group = AccountGroup {
        id: AccountGroupId::new(),
        name: "12 Main St.".into(),
        notes: None,
    };
    b.db.write(|w| w.create_group(&group)).unwrap();
    let half = Ownership::new(dec!(0.5)).unwrap();
    let mut house = b.account("12 Main St.", "Property", CAD);
    house.default_ownership = half;
    house.group_id = Some(group.id);
    b.save(&mut house);
    let mut mortgage = b.account("12 Main St. mortgage", "Mortgage", CAD);
    mortgage.default_ownership = half;
    mortgage.group_id = Some(group.id);
    b.save(&mut mortgage);
    b.entry_with(
        &house,
        "2026-10-01",
        &[(Other, dec!(800000.00), CAD)],
        Some(dec!(600000.00)),
    );
    b.entry(&mortgage, "2026-10-01", &[(Other, dec!(300000.00), CAD)]);

    let v = b.ledger().net_worth(d("2026-10-01"), CAD).unwrap();
    assert_eq!(v.net_worth.amount, dec!(250000.00));
    assert_eq!(v.assets().amount, dec!(400000.00));
    assert_eq!(v.liabilities().amount, dec!(150000.00));
    assert_eq!(v.appreciation().amount, dec!(100000.00));
    assert_eq!(v.book_value().amount, dec!(300000.00));
    let by_account = v.rollup(RollupBy::Account);
    assert!(by_account.contains(&(RollupKey::Account(house.id), money(dec!(400000.00), CAD))));
    assert!(by_account.contains(&(
        RollupKey::Account(mortgage.id),
        money(dec!(-150000.00), CAD)
    )));
    assert_eq!(
        v.rollup(RollupBy::Group),
        vec![(
            RollupKey::Group(Some(group.id)),
            money(dec!(250000.00), CAD)
        )]
    );
}

#[test]
fn usd_account_uses_the_rate_for_the_date_asked_about() {
    let mut b = Book::new();
    let mut k = b.account("Example US Bank 401k", "Investment", USD);
    k.tax_treatment_id = Some(b.treatment("401k"));
    b.save(&mut k);
    b.entry(&k, "2026-10-01", &[(Invested, dec!(10000.00), USD)]);
    b.rate("2026-10-01", dec!(1.3500));
    b.rate("2026-11-01", dec!(1.4000));
    assert_eq!(b.worth("2026-10-01", CAD), dec!(13500.00));
    assert_eq!(b.worth("2026-11-15", CAD), dec!(14000.00));
    // And in USD, no rate is needed.
    assert_eq!(b.worth("2026-11-15", USD), dec!(10000.00));
    let v = b.ledger().net_worth(d("2026-11-15"), CAD).unwrap();
    assert_eq!(
        v.rollup(RollupBy::TaxClass),
        vec![(
            RollupKey::TaxClass(Some(TaxClass::TaxDeferred)),
            money(dec!(14000.00), CAD)
        )]
    );
}

#[test]
fn credit_card_counts_as_negative() {
    let mut b = Book::new();
    let mut card = b.account("Example Bank Visa", "Credit card", CAD);
    card.credit_limit = Some(dec!(10000.00));
    b.save(&mut card);
    b.entry(&card, "2026-10-01", &[(Other, dec!(1200.00), CAD)]);
    assert_eq!(b.worth("2026-10-01", CAD), dec!(-1200.00));
    // A credit balance (the card owes you) is a negative amount owed.
    b.entry(&card, "2026-11-01", &[(Other, dec!(-50.00), CAD)]);
    assert_eq!(b.worth("2026-11-01", CAD), dec!(50.00));
}

#[test]
fn closed_account_counts_until_its_closing_date() {
    let mut b = Book::new();
    let mut old = b.account("Old Savings", "Cash", CAD);
    b.entry(&old, "2023-06-01", &[(Cash, dec!(5000.00), CAD)]);
    old.closed_on = Some(d("2024-03-01"));
    b.save(&mut old);
    assert_eq!(b.worth("2024-02-29", CAD), dec!(5000.00));
    assert_eq!(b.worth("2024-03-01", CAD), dec!(0));
    assert_eq!(b.worth("2026-01-01", CAD), dec!(0));
}

// ---------------------------------------------------------------------------
// Other rules from specs 001 and 005.

#[test]
fn net_worth_before_any_entry_is_zero() {
    let mut b = Book::new();
    let cash = b.account("Example Chequing", "Cash", CAD);
    b.entry(&cash, "2026-10-01", &[(Cash, dec!(100), CAD)]);
    let v = b.ledger().net_worth(d("2026-09-30"), CAD).unwrap();
    assert_eq!(v.net_worth, Money::zero(CAD));
    assert!(v.lines.is_empty());
    assert_eq!(
        Ledger::load(&Db::open_in_memory().unwrap())
            .unwrap()
            .net_worth(d("2026-01-01"), CAD)
            .unwrap()
            .net_worth,
        Money::zero(CAD)
    );
}

#[test]
fn each_account_counts_at_its_latest_entry() {
    let mut b = Book::new();
    let cash = b.account("Example Chequing", "Cash", CAD);
    b.entry(&cash, "2026-01-01", &[(Cash, dec!(100), CAD)]);
    b.entry(&cash, "2026-04-01", &[(Cash, dec!(300), CAD)]);
    assert_eq!(b.worth("2026-03-31", CAD), dec!(100));
    assert_eq!(b.worth("2026-04-01", CAD), dec!(300));
    assert_eq!(b.worth("2030-01-01", CAD), dec!(300));
}

#[test]
fn a_missing_rate_is_reported_not_guessed() {
    let mut b = Book::new();
    let k = b.account("Example US Bank 401k", "Investment", USD);
    b.entry(&k, "2026-10-01", &[(Invested, dec!(10000.00), USD)]);
    let mut eur = b.account(
        "Example Euro Savings",
        "Cash",
        Currency::new("EUR").unwrap(),
    );
    b.entry(&eur, "2026-10-01", &[(Cash, dec!(10.00), eur.currency)]);
    b.rate("2026-11-01", dec!(1.40));
    match b.ledger().net_worth(d("2026-10-15"), CAD) {
        Err(Error::MissingFxRates { date, pairs }) => {
            assert_eq!(date, d("2026-10-15"));
            assert_eq!(
                pairs,
                vec![(Currency::new("EUR").unwrap(), CAD), (USD, CAD)]
            );
        }
        other => panic!("expected missing rates, got {other:?}"),
    }
    // Once the account that needs EUR is closed, only USD is missing.
    eur.closed_on = Some(d("2026-10-02"));
    b.save(&mut eur);
    match b.ledger().net_worth(d("2026-10-15"), CAD) {
        Err(Error::MissingFxRates { pairs, .. }) => assert_eq!(pairs, vec![(USD, CAD)]),
        other => panic!("expected a missing rate, got {other:?}"),
    }
}

#[test]
fn a_zero_amount_needs_no_rate() {
    let mut b = Book::new();
    let cash = b.account("Example Chequing", "Cash", CAD);
    b.entry(&cash, "2020-01-01", &[(Cash, dec!(250), CAD)]);
    let card = b.account("Example US Card", "Credit card", USD);
    b.entry(&card, "2020-01-01", &[(Other, dec!(0), USD)]);
    // No USD rate is stored before 2026, but a zero balance is zero in CAD too.
    b.rate("2026-01-01", dec!(1.40));
    assert_eq!(b.worth("2020-06-01", CAD), dec!(250));
    // A non-zero USD amount still needs a rate.
    b.entry(&card, "2020-07-01", &[(Other, dec!(10), USD)]);
    assert!(matches!(
        b.ledger().net_worth(d("2020-08-01"), CAD),
        Err(Error::MissingFxRates { .. })
    ));
}

#[test]
fn the_inverse_rate_is_used_when_only_the_opposite_pair_is_stored() {
    let mut b = Book::new();
    let cash = b.account("Example Chequing", "Cash", CAD);
    b.entry(&cash, "2026-10-01", &[(Cash, dec!(1250.00), CAD)]);
    b.rate("2026-10-01", dec!(1.25));
    // CAD to USD isn't stored, so 1 / 1.25 = 0.8 is used.
    assert_eq!(b.worth("2026-10-01", USD), dec!(1000.00));
}

#[test]
fn ownership_is_taken_from_each_entry() {
    let mut b = Book::new();
    let mut joint = b.account("Example Joint Chequing", "Cash", CAD);
    b.entry(&joint, "2026-01-01", &[(Cash, dec!(1000), CAD)]);
    // The account becomes joint: later entries are half, earlier ones aren't.
    joint.default_ownership = Ownership::new(dec!(0.5)).unwrap();
    b.save(&mut joint);
    b.entry(&joint, "2026-04-01", &[(Cash, dec!(1000), CAD)]);
    assert_eq!(b.worth("2026-01-01", CAD), dec!(1000));
    assert_eq!(b.worth("2026-04-01", CAD), dec!(500.0));
}

#[test]
fn rollups_add_up_to_net_worth() {
    let mut b = Book::new();
    let mut tfsa = b.account("Example TFSA", "Investment", CAD);
    tfsa.tax_treatment_id = Some(b.treatment("TFSA"));
    b.save(&mut tfsa);
    let cash = b.account("Example Chequing", "Cash", USD);
    let card = b.account("Example Visa", "Credit card", CAD);
    b.entry(&tfsa, "2026-10-01", &[(Invested, dec!(1000), CAD)]);
    b.entry(&cash, "2026-10-01", &[(Cash, dec!(100), USD)]);
    b.entry(&card, "2026-10-01", &[(Other, dec!(50), CAD)]);
    b.rate("2026-10-01", dec!(1.5));
    let v = b.ledger().net_worth(d("2026-10-01"), CAD).unwrap();
    assert_eq!(v.net_worth.amount, dec!(1100));
    for by in [
        RollupBy::Category,
        RollupBy::AccountType,
        RollupBy::TaxTreatment,
        RollupBy::TaxClass,
        RollupBy::Institution,
        RollupBy::Currency,
        RollupBy::Group,
        RollupBy::PartKind,
        RollupBy::Account,
    ] {
        let total: Decimal = v.rollup(by).iter().map(|(_, m)| m.amount).sum();
        assert_eq!(total, v.net_worth.amount, "{by:?}");
    }
    assert_eq!(
        v.rollup(RollupBy::Category),
        vec![
            (RollupKey::Category(Category::Asset), money(dec!(1150), CAD)),
            (
                RollupKey::Category(Category::Liability),
                money(dec!(-50), CAD)
            ),
        ]
    );
    assert_eq!(
        v.rollup(RollupBy::TaxTreatment),
        vec![
            (RollupKey::TaxTreatment(None), money(dec!(100), CAD)),
            (
                RollupKey::TaxTreatment(Some(tfsa.tax_treatment_id.unwrap())),
                money(dec!(1000), CAD)
            ),
        ]
    );
}

// ---------------------------------------------------------------------------
// Growth metrics: the hand-worked table in spec 005.

/// One CAD cash account, with check-ins and balances from spec 005's table.
fn growth_book() -> Book {
    let mut b = Book::new();
    let cash = b.account("Example Savings", "Cash", CAD);
    for (date, amount) in [
        ("2023-01-01", dec!(10000)),
        ("2023-07-01", dec!(11810)),
        ("2024-01-01", dec!(13650)),
        ("2025-01-01", dec!(9990)),
        ("2025-01-31", dec!(10290)),
    ] {
        b.entry(&cash, date, &[(Cash, amount, CAD)]);
        b.checkin(date);
    }
    b
}

#[test]
fn growth_metrics_match_the_hand_worked_table() {
    let b = growth_book();
    let rows = b.ledger().history(CAD).unwrap();
    let c = |a: Decimal| Some(money(a, CAD));
    let dates: Vec<NaiveDate> = rows.iter().map(|r| r.date).collect();
    assert_eq!(
        dates,
        [
            "2023-01-01",
            "2023-07-01",
            "2024-01-01",
            "2025-01-01",
            "2025-01-31"
        ]
        .map(d)
    );

    // 2023-01-01: the first check-in has nothing to compare with.
    let r = &rows[0];
    assert_eq!(r.net_worth.amount, dec!(10000));
    assert_eq!(
        (
            r.change_since_previous,
            r.current_monthly,
            r.avg_monthly_since_start
        ),
        (None, None, None)
    );
    assert_eq!(
        (r.yoy_change, r.yoy_percent, r.avg_monthly_2y),
        (None, None, None)
    );

    // 2023-07-01: 181 days later, up 1,810: 300 per 30 days.
    let r = &rows[1];
    assert_eq!(r.change_since_previous, c(dec!(1810)));
    assert_eq!(r.current_monthly, c(dec!(300)));
    assert_eq!(r.avg_monthly_since_start, c(dec!(300)));
    assert_eq!(r.yoy_change, None);

    // 2024-01-01: one year after the start, up 3,650 over 365 days.
    let r = &rows[2];
    assert_eq!(r.change_since_previous, c(dec!(1840)));
    assert_eq!(r.current_monthly, c(dec!(300)));
    assert_eq!(r.avg_monthly_since_start, c(dec!(300)));
    assert_eq!(r.yoy_change, c(dec!(3650)));
    assert_eq!(r.yoy_percent, Some(dec!(0.365)));
    assert_eq!(r.avg_monthly_2y, None);

    // 2025-01-01: 366 days later (2024 is a leap year), down 3,660.
    let r = &rows[3];
    assert_eq!(r.change_since_previous, c(dec!(-3660)));
    assert_eq!(r.current_monthly, c(dec!(-300)));
    // Down 10 over the 731 days since the start.
    let since_start = r.avg_monthly_since_start.unwrap().amount;
    assert_eq!(since_start.round_dp(4), dec!(-0.4104));
    assert_eq!(r.yoy_change, c(dec!(-3660)));
    assert_eq!(r.yoy_percent.unwrap().round_dp(6), dec!(-0.268132));
    // Two years back is exactly the start, so it matches the since-start figure.
    assert_eq!(r.avg_monthly_2y.unwrap().amount, since_start);

    // 2025-01-31: a year back is 2024-01-31, and the nearest snapshot to that
    // is 2024-01-01.
    let r = &rows[4];
    assert_eq!(r.change_since_previous, c(dec!(300)));
    assert_eq!(r.current_monthly, c(dec!(300)));
    assert_eq!(r.yoy_change, c(dec!(-3360)));
    assert_eq!(r.yoy_percent.unwrap().round_dp(6), dec!(-0.246154));
    let since_start = r.avg_monthly_since_start.unwrap().amount;
    assert_eq!(since_start.round_dp(4), dec!(11.4323));
    // Two years back the nearest snapshot is the first: up 290 over the 761
    // days since it.
    assert_eq!(r.avg_monthly_2y.unwrap().amount, since_start);
}

#[test]
fn growth_at_a_date_is_the_latest_check_in_on_or_before_it() {
    let b = growth_book();
    let ledger = b.ledger();
    assert_eq!(ledger.growth(d("2022-12-31"), CAD).unwrap(), None);
    let row = ledger.growth(d("2024-06-30"), CAD).unwrap().unwrap();
    assert_eq!(row.date, d("2024-01-01"));
    assert_eq!(row.yoy_change, Some(money(dec!(3650), CAD)));
    let latest = ledger.growth(d("2030-01-01"), CAD).unwrap().unwrap();
    assert_eq!(latest.date, d("2025-01-31"));
}

#[test]
fn growth_ignores_balances_entered_between_snapshots() {
    let mut b = Book::new();
    let from = b.account("Example Chequing", "Cash", CAD);
    let to = b.account("Example Savings", "Cash", CAD);
    b.entry(&from, "2025-01-01", &[(Cash, dec!(5000), CAD)]);
    b.entry(&to, "2025-01-01", &[(Cash, dec!(1000), CAD)]);
    b.checkin("2025-01-01");
    // Money moves, and only the side it left has been entered a year before
    // the next snapshot.
    b.entry(&from, "2025-02-01", &[(Cash, dec!(2000), CAD)]);
    b.entry(&to, "2025-02-03", &[(Cash, dec!(4000), CAD)]);
    b.entry(&to, "2026-02-01", &[(Cash, dec!(4600), CAD)]);
    b.checkin("2026-02-01");
    let ledger = b.ledger();
    let rows = ledger.history(CAD).unwrap();
    assert_eq!(rows[1].yoy_change, Some(money(dec!(600), CAD)));
    assert_eq!(rows[1].yoy_percent, Some(dec!(0.1)));
    assert_eq!(
        ledger.yearly_change(d("2026-02-01"), CAD).unwrap(),
        Some((money(dec!(600), CAD), Some(dec!(0.1))))
    );
}

#[test]
fn growth_compares_with_a_snapshot_near_a_year_back() {
    let mut b = Book::new();
    let a = b.account("Example Chequing", "Cash", CAD);
    for (date, amount) in [
        ("2024-01-01", dec!(100)),
        ("2025-01-01", dec!(200)),
        // A day more than a year before the last: nearer than the one after.
        ("2025-03-09", dec!(400)),
        ("2025-06-01", dec!(800)),
        ("2026-03-10", dec!(1000)),
    ] {
        b.entry(&a, date, &[(Cash, amount, CAD)]);
        b.checkin(date);
    }
    let ledger = b.ledger();
    let over_year = |date| ledger.yearly_change(d(date), CAD).unwrap().unwrap().0;
    assert_eq!(over_year("2026-03-10"), money(dec!(600), CAD));
    // 2024-06-01 has no snapshot just after it, so the one before counts.
    assert_eq!(over_year("2025-06-01"), money(dec!(700), CAD));
}

#[test]
fn growth_after_a_gap_in_check_ins_still_looks_a_year_back() {
    let mut b = Book::new();
    let a = b.account("Example Chequing", "Cash", CAD);
    for (date, amount) in [
        ("2024-01-01", dec!(100)),
        // Nearer to 2025-01-01 than the first is, but only a month before the
        // last.
        ("2025-12-01", dec!(900)),
        ("2026-01-01", dec!(1000)),
    ] {
        b.entry(&a, date, &[(Cash, amount, CAD)]);
        b.checkin(date);
    }
    let change = b.ledger().yearly_change(d("2026-01-01"), CAD).unwrap();
    assert_eq!(change.unwrap().0, money(dec!(900), CAD));
}

#[test]
fn history_with_no_check_ins_is_empty_and_reports_missing_rates() {
    let mut b = Book::new();
    assert!(b.ledger().history(CAD).unwrap().is_empty());
    let k = b.account("Example 401k", "Investment", USD);
    b.entry(&k, "2026-10-01", &[(Invested, dec!(1), USD)]);
    b.checkin("2026-10-01");
    assert!(matches!(
        b.ledger().history(CAD),
        Err(Error::MissingFxRates { .. })
    ));
}

#[test]
fn deleted_entries_and_accounts_do_not_count() {
    let mut b = Book::new();
    let cash = b.account("Example Chequing", "Cash", CAD);
    let other = b.account("Example Savings", "Cash", CAD);
    b.entry(&cash, "2026-01-01", &[(Cash, dec!(100), CAD)]);
    b.entry(&cash, "2026-02-01", &[(Cash, dec!(200), CAD)]);
    b.entry(&other, "2026-01-01", &[(Cash, dec!(1000), CAD)]);
    let feb = b.db.entry_on(cash.id, d("2026-02-01")).unwrap().unwrap();
    b.db.write(|w| w.delete_entry(feb.id)).unwrap();
    b.db.write(|w| w.delete_account(other.id)).unwrap();
    assert_eq!(b.worth("2026-03-01", CAD), dec!(100));
}

// ---------------------------------------------------------------------------
// Found in review.

#[test]
fn totals_add_up_exactly_with_an_inverse_rate() {
    let mut b = Book::new();
    let a = b.account("Example Chequing", "Cash", CAD);
    let s = b.account("Example Savings", "Cash", CAD);
    let card = b.account("Example Visa", "Credit card", CAD);
    b.entry(&a, "2026-01-01", &[(Cash, dec!(1.37), CAD)]);
    b.entry(&s, "2026-01-01", &[(Cash, dec!(0.13), CAD)]);
    b.entry(&card, "2026-01-01", &[(Other, dec!(1.50), CAD)]);
    // Only USD to CAD is stored, so CAD to USD is 1 / 1.35.
    b.rate("2026-01-01", dec!(1.35));
    let v = b.ledger().net_worth(d("2026-01-01"), USD).unwrap();
    assert!(v.net_worth.amount.is_zero(), "{}", v.net_worth);
    for by in [RollupBy::Category, RollupBy::Account, RollupBy::AccountType] {
        let total: Decimal = v.rollup(by).iter().map(|(_, m)| m.amount).sum();
        assert_eq!(total, v.net_worth.amount, "{by:?}");
    }
}

#[test]
fn yoy_percent_against_a_zero_net_worth_is_none_not_a_crash() {
    let mut b = Book::new();
    let a = b.account("Example Chequing", "Cash", CAD);
    let s = b.account("Example Savings", "Cash", CAD);
    let card = b.account("Example Visa", "Credit card", CAD);
    b.entry(&a, "2025-01-01", &[(Cash, dec!(1.37), CAD)]);
    b.entry(&s, "2025-01-01", &[(Cash, dec!(0.13), CAD)]);
    b.entry(&card, "2025-01-01", &[(Other, dec!(1.50), CAD)]);
    b.checkin("2025-01-01");
    b.entry(&a, "2026-01-01", &[(Cash, dec!(1000), CAD)]);
    b.checkin("2026-01-01");
    b.rate("2025-01-01", dec!(1.35));
    let rows = b.ledger().history(USD).unwrap();
    assert!(rows[1].yoy_change.is_some());
    assert_eq!(rows[1].yoy_percent, None);
}

#[test]
fn book_value_is_converted_at_the_date_rate() {
    let mut b = Book::new();
    let car = b.account("Example car", "Vehicle", USD);
    b.entry_with(
        &car,
        "2026-01-01",
        &[(Other, dec!(20000), USD)],
        Some(dec!(25000)),
    );
    b.rate("2026-01-01", dec!(1.40));
    let v = b.ledger().net_worth(d("2026-01-01"), CAD).unwrap();
    assert_eq!(v.book_value().amount, dec!(35000));
    assert_eq!(v.appreciation().amount, dec!(-7000));
}

#[test]
fn a_book_value_with_no_rate_is_reported() {
    let mut b = Book::new();
    let car = b.account("Example car", "Vehicle", USD);
    // The value is held in CAD, but the book value is in the account's USD.
    b.entry_with(
        &car,
        "2026-01-01",
        &[(Other, dec!(20000), CAD)],
        Some(dec!(25000)),
    );
    match b.ledger().net_worth(d("2026-01-01"), CAD) {
        Err(Error::MissingFxRates { pairs, .. }) => assert_eq!(pairs, vec![(USD, CAD)]),
        other => panic!("expected a missing rate, got {other:?}"),
    }
}

#[test]
fn a_zero_book_value_needs_no_rate() {
    let mut b = Book::new();
    let car = b.account("Example car", "Vehicle", USD);
    // The value is held in CAD and the book value in USD is zero; no USD rate exists.
    b.entry_with(
        &car,
        "2026-01-01",
        &[(Other, dec!(20000), CAD)],
        Some(dec!(0)),
    );
    let v = b.ledger().net_worth(d("2026-01-01"), CAD).unwrap();
    assert_eq!(v.book_value().amount, dec!(0));
    assert_eq!(v.appreciation().amount, dec!(20000));
}

#[test]
fn several_check_ins_on_one_date_make_one_history_row() {
    let mut b = Book::new();
    let a = b.account("Example Chequing", "Cash", CAD);
    b.entry(&a, "2026-01-01", &[(Cash, dec!(1), CAD)]);
    b.checkin("2026-01-01");
    b.checkin("2026-01-01");
    assert_eq!(b.ledger().history(CAD).unwrap().len(), 1);
}

#[test]
fn accounts_gathers_each_accounts_lines_and_sums_to_net_worth() {
    let mut book = Book::new();
    let mut brokerage = book.account("Example Brokerage", "Investment", USD);
    brokerage.default_ownership = Ownership::new(dec!(0.5)).unwrap();
    book.save(&mut brokerage);
    let card = book.account("Example Card", "Credit card", CAD);
    book.rate("2026-01-01", dec!(1.4));
    book.entry(
        &brokerage,
        "2026-01-01",
        &[
            (PartKind::Cash, dec!(100), USD),
            (PartKind::Invested, dec!(900), USD),
        ],
    );
    book.entry(&card, "2026-01-15", &[(PartKind::Other, dec!(300), CAD)]);

    let v = book.ledger().net_worth(d("2026-02-01"), CAD).unwrap();
    let rows = v.accounts();
    assert_eq!(rows.len(), 2);
    let b = rows.iter().find(|r| r.account_id == brokerage.id).unwrap();
    assert_eq!(b.entry_date, d("2026-01-01"));
    assert_eq!(b.ownership, dec!(0.5));
    assert_eq!(b.parts, vec![money(dec!(100), USD), money(dec!(900), USD)]);
    assert_eq!(b.value, money(dec!(700), CAD));
    assert_eq!(b.net, money(dec!(700), CAD));
    let c = rows.iter().find(|r| r.account_id == card.id).unwrap();
    assert_eq!(c.category, Category::Liability);
    assert_eq!(c.value, money(dec!(300), CAD));
    assert_eq!(c.net, money(dec!(-300), CAD));
    let total: Decimal = rows.iter().map(|r| r.net.amount).sum();
    assert_eq!(total, v.net_worth.amount);
}

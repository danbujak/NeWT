//! The sample database (spec 020): made-up accounts, ten years of month-end
//! check-ins, holdings, goals, retirement levels and targets, so the app can be tried without touching
//! real data. Everything goes through the normal write path.

use std::path::Path;

use chrono::{Datelike, Duration, NaiveDate};
use rust_decimal::Decimal;

use crate::beneficiaries::Beneficiary;
use crate::db::Db;
use crate::error::Result;
use crate::goals::{Bucket, BucketFigures, GoalSet, Income, Item};
use crate::ids::{AssetClassId, IncomeLineId, SecurityId, SeriesId, SeriesPointId};
use crate::income::{Figure, IncomeYear};
use crate::income_lines::{Line, categories};
use crate::model::*;
use crate::money::{Currency, Money, Ownership};
use crate::series::{Plan, Point, Series};
use crate::store::Queries;

/// A decimal number written as text.
fn dec(text: &str) -> Decimal {
    text.parse().unwrap_or_default()
}

/// How many month-end check-ins the sample holds.
pub const SAMPLE_MONTHS: u32 = 120;

/// Builds a sample database at `path`, named "Sample", filled with the made-up
/// data (spec 025). It is an ordinary database afterwards. A file already
/// there is never replaced, and the folder must exist.
pub fn create_at(path: &Path, today: NaiveDate) -> Result<Db> {
    let mut db = crate::files::create_new(path)?;
    let built = fill(&mut db, today)
        .and_then(|()| db.write(|w| w.set_setting(crate::files::NAME_SETTING, "Sample")));
    if let Err(error) = built {
        // Don't leave a half-built file behind.
        drop(db);
        for suffix in ["", "-wal", "-shm", "-journal"] {
            let mut name = path.as_os_str().to_owned();
            name.push(suffix);
            let _ = std::fs::remove_file(std::path::PathBuf::from(name));
        }
        return Err(error);
    }
    Ok(db)
}

/// The last day of the month that `date` is in.
fn month_end(date: NaiveDate) -> NaiveDate {
    let (y, m) = if date.month() == 12 {
        (date.year() + 1, 1)
    } else {
        (date.year(), date.month() + 1)
    };
    NaiveDate::from_ymd_opt(y, m, 1).unwrap_or(date) - Duration::days(1)
}

/// The month ends to check in on, oldest first: the last full month end on or
/// before `today`, and the 119 before it.
pub fn check_in_dates(today: NaiveDate) -> Vec<NaiveDate> {
    let mut latest = month_end(today);
    if latest > today {
        latest = month_end(today.with_day(1).unwrap_or(today) - Duration::days(1));
    }
    let mut dates = vec![latest];
    while dates.len() < SAMPLE_MONTHS as usize {
        let last = dates[dates.len() - 1];
        dates.push(month_end(
            last.with_day(1).unwrap_or(last) - Duration::days(1),
        ));
    }
    dates.reverse();
    dates
}

// The months, counted from 0 at the first check-in, when the made-up life
// changes.
const OLD_SAVINGS_CLOSED: usize = 24;
const CAR_BOUGHT: usize = 30;
const HOME_BOUGHT: usize = 36;
const US_OPENED: usize = 40;
const CRYPTO_OPENED: usize = 54;
const CAR_PAID_OFF: usize = CAR_BOUGHT + 48;

/// Made-up market returns for each of the ten years, in percent, with a bad
/// year or two so the charts go down as well as up.
const STOCK_YEARS: [i64; 10] = [8, 14, -7, 17, 6, 20, -13, 15, 18, 7];
const BOND_YEARS: [i64; 10] = [2, 1, 3, 6, 7, -2, -10, 6, 3, 4];
const CRYPTO_YEARS: [i64; 10] = [0, 0, 0, 0, 40, 90, -70, 110, 60, -15];

/// A small steady wobble, so the charts aren't straight lines: -2 to +2, by
/// month number.
fn wobble(month: usize) -> Decimal {
    let steps = [0, 1, -1, 2, -2, 1, 0, -1, 2, -1, 1, -2];
    Decimal::from(steps[month % steps.len()])
}

/// One month's growth: a twelfth of that year's return, plus `swing` percent
/// for each step of the wobble.
fn growth(years: &[i64; 10], month: usize, swing: &str) -> Decimal {
    let year = years[(month / 12).min(years.len() - 1)];
    Decimal::ONE + Decimal::from(year) / dec("1200") + wobble(month) * dec(swing) / dec("100")
}

/// What everything is worth at one month end, in each account's currency.
/// Zero for an account not open that month.
#[derive(Clone, Copy, Default)]
struct Month {
    chequing: Decimal,
    old_savings: Decimal,
    savings: Decimal,
    tfsa: Decimal,
    rrsp: Decimal,
    us: Decimal,
    crypto: Decimal,
    car: Decimal,
    car_loan: Decimal,
    house: Decimal,
    mortgage: Decimal,
    card: Decimal,
    /// CAD for 1 USD.
    rate: Decimal,
}

// How each invested account is split between what it holds.
const TFSA_SPLIT: [&str; 4] = ["0.40", "0.35", "0.20", "0.05"];
const RRSP_SPLIT: [&str; 4] = ["0.30", "0.25", "0.25", "0.20"];
const US_SPLIT: [&str; 2] = ["0.92", "0.08"];

/// The ten made-up years, month by month.
fn months() -> Vec<Month> {
    let rates = [
        "1.34", "1.29", "1.36", "1.32", "1.27", "1.25", "1.35", "1.33", "1.38", "1.37",
    ];
    let n = |i: usize| Decimal::from(i as u64);
    let mut all: Vec<Month> = Vec::new();
    for i in 0..SAMPLE_MONTHS as usize {
        let before = all.last().copied().unwrap_or_default();
        let mut m = Month {
            chequing: dec("3200") + wobble(i) * dec("260"),
            card: dec("900") + wobble(i + 4) * dec("180"),
            rate: dec(rates[(i / 12).min(rates.len() - 1)]) + wobble(i + 1) * dec("0.004"),
            ..Month::default()
        };
        if i < OLD_SAVINGS_CLOSED {
            m.old_savings = dec("8000") + n(i) * dec("10");
        }

        m.savings = match i {
            0 => dec("30000"),
            _ if i < HOME_BOUGHT => before.savings + dec("1600"),
            _ => before.savings + dec("400"),
        };
        if i == OLD_SAVINGS_CLOSED {
            m.savings += before.old_savings;
        }
        if i == CAR_BOUGHT {
            m.savings -= dec("6000");
        }
        if i == HOME_BOUGHT {
            m.savings -= dec("80000");
        }

        let grow = |was: Decimal, start: &str, saved: &str, mix: Decimal| {
            if was.is_zero() {
                dec(start)
            } else {
                (was * mix + dec(saved)).round_dp(2)
            }
        };
        let stocks = growth(&STOCK_YEARS, i, "0.8");
        let bonds = growth(&BOND_YEARS, i, "0.3");
        let blend = |bond_share: &str| stocks - (stocks - bonds) * dec(bond_share);
        m.tfsa = grow(before.tfsa, "10000", "450", blend("0.25"));
        m.rrsp = grow(before.rrsp, "22000", "700", blend("0.20"));
        if i >= US_OPENED {
            m.us = grow(before.us, "8000", "350", stocks);
        }
        if i >= CRYPTO_OPENED {
            m.crypto = grow(before.crypto, "5000", "100", growth(&CRYPTO_YEARS, i, "5"));
        }

        if i >= CAR_BOUGHT {
            m.car = dec("30000") - n(i - CAR_BOUGHT) * dec("200");
        }
        if (CAR_BOUGHT..CAR_PAID_OFF).contains(&i) {
            m.car_loan = dec("24000") - n(i - CAR_BOUGHT) * dec("500");
        }
        if i >= HOME_BOUGHT {
            let owned = i - HOME_BOUGHT;
            // Prices climb, sag for a year and a half, then climb again.
            let step = if (72..90).contains(&i) {
                "-1500"
            } else {
                "1900"
            };
            m.house = if owned == 0 {
                dec("400000")
            } else {
                before.house + dec(step)
            };
            m.mortgage = dec("320000") - n(owned) * dec("1100");
        }
        all.push(m);
    }
    all
}

impl Month {
    /// The signed value in CAD of each goal bucket, by name.
    fn buckets(&self) -> [(&'static str, Decimal); 8] {
        let part = |total: Decimal, share: &str| total * dec(share);
        let us = self.us * self.rate;
        [
            (
                "Bonds",
                part(self.tfsa, TFSA_SPLIT[2]) + part(self.rrsp, RRSP_SPLIT[3]),
            ),
            (
                "Income stocks",
                part(self.tfsa, TFSA_SPLIT[0]) + part(self.rrsp, RRSP_SPLIT[0]),
            ),
            (
                "Growth stocks",
                part(self.tfsa, TFSA_SPLIT[1])
                    + part(self.rrsp, RRSP_SPLIT[2])
                    + part(us, US_SPLIT[0]),
            ),
            ("Crypto", self.crypto),
            (
                "Emergency fund",
                self.chequing + self.savings + self.old_savings,
            ),
            (
                "House fund",
                part(self.tfsa, TFSA_SPLIT[3]) + part(us, US_SPLIT[1]),
            ),
            ("Home", self.house - self.mortgage),
            ("Car", self.car - self.car_loan),
        ]
    }

    /// Net worth in CAD.
    fn total(&self) -> Decimal {
        // The two things in no bucket: the property fund and the card.
        let sorted: Decimal = self.buckets().iter().map(|(_, v)| *v).sum();
        sorted + self.rrsp * dec(RRSP_SPLIT[1]) - self.card
    }
}

/// To the nearest thousand.
fn thousands(amount: Decimal) -> Decimal {
    (amount / dec("1000")).round() * dec("1000")
}

fn class(classes: &[AssetClass], name: &str) -> AssetClassId {
    classes
        .iter()
        .find(|c| c.name == name)
        .map(|c| c.id)
        .unwrap_or_default()
}

fn security(name: &str, symbol: &str, currency: Currency, class: AssetClassId) -> Security {
    Security::new(SecurityKind::Invested, Some(symbol), name, currency, class)
}

/// The seeded classes, with "Fixed income" called Bonds and income stocks as
/// a part of Equities (spec 037).
fn sample_classes(db: &mut Db) -> Result<Vec<AssetClass>> {
    let classes = db.asset_classes()?;
    let named = |name: &str| classes.iter().find(|c| c.name == name).cloned();
    db.write(|w| {
        if let Some(mut bonds) = named("Fixed income") {
            bonds.name = "Bonds".to_string();
            w.update_asset_class(&bonds)?;
        }
        if let Some(equities) = named("Equities") {
            let last = classes
                .iter()
                .filter(|c| c.parent_id == Some(equities.id))
                .map(|c| c.sort_order)
                .max()
                .unwrap_or(0);
            w.create_asset_class(&AssetClass::new(
                "Income stocks",
                Some(equities.id),
                last + 1,
            ))?;
        }
        Ok(())
    })?;
    db.asset_classes()
}

/// Fills an empty database with the made-up data. Dates are relative to
/// `today`, so the dashboard always shows recent months. The amounts depend
/// only on how far into the ten years a month is.
pub fn fill(db: &mut Db, today: NaiveDate) -> Result<()> {
    let classes = sample_classes(db)?;
    let type_id = |db: &Db, name: &str| {
        db.account_types()
            .map(|types| types.into_iter().find(|t| t.name == name).map(|t| t.id))
    };
    let cad = Currency::CAD;
    let usd = Currency::USD;
    let cash_type = type_id(db, "Cash")?.unwrap_or_default();
    let invest_type = type_id(db, "Investment")?.unwrap_or_default();
    let property_type = type_id(db, "Property")?.unwrap_or_default();
    let mortgage_type = type_id(db, "Mortgage")?.unwrap_or_default();
    let card_type = type_id(db, "Credit card")?.unwrap_or_default();
    let vehicle_type = type_id(db, "Vehicle")?.unwrap_or_default();
    let loan_type = type_id(db, "Loan")?.unwrap_or_default();
    let treatment = |name: &str| {
        db.tax_treatments()
            .map(|all| all.into_iter().find(|t| t.name == name).map(|t| t.id))
    };
    let tfsa = treatment("TFSA")?;
    let rrsp = treatment("RRSP")?;
    let unregistered = treatment("Unregistered")?;
    let dates = check_in_dates(today);
    let months = months();

    let mut chequing = Account::new("Chequing", cash_type, cad);
    chequing.institution = Some("Example Bank".into());
    let mut savings = Account::new("Savings", cash_type, cad);
    savings.institution = Some("Example Bank".into());
    let mut tfsa_account = Account::new("TFSA", invest_type, cad);
    tfsa_account.institution = Some("Example Broker".into());
    tfsa_account.tax_treatment_id = tfsa;
    let mut rrsp_account = Account::new("RRSP", invest_type, cad);
    rrsp_account.institution = Some("Example Broker".into());
    rrsp_account.tax_treatment_id = rrsp;
    let mut brokerage = Account::new("US brokerage", invest_type, usd);
    brokerage.institution = Some("Example Broker".into());
    let mut house = Account::new("12 Main St.", property_type, cad);
    let mut mortgage = Account::new("12 Main St. mortgage", mortgage_type, cad);
    let card = Account::new("Visa", card_type, cad);
    brokerage.tax_treatment_id = unregistered;
    let mut old_savings = Account::new("Old savings", cash_type, cad);
    old_savings.institution = Some("Sample Credit Union".into());
    old_savings.closed_on = Some(dates[OLD_SAVINGS_CLOSED]);
    let mut wallet = Account::new("Crypto", invest_type, cad);
    wallet.institution = Some("Example Exchange".into());
    wallet.tax_treatment_id = unregistered;
    let mut car = Account::new("Car", vehicle_type, cad);
    car.opened_on = Some(dates[CAR_BOUGHT]);
    let mut car_loan = Account::new("Car loan", loan_type, cad);
    car_loan.closed_on = Some(dates[CAR_PAID_OFF]);
    for (account, since) in [
        (&mut chequing, 0),
        (&mut old_savings, 0),
        (&mut savings, 0),
        (&mut tfsa_account, 0),
        (&mut rrsp_account, 0),
        (&mut brokerage, US_OPENED),
        (&mut house, HOME_BOUGHT),
        (&mut mortgage, HOME_BOUGHT),
    ] {
        account.opened_on = Some(dates[since]);
    }
    wallet.opened_on = Some(dates[CRYPTO_OPENED]);
    car_loan.opened_on = Some(dates[CAR_BOUGHT]);
    let group = AccountGroup {
        id: Default::default(),
        name: "12 Main St. and mortgage".into(),
        notes: Some("Sample data".into()),
    };
    house.group_id = Some(group.id);
    mortgage.group_id = Some(group.id);

    let canadian = security(
        "Example Canadian Equity Fund",
        "EXCA",
        cad,
        class(&classes, "Canadian equity"),
    );
    let dividend = security(
        "Example Dividend Fund",
        "EXDV",
        cad,
        class(&classes, "Income stocks"),
    );
    let us_fund = security(
        "Example US Equity Fund",
        "EXUS",
        cad,
        class(&classes, "US equity"),
    );
    let us_stock = security(
        "Example US Index ETF",
        "EXUSD",
        usd,
        class(&classes, "US equity"),
    );
    let bonds = security("Example Bond Fund", "EXBD", cad, class(&classes, "Bonds"));
    let world = security(
        "Example Property Fund",
        "EXPF",
        cad,
        class(&classes, "Real estate"),
    );

    let coin = security("Example Coin", "EXC", cad, class(&classes, "Other"));

    let mut cash_ids = None;
    db.write(|w| {
        w.create_group(&group)?;
        for a in [
            &chequing,
            &savings,
            &tfsa_account,
            &rrsp_account,
            &brokerage,
            &house,
            &mortgage,
            &card,
            &old_savings,
            &wallet,
            &car,
            &car_loan,
        ] {
            w.create_account(a)?;
        }
        let beneficiary = |name: &str, relationship: &str, percent| Beneficiary {
            name: name.into(),
            relationship: relationship.into(),
            percent,
        };
        w.set_beneficiaries(
            tfsa_account.id,
            &[beneficiary("Alex Example", "Spouse", Decimal::ONE_HUNDRED)],
        )?;
        w.set_beneficiaries(
            rrsp_account.id,
            &[
                beneficiary("Alex Example", "Spouse", Decimal::from(50)),
                beneficiary("Sam Example", "Child", Decimal::from(25)),
                beneficiary("Kit Example", "Child", Decimal::from(25)),
            ],
        )?;
        for s in [
            &canadian, &dividend, &us_fund, &us_stock, &bonds, &world, &coin,
        ] {
            w.create_security(s)?;
        }
        cash_ids = Some((
            w.ensure_currency_security(cad)?,
            w.ensure_currency_security(usd)?,
        ));
        Ok(())
    })?;
    let (cad_cash, usd_cash) = cash_ids.unwrap_or_default();

    db.write(|w| {
        for (i, (date, m)) in dates.iter().zip(&months).enumerate() {
            let checkin = w.create_checkin(&Checkin::new(*date))?;
            w.save_fx_rate(&FxRate::new(*date, usd, cad, m.rate, FxSource::Manual))?;
            let entry = |account: &Account, parts: Vec<EntryPart>| {
                let mut e = Entry::new(account, *date, parts);
                e.checkin_id = Some(checkin);
                e
            };
            let balance = |account: &Account, kind: PartKind, amount: Decimal| {
                let money = Money::new(amount.round_dp(2), account.currency);
                entry(account, vec![EntryPart::new(kind, money)])
            };
            let split =
                |account: &Account, total: Decimal, what: &[SecurityId], shares: &[&str]| {
                    let mut e = entry(account, vec![]);
                    e.holdings = what
                        .iter()
                        .zip(shares)
                        .map(|(s, share)| Holding::new(*s, (total * dec(share)).round_dp(2)))
                        .collect();
                    e
                };

            let mut entries = vec![
                balance(&chequing, PartKind::Cash, m.chequing),
                balance(&savings, PartKind::Cash, m.savings),
                split(
                    &tfsa_account,
                    m.tfsa,
                    &[dividend.id, us_fund.id, bonds.id, cad_cash],
                    &TFSA_SPLIT,
                ),
                split(
                    &rrsp_account,
                    m.rrsp,
                    &[canadian.id, world.id, us_fund.id, bonds.id],
                    &RRSP_SPLIT,
                ),
                balance(&card, PartKind::Other, m.card),
            ];
            if i < OLD_SAVINGS_CLOSED {
                entries.push(balance(&old_savings, PartKind::Cash, m.old_savings));
            }
            if i >= US_OPENED {
                entries.push(split(&brokerage, m.us, &[us_stock.id, usd_cash], &US_SPLIT));
            }
            if i >= CRYPTO_OPENED {
                entries.push(split(&wallet, m.crypto, &[coin.id], &["1"]));
            }
            if i >= CAR_BOUGHT {
                let mut e = balance(&car, PartKind::Other, m.car);
                e.book_value = Some(dec("30000"));
                entries.push(e);
            }
            if (CAR_BOUGHT..CAR_PAID_OFF).contains(&i) {
                entries.push(balance(&car_loan, PartKind::Other, m.car_loan));
            }
            if i >= HOME_BOUGHT {
                let mut e = balance(&house, PartKind::Other, m.house);
                e.ownership = Ownership::new(dec("1")).unwrap_or_default();
                e.book_value = Some(dec("400000"));
                entries.push(e);
                entries.push(balance(&mortgage, PartKind::Other, m.mortgage));
            }

            for e in entries {
                w.save_entry(&e)?;
            }
        }
        for (month, account, text) in [
            (OLD_SAVINGS_CLOSED, old_savings.id, "moved the old savings"),
            (CAR_BOUGHT, car.id, "bought the car"),
            (HOME_BOUGHT, house.id, "bought 12 Main St."),
            (US_OPENED, brokerage.id, "opened the US brokerage account"),
            (CAR_PAID_OFF, car_loan.id, "paid off the car loan"),
        ] {
            w.create_annotation(&Annotation::new(
                dates[month],
                Some(account),
                format!("Sample note: {text}"),
            ))?;
        }
        w.create_annotation(&Annotation::new(
            dates[75],
            None,
            "Sample note: a bad year for markets",
        ))?;
        Ok(())
    })?;

    // Goal buckets (spec 029). The property fund and the card are left unsorted.
    let sorted: [(&str, &str, Vec<Item>); 8] = [
        ("Investments", "Bonds", vec![Item::Security(bonds.id)]),
        (
            "Investments",
            "Income stocks",
            vec![Item::Security(dividend.id), Item::Security(canadian.id)],
        ),
        (
            "Investments",
            "Growth stocks",
            vec![Item::Security(us_fund.id), Item::Security(us_stock.id)],
        ),
        ("Investments", "Crypto", vec![Item::Security(coin.id)]),
        (
            "Cash",
            "Emergency fund",
            vec![
                Item::Account(chequing.id),
                Item::Account(savings.id),
                Item::Account(old_savings.id),
            ],
        ),
        (
            "Cash",
            "House fund",
            vec![Item::Account(tfsa_account.id), Item::Account(brokerage.id)],
        ),
        (
            "Property",
            "Home",
            vec![Item::Account(house.id), Item::Account(mortgage.id)],
        ),
        (
            "Property",
            "Car",
            vec![Item::Account(car.id), Item::Account(car_loan.id)],
        ),
    ];
    db.write(|w| {
        for (n, (group, name, items)) in (1..).zip(sorted) {
            let mut bucket = Bucket::new(name, group);
            bucket.sort_order = n;
            bucket.income = match name {
                "Income stocks" => Income::Income,
                "Bonds" | "Growth stocks" => Income::Withdrawal,
                _ => Income::None,
            };
            w.create_bucket(&bucket)?;
            for item in items {
                w.set_bucket(item, Some(bucket.id))?;
            }
        }
        Ok(())
    })?;

    // Goal targets: this year and next by bucket, two later years as totals.
    let year = today.year();
    let end_of = |year| NaiveDate::from_ymd_opt(year, 12, 31).unwrap_or(today);
    let now = months.last().copied().unwrap_or_default();
    let ids = crate::goals::buckets(db)?;
    // `times` gives each bucket's target as a multiple of its value.
    let targets = |date: NaiveDate, values: &Month, times: &dyn Fn(usize) -> Decimal| {
        let mut goal = GoalSet::new(date);
        for (n, (name, value)) in values.buckets().into_iter().enumerate() {
            if let Some(bucket) = ids.iter().find(|b| b.name == name) {
                let figures = BucketFigures {
                    target: Some(thousands(value * times(n))),
                    actual: None,
                };
                goal.buckets.insert(bucket.id, figures);
            }
        }
        goal
    };
    let mut goals = vec![
        // Above what the property fund and card, in no bucket, already add.
        targets(end_of(year), &now, &|_| dec("1.12")),
        targets(end_of(year + 1), &now, &|_| dec("1.25")),
    ];
    for (goal, rent) in goals.iter_mut().zip(["6000", "8000"]) {
        goal.rent_target = Some(dec(rent));
    }
    for (later, times) in [(2, "1.3"), (3, "1.45")] {
        let mut goal = GoalSet::new(end_of(year + later));
        goal.net_worth_target = Some(thousands(now.total() * dec(times)));
        goals.push(goal);
    }
    // Five finished years, worked out from their snapshots: some buckets and
    // some years met their targets and some missed.
    let spread = [
        "-0.06", "0.08", "-0.03", "0.10", "-0.08", "0.09", "-0.04", "0.06",
    ];
    for (ago, shift) in [
        (5, "-0.04"),
        (4, "0.08"),
        (3, "-0.02"),
        (2, "0.07"),
        (1, "-0.03"),
    ] {
        let end = end_of(year - ago);
        if let Some((_, then)) = dates.iter().zip(&months).find(|(date, _)| **date == end) {
            let turn = ago as usize;
            goals.push(targets(end, then, &|n| {
                Decimal::ONE + dec(shift) + dec(spread[(n + turn) % spread.len()])
            }));
        }
    }
    if let Some(first) = goals.first_mut() {
        first.notes = Some("Sample note: emergency fund first".to_string());
    }
    if let Some(third) = goals.get_mut(2) {
        third.notes = Some("Sample note: the mortgage renews this year".to_string());
    }
    db.write(|w| {
        goals.iter().try_for_each(|g| w.save_goal_set(g))?;
        w.set_rent_now(Some(Money::new(dec("6000"), Currency::CAD)))
    })?;

    // The projection's fields.
    let projection = [
        ("projection_target", "1500000"),
        ("projection_saving", "40000"),
        ("projection_growth", "0.06"),
        ("projection_birth_year", "1990"),
    ];
    db.write(|w| projection.iter().try_for_each(|(k, v)| w.set_setting(k, v)))?;

    // A calculated series (spec 033), from the first year end in the history.
    let (plan_date, plan_month) = dates
        .iter()
        .zip(&months)
        .find(|(date, _)| date.month() == 12)
        .unwrap_or((&dates[0], &now));
    let early_plan = Series {
        id: SeriesId::new(),
        name: "Early plan".to_string(),
        points: Vec::new(),
        plan: Some(Plan {
            // It runs from 1 January, so from the year after that year end.
            start: NaiveDate::from_ymd_opt(plan_date.year() + 1, 1, 1).unwrap_or(*plan_date),
            amount: Money::new(thousands(plan_month.total()), Currency::CAD),
            saving: Money::new(dec("30000"), Currency::CAD),
            growth: dec("0.06"),
            raise: None,
        }),
    };
    db.write(|w| w.save_series(&early_plan))?;

    // Retirement levels and sources (spec 031).
    let placed = [
        ("Stocks", "investment", "4", "2", vec!["Equities"]),
        ("Savings", "investment", "4", "3", vec!["Bonds", "Cash"]),
        // The house is the home, so this is the property fund.
        (
            "Property fund",
            "real_estate",
            "5",
            "3",
            vec!["Real estate"],
        ),
        ("Home", "residence", "4", "0", vec![]),
    ];
    let mut file = String::from(
        "desired_income = \"60000\"\nhome = [\"12 Main St.\", \"12 Main St. mortgage\"]\n",
    );
    for (name, income, monthly) in [
        ("Basics", "4800", "380"),
        ("Simple", "8400", "650"),
        ("Comfortable", "18000", "1350"),
        ("Plenty", "48000", "3400"),
    ] {
        file.push_str(&format!(
            "[[level]]\nname = \"{name}\"\nincome = \"{income}\"\nmonthly = \"{monthly}\"\n"
        ));
    }
    for (name, kind, total, cash, classes) in placed {
        file.push_str(&format!(
            "[[source]]\nname = \"{name}\"\nkind = \"{kind}\"\ntotal_rate = \"{total}\"\ncash_rate = \"{cash}\"\nclasses = {classes:?}\n"
        ));
    }
    let retirement = crate::retirement::read_file(db, &file)?;
    db.write(|w| w.replace_retirement(&retirement))?;
    // Made-up pensions (spec 043).
    for (name, amount, start_age, indexed) in [
        ("Annuity", 2400, 60, false),
        ("Government pension", 9600, 65, true),
    ] {
        let income = crate::retirement_incomes::Income {
            id: crate::ids::RetirementIncomeId::new(),
            name: name.to_string(),
            amount: Money::new(Decimal::from(amount), Currency::CAD),
            start_age,
            end_age: None,
            indexed,
        };
        db.write(|w| w.save_retirement_income(&income))?;
    }

    // A made-up retirement plan (spec 048).
    let cad_amount = |v: i64| Money::new(Decimal::from(v), Currency::CAD);
    let plan = crate::retirement_plans::Plan {
        retire_age: Some(52),
        must: Some(cad_amount(60_000)),
        nice: cad_amount(24_000),
        tax_rate: Decimal::new(15, 2),
        ..crate::retirement_plans::Plan::new("Retire at 52")
    };
    db.write(|w| w.save_plan(&plan))?;

    fill_plan(db, today)?;

    fill_income(db, today)?;

    // Made-up assessed values for the home (spec 038).
    let assessed = |v: i64| Money::new(Decimal::from(v), Currency::CAD);
    if let Some(home) = db.accounts()?.into_iter().find(|a| a.name == "12 Main St.") {
        db.write(|w| {
            let years = [(today.year() - 2, 700_000), (today.year() - 1, 740_000)];
            years.into_iter().try_for_each(|(year, value)| {
                let date = NaiveDate::from_ymd_opt(year, 7, 1).unwrap_or(today);
                w.save_assessment(home.id, date, assessed(value))
            })
        })?;
    }

    // A made-up series beside net worth (spec 033).
    let points = dates
        .iter()
        .step_by(6)
        .zip(1i64..)
        .map(|(date, n)| Point {
            id: SeriesPointId::new(),
            date: *date,
            value: Money::new(Decimal::from(90_000 + 28_000 * n), Currency::CAD),
        })
        .collect();
    let baseline = Series {
        id: SeriesId::new(),
        name: "Baseline".to_string(),
        points,
        plan: None,
    };
    db.write(|w| w.save_series(&baseline))?;

    // Targets set near the start, then changed half way.
    let early = [
        ("Equities", "0.50"),
        ("Bonds", "0.20"),
        ("Real estate", "0.10"),
        ("Cash", "0.20"),
        ("Canadian equity", "0.40"),
        ("US equity", "0.30"),
        ("International equity", "0.20"),
        ("Income stocks", "0.10"),
    ];
    let later = [
        ("Equities", "0.55"),
        ("Bonds", "0.10"),
        ("Real estate", "0.25"),
        ("Cash", "0.07"),
        ("Other", "0.03"),
        ("Canadian equity", "0.20"),
        ("US equity", "0.50"),
        ("International equity", "0.20"),
        ("Income stocks", "0.10"),
    ];
    for (date, shares) in [(dates[0], &early[..]), (dates[60], &later[..])] {
        let lines = shares
            .iter()
            .map(|(name, s)| Ok(TargetLine::new(class(&classes, name), Share::new(dec(s))?)))
            .collect::<Result<Vec<_>>>()?;
        db.write(|w| w.save_target_set(&TargetSet::new(date, lines)))?;
    }
    Ok(())
}

/// Made-up income (spec 036): typed figures for the older years, and lines for
/// the last two years and this one.
fn fill_income(db: &mut Db, today: NaiveDate) -> Result<()> {
    let this = today.year();
    for (year, n) in (this - 9..=this - 3).zip(0i64..) {
        let salary = 80_000 + 4_000 * n;
        let interest = 500 + 100 * n;
        let tax = 18_000 + 1_000 * n;
        let gross = salary + interest;
        let mut record = IncomeYear::new(year);
        for (figure, value) in [
            (Figure::Salary, salary),
            (Figure::Interest, interest),
            (Figure::Gross, gross),
            (Figure::NetSalary, salary),
            (Figure::NetInterest, interest),
            (Figure::Net, gross),
            (Figure::TotalTax, tax),
            (Figure::TakeHome, gross - tax),
            (Figure::AtClose, 150_000 + 40_000 * n),
            (Figure::SavingsGrowth, 15_000 + 1_000 * n),
        ] {
            record.figures.insert(figure, Decimal::from(value));
        }
        db.write(|w| w.save_income_year(&record))?;
    }

    db.write(|w| w.add_starter_categories())?;
    let categories = categories(db)?;
    let mut lines = Vec::new();
    for (year, raise) in (this - 2..=this).zip(1i64..) {
        // A typed rate, so the sample asks the network for none.
        let mut record = IncomeYear::new(year);
        record.usd_rate = Some(dec("1.35"));
        db.write(|w| w.save_income_year(&record))?;
        // This year isn't over: its figures are payments made early in it.
        let whole_year = year < this;
        let day = if whole_year { (12, 31) } else { (1, 1) };
        let date = NaiveDate::from_ymd_opt(year, day.0, day.1).unwrap_or(today);
        for (name, amount) in [
            ("Salary", 104_000 + 4_000 * raise),
            ("Bonus", 8_000),
            ("Interest and dividends", 1_500),
            ("Capital gains", 2_000),
            ("Income tax", -24_000),
            ("Payroll tax", -5_000),
            ("Investments", -20_000),
            ("Cash savings", -5_000),
            ("Housing", -30_000),
            ("Food", -12_000),
            ("Transport", -6_000),
            ("Other spending", -9_000),
            ("Rent", 18_000),
            ("Rental expenses", -7_000),
            ("Rental tax", -2_000),
        ] {
            let Some(category) = categories.iter().find(|c| c.name == name) else {
                continue;
            };
            lines.push(Line {
                id: IncomeLineId::new(),
                year,
                date,
                category_id: category.id,
                amount: Decimal::from(amount),
                currency: Currency::CAD,
                source: None,
                note: None,
                from: crate::income_lines::first_day(date, whole_year),
                section_id: None,
                whole_year,
                blank: false,
            });
        }
        if let Some(category) = categories.iter().find(|c| c.name == "Other income") {
            lines.push(Line {
                id: IncomeLineId::new(),
                year,
                date,
                category_id: category.id,
                amount: Decimal::from(1_000),
                currency: Currency::USD,
                source: Some("Example Client".to_string()),
                note: None,
                from: crate::income_lines::first_day(date, whole_year),
                section_id: None,
                whole_year,
                blank: false,
            });
        }
    }
    db.write(|w| lines.iter().try_for_each(|l| w.save_income_line(l)))?;
    Ok(())
}

/// A made-up plan (spec 044): a few steps, one thing not to buy and a note.
fn fill_plan(db: &mut Db, today: NaiveDate) -> Result<()> {
    let day = |ahead| today + chrono::Days::new(ahead);
    let step = |due_on, what: &str, amount: &str| crate::plan::Step {
        id: crate::ids::PlanStepId::new(),
        due_on: Some(due_on),
        or_later: false,
        account: None,
        what: what.to_string(),
        amount: amount.to_string(),
        done_on: None,
    };
    let hold = crate::plan::Hold {
        id: crate::ids::PlanHoldId::new(),
        what: "USMKT".to_string(),
        until: day(40),
        account: None,
        reason: "A buy would cancel the tax loss".to_string(),
    };
    db.write(|w| {
        w.save_plan_step(&step(today, "Buy WORLD with cash", "US$10,000"))?;
        w.save_plan_step(&step(day(14), "Sell USMKT, buy WORLD", "40 shares"))?;
        w.save_plan_step(&step(day(30), "Exchange USMKT into BONDS", "US$25,000"))?;
        w.save_plan_hold(&hold)?;
        w.set_plan_notes("Every month: buy the class furthest under target.")
    })
}

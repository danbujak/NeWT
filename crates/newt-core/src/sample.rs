//! The sample database (spec 020): made-up accounts, two years of month-end
//! check-ins, holdings and targets, so the app can be tried without touching
//! real data. Everything goes through the normal write path.

use std::path::Path;

use chrono::{Datelike, Duration, NaiveDate};
use rust_decimal::Decimal;

use crate::db::Db;
use crate::error::Result;
use crate::goals::{Bucket, BucketFigures, GoalSet, Income, Item};
use crate::ids::{AssetClassId, SecurityId, SeriesId, SeriesPointId};
use crate::model::*;
use crate::money::{Currency, Money, Ownership};
use crate::series::{Point, Series};
use crate::store::Queries;

/// A decimal number written as text.
fn dec(text: &str) -> Decimal {
    text.parse().unwrap_or_default()
}

/// How many month-end check-ins the sample holds.
pub const SAMPLE_MONTHS: u32 = 24;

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
        for suffix in ["", "-wal", "-shm"] {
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
/// before `today`, and the 23 before it.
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

/// A small steady wobble, so the charts aren't straight lines: -2 to +2
/// percent of `amount`, by month number.
fn wobble(amount: Decimal, month: usize) -> Decimal {
    let steps = [0, 1, -1, 2, -2, 1, 0, -1, 2, -1, 1, -2];
    amount * Decimal::from(steps[month % steps.len()]) / dec("100")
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

/// Fills an empty database with the made-up data. Dates are relative to
/// `today`, so the dashboard always shows recent months.
pub fn fill(db: &mut Db, today: NaiveDate) -> Result<()> {
    let classes = db.asset_classes()?;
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
    let treatment = |name: &str| {
        db.tax_treatments()
            .map(|all| all.into_iter().find(|t| t.name == name).map(|t| t.id))
    };
    let tfsa = treatment("TFSA")?;
    let rrsp = treatment("RRSP")?;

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
    let bonds = security(
        "Example Bond Fund",
        "EXBD",
        cad,
        class(&classes, "Fixed income"),
    );
    let world = security(
        "Example World ex-North America Fund",
        "EXWD",
        cad,
        class(&classes, "International equity"),
    );

    let dates = check_in_dates(today);
    let last = dates.len() - 1;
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
        ] {
            w.create_account(a)?;
        }
        for s in [&canadian, &us_fund, &us_stock, &bonds, &world] {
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
        for (i, date) in dates.iter().enumerate() {
            let n = Decimal::from(i as u64);
            let checkin = w.create_checkin(&Checkin::new(*date))?;
            // 1 USD = 1.30 to 1.38 CAD, drifting up through the two years.
            let rate = dec("1.30") + n * dec("0.0035");
            w.save_fx_rate(&FxRate::new(*date, usd, cad, rate, FxSource::Manual))?;
            let money = |amount: Decimal, c: Currency| Money::new(amount.round_dp(2), c);
            let mut entries = Vec::new();

            let mut e = Entry::new(
                &chequing,
                *date,
                vec![EntryPart::new(
                    PartKind::Cash,
                    money(dec("3200") + wobble(dec("3200"), i) * dec("4"), cad),
                )],
            );
            e.checkin_id = Some(checkin);
            entries.push(e);

            let mut e = Entry::new(
                &savings,
                *date,
                vec![EntryPart::new(
                    PartKind::Cash,
                    money(dec("15000") + n * dec("450"), cad),
                )],
            );
            e.checkin_id = Some(checkin);
            entries.push(e);

            let holdings_entry = |account: &Account, holdings: Vec<Holding>| -> Entry {
                let mut e = Entry::new(account, *date, vec![]);
                e.holdings = holdings;
                e.checkin_id = Some(checkin);
                e
            };
            let hold = |s: SecurityId, amount: Decimal| Holding::new(s, amount.round_dp(2));

            let tfsa_base = dec("30000") + n * dec("900");
            entries.push(holdings_entry(
                &tfsa_account,
                vec![
                    hold(canadian.id, tfsa_base * dec("0.40") + wobble(tfsa_base, i)),
                    hold(
                        us_fund.id,
                        tfsa_base * dec("0.35") - wobble(tfsa_base, i + 3),
                    ),
                    hold(bonds.id, tfsa_base * dec("0.20")),
                    hold(cad_cash, tfsa_base * dec("0.05")),
                ],
            ));
            let rrsp_base = dec("80000") + n * dec("1500");
            entries.push(holdings_entry(
                &rrsp_account,
                vec![
                    hold(
                        canadian.id,
                        rrsp_base * dec("0.30") + wobble(rrsp_base, i + 2),
                    ),
                    hold(world.id, rrsp_base * dec("0.25") - wobble(rrsp_base, i + 5)),
                    hold(us_fund.id, rrsp_base * dec("0.25")),
                    hold(bonds.id, rrsp_base * dec("0.20")),
                ],
            ));
            let us_base = dec("25000") + n * dec("600");
            entries.push(holdings_entry(
                &brokerage,
                vec![
                    hold(us_stock.id, us_base * dec("0.92") + wobble(us_base, i + 1)),
                    hold(usd_cash, us_base * dec("0.08")),
                ],
            ));

            let mut e = Entry::new(
                &house,
                *date,
                vec![EntryPart::new(
                    PartKind::Other,
                    money(dec("520000") + n * dec("1800"), cad),
                )],
            );
            e.checkin_id = Some(checkin);
            e.ownership = Ownership::new(dec("1")).unwrap_or_default();
            e.book_value = Some(dec("400000"));
            entries.push(e);

            let mut e = Entry::new(
                &mortgage,
                *date,
                vec![EntryPart::new(
                    PartKind::Other,
                    money(dec("310000") - n * dec("1100"), cad),
                )],
            );
            e.checkin_id = Some(checkin);
            entries.push(e);

            let mut e = Entry::new(
                &card,
                *date,
                vec![EntryPart::new(
                    PartKind::Other,
                    money(dec("900") + wobble(dec("900"), i) * dec("10"), cad),
                )],
            );
            e.checkin_id = Some(checkin);
            entries.push(e);

            for e in entries {
                w.save_entry(&e)?;
            }
        }
        w.create_annotation(&Annotation::new(
            dates[last - 6],
            Some(brokerage.id),
            "Sample note: opened the US brokerage account",
        ))?;
        Ok(())
    })?;

    // Goal buckets (spec 029). The world fund and the card are left unsorted.
    let sorted: [(&str, &str, Vec<Item>); 6] = [
        ("Investments", "Bonds", vec![Item::Security(bonds.id)]),
        (
            "Investments",
            "Income stocks",
            vec![Item::Security(canadian.id)],
        ),
        (
            "Investments",
            "Growth stocks",
            vec![Item::Security(us_fund.id), Item::Security(us_stock.id)],
        ),
        (
            "Cash",
            "Emergency fund",
            vec![Item::Account(chequing.id), Item::Account(savings.id)],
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
    let targets = [
        ("Bonds", "35000", "45000"),
        ("Income stocks", "50000", "65000"),
        ("Growth stocks", "110000", "135000"),
        ("Emergency fund", "30000", "32000"),
        ("House fund", "10000", "20000"),
        ("Home", "260000", "285000"),
    ];
    let ids = crate::goals::buckets(db)?;
    let mut goals = vec![GoalSet::new(end_of(year)), GoalSet::new(end_of(year + 1))];
    for (name, now, next) in targets {
        if let Some(bucket) = ids.iter().find(|b| b.name == name) {
            for (goal, target) in goals.iter_mut().zip([now, next]) {
                let figures = BucketFigures {
                    target: Some(dec(target)),
                    actual: None,
                };
                goal.buckets.insert(bucket.id, figures);
            }
        }
    }
    for (goal, rent) in goals.iter_mut().zip(["6000", "8000"]) {
        goal.rent_target = Some(dec(rent));
    }
    for (later, total) in [(2, "680000"), (3, "780000")] {
        let mut goal = GoalSet::new(end_of(year + later));
        goal.net_worth_target = Some(dec(total));
        goals.push(goal);
    }
    // Two finished years: one with stored actuals, and last year, which is
    // worked out from its snapshot.
    for ago in [2, 1] {
        let mut goal = GoalSet::new(end_of(year - ago));
        for (name, stored) in [
            ("Bonds", "22000"),
            ("Income stocks", "31000"),
            ("Growth stocks", "70000"),
            ("Emergency fund", "25000"),
            ("House fund", "6000"),
            ("Home", "215000"),
        ] {
            if let Some(bucket) = ids.iter().find(|b| b.name == name) {
                let figure = dec(stored);
                let figures = BucketFigures {
                    target: Some(figure + dec("5000")),
                    actual: (ago == 2).then_some(figure),
                };
                goal.buckets.insert(bucket.id, figures);
            }
        }
        goals.push(goal);
    }
    db.write(|w| {
        goals.iter().try_for_each(|g| w.save_goal_set(g))?;
        w.set_rent_now(Some(Money::new(dec("6000"), Currency::CAD)))
    })?;

    // The projection's fields.
    let plan_year = (year - 8).to_string();
    let projection = [
        ("projection_target", "1500000"),
        ("projection_saving", "40000"),
        ("projection_growth", "0.06"),
        ("projection_plan_year", plan_year.as_str()),
        ("projection_plan_amount", "100000"),
        ("projection_plan_saving", "30000"),
        ("projection_plan_growth", "0.06"),
        ("projection_birth_year", "1990"),
    ];
    db.write(|w| projection.iter().try_for_each(|(k, v)| w.set_setting(k, v)))?;

    // Retirement levels and sources (spec 031).
    let placed = [
        (
            "Stocks",
            "investment",
            "4",
            "2",
            vec!["Income stocks", "Growth stocks"],
        ),
        (
            "Savings",
            "investment",
            "4",
            "3",
            vec!["Bonds", "Emergency fund"],
        ),
        ("Property fund", "real_estate", "5", "3", vec!["House fund"]),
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
    for (name, kind, total, cash, buckets) in placed {
        file.push_str(&format!(
            "[[source]]\nname = \"{name}\"\nkind = \"{kind}\"\ntotal_rate = \"{total}\"\ncash_rate = \"{cash}\"\nbuckets = {buckets:?}\n"
        ));
    }
    let retirement = crate::retirement::read_file(db, &file)?;
    db.write(|w| w.replace_retirement(&retirement))?;

    // A made-up series beside net worth (spec 033).
    let points = dates
        .iter()
        .step_by(2)
        .zip(1i64..)
        .map(|(date, n)| Point {
            id: SeriesPointId::new(),
            date: *date,
            value: Money::new(Decimal::from(360_000 + 14_000 * n), Currency::CAD),
        })
        .collect();
    let baseline = Series {
        id: SeriesId::new(),
        name: "Baseline".to_string(),
        points,
    };
    db.write(|w| w.save_series(&baseline))?;

    let lines = [
        ("Equities", dec("0.55")),
        ("Fixed income", dec("0.10")),
        ("Real estate", dec("0.25")),
        ("Cash", dec("0.10")),
        ("Canadian equity", dec("0.40")),
        ("US equity", dec("0.40")),
        ("International equity", dec("0.20")),
    ]
    .into_iter()
    .map(|(name, s)| Ok(TargetLine::new(class(&classes, name), Share::new(s)?)))
    .collect::<Result<Vec<_>>>()?;
    db.write(|w| w.save_target_set(&TargetSet::new(dates[0], lines)))?;
    Ok(())
}

//! The sample database (spec 020): made-up accounts, two years of month-end
//! check-ins, holdings and targets, so the app can be tried without touching
//! real data. Everything goes through the normal write path.

use std::path::Path;

use chrono::{Datelike, Duration, NaiveDate};
use rust_decimal::Decimal;

use crate::db::Db;
use crate::error::Result;
use crate::ids::{AssetClassId, SecurityId};
use crate::model::*;
use crate::money::{Currency, Money, Ownership};
use crate::store::Queries;

/// A decimal number written as text.
fn dec(text: &str) -> Decimal {
    text.parse().unwrap_or_default()
}

/// How many month-end check-ins the sample holds.
pub const SAMPLE_MONTHS: u32 = 24;

/// The synced setting that marks a database as the made-up sample.
const MARKER: &str = "sample_data";

/// Whether `db` is a sample database made by [`create_at`].
pub fn is_sample(db: &Db) -> bool {
    matches!(db.setting(MARKER), Ok(Some(v)) if v == "true")
}

/// Whether the file at `path` is a sample database, read without changing it
/// (no migration, no journal change).
fn file_is_sample(path: &Path) -> bool {
    let Ok(conn) =
        rusqlite::Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
    else {
        return false;
    };
    conn.query_row(
        "SELECT value FROM settings WHERE key = ?1",
        [MARKER],
        |row| row.get::<_, String>(0),
    )
    .is_ok_and(|v| v == "true")
}

/// Builds a fresh sample database at `path`, filled with the made-up data.
/// A sample already there is replaced (that is how it is reset). Any other
/// file is left alone and refused, so a real database can't be overwritten by
/// mistake.
pub fn create_at(path: &Path, today: NaiveDate) -> Result<Db> {
    if path.exists() && !file_is_sample(path) {
        return Err(refuse(path));
    }
    for suffix in ["", "-wal", "-shm"] {
        let mut name = path.as_os_str().to_owned();
        name.push(suffix);
        let file = std::path::PathBuf::from(name);
        match std::fs::remove_file(&file) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(source) => {
                return Err(crate::error::Error::Io {
                    path: file.display().to_string(),
                    source,
                });
            }
        }
    }
    let mut db = Db::open(path)?;
    fill(&mut db, today)?;
    Ok(db)
}

fn refuse(path: &Path) -> crate::error::Error {
    crate::error::Error::invalid(
        "file",
        format!(
            "{} is already there and isn't sample data, so it was left alone",
            path.display()
        ),
    )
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
    // Marked first, so a build that fails part way is still known as a sample
    // and can be rebuilt.
    db.write(|w| w.set_setting(MARKER, "true"))?;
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

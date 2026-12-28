//! The USD to CAD rate shown in the sidebar (spec 032).

use chrono::NaiveDate;
use rust_decimal::Decimal;
use serde::Serialize;

use super::{ScreenError, ScreenResult};
use crate::db::Db;
use crate::fx::{self, RateSource};
use crate::money::Currency;
use crate::store::Queries;

/// The rate today's figures convert at, ready to show.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct TodayRate {
    /// 1 USD in CAD, to four places.
    pub rate: String,
    /// The rate's day, for example "Dec 18".
    pub day: String,
    /// Where it came from, for example "Bank of Canada".
    pub source: String,
    /// Whether it is dated today; if not, a newer one may be published.
    pub current: bool,
}

/// The Bank of Canada's answer for a day, not yet stored.
#[derive(Clone, Copy, Debug)]
pub struct BankRate {
    asked_for: NaiveDate,
    published: NaiveDate,
    rate: Decimal,
}

/// The latest USD to CAD rate on or before `today`, or `None` when none is
/// stored.
pub fn today_rate(db: &Db, today: NaiveDate) -> ScreenResult<Option<TodayRate>> {
    Ok(db
        .fx_rate_in_force(today, Currency::USD, Currency::CAD)?
        .map(|r| TodayRate {
            rate: format!("{:.4}", r.rate.round_dp(4)),
            day: r.date.format("%b %-d").to_string(),
            source: match r.source.label() {
                "typed by hand" => "Typed by you".to_string(),
                "imported" => "Imported".to_string(),
                label => label.to_string(),
            },
            current: r.date >= today,
        }))
}

/// Asks the Bank of Canada for the rate on `today`. Only the network, so the
/// app can run it without holding the database.
pub fn fetch_today_rate(source: &impl RateSource, today: NaiveDate) -> ScreenResult<BankRate> {
    let (published, rate) =
        fx::bank_rate_for(source, today).map_err(|e| ScreenError::general(e.to_string()))?;
    Ok(BankRate {
        asked_for: today,
        published,
        rate,
    })
}

/// Stores a fetched rate by spec 009's rules. True when it wrote one.
///
/// Nothing is stored when a snapshot is dated on or after the rate's day and
/// already has a rate: a past total never changes without being asked.
pub fn save_today_rate(db: &mut Db, fetched: BankRate) -> ScreenResult<bool> {
    let covered = db.checkins()?.iter().any(|c| c.date >= fetched.published);
    if covered
        && db
            .fx_rate_in_force(fetched.published, Currency::USD, Currency::CAD)?
            .is_some()
    {
        return Ok(false);
    }
    let stored = fx::store_bank_rate(db, fetched.asked_for, fetched.published, fetched.rate)?;
    Ok(matches!(
        stored.outcome,
        fx::FetchOutcome::Saved | fx::FetchOutcome::Updated
    ))
}

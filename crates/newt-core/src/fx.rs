//! FX rates fetched from the Bank of Canada (spec 009).
//!
//! The Bank publishes one USD to CAD rate per business day through its free
//! Valet API. [`fetch_usd_cad`] asks for the rate on a date (the latest
//! business day on or before it), stores it with source `bank_of_canada`
//! under the day it was published, and never replaces a rate that was typed by
//! hand or imported. The network sits behind [`RateSource`], so tests use a
//! saved sample instead.

use std::collections::BTreeSet;
use std::time::Duration;

use chrono::{Datelike, Days, NaiveDate};
use rust_decimal::Decimal;

use crate::db::Db;
use crate::error::{Error, Result};
use crate::model::{FxRate, FxSource};
use crate::money::Currency;
use crate::store::Queries;

/// Where the Valet API lives.
pub const VALET_BASE_URL: &str = "https://www.bankofcanada.ca/valet";

/// The Valet series for the daily USD to CAD rate (1 USD in CAD).
pub const USD_CAD_SERIES: &str = "FXUSDCAD";

/// The discontinued noon rate, used for dates before [`FIRST_PUBLISHED`].
pub const LEGACY_SERIES: &str = "IEXE0101";

/// The first day [`LEGACY_SERIES`] covers.
pub const LEGACY_FIRST_PUBLISHED: NaiveDate = match NaiveDate::from_ymd_opt(2007, 5, 1) {
    Some(date) => date,
    None => panic!("invalid date"),
};

/// The first day of [`USD_CAD_SERIES`].
pub const FIRST_PUBLISHED: NaiveDate = match NaiveDate::from_ymd_opt(2017, 1, 3) {
    Some(date) => date,
    None => panic!("invalid date"),
};

/// How many days before the date asked for are searched for a published
/// rate. Covers weekends and the longest run of holidays.
pub const LOOKBACK_DAYS: u64 = 14;

/// How long one request may take before it counts as unreachable.
const TIMEOUT: Duration = Duration::from_secs(15);

/// Why a rate couldn't be fetched. Every case means the same to the user:
/// type the rate instead. Nothing is saved when a fetch fails.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum FetchError {
    /// No connection, the name didn't resolve, or the request timed out.
    #[error("couldn't reach the Bank of Canada ({0}): type the rate instead")]
    Unreachable(String),

    /// The API answered with an error status.
    #[error("the Bank of Canada answered {status} ({message}): type the rate instead")]
    Refused { status: u16, message: String },

    /// The answer wasn't the JSON the API documents.
    #[error("the Bank of Canada's answer couldn't be read ({0}): type the rate instead")]
    Unreadable(String),

    /// No rate was published on or in the days before the date.
    #[error(
        "the Bank of Canada has no USD to CAD rate for the {LOOKBACK_DAYS} days up to {date} (its rates start on {LEGACY_FIRST_PUBLISHED}): type the rate instead"
    )]
    NotPublished { date: NaiveDate },
}

/// Somewhere to get Valet observations from: the Bank of Canada, or a saved
/// sample in tests.
pub trait RateSource {
    /// The raw JSON body of the observations for `series` from `start` to
    /// `end`, both included.
    fn observations(
        &self,
        series: &str,
        start: NaiveDate,
        end: NaiveDate,
    ) -> Result<String, FetchError>;
}

/// The Bank of Canada's Valet API over HTTPS.
#[derive(Debug, Clone)]
pub struct BankOfCanada {
    base_url: String,
    agent: ureq::Agent,
}

impl Default for BankOfCanada {
    fn default() -> Self {
        BankOfCanada::new()
    }
}

impl BankOfCanada {
    /// The real API at [`VALET_BASE_URL`].
    pub fn new() -> Self {
        BankOfCanada::with_base_url(VALET_BASE_URL)
    }

    /// The same API at another address (a server on the test machine, for
    /// example). `base_url` is everything before `/observations`.
    pub fn with_base_url(base_url: &str) -> Self {
        // The operating system's TLS and trusted certificates.
        let tls = ureq::tls::TlsConfig::builder()
            .provider(ureq::tls::TlsProvider::NativeTls)
            .root_certs(ureq::tls::RootCerts::PlatformVerifier)
            .build();
        let agent = ureq::Agent::config_builder()
            .tls_config(tls)
            .timeout_global(Some(TIMEOUT))
            .http_status_as_error(false)
            .user_agent(concat!("NeWT/", env!("CARGO_PKG_VERSION")))
            .build()
            .new_agent();
        BankOfCanada {
            base_url: base_url.trim_end_matches('/').to_string(),
            agent,
        }
    }
}

impl RateSource for BankOfCanada {
    fn observations(
        &self,
        series: &str,
        start: NaiveDate,
        end: NaiveDate,
    ) -> Result<String, FetchError> {
        let url = format!("{}/observations/{series}/json", self.base_url);
        let mut response = self
            .agent
            .get(&url)
            .query("start_date", start.to_string())
            .query("end_date", end.to_string())
            .call()
            .map_err(|e| FetchError::Unreachable(e.to_string()))?;
        let status = response.status().as_u16();
        let body = response
            .body_mut()
            .read_to_string()
            .map_err(|e| FetchError::Unreachable(e.to_string()))?;
        if !(200..300).contains(&status) {
            return Err(FetchError::Refused {
                status,
                message: error_message(&body),
            });
        }
        Ok(body)
    }
}

/// The `message` of a Valet error body, or a short reason when there is none.
fn error_message(body: &str) -> String {
    serde_json::from_str::<serde_json::Value>(body)
        .ok()
        .and_then(|v| v.get("message")?.as_str().map(str::to_string))
        .unwrap_or_else(|| "no reason given".to_string())
}

/// Reads a Valet observations body into `(date, rate)` pairs for `series`,
/// oldest first. Observations without a value for the series are skipped. A
/// date or number that can't be read, or a rate of 0 or less, rejects the
/// whole body.
pub fn parse_observations(
    body: &str,
    series: &str,
) -> Result<Vec<(NaiveDate, Decimal)>, FetchError> {
    let unreadable = |why: String| FetchError::Unreadable(why);
    let json: serde_json::Value =
        serde_json::from_str(body).map_err(|e| unreadable(e.to_string()))?;
    let observations = json
        .get("observations")
        .and_then(|o| o.as_array())
        .ok_or_else(|| unreadable("no observations list".to_string()))?;
    let mut rates = Vec::with_capacity(observations.len());
    for obs in observations {
        let date_text = obs
            .get("d")
            .and_then(|d| d.as_str())
            .ok_or_else(|| unreadable("an observation has no date".to_string()))?;
        let date = NaiveDate::parse_from_str(date_text, "%Y-%m-%d")
            .map_err(|_| unreadable(format!("\"{date_text}\" is not a date")))?;
        let Some(value) = obs.get(series).and_then(|s| s.get("v")) else {
            continue;
        };
        let text = value
            .as_str()
            .ok_or_else(|| unreadable(format!("the rate on {date} is not text")))?;
        if text.trim().is_empty() {
            continue;
        }
        let rate: Decimal = text
            .trim()
            .parse()
            .map_err(|_| unreadable(format!("\"{text}\" on {date} is not a number")))?;
        if rate <= Decimal::ZERO {
            return Err(unreadable(format!("the rate on {date} is not more than 0")));
        }
        rates.push((date, rate));
    }
    rates.sort_by_key(|(date, _)| *date);
    Ok(rates)
}

/// The Bank of Canada's USD to CAD rate in force on `date`: the latest
/// published on or before it. Returns the day it was published and the rate.
pub fn bank_rate_for(source: &impl RateSource, date: NaiveDate) -> Result<(NaiveDate, Decimal)> {
    let (series, first) = if date < FIRST_PUBLISHED {
        (LEGACY_SERIES, LEGACY_FIRST_PUBLISHED)
    } else {
        (USD_CAD_SERIES, FIRST_PUBLISHED)
    };
    if date < first {
        return Err(FetchError::NotPublished { date }.into());
    }
    let start = date
        .checked_sub_days(Days::new(LOOKBACK_DAYS))
        .unwrap_or(first)
        .max(first);
    let body = source.observations(series, start, date)?;
    parse_observations(&body, series)?
        .into_iter()
        .rfind(|(published, _)| *published <= date && *published >= start)
        .ok_or_else(|| FetchError::NotPublished { date }.into())
}

/// The first year with a daily rate for every month, so an average of it can
/// be taken ([`LEGACY_SERIES`] starts in May 2007).
pub const FIRST_AVERAGE_YEAR: i32 = 2008;

/// The average USD to CAD rate of `year` up to `today`, to four places, and
/// the last day it covers: the mean of the Bank's daily rates, which for a
/// finished year is its published annual average.
pub fn year_average(
    source: &impl RateSource,
    year: i32,
    today: NaiveDate,
) -> Result<(NaiveDate, Decimal)> {
    let none = || Error::from(FetchError::NotPublished { date: today });
    let start = NaiveDate::from_ymd_opt(year, 1, 1).ok_or_else(none)?;
    let end = NaiveDate::from_ymd_opt(year, 12, 31)
        .ok_or_else(none)?
        .min(today);
    if year < FIRST_AVERAGE_YEAR || end < start {
        return Err(none());
    }
    let series = if start.year() < FIRST_PUBLISHED.year() {
        LEGACY_SERIES
    } else {
        USD_CAD_SERIES
    };
    let body = source.observations(series, start, end)?;
    let rates: Vec<(NaiveDate, Decimal)> = parse_observations(&body, series)?
        .into_iter()
        .filter(|(date, _)| (start..=end).contains(date))
        .collect();
    let through = rates.last().ok_or_else(none)?.0;
    let sum: Decimal = rates.iter().map(|(_, rate)| rate).sum();
    Ok((through, (sum / Decimal::from(rates.len())).round_dp(4)))
}

/// The check-in and entry dates with no USD to CAD rate from the
/// [`LOOKBACK_DAYS`] up to them: none at all, or only one carried forward
/// from long before.
pub fn dates_without_rate(q: &impl Queries) -> Result<BTreeSet<NaiveDate>> {
    let mut dates: BTreeSet<NaiveDate> = q.checkins()?.into_iter().map(|c| c.date).collect();
    dates.extend(q.entries()?.into_iter().map(|e| e.date));
    let mut missing = BTreeSet::new();
    for date in dates {
        let recent = q
            .fx_rate_in_force(date, Currency::USD, Currency::CAD)?
            .is_some_and(|r| (date - r.date).num_days() <= LOOKBACK_DAYS as i64);
        if !recent {
            missing.insert(date);
        }
    }
    Ok(missing)
}

/// Saves Bank of Canada rates, each under the day it was published, in one
/// write. A rate already stored for a day is kept. Returns how many were saved.
pub fn save_bank_rates(db: &mut Db, rates: &[(NaiveDate, Decimal)]) -> Result<usize> {
    db.write(|w| {
        let mut saved = 0;
        for &(published, rate) in rates {
            if w.fx_rate_on(published, Currency::USD, Currency::CAD)?
                .is_none()
            {
                w.save_fx_rate(&FxRate::new(
                    published,
                    Currency::USD,
                    Currency::CAD,
                    rate,
                    FxSource::BankOfCanada,
                ))?;
                saved += 1;
            }
        }
        Ok(saved)
    })
}

/// What [`fetch_usd_cad`] did with the fetched rate.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FetchOutcome {
    /// No rate was stored for that day; the fetched one was saved.
    Saved,
    /// The same Bank of Canada rate was already stored; nothing was written.
    Unchanged,
    /// A different Bank of Canada rate was stored for that day (the Bank
    /// revised it); it was updated, keeping its ID.
    Updated,
    /// A rate typed by hand or imported is stored for that day; it was kept
    /// and nothing was written.
    KeptExisting,
}

/// The result of [`fetch_usd_cad`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fetched {
    /// The date the rate was asked for.
    pub asked_for: NaiveDate,
    /// The rate now stored for the day the Bank published its rate, with its
    /// date and source. With [`FetchOutcome::KeptExisting`] this is the rate
    /// that was kept, not the Bank's.
    pub stored: FxRate,
    /// The Bank of Canada's rate, whatever the outcome.
    pub bank_rate: Decimal,
    /// The rate `asked_for` actually uses after the fetch (see
    /// [`Queries::fx_rate_in_force`]). Usually `stored`, but a rate typed by
    /// hand or imported between the publication day and `asked_for` wins.
    pub in_force: FxRate,
    pub outcome: FetchOutcome,
}

/// Fetches the USD to CAD rate for `date` and stores it under the day it was
/// published, with source `bank_of_canada`. A rate typed by hand or imported
/// for that day is kept. Nothing is saved when the fetch fails.
pub fn fetch_usd_cad(db: &mut Db, source: &impl RateSource, date: NaiveDate) -> Result<Fetched> {
    let (published, bank_rate) = bank_rate_for(source, date)?;
    store_bank_rate(db, date, published, bank_rate)
}

/// Stores a Bank of Canada rate fetched for `date` and published on
/// `published`, following the same rules as [`fetch_usd_cad`]. Split out so a
/// caller can fetch without holding the database (the app fetches on a
/// background thread, spec 010).
pub fn store_bank_rate(
    db: &mut Db,
    date: NaiveDate,
    published: NaiveDate,
    bank_rate: Decimal,
) -> Result<Fetched> {
    if published > date {
        return Err(Error::invalid(
            "date",
            "a rate published after the date asked for can't be used",
        ));
    }
    let fetched = FxRate::new(
        published,
        Currency::USD,
        Currency::CAD,
        bank_rate,
        FxSource::BankOfCanada,
    );
    db.write(|w| {
        let existing = w.fx_rate_on(published, Currency::USD, Currency::CAD)?;
        let (stored, outcome) = match existing {
            None => {
                w.save_fx_rate(&fetched)?;
                (fetched.clone(), FetchOutcome::Saved)
            }
            Some(old) if old.source != FxSource::BankOfCanada => (old, FetchOutcome::KeptExisting),
            Some(old) if old.rate == bank_rate => (old, FetchOutcome::Unchanged),
            Some(old) => {
                let id = w.save_fx_rate(&fetched)?;
                let mut new = fetched.clone();
                new.id = id;
                debug_assert_eq!(id, old.id);
                (new, FetchOutcome::Updated)
            }
        };
        let in_force = w
            .fx_rate_in_force(date, Currency::USD, Currency::CAD)?
            .unwrap_or_else(|| stored.clone());
        Ok(Fetched {
            asked_for: date,
            stored,
            bank_rate,
            in_force,
            outcome,
        })
    })
}

impl From<FetchError> for Error {
    fn from(e: FetchError) -> Self {
        Error::Fetch(e)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(text: &str) -> NaiveDate {
        NaiveDate::parse_from_str(text, "%Y-%m-%d").unwrap()
    }

    #[test]
    fn first_published_is_the_series_start() {
        assert_eq!(FIRST_PUBLISHED, d("2017-01-03"));
    }

    #[test]
    fn parses_rates_as_exact_decimals() {
        let body = r#"{"observations":[
            {"d":"2026-12-18","FXUSDCAD":{"v":"1.3750"}},
            {"d":"2026-12-17","FXUSDCAD":{"v":"1.3700"}}]}"#;
        let rates = parse_observations(body, "FXUSDCAD").unwrap();
        assert_eq!(
            rates,
            vec![
                (d("2026-12-17"), Decimal::new(13700, 4)),
                (d("2026-12-18"), Decimal::new(13750, 4)),
            ]
        );
    }

    #[test]
    fn skips_observations_without_a_value() {
        let body = r#"{"observations":[
            {"d":"2026-12-17"},
            {"d":"2026-12-18","FXUSDCAD":{"v":""}},
            {"d":"2026-12-19","FXUSDCAD":{"v":"1.4"}}]}"#;
        let rates = parse_observations(body, "FXUSDCAD").unwrap();
        assert_eq!(rates, vec![(d("2026-12-19"), Decimal::new(14, 1))]);
    }

    #[test]
    fn rejects_bad_bodies_whole() {
        for body in [
            "not json",
            r#"{"nothing":[]}"#,
            r#"{"observations":[{"FXUSDCAD":{"v":"1.3"}}]}"#,
            r#"{"observations":[{"d":"18/12/2026","FXUSDCAD":{"v":"1.3"}}]}"#,
            r#"{"observations":[{"d":"2026-12-18","FXUSDCAD":{"v":"abc"}}]}"#,
            r#"{"observations":[{"d":"2026-12-18","FXUSDCAD":{"v":1.3}}]}"#,
            r#"{"observations":[{"d":"2026-12-17","FXUSDCAD":{"v":"1.3"}},{"d":"2026-12-18","FXUSDCAD":{"v":"0"}}]}"#,
            r#"{"observations":[{"d":"2026-12-18","FXUSDCAD":{"v":"-1.3"}}]}"#,
        ] {
            assert!(
                matches!(
                    parse_observations(body, "FXUSDCAD"),
                    Err(FetchError::Unreadable(_))
                ),
                "{body}"
            );
        }
    }

    #[test]
    fn error_message_reads_the_valet_message() {
        assert_eq!(
            error_message(r#"{"message":"Series FXUSDXXX not found.","docs":"x"}"#),
            "Series FXUSDXXX not found."
        );
        assert_eq!(error_message("<html>"), "no reason given");
    }
}

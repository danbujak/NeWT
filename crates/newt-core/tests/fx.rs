//! Core integration tests for fetching FX rates from the Bank of Canada
//! (spec 009). No test uses the internet: most use a fake source that serves
//! a saved sample, and the HTTP tests run a small server on this machine.

use std::cell::RefCell;
use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::thread;

use chrono::NaiveDate;
use newt_core::fx::{
    BankOfCanada, FetchError, FetchOutcome, RateSource, USD_CAD_SERIES, dates_without_rate,
    fetch_usd_cad, parse_observations, save_bank_rates,
};
use newt_core::model::*;
use newt_core::{Currency, Db, Error, Ledger, Money, Queries};
use rust_decimal::{Decimal, dec};

/// A saved response in the Valet API's format, with made-up rates for
/// 2026-12-17 to 2026-12-31. 2026-12-25 and 2026-12-28 (Boxing Day, moved to
/// the Monday) are holidays with no rate.
const SAMPLE: &str = include_str!("data/valet-fxusdcad.json");

fn date(text: &str) -> NaiveDate {
    text.parse().expect("test dates are valid")
}

/// Serves the sample like the API does: only observations from `start` to
/// `end`. Records each window asked for.
struct Sample {
    body: Result<String, FetchError>,
    asked: RefCell<Vec<(NaiveDate, NaiveDate)>>,
}

impl Sample {
    fn new() -> Self {
        Sample::answering(Ok(SAMPLE.to_string()))
    }

    fn answering(body: Result<String, FetchError>) -> Self {
        Sample {
            body,
            asked: RefCell::new(Vec::new()),
        }
    }
}

impl RateSource for Sample {
    fn observations(
        &self,
        series: &str,
        start: NaiveDate,
        end: NaiveDate,
    ) -> Result<String, FetchError> {
        assert_eq!(series, USD_CAD_SERIES);
        self.asked.borrow_mut().push((start, end));
        let body = self.body.clone()?;
        let mut json: serde_json::Value = match serde_json::from_str(&body) {
            Ok(json) => json,
            Err(_) => return Ok(body),
        };
        if let Some(list) = json["observations"].as_array_mut() {
            list.retain(|o| {
                let d = date(o["d"].as_str().unwrap());
                d >= start && d <= end
            });
        }
        Ok(json.to_string())
    }
}

fn usd_cad_rates(db: &Db) -> Vec<FxRate> {
    db.fx_rates()
        .unwrap()
        .into_iter()
        .filter(|r| r.from == Currency::USD && r.to == Currency::CAD)
        .collect()
}

#[test]
fn the_sample_parses_into_exact_rates() {
    let rates = parse_observations(SAMPLE, USD_CAD_SERIES).unwrap();
    assert_eq!(rates.len(), 9);
    assert_eq!(rates[0], (date("2026-12-17"), dec!(1.3700)));
    assert_eq!(rates[8], (date("2026-12-31"), dec!(1.3800)));
}

#[test]
fn a_business_day_gets_its_own_rate() {
    let mut db = Db::open_in_memory().unwrap();
    let source = Sample::new();
    let fetched = fetch_usd_cad(&mut db, &source, date("2026-12-22")).unwrap();
    assert_eq!(fetched.outcome, FetchOutcome::Saved);
    assert_eq!(fetched.asked_for, date("2026-12-22"));
    assert_eq!(fetched.stored.date, date("2026-12-22"));
    assert_eq!(fetched.stored.rate, dec!(1.3680));
    assert_eq!(fetched.stored.source, FxSource::BankOfCanada);
    assert_eq!(
        *source.asked.borrow(),
        vec![(date("2026-12-08"), date("2026-12-22"))]
    );
}

#[test]
fn weekends_and_holidays_get_the_previous_business_day() {
    for (asked, published, rate) in [
        ("2026-12-19", "2026-12-18", dec!(1.3750)), // Saturday
        ("2026-12-20", "2026-12-18", dec!(1.3750)), // Sunday
        ("2026-12-25", "2026-12-24", dec!(1.3710)), // Christmas
        ("2026-12-28", "2026-12-24", dec!(1.3710)), // Boxing Day, observed
    ] {
        let mut db = Db::open_in_memory().unwrap();
        let fetched = fetch_usd_cad(&mut db, &Sample::new(), date(asked)).unwrap();
        assert_eq!(fetched.stored.date, date(published), "{asked}");
        assert_eq!(fetched.stored.rate, rate, "{asked}");
        // Stored under the day it was published, found for the day asked for.
        let rates = usd_cad_rates(&db);
        assert_eq!(rates.len(), 1);
        assert_eq!(rates[0].date, date(published));
        let in_force = db
            .fx_rate_in_force(date(asked), Currency::USD, Currency::CAD)
            .unwrap()
            .unwrap();
        assert_eq!(in_force, rates[0]);
    }
}

#[test]
fn dates_before_the_series_starts_send_no_request() {
    let mut db = Db::open_in_memory().unwrap();
    let source = Sample::new();
    let err = fetch_usd_cad(&mut db, &source, date("2006-06-30")).unwrap_err();
    assert!(matches!(
        err,
        Error::Fetch(FetchError::NotPublished { date: d }) if d == date("2006-06-30")
    ));
    assert!(err.to_string().contains("2007-05-01"), "{err}");
    assert!(source.asked.borrow().is_empty());
    // The first days of the series never ask for anything earlier.
    let source = Sample::new();
    let _ = fetch_usd_cad(&mut db, &source, date("2017-01-05"));
    assert_eq!(
        *source.asked.borrow(),
        vec![(date("2017-01-03"), date("2017-01-05"))]
    );
}

#[test]
fn a_window_with_no_rates_is_not_published() {
    let mut db = Db::open_in_memory().unwrap();
    let err = fetch_usd_cad(&mut db, &Sample::new(), date("2026-12-01")).unwrap_err();
    assert!(matches!(err, Error::Fetch(FetchError::NotPublished { .. })));
    assert!(err.to_string().contains("type the rate"), "{err}");
}

#[test]
fn failed_fetches_save_nothing() {
    for failure in [
        Err(FetchError::Unreachable("offline".into())),
        Err(FetchError::Refused {
            status: 500,
            message: "down".into(),
        }),
        Ok("<html>maintenance</html>".to_string()),
    ] {
        let mut db = Db::open_in_memory().unwrap();
        let changes = db.changes().unwrap().len();
        let err =
            fetch_usd_cad(&mut db, &Sample::answering(failure), date("2026-12-22")).unwrap_err();
        assert!(matches!(err, Error::Fetch(_)), "{err}");
        assert!(err.to_string().ends_with("type the rate instead"), "{err}");
        assert!(usd_cad_rates(&db).is_empty());
        assert_eq!(db.changes().unwrap().len(), changes);
    }
}

#[test]
fn fetching_the_same_rate_twice_writes_once() {
    let mut db = Db::open_in_memory().unwrap();
    let changes = db.changes().unwrap().len();
    let first = fetch_usd_cad(&mut db, &Sample::new(), date("2026-12-20")).unwrap();
    let second = fetch_usd_cad(&mut db, &Sample::new(), date("2026-12-19")).unwrap();
    assert_eq!(second.outcome, FetchOutcome::Unchanged);
    assert_eq!(second.stored, first.stored);
    assert_eq!(usd_cad_rates(&db).len(), 1);
    assert_eq!(db.changes().unwrap().len(), changes + 1);
}

#[test]
fn a_revised_bank_rate_updates_the_row_and_keeps_its_id() {
    let mut db = Db::open_in_memory().unwrap();
    let first = fetch_usd_cad(&mut db, &Sample::new(), date("2026-12-18")).unwrap();
    let revised = SAMPLE.replace("1.3750", "1.3755");
    let second =
        fetch_usd_cad(&mut db, &Sample::answering(Ok(revised)), date("2026-12-18")).unwrap();
    assert_eq!(second.outcome, FetchOutcome::Updated);
    assert_eq!(second.stored.id, first.stored.id);
    let rates = usd_cad_rates(&db);
    assert_eq!(rates.len(), 1);
    assert_eq!(rates[0].rate, dec!(1.3755));
    assert_eq!(rates[0].id, first.stored.id);
}

#[test]
fn a_rate_typed_by_hand_or_imported_is_kept() {
    for source in [FxSource::Manual, FxSource::Import] {
        let mut db = Db::open_in_memory().unwrap();
        let own = FxRate::new(
            date("2026-12-18"),
            Currency::USD,
            Currency::CAD,
            dec!(1.38),
            source,
        );
        db.write(|w| w.save_fx_rate(&own)).unwrap();
        let changes = db.changes().unwrap().len();
        let fetched = fetch_usd_cad(&mut db, &Sample::new(), date("2026-12-20")).unwrap();
        assert_eq!(fetched.outcome, FetchOutcome::KeptExisting);
        assert_eq!(fetched.stored, own);
        assert_eq!(fetched.bank_rate, dec!(1.3750));
        assert_eq!(usd_cad_rates(&db), vec![own]);
        assert_eq!(db.changes().unwrap().len(), changes);
    }
}

#[test]
fn a_manual_override_is_tagged_and_used_for_net_worth() {
    let mut db = Db::open_in_memory().unwrap();
    let vehicle = db
        .account_types()
        .unwrap()
        .into_iter()
        .find(|t| t.name == "Vehicle")
        .unwrap();
    let account = Account::new("Example Car", vehicle.id, Currency::USD);
    db.write(|w| w.create_account(&account)).unwrap();
    let entry = Entry::new(
        &account,
        date("2026-12-01"),
        vec![EntryPart::new(
            PartKind::Other,
            Money::new(dec!(10000), Currency::USD),
        )],
    );
    db.write(|w| w.save_entry(&entry)).unwrap();

    // The Bank's Friday rate, then a rate typed by hand for the Sunday.
    fetch_usd_cad(&mut db, &Sample::new(), date("2026-12-20")).unwrap();
    let manual = FxRate::new(
        date("2026-12-20"),
        Currency::USD,
        Currency::CAD,
        dec!(1.40),
        FxSource::Manual,
    );
    db.write(|w| w.save_fx_rate(&manual)).unwrap();

    let in_force = |d: &str| {
        db.fx_rate_in_force(date(d), Currency::USD, Currency::CAD)
            .unwrap()
    };
    assert_eq!(in_force("2026-12-20"), Some(manual.clone()));
    let saturday = in_force("2026-12-19").unwrap();
    assert_eq!(
        (saturday.date, saturday.source),
        (date("2026-12-18"), FxSource::BankOfCanada)
    );
    assert_eq!(in_force("2026-12-17"), None);

    let ledger = Ledger::load(&db).unwrap();
    let sunday = ledger.net_worth(date("2026-12-20"), Currency::CAD).unwrap();
    assert_eq!(sunday.net_worth, Money::new(dec!(14000), Currency::CAD));
    let saturday = ledger.net_worth(date("2026-12-19"), Currency::CAD).unwrap();
    assert_eq!(saturday.net_worth, Money::new(dec!(13750), Currency::CAD));
}

#[test]
fn rate_in_force_ignores_deleted_rates_and_other_pairs() {
    let mut db = Db::open_in_memory().unwrap();
    let older = FxRate::new(
        date("2026-12-01"),
        Currency::USD,
        Currency::CAD,
        dec!(1.35),
        FxSource::Manual,
    );
    let newer = FxRate::new(
        date("2026-12-10"),
        Currency::USD,
        Currency::CAD,
        dec!(1.36),
        FxSource::Manual,
    );
    let opposite = FxRate::new(
        date("2026-12-15"),
        Currency::CAD,
        Currency::USD,
        dec!(0.7),
        FxSource::Manual,
    );
    db.write(|w| {
        w.save_fx_rate(&older)?;
        w.save_fx_rate(&newer)?;
        w.save_fx_rate(&opposite)
    })
    .unwrap();
    db.write(|w| w.delete_fx_rate(newer.id)).unwrap();
    let found = db
        .fx_rate_in_force(date("2026-12-20"), Currency::USD, Currency::CAD)
        .unwrap();
    assert_eq!(found, Some(older));
}

// ---------------------------------------------------------------------------
// The real HTTP client, against a server on this machine.

/// Answers one request with `status` and `body`, and returns the request
/// line it received.
fn serve_once(status: &'static str, body: String) -> (String, thread::JoinHandle<String>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/valet", listener.local_addr().unwrap());
    let handle = thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut reader = BufReader::new(stream.try_clone().unwrap());
        let mut request_line = String::new();
        reader.read_line(&mut request_line).unwrap();
        loop {
            let mut header = String::new();
            reader.read_line(&mut header).unwrap();
            if header == "\r\n" || header.is_empty() {
                break;
            }
        }
        write!(
            stream,
            "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        )
        .unwrap();
        request_line.trim_end().to_string()
    });
    (url, handle)
}

#[test]
fn the_http_client_fetches_from_a_server() {
    let (url, server) = serve_once("200 OK", SAMPLE.to_string());
    let mut db = Db::open_in_memory().unwrap();
    let fetched = fetch_usd_cad(
        &mut db,
        &BankOfCanada::with_base_url(&url),
        date("2026-12-31"),
    )
    .unwrap();
    assert_eq!(fetched.stored.rate, dec!(1.3800));
    assert_eq!(
        server.join().unwrap(),
        "GET /valet/observations/FXUSDCAD/json?start_date=2026-12-17&end_date=2026-12-31 HTTP/1.1"
    );
}

#[test]
fn the_http_client_reports_an_error_status() {
    let (url, server) = serve_once(
        "404 Not Found",
        r#"{"message":"Series FXUSDCAD not found.","docs":"https://www.bankofcanada.ca/valet/docs"}"#
            .to_string(),
    );
    let err = BankOfCanada::with_base_url(&url)
        .observations(USD_CAD_SERIES, date("2026-12-17"), date("2026-12-31"))
        .unwrap_err();
    assert_eq!(
        err,
        FetchError::Refused {
            status: 404,
            message: "Series FXUSDCAD not found.".into()
        }
    );
    server.join().unwrap();
}

#[test]
fn the_http_client_reports_no_server_as_unreachable() {
    // Take a free port, then close it so nothing is listening there.
    let port = TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let err = BankOfCanada::with_base_url(&format!("http://127.0.0.1:{port}/valet"))
        .observations(USD_CAD_SERIES, date("2026-12-17"), date("2026-12-31"))
        .unwrap_err();
    assert!(matches!(err, FetchError::Unreachable(_)), "{err:?}");
}

#[test]
fn the_rate_in_force_is_reported_when_a_later_one_wins() {
    let mut db = Db::open_in_memory().unwrap();
    let manual = FxRate::new(
        date("2026-12-20"),
        Currency::USD,
        Currency::CAD,
        dec!(1.40),
        FxSource::Manual,
    );
    db.write(|w| w.save_fx_rate(&manual)).unwrap();
    let fetched = fetch_usd_cad(&mut db, &Sample::new(), date("2026-12-20")).unwrap();
    assert_eq!(fetched.outcome, FetchOutcome::Saved);
    assert_eq!(fetched.stored.date, date("2026-12-18"));
    assert_eq!(fetched.in_force, manual);
    // Without a later rate, the stored rate is the one in force.
    let fetched = fetch_usd_cad(&mut db, &Sample::new(), date("2026-12-19")).unwrap();
    assert_eq!(fetched.in_force, fetched.stored);
}

#[test]
fn observations_after_the_date_are_ignored() {
    // A server shouldn't send them, but if one does, they aren't used.
    let mut db = Db::open_in_memory().unwrap();
    let unfiltered = Sample::answering(Ok(SAMPLE.to_string()));
    struct Unfiltered(Sample);
    impl RateSource for Unfiltered {
        fn observations(&self, _: &str, _: NaiveDate, _: NaiveDate) -> Result<String, FetchError> {
            self.0.body.clone()
        }
    }
    let fetched = fetch_usd_cad(&mut db, &Unfiltered(unfiltered), date("2026-12-20")).unwrap();
    assert_eq!(fetched.stored.date, date("2026-12-18"));
    assert_eq!(fetched.stored.rate, dec!(1.3750));
}

#[test]
fn rates_are_never_floats() {
    // Decimals keep every digit the Bank publishes.
    let body = r#"{"observations":[{"d":"2026-12-18","FXUSDCAD":{"v":"1.37501234"}}]}"#;
    let rates = parse_observations(body, USD_CAD_SERIES).unwrap();
    assert_eq!(rates[0].1, Decimal::new(137501234, 8));
}

/// Answers for the legacy noon series only.
struct Legacy;

impl RateSource for Legacy {
    fn observations(
        &self,
        series: &str,
        _start: NaiveDate,
        _end: NaiveDate,
    ) -> Result<String, FetchError> {
        assert_eq!(series, "IEXE0101");
        Ok(r#"{"observations":[{"d":"2015-03-31","IEXE0101":{"v":"1.2000"}}]}"#.to_string())
    }
}

#[test]
fn dates_before_2017_use_the_noon_rate() {
    let mut db = Db::open_in_memory().unwrap();
    let fetched = fetch_usd_cad(&mut db, &Legacy, date("2015-04-01")).unwrap();
    assert_eq!(fetched.stored.date, date("2015-03-31"));
    assert_eq!(fetched.stored.rate, dec!(1.2000));
}

#[test]
fn dates_with_no_recent_rate_are_missing_and_stored_rates_are_kept() {
    let mut db = Db::open_in_memory().unwrap();
    for day in ["2015-04-01", "2026-01-01"] {
        let checkin = Checkin::new(date(day));
        db.write(|w| w.create_checkin(&checkin)).unwrap();
    }
    assert_eq!(dates_without_rate(&db).unwrap().len(), 2);
    let rates = [(date("2015-03-31"), dec!(1.2))];
    assert_eq!(save_bank_rates(&mut db, &rates).unwrap(), 1);
    assert_eq!(save_bank_rates(&mut db, &rates).unwrap(), 0);
    // The 2015 rate doesn't stand in for 2026.
    let missing = dates_without_rate(&db).unwrap();
    assert_eq!(
        missing.into_iter().collect::<Vec<_>>(),
        [date("2026-01-01")]
    );
}

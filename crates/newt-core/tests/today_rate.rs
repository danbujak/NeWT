//! The sidebar's rate (spec 032).

use chrono::NaiveDate;
use newt_core::Db;
use newt_core::fx::{FetchError, RateSource};
use newt_core::model::Checkin;
use newt_core::screens::{fetch_today_rate, save_manual_rate, save_today_rate, today_rate};

struct Bank(&'static str);

impl RateSource for Bank {
    fn observations(&self, _: &str, _: NaiveDate, _: NaiveDate) -> Result<String, FetchError> {
        Ok(self.0.to_string())
    }
}

const FRIDAY: &str = r#"{"observations":[{"d":"2026-12-18","FXUSDCAD":{"v":"1.375"}}]}"#;

fn d(text: &str) -> NaiveDate {
    NaiveDate::parse_from_str(text, "%Y-%m-%d").unwrap()
}

#[test]
fn a_fetched_rate_is_shown_with_its_day_and_source() {
    let mut db = Db::open_in_memory().unwrap();
    let today = d("2026-12-20");
    assert_eq!(today_rate(&db, today).unwrap(), None);

    let fetched = fetch_today_rate(&Bank(FRIDAY), today).unwrap();
    assert!(save_today_rate(&mut db, fetched).unwrap());
    // The same answer again writes nothing.
    assert!(!save_today_rate(&mut db, fetched).unwrap());

    let shown = today_rate(&db, today).unwrap().unwrap();
    assert_eq!(shown.rate, "1.3750");
    assert_eq!(shown.day, "Dec 18");
    assert_eq!(shown.source, "Bank of Canada");
    assert!(!shown.current);
}

#[test]
fn a_rate_typed_for_today_is_kept() {
    let mut db = Db::open_in_memory().unwrap();
    let today = d("2026-12-18");
    save_manual_rate(&mut db, "2026-12-18", "1.4").unwrap();

    let fetched = fetch_today_rate(&Bank(FRIDAY), today).unwrap();
    assert!(!save_today_rate(&mut db, fetched).unwrap());

    let shown = today_rate(&db, today).unwrap().unwrap();
    assert_eq!(
        (shown.rate.as_str(), shown.source.as_str()),
        ("1.4000", "Typed by you")
    );
    assert!(shown.current);
}

#[test]
fn a_recorded_snapshot_keeps_its_rate() {
    let mut db = Db::open_in_memory().unwrap();
    save_manual_rate(&mut db, "2026-12-17", "1.4").unwrap();
    db.write(|w| w.create_checkin(&Checkin::new(d("2026-12-18"))))
        .unwrap();

    let today = d("2026-12-20");
    let fetched = fetch_today_rate(&Bank(FRIDAY), today).unwrap();
    assert!(!save_today_rate(&mut db, fetched).unwrap());
    assert_eq!(today_rate(&db, today).unwrap().unwrap().rate, "1.4000");
}

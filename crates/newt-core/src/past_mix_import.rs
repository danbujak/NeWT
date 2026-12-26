//! Bringing the past asset mix in from a file (spec 040, "Bringing the mix
//! in"). [`plan_past_mix`] reads the file against the database and writes
//! nothing; [`Writer::replace_past_mix`](crate::Writer::replace_past_mix) saves
//! what it read.

use std::collections::BTreeMap;

use chrono::NaiveDate;
use rust_decimal::Decimal;
use serde::Deserialize;

use crate::db::Db;
use crate::error::{Error, Result};
use crate::goals::in_range;
use crate::money::parse_decimal;
use crate::past_mix::{PastMixPeriod, check_periods, past_mix};
use crate::store::Queries;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    #[serde(default, rename = "period")]
    periods: Vec<FilePeriod>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FilePeriod {
    from: String,
    to: String,
    /// Percent of net worth by class name, as text.
    shares: BTreeMap<String, String>,
}

/// What an import would do.
#[derive(Clone, Debug)]
pub struct PastMixPlan {
    /// The file's ranges, oldest first.
    pub periods: Vec<PastMixPeriod>,
    /// How many ranges are stored now.
    pub stored: usize,
    /// Whether the stored ranges already say what the file says.
    pub unchanged: bool,
}

fn bad(message: impl Into<String>) -> Error {
    Error::Import(format!("the past mix file: {}", message.into()))
}

fn date(text: &str) -> Result<NaiveDate> {
    text.trim()
        .parse()
        .map_err(|_| bad(format!("\"{text}\" is not a date (YYYY-MM-DD)")))
}

/// Reads `text` against the database, writing nothing.
pub fn plan_past_mix(db: &Db, text: &str) -> Result<PastMixPlan> {
    let file: File = toml::from_str(text).map_err(|e| bad(e.to_string()))?;
    let classes = db.asset_classes()?;
    let mut periods = Vec::new();
    for entry in file.periods {
        let (from, to) = (date(&entry.from)?, date(&entry.to)?);
        let mut shares = Vec::new();
        for (name, percent) in entry.shares {
            let wanted = name.trim().to_lowercase();
            let class = classes
                .iter()
                .find(|c| c.name.to_lowercase() == wanted)
                .ok_or_else(|| bad(format!("there is no asset class called {name}")))?;
            let percent = parse_decimal("share", percent.trim())
                .ok()
                .filter(|p| in_range(*p))
                .ok_or_else(|| bad(format!("{from} {name}: \"{percent}\" is not a percent")))?;
            shares.push((class.id, (percent / Decimal::ONE_HUNDRED).normalize()));
        }
        shares.sort();
        periods.push(PastMixPeriod { from, to, shares });
    }
    periods.sort_by_key(|p| (p.from, p.to));
    check_periods(&periods, &classes).map_err(bad)?;
    let mut now = past_mix(db)?;
    for p in &mut now {
        for (_, share) in &mut p.shares {
            *share = share.normalize();
        }
    }
    Ok(PastMixPlan {
        stored: now.len(),
        unchanged: now == periods,
        periods,
    })
}

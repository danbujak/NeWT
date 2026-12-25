//! Bringing over goal figures from a file (spec 029, "Past figures from the
//! spreadsheet"). [`plan_goals`] reads the file against the database and says
//! what would change; [`Writer::import_goals`] saves that plan.
//!
//! Buckets are matched by name, ignoring case. One that isn't there is
//! reported, and created only when the caller asks for that, so a spelling
//! that differs can't quietly make a second bucket.

use std::collections::{BTreeMap, BTreeSet};

use chrono::NaiveDate;
use rust_decimal::Decimal;
use serde::Deserialize;

use crate::db::{Db, Writer};
use crate::error::{Error, Result};
use crate::goals::{
    Bucket, BucketFigures, GoalSet, Income, Slot, buckets, goal_sets, in_range, read_goal_sets,
};
use crate::ids::BucketId;
use crate::money::parse_decimal;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    #[serde(default, rename = "bucket")]
    buckets: Vec<FileBucket>,
    #[serde(default, rename = "year")]
    years: Vec<FileYear>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FileBucket {
    name: String,
    group: Option<String>,
    income: Option<Income>,
    description: Option<String>,
}

// Amounts are strings, so TOML can't read one as floating point.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FileYear {
    /// A year stands for 31 December of it; `date` names any other day.
    year: Option<i32>,
    date: Option<String>,
    rent_target: Option<String>,
    rent_actual: Option<String>,
    net_worth_target: Option<String>,
    #[serde(default)]
    buckets: BTreeMap<String, FileFigures>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FileFigures {
    target: Option<String>,
    actual: Option<String>,
}

/// One figure that would be added, replaced or removed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Change {
    pub date: NaiveDate,
    /// "net worth target", "Bonds actual" and so on.
    pub what: String,
    pub old: Option<Decimal>,
    /// Whether `old` was typed in USD; `new` is from the file, so CAD unless kept.
    pub old_usd: bool,
    pub new: Option<Decimal>,
}

/// What an import would do.
#[derive(Clone, Debug, Default)]
pub struct GoalsPlan {
    /// Buckets the file names that are already there.
    pub matched: Vec<String>,
    /// Buckets the file names that aren't there.
    pub missing: Vec<Bucket>,
    /// Buckets already there that the file doesn't name.
    pub unnamed: Vec<String>,
    /// Where the file says something else about a bucket that is there. The
    /// bucket is left as it is.
    pub differences: Vec<String>,
    pub changes: Vec<Change>,
    /// The goal sets that change, as they would be stored.
    sets: Vec<GoalSet>,
    /// The same sets as they were when the plan was made.
    was: Vec<GoalSet>,
}

impl GoalsPlan {
    /// Whether saving it would write anything.
    pub fn is_empty(&self) -> bool {
        self.missing.is_empty() && self.sets.is_empty()
    }
}

fn bad(message: impl Into<String>) -> Error {
    Error::Import(format!("the goals file: {}", message.into()))
}

fn key(name: &str) -> String {
    name.trim().to_lowercase()
}

/// A year for 31 December, else the date.
pub fn set_name(date: NaiveDate) -> String {
    use chrono::Datelike;
    if (date.month(), date.day()) == (12, 31) {
        date.year().to_string()
    } else {
        date.to_string()
    }
}

fn set_date(year: Option<i32>, date: Option<&String>) -> Result<NaiveDate> {
    let found = match (year, date) {
        (Some(year), None) => {
            NaiveDate::from_ymd_opt(year, 12, 31).filter(|_| (1900..=2200).contains(&year))
        }
        (None, Some(text)) => text.trim().parse().ok(),
        _ => return Err(bad("give each entry either a year or a date")),
    };
    found.ok_or_else(|| {
        let given = date.cloned().or(year.map(|y| y.to_string()));
        bad(format!(
            "{} is not a year or date",
            given.unwrap_or_default()
        ))
    })
}

fn amount(year: &str, what: &str, text: Option<&String>) -> Result<Option<Decimal>> {
    let Some(text) = text else { return Ok(None) };
    let value = parse_decimal("amount", text.trim())
        .map_err(|_| bad(format!("{year} {what}: \"{text}\" is not an amount")))?;
    if !in_range(value) {
        return Err(bad(format!("{year} {what}: that amount is too large")));
    }
    Ok(Some(value))
}

/// Reads `text` against the database, writing nothing. Dates from `today` on
/// take no actuals.
pub fn plan_goals(db: &Db, text: &str, today: NaiveDate) -> Result<GoalsPlan> {
    let file: File = toml::from_str(text).map_err(|e| bad(e.to_string()))?;
    let have = buckets(db)?;
    let mut plan = GoalsPlan::default();
    // Every bucket the file names, by name in lowercase.
    let mut ids: BTreeMap<String, BucketId> = BTreeMap::new();

    let listed: Vec<&str> = file.buckets.iter().map(|b| b.name.as_str()).collect();
    let mut seen = BTreeSet::new();
    for name in &listed {
        if name.trim().is_empty() {
            return Err(bad("a bucket has no name"));
        }
        if !seen.insert(key(name)) {
            return Err(bad(format!("the bucket \"{name}\" is listed twice")));
        }
    }
    // Those listed first, in their order, then any only a year names.
    let only_in_years: BTreeMap<String, &str> = file
        .years
        .iter()
        .flat_map(|y| y.buckets.keys())
        .filter(|name| !seen.contains(&key(name)))
        .map(|name| (key(name), name.as_str()))
        .collect();
    if only_in_years.contains_key("") {
        return Err(bad("a bucket has no name"));
    }
    let mut order = have.iter().map(|b| b.sort_order).max().unwrap_or(0);
    let wanted = file
        .buckets
        .iter()
        .map(|b| (b.name.as_str(), Some(b)))
        .chain(only_in_years.values().map(|name| (*name, None)));
    for (name, listed) in wanted {
        if let Some(found) = have.iter().find(|b| key(&b.name) == key(name)) {
            ids.insert(key(name), found.id);
            plan.matched.push(found.name.clone());
            let Some(listed) = listed else { continue };
            if listed
                .group
                .as_ref()
                .is_some_and(|g| key(g) != key(&found.group))
            {
                plan.differences.push(format!(
                    "\"{}\" is in the group \"{}\" here",
                    found.name, found.group
                ));
            }
            if listed.income.is_some_and(|i| i != found.income) {
                plan.differences.push(format!(
                    "\"{}\" counts toward income differently here",
                    found.name
                ));
            }
            continue;
        }
        let mut group = listed
            .and_then(|b| b.group.as_deref())
            .unwrap_or_default()
            .trim()
            .to_string();
        // Use the spelling of a group already there.
        if let Some(old) = have.iter().find(|b| key(&b.group) == key(&group)) {
            group = old.group.clone();
        }
        let mut bucket = Bucket::new(name.trim(), group);
        bucket.income = listed.and_then(|b| b.income).unwrap_or_default();
        bucket.description = listed
            .and_then(|b| b.description.as_deref())
            .map(str::trim)
            .filter(|d| !d.is_empty())
            .map(String::from);
        order += 1;
        bucket.sort_order = order;
        ids.insert(key(name), bucket.id);
        plan.missing.push(bucket);
    }
    plan.unnamed = have
        .iter()
        .filter(|b| !ids.contains_key(&key(&b.name)))
        .map(|b| b.name.clone())
        .collect();

    let names: BTreeMap<BucketId, &str> = have
        .iter()
        .chain(&plan.missing)
        .map(|b| (b.id, b.name.as_str()))
        .collect();
    let stored: BTreeMap<NaiveDate, GoalSet> =
        goal_sets(db)?.into_iter().map(|g| (g.date, g)).collect();
    let mut listed_dates = BTreeSet::new();
    let mut changes = Vec::new();
    let mut sets = Vec::new();
    let mut was = Vec::new();
    for y in &file.years {
        let date = set_date(y.year, y.date.as_ref())?;
        let year = set_name(date);
        if !listed_dates.insert(date) {
            return Err(bad(format!("{year} is listed twice")));
        }
        let finished = date < today;
        let has_actual = y.rent_actual.is_some() || y.buckets.values().any(|f| f.actual.is_some());
        if has_actual && !finished {
            return Err(bad(format!(
                "{year} isn't over, so it can't have an actual"
            )));
        }
        let old = stored
            .get(&date)
            .cloned()
            .unwrap_or_else(|| GoalSet::new(date));
        let mut new = GoalSet::new(date);
        // The file has no notes, so a milestone's stays.
        new.notes = old.notes.clone();
        // Nor figures by asset class.
        new.classes = old.classes.clone();
        new.usd.extend(
            old.usd
                .iter()
                .filter(|s| matches!(s, Slot::ClassTarget(_) | Slot::ClassActual(_))),
        );
        new.net_worth_target = amount(&year, "net_worth_target", y.net_worth_target.as_ref())?;
        new.rent_target = amount(&year, "rent_target", y.rent_target.as_ref())?;
        new.rent_actual = if finished {
            amount(&year, "rent_actual", y.rent_actual.as_ref())?
        } else {
            if old.usd.contains(&Slot::RentActual) {
                new.usd.insert(Slot::RentActual);
            }
            old.rent_actual
        };
        for (name, figures) in &y.buckets {
            let id = ids[&key(name)];
            let figures = BucketFigures {
                target: amount(&year, name, figures.target.as_ref())?,
                actual: amount(&year, name, figures.actual.as_ref())?,
            };
            if figures != BucketFigures::default() && new.buckets.insert(id, figures).is_some() {
                return Err(bad(format!("{year} lists \"{name}\" twice")));
            }
        }
        if new.net_worth_target.is_some() && new.buckets.values().any(|f| f.target.is_some()) {
            return Err(bad(format!(
                "{year} has bucket targets, so leave out its net_worth_target"
            )));
        }

        // A total typed on a milestone can't be written beside bucket
        // targets, so leaving it out keeps it.
        if new.net_worth_target.is_none() && new.buckets.values().any(|f| f.target.is_some()) {
            new.net_worth_target = old.net_worth_target;
            if old.usd.contains(&Slot::NetWorth) {
                new.usd.insert(Slot::NetWorth);
            }
        }

        let before = changes.len();
        // The file's figures are in CAD, so one typed in USD differs even at
        // the same number.
        let mut compare = |what: String, slot: Slot| {
            let (was, is) = (old.get(slot), new.get(slot));
            if was != is || old.usd.contains(&slot) != new.usd.contains(&slot) {
                changes.push(Change {
                    date,
                    what,
                    old: was,
                    old_usd: old.usd.contains(&slot),
                    new: is,
                });
            }
        };
        compare("net worth target".into(), Slot::NetWorth);
        compare("rent target".into(), Slot::RentTarget);
        compare("rent actual".into(), Slot::RentActual);
        let either: BTreeSet<BucketId> = old
            .buckets
            .keys()
            .chain(new.buckets.keys())
            .copied()
            .collect();
        for id in either {
            let name = names.get(&id).copied().unwrap_or("?");
            compare(format!("{name} target"), Slot::Target(id));
            compare(format!("{name} actual"), Slot::Actual(id));
        }
        if changes.len() > before {
            sets.push(new);
            was.push(old);
        }
    }
    plan.changes = changes;
    plan.sets = sets;
    plan.was = was;
    Ok(plan)
}

impl Writer<'_> {
    /// Saves a plan made by [`plan_goals`]. Refused when it names buckets that
    /// aren't there, unless `create_buckets` says to make them.
    pub fn import_goals(&mut self, plan: &GoalsPlan, create_buckets: bool) -> Result<()> {
        if !plan.missing.is_empty() && !create_buckets {
            let names: Vec<String> = plan
                .missing
                .iter()
                .map(|b| format!("\"{}\"", b.name))
                .collect();
            return Err(bad(format!(
                "there is no bucket called {}",
                names.join(" or ")
            )));
        }
        // The app may have saved one of these sets since the plan was made.
        let stored = read_goal_sets(self.conn())?;
        let changed = plan.was.iter().any(|was| {
            let now = stored.iter().find(|g| g.date == was.date);
            now.map_or_else(|| *was != GoalSet::new(was.date), |g| g != was)
        });
        if changed {
            return Err(Error::Import(
                "the goals changed while this was running: run it again".into(),
            ));
        }
        for bucket in &plan.missing {
            self.create_bucket(bucket)?;
        }
        plan.sets.iter().try_for_each(|set| {
            if set.is_blank() {
                self.delete_goal_set(set.date)
            } else {
                self.save_goal_set(set)
            }
        })
    }
}

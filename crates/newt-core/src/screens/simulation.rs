//! "Your plan" and "Simulation" on the Retirement screen (spec 048): the plan
//! as typed, how each asset class behaves, a run of the shown plan and the
//! saved results.

use std::hash::{DefaultHasher, Hash, Hasher};

use chrono::NaiveDate;
use rust_decimal::{Decimal, RoundingStrategy};
use serde::{Deserialize, Serialize};

use super::retirement::{dollars, own_amount, short};
use super::*;
use crate::calc::Ledger;
use crate::db::Db;
use crate::error::Error;
use crate::goals::{figure_in, parse_figure};
use crate::ids::{AssetClassId, RetirementPlanId, RetirementRunId};
use crate::retirement_plans::{
    InvestedAs, Plan, Prepared, SavedRun, behaviour_of, class_behaviours, money_today, plans,
    prepare, saved_runs,
};
use crate::simulation::{
    self, Behaviour, CELL_RUNS, Inputs, Outcome, PastRun, RUNS, history, picked_year,
};
use crate::store::Queries;

/// The history year the picker opens on: a well-known hard one to retire into.
const PICK: i32 = 1966;

/// A plan's fields, as typed. Amounts are in the screen's currency and rates
/// are percents. An empty ID is a plan not saved yet.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct PlanForm {
    pub id: String,
    pub name: String,
    pub retire_age: String,
    pub last_age: String,
    pub must: String,
    pub nice: String,
    pub saving: String,
    pub tax_rate: String,
    pub cut_on: bool,
    pub cut_by: String,
    pub cut_below: String,
    /// `today` or `targets`.
    pub invested_as: String,
    pub lower_returns: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct PlanName {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct BehaviourChoice {
    pub value: String,
    pub name: String,
}

/// One asset class and what its money behaves like.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct BehavingClass {
    pub id: String,
    pub name: String,
    /// The class it is under, for a second-level class.
    pub parent: Option<String>,
    /// Today's value without the home; a top class counts those under it.
    pub today: String,
    /// The choice shown: empty follows the parent.
    pub behaves: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct SavedResult {
    pub id: String,
    pub date: String,
    pub plan: String,
    pub savings: String,
    pub chance: String,
    pub chance_without_cuts: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct SimulationScreen {
    pub currency: String,
    pub plans: Vec<PlanName>,
    pub plan: PlanForm,
    /// What the plan starts from; `None` when a rate is missing.
    pub starts_from: Option<String>,
    /// Money not counted, such as "Other $4,000"; the home isn't listed.
    pub left_out: Vec<String>,
    /// One line on how the money is invested, for the closed heading.
    pub invested: String,
    pub choices: Vec<BehaviourChoice>,
    pub classes: Vec<BehavingClass>,
    /// Why the plan can't be run.
    pub missing: Option<String>,
    /// Changes when anything a run works from does.
    pub stamp: String,
    pub saved: Vec<SavedResult>,
}

/// One past starting year. Amounts are whole, from retirement on.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct PastLine {
    pub year: i32,
    /// "$1.2M left", or "runs out at 84".
    pub ends: String,
    /// The years history covers, when fewer than the plan needs.
    pub covers: Option<u32>,
    pub values: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct GridCell {
    /// `None` when that age can't be simulated.
    pub chance: Option<String>,
    /// `good`, `warn` or `bad`.
    pub tone: String,
    /// The plan's own age and spending.
    pub here: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct GridRow {
    pub age: u32,
    pub cells: Vec<GridCell>,
}

/// What "Save result" keeps, as the run gave it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct KeptResult {
    pub plan_id: String,
    pub plan_name: String,
    pub savings: String,
    pub currency: String,
    pub chance: String,
    pub chance_without_cuts: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct SimulationRun {
    pub stamp: String,
    pub plan_name: String,
    pub last_age: u32,
    /// The age today, where the chart starts.
    pub age: u32,
    /// The age retirement starts in the run.
    pub retire_age: u32,
    pub runs: String,
    pub chance: String,
    pub chance_without_cuts: String,
    pub past_lasted: u32,
    pub past_lasted_without_cuts: u32,
    pub past_total: u32,
    pub cuts_on: bool,
    pub cut_years: u32,
    pub longest_cut: u32,
    /// The typical age the money runs out, in the runs where it does.
    pub out_at: Option<u32>,
    /// Savings at each age from today: 90th percentile, median and 10th.
    pub good: Vec<String>,
    pub typical: Vec<String>,
    pub bad: Vec<String>,
    pub best: Option<PastLine>,
    pub middle: Option<PastLine>,
    pub tenth: Option<PastLine>,
    pub worst: Option<PastLine>,
    /// Every history year, to pick from.
    pub years: Vec<PastLine>,
    pub pick: i32,
    /// Total spending of each grid column.
    pub spending: Vec<String>,
    pub grid: Vec<GridRow>,
    pub keep: KeptResult,
}

fn behaviour_name(behaviour: Behaviour) -> &'static str {
    match behaviour {
        Behaviour::UsStocks => "US stocks",
        Behaviour::BiggerSwings => "Stocks with bigger swings",
        Behaviour::UsBonds => "US government bonds",
        Behaviour::UsBills => "US T-bills",
        Behaviour::Gold => "Gold",
        Behaviour::HomeAndRent => "US home prices, plus your rent rate",
        Behaviour::LeaveOut => "Leave out",
    }
}

fn percent_text(fraction: Decimal) -> String {
    // Rounded down, so 100% means every run.
    format!("{}%", (fraction * Decimal::ONE_HUNDRED).floor().normalize())
}

fn whole_text(value: Decimal) -> String {
    value
        .round_dp_with_strategy(0, RoundingStrategy::MidpointAwayFromZero)
        .normalize()
        .to_string()
}

fn screen_currency(db: &Db) -> ScreenResult<Currency> {
    dashboard_currency_code("display_currency", &dashboard_currency(db)?)
}

/// The plan asked for, else the first saved, else one not saved yet.
fn shown_plan(db: &Db, id: &str) -> ScreenResult<(Vec<Plan>, Plan, bool)> {
    let list = plans(db)?;
    let found = list
        .iter()
        .find(|p| p.id.to_string() == id)
        .or_else(|| list.first())
        .cloned();
    let saved = found.is_some();
    Ok((list, found.unwrap_or_else(|| Plan::new("Plan 1")), saved))
}

fn percent_field(rate: Decimal) -> String {
    percent_of_fraction(rate)
}

fn plan_form(
    db: &Db,
    ledger: &Ledger,
    plan: &Plan,
    saved: bool,
    currency: Currency,
    today: NaiveDate,
) -> ScreenResult<PlanForm> {
    // A figure typed in the other currency shows converted; without a rate it
    // stays empty, and an untouched field keeps what is stored.
    let money = |figure: Money| {
        figure_in(ledger, figure, currency, today, today)
            .map(super::projection::grouped)
            .unwrap_or_default()
    };
    let saving = match plan.saving {
        Some(figure) => money(figure),
        None => match db.setting("projection_saving")?.filter(|t| !t.is_empty()) {
            Some(text) => money(parse_figure(&text)?),
            None => String::new(),
        },
    };
    Ok(PlanForm {
        id: if saved {
            plan.id.to_string()
        } else {
            String::new()
        },
        name: plan.name.clone(),
        retire_age: plan.retire_age.map(|a| a.to_string()).unwrap_or_default(),
        last_age: plan.last_age.to_string(),
        must: plan.must.map(money).unwrap_or_default(),
        nice: money(plan.nice),
        saving,
        tax_rate: percent_field(plan.tax_rate),
        cut_on: plan.cut_on,
        cut_by: percent_field(plan.cut_by),
        cut_below: percent_field(plan.cut_below),
        invested_as: match plan.invested_as {
            InvestedAs::Today => "today",
            InvestedAs::Targets => "targets",
        }
        .to_string(),
        lower_returns: percent_field(plan.lower_returns),
    })
}

fn stamp(plan: &Plan, currency: Currency, inputs: &Inputs) -> String {
    let mut hasher = DefaultHasher::new();
    format!("{} {currency} {inputs:?}", plan.id).hash(&mut hasher);
    format!("{:016x}", hasher.finish())
}

type Readiness = std::result::Result<Prepared, String>;

fn ready(
    db: &Db,
    ledger: &Ledger,
    plan: &Plan,
    today: NaiveDate,
    currency: Currency,
) -> ScreenResult<Readiness> {
    match prepare(db, ledger, plan, today, currency) {
        Ok(found) => Ok(found.map_err(|m| m.message().to_string())),
        Err(e @ Error::MissingFxRates { .. }) => Ok(Err(e.to_string())),
        Err(e) => Err(e.into()),
    }
}

/// "Your plan", the classes and the saved results, as of `today`. `plan` is
/// the ID of the plan to show; empty or unknown shows the first.
pub fn simulation_screen(db: &Db, plan: &str, today: NaiveDate) -> ScreenResult<SimulationScreen> {
    let currency = screen_currency(db)?;
    let ledger = Ledger::load(db)?;
    let (list, shown, saved) = shown_plan(db, plan)?;
    let readiness = ready(db, &ledger, &shown, today, currency)?;
    let classes = db.asset_classes()?;
    let set = class_behaviours(db)?;
    let behaves = |class: Option<AssetClassId>| {
        class.map_or(Behaviour::LeaveOut, |c| behaviour_of(&classes, &set, c))
    };

    let held = match money_today(db, &ledger, today, currency) {
        Ok(held) => Some(held),
        Err(Error::MissingFxRates { .. }) => None,
        Err(e) => return Err(e.into()),
    };
    let starts_from = held.as_ref().map(|held| {
        dollars(
            held.pieces
                .iter()
                .filter(|p| behaves(p.class) != Behaviour::LeaveOut)
                .map(|p| p.amount)
                .sum(),
        )
    });
    let mut left: Vec<(String, Decimal)> = Vec::new();
    for piece in held.iter().flat_map(|h| &h.pieces) {
        if behaves(piece.class) != Behaviour::LeaveOut {
            continue;
        }
        let name = piece
            .class
            .and_then(|id| classes.iter().find(|c| c.id == id))
            .map_or("Unclassified", |c| c.name.as_str());
        match left.iter_mut().find(|(n, _)| n == name) {
            Some((_, sum)) => *sum += piece.amount,
            None => left.push((name.to_string(), piece.amount)),
        }
    }
    left.retain(|(_, v)| !v.round_dp(0).is_zero());
    left.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));

    let own = |id: AssetClassId| {
        held.as_ref()
            .and_then(|h| h.classes.get(&id))
            .map_or(Decimal::ZERO, |v| v.1)
    };
    let mut rows = Vec::new();
    for top in classes.iter().filter(|c| c.parent_id.is_none()) {
        let under: Vec<_> = classes
            .iter()
            .filter(|c| c.parent_id == Some(top.id))
            .collect();
        let family = own(top.id) + under.iter().map(|c| own(c.id)).sum::<Decimal>();
        rows.push(BehavingClass {
            id: top.id.to_string(),
            name: top.name.clone(),
            parent: None,
            today: dollars(family),
            behaves: behaves(Some(top.id)).as_str().to_string(),
        });
        rows.extend(under.iter().map(|c| {
            BehavingClass {
                id: c.id.to_string(),
                name: c.name.clone(),
                parent: Some(top.name.clone()),
                today: dollars(own(c.id)),
                behaves: set
                    .get(&c.id)
                    .map(|b| b.as_str().to_string())
                    .unwrap_or_default(),
            }
        }));
    }

    let mut invested = match shown.invested_as {
        InvestedAs::Today => "today's mix".to_string(),
        InvestedAs::Targets => "your targets".to_string(),
    };
    if let Ok(prepared) = &readiness
        && let Some((most, share)) = prepared.inputs.mix.shares.iter().max_by_key(|s| s.1)
        && *share >= Decimal::new(5, 1)
    {
        let name = behaviour_name(*most);
        // "mostly gold", but "mostly US stocks".
        let name = match most {
            Behaviour::Gold => "gold",
            Behaviour::BiggerSwings => "stocks with bigger swings",
            Behaviour::HomeAndRent => "real estate",
            _ => name,
        };
        invested.push_str(&format!(", mostly {name}"));
    }

    Ok(SimulationScreen {
        currency: currency.to_string(),
        plans: list
            .iter()
            .map(|p| PlanName {
                id: p.id.to_string(),
                name: p.name.clone(),
            })
            .collect(),
        plan: plan_form(db, &ledger, &shown, saved, currency, today)?,
        starts_from,
        left_out: left
            .iter()
            .map(|(name, v)| format!("{name} {}", dollars(*v)))
            .collect(),
        invested,
        choices: Behaviour::ALL
            .iter()
            .map(|b| BehaviourChoice {
                value: b.as_str().to_string(),
                name: behaviour_name(*b).to_string(),
            })
            .collect(),
        classes: rows,
        stamp: readiness
            .as_ref()
            .map(|p| stamp(&shown, currency, &p.inputs))
            .unwrap_or_default(),
        missing: readiness.err(),
        saved: saved_runs(db)?
            .into_iter()
            .map(|r| SavedResult {
                id: r.id.to_string(),
                date: r.date.format("%-d %b %Y").to_string(),
                plan: r.plan_name,
                savings: own_amount(r.savings, currency),
                chance: percent_text(r.chance),
                chance_without_cuts: percent_text(r.chance_without_cuts),
            })
            .collect(),
    })
}

fn age_field(field: &str, text: &str) -> ScreenResult<Option<u32>> {
    let text = text.trim();
    if text.is_empty() {
        return Ok(None);
    }
    text.parse()
        .map(Some)
        .map_err(|_| ScreenError::field(field, "use a whole number of years"))
}

fn money_field(field: &str, text: &str, currency: Currency) -> ScreenResult<Option<Money>> {
    let text = text.trim().replacen('$', "", 1);
    Ok(optional_amount(field, &text)?.map(|a| Money::new(a, currency)))
}

fn rate_field(field: &str, text: &str, empty: Decimal) -> ScreenResult<Decimal> {
    let text = text.trim();
    let text = text.strip_suffix('%').unwrap_or(text);
    Ok(optional_amount(field, text)?.map_or(empty, |p| p / Decimal::ONE_HUNDRED))
}

/// Saves a plan's fields. A field left as it was `shown` keeps what is stored,
/// so a converted figure is never written back. Returns the plan's ID.
pub fn save_retirement_plan(
    db: &mut Db,
    input: &PlanForm,
    shown: &PlanForm,
    currency: &str,
) -> ScreenResult<String> {
    let currency = dashboard_currency_code("display_currency", currency)?;
    let list = plans(db)?;
    let stored = list.iter().find(|p| p.id.to_string() == input.id);
    if stored.is_none() && !input.id.is_empty() {
        return Err(ScreenError::general("That plan was deleted."));
    }
    let mut plan = stored.cloned().unwrap_or_else(|| {
        let mut new = Plan::new("Plan 1");
        new.sort_order = list.iter().map(|p| p.sort_order + 1).max().unwrap_or(0);
        new
    });
    let fresh = Plan::new("");
    if input.name != shown.name {
        plan.name = input.name.trim().to_string();
    }
    if input.retire_age != shown.retire_age {
        plan.retire_age = age_field("retire_age", &input.retire_age)?;
    }
    if input.last_age != shown.last_age {
        plan.last_age = age_field("last_age", &input.last_age)?.unwrap_or(fresh.last_age);
    }
    if input.must != shown.must {
        plan.must = money_field("must", &input.must, currency)?;
    }
    if input.nice != shown.nice {
        plan.nice = money_field("nice", &input.nice, currency)?.unwrap_or(fresh.nice);
    }
    if input.saving != shown.saving {
        plan.saving = money_field("saving", &input.saving, currency)?;
    }
    if input.tax_rate != shown.tax_rate {
        plan.tax_rate = rate_field("tax_rate", &input.tax_rate, fresh.tax_rate)?;
    }
    plan.cut_on = input.cut_on;
    if input.cut_by != shown.cut_by {
        plan.cut_by = rate_field("cut_by", &input.cut_by, fresh.cut_by)?;
    }
    if input.cut_below != shown.cut_below {
        plan.cut_below = rate_field("cut_below", &input.cut_below, fresh.cut_below)?;
    }
    plan.invested_as = if input.invested_as == "targets" {
        InvestedAs::Targets
    } else {
        InvestedAs::Today
    };
    if input.lower_returns != shown.lower_returns {
        plan.lower_returns =
            rate_field("lower_returns", &input.lower_returns, fresh.lower_returns)?;
    }
    db.write(|w| w.save_plan(&plan))?;
    Ok(plan.id.to_string())
}

/// Adds a copy of the plan `from`, or a blank one, and returns its ID.
pub fn add_retirement_plan(db: &mut Db, from: &str) -> ScreenResult<String> {
    let list = plans(db)?;
    // With nothing saved yet, the blank plan on screen is saved too.
    let first = list.is_empty().then(|| Plan::new("Plan 1"));
    let mut plan = list
        .iter()
        .find(|p| p.id.to_string() == from)
        .cloned()
        .unwrap_or_else(|| Plan::new(""));
    plan.id = RetirementPlanId::new();
    plan.sort_order = list.iter().map(|p| p.sort_order + 1).max().unwrap_or(1);
    let taken = |name: &str| {
        list.iter()
            .chain(&first)
            .any(|p| p.name.eq_ignore_ascii_case(name))
    };
    let mut n = 1;
    while taken(&format!("Plan {n}")) {
        n += 1;
    }
    plan.name = format!("Plan {n}");
    db.write(|w| {
        if let Some(first) = &first {
            w.save_plan(first)?;
        }
        w.save_plan(&plan)
    })?;
    Ok(plan.id.to_string())
}

pub fn delete_retirement_plan(db: &mut Db, id: &str) -> ScreenResult<()> {
    let id: RetirementPlanId = parse_id("id", id)?;
    Ok(db.write(|w| w.delete_plan(id))?)
}

/// Sets what a class behaves like; empty follows its parent.
pub fn set_class_behaviour(db: &mut Db, class: &str, behaves: &str) -> ScreenResult<()> {
    let class: AssetClassId = parse_id("class", class)?;
    let behaviour = match behaves {
        "" => None,
        text => Some(
            Behaviour::parse(text).ok_or_else(|| ScreenError::general("Pick from the list."))?,
        ),
    };
    Ok(db.write(|w| w.set_behaviour(class, behaviour))?)
}

/// What a run works from, gathered while the database is held.
pub struct RunInputs {
    plan: Plan,
    currency: Currency,
    inputs: Inputs,
}

/// Gathers a run of the plan `id` (empty for the one not saved yet).
pub fn simulation_inputs(db: &Db, id: &str, today: NaiveDate) -> ScreenResult<RunInputs> {
    let currency = screen_currency(db)?;
    let ledger = Ledger::load(db)?;
    let (_, plan, _) = shown_plan(db, id)?;
    let prepared = ready(db, &ledger, &plan, today, currency)?.map_err(ScreenError::general)?;
    Ok(RunInputs {
        plan,
        currency,
        inputs: prepared.inputs,
    })
}

fn past_line(run: &PastRun, needed: u32, from: u32) -> PastLine {
    PastLine {
        year: run.year,
        ends: match run.path.out_at {
            Some(age) => format!("runs out at {age}"),
            None if run.covered < needed => {
                format!("{} at {}", short(run.path.left()), from + run.covered)
            }
            None => format!("{} left", short(run.path.left())),
        },
        covers: (run.covered < needed).then_some(run.covered),
        values: run.path.savings.iter().map(|&v| whole_text(v)).collect(),
    }
}

/// Runs the simulation. Takes a second or so and needs no database.
pub fn run_simulation(of: &RunInputs) -> ScreenResult<SimulationRun> {
    run_with(of, RUNS, CELL_RUNS)
}

fn run_with(of: &RunInputs, runs: usize, cell_runs: usize) -> ScreenResult<SimulationRun> {
    let RunInputs {
        plan,
        currency,
        inputs,
    } = of;
    let years = history();
    let Outcome { random, past } = simulation::simulate(inputs, &years, runs)
        .ok_or_else(|| ScreenError::general("There is no year to simulate."))?;
    let from = inputs.retire_age.max(inputs.age);
    let line = |run: Option<&PastRun>| run.map(|r| past_line(r, past.years, from));
    let grid = simulation::grid(inputs, &years, cell_runs);
    let spending = grid
        .first()
        .map(|row| row.iter().map(|c| dollars(c.spending)).collect())
        .unwrap_or_default();
    let total = inputs.must + inputs.nice;
    let grid = grid
        .iter()
        .zip(simulation::GRID_AGES)
        .filter_map(|(row, off)| {
            Some(GridRow {
                age: row.first()?.retire_age,
                cells: row
                    .iter()
                    .map(|c| {
                        let here = off == 0 && c.spending == total;
                        // The plan's own cell says what the headline says,
                        // from more runs.
                        let chance = c.chance.map(|p| if here { random.chance } else { p });
                        let tone = match chance {
                            Some(p) if p >= Decimal::new(85, 2) => "good",
                            Some(p) if p >= Decimal::new(65, 2) => "warn",
                            Some(_) => "bad",
                            None => "",
                        };
                        GridCell {
                            chance: chance.map(percent_text),
                            tone: tone.to_string(),
                            here,
                        }
                    })
                    .collect(),
            })
        })
        .collect();
    let bands = |of: fn(&simulation::Band) -> Decimal| {
        random.bands.iter().map(|b| whole_text(of(b))).collect()
    };
    let all_years = years
        .iter()
        .filter_map(|y| picked_year(inputs, &years, y.year, random.at_retirement))
        .map(|r| past_line(&r, past.years, from))
        .collect();
    Ok(SimulationRun {
        stamp: stamp(plan, *currency, inputs),
        plan_name: plan.name.clone(),
        last_age: inputs.last_age,
        age: inputs.age,
        retire_age: from,
        runs: grouped_count(runs),
        chance: percent_text(random.chance),
        chance_without_cuts: percent_text(random.chance_without_cuts),
        past_lasted: past.lasted as u32,
        past_lasted_without_cuts: past.lasted_without_cuts as u32,
        past_total: past.runs.len() as u32,
        cuts_on: inputs.cut.is_some(),
        cut_years: random.cut_years,
        longest_cut: random.longest_cut,
        out_at: random.out_at,
        good: bands(|b| b.good),
        typical: bands(|b| b.typical),
        bad: bands(|b| b.bad),
        best: line(past.best()),
        middle: line(past.middle()),
        tenth: line(past.bad()),
        worst: line(past.worst()),
        years: all_years,
        pick: PICK,
        spending,
        grid,
        keep: KeptResult {
            plan_id: plan.id.to_string(),
            plan_name: plan.name.clone(),
            savings: inputs.savings.to_string(),
            currency: currency.to_string(),
            chance: random.chance.normalize().to_string(),
            chance_without_cuts: random.chance_without_cuts.normalize().to_string(),
        },
    })
}

fn grouped_count(n: usize) -> String {
    let text = money_text(Decimal::from(n));
    text.strip_suffix(".00").unwrap_or(&text).to_string()
}

/// Keeps a run's result under today's date.
pub fn save_retirement_result(
    db: &mut Db,
    kept: &KeptResult,
    today: NaiveDate,
) -> ScreenResult<()> {
    let currency = dashboard_currency_code("currency", &kept.currency)?;
    let plan_id = parse_id("plan", &kept.plan_id)?;
    // The name the plan has now: it may have been renamed since the run.
    let plan_name = plans(db)?
        .into_iter()
        .find(|p| p.id == plan_id)
        .map_or_else(|| kept.plan_name.clone(), |p| p.name);
    let run = SavedRun {
        id: RetirementRunId::new(),
        plan_id,
        plan_name,
        date: today,
        savings: Money::new(parse_amount("savings", &kept.savings)?, currency),
        chance: parse_amount("chance", &kept.chance)?,
        chance_without_cuts: parse_amount("chance", &kept.chance_without_cuts)?,
    };
    Ok(db.write(|w| w.save_run(&run))?)
}

pub fn delete_retirement_result(db: &mut Db, id: &str) -> ScreenResult<()> {
    let id: RetirementRunId = parse_id("id", id)?;
    Ok(db.write(|w| w.delete_run(id))?)
}

#[cfg(test)]
#[path = "simulation_tests.rs"]
mod tests;

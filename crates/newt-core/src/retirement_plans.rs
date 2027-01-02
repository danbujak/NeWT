//! Retirement plans (spec 048): the saved plans and results, how each asset
//! class's money behaves, and what a simulation of a plan works from today.

use std::collections::{BTreeMap, HashMap};

use chrono::{Datelike, NaiveDate};
use rusqlite::OptionalExtension;
use rust_decimal::Decimal;

use crate::calc::Ledger;
use crate::db::{Columns, Db, Val, Writer};
use crate::error::{Error, Result};
use crate::goals::{figure_in, figure_text, in_range, parse_figure};
use crate::ids::{AssetClassId, RetirementPlanId, RetirementRunId};
use crate::model::{AssetClass, TaxClass};
use crate::money::{Currency, Money, parse_decimal};
use crate::retirement::{SourceKind, class_sources, home_accounts, source_of, sources};
use crate::retirement_incomes::{MOST_AGE, incomes, inflation};
use crate::simulation::{Behaviour, Cut, Inputs, Mix, Pension};
use crate::store::{Queries, rows};

/// Set by migration 0025, in `local_settings`.
const CARRY_FLAG: &str = "set_behaves_like";

/// What the starting classes behave like until changed, by name. "Bonds" is a
/// common other name for "Fixed income".
const STARTING: &[(&str, Behaviour)] = &[
    ("Equities", Behaviour::UsStocks),
    ("Fixed income", Behaviour::UsBonds),
    ("Bonds", Behaviour::UsBonds),
    ("Cash", Behaviour::UsBills),
    ("Real estate", Behaviour::HomeAndRent),
];

/// What a class of this name behaves like when nobody has said.
pub(crate) fn starting_behaviour(name: &str) -> Option<Behaviour> {
    STARTING
        .iter()
        .find(|(n, _)| n.eq_ignore_ascii_case(name))
        .map(|(_, b)| *b)
}

/// What a plan holds while it runs.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum InvestedAs {
    /// Today's mix.
    #[default]
    Today,
    /// The target allocation in force.
    Targets,
}

impl InvestedAs {
    fn as_str(self) -> &'static str {
        match self {
            InvestedAs::Today => "today",
            InvestedAs::Targets => "targets",
        }
    }

    // The column's CHECK allows no other text.
    fn from_text(text: &str) -> Self {
        match text {
            "targets" => InvestedAs::Targets,
            _ => InvestedAs::Today,
        }
    }
}

/// A saved plan. Rates are fractions; spending and saving are a year, in
/// today's money, in the currency they were typed in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Plan {
    pub id: RetirementPlanId,
    pub name: String,
    pub retire_age: Option<u32>,
    pub last_age: u32,
    pub must: Option<Money>,
    pub nice: Money,
    /// `None` takes the projection's saving.
    pub saving: Option<Money>,
    pub tax_rate: Decimal,
    pub cut_on: bool,
    pub cut_by: Decimal,
    pub cut_below: Decimal,
    pub invested_as: InvestedAs,
    /// How much lower than history returns are taken to be, a year.
    pub lower_returns: Decimal,
    pub sort_order: i64,
}

impl Plan {
    pub fn new(name: impl Into<String>) -> Self {
        Plan {
            id: RetirementPlanId::new(),
            name: name.into(),
            retire_age: None,
            last_age: 95,
            must: None,
            nice: Money::new(Decimal::ZERO, Currency::CAD),
            saving: None,
            tax_rate: Decimal::ZERO,
            cut_on: true,
            cut_by: Decimal::new(5, 1),
            cut_below: Decimal::new(2, 1),
            invested_as: InvestedAs::Today,
            lower_returns: Decimal::ZERO,
            sort_order: 0,
        }
    }
}

/// A result kept with the date it was made.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SavedRun {
    pub id: RetirementRunId,
    pub plan_id: RetirementPlanId,
    /// The plan's name when it was saved.
    pub plan_name: String,
    pub date: NaiveDate,
    /// The savings the run started from.
    pub savings: Money,
    /// Chances with random markets, as fractions.
    pub chance: Decimal,
    pub chance_without_cuts: Decimal,
}

fn stored(figure: Money) -> String {
    figure_text(figure.amount.normalize(), figure.currency == Currency::USD)
}

const PLAN_COLUMNS: &str = "name, retire_age, last_age, must_spending, nice_spending, saving,
    tax_rate, cut_on, cut_by, cut_below, invested_as, lower_returns, sort_order";

/// Every live plan, in order.
pub fn plans(db: &Db) -> Result<Vec<Plan>> {
    rows(
        db.conn(),
        &format!(
            "SELECT id, {PLAN_COLUMNS} FROM retirement_plans
             WHERE deleted_at IS NULL ORDER BY sort_order, name, id"
        ),
        [],
    )?
    .iter()
    .map(|r| {
        let age = |n: i64| u32::try_from(n).map_err(|_| Error::Corrupt("a bad age".into()));
        Ok(Plan {
            id: r.parse(0)?,
            name: r.text(1)?,
            retire_age: r.opt_int(2)?.map(age).transpose()?,
            last_age: age(r.int(3)?)?,
            must: r.opt_text(4)?.map(|t| parse_figure(&t)).transpose()?,
            nice: parse_figure(&r.text(5)?)?,
            saving: r.opt_text(6)?.map(|t| parse_figure(&t)).transpose()?,
            tax_rate: parse_decimal("rate", &r.text(7)?)?,
            cut_on: r.int(8)? != 0,
            cut_by: parse_decimal("rate", &r.text(9)?)?,
            cut_below: parse_decimal("rate", &r.text(10)?)?,
            invested_as: InvestedAs::from_text(&r.text(11)?),
            lower_returns: parse_decimal("rate", &r.text(12)?)?,
            sort_order: r.int(13)?,
        })
    })
    .collect()
}

/// Every saved result, newest first.
pub fn saved_runs(db: &Db) -> Result<Vec<SavedRun>> {
    let mut found: Vec<SavedRun> = rows(
        db.conn(),
        "SELECT id, plan_id, plan_name, date, savings, chance, chance_without_cuts
         FROM retirement_runs WHERE deleted_at IS NULL",
        [],
    )?
    .iter()
    .map(|r| {
        Ok(SavedRun {
            id: r.parse(0)?,
            plan_id: r.parse(1)?,
            plan_name: r.text(2)?,
            date: r.parse(3)?,
            savings: parse_figure(&r.text(4)?)?,
            chance: parse_decimal("chance", &r.text(5)?)?,
            chance_without_cuts: parse_decimal("chance", &r.text(6)?)?,
        })
    })
    .collect::<Result<_>>()?;
    // IDs are UUIDv7, so they order results of one day.
    found.sort_by_key(|r| std::cmp::Reverse((r.date, r.id.to_string())));
    Ok(found)
}

/// The behaviour set on each class that has one.
pub fn class_behaviours(db: &Db) -> Result<HashMap<AssetClassId, Behaviour>> {
    let mut set = HashMap::new();
    for r in rows(
        db.conn(),
        "SELECT id, behaves_like FROM asset_classes
         WHERE deleted_at IS NULL AND behaves_like IS NOT NULL",
        [],
    )? {
        if let Some(behaviour) = Behaviour::parse(&r.text(1)?) {
            set.insert(r.parse(0)?, behaviour);
        }
    }
    Ok(set)
}

/// What `class` behaves like: its own setting, else its parent's, else left
/// out.
pub fn behaviour_of(
    classes: &[AssetClass],
    set: &HashMap<AssetClassId, Behaviour>,
    class: AssetClassId,
) -> Behaviour {
    classes
        .iter()
        .find(|c| c.id == class)
        .and_then(|c| set.get(&c.id).or_else(|| set.get(&c.parent_id?)).copied())
        .unwrap_or(Behaviour::LeaveOut)
}

fn plan_columns(p: &Plan) -> Columns {
    let age = |a: Option<u32>| a.map_or(Val::Null, |a| Val::Int(a.into()));
    vec![
        ("name", Val::text(p.name.trim())),
        ("retire_age", age(p.retire_age)),
        ("last_age", Val::Int(p.last_age.into())),
        ("must_spending", Val::opt(p.must.map(stored))),
        ("nice_spending", Val::text(stored(p.nice))),
        ("saving", Val::opt(p.saving.map(stored))),
        ("tax_rate", Val::text(p.tax_rate.normalize())),
        ("cut_on", Val::Int(p.cut_on.into())),
        ("cut_by", Val::text(p.cut_by.normalize())),
        ("cut_below", Val::text(p.cut_below.normalize())),
        ("invested_as", Val::text(p.invested_as.as_str())),
        ("lower_returns", Val::text(p.lower_returns.normalize())),
        ("sort_order", Val::Int(p.sort_order)),
    ]
}

fn check_plan(p: &Plan) -> Result<()> {
    if p.name.trim().is_empty() {
        return Err(Error::invalid("name", "must not be empty"));
    }
    if p.last_age == 0 || p.last_age > MOST_AGE {
        return Err(Error::invalid("last_age", "use an age up to 120"));
    }
    if p.retire_age.is_some_and(|a| a >= p.last_age) {
        return Err(Error::invalid(
            "retire_age",
            "use an age before the one the money must last to",
        ));
    }
    let amount = |field, m: Money| {
        if m.amount < Decimal::ZERO || !in_range(m.amount) {
            return Err(Error::invalid(field, "use an amount of zero or more"));
        }
        Ok(())
    };
    p.must.map_or(Ok(()), |m| amount("must", m))?;
    amount("nice", p.nice)?;
    p.saving.map_or(Ok(()), |m| amount("saving", m))?;
    let percent = |field, rate: Decimal, most: u32| {
        if rate < Decimal::ZERO || rate > Decimal::new(most.into(), 2) {
            return Err(Error::invalid(
                field,
                format!("use a percent from 0 to {most}"),
            ));
        }
        Ok(())
    };
    percent("tax_rate", p.tax_rate, 80)?;
    percent("cut_by", p.cut_by, 100)?;
    percent("cut_below", p.cut_below, 100)?;
    percent("lower_returns", p.lower_returns, 20)
}

impl Writer<'_> {
    /// Adds a plan, or replaces the one with its ID.
    pub fn save_plan(&mut self, plan: &Plan) -> Result<()> {
        check_plan(plan)?;
        let id = plan.id.to_string();
        let old: Option<Columns> = self
            .conn()
            .query_row(
                &format!(
                    "SELECT {PLAN_COLUMNS} FROM retirement_plans
                     WHERE id = ?1 AND deleted_at IS NULL"
                ),
                [&id],
                |r| {
                    let text = |i| Ok::<_, rusqlite::Error>(Val::text(r.get::<_, String>(i)?));
                    let optional =
                        |i| Ok::<_, rusqlite::Error>(Val::opt(r.get::<_, Option<String>>(i)?));
                    let int = |i| Ok::<_, rusqlite::Error>(Val::Int(r.get(i)?));
                    Ok(vec![
                        ("name", text(0)?),
                        (
                            "retire_age",
                            r.get::<_, Option<i64>>(1)?.map_or(Val::Null, Val::Int),
                        ),
                        ("last_age", int(2)?),
                        ("must_spending", optional(3)?),
                        ("nice_spending", text(4)?),
                        ("saving", optional(5)?),
                        ("tax_rate", text(6)?),
                        ("cut_on", int(7)?),
                        ("cut_by", text(8)?),
                        ("cut_below", text(9)?),
                        ("invested_as", text(10)?),
                        ("lower_returns", text(11)?),
                        ("sort_order", int(12)?),
                    ])
                },
            )
            .optional()?;
        match old {
            Some(before) => {
                self.update_row("retirement_plans", "id", &id, &before, &plan_columns(plan))?;
                Ok(())
            }
            None => self.insert_row("retirement_plans", "id", &id, plan_columns(plan)),
        }
    }

    /// Deletes a plan. Its saved results stay, under the name they had.
    pub fn delete_plan(&mut self, id: RetirementPlanId) -> Result<()> {
        self.soft_delete_row("retirement_plans", &id.to_string())
    }

    pub fn save_run(&mut self, run: &SavedRun) -> Result<()> {
        self.insert_row(
            "retirement_runs",
            "id",
            &run.id.to_string(),
            vec![
                ("plan_id", Val::text(run.plan_id)),
                ("plan_name", Val::text(&run.plan_name)),
                ("date", Val::text(run.date)),
                ("savings", Val::text(stored(run.savings))),
                ("chance", Val::text(run.chance.normalize())),
                (
                    "chance_without_cuts",
                    Val::text(run.chance_without_cuts.normalize()),
                ),
            ],
        )
    }

    pub fn delete_run(&mut self, id: RetirementRunId) -> Result<()> {
        self.soft_delete_row("retirement_runs", &id.to_string())
    }

    /// Sets what a class behaves like, or `None` to follow its parent.
    pub fn set_behaviour(
        &mut self,
        class: AssetClassId,
        behaviour: Option<Behaviour>,
    ) -> Result<()> {
        let row = class.to_string();
        let old: Option<String> = self
            .conn()
            .query_row(
                "SELECT behaves_like FROM asset_classes WHERE id = ?1 AND deleted_at IS NULL",
                [&row],
                |r| r.get(0),
            )
            .optional()?
            .ok_or_else(|| Error::not_found("asset_classes", class))?;
        let new = behaviour.map(Behaviour::as_str);
        if old.as_deref() != new {
            self.update_row(
                "asset_classes",
                "id",
                &row,
                &vec![("behaves_like", Val::opt(old))],
                &vec![("behaves_like", Val::opt(new))],
            )?;
        }
        Ok(())
    }

    /// Gives the starting top-level classes their behaviour, where none is set.
    pub(crate) fn set_starting_behaviours(&mut self) -> Result<()> {
        let set: Vec<AssetClassId> = rows(
            self.conn(),
            "SELECT id FROM asset_classes WHERE behaves_like IS NOT NULL",
            [],
        )?
        .iter()
        .map(|r| r.parse(0))
        .collect::<Result<_>>()?;
        for class in self.asset_classes()? {
            if let Some(behaviour) = starting_behaviour(&class.name)
                && class.parent_id.is_none()
                && !set.contains(&class.id)
            {
                self.set_behaviour(class.id, Some(behaviour))?;
            }
        }
        Ok(())
    }
}

/// Gives a database's classes their starting behaviours, once, after
/// migration 0025.
pub(crate) fn carry_behaviours(db: &mut Db) -> Result<()> {
    if db.local_setting(CARRY_FLAG)?.is_none() {
        return Ok(());
    }
    db.write(|w| {
        w.set_starting_behaviours()?;
        w.delete_local_setting(CARRY_FLAG)
    })
}

/// Why a plan can't be run yet.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Missing {
    BirthYear,
    RetireAge,
    Spending,
    /// The age today is at or past the one the money must last to.
    Age,
    /// No money is left in the simulation.
    Money,
    /// The plan is invested as the targets and there are none that count.
    Targets,
}

impl Missing {
    pub fn message(self) -> &'static str {
        match self {
            Missing::BirthYear => "Add your birth year.",
            Missing::RetireAge => "Add the age to retire at.",
            Missing::Spending => "Add must-have spending a year.",
            Missing::Age => "The age the money must last to has passed.",
            Missing::Money => "No money to simulate.",
            Missing::Targets => "No targets put money in a class that counts.",
        }
    }
}

/// What a simulation of a plan works from.
#[derive(Clone, Debug)]
pub struct Prepared {
    pub inputs: Inputs,
    /// Money left out today, by class name, largest first. The home isn't
    /// listed.
    pub left_out: Vec<(String, Decimal)>,
}

/// One piece of today's money that isn't the home.
pub(crate) struct Piece {
    pub(crate) class: Option<AssetClassId>,
    pub(crate) amount: Decimal,
    tax_free: bool,
}

/// Today's money, by asset class.
pub(crate) struct Held {
    /// Everything but the home.
    pub(crate) pieces: Vec<Piece>,
    /// What each class holds itself, with and without the home.
    pub(crate) classes: HashMap<AssetClassId, (Decimal, Decimal)>,
}

pub(crate) fn money_today(
    db: &Db,
    ledger: &Ledger,
    today: NaiveDate,
    currency: Currency,
) -> Result<Held> {
    let at_home = home_accounts(db)?;
    let valuation = ledger.net_worth(today, currency)?;
    let mut pieces = Vec::new();
    let mut classes: HashMap<AssetClassId, (Decimal, Decimal)> = HashMap::new();
    for line in &valuation.lines {
        let home = at_home.contains(&line.account_id);
        for (class, _, amount) in ledger.place_line(line, today)? {
            if let Some(class) = class {
                let total = classes.entry(class).or_default();
                total.0 += amount;
                if !home {
                    total.1 += amount;
                }
            }
            if !home {
                pieces.push(Piece {
                    class,
                    amount,
                    tax_free: line.tax_class == Some(TaxClass::TaxFree),
                });
            }
        }
    }
    Ok(Held { pieces, classes })
}

/// `rest ÷ all` for what some classes hold: the part of their money that
/// isn't the home. All of it when they hold nothing.
fn counted(all: Decimal, rest: Decimal) -> Decimal {
    if all > Decimal::ZERO {
        (rest / all).clamp(Decimal::ZERO, Decimal::ONE)
    } else {
        Decimal::ONE
    }
}

/// The targets as weights by behaviour, the home's part and the classes left
/// out taken away. `held` is what each class holds, with and without the home.
fn targets_mix(
    classes: &[AssetClass],
    share: &HashMap<AssetClassId, Decimal>,
    held: &HashMap<AssetClassId, (Decimal, Decimal)>,
    behaves: impl Fn(Option<AssetClassId>) -> Behaviour,
) -> Vec<(Behaviour, Decimal)> {
    let holds = |id: AssetClassId| held.get(&id).copied().unwrap_or_default();
    let mut mix: BTreeMap<&str, (Behaviour, Decimal)> = BTreeMap::new();
    let mut add = |behaviour: Behaviour, weight: Decimal| {
        if behaviour != Behaviour::LeaveOut {
            mix.entry(behaviour.as_str())
                .or_insert((behaviour, Decimal::ZERO))
                .1 += weight;
        }
    };
    for top in classes.iter().filter(|c| c.parent_id.is_none()) {
        let Some(&own) = share.get(&top.id) else {
            continue;
        };
        let (targeted, others): (Vec<&AssetClass>, Vec<&AssetClass>) = classes
            .iter()
            .filter(|c| c.parent_id == Some(top.id))
            .partition(|c| share.contains_key(&c.id));
        let family_all: Decimal = classes
            .iter()
            .filter(|c| c.id == top.id || c.parent_id == Some(top.id))
            .map(|c| holds(c.id).0)
            .sum();
        // A home held in the parent itself is part of every child's target.
        let (direct_all, direct_rest) = holds(top.id);
        let direct = counted(family_all, family_all - (direct_all - direct_rest));
        let mut taken = Decimal::ZERO;
        for child in targeted {
            let of_parent = share.get(&child.id).copied().unwrap_or_default();
            taken += of_parent;
            let (all, rest) = holds(child.id);
            let mut weight = own * of_parent * counted(all, rest);
            if direct_all > direct_rest {
                weight *= direct;
            }
            add(behaves(Some(child.id)), weight);
        }
        // What the targeted classes don't take is split as the parent and its
        // other classes are held.
        let left = own * (Decimal::ONE - taken).max(Decimal::ZERO);
        let members: Vec<AssetClassId> = std::iter::once(top.id)
            .chain(others.iter().map(|c| c.id))
            .collect();
        let all: Decimal = members.iter().map(|&id| holds(id).0).sum();
        let rest: Decimal = members.iter().map(|&id| holds(id).1).sum();
        let weight = left * counted(all, rest);
        let money: Decimal = members
            .iter()
            .map(|&id| holds(id).1.max(Decimal::ZERO))
            .sum();
        if money > Decimal::ZERO {
            for &id in &members {
                let part = holds(id).1.max(Decimal::ZERO);
                add(behaves(Some(id)), weight * part / money);
            }
        } else {
            add(behaves(Some(top.id)), weight);
        }
    }
    mix.into_values().collect()
}

/// Gathers what a simulation of `plan` works from, as of `today`, in
/// `currency`. The inner error says what is missing.
pub fn prepare(
    db: &Db,
    ledger: &Ledger,
    plan: &Plan,
    today: NaiveDate,
    currency: Currency,
) -> Result<std::result::Result<Prepared, Missing>> {
    // A plan that was never saved is held to the same limits.
    check_plan(plan)?;
    let born: Option<i32> = db
        .setting("projection_birth_year")?
        .and_then(|t| t.parse().ok());
    let Some(age) = born.and_then(|y| u32::try_from(today.year() - y).ok()) else {
        return Ok(Err(Missing::BirthYear));
    };
    let Some(retire_age) = plan.retire_age else {
        return Ok(Err(Missing::RetireAge));
    };
    let Some(must) = plan.must else {
        return Ok(Err(Missing::Spending));
    };
    if age >= plan.last_age {
        return Ok(Err(Missing::Age));
    }
    let missing_rate = || Error::MissingFxRates {
        date: today,
        pairs: vec![(Currency::USD, Currency::CAD)],
    };
    let typed =
        |figure: Money| figure_in(ledger, figure, currency, today, today).ok_or_else(missing_rate);

    let classes = db.asset_classes()?;
    let behaviours = class_behaviours(db)?;
    let behaves = |class: Option<AssetClassId>| {
        class.map_or(Behaviour::LeaveOut, |c| {
            behaviour_of(&classes, &behaviours, c)
        })
    };
    let Held {
        pieces,
        classes: held,
    } = money_today(db, ledger, today, currency)?;

    let mut savings = Decimal::ZERO;
    let mut tax_free = Decimal::ZERO;
    let mut today_mix: BTreeMap<&str, (Behaviour, Decimal)> = BTreeMap::new();
    let mut left_out: BTreeMap<String, Decimal> = BTreeMap::new();
    for piece in &pieces {
        let behaviour = behaves(piece.class);
        if behaviour == Behaviour::LeaveOut {
            let name = piece
                .class
                .and_then(|id| classes.iter().find(|c| c.id == id))
                .map_or("Unclassified", |c| c.name.as_str());
            *left_out.entry(name.to_string()).or_default() += piece.amount;
            continue;
        }
        savings += piece.amount;
        if piece.tax_free {
            tax_free += piece.amount;
        }
        today_mix
            .entry(behaviour.as_str())
            .or_insert((behaviour, Decimal::ZERO))
            .1 += piece.amount;
    }

    let weights: Vec<(Behaviour, Decimal)> = match plan.invested_as {
        InvestedAs::Today => today_mix.into_values().collect(),
        InvestedAs::Targets => {
            let Some(set) = db.target_set_in_force(today)? else {
                return Ok(Err(Missing::Targets));
            };
            let share: HashMap<AssetClassId, Decimal> = set
                .lines
                .iter()
                .map(|l| (l.asset_class_id, l.share.value()))
                .collect();
            targets_mix(&classes, &share, &held, behaves)
        }
    };
    let total: Decimal = weights.iter().map(|(_, v)| *v).sum();
    if total <= Decimal::ZERO {
        return Ok(Err(match plan.invested_as {
            InvestedAs::Today => Missing::Money,
            InvestedAs::Targets => Missing::Targets,
        }));
    }
    let shares = weights
        .into_iter()
        .filter(|(_, v)| !v.is_zero())
        .map(|(b, v)| (b, (v / total).round_dp(10)))
        .collect();

    // Rent: the cash rate of the real estate source a class is in, weighted by
    // what each holds; the first real estate source's for a class in none.
    let list = sources(db)?;
    let placed = class_sources(db)?;
    let real: Vec<_> = list
        .iter()
        .filter(|s| s.kind == SourceKind::RealEstate)
        .collect();
    let fallback = real.first().map_or(Decimal::ZERO, |s| s.cash_rate);
    let (mut weighted, mut weight) = (Decimal::ZERO, Decimal::ZERO);
    for piece in &pieces {
        if behaves(piece.class) != Behaviour::HomeAndRent || piece.amount <= Decimal::ZERO {
            continue;
        }
        let rate = piece
            .class
            .and_then(|c| source_of(&classes, &placed, c))
            .and_then(|id| real.iter().find(|s| s.id == id))
            .map_or(fallback, |s| s.cash_rate);
        weighted += piece.amount * rate;
        weight += piece.amount;
    }
    let rent = if weight > Decimal::ZERO {
        (weighted / weight).round_dp(8)
    } else {
        fallback
    };

    let saving = match plan.saving {
        Some(figure) => typed(figure)?,
        None => match db.setting("projection_saving")?.filter(|t| !t.is_empty()) {
            Some(text) => typed(parse_figure(&text)?)?,
            None => Decimal::ZERO,
        },
    };
    let pensions = incomes(db)?
        .into_iter()
        .map(|i| {
            let amount = if i.amount.currency == currency {
                i.amount.amount
            } else {
                ledger
                    .convert(today, i.amount, currency)
                    .ok_or_else(missing_rate)?
                    .amount
            };
            Ok(Pension {
                amount,
                start_age: i.start_age,
                end_age: i.end_age,
                indexed: i.indexed,
            })
        })
        .collect::<Result<_>>()?;
    let taxed_share = if savings > Decimal::ZERO {
        ((savings - tax_free) / savings)
            .clamp(Decimal::ZERO, Decimal::ONE)
            .round_dp(8)
    } else {
        Decimal::ONE
    };
    let mut left_out: Vec<(String, Decimal)> = left_out
        .into_iter()
        .filter(|(_, v)| !v.round_dp(0).is_zero())
        .collect();
    left_out.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));

    Ok(Ok(Prepared {
        inputs: Inputs {
            age,
            retire_age,
            last_age: plan.last_age,
            savings: savings.round_dp(2),
            saving: saving.round_dp(2),
            must: typed(must)?.round_dp(2),
            nice: typed(plan.nice)?.round_dp(2),
            tax_rate: plan.tax_rate,
            taxed_share,
            inflation: inflation(db)?,
            pensions,
            cut: plan.cut_on.then_some(Cut {
                by: plan.cut_by,
                below: plan.cut_below,
            }),
            mix: Mix {
                shares,
                rent,
                lower: plan.lower_returns,
            },
        },
        left_out,
    }))
}

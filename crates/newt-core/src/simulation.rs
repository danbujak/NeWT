//! The retirement simulation (spec 048): how often savings last under a plan,
//! with random markets built from history and with each past starting year.
//!
//! This is the arithmetic only, in today's money; [`crate::retirement_plans`]
//! gathers what goes in from the database.

use rust_decimal::{Decimal, RoundingStrategy};

use crate::market_history::{FIRST_YEAR, HISTORY};

/// Random runs behind the chances and the chart.
pub const RUNS: usize = 10_000;
/// Random runs behind each cell of the age and spending grid.
pub const CELL_RUNS: usize = 3_000;
/// The years of history taken together, so that a bad run of years stays one.
const BLOCK: usize = 5;
/// The same inputs give the same answer.
const SEED: u64 = 0x004E_6557_5400_0048;
/// Savings stop growing here, far beyond any real figure, so that a very long
/// run of good years can't overflow.
const CEILING: i64 = 1_000_000_000_000_000;

/// One year of market history. Returns and inflation are fractions.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Year {
    pub year: i32,
    pub stocks: Decimal,
    pub bonds: Decimal,
    pub bills: Decimal,
    pub gold: Decimal,
    /// The change in home prices, without rent.
    pub homes: Decimal,
    pub inflation: Decimal,
}

/// The years of history NeWT ships with, oldest first.
pub fn history() -> Vec<Year> {
    let fraction = |millionths: i32| Decimal::new(millionths.into(), 6);
    (FIRST_YEAR..)
        .zip(HISTORY)
        .map(|(year, r)| Year {
            year,
            stocks: fraction(r[0]),
            bonds: fraction(r[1]),
            bills: fraction(r[2]),
            gold: fraction(r[3]),
            homes: fraction(r[4]),
            inflation: fraction(r[5]),
        })
        .collect()
}

/// What money behaves like.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Behaviour {
    UsStocks,
    BiggerSwings,
    UsBonds,
    UsBills,
    Gold,
    HomeAndRent,
    LeaveOut,
}

impl Behaviour {
    pub const ALL: [Behaviour; 7] = [
        Behaviour::UsStocks,
        Behaviour::BiggerSwings,
        Behaviour::UsBonds,
        Behaviour::UsBills,
        Behaviour::Gold,
        Behaviour::HomeAndRent,
        Behaviour::LeaveOut,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Behaviour::UsStocks => "us_stocks",
            Behaviour::BiggerSwings => "bigger_swings",
            Behaviour::UsBonds => "us_bonds",
            Behaviour::UsBills => "us_bills",
            Behaviour::Gold => "gold",
            Behaviour::HomeAndRent => "home_and_rent",
            Behaviour::LeaveOut => "leave_out",
        }
    }

    pub fn parse(text: &str) -> Option<Behaviour> {
        Behaviour::ALL.into_iter().find(|b| b.as_str() == text)
    }
}

/// How the money is split and what that split earned in each history year.
#[derive(Clone, Debug, Default)]
pub struct Mix {
    /// The share of the money behaving each way. Shares add up to 1; a
    /// behaviour netted below zero by a debt has a negative share.
    pub shares: Vec<(Behaviour, Decimal)>,
    /// The rent a year added to home price changes, as a fraction.
    pub rent: Decimal,
    /// Taken off every year's return, as a fraction.
    pub lower: Decimal,
}

impl Mix {
    /// The mix's return after inflation in each of `years`.
    pub fn returns(&self, years: &[Year]) -> Vec<Decimal> {
        if years.is_empty() {
            return Vec::new();
        }
        let mean: Decimal =
            years.iter().map(|y| y.stocks).sum::<Decimal>() / Decimal::from(years.len());
        years
            .iter()
            .map(|y| {
                let nominal: Decimal = self
                    .shares
                    .iter()
                    .map(|(behaviour, share)| {
                        *share
                            * match behaviour {
                                Behaviour::UsStocks => y.stocks,
                                Behaviour::BiggerSwings => (mean
                                    + Decimal::new(15, 1) * (y.stocks - mean))
                                    .max(Decimal::NEGATIVE_ONE),
                                Behaviour::UsBonds => y.bonds,
                                Behaviour::UsBills => y.bills,
                                Behaviour::Gold => y.gold,
                                Behaviour::HomeAndRent => y.homes + self.rent,
                                Behaviour::LeaveOut => Decimal::ZERO,
                            }
                    })
                    .sum();
                let real = (Decimal::ONE + nominal) / (Decimal::ONE + y.inflation) - Decimal::ONE;
                (real - self.lower).max(Decimal::NEGATIVE_ONE).round_dp(8)
            })
            .collect()
    }
}

/// Spending less in bad times: nice-to-have is cut while savings are well
/// below their highest value since retiring.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cut {
    /// The share of nice-to-have cut, as a fraction.
    pub by: Decimal,
    /// How far below the high savings must be, as a fraction.
    pub below: Decimal,
}

/// A pension or other income as a plan sees it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pension {
    /// A year before tax, in the plan's currency. Today's money if it rises
    /// with inflation.
    pub amount: Decimal,
    pub start_age: u32,
    pub end_age: Option<u32>,
    pub indexed: bool,
}

/// Everything a simulation works from. Amounts are today's money in one
/// currency; rates are fractions.
#[derive(Clone, Debug)]
pub struct Inputs {
    pub age: u32,
    pub retire_age: u32,
    /// The money must last until this age is reached.
    pub last_age: u32,
    pub savings: Decimal,
    pub saving: Decimal,
    pub must: Decimal,
    pub nice: Decimal,
    pub tax_rate: Decimal,
    /// The share of the savings that withdrawals are taxed on.
    pub taxed_share: Decimal,
    /// Inflation assumed for pensions that don't rise with it.
    pub inflation: Decimal,
    pub pensions: Vec<Pension>,
    pub cut: Option<Cut>,
    pub mix: Mix,
}

impl Inputs {
    /// The pensions paid at `age`, in today's money, before tax.
    pub fn pensions_at(&self, age: u32) -> Decimal {
        let years = age.saturating_sub(self.age);
        self.pensions
            .iter()
            .filter(|p| age >= p.start_age && p.end_age.is_none_or(|end| age < end))
            .map(|p| {
                if p.indexed {
                    return p.amount;
                }
                let mut factor = Decimal::ONE;
                for _ in 0..years {
                    factor = (factor * (Decimal::ONE + self.inflation)).round_dp(12);
                }
                (p.amount / factor).round_dp(2)
            })
            .sum()
    }

    /// What has to come out of savings at `age` to spend `spending` after tax.
    pub fn draw(&self, age: u32, spending: Decimal) -> Decimal {
        let kept = Decimal::ONE - self.tax_rate * self.taxed_share;
        // Pensions are taxed first; only what they don't cover comes out of
        // savings, and is taxed on the way out.
        let pensions = self.pensions_at(age) * (Decimal::ONE - self.tax_rate);
        let needed = (spending - pensions) / kept;
        needed.max(Decimal::ZERO).round_dp(2)
    }

    /// The draws of each year, full and with the cut.
    fn draws(&self) -> Vec<(Decimal, Decimal)> {
        let full = self.must + self.nice;
        let reduced = self
            .cut
            .map_or(full, |c| self.must + self.nice * (Decimal::ONE - c.by));
        (self.age..self.last_age)
            .map(|age| (self.draw(age, full), self.draw(age, reduced)))
            .collect()
    }
}

/// One way the years could go.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Path {
    /// Savings at the start of each year from the first age simulated, then
    /// what is left at the end. Zero from the year the money runs out.
    pub savings: Vec<Decimal>,
    /// The age at which the money runs out.
    pub out_at: Option<u32>,
    /// Years with spending cut.
    pub cut_years: u32,
    /// The longest run of them.
    pub longest_cut: u32,
}

impl Path {
    pub fn left(&self) -> Decimal {
        self.savings.last().copied().unwrap_or_default()
    }

    /// Orders paths from the worst to the best: the money running out earlier
    /// is worse, then less left at the end.
    fn rank(&self) -> (u32, Decimal) {
        (self.out_at.unwrap_or(u32::MAX), self.left())
    }
}

fn grown(amount: Decimal, by: Decimal) -> Decimal {
    let ceiling = Decimal::from(CEILING);
    amount
        .checked_mul(Decimal::ONE + by)
        .unwrap_or(ceiling)
        .clamp(-ceiling, ceiling)
        .round_dp_with_strategy(2, RoundingStrategy::MidpointNearestEven)
}

/// Runs the years from `from_age`, starting with `savings`, one return a year.
fn walk(
    inputs: &Inputs,
    draws: &[(Decimal, Decimal)],
    from_age: u32,
    savings: Decimal,
    returns: impl Iterator<Item = Decimal>,
    cut: Option<Cut>,
) -> Path {
    let mut path = Path {
        savings: vec![savings],
        out_at: None,
        cut_years: 0,
        longest_cut: 0,
    };
    let mut now = savings;
    let mut high: Option<Decimal> = None;
    let mut streak = 0;
    for (age, earned) in (from_age..inputs.last_age).zip(returns) {
        if path.out_at.is_none() {
            if age < inputs.retire_age {
                // Drawing down before retiring can use everything up too.
                if inputs.saving < Decimal::ZERO && now + inputs.saving <= Decimal::ZERO {
                    path.out_at = Some(age);
                    now = Decimal::ZERO;
                } else {
                    now = grown(now + inputs.saving, earned);
                }
            } else {
                let peak = high.map_or(now, |h| h.max(now));
                high = Some(peak);
                let cutting = cut.is_some_and(|c| {
                    peak > Decimal::ZERO && now <= peak * (Decimal::ONE - c.below)
                });
                let (full, reduced) = draws[(age - inputs.age) as usize];
                let draw = if cutting { reduced } else { full };
                // A year with nothing to cut isn't a cut year.
                if draw < full {
                    path.cut_years += 1;
                    streak += 1;
                    path.longest_cut = path.longest_cut.max(streak);
                } else {
                    streak = 0;
                }
                if draw > Decimal::ZERO && now - draw <= Decimal::ZERO {
                    path.out_at = Some(age);
                    now = Decimal::ZERO;
                } else {
                    now = grown(now - draw, earned);
                }
            }
        }
        path.savings.push(now);
    }
    path
}

/// SplitMix64: a small generator with a fixed seed, so no dependency decides
/// what a plan's chances are.
struct Random(u64);

impl Random {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// A number below `n`.
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
}

/// `length` history years, as positions, built from blocks of consecutive
/// years picked at random, wrapping from the last year to the first.
fn blocks(random: &mut Random, years: usize, length: usize) -> Vec<usize> {
    let mut picked = Vec::with_capacity(length + BLOCK);
    while picked.len() < length {
        let start = random.below(years);
        picked.extend((0..BLOCK).map(|i| (start + i) % years));
    }
    picked.truncate(length);
    picked
}

/// `runs` random ways, each with and without the plan's cut rule, both on the
/// same years. `returns` must not be empty.
fn random_runs(inputs: &Inputs, returns: &[Decimal], runs: usize) -> Vec<(Path, Path)> {
    let draws = inputs.draws();
    let mut random = Random(SEED);
    (0..runs)
        .map(|_| {
            let picked = blocks(&mut random, returns.len(), draws.len());
            let one = |cut| {
                let years = picked.iter().map(|&i| returns[i]);
                walk(inputs, &draws, inputs.age, inputs.savings, years, cut)
            };
            let with = one(inputs.cut);
            let without = match inputs.cut {
                Some(_) => one(None),
                None => with.clone(),
            };
            (with, without)
        })
        .collect()
}

/// The value `percent` of the way up `sorted`.
fn percentile<T: Copy>(sorted: &[T], percent: usize) -> Option<T> {
    let last = sorted.len().checked_sub(1)?;
    sorted.get((last * percent + 50) / 100).copied()
}

/// The share of paths in which the money lasts.
fn chance<'a>(paths: impl ExactSizeIterator<Item = &'a Path>) -> Decimal {
    let runs = paths.len();
    if runs == 0 {
        return Decimal::ZERO;
    }
    let lasted = paths.filter(|p| p.out_at.is_none()).count();
    Decimal::from(lasted) / Decimal::from(runs)
}

/// Savings at one age across the random runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Band {
    pub age: u32,
    /// The 10th percentile.
    pub bad: Decimal,
    /// The median.
    pub typical: Decimal,
    /// The 90th percentile.
    pub good: Decimal,
}

/// The random markets' answer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RandomResult {
    /// The share of runs in which the money lasts, as a fraction.
    pub chance: Decimal,
    pub chance_without_cuts: Decimal,
    /// The median number of years with spending cut.
    pub cut_years: u32,
    /// The median of each run's longest run of cut years.
    pub longest_cut: u32,
    /// The median age at which the money runs out, in the runs where it does.
    pub out_at: Option<u32>,
    pub bands: Vec<Band>,
    /// The median savings at retirement: where past markets start.
    pub at_retirement: Decimal,
}

fn summarise(inputs: &Inputs, runs: &[(Path, Path)]) -> RandomResult {
    let median = |mut values: Vec<u32>| {
        values.sort_unstable();
        percentile(&values, 50)
    };
    let years = (inputs.last_age - inputs.age) as usize;
    let mut column = Vec::with_capacity(runs.len());
    let bands: Vec<Band> = (0..=years)
        .map(|i| {
            column.clear();
            column.extend(runs.iter().map(|(p, _)| p.savings[i]));
            column.sort_unstable();
            let at = |p| percentile(&column, p).unwrap_or_default();
            Band {
                age: inputs.age + i as u32,
                bad: at(10),
                typical: at(50),
                good: at(90),
            }
        })
        .collect();
    let retiring = (inputs.retire_age.max(inputs.age) - inputs.age) as usize;
    RandomResult {
        chance: chance(runs.iter().map(|(p, _)| p)),
        chance_without_cuts: chance(runs.iter().map(|(_, p)| p)),
        cut_years: median(runs.iter().map(|(p, _)| p.cut_years).collect()).unwrap_or(0),
        longest_cut: median(runs.iter().map(|(p, _)| p.longest_cut).collect()).unwrap_or(0),
        out_at: median(runs.iter().filter_map(|(p, _)| p.out_at).collect()),
        at_retirement: bands.get(retiring).map_or(inputs.savings, |b| b.typical),
        bands,
    }
}

/// Retiring into one year of history.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PastRun {
    /// The history year of the first year of retirement.
    pub year: i32,
    /// The years of retirement history covers: fewer than the plan's when the
    /// year is recent.
    pub covered: u32,
    /// Savings from retirement on.
    pub path: Path,
}

/// The past markets' answer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PastResult {
    /// The years of retirement the plan needs.
    pub years: u32,
    /// Every starting year with that many years after it, from the worst to
    /// the best.
    pub runs: Vec<PastRun>,
    /// How many of them the money lasts in.
    pub lasted: usize,
    pub lasted_without_cuts: usize,
}

impl PastResult {
    pub fn worst(&self) -> Option<&PastRun> {
        self.runs.first()
    }

    /// The 10th percentile.
    pub fn bad(&self) -> Option<&PastRun> {
        self.at(10)
    }

    pub fn middle(&self) -> Option<&PastRun> {
        self.at(50)
    }

    pub fn best(&self) -> Option<&PastRun> {
        self.runs.last()
    }

    fn at(&self, percent: usize) -> Option<&PastRun> {
        let last = self.runs.len().checked_sub(1)?;
        self.runs.get((last * percent + 50) / 100)
    }
}

/// Retiring with `savings` at the start of the history year at `start`.
fn past_run(
    inputs: &Inputs,
    draws: &[(Decimal, Decimal)],
    years: &[Year],
    returns: &[Decimal],
    start: usize,
    savings: Decimal,
    cut: Option<Cut>,
) -> PastRun {
    let from = inputs.retire_age.max(inputs.age);
    let needed = (inputs.last_age - from) as usize;
    let covered = needed.min(returns.len() - start);
    let path = walk(
        inputs,
        draws,
        from,
        savings,
        returns[start..start + covered].iter().copied(),
        cut,
    );
    PastRun {
        year: years[start].year,
        covered: covered as u32,
        path,
    }
}

fn past(inputs: &Inputs, years: &[Year], returns: &[Decimal], savings: Decimal) -> PastResult {
    let draws = inputs.draws();
    let needed = inputs.last_age - inputs.retire_age.max(inputs.age);
    let starts = (returns.len() + 1).saturating_sub(needed as usize);
    let run = |start, cut| past_run(inputs, &draws, years, returns, start, savings, cut);
    let mut runs: Vec<PastRun> = (0..starts).map(|s| run(s, inputs.cut)).collect();
    let lasted_without_cuts = (0..starts)
        .filter(|&s| run(s, None).path.out_at.is_none())
        .count();
    let lasted = runs.iter().filter(|r| r.path.out_at.is_none()).count();
    runs.sort_by_key(|r| (r.path.rank(), r.year));
    PastResult {
        years: needed,
        runs,
        lasted,
        lasted_without_cuts,
    }
}

/// The full answer for a plan.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Outcome {
    pub random: RandomResult,
    pub past: PastResult,
}

/// Works out `inputs` against `years` of history with `runs` random runs.
/// `None` when there is no history, no run, or no year to simulate.
pub fn simulate(inputs: &Inputs, years: &[Year], runs: usize) -> Option<Outcome> {
    if years.is_empty() || runs == 0 || inputs.last_age <= inputs.age.max(inputs.retire_age) {
        return None;
    }
    let returns = inputs.mix.returns(years);
    let random = summarise(inputs, &random_runs(inputs, &returns, runs));
    let past = past(inputs, years, &returns, random.at_retirement);
    Some(Outcome { random, past })
}

/// Retiring into the history year `year`, whether or not history covers the
/// whole plan. `None` when history doesn't have that year.
pub fn picked_year(
    inputs: &Inputs,
    years: &[Year],
    year: i32,
    savings: Decimal,
) -> Option<PastRun> {
    if inputs.last_age <= inputs.age.max(inputs.retire_age) {
        return None;
    }
    let start = years.iter().position(|y| y.year == year)?;
    let returns = inputs.mix.returns(years);
    Some(past_run(
        inputs,
        &inputs.draws(),
        years,
        &returns,
        start,
        savings,
        inputs.cut,
    ))
}

/// The retirement ages of the grid, as years from the plan's.
pub const GRID_AGES: [i32; 5] = [-5, -2, 0, 3, 5];
/// The spending of the grid, in twelfths of the plan's.
pub const GRID_TWELFTHS: [i64; 5] = [10, 11, 12, 13, 14];

/// One cell of the grid.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cell {
    pub retire_age: u32,
    /// Total spending a year, after tax.
    pub spending: Decimal,
    /// `None` when that age has passed or is past the plan's end.
    pub chance: Option<Decimal>,
}

/// The chance for each retirement age against each spending, a row per age.
pub fn grid(inputs: &Inputs, years: &[Year], runs: usize) -> Vec<Vec<Cell>> {
    let returns = inputs.mix.returns(years);
    let total = inputs.must + inputs.nice;
    GRID_AGES
        .iter()
        .map(|&off| {
            let age = i64::from(inputs.retire_age) + i64::from(off);
            let retire_age = u32::try_from(age).unwrap_or(0);
            let possible = !returns.is_empty()
                && runs > 0
                && (off == 0 || retire_age >= inputs.age)
                && retire_age < inputs.last_age
                && inputs.age < inputs.last_age;
            GRID_TWELFTHS
                .iter()
                .map(|&twelfths| {
                    let spending =
                        (total * Decimal::from(twelfths) / Decimal::from(12)).round_dp(2);
                    // Extra or reduced spending changes nice-to-have first.
                    let nice = (inputs.nice + spending - total).max(Decimal::ZERO);
                    let cell = Inputs {
                        retire_age,
                        nice,
                        must: spending - nice,
                        ..inputs.clone()
                    };
                    Cell {
                        retire_age,
                        spending,
                        chance: possible.then(|| {
                            chance(random_runs(&cell, &returns, runs).iter().map(|(p, _)| p))
                        }),
                    }
                })
                .collect()
        })
        .collect()
}

#[cfg(test)]
#[path = "simulation_tests.rs"]
mod tests;

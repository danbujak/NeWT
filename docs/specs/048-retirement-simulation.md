# 048: Retirement simulation and a shorter Retirement screen

Status: Done
Phase: 6
Depends on: [031 retirement levels](031-retirement-levels.md), [043 pensions](043-pensions.md), [030 projections](030-projections.md) (birth year), [018 holdings](018-holdings-core.md) (asset classes), [047 untaxed](047-cost-and-untaxed.md) (tax treatments)
Last updated: 2027-01-02

## Goal

The owner sees how likely their money is to last under a plan for retiring, redoes it after any check-in, and finds the Retirement screen shorter than before.

## Scope

In: saved plans; a simulation with random and past markets; a spending-cut rule; saved results; a shorter Retirement screen.

Out: tax rules by country (one typed rate); exchange-rate movement; fees; history of non-US markets; changing the mix with age; couples with two ages.

## Screen

Top to bottom. The **Show me** age switch of spec 043 is removed: the screen shows today, and a plan's simulation counts pensions from their ages.

1. **Current retirement income** and **Next Milestones**. The income card adds the four ways of counting as four figures (Cash income only, + Investments, + Real Estate, + Primary Residence), and, when pensions start later, one line with the income from the last such age: "With pensions from 65: $48,000 a year."
2. **Income levels**, as today.
3. **Your plan.**
4. **Simulation.**
5. **Setup: sources, pensions, birth year, inflation.** Closed at first; which way it was left is remembered on this computer. It holds the Sources table without its four tick columns, Pensions and other income, Birth year, Inflation % and Details. A note that needs action ("Check the sources of: …", "Add your birth year to count these") shows on the closed heading.

Removed from spec 031: the "What your money pays a year" chart, "Required NW for a desired income" (also from the snapshot PDF and the chat's retirement lookup; the saved value and the import file's `desired_income` are ignored) and the tick columns, the age switch.

### Your plan

Several named plans, one shown: **+ Add plan** (a copy of the shown one), **Rename**, **Delete** (asks first). Which is shown is remembered on this computer. With none saved, a blank "Plan 1" is shown and is saved when first typed in. Fields are saved when left:

| Field | Starts at |
| --- | --- |
| Retire at age | empty |
| Money must last to age | 95 |
| Must-have spending a year, after tax, today's money | empty |
| Nice-to-have a year | 0 |
| Saving a year until then | the projection's saving |
| Tax rate % | 0 |
| Cut nice-to-have by _% while savings are _% or more below their high | on, 50, 20 |

**How your money is invested** (closed at first):

- Per asset class, its value today and **Behaves like**: US stocks, Stocks with bigger swings, US government bonds, US T-bills, Gold, US home prices plus your rent rate, or Leave out. A class below another follows its parent until set. The home's accounts are always left out.
- Defaults by starting class: equities → US stocks; Fixed income → US government bonds; Cash → US T-bills; Real estate → home prices plus rent; Other and Unclassified → Leave out. A new class starts at its parent's, else Leave out. Money left out is named under the plan.
- **Invested as:** Today's mix (default) or My targets (the target allocation in force). Held constant, rebalanced every year.
- **Returns lower than history by _% a year:** default 0.

### Simulation

**Run** works out the shown plan from the latest balances. Nothing is recalculated until it is pressed; results made from older inputs say "Changed since this run". **Save result** keeps date, plan, starting savings, and the chances with and without cuts; saved results are listed below and can be deleted.

A run stays on screen until NeWT is closed. Deleting a saved result asks first.

A run shows:

1. Four figures: chance with random markets; past starting years in which the money lasts ("n of m"); both without cuts; typical years with cuts, the longest run of them, and the typical age at which money runs out in failing runs.
2. One chart of savings by age, with a retirement marker and a **Random markets / Past markets** switch. Random shows good (90th percentile), typical (median) and bad (10th). Past shows the best, middle, bad (10th percentile), worst and a picked retirement year, each named in the legend with what is left, or the age the money runs out. Years are ranked by that age, then by what is left. A **10Y / 20Y / 30Y / All** switch (default All) sets the width shown; a narrower chart moves sideways by dragging, swipe, wheel or scrollbar, as in [spec 030](030-projections.md). The top of the savings axis is 1.4 times the highest line other than the good or best one (which may run off it), rounded up. Past markets show the typical random years until retirement.
3. **Retirement age against spending:** 5 × 5, ages at −5, −2, 0, +3, +5 from the plan's and total spending at 5/6, 11/12, 1, 13/12 and 7/6 of it, random markets, with the plan's rule. Extra or reduced spending changes nice-to-have first. A cell is green from 85%, yellow from 65%, else red. The plan's own cell shows the same figure as the first of the four (from the 10,000 runs).

Without a birth year, retirement age or spending, Run is disabled and one line says what is missing.

## How it is worked out

All in `newt-core`, in today's money, with `Decimal`.

- **Start:** what every class not left out is worth today, home accounts excluded, liabilities netted as Allocation does.
- **Years:** one for each age from today's up to, not including, "Money must last to age". A retirement age already reached means retiring now.
- **A year:** before retirement, `(savings + saving) × (1 + return)`. From retirement, `(savings − draw) × (1 + return)`. The run fails in the year a draw above zero takes all that is left (`savings − draw ≤ 0`), or, before retirement, a negative saving does.
- **Draw:** `(spending − pensions × (1 − rate)) ÷ (1 − rate × taxed share)`, not below zero: pensions are taxed first, and only what they don't cover comes out of savings. The taxed share is the share of today's investable money outside tax-free accounts. Pensions follow spec 043 (ages, and reduced for inflation when they don't rise).
- **Cut rule:** in retirement, when savings are at least the set percentage below their highest value since retiring, nice-to-have is reduced by the set percentage for that year. With a large pension a cut can have no effect; a year counts as cut only when the draw is lower.
- **Today's mix:** each behaviour's share of the money not left out; a class netted below zero by a debt counts as a negative share.
- **My targets:** the target set in force, as shares of net worth (a class's target less what its classes take stays with it). The part of a class's target that is the home today (counting the classes below it) is left out with the home, what a class's targeted classes don't take is split as the rest of it is held, classes left out are dropped, and the rest adds up to 100%. Starting savings are the same as with today's mix.
- **Return of a year:** the mix's weighted return for one history year, taken after that year's inflation (`(1 + return) ÷ (1 + inflation) − 1`), less the "lower than history" figure. Every class takes the same year, so a crash hits them together. Rent is the real estate source's cash rate added to the home price change: the source each class is in, weighted by what it holds, and the first real estate source for a class in none (none: no rent). Bigger swings is `mean + 1.5 × (return − mean)` of US stocks, floored at −100%.
- **Random markets:** 10,000 runs (3,000 per grid cell), each built from 5-year blocks of consecutive history years picked at random, wrapping from the last year to the first. A fixed seed, so the same inputs give the same answer.
- **Past markets:** from the retirement year, starting at the median savings at retirement from the random runs, one run for every history year with enough years after it. A picked year with too few shows what happened and says how many years it covers.

## Data

- History: one file in `newt-core` (`market_history.rs`), a row per year from 1928 to 2025: US large-company stocks with dividends, 10-year Treasury bond, 3-month T-bill, gold, US home prices (all nominal) and US inflation.
  - Returns from [Aswath Damodaran's historical returns](https://pages.stern.nyu.edu/~adamodar/New_Home_Page/datafile/histretSP.html). The author states [no conditions](https://pages.stern.nyu.edu/~adamodar/New_Home_Page/datahistory.html) ("no strings attached", acknowledgement welcome); there is no formal licence. Credit the author in the file and in Details.
  - The figures are those of the author's workbook (retrieved 2026-12-10, kept by [datasets/us-asset-returns](https://github.com/datasets/us-asset-returns)). They match the web page except 2025 stocks (17.72% against 17.78%).
  - Inflation from the US consumer price index (public domain), December to December, as the workbook gives it.
- A migration: table `retirement_plans`, table `retirement_runs`, column `asset_classes.behaves_like`. Every write logged; all three in the JSON export.
- The starting classes get their behaviour by name when the database is first opened with the new version: Equities, Fixed income (or Bonds), Cash and Real estate.
- A deleted plan's saved results stay, under the name the plan had.
- `newt-cli simulate` runs a saved plan, or one given by its options (amounts in CAD, rates in percent): chances, past markets and the grid. `--save-plan` keeps the plan and `--save-result` the result. See `--help`.
- The chat's retirement lookup returns the plans and saved results. The sample database has a made-up plan.

## Build plan

One short build step per pull request, each updating specs 031 and 043 where it changes what they say:

1. Shorter screen (removals, four figures, Setup), PDF, chat lookup and Help.
2. History file, simulation in the core with tests, migration and a `newt-cli simulate` command.
3. Your plan and Simulation on screen, chart, saved results, chat lookup and Help.

## Acceptance criteria

- [x] Screen as above
- [x] Core tests with made-up history and round numbers: a year's arithmetic, cut rule, tax, pensions, failure age, past years, same seed same answer
- [x] `cargo fmt`, `cargo clippy -- -D warnings`, `cargo test --workspace`, `npm run check` and `npm run test` pass
- [x] Docs updated

## Open questions

None. The owner approved the pictured screen with its removals, including the age switch. Non-US stocks behave like US stocks for now: the one long free source of other countries ([JST Macrohistory](https://www.macrohistory.net/database/)) is non-commercial use only and stops at 2020.

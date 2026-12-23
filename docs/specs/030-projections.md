# 030: Projections

Status: Done
Phase: 3
Depends on: [029 goals](029-goals.md) (built), [PHASE_3_PLAN.md](../PHASE_3_PLAN.md) (step 2)
Last updated: 2026-12-23

## Goal

The owner sees net worth carried forward, with and without further saving, against a target they can change. It replaces the spreadsheet's Target tab.

## Background

- The spreadsheet charts net worth against a future value projection from a starting plan, a coast curve (no further savings), yearly goals and a typed target. See [SPREADSHEET.md](../SPREADSHEET.md).
- Net worth on a date comes from the core ([spec 005](005-calculations.md)). Net worth targets come from Goals ([spec 029](029-goals.md)).

## Scope

In: the Projection screen and its saved fields.

Out: a target worked out from a retirement income (retirement levels, step 3); lines typed by hand ([spec 033](033-series.md)); inflation.

## Design

### Screen

The sidebar gains **Projection**, after Goals (`/projection`). Top to bottom:

1. A **1Y / 3Y / 5Y / 10Y / 20Y** switch, starting at 5Y: how many years ahead of today the chart looks. It shows as many years back, but no earlier than the first history, plan or series date.
2. Three figures: **Today** (net worth), **Reach target, still saving** and **Reach target, coasting**, each as `2041 · age 51` (age only with a birth year), `Already there`, or `Not within 100 years`. Without a target they say `Type a target`.
3. Three fields: **Target**, **Saving per year**, **Growth per year**. The chart follows as they are typed; a field is saved when it is left or Enter is pressed. A refused value is named beside its field and the chart keeps the last good figures. Under them: "Coast = you stop saving today and your money just grows."
4. **Details…**: **Original plan from** (year), **Starting with**, **Plan saving per year**, **Plan growth per year**, **Birth year**, and a note that inflation is not included.
5. The chart: **Actual**, **Still saving**, **Coast**, **Original plan** (faint), **Yearly goals** (points) and **Target** (flat line). The target line never stretches the amount axis; when it is above the chart, a note under the chart says so.

### Figures

- **Actual:** net worth on each entry date, snapshot date and today.
- **Still saving** and **Coast** start at today's net worth. Each later point is one year on: `previous × (1 + growth) + saving`, with no saving for coast. The reach year is the calendar year of the first point at or above the target.
- **Original plan:** the same formula from 1 January of its start year and starting amount. It shows only when both are set.
- **Yearly goals:** each goal set's net worth target from Goals, at its date.
- Arithmetic is exact decimal, done in the core. Growth compounds yearly.

### Currency

The screen follows the dashboard's CAD/USD choice. Amounts are typed and shown in it, and each keeps the currency it was typed in ([spec 032](032-display-currency.md)). Actual uses each date's exchange rate; typed figures and goals convert at the latest rate, and the lines are carried forward from them. A missing rate is named; dates without one are left out.

### Data

Fields are stored as exact decimal text (CAD, or marked `USD`, spec 032), in `settings` rows, so they are logged, exported and backed up with the database: `projection_target`, `projection_saving`, `projection_growth`, `projection_plan_year`, `projection_plan_amount`, `projection_plan_saving`, `projection_plan_growth`, `projection_birth_year`. Rates are fractions. No migration. Nothing is preset except growth, which shows 6% until changed; an empty saving counts as zero.

Limits: target above zero; growth from -50% to 100%; saving may be negative (drawing down); years from 1900 to this year.

### Command line

`newt-cli projection --db <path>` prints the saved fields. With any of `--target`, `--saving`, `--growth`, `--plan-year`, `--plan-amount`, `--plan-saving`, `--plan-growth`, `--birth-year` it saves those and keeps the rest.

The sample database has made-up values for every field.

## Acceptance criteria

- [x] Screen, chart and fields as above, with made-up data in tests
- [x] Core tests for the formula, reach years, saved fields, currency and refused values
- [x] `cargo fmt`, `cargo clippy -- -D warnings` and `cargo test` pass
- [x] Docs updated

## Open questions

None.

# 030: Projections

Status: Done
Phase: 3
Depends on: [029 goals](029-goals.md) (built), [PHASE_3_PLAN.md](../PHASE_3_PLAN.md) (step 2)
Last updated: 2026-12-26

## Goal

The owner sees net worth carried forward, with and without further saving, against a target they can change. It replaces the spreadsheet's Target tab.

## Background

- The spreadsheet charts net worth against a future value projection from a starting plan, a coast curve (no further savings), yearly goals and a typed target. See [SPREADSHEET.md](../SPREADSHEET.md).
- Net worth on a date comes from the core ([spec 005](005-calculations.md)). Net worth targets come from milestones ([spec 037](037-milestones-from-allocation.md)).

## Scope

In: the Charts screen, the projection chart and its saved fields, and the dashboard's charts at full size.

Out: a target worked out from a retirement income (retirement levels, step 3); series, typed or calculated ([spec 033](033-series.md)); inflation.

## Design

### Screen

The sidebar has **Charts**, after Targets (`/charts`). It holds the projection, then, under a horizontal rule, every dashboard chart at full size, and last the income charts ([spec 036](036-income.md)) under **Income**:

1. **Net worth over time** as on the dashboard ([spec 011](011-dashboard.md)), with its own range and **Hover values** switch.
2. Under the heading **Trends**, one card per Trends card ([spec 011](011-dashboard.md), [spec 024](024-charts.md)), full width and one below the other, in the dashboard's order, each with its title and summary line, and its table where the dashboard's card has one. Each card has its own **1Y / 3Y / 5Y / All** switch beside its title (default All), which changes that card alone; **Allocation by class** is today's only and has none. A card with nothing to draw in its chosen range stays in place with its switch and "Nothing in this range." The notes about left-out figures describe the All range. Every card with something to draw over All is shown, those hidden on the dashboard too. **Assets and appreciation** and the two allocation cards have a legend under the chart. The heading is left out when there is no card.

**Sections.** **Projection**, **Net worth over time**, **Trends** and **Income** each sit under a heading that closes and opens it (▾ open, ▸ closed); the headings replace the titles inside the projection and the net worth chart. All are open at first, and which are closed is remembered on this computer. A link to a chart opens its section for that visit without changing what is remembered. The chart area is left out when there are no entries; the income charts show whenever there are income years. The core's `charts_screen` returns what `dashboard_screen` does, with no card hidden.

**Panning.** When a chart's range is 1Y, 3Y or 5Y and history is longer than that, the chart can be moved left and right through all of history, keeping its width: by dragging it, by a sideways swipe or wheel over it, or with the scrollbar under it. Up and down scrolling still scrolls the page. It opens at the latest, on exactly the dates of its range, and moves alone. Picking another range, or switching currency, goes back to the latest; any other change on the screen leaves it where it was. A column chart with only one column in its range opens on two, so it can be moved. The amount axis fits all of history, so it stays still while the chart moves. The title's summary line still describes today, and the table lists all of history. All has nothing to move. The dashboard's large net worth chart pans too ([spec 011](011-dashboard.md)); its Trends cards don't.

The projection pans the same way. It opens on the picked years either side of today and moves back to the first history and ahead to what **20Y** shows, so there is nothing to move on 20Y. Unlike the other charts its amount axis refits to the lines on screen as it moves, because the far years are many times larger than the near ones; an end fitted this way has no label. "The target is above the chart" goes by what is on screen. The core is asked for the picked years and for 20, and the second is drawn.

A link from a dashboard chart (`/charts?chart=<key>&range=<range>`) scrolls to that chart once the screen has loaded, with that chart's own switch on the range it had on the dashboard; the other charts stay on All. The keys are the card keys of spec 024 and `net-worth`. A key with nothing to draw leaves the screen at the top.

The projection is headed **Projection**, with the line "Your milestones and series from Targets, beside your net worth." Top to bottom:

1. Four figures: **Today** (net worth), **Reach target, still saving**, **Reach target, coasting** and **Reach target, trendline** (the first year the Trend line is at or above the target). The reach figures each read `2041 · age 51` (age only with a birth year), `Already there`, or `Not within 100 years`. Without a target they say `Type a target`. With no trend (see Figures), the trendline figure says `Under a year of history`. Neither the year switch nor switching the line off changes it.
2. Three fields: **Target**, **Saving per year**, **Growth per year**. The chart follows as they are typed; a field is saved when it is left or Enter is pressed. While a field is empty the chart keeps its saved figure. Leaving **Growth per year** or **Saving per year** empty puts the saved figure back (type 0 for none); leaving **Target** or **Birth year** empty removes it. A refused value is named beside its field and the chart keeps the last good figures. Under them: "Coast = you stop saving today and your money just grows."
3. **Details…**: **Birth year**, what Trend is, and a note that inflation is not included.
4. The chart card. At its top, the line names and, at the top right, a **1Y / 3Y / 5Y / 10Y / 20Y** switch, starting at 5Y: how many years ahead of today the chart looks. It shows as many years back, but no earlier than the first history or series date.
5. The chart: **Actual**, **Trend**, **Still saving**, **Coast**, **Milestones** (points), **Target** (flat line) and each series. With a birth year, each year on the time axis has the age reached that year under it (`age 41`), worked out as on the reach figures; month labels have none. The target line never stretches the amount axis; when it is above the chart, a note under the chart says so.
6. **+ Add series**, which opens the new series form on Targets ([spec 033](033-series.md)).

Each line's name is a button that switches the line off (struck through) and on. A line switched off takes no part in the amount axis; the figures above the chart don't change. A button shows its line's mark: a diamond for the milestones, which are drawn as diamonds, and a short bar for a line. The typed target has no button: it is always drawn and is labelled on its line. The choice is remembered on this computer only (`local_settings`, `projection_hidden_series`).

### Figures

- **Actual:** net worth on each snapshot date and today, as the net worth chart draws it ([spec 011](011-dashboard.md), Points): balances entered between snapshots make no point, and history from before the first snapshot keeps its entry dates.
- **Trend:** where net worth goes if it keeps moving as the logged history has. Nothing typed on the screen or on Targets changes it. It is the least-squares curve `a + slope × years + bend × years²` through **all** of Actual's points, whatever the year switch shows, carried on from today's net worth: `n` years on it is `today + slope × n + bend × n²`, with `slope` and `bend` read at today. It curves only when history spans at least two years, has a point in the middle third of that span and is speeding up. Otherwise (too short or bunched to fix a curve, or a fitted curve that bends down and would turn around, or one falling today) the least-squares straight line is used. Today counts as history only when it is a point in its own right, as a snapshot date (or an entry date before any snapshot). With under a year of history no trend is drawn, and it is left out of the line names. The line names call it just `Trend`. It has a point a year, is drawn dashed in Actual's colour, and stays when Actual is switched off.
- **Still saving** and **Coast** start at today's net worth. Each later point is one year on: `previous × (1 + growth) + saving`, with no saving for coast. The reach year is the calendar year of the first point at or above the target.
- **Milestones:** each milestone's net worth target ([spec 037](037-milestones-from-allocation.md)), at its date.
- Arithmetic is decimal, never floating point, and done in the core; powers over part years are approximate. Growth compounds yearly.

### Currency

The screen follows the dashboard's CAD/USD choice. Amounts are typed and shown in it, and each keeps the currency it was typed in ([spec 032](032-display-currency.md)). Actual uses each date's exchange rate; typed figures and milestones convert at the latest rate, and the lines are carried forward from them. A missing rate is named; dates without one are left out.

### Data

Fields are stored as exact decimal text (CAD, or marked `USD`, spec 032), in `settings` rows, so they are logged, exported and backed up with the database: `projection_target`, `projection_saving`, `projection_growth`, `projection_birth_year`. Rates are fractions. No migration. The birth year can also be typed on Retirement ([spec 043](043-pensions.md)). Nothing is preset except growth, which shows 6% until changed; an empty saving counts as zero.

Limits: target above zero; growth from -50% to 100%; saving may be negative (drawing down); years from 1900 to this year.

### Command line

`newt-cli projection --db <path>` prints the saved fields. With any of `--target`, `--saving`, `--growth`, `--birth-year` it saves those and keeps the rest.

The sample database has made-up values for every field.

## Acceptance criteria

- [x] Screen, chart and fields as above, with made-up data in tests
- [x] Core tests for the trend, the formula, reach years, saved fields, currency and refused values
- [x] `cargo fmt`, `cargo clippy -- -D warnings` and `cargo test` pass
- [x] Docs updated
- [x] A 1Y, 3Y or 5Y chart on the Charts screen pans through history (component and flow tests)

## Open questions

None.

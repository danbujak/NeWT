# 033: Your own series

Status: Done
Phase: 3
Depends on: [030 projections](030-projections.md), [032 display currency](032-display-currency.md)
Last updated: 2026-12-23

## Goal

The owner keeps any number of named series and sees them plotted beside net worth on the projection chart ([spec 030](030-projections.md)). A series is either dated values typed by hand or values worked out from a starting amount, a yearly saving and a growth rate.

## Background

The spreadsheet's Target tab has, on its charts, a column of dated values typed by hand (a friend's net worth) and a future value curve from a starting plan. Both are used in no other calculation. A series is the general form of them: a friend's figures, a benchmark, an old plan or a what-if.

## Scope

In: the Targets screen's series; creating, editing and deleting series; the two calculated kinds.

Out: any figure comparing a series with net worth; carrying a typed series forward; series on other charts; bringing a series in from a file; other growth models.

## Design

### Screen

The sidebar has **Targets**, after Allocation (`/targets`). It holds the **Milestones** section ([spec 029](029-goals.md)) and one section per series, oldest first. **Milestones** and typed series start closed.

- **+ Add series**, at the top right, opens the new series form above the series sections. **+ Add series** on Charts goes to Targets with the form open.
- A series' section has its name with its line's colour, a line saying what it is ("7 typed points", or "From 2027-01-01 with $500,000 · $40,000 a year, up 5% yearly · 6% growth"), **Edit points** (typed) or **Edit** (calculated), and **Delete**. A typed series opens to a table of its points, Date and Value, newest first. A calculated series has nothing to open: the line saying what it is gives the whole formula, and its values are only plotted on Charts, never listed.
- The form asks for the kind first: **Typed points**, **Steady saving** or **Rising saving**, then **Name**.
  - Typed points: Date and Value rows. **+ Add point** and **Remove** change the rows.
  - Steady saving: **Start date**, **Starting amount**, **Saving per year**, **Growth per year**.
  - Rising saving: the same, and **Saving goes up each year by**.
- Editing keeps a series typed or calculated; a calculated one can be switched between steady and rising.
- While a form is open, the other **Edit** buttons are off. **Save** writes all of it at once.
- **Delete** asks first: "Delete this series and its points?" for typed points, "Delete this series?" for a calculated one.

### Rules

- A series needs a name.
- Typed points: a new row with nothing in it is ignored; a saved point is taken out with **Remove**, not by clearing it. Any other row needs a date (years 1900 to 2200) and an amount; zero and negative amounts are allowed. A series has at most one point on a date. It may have none.
- Calculated: needs a start date (years 1900 to 2200) and a starting amount. An empty saving or growth counts as zero; rates run from -50% to 100%; the saving may be negative. Each year on from the start date is `previous × (1 + growth) + saving`; with a rise, the saving is then multiplied by `1 + rise`.
- A typed series' line runs from its first point to its last and is never carried forward, with a dot at each typed point. A calculated series' line runs from its start to the edge of the chart, without dots.
- Values are typed in the currency on view and keep it ([spec 032](032-display-currency.md)). A typed point in the other currency is converted at the rate on its date (today's for a future date), or failing that today's. A calculated series' amounts convert at the latest rate and the line is carried forward from them. Without a rate the figure is left out and the screen says so.
- A series is not part of net worth and changes no other figure.
- The chart's amount axis fits the lines that are on. A series can make the chart look further back, within the years-ahead switch.
- Colours follow the order the series were made in.

### Data

Migration 0009 adds `series` (`id`, `name`) and `series_points` (`id`, `series_id`, `date`, `value` as exact decimal text, `USD n` for USD), both soft deleted and written through the logged write path. Migration 0010 adds to `series`: `start_date`, `start_amount`, `saving` (amounts as exact decimal text, `USD n` for USD), `growth` and `saving_raise` (fractions). All five are empty for a typed series. The JSON and CSV exports include them (export format 8).

**The original plan.** Before calculated series, one "original plan" was kept in the `settings` rows `projection_plan_year`, `projection_plan_amount`, `projection_plan_saving` and `projection_plan_growth`. Opening a database where a start year and starting amount are set writes a safety backup (`newt-before-plan-to-series-…`, in the backup folder), then, in one logged write, makes a series named **Original plan** from 1 January of that year with the same figures and currencies, and empties the four rows. Restoring an older backup does the same.

The sample database has two made-up series: "Baseline" (typed) and "Early plan" (calculated).

## Acceptance criteria

- [x] Typed and calculated series can be made, edited and deleted on Targets
- [x] Sections that open start closed; **+ Add series** on Charts opens the form on Targets
- [x] An original plan carries over with the same figures, after a backup
- [x] Core tests for saving, refused input, currency, the carried-forward values and the carry-over; UI tests for the screen
- [x] `cargo fmt`, `cargo clippy -- -D warnings`, `cargo test`, `svelte-check` and the UI tests pass
- [x] Docs updated

## Open questions

None.

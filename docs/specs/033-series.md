# 033: Your own series

Status: Done
Phase: 3
Depends on: [030 projections](030-projections.md), [032 display currency](032-display-currency.md)
Last updated: 2026-12-23

## Goal

The owner types a named series of dated values and sees it plotted beside net worth on the Projection screen.

## Background

The spreadsheet's Target tab has a column of dated values typed by hand, plotted on its charts and used in no calculation: a friend's net worth. A series is the general form of it. It can be a friend's figures, a benchmark or an old plan.

## Scope

In: creating, editing, switching off and deleting series on the Projection screen.

Out: any figure comparing a series with net worth; carrying a series forward; series on other charts; bringing a series in from a file.

## Design

### Screen

On Projection ([spec 030](030-projections.md)):

- Above the chart: **Your series**, one switch per series with its line's colour, and **+ New series**.
- On the chart: each series that is on, as a solid line with a dot at each typed point. It runs from its first point to its last and is never carried forward.
- While a form is open, **+ New series**, the other **Edit points** buttons and the switch of the series being edited are off.
- Below the chart, for each series that is on: its name, **Edit points**, **Delete series** and a table of Date and Value, newest first.
- **+ New series** opens a form with Name and one Date and Value row. **Edit points** shows the same form filled in. **+ Add point** and **Remove** change the rows; **Save** writes all of it at once.
- **Delete series** asks first: "Delete this series and its points?"

### Rules

- A series needs a name. A new row with nothing in it is ignored; a saved point is taken out with **Remove**, not by clearing it. Any other row needs a date (years 1900 to 2200) and an amount; zero and negative amounts are allowed.
- A series has at most one point on a date. It may have none.
- Values are typed in the currency on view and keep it ([spec 032](032-display-currency.md)). Another currency is converted at the rate on the point's date (today's for a future date), or failing that today's. Without a rate the point is left out and the screen says so.
- A series is not part of net worth and changes no other figure.
- The chart's amount axis fits the series that are on. A series can make the chart look further back, within the years-ahead switch.
- Switching a series off is remembered on this computer only (`local_settings`, `projection_hidden_series`).
- Colours follow the order the series were made in.

### Data

Migration 0009 adds `series` (`id`, `name`) and `series_points` (`id`, `series_id`, `date`, `value` as exact decimal text, `USD n` for USD), both soft deleted and written through the logged write path. The JSON and CSV exports include both (export format 7).

The sample database has one made-up series, "Baseline".

## Acceptance criteria

- [x] A series can be made, edited, switched off and deleted on Projection
- [x] Its line shows the typed points and stops at the last one
- [x] Core tests for saving, refused input, currency and the chart line; UI tests for the screen
- [x] `cargo fmt`, `cargo clippy -- -D warnings`, `cargo test`, `svelte-check` and the UI tests pass
- [x] Docs updated

## Open questions

None.

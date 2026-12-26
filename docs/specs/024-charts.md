# 024: Charts and choosing the dashboard's charts

Status: Done
Phase: 2
Depends on: [spec 011](011-dashboard.md) (dashboard and Trends), [spec 005](005-calculations.md) (growth, book value and appreciation), [spec 022](022-allocation-tab.md) and [spec 023](023-set-targets.md) (allocation in the core)
Last updated: 2026-12-22

Build plan: [024-charts-plan.md](024-charts-plan.md).

## Goal

Finish the dashboard so it can replace the spreadsheet's Summary charts: year-over-year growth over time, property and vehicles as book value plus appreciation, the split by asset class as a pie, and how that split has moved over time. The owner also chooses which charts the dashboard shows.

## Background

- The dashboard, its range switch and the Trends carousel: [spec 011](011-dashboard.md). Each trend card is a small chart over the range chosen on the Trends switch. "Choose charts" was reserved there and in [spec 002](002-ui-mockups.md), and is [BACKLOG.md](../BACKLOG.md) #7.
- Growth figures per snapshot (`HistoryRow.yoy_percent`), book value and appreciation of a valuation (`Valuation::book_value`, `Valuation::appreciation`), and allocation by asset class on a date (`Ledger::allocation`): [spec 005](005-calculations.md), [spec 017](017-holdings-model.md) and [spec 018](018-holdings-core.md).
- Rules that already apply to every chart: the core works out what a chart shows and the UI only maps fields; amounts cross as `Amount`; chart numbers travel as decimal strings; a date with a missing FX rate is left out with a note, never guessed ([spec 011](011-dashboard.md), "Decisions made in this spec" 2 and 4).
- The charts read the core's results (net worth, book value, allocation) and never entry parts directly, so they keep working unchanged when holdings or another record becomes the source of an entry's balance.

## Scope

In:
- Four new chart cards in the Trends carousel: **Year-over-year growth**, **Assets and appreciation**, **Allocation by class** (pie) and **Allocation over time**.
- A **Choose charts** button on the Trends section: tick which cards show. Every card is selectable, the existing ones (one per asset type, Total debt, Change at each snapshot) included. The choice is kept per computer.

Out (and where it goes instead):
- A separate horizon selector for the Trends ([BACKLOG.md](../BACKLOG.md) #25), the shorter trend summaries (#26) and wrap-around arrows (#27), since built and described in [spec 011](011-dashboard.md), and a colour per account type (#23). Class colours here come from a palette by position, not from type colours.
- Allocation against targets as a chart, charts of one class's accounts, choosing the order of cards, and a chart for an arbitrary date: not planned.
- Charts on the allocation tab: the table there stays as built in spec 022.

## Design

The screens label an entry's book value "Cost basis" ([spec 007](007-accounts-screens.md)).

### Where the cards go

The Trends carousel keeps its order: one card per asset type, Total debt, Change at each snapshot, then the four new cards in the order below. All cards, new and old, are shown by default. A card that has nothing to draw is not offered or shown (for example Assets and appreciation when no entry has a book value, or Year-over-year growth when no snapshot has a yearly figure yet); it appears by itself once data exists.

### The four new cards

All use the display currency and the range of the Trends switch ([spec 011](011-dashboard.md): 1Y, 3Y, 5Y, All), except the pie. On the Charts screen each card has its own switch instead ([spec 030](030-projections.md)).

1. **Year-over-year growth.** One bar per snapshot in the range that has a yearly percentage (spec 005: net worth against net worth a year before, `None` in the first year or when the year-earlier net worth was zero). Bars are green for zero or more and red below, as in Change at each snapshot. The hover shows the date, the percentage with one decimal ("+12.3%") and the change in amount over the year ("+45,000.00 CAD"). Summary: "12.3% over the year before the last snapshot" (the last bar's figure).
2. **Assets and appreciation.** A stacked area over the same dates as the net worth chart ([spec 011](011-dashboard.md), Points) for the Trends range, in two series: **Book value** and **Appreciation**, from `Valuation::book_value()` and `Valuation::appreciation()` for each point, so it covers the assets that have a book value (property, vehicles), your share, after ownership. Appreciation can be negative (a car worth less than it cost) and then stacks below zero. The hover shows the date, book value, appreciation and their sum. Summary: "Worth 640,000.00 CAD now." (The split is in the hover and the table, so the small card stays uncluttered.) Loans against these assets are separate accounts and appear in Total debt, not here, as in the spreadsheet.
3. **Allocation by class** (pie). Today's allocation by top-level asset class, from `Ledger::allocation(today, currency)`: one slice per top-level class with a positive amount (Unclassified included, as a grey slice), the total of those in the middle, and a hover with the class, amount and share. The card's one summary line is "Today, by top-level asset class". Classes with a negative amount (more debt than assets) are left out of the pie and named in that line instead: "Not shown (debts exceed assets): Real estate (-12,000.00 CAD)." Shares are of the total shown by the pie. It is always today's allocation; the range does not apply. For another date, use the allocation tab. Missing rate today: the card shows the core's note instead of the pie.
4. **Allocation over time.** A stacked column per snapshot in the range, one segment per top-level class, each segment the class's share of net worth on that date, so a column totals 100%. Unclassified is a grey segment. A class that is negative on a date draws below zero. The hover shows the date and each class with its share and amount. Dates where a rate is missing are left out and counted in a note among the dashboard's other notes at the top of the page, as on the big chart. Summary: "Largest at the last snapshot, 2026-12-01: Equities 62.5%" (one short line; every class is in the hover and the table). A past date's Unclassified money is filled from the past mix ([spec 040](040-past-mix.md)); a column that includes any reads "≈" before its date in the hover and the table, "≈ Estimate" shows under the chart, and the summary's share reads "≈ 62.5%" when that class includes some.

Class colours come from a fixed palette, taken in the order of the classes' sort order (spec 017), with grey for Unclassified; the pie and the stacked columns use the same colour for the same class. If a class later gets its own colour (backlog #23's idea applied to classes), the palette lookup is the only code that changes.

### Choose charts

- A **Choose charts** button sits at the top right of the Trends section. It opens a small panel (a popover or dialog, as other screens use) with one checkbox per card, labelled with the card's title, in carousel order, and **Done**. Ticking or unticking saves at once and the carousel updates behind the panel.
- Choosing affects the dashboard only: the Charts screen shows every card ([spec 030](030-projections.md)). Every card can be hidden, including all of them; the section then says "No charts chosen." with the button still there. Hiding a card removes it from the carousel and its keyboard and swipe order; nothing else on the dashboard changes (the headline, What it's made of and the big chart always show).
- **Stored per computer**, in `local_settings` under `dashboard_hidden_charts`: a JSON list of the card keys the owner has *hidden*. Storing hidden cards (not shown cards) means a new asset type or a new chart shows up by itself. Keys: `type:<account type id>`, `debt`, `snapshot-changes`, `yoy`, `appreciation`, `allocation-pie`, `allocation-time`. A key that matches no card (a deleted type) is ignored and dropped the next time the list is saved. Missing or unreadable means nothing hidden. Like `dashboard_currency`, it is device-only, never synced or logged.
- The panel lists a card even when it has nothing to draw yet (marked "No data yet"), so a choice can be made before the data exists.

### Core

`screens::dashboard` is extended (no new module is required, but the new chart code may live in `screens/dashboard_charts.rs`).

- `DashboardScreen` gains `chart_choices: Vec<ChartChoice>`, with `key`, `title`, `shown` and `has_data`, one per card in carousel order, and `extra_charts: ExtraCharts` holding the four new cards' data (each `None` when hidden or without data). `trends` holds only the shown trend cards, and each `Trend` gains a `key`. Exact fields are in the build plan.
- `set_dashboard_hidden_charts(db, hidden: &[String]) -> ScreenResult<()>` saves the list (unknown keys are dropped, duplicates removed). The hidden list is read inside `dashboard_screen`, so the screen needs no extra call.
- The new cards use `Ledger::history` (yearly percentages), `Ledger::net_worth` (book value and appreciation at each point) and `Ledger::allocation` (the pie and the columns). They add no arithmetic rule of their own beyond formatting and rounding: shares are `Ledger::allocation`'s, rounded to one decimal for text only. Points are those of the net worth chart ([spec 011](011-dashboard.md)) for the Trends range for Assets and appreciation, and the snapshot dates in the range for the two allocation cards and for yearly growth.
- Percentages and amounts that are read go through the core's text; chart numbers are decimal strings.

### UI

- `charts.ts` gains option builders `yoyOption`, `appreciationOption`, `classPieOption` and `classHistoryOption`; they map fields and pick colours, no arithmetic.
- `Dashboard.svelte` renders the carousel from the screen's cards and adds the Choose charts button and panel (a small component, `ChartChooser.svelte`). The Tauri commands are `dashboard_screen` (with `trends_range`, spec 011) and the new `set_dashboard_hidden_charts`; bindings are regenerated.
- Every chart keeps an accessible label, and the new cards have a "Show as a table" fallback like the big chart where the hover is the only way to read numbers (every new card has one: the pie lists its slices, the stacked columns their segments with amounts, yearly growth its bars and assets and appreciation its points, in a collapsed `<details>`).

## Acceptance criteria

- [ ] Year-over-year growth has one bar per snapshot in the range with a yearly percentage, with the right sign colour, text and summary; snapshots in the first year and with a zero year-earlier net worth have no bar (core test on made-up data).
- [ ] Assets and appreciation: each point's book value plus appreciation equals the value of the entries that have a book value, in your share, matching `newt-cli`'s valuation for the same date; appreciation below zero is negative (core test).
- [ ] The pie has one slice per positive top-level class, Unclassified last and grey, slices add up to the total in the middle, negative classes are named in the card's summary line and left out of the pie (core test and component test).
- [ ] Allocation over time: each column's shares add up to 100% (to within the rounding of the text) with Unclassified included, a past snapshot uses that date's classification, and dates with a missing rate are left out and counted (core test).
- [ ] Every number on the new cards is the core's; every chart reads `Ledger::{history, net_worth, allocation}` and no entry parts (checked in review).
- [ ] The Trends range switch changes the points of the three range-based cards and not the pie (component test).
- [ ] A card with nothing to draw is not shown in the carousel and is marked "No data yet" in the chooser.
- [ ] Choose charts: unticking a card removes it at once, ticking brings it back; the choice survives closing and reopening the app; a new asset type shows by default; a key for a deleted type is ignored; hiding every card shows "No charts chosen." (and "None of the chosen charts has data yet." when the cards left have no data) (core tests for the setting and for `chart_choices`; component test for the panel; a Playwright flow: open the dashboard, hide two cards, reload, see them still hidden).
- [ ] The CAD / USD switch changes every amount on the new cards (component test).
- [ ] Missing rate today: the pie card shows the note; the other cards are unaffected (core test).
- [ ] `cargo fmt`, `cargo clippy -- -D warnings`, `cargo test`, `npm run check`, `npm run test` and `npm run test:e2e` pass, and `bindings.ts` is current.
- [ ] Docs updated: spec 011 (Trends and the reserved button), spec 001's list of `local_settings` keys, ARCHITECTURE, the specs index, PHASE_2_PLAN (step 7 built), BACKLOG #7 Done.
- [ ] Manual check, with the phase 2 check: open the dashboard on the real database; compare the pie and the last column with the allocation tab for the same date; compare the Assets and appreciation total with the spreadsheet's Asset plus Appreciation for a snapshot; hide a chart, quit and reopen.

## Decisions made while writing this spec

These fit decisions already recorded, so they were decided here rather than asked:

1. **New charts are cards in the Trends carousel**, not new sections, so Choose charts has one place to work and the dashboard stays one screen. The existing "What it's made of" ring (by account type) and the big chart always show.
2. **Hidden cards are stored, not shown cards**, so new types and charts appear by default.
3. **The pie is today's allocation only** and ignores the range, because a pie of a past date is what the allocation tab already offers; "over time" is the stacked columns.
4. **Allocation over time uses snapshot dates**, the dates the owner compares, as spec 022 does; Assets and appreciation uses the big chart's points, as balances change between snapshots.
5. **Yearly growth is bars, one per snapshot**, because the figure only exists at snapshots (spec 005).
6. **Assets and appreciation covers assets with a book value only**, as the spreadsheet's Asset and Appreciation rows do; loans stay in Total debt.
7. **Negative classes are left out of the pie** with a note, because a pie of a negative slice is meaningless; the stacked columns show them below zero.

## Open questions

None. Everything above follows from the spreadsheet's Summary charts and decisions already recorded.

## Lesson

None planned (no new lessons are being written for now).

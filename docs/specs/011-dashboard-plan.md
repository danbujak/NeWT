# 011 build plan: dashboard and charts

Built as described, with two small differences: the chart components use `$derived` values instead of `{@const}` tags, and the Playwright flow test for the opening screen moved from `accounts.spec.ts` into `dashboard.spec.ts`. How to implement [spec 011](011-dashboard.md). The spec is the source of truth for behaviour; this plan says where each piece goes, in the order to build it. One branch, one PR against `main`, squash merged. Paste a short version of this plan into the PR description and link this file.

Before starting, read [AGENTS.md](../../AGENTS.md), spec 011, the Dashboard and Account detail parts of [spec 002](002-ui-mockups.md), and open the [mockups](../mockups/index.html) (its `dashboard()` and `account()` functions show the intended layout and CSS classes). Then read the code this builds on:

- `crates/newt-core/src/calc.rs`: `Ledger::net_worth`, `Valuation::rollup`, `Ledger::growth`, `Ledger::checkin_dates`, `years_before`.
- `crates/newt-core/src/screens/mod.rs` (`Amount`, `ScreenError`, `parse_*`, `pair_texts`, `today`), `screens/accounts.rs` (`entry_total`, `signed`, how missing rates are collected and reported), `screens/update_all.rs` (`signed_amount`).
- `app/src/lib/AccountsList.svelte` and `AccountDetail.svelte` (how a screen loads, shows errors and uses `Amount.svelte`), `RecordSnapshot.svelte`, `Sidebar.svelte`, `api.ts`, `testing.ts`, and `app/tests/fakes.ts`.

## Build environment notes

- The Rust tests need `app/build/` to exist: run `npm run build` in `app/` once, or create an empty `app/build/index.html`.
- On a Linux container, compiling `newt-app` needs `apt-get update && apt-get install -y libwebkit2gtk-4.1-dev libgtk-3-dev`.
- Playwright in a container: use the preinstalled Chromium (`/opt/pw-browsers/chromium`) instead of running `playwright install`.
- Svelte here is new enough that `{@const}` is deprecated: use `{const x = $derived(...)}`.
- Regenerate the bindings with `cargo test -p newt-app -- --ignored write_bindings` after changing commands.

## Step 1: small core helpers

- `crates/newt-core/src/calc.rs`: make `years_before` `pub` (the dashboard uses it for range starts) and re-export it if `calc` items are re-exported from `lib.rs`. No behaviour change.
- Move `signed_amount` from `screens/update_all.rs` to `screens/mod.rs` as `pub(super) fn signed_amount`, and update its users. No behaviour change.
- Add to `screens/mod.rs`: `pub(super) fn missing_rate_note(pairs: &[(Currency, Currency)], date: NaiveDate) -> String` ("No USD to CAD rate on or before 2026-12-20."; several pairs joined as "No USD to CAD or EUR to CAD rate on or before …"), with a unit test. The accounts list keeps its own wording; don't change it in this PR.
- Add to `screens/mod.rs`: `pub(super) fn dashboard_currency_code(field: &str, text: &str) -> ScreenResult<Currency>`: trims, upper-cases, and accepts only CAD and USD, else `ScreenError::field(field, "Pick CAD or USD.")`. Used by `dashboard_screen` and `set_dashboard_currency`.
- Add to `screens/mod.rs`: `pub(super) fn whole_percent(fraction: Decimal) -> String` (`0.1234` → `"12%"`, rounded half away from zero, `-0` shown as `0%`), with a unit test.

## Step 2: `screens::dashboard` types (core)

New file `crates/newt-core/src/screens/dashboard.rs`; in `screens/mod.rs` add `mod dashboard;` and `pub use dashboard::*;`. Every struct derives `Clone, Debug, PartialEq, Eq, Serialize` and `#[cfg_attr(feature = "specta", derive(specta::Type))]`, like the other screen structs. Dates are `YYYY-MM-DD` strings; amounts are `Amount`.

```rust
pub struct DashboardScreen {
    pub today: String,
    pub display_currency: String,
    pub range: String,                      // "1y" | "3y" | "5y" | "all", as asked
    pub has_accounts: bool,                 // any live account, open or closed
    pub has_entries: bool,                  // any live entry on or before today
    pub title: String,                      // "Your net worth is up 12% over the last year" or "Dashboard"
    pub last_snapshot: Option<String>,
    pub net_worth: Option<Amount>,          // None when today's valuation is missing a rate
    pub since_last_snapshot: Option<Amount>,// signed; None with no snapshot or a missing rate
    pub growth: Option<GrowthFigures>,      // None only when there is no snapshot
    pub composition: Option<Composition>,   // None when today's valuation is missing a rate
    pub chart: NetWorthChart,
    pub trends: Vec<Trend>,
    pub missing_rates: Vec<String>,         // today's missing pairs, "USD to CAD" (for tests and logic; not shown)
    pub notes: Vec<String>,                 // the full sentences the screen shows, in order
}

pub struct GrowthFigures {
    pub date: String,                       // the last snapshot
    pub since_previous: Option<Amount>,     // all signed
    pub over_year: Option<Amount>,
    pub per_month_2y: Option<Amount>,
    pub per_month_all_time: Option<Amount>,
    pub unavailable: bool,                  // a rate was missing: every figure is None and shows "Unavailable"
}

pub struct Composition {
    pub assets_total: Amount,               // sum of positive asset types (the ring's middle)
    pub rows: Vec<CompositionRow>,          // asset types, then liability types, value != 0
    pub net_worth: Amount,
}

pub struct CompositionRow {
    pub type_name: String,
    pub category: String,                   // "asset" | "liability"
    pub value: Amount,                      // negative for liabilities
    pub share: Option<String>,              // "42%" for positive asset types only
    pub in_ring: bool,                      // positive asset type
}

pub struct NetWorthChart {
    pub types: Vec<ChartType>,              // types shown, in list order
    pub points: Vec<ChartPoint>,            // oldest first
    pub left_out: u32,                      // dates left out for missing rates
}

pub struct ChartType { pub name: String, pub category: String }

pub struct ChartPoint {
    pub date: String,
    pub net_worth: Amount,
    pub by_type: Vec<Amount>,               // same order as `types`; zero where none
}

pub struct Trend {
    pub title: String,                      // type name, "Total debt", "Change at each snapshot"
    pub kind: String,                       // "line" | "bars"
    pub type_name: Option<String>,          // for the colour; None for total debt and bars
    pub summary: Option<TrendSummary>,      // None for bars
    pub points: Vec<TrendPoint>,
}

pub struct TrendSummary { pub latest: Amount, pub change: Amount /* signed */ }

pub struct TrendPoint {
    pub date: String,
    pub value: Amount,                      // bars: signed change
    pub since: Option<String>,              // bars only: the snapshot before
}

pub struct AccountChart {
    pub currency: String,
    pub owed: bool,                         // liability account
    pub has_book_value: bool,
    pub points: Vec<AccountChartPoint>,     // oldest first
}

pub struct AccountChartPoint {
    pub date: String,
    pub value: Amount,                      // entry total, account currency, before ownership, positive
    pub book_value: Option<Amount>,
}
```

Use `String` for `kind`, `category` and `range` (as the existing screen structs do for similar fields) unless a small enum with `#[serde(rename_all = "lowercase")]` is already the pattern nearby; either is fine if the bindings come out as string unions or strings.

## Step 3: `dashboard_screen` (core)

```rust
pub fn dashboard_screen(db: &Db, range: &str, display_currency: &str, today: NaiveDate) -> ScreenResult<DashboardScreen>
```

1. Parse `display_currency` with `dashboard_currency_code("display_currency", …)` (CAD or USD only). Parse `range`: `"1y" | "3y" | "5y" | "all"`, else `ScreenError::field("range", "Pick 1Y, 3Y, 5Y or All.")`.
2. `let ledger = Ledger::load(db)?;` and `let types = db.account_types()?` sorted by `sort_order` then name, as a lookup from `AccountTypeId` to name and category.
3. **Today.** `ledger.net_worth(today, cur)`. On `Ok(v)`: `net_worth = Amount::new(v.net_worth)`, and build the composition from `v.rollup(RollupBy::AccountType)` (see below). On `Err(Error::MissingFxRates { pairs, .. })`: `net_worth = None`, `composition = None`, `missing_rates = pair_texts(&pairs)`, and push `missing_rate_note(&pairs, today)` to `notes`. Other errors propagate.
4. **Last snapshot.** The latest `ledger.checkin_dates()` entry `<= today` (not the strictly-before `last_snapshot` helper in `update_all.rs`). `since_last_snapshot`: when both today and the snapshot date value, `signed_amount(today − snapshot)`.
5. **Growth.** `ledger.growth(today, cur)`: `Ok(Some(row))` → `GrowthFigures` from the row (all through `signed_amount`); `Ok(None)` → `None`; `MissingFxRates` → `Some(GrowthFigures { date: last snapshot, all figures None, unavailable: true })` plus the note "Growth figures need a USD to CAD rate on or before {date}." (the `date` from the error). **Title**: from `row.yoy_percent`: `Some(p)` → `"Your net worth is {up|down} {whole_percent(p.abs())} over the last year"` (`up` when `p >= 0`); otherwise `"Dashboard"`.
6. **Composition** (only on `Ok(v)`): for each type in list order whose rollup value is not zero: assets first, then liabilities. `assets_total` is the sum of positive asset values. `share = whole_percent(value / assets_total)` for positive assets when `assets_total > 0`. `net_worth` is `v.net_worth`. Add a unit test that rows sum to net worth.
7. **Chart dates.** Collect into a `BTreeSet<NaiveDate>`: every live entry date (`ledger` exposes entries per account through `latest_entry` only; add `pub fn entry_dates(&self) -> BTreeSet<NaiveDate>` to `Ledger` that returns all live entry dates), every check-in date, and `today`. Keep dates `<= today` and `>= first entry date` (no first entry → no points). Range start: `years_before(today, n)` for `1y/3y/5y`, none for `all`. With a start: drop dates before it, and insert the start itself when the first entry is before it.
8. **Values per date.** For each date, `ledger.net_worth(date, cur)`. Keep a `BTreeMap<NaiveDate, Valuation>` of successes; on `MissingFxRates` count the date as left out and record each pair with the latest date it was missing on. Other errors propagate. When any were left out, push one note: `"{n} date(s) left out: no USD to CAD rate on or before {date}."` (one clause per pair, joined with "; "). Set `chart.left_out = n`.
9. **Chart types and points.** `types` = every type (list order) whose rollup value is non-zero at some kept point. Each `ChartPoint` has `net_worth` and `by_type` in that order (zero `Money` in the display currency where the type has no value). Add a test that each point's `by_type` sums to its `net_worth`.
10. **Trends**, built from the kept points:
    - For each asset type in `types`: `kind = "line"`, `title` and `type_name` = the type name, points = that type's value at each point, summary = latest value and `signed_amount(latest − first)`.
    - If any liability type is in `types`: "Total debt", points = `v.liabilities()` (positive) at each point, same summary.
    - "Change at each snapshot": for each check-in date `d` in the range (`>= start`, `<= today`), with `p` the check-in date before it (from the full list, which may be before the range): if both `d` and `p` valued (value `p` separately if it isn't a kept point, using the same missing-rate handling but without counting it as left out), push `TrendPoint { date: d, value: signed_amount(nw(d) − nw(p)), since: Some(p) }`. Add the trend only when it has at least one point.
11. `has_accounts`: `db.accounts()` is not empty (live accounts). `has_entries`: `entry_dates` has a date `<= today`.

Valuing a few hundred dates against tens of accounts is fast; don't cache across calls.

## Step 4: `account_chart` and the currency setting (core)

```rust
pub fn account_chart(db: &Db, id: &str) -> ScreenResult<AccountChart>
```

Parse the ID as `account_detail` does, load the account, its type (for `owed`), the `Ledger`, and `db.entries_for_account(id)` sorted oldest first. For each entry: `entry_total(&ledger, e, e.date, Decimal::ONE, account.currency, &mut missing)`; skip the entry when `None`. Use the `entry_total(...)` result as is: liability entries are already stored as positive amounts owed (the core's `Ledger::net_worth` subtracts them), so don't apply `signed`. It is the same number as the Total column on the account screen. `book_value`: the entry's `book_value` as an `Amount` in the account's currency, if any. `has_book_value` is true when any point has one.

```rust
pub const DASHBOARD_CURRENCY_KEY: &str = "dashboard_currency";
pub fn dashboard_currency(db: &Db) -> ScreenResult<String>
pub fn set_dashboard_currency(db: &mut Db, currency: &str) -> ScreenResult<()>
```

`dashboard_currency` reads `db.local_setting(DASHBOARD_CURRENCY_KEY)`: `"CAD"` or `"USD"` as stored, anything else or missing → `"CAD"`. `set_dashboard_currency` checks the code with `dashboard_currency_code("display_currency", …)` and stores it with `db.write(|w| w.set_local_setting(DASHBOARD_CURRENCY_KEY, code))?` (`set_local_setting` is on `Writer`, not `Db`, in `store.rs`; reading needs `use crate::store::Queries`). `local_settings` rows are device-only and not logged in `changes`, by design (spec 001); check that the write path keeps it that way.

## Step 5: core tests

New `crates/newt-core/tests/dashboard.rs`, with its own small made-up fixture (or reuse `tests/support/fixture.rs` if it fits; extend it only in ways that keep the existing Update all and snapshot tests passing). Suggested fixture, all CAD except one USD account, rates 1 USD = 1.25 CAD on 2024-01-01 and 1.30 on 2025-01-01:

| Account | Type | Entries |
| --- | --- | --- |
| Chequing (Example Bank) | Cash | 2024-01-01: 1,000; 2025-01-01: 2,000; 2026-06-01: 3,000 |
| Brokerage (Example Broker) | Investment, USD | 2024-01-01: 1,000 USD; 2025-01-01: 2,000 USD |
| 12 Main St. | Property | 2024-01-01: 500,000, 50% yours, book 400,000 |
| Mortgage | Mortgage | 2024-01-01: 300,000, 50% yours |

Check-ins on 2024-01-01, 2025-01-01 and 2026-06-01. `today` = 2026-12-20. Expected (checked by hand): net worth 102,250 CAD on 2024-01-01 (1,000 + 1,000 × 1.25 + 250,000 − 150,000), 104,600 on 2025-01-01, 105,600 on 2026-06-01 and today; YoY at the last snapshot (2026-06-01, compared with 2025-06-01, which carries 2025-01-01 forward) is 1,000 / 104,600, so the title says "up 1%". Recheck every figure by hand before writing the test. Work every expected number out by hand in a comment above each test, as `tests/calculations.rs` does.

One test each:

1. Net worth today, `since_last_snapshot` and the four growth figures equal what `Ledger::net_worth` and `Ledger::growth` give for the same dates; the title says "up N%" from the YoY %.
2. Composition: asset rows then liability rows, shares as whole percents of positive assets, rows sum to net worth, `in_ring` only for positive assets.
3. Chart dates for `all`: exactly the entry dates, check-in dates and today. For `1y`: starts on 2025-12-20 (inserted), then 2026-06-01, then today. Each point's types sum to its net worth.
4. Trends: one line per asset type shown, Total debt positive, summaries (latest and signed change); snapshot bars with `since`. For `1y` there is one bar, 2026-06-01 since 2025-01-01 (the previous snapshot is before the range); for `all` there are two.
5. CAD and USD: the same screen in USD equals the CAD one converted by the ledger (compare with `Ledger::net_worth(date, USD)`), and every `Amount` has currency USD.
6. Missing rates, two separate setups. (a) Leave out the 2024-01-01 rate: 2024-01-01 can't be valued (rates are looked up on or before a date, in either direction, so later dates still value), that point is left out, `left_out` is 1 and the note names the pair; growth also needs 2024-01-01 (the start), so `growth.unavailable` is true with the growth note. (b) Store no USD/CAD rate at all: today gives `net_worth: None`, `composition: None`, `missing_rates == ["USD to CAD"]` and today's note, and every point from 2024-01-01 on is left out (they all hold the USD Brokerage), so the chart has no points.
7. Empty database: `has_accounts` false, no points, no trends, `growth` None, title "Dashboard". Accounts with no entries: `has_entries` false, net worth 0.
8. A bad `range` (`"2y"`) is an error on `range`; `"EUR"` as the display currency is an error on `display_currency`.
9. `account_chart`: the property has values and book values oldest first; the mortgage is `owed` with positive values; an entry with a part in another currency and no rate is skipped (add a 2023-06-01 Brokerage entry with a CAD part, before any rate); an unknown ID is an error.
10. `dashboard_currency` is CAD by default, USD after `set_dashboard_currency("usd")`, and `set_dashboard_currency("EUR")` is a field error that stores nothing.

## Step 6: Tauri commands and bindings (`app/src-tauri/src/lib.rs`)

Add, following the existing commands (`db.with(...)`, `screens::today()`):

- `dashboard_screen(db, range: String, display_currency: String) -> Result<DashboardScreen, ScreenError>`
- `account_chart(db, id: String) -> Result<AccountChart, ScreenError>`
- `dashboard_currency(db) -> Result<String, ScreenError>`
- `set_dashboard_currency(db, currency: String) -> Result<(), ScreenError>`

Add them to `collect_commands!` in `specta_builder`, regenerate `app/src/lib/bindings.ts`, and extend `commands_use_the_opened_database` (or add a test) so one new command is exercised.

## Step 7: ECharts and the chart component (UI)

- `cd app && npm install echarts@^6.1.0` (a runtime dependency; Apache-2.0 licence). Import only what is used: `use` and `init` from `echarts/core`, `LineChart`, `BarChart`, `PieChart` from `echarts/charts`, `GridComponent`, `TooltipComponent`, `GraphicComponent` from `echarts/components`, `SVGRenderer` from `echarts/renderers`, registered once with `use([...])`.
- `app/src/lib/echarts.ts`: the only file that imports ECharts. Exports `createChart(el: HTMLElement): { setOption(option: EChartsOption, opts?: { notMerge?: boolean }): void; resize(): void; dispose(): void }` (wrapping `echarts.init(el, null, { renderer: 'svg' })`) and the `EChartsOption` type. Component tests mock this module with `vi.mock`, so jsdom never runs ECharts.
- `app/src/lib/Chart.svelte`: props `option: (resolve: (cssVar: string) => string) => EChartsOption`, `label: string`, `height = 220`. Renders `<div role="img" aria-label={label} style="height:{height}px">`; on mount calls `createChart`, then `setOption(option(resolve), { notMerge: true })` in an `$effect` whenever `option` changes; a `ResizeObserver` calls `resize()`; a `matchMedia('(prefers-color-scheme: dark)')` listener re-runs `setOption` so colours follow the system; the cleanup disposes the chart and removes listeners.
- `resolve(cssVar)`: CSS variables here use `light-dark()`, so `getComputedStyle(...).getPropertyValue('--s-cash')` returns the unresolved text. Instead set a hidden element's `style.color = 'var(--s-cash)'` and read `getComputedStyle(el).color`. Accept both `'--s-cash'` and `'var(--s-cash)'` (what `typeColor` returns).
- `app/src/app.css`: add `--up: light-dark(#00804f, #3fd39a);` beside `--down` (copied from the mockups), and an `.up` text class beside the existing `.down` styles for the headline figures.
- `app/src/lib/charts.ts`: pure option builders, no arithmetic on amounts, values passed as the `Amount.amount` strings:
  - `netWorthOption(chart: NetWorthChart, resolve)`: `xAxis: { type: 'time' }`, `yAxis: { type: 'value', axisLabel: { formatter: compactTick } }`, one `line` series per type with `stack: 'types'`, `areaStyle`, `showSymbol: false`, colour `resolve(typeColor(name))`, data `[[point.date, point.by_type[i].amount], …]`; then the net worth `line` series (not stacked, width 3, colour `--ink`). ECharts' default stack strategy (`samesign`) stacks negatives below zero, as the mockup does. `tooltip: { trigger: 'axis', formatter }` where the formatter finds the point by `dataIndex` and prints the date and the core's `text` values (escape the type names).
  - `compositionOption(c: Composition, resolve)`: one `pie` series, `radius: ['58%', '90%']`, data from rows with `in_ring`, value `row.value.amount`, tooltip `"{type}: {text} {currency} ({share})"`, and a centre label "Assets" over `assets_total.text` via `graphic` or the series `label` with `position: 'center'`.
  - `trendOption(t: Trend, resolve)`: `line` with `areaStyle` (opacity 0.12), colour from `type_name` (`--s-debt` for Total debt); for `kind === 'bars'`, a `bar` series with `itemStyle.color` per point, `--up` when `value.amount` does not start with `-`, else `--down` (a sign check on the text, not arithmetic); tooltip from `text` and `since`.
  - `accountOption(c: AccountChart, resolve)`: the value line (`--s-debt` when `owed`, else `--s-inv`) and, when `has_book_value`, a dashed book value line (`lineStyle.type: 'dashed'`, colour `--ink2`) using only points that have one.
  - `compactTick(value: number): string`: axis ticks only (`1.2M`, `250k`, `0`, `-50k`). Comment that it formats ECharts' chosen tick positions, never a stored amount.
- `app/src/lib/charts.test.ts`: for each builder, made-up data in, assert series count, names, order, `stack`, colours (pass a fake `resolve` that returns the variable name), and that data values are the exact `amount` strings; the bars colour by sign; `compactTick` examples.

## Step 8: the dashboard screen (UI)

- `app/src/lib/Dashboard.svelte`. State: `currency` (from `dashboard_currency()` on load), `range` (`'all'` by default), `screen` (`DashboardScreen | null`), `error`. Load: `dashboardCurrency()` then `dashboardScreen(range, currency)`; ignore an answer to an older request (a counter, as `UpdateAll.svelte` does). Changing the switch calls `setDashboardCurrency` then reloads; changing the range reloads.
- Layout (class names and CSS from the mockup, moved into the component's `<style>` or `app.css` where shared): top bar with title, "As of 2026-12-20. Last snapshot 2026-12-01." (dates as the core gives them, `YYYY-MM-DD`, like the other screens), the CAD / USD `seg` switch, and `<RecordSnapshot date={screen.today} onchange={reload} />`. Then the hero row (headline card, What it's made of with `<Chart>` + table), the large chart card with the `seg` range switch, legend and `<details>` table, then Trends.
- Show amounts with `Amount.svelte` (or `{a.text} {a.currency}`), and up/down colour by whether `text` starts with `+` or `-`.
- Trends carousel: a `div.car` with `overflow-x: auto; scroll-snap-type: x mandatory`, `tabindex="0"`, `aria-label="Trend charts"`; each card `scroll-snap-align: start`. ‹ and › call `car.scrollBy({ left: ±card width })`; `keydown` ArrowLeft/ArrowRight does the same. Swipe comes from native scrolling.
- Empty and error states exactly as the spec lists them.
- `app/src/routes/dashboard/+page.svelte`: renders `<Dashboard />`. `app/src/routes/+page.ts`: redirect to `/dashboard` and update its comment.
- `Sidebar.svelte`: Dashboard becomes `<a class="item" href="/dashboard">` with `on`/`aria-current` when `path.startsWith('/dashboard')`; remove "Coming soon". Update `Sidebar.test.ts`.
- `app/src/lib/api.ts`: update the `DISPLAY_CURRENCY` comment (the dashboard has its own saved currency; other screens stay CAD).

## Step 9: the account chart (UI)

- `AccountDetail.svelte`: after the facts, load `accountChart(id)` alongside `accountDetail` (reload both after an entry is saved or deleted). When `points.length > 0`, show a card titled "Value over time, in {currency}" or "Amount owed over time, in {currency}", a `<Chart option={(r) => accountOption(chart, r)} label="…" />`, and the legend from the spec.
- Update `AccountDetail.test.ts` and the fake core in `testing.ts` for the new command.

## Step 10: UI tests

- `testing.ts`: add made-up fixtures `dashboardScreen` (CAD) and `dashboardScreenUsd`, `emptyDashboard`, `accountChart`, using Example Bank and round numbers, and fake handlers for the four commands.
- `Dashboard.test.ts` (with `vi.mock('./echarts.ts')` capturing the options passed to `setOption`):
  1. Shows the title, net worth, the since-last-snapshot line and the four growth figures; "Not enough history" for a `null` figure; "Unavailable" for each figure when `unavailable`; the "Record a snapshot to start" line when `growth` is null.
  2. The composition table rows and Net worth total; the ring gets only `in_ring` rows.
  3. Clicking 3Y calls `dashboard_screen` with `3y` and the charts are redrawn with the new points.
  4. Clicking USD calls `set_dashboard_currency('USD')`, then `dashboard_screen` with USD, and every amount shown ends in USD.
  5. The trends: one card per trend, summaries shown; › and ArrowRight call `scrollBy` (stub `Element.prototype.scrollBy`).
  6. Each of `notes` shows once; `missing_rates` is not shown separately; net worth shows as unavailable when `net_worth` is null.
  7. Empty states: no accounts, no entries; a failed command shows its message.
  8. Recording a snapshot through `RecordSnapshot` reloads the dashboard (the fake `dashboard_screen` is called again).
- Flow test `app/tests/dashboard.spec.ts` (Playwright, real ECharts in Chromium): the app opens on the dashboard from `/`; the headline and table show the fake values; switching to USD and back changes the amounts; 1Y changes the table rows; an SVG chart is drawn inside each chart container. Add the four commands to the fakes it uses.
- Update `app/tests/accounts.spec.ts` if it assumed `/` opens Accounts.

## Step 11: docs in the same PR

- Spec 011: tick the acceptance criteria as they pass; Status "Done (manual check with M3)"; note any difference from this plan in one line at the top of this plan, as the 010 plan does.
- Spec 005: add `Ledger::entry_dates` to "The code", and that `years_before` is public.
- Spec 007: in Scope "Out" and decision 5, note that spec 011 now opens the app on the dashboard and adds the account chart; and fix the line saying the dashboard's switch "will pass USD" to the account reads (the account screens stay in CAD; the dashboard has its own saved currency).
- Spec 001: add `dashboard_currency` to the list of `local_settings` keys.
- `docs/specs/README.md`: 011's status.
- `docs/ARCHITECTURE.md`: mention `screens::dashboard`, `echarts.ts` as the only file importing ECharts, with `Chart.svelte` and `charts.ts` on top of it.
- `docs/NEXT_STEPS.md`: 011 done.
- `docs/PHASE_1_PLAN.md`: nothing unless the tests differ from its 011 row.
- Lesson 11 is written afterwards in its own PR (spec 011's Lesson section).

## Manual check

As in spec 011's acceptance criteria, done by the owner with milestone M3.

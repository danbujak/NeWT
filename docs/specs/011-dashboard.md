# 011: Dashboard and charts

Status: Done (manual check with M3)
Phase: 1
Depends on: [002 UI mockups](002-ui-mockups.md), [005 calculations](005-calculations.md), [007 accounts screens](007-accounts-screens.md), [010 Update all and Record snapshot](010-update-all.md)
Last updated: 2026-12-20

Build plan: [011-dashboard-plan.md](011-dashboard-plan.md).

## Goal

Give NeWT the screen it opens on: today's net worth, what it is made of, how it has grown, and how it got here, drawn from the stored history. Add the account screen's "value over time" chart that spec 007 left for this spec. After this, the owner can stop reading net worth off the spreadsheet's Summary tab.

## Background

- What the dashboard looks like and how it behaves: [spec 002](002-ui-mockups.md), "Dashboard" and "Account detail", and the clickable [mockups](../mockups/index.html) (open the Dashboard and any account). This spec builds those, with the changes listed under "Differences from the mockups".
- Net worth on any date, rollups by type, and the growth metrics: [spec 005](005-calculations.md) (`Ledger`, `Valuation::rollup(RollupBy::AccountType)`, `Ledger::growth`). The dashboard adds no new arithmetic rule: it calls these for the dates it charts.
- Snapshots (check-ins) and the Record snapshot button: [spec 010](010-update-all.md). Balances are saved one account at a time, whenever a statement arrives; a snapshot records a date at which everything was up to date. The `RecordSnapshot` component from spec 010 is reused here.
- Screen-shaped reads live in `newt_core::screens`, money crosses to the UI as an `Amount` (exact string, currency, display text), and the UI does no arithmetic on amounts: [spec 007](007-accounts-screens.md), "Core: `newt_core::screens`".
- Charts use ECharts ([DECISIONS.md](../DECISIONS.md), 2026-12-19 UI entry).

## Scope

In:
- The dashboard screen at `/dashboard`, which the app now opens on, and the Dashboard item in the sidebar.
- The headline card: net worth today, the change since the last snapshot, and the four growth figures.
- "What it's made of": a ring chart of what is owned or owed to the owner, by type, and a list of every type with its amount, adding up to net worth.
- "Net worth over time": one large chart stacked by type with net worth as a line, the 1Y, 3Y, 5Y and All ranges, a tooltip, and "Show as a table".
- Trends: a carousel of single-total charts (one per asset type, total debt, and the change at each snapshot), with arrow buttons, arrow keys and swipe. [Spec 024](024-charts.md) adds four more cards after these and a Choose charts button that hides cards on this computer.
- The CAD / USD switch, remembered on this computer.
- Loading again after a snapshot is recorded from the sidebar ([spec 026](026-inline-balance-update.md)).
- The account screen's chart: the account's value over time in its own currency, with cost basis as a dashed line when it has one.
- An ECharts wrapper component used by every chart.

Out (and where it goes instead):
- "Choose charts" (picking which trends show): [BACKLOG.md](../BACKLOG.md) #7, now [spec 024](024-charts.md), which also adds four more cards to the Trends carousel. Built there: the Trends section has the button and the extra cards.
- A list of past snapshots with Delete ([BACKLOG.md](../BACKLOG.md) #15): not here. The dashboard only reads, and deleting an imported snapshot needs a rule for the entries that still point at it, which is a question about the owner's data. It stays a small spec of its own, once real snapshots have been made.
- The assistant side panel: phase 5. The layout leaves room for it, as in spec 007.
- Contributions versus growth, target allocation, holdings: later phases.
- Export and backup: spec 008.

## Design

### Terms

- **Today**: the computer's local date (`screens::today()`).
- **Last snapshot**: the latest check-in dated on or before today.
- **Display currency**: CAD or USD, picked with the switch. Every amount on the dashboard is in it. The account screen shows the account's own currency, plus your share in the chosen currency (spec 032).
- **Type value on a date**: the `RollupBy::AccountType` total from `Ledger::net_worth(date, currency)`, with cash in other types' accounts moved to Cash (see "What it's made of"), so liability types are negative and all types add up to net worth.

### Dashboard layout

From top to bottom, as in the mockups:

1. **Top bar.** The title. The CAD / USD switch is in the sidebar ([spec 032](032-display-currency.md)). Under the title: "As of 2026-12-20. Last snapshot 2026-12-01." (or "No snapshots yet.").
   - The title is "Your net worth is up 12% over the last year" (or "down 3%") when the last snapshot has a YoY % (spec 005); otherwise "Dashboard". The percentage is the last snapshot's `yoy_percent`, rounded to a whole percent. "Up" when it is zero or more.
2. **Headline card** (left) and **What it's made of** (right), side by side on a wide window, stacked on a narrow one.
3. **Net worth over time**, full width.
4. **Trends**, full width.

### Headline card

- "Net worth today", the amount in the display currency, and "Your share, after debts".
- Under it, "+1,234.00 CAD since the last snapshot (2026-12-01)": net worth today minus net worth on the last snapshot's date. Shown only when there is a last snapshot. This tells the owner how much the balances saved since the snapshot have moved things. "Why?" beside it opens [Why it changed](041-why-it-changed.md).
- Four growth figures from the last snapshot's history row (`Ledger::growth(today, currency)`), in a small grid headed "At the last snapshot":

| Label | Field of `HistoryRow` |
| --- | --- |
| Since the snapshot before | `change_since_previous` |
| Over the year before | `yoy_change` |
| Per month, 2 years | `avg_monthly_2y` |
| Per month, all time | `avg_monthly_since_start` |

A figure that is `None` shows "Not enough history". With no snapshot at all, the grid is replaced by "Record a snapshot to track growth."

Dates show as `YYYY-MM-DD`, as on the other screens. Figures and changes are signed: a positive amount shows a leading "+", and is coloured as up; a negative one is coloured as down.

### What it's made of

On today's valuation:

- **Cash is Cash wherever it is held.** The cash in an account of another asset type, such as a brokerage's cash or a money market fund there, counts as Cash (in the first asset type, in list order, whose default part kind is Cash) and not as its own type, by the rule Allocation uses ([spec 017](017-holdings-model.md)). This holds for What it's made of, Net worth over time and the trend cards, at every date. Net worth doesn't change. An account recorded only as an invested total has no cash to separate. Without an exchange rate the lists show whole accounts under their own type, with no shares.
- **Loans come off what they were borrowed for**, by the rule the Allocation page uses ([spec 022](022-allocation-tab.md)): a debt counts in an asset class. It comes off the asset type holding the most in the same top-level class (holdings placed as Allocation places them), so with the starting lists a mortgage comes off Property (Real estate) and a car loan off Vehicle or Other asset (Other). An account's class is its own, or else its type's. A debt in the class of an asset type whose default part kind is Cash is never netted, so credit card and line of credit balances stay as debts. A debt whose class no asset type holds stays as it is, and so does a liability owed to the owner. Account groups play no part.
- A netted asset row shows what is left, with "600,000.00 less 250,000.00 owed" under it. A netted debt has no row of its own. When more is owed than the assets are worth, the row is negative and is not in the ring.
- A ring chart of each row whose value is more than zero, with net worth in the middle ("Net worth" over the amount): the asset types in the type list's order, then any liability type whose value is positive (money owed to the owner, such as a loan made to someone). Hovering a slice shows the type, amount and share.
- A table beside it: a row for each type with a value other than zero or with debts taken off it (colour swatch, name, amount, share), the types in the ring first, then the rest (debts, and any asset type below zero), and a **Net worth** total row. The rows add up to net worth.
- Shares are whole percentages of the ring's total (the positive rows); a row outside the ring has no share.
- Clicking a slice or a row opens the accounts list filtered to that type ([spec 007](007-accounts-screens.md)). For a netted row the list also has the debts taken off it, and a debt type's list leaves out the debts taken off an asset, so the total is the row's figure. The type name in each row is a link, so the keyboard reaches it too.
- The ring groups by account type and Allocation by asset class, so a figure differs from Allocation's when a class holds something of another type, such as a loan owed to the owner or a fund classed as Real estate inside an investment account.
- The other charts keep assets and debts apart.

### Net worth over time

One chart, about 400 px high:

- **Points.** One point per date in the chosen range that is a snapshot (check-in) date, plus today. Balances are saved one at a time over several days, so a date between snapshots can show money as gone when only one side of a move has been entered; those dates make no point. Each point is the valuation on that date, carrying every account's latest balance forward (spec 005), so a balance saved since the last snapshot shows in today's point. No point is before the first entry or after today.
  - **Before the first snapshot** (or with no snapshot at all) there is nothing else to go by, so each date with a live entry is a point.
  - **The range's start date** is also a point, when there is history before it, so a 1Y chart starts exactly a year ago. It is valued as of the last snapshot on or before it, or as of the start date itself when there is none.
- **Ranges.** 1Y, 3Y, 5Y and All, a segmented switch. A range of N years starts on today's calendar date N years earlier (29 February becomes 28 February). All starts at the first entry. The default is All.
- **Series.** One stacked area per account type that has a value other than zero at some point in the range, in the type list's order, assets stacked above zero and liabilities below. Net worth is a thick line on top. Each type has its own colour, the same as on the accounts list ([spec 013](013-list-editing.md), Colours).
- **Tooltip.** Hovering shows the date, net worth and each type's value at that point, using the core's display text.
- **Hover values switch.** A switch in the card's header, on by default. Off hides the tooltip's popup; the line that follows the pointer stays, and so does the table. The position is stored in the database file (`local_settings`), like the hidden chart cards, so it is still there after a restart.
- **Legend** under the chart: net worth, then each type shown.
- **Show as a table** (a collapsed `<details>`): one row per point, newest first, with the date, net worth and each type's value. This is also how the numbers can be read without the chart.
- **Missing FX rates.** A date whose valuation fails for a missing rate is left out of the chart, the table and the trends, and the top of the dashboard shows one line, "Some figures are left out: no exchange rate.", with the notes behind Details…. The note says so (counting the dates either range asks for, each once): "2 dates left out: no USD to CAD rate on or before 2013-06-30." (naming each missing pair once, with the latest date it was missing on). No value is guessed (spec 005); leaving out a whole date is not a partial total.

### Trends

A row of small cards (about 3 visible on a wide window) that scrolls sideways, with ‹ and › buttons, the left and right arrow keys when the row has focus, and swipe. At either end the buttons and arrow keys wrap: next on the last card goes back to the first, and previous on the first goes to the last (swipe stops at the ends).

The section has its own **1Y / 3Y / 5Y / All** switch, default All and not remembered, which sets the range of every card in the row (the pie of [spec 024](024-charts.md) excepted). Changing it leaves the large chart alone, and the large chart's switch leaves the cards alone.

Each card is kept uncluttered: a title, one short summary line and a small chart.

Clicking a card opens the same chart at full size on the Charts screen ([spec 030](030-projections.md)); its title is a link to it, for the keyboard. Clicking a card's **Show as a table** stays on the dashboard. This covers the cards of [spec 024](024-charts.md) too.

1. One **line** card per asset type with a value other than zero at some point in the Trends range, in type order, titled with the type's name ("Cash", "Investment"). Summary: "52,000.00 CAD now" (the last point).
2. **Total debt**, if any liability type has a value in the Trends range: the total owed (positive) at each point. Same summary.
3. **Change at each snapshot**: a bar per check-in date in the range, the net worth on that date minus on the check-in date before it (which may be before the range), green for up and red for down (the app's `--up` and `--down` colours; `--up` is added to `app.css` from the mockups). Hovering shows "+1,200.00 CAD since 2026-09-30". Shown when there is at least one bar. Summary: "Net worth change since the snapshot before".

### CAD / USD switch

A two-button switch. The switch sits at the bottom of the sidebar ([spec 032](032-display-currency.md)). The chosen currency is saved in `local_settings` under the key `dashboard_currency` (device-only, never synced or logged, as spec 001 describes that table), so the dashboard reopens in the same currency. Missing or unreadable means CAD. Switching reloads the whole dashboard in the new currency. Only CAD and USD are offered.

### Record snapshot

The dashboard has no button of its own: Record snapshot is in the sidebar ([spec 026](026-inline-balance-update.md)). After the panel records, marks accounts unchanged or undoes, the dashboard loads again.

### Empty and error states

- **No accounts:** the dashboard shows "No accounts yet" with links to Add account (`/accounts/new`) and to Accounts, instead of the cards. The sidebar still shows the switch.
- **Accounts but no entries:** net worth is 0.00; the charts are replaced by "No history yet. Add balances" with a link.
- **Missing rate today:** net worth, the "since the last snapshot" line and What it's made of show as unavailable, with the note "No USD to CAD rate on or before 2026-12-20."
- **Missing rate for growth:** the growth figures need net worth at older dates (the start, a year and two years back), so they can fail when today values fine. Each figure then shows "Unavailable", with the note "Growth figures need a USD to CAD rate on or before 2024-01-01."
- Every note is a full sentence worded by the core; the screen shows them as given.
- **The database didn't open, or a command fails:** the error shows in place of the dashboard, as on the accounts list.

### Account screen chart

Spec 007's account screen gets the chart from the mockups, between the account's details and its entries:

- Title "Value over time, in USD" for an asset, "Amount owed over time, in CAD" for a liability (the account's main currency).
- One point per entry, oldest first: the entry's total in the account's main currency at the entry's date, before ownership and positive (the "Total" column of the entries table).
- When any entry has a cost basis, a dashed line of cost basis (in the account's main currency) at the entries that have one.
- Tooltip: the date, the total and, where present, the cost basis, in the core's display text.
- Legend: "Value (whole account, before ownership)" or "Owed (whole account, before ownership)", and "Cost basis" when shown.
- An entry whose total needs a missing rate is left out of the chart; the screen already names missing pairs.
- An account with no entries shows no chart.

### Core: `screens::dashboard`

A new module `crates/newt-core/src/screens/dashboard.rs`. It only reads, except for saving the currency choice.

```rust
pub fn dashboard_screen(db: &Db, range: &str, trends_range: &str, display_currency: &str, today: NaiveDate) -> ScreenResult<DashboardScreen>;
pub fn account_chart(db: &Db, id: &str) -> ScreenResult<AccountChart>;
pub fn dashboard_currency(db: &Db) -> ScreenResult<String>;        // "CAD" or "USD"
pub fn set_dashboard_currency(db: &mut Db, currency: &str) -> ScreenResult<()>;
```

`range` (the large chart) and `trends_range` (the Trends cards) are each `1y`, `3y`, `5y` or `all`; anything else is an error on that field. Both `dashboard_screen` and `set_dashboard_currency` accept only CAD and USD (an error on `display_currency` otherwise).

`dashboard_screen` loads one `Ledger` and returns everything the screen shows, already worded and rounded for display: the title, the "as of" and last snapshot dates, the net worth, the signed change since the last snapshot, the growth figures, the composition rows and shares, the chart's types and points, the table rows (the same points), the trends with their summaries, the snapshot bars, and the missing-rate notes. Exact field names are in the build plan.

`account_chart` reuses the account screen's entry total (`entry_total` in `screens/accounts.rs`).

Chart values cross as `Amount`, like every other amount: the UI draws from `amount` and shows `text`. Signed amounts (changes and growth figures) use the existing `signed_amount` helper from `screens/update_all.rs` (moved to `screens/mod.rs`), whose `text` starts with "+" for a positive amount.

### Tauri commands

`dashboard_screen(range, trends_range, display_currency)`, `account_chart(id)`, `dashboard_currency()` and `set_dashboard_currency(currency)`, each one call into the core, following spec 007. The bindings are regenerated.

### UI

- `app/src/lib/echarts.ts`: the only file that imports ECharts, a thin wrapper so tests can replace it.
- `app/src/lib/Chart.svelte`: the component every chart uses. It takes an ECharts option object and an accessible label, draws with ECharts' SVG renderer, resizes with its container, redraws when the system switches between light and dark mode, and disposes of the chart when removed.
- `app/src/lib/charts.ts`: pure functions that turn the core's data into ECharts options (`netWorthOption`, `compositionOption`, `trendOption`, which also draws the snapshot bars, and `accountOption`). They map fields and pick colours; they do no arithmetic on amounts. Stacking is done by ECharts.
- Colours: the type colours are CSS variables using `light-dark()`, which ECharts can't read, so `charts.ts` gets a `resolve(cssVar)` function from `Chart.svelte` that returns the computed colour.
- Axis tick labels are ECharts' own numbers, shown compactly ("1.2M", "250k"). They are the only numbers on screen that don't come from the core's text, because ECharts chooses the ticks.
- `app/src/lib/Dashboard.svelte`, routed at `/dashboard`; `/` redirects to `/dashboard`; the sidebar's Dashboard item becomes a link and "Coming soon" goes.
- `AccountDetail.svelte` gets the account chart.

### Differences from the mockups

Recorded here because the mockups predate spec 010's rework:

1. "Check-in" is called "snapshot" everywhere on screen, as in spec 010.
2. The headline adds "since the last snapshot", since balances now change between snapshots, and the four growth figures are labelled as being at the last snapshot. The mockup computed them the same way (between check-ins) without saying so.
3. Trend cards are one per asset type with a value, instead of a fixed list (Cash, Investments, Property, Vehicles), because the type list is editable.
4. "Choose charts" was left out of this spec and is built in [spec 024](024-charts.md), which also adds four cards to the carousel (yearly growth, assets and appreciation, allocation by class, allocation over time).
5. The "Assistant" button isn't shown (phase 5).

### Decisions made in this spec

None changes an earlier decision; the ones someone might question are also in [DECISIONS.md](../DECISIONS.md).

1. **Chart points are snapshot dates and today** (with entry dates only for history from before the first snapshot). A snapshot says everything was up to date; a date part way through a round of updates can show a dip that never happened, for example when money has left one account and not yet been entered in the other.
2. **A date with a missing FX rate is left out of the charts, with a note**, instead of failing the whole dashboard, so one old missing rate doesn't hide everything. Today's net worth still shows as unavailable rather than guessed.
3. **Growth figures stay at the last snapshot** (spec 005's `Ledger::growth`), so they match the spreadsheet's History tab and don't swing with a half-finished round of updates; "since the last snapshot" shows the movement after it.
4. **Chart values are passed to ECharts as decimal strings** from the core; ECharts converts them to numbers only to place them on screen. Every amount a person reads (tooltips, tables, summaries) is the core's text. This keeps the "no floats for money" rule for every number that is shown or stored.
5. **The dashboard's currency is remembered per computer** in `local_settings`, since it is a viewing preference, not data.
6. **The app opens on the dashboard** (supersedes spec 007's decision 5, which opened on Accounts until the dashboard existed).

## Also on Charts

The **Net worth over time** chart, with its range and **Hover values** switches and its table, is also shown on the Charts screen ([spec 030](030-projections.md)). Clicking its title or the chart itself on the dashboard opens it there; the ring of What it's made of still opens accounts. The switch for hover values is one setting for both.

On both screens the large chart pans through history when its range is shorter than it ([spec 030](030-projections.md), Panning). On the dashboard its table still lists the range's dates, a drag moves the chart without opening Charts, and a click on the bar under it opens nothing. The Trends cards don't pan. The note about left-out figures covers every date the large chart can show.

## Acceptance criteria

- [x] `/` opens the dashboard, and the sidebar's Dashboard item is a link that is highlighted there.
- [x] Net worth today, the change since the last snapshot and the four growth figures match `newt-cli growth` and `newt-cli networth --as-of` for the same dates on the same database (core tests on made-up data; manual check on real data).
- [x] The composition rows add up to net worth, the ring shows only positive types (a loan owed to the owner among them), and shares are whole percentages of the ring's total (core test).
- [x] The chart's points are exactly the dates described under Points, and each point's type values add up to its net worth (core test).
- [x] 1Y, 3Y, 5Y and All above the large chart change its points and the table; the Trends switch changes the cards and leaves the large chart alone (core test and component test).
- [x] Trends: one card per asset type shown, total debt, and the snapshot bars, with the right summaries (core test); the carousel scrolls with the buttons and the arrow keys and wraps at both ends (component test and Playwright).
- [x] The CAD / USD switch changes every amount on the dashboard, and the choice survives closing and reopening the app (core test for the setting; component test that every amount comes back in USD).
- [x] A missing rate on an old date leaves that date out with the note; a missing rate today shows net worth as unavailable with the note; nothing is guessed (core tests).
- [x] The dashboard updates after a snapshot is recorded from the sidebar (component test).
- [x] The account screen shows its value chart, with cost basis dashed for an account that has one (core test for the points; component test for the option).
- [x] Each chart gets the right series from made-up data (component tests on the option builders), and every amount shown comes from the core.
- [x] Empty database, accounts with no entries, and a failed command each show their message (component tests).
- [x] `cargo fmt`, `cargo clippy -- -D warnings`, `cargo test`, `npm run check`, `npm run test` and `npm run test:e2e` pass, and the generated bindings are current.
- [ ] Manual check with milestone M3: open the app on the imported database; compare net worth today and at the last snapshot with `newt-cli networth --as-of` and `newt-cli growth`; compare a few points of the large chart (hover, or Show as a table) with `newt-cli history`; switch to USD and back, and quit and reopen to see the choice kept; try each range; scroll the trends with the buttons and the keyboard; record a snapshot from the dashboard and undo it; open a property account and see value and book value over time.
- [x] Docs updated (ARCHITECTURE, NEXT_STEPS, specs index, spec 007's sidebar note and display currency line, spec 001's list of `local_settings` keys).

## Open questions

None that need the owner. The screen follows the agreed mockups; the differences and smaller choices are listed above.

## Lesson

Lesson 11 in [LEARNING.md](../LEARNING.md): charts with ECharts in a Svelte component (a library that owns a DOM element, options as data, resize and dispose), and deriving what a chart shows in the core so the UI only maps fields, including why chart values travel as strings.

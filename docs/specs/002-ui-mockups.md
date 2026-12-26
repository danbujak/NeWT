# 002: UI mockups

Status: Done
Phase: 1
Depends on: [001 data model](001-data-model.md), [REQUIREMENTS.md](../REQUIREMENTS.md), [ARCHITECTURE.md](../ARCHITECTURE.md)
Last updated: 2026-12-20

## Goal

Agree on what the phase 1 screens show and how they behave before any UI code is written, using clickable mockups filled with made-up numbers. The answers become the brief for spec 007 (phase 1 screens).

## Background

- What the screens must cover: [REQUIREMENTS.md](../REQUIREMENTS.md), sections Accounts, Balance entries, Net worth and history, Currency, Charts and insights.
- What the data looks like: [spec 001](001-data-model.md). The mockups use its terms: accounts, entries, parts (cash, invested, other), ownership per entry, check-ins, book value, account groups and stored FX rates.
- The real UI will be SvelteKit with ECharts inside the Tauri window ([ARCHITECTURE.md](../ARCHITECTURE.md)). The mockups are not that code.

## Scope

In:
- Four screens: dashboard, accounts list, account detail with entry history, and "update all".
- A list of design guesses that the owner confirms or changes.

Out (and where it goes instead):
- The real Svelte screens: spec 007.
- Add and edit forms for accounts and single entries, settings, import and export screens: spec 007 or later. The mockups show where their buttons go.
- Growth metric definitions: spec 005. The mockups show placeholder versions of them.

## Design

The mockups are one self-contained HTML file: [docs/mockups/index.html](../mockups/index.html). Open it in any browser. See [docs/mockups/README.md](../mockups/README.md) for how it is built.

All data in it is made up: 11 accounts (Example Bank, Example Broker, a joint property at 12 Main St. with its mortgage, a car, a credit card and a closed account), quarterly check-ins from 2019 to October 2026, and a made-up USD to CAD rate for each one.

### Screens

Every amount shows its currency code, CAD included. Each account type keeps one colour on every screen.

**Dashboard.** Today's net worth (your share, after debts) leads, with four growth figures in the same card: change since the last check-in, change over a year, and average monthly growth over 2 years and since the start. Beside it, "What it's made of": a ring (pie) chart of assets by type and a list of each type with its amount and share of assets, then each debt type, adding up to net worth. Below that, one large chart with value stacked by type (assets above zero, debts below) and net worth as a line on top, with 1Y, 3Y, 5Y and All ranges, a hover tooltip and a table view. Below that, a Trends carousel of single-total charts (cash, investments, property, vehicles, total debt, and the change at each check-in), scrolled with arrow buttons, arrow keys or a swipe. A "Choose charts" button picks which charts show (built in spec 024, which also adds four allocation and growth cards to the carousel). A CAD / USD switch changes every amount.

**Accounts list.** Every open account with tax treatment, currency, ownership, balance in its own currency, your share in CAD and the date of its latest entry. Grouped by type, then by institution within each type, with subtotals at both levels (superseded by [spec 007](007-accounts-screens.md): the second level is a column). A switch offers "Institution, then type" and "Account group". "Show closed" reveals closed accounts. Clicking a row opens the account.

**Account detail.** The account's fields, a chart of its value over time in its own currency (with book value as a dashed line for property and vehicles), and its entries newest first. Each entry row shows its parts as labels (for example "cash $500.00 USD", "invested $20,000.00 USD"), the total, ownership, your share in CAD, notes, and Edit and Delete. An entry made outside a check-in is marked (dropped on 2026-12-20, since an entry made outside a snapshot is now the normal case; see spec 010).

**Update all.** A check-in date and the USD to CAD rate at the top. The rate is fetched from the Bank of Canada for the latest business day on or before the check-in date, and a small tag under it shows the source and the rate's date ("Bank of Canada, Dec 18, 2026"). Typing over the rate changes the tag to "Typed by you". One row per open account, grouped by type with a colour stripe per type, showing the last balance and date and one field per part, filled with the last amount. A changed field turns green and shows the difference. "+ Add part" adds a part in another currency. Property and vehicles also show a book value field. Ownership shows only when it isn't 100%, and can be changed for this entry. Each row has Confirm and Skip: confirming locks the row and turns it green, skipping greys it out, and unticking makes it editable again. A progress counter shows how many rows are done. Save check-in stays off until every row is confirmed or skipped; only confirmed rows are saved as entries. A bar at the bottom shows the net worth these balances give and the change since the last check-in, updating as you type. The draft is kept until you save or press Start over. (Confirm, Skip, Save check-in, Start over and the draft were replaced on 2026-12-20 by a Save and Undo on each row and a separate Record snapshot button: see [spec 010](010-update-all.md), which describes the screen as built. The mockup file still shows the first design.)

**Assistant side panel (phase 5).** Replaced by the chat button and pane of [spec 039](039-ai-chat.md). An "Assistant" item in the sidebar opens a panel on the right of any screen. In Update all, you paste a statement or text copied from a bank or broker dashboard; the assistant lists the balances it found, and "Fill in" puts them into the matching rows, tagged "From assistant". Those rows still need Confirm. On other screens you ask questions about trends, and answers use your own numbers. It uses your own Claude API key. The mockup's replies are canned. Phase 1 builds none of it, but the layout leaves room for it.

## Acceptance criteria

- [x] The owner has clicked through all four screens.
- [x] Every open question below is answered, and the answers are written into this spec's Design section.
- [x] The mockups contain only made-up data.
- [x] Status set to Done and the index in [README.md](README.md) updated.

## Open questions

All questions are answered. While open, the mockups labelled each item that needed a look: "Check N" for an answered item whose design changed and should be looked at again, "Guess N" for a new question. Agreed items have no label. Each label opens the same text as below.

Agreed:

1. **Layout.** A fixed sidebar with Dashboard, Accounts and Update all. Settings, import and export are added later.
4. **Display currency.** A CAD / USD switch on the dashboard. Account screens show the account's own currency plus your share in CAD.
6. **Accounts list grouping.** By type, then institution, with options for institution first or account group.
7. **Closed accounts.** Hidden by default, with a "Show closed" switch.
8. **Entry history.** One row per entry, parts shown as labels, Edit and Delete on each row.
9. **Update all rows.** Type colour stripes, rows coloured by state, draft kept when switching screens. (The draft was replaced on 2026-12-20: each row is saved on its own, see answer 10.)
10. **Confirm or Skip.** Every row needs one before Save. No "Confirm all unchanged" button. **Replaced on 2026-12-20:** each row has its own Save that writes its entry straight away, with Undo, and a separate Record snapshot button records the check-in. See [spec 010](010-update-all.md) and [DECISIONS.md](../DECISIONS.md).
11. **Ownership in Update all.** Only shown when it isn't 100%, and can be changed per entry.
13. **Property book value.** Shown beside market value in Update all and charted on the account screen.
14. **Dark mode.** Follows the system setting.
16. **Paste from statement button.** Rejected. Pasting goes through the assistant side panel (17), or values are typed by hand.

2. **Headline numbers.** Answers: value by type with a pie chart up front; show the currency on CAD amounts too. Result: "What it's made of" card beside net worth; every amount carries its currency code.
3. **Main chart.** Answers: one large chart front and centre; use stacked colours for investments, cash, property and so on. Result: value stacked by type, with net worth as a line on top.
5. **Trends.** Answer: single-total charts (total debt, total cash and so on) that scroll with arrows; choosing which charts show is backlog. Result: a carousel of six charts with arrow buttons. The chart picker is in [BACKLOG.md](../BACKLOG.md).
12. **FX rate in Update all.** Answer: fetching the rate is a Must, with a date tag on the rate box. Result: the rate is fetched from the Bank of Canada for the check-in date and tagged with its source and date. REQUIREMENTS and DECISIONS are updated.
15. **Where the draft is kept.** Asked: same database, a separate entry type, or a temporary JSON file? Agreed: the same database, with no new entry type and no extra file. The data model already has a `local_settings` table for values that belong to one device and are never synced or logged. The draft is saved there as one JSON value (key `checkin_draft`) as you type, and deleted when the check-in is saved or Start over is pressed. That is as simple as a separate JSON file, but it lives inside `newt.db`, so there is nothing extra to find, back up or clean up, and a half-written file can't be left behind. Nothing in it counts in net worth until saved. **Replaced on 2026-12-20:** with each row saved on its own there is nothing to keep, so the draft was removed. See [spec 010](010-update-all.md).
17. **Assistant side panel.** As described under Screens. It was left out of the first round because the LLM is planned for phase 5; it is now shown so the layout leaves room for it. Agreed: phase 1 leaves space for the panel but doesn't build it; the phase 5 spec designs it in full, including what data is sent (an open question in [OPEN_QUESTIONS.md](../OPEN_QUESTIONS.md)).

## Lesson

A good point to explain how a web UI is put together: HTML for structure, CSS for layout and colour, and JavaScript for state and events, then how Svelte components replace the hand-written rendering in the mockup. See [LEARNING.md](../LEARNING.md), lesson 8.

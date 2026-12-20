# 002: UI mockups

Status: Draft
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

**Dashboard.** Today's net worth (your share, after debts) leads, with four growth figures in the same card: change since the last check-in, change over a year, and average monthly growth over 2 years and since the start. Beside it, "What it's made of": a ring (pie) chart of assets by type and a list of each type with its amount and share of assets, then each debt type, adding up to net worth. Below that, one large net worth chart with 1Y, 3Y, 5Y and All ranges, a hover tooltip and a table view. Below that, a Trends section with three smaller charts: value by type over time, value by part kind (cash, invested, property and vehicles) over time, and the change in net worth at each check-in. A CAD / USD switch changes every amount. Each type keeps one colour on every screen.

**Accounts list.** Every open account with tax treatment, currency, ownership, balance in its own currency, your share in CAD and the date of its latest entry. Grouped by type, then by institution within each type, with subtotals at both levels. A switch offers "Institution, then type" and "Account group". "Show closed" reveals closed accounts. Clicking a row opens the account.

**Account detail.** The account's fields, a chart of its value over time in its own currency (with book value as a dashed line for property and vehicles), and its entries newest first. Each entry row shows its parts as labels (for example "cash $730.91 USD", "invested $29,240.56 USD"), the total, ownership, your share in CAD, notes, and Edit and Delete. An entry made outside a check-in is marked.

**Update all.** A check-in date and the USD to CAD rate at the top. The rate starts as the latest stored rate, says which date it comes from, and is highlighted until you type the day's rate or tick "use this one". One row per open account, grouped by type with a colour stripe per type, showing the last balance and date and one field per part, filled with the last amount. A changed field turns green and shows the difference. "+ Add part" adds a part in another currency. Property and vehicles also show a book value field. Ownership shows only when it isn't 100%, and can be changed for this entry. Each row has Confirm and Skip: confirming locks the row and turns it green, skipping greys it out, and unticking makes it editable again. "Confirm all unchanged" confirms every row you haven't edited. A progress counter shows how many rows are done. Save check-in stays off until every row is confirmed or skipped; only confirmed rows are saved as entries. A bar at the bottom shows the net worth these balances give and the change since the last check-in, updating as you type. The draft is kept when you leave the screen and come back. A "Paste from statement" button marks where phase 4's LLM import will start.

## Acceptance criteria

- [ ] The owner has clicked through all four screens.
- [ ] Every open question below is answered, and the answers are written into this spec's Design section.
- [ ] The mockups contain only made-up data.
- [ ] Status set to Done and the index in [README.md](README.md) updated.

## Open questions

Each open or changed item is marked in the mockups with a pink label that opens the same text: "Check N" for an answered item whose design changed and should be looked at again, "Guess N" for a new question. Agreed items have no label.

Agreed as shown:

1. **Layout.** A fixed sidebar with Dashboard, Accounts and Update all. Settings, import and export are added later.
4. **Display currency.** A CAD / USD switch on the dashboard. Account screens show the account's own currency plus your share in CAD.
7. **Closed accounts.** Hidden by default, with a "Show closed" switch.
8. **Entry history.** One row per entry, parts shown as labels, Edit and Delete on each row.
11. **Ownership in Update all.** Only shown when it isn't 100%, and can be changed per entry.
13. **Property book value.** Shown beside market value in Update all and charted on the account screen.
14. **Dark mode.** Follows the system setting.

Answered, with design changes to double check:

2. **Headline numbers.** Answer: lead with today's net worth, and show value by type (with a pie chart) up front, as the spreadsheet does. Changed: the "What it's made of" card beside net worth; growth figures moved into the net worth card.
3. **Main chart.** Answer: one large net worth chart front and centre, with smaller trend charts tiled below, or on a separate trends screen. Changed: as described under Dashboard. Still open: keep trends on the dashboard or move them to a Trends screen? Recommended: the dashboard for now, a Trends screen once there are more charts.
5. **Totals by type and part kind.** Answer: not as bars; value by type goes up front and trends by type and part kind are charts. Changed: the bar cards are removed.
6. **Accounts list grouping.** Answer: by type, then institution, with options for institution first or account group. Changed: two-level grouping with subtotals.
9. **Update all rows.** Answer: more colour to separate rows, a way to mark each value as confirmed, and the draft kept when switching screens, because this is where pasted or LLM-filled values will land. Changed: type colour stripes, row colours by state, Confirm beside Skip, draft kept.
10. **Unchanged accounts on Save.** Answer: save every account, made explicit by requiring Confirm or Skip on each row. Changed: Save stays off until every row has one; "Confirm all unchanged" speeds this up.
12. **FX rate in Update all.** The earlier wording ("filled with the most recent rate") was unclear. Without fetching, the app only knows rates already stored, so the field starts with the rate from the last check-in, shows that date, and stays highlighted until you type the day's rate or accept the old one. Still open: bring automatic fetching from the Bank of Canada (a Should in REQUIREMENTS) into phase 1, so the field fills itself with the day's official rate? Recommended: yes, as its own small spec, with manual override kept.

New:

15. **Where the draft is kept.** In the real app, an unsaved Update all is stored in the database as a draft check-in, so it survives closing the app, and doesn't count in net worth until saved. This adds a draft state to check-ins in [spec 001](001-data-model.md). The alternative is to keep it only while the app is open. Recommended: store it as a draft.
16. **Paste from a statement or dashboard.** A "Paste from statement" button at the top of Update all. In phase 4 it sends the pasted text to the built-in LLM, which fills matching fields; filled fields still need Confirm. Recommended: reserve this spot now, build it in phase 4.

## Lesson

A good point to explain how a web UI is put together: HTML for structure, CSS for layout and colour, and JavaScript for state and events, then how Svelte components replace the hand-written rendering in the mockup. See [LEARNING.md](../LEARNING.md), lesson 5.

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

**Dashboard.** A headline stating the year's change, today's net worth (your share, after debts) and four growth figures: change since the last check-in, change over a year, and average monthly growth over 2 years and since the start. Below that, one chart with assets stacked above zero (cash, invested, property and vehicles), debts stacked below zero, and net worth as a line, with 1Y, 3Y, 5Y and All ranges, a hover tooltip and a table view. Then two cards of bars: totals by type and totals by part kind, debts as negative bars. A CAD / USD switch changes every amount.

**Accounts list.** Every open account with institution, tax treatment, currency, ownership, balance in its own currency, your share in CAD and the date of its latest entry. Grouped by type by default, switchable to account group, institution or tax treatment, with a subtotal per group. "Show closed" reveals closed accounts. Clicking a row opens the account.

**Account detail.** The account's fields, a chart of its value over time in its own currency (with book value as a dashed line for property and vehicles), and its entries newest first. Each entry row shows its parts as labels (for example "cash $730.91 USD", "invested $29,240.56 USD"), the total, ownership, your share in CAD, notes, and Edit and Delete. An entry made outside a check-in is marked.

**Update all.** A check-in date and the USD to CAD rate for that date at the top. One row per open account, grouped by type, showing the last balance and date and one field per part, filled with the last amount. A changed field turns green and shows the difference. "+ Add part" adds a part in another currency. Property and vehicles also show a book value field. Ownership shows only when it isn't 100%, and can be changed for this entry. Each row has Skip. A bar at the bottom shows the net worth these balances give and the change since the last check-in, updating as you type, with Save check-in. Saving adds the check-in to the mockup's data until the page is reloaded.

## Acceptance criteria

- [ ] The owner has clicked through all four screens.
- [ ] Every open question below is answered, and the answers are written into this spec's Design section.
- [ ] The mockups contain only made-up data.
- [ ] Status set to Done and the index in [README.md](README.md) updated.

## Open questions

Each is marked in the mockups with a pink "Guess N" label, which opens the same text. The recommendation is what the mockups show.

1. **Layout.** A fixed sidebar with three screens: Dashboard, Accounts, Update all. Settings, import and export are added to the sidebar later. Recommended: yes.
2. **Headline numbers.** Today's net worth plus four growth figures (since last check-in, over a year, average per month over 2 years and since the start). Recommended: yes; spec 005 defines them exactly.
3. **Main chart.** One chart with assets stacked above zero, debts below zero and net worth as a line, or two charts (a net worth line, and a separate stacked breakdown). Recommended: one chart.
4. **Display currency.** A CAD / USD switch on the dashboard changes every amount on it. Account screens always show the account's own currency plus your share in CAD. Recommended: yes.
5. **Totals by type and part kind.** Bars for the latest date, debts as negative bars. Totals by tax treatment, institution and currency could be added as tabs on the same card. Recommended: yes, add those tabs in spec 007.
6. **Accounts list grouping.** By type by default, switchable to account group, institution or tax treatment. Recommended: yes.
7. **Closed accounts.** Hidden by default, with a "Show closed" switch. Recommended: yes.
8. **Entry history.** One row per entry with parts shown as labels, Edit and Delete at the end of each row. Recommended: yes.
9. **Starting values in Update all.** Each field starts at the last amount, so an unchanged account needs no typing, or each field starts empty with the last amount shown beside it. Recommended: start at the last amount.
10. **Unchanged accounts on Save.** Saving writes an entry for every account not marked Skip, even if unchanged, so each check-in is a complete snapshot like the spreadsheet's. The alternative is to save only changed accounts and let net worth carry old balances forward. This changes what data is stored. Recommended: save every account not skipped.
11. **Ownership in Update all.** Only shown when it isn't 100%, as a "50% yours" label that can be changed for this entry. Recommended: yes.
12. **FX rate in Update all.** The USD to CAD rate for the check-in date sits at the top, filled with the most recent stored rate and editable. Fetching it automatically is a Should for later. Recommended: yes.
13. **Property book value.** Shown beside market value in Update all, and charted as a dashed line on the account screen, so appreciation is visible. Recommended: yes.
14. **Dark mode.** The app follows the system's light or dark setting, with no switch of its own. Recommended: yes.

## Lesson

A good point to explain how a web UI is put together: HTML for structure, CSS for layout and colour, and JavaScript for state and events, then how Svelte components replace the hand-written rendering in the mockup. See [LEARNING.md](../LEARNING.md), lesson 5.

# 045: Snapshot PDF

Status: Done
Phase: 3
Depends on: [010 Record snapshot](010-update-all.md), [022 allocation tab](022-allocation-tab.md), [030 projection](030-projections.md), [037 milestones](037-milestones-from-allocation.md), [041 why it changed](041-why-it-changed.md)
Last updated: 2026-12-31

## Goal

The owner looks at where things stand on a phone, from a synced folder, without a server.

## Scope

In: a PDF of the app's figures on phone-shaped pages; offering it after Record snapshot; a button to make it at any time.

Out: uploading it anywhere; editing from the phone; the History log; beneficiaries (the [estate summary](042-estate-summary.md) has them); account numbers.

## Design

### Saving

- **Record snapshot** records the snapshot first, then opens the system save window. Cancelling it saves no PDF and keeps the snapshot.
- A small **PDF** button beside Record snapshot in the sidebar opens the same window at any time and records nothing.
- The window suggests `NeWT snapshot <today>.pdf`, in the folder of the last PDF saved on this computer when that folder is still there (`local_settings`, `snapshot_pdf_folder`).
- After saving, the panel reads "PDF saved to <path>". A failure shows its message there.

### The file

- Pages are 390 by 780 points, so one fits a phone screen. Each has "NeWT snapshot · <date>" at the top and its number at the foot. A block that doesn't fit starts the next page, and a table repeats its column headings.
- It shows today's figures, in the currency picked in the app, as the screens work them out: `newt_core::report` reads the same `screens` functions the UI does and adds no rules. Amounts are in whole dollars.
- A section with nothing to show is left out. Where a screen names a missing exchange rate, the section says so and the rest is still written.
- Characters outside the Windows-1252 set print as `?`.

### Pages, in order

1. **Summary:** net worth and the dashboard's headline; change since the last snapshot (since the one before, once today's is recorded); growth figures; the next milestone's target, actual, gap and progress; what net worth is made of; the next two plan steps and the things not to buy.
2. **Net worth, with targets:** the projection chart (5 years each way) with the lines switched on in the app, milestones and target; the year the target is reached.
3. **What changed** since the last snapshot, by cause and account.
4. **Allocation:** every class with what is held, the target amount and share, and how far over or under; a ring of today's mix.
5. **Milestones:** the next one by class, then all of them.
6. **Snapshots:** the newest 12 with their change, growth figures, change by category and notes; charts of the change and year-over-year growth at the last 8; then every snapshot with its net worth, change and year-over-year percentage.
7. **Trends:** each of the Charts screen's type and debt charts over all history, allocation over time (the last 8 snapshots) and assets and appreciation.
8. **Retirement:** current income, next milestones, what the money pays today and from the last age something changes, income levels with their progress, net worth needed for the desired income, pensions and other income, and sources.
9. **Income:** the last three years of the income table, net worth growth by year, and the money flow and rental flow of the latest section with amounts.
10. **Accounts and holdings:** every open account by institution with your share and when it was updated; then the holdings of each account that has more than a plain balance, in the account's currency, with a holding in another currency marked. No part of an account number is written.
11. **Plan:** the steps to do, the things not to buy and the notes.

### Tauri commands

`snapshot_pdf_suggestion()` and `export_snapshot_pdf(path)`.

## Acceptance criteria

- [x] Recording a snapshot offers the PDF, and cancelling keeps the snapshot
- [x] The button makes the PDF without recording a snapshot
- [x] The last folder is suggested while it exists
- [x] Pages 1 to 5 are written from the sample database
- [x] The remaining pages
- [x] Core and UI tests cover these

## Open questions

None.

## Lesson

None.

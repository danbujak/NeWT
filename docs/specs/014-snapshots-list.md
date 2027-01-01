# 014: The snapshots list

Status: Done (manual check at the milestone M4 check)
Phase: 1
Depends on: [001 data model](001-data-model.md), [004 core storage](004-core-storage.md), [005 calculations](005-calculations.md), [006 spreadsheet import](006-spreadsheet-import.md), [010 Update all and Record snapshot](010-update-all.md)
Last updated: 2026-12-28

Build plan: [014-snapshots-plan.md](014-snapshots-plan.md).

## Goal

A Snapshots screen that lists every snapshot (check-in) with its net worth and change, and lets the user fix a snapshot's notes or date, or delete one recorded by mistake. Today a snapshot can only be undone right after Record snapshot (spec 010); an older one can't be seen as a list or changed at all (backlog #15).

## Background

- A check-in stores only a date and notes ([spec 001](001-data-model.md), `checkins`). Net worth at a check-in comes from each account's latest entry on or before its date ([spec 005](005-calculations.md)), so a check-in holds no balances.
- Two kinds of check-in exist. Those recorded with Record snapshot ([spec 010](010-update-all.md)) have no entries pointing at them. Those from the spreadsheet import ([spec 006](006-spreadsheet-import.md)), and those saved by the first version of Update all, have entries whose `checkin_id` points at them. Spec 004's `delete_checkin` refuses a check-in that live entries point to, and `save_entry` refuses an entry whose `checkin_id` names a check-in that isn't live.
- The import finds check-ins by date and entries by account and date (`save_entry` updates a same-day entry), so running the import again after an imported snapshot was deleted brings that snapshot back, re-linking the entries on its date. The spreadsheet still holds it.
- The history, growth figures and charts are measured at check-in dates (`Ledger::history`, `Ledger::growth`, spec 011), so deleting a snapshot removes that point from them and changing its date moves it.
- How screens are built: [spec 007](007-accounts-screens.md), "Core: `newt_core::screens`". The closest existing screen is the groups list (spec 007, "Groups"): a list edited in place with Delete confirmed in the row.

## Scope

In:
- A **Snapshots** screen at `/snapshots`, with a sidebar link after Allocation.
- Each snapshot, newest first: date, net worth in the display currency, change since the snapshot before it, that change split by category, notes, and an "Imported" label when balances are linked to it.
- The growth figures of each snapshot, as the spreadsheet's History tab had them, with a chart of one figure at a time above the table.
- A light background on the snapshot that closes each year, so that year can be compared with year at a glance.
- Edit a snapshot in place: its notes always, its date only when no entries are linked to it.
- Delete a snapshot, confirmed in the row.
- New core functions in `newt_core::screens::snapshots` and a Tauri command for each.

Out (and where it goes instead):
- Recording a snapshot: Record snapshot at the top right of this screen (spec 010, 026).
- Editing balances: the account screen (spec 007) and the Accounts list (spec 026).
- Undoing a delete: a deleted snapshot is recorded again with Record snapshot on the same date. An imported one comes back by running the import again.
- Asset allocation at each snapshot: phase 2.

## Design

The heading row has **Record snapshot** at the top right ([spec 026](026-inline-balance-update.md)). Each row has **PDF** ([spec 045](045-snapshot-pdf.md)) beside its date.

### Terms

- **Linked balances** of a snapshot: the live entries whose `checkin_id` is that check-in.
- **Imported snapshot:** one with at least one linked balance. In practice these came from the spreadsheet import (or the first version of Update all).

### Core: `screens::snapshots`

```rust
pub struct SnapshotsScreen {
    pub display_currency: String,
    pub today: String,
    pub categories: Vec<String>,      // column names for `category_changes`
    pub rows: Vec<SnapshotRow>,       // newest first
    pub missing_rates: Vec<String>,   // pairs missing for any row, each once
}

pub struct SnapshotRow {
    pub id: String,
    pub date: String,
    pub notes: Option<String>,
    pub net_worth: Option<Amount>,    // None when an FX rate is missing on that date
    pub change: Option<Amount>,       // net worth minus the next older row's; None for the oldest or when either is None
    pub category_changes: Vec<Amount>, // in `categories` order; empty when `change` is None
    pub linked_balances: u32,
    pub date_locked: bool,            // linked_balances > 0
    pub year_end: bool,               // closes its year, see "Year-end snapshots"
    pub growth: SnapshotGrowth,       // see "Growth figures"
    pub history_notes: Vec<String>,   // annotations on this date with no account
}

pub struct SnapshotGrowth {
    pub avg_monthly: Option<Amount>,     // since the first snapshot
    pub yoy_change: Option<Amount>,      // net worth minus a year earlier
    pub yoy: Option<Percent>,            // value "8.5", text "+8.5%"
    pub avg_monthly_2y: Option<Amount>,
    pub current_monthly: Option<Amount>, // since the snapshot before
}

pub struct SnapshotInput {
    pub id: String,
    pub date: String,
    pub notes: String,                // empty for none
}
```

`snapshots_screen(db, today, display_currency)` lists every live check-in. Two live check-ins on one date (possible in old data) are two rows with the same net worth; the change between them is 0. Rows on the same date are ordered by ID.

**Change by category.** The columns are each asset account type (Cash, Investment, Property and so on, in list order), then **Loans & cards** for every liability type together. A column appears only if it has a value at some snapshot. Cash held in another account, such as a brokerage's, counts as Cash, as in What it's made of (spec 011). Debts are not taken off the assets they were borrowed against. Each cell is what the category added to the change since the next older snapshot: paying down a debt is positive, owing more is negative. The cells of a row add up to its change.

**Growth figures.** Average monthly growth since the first snapshot, year-over-year change and percentage, 2-year average monthly growth and current monthly growth, as [spec 005](005-calculations.md), "Growth metrics", defines them (`Ledger::growth_from`). A figure is none when there isn't enough history, or when a rate is missing on a date it needs; the other rows and figures still show.

**Year-end snapshots.** `year_end` marks the last snapshot dated in each calendar year, counting one dated 1 to 7 January as the year before, because a year-end check-in is often recorded then. A year with no late snapshot still marks its last one. The year still running is marked only when that last snapshot is in December.

`update_snapshot(db, input, today, display_currency)` in one write updates the check-in's date and notes:

- `id` must be a live check-in (general error otherwise).
- `date` is required, must read as a date, and can't be after today (errors on `date`).
- A changed date is refused when the snapshot has linked balances: "This snapshot came with balances from the import, so its date can't change. Delete it and record a new one instead." (on `date`).
- A changed date is refused when another live check-in is on the new date: "A snapshot is already recorded on 2026-09-30" (on `date`).
- Notes are trimmed; empty means none.
- Nothing that didn't change is written (the write path already logs only changed columns).

It returns the refreshed `SnapshotsScreen`.

`delete_snapshot(db, id, today, display_currency)` deletes a snapshot in one write and returns the refreshed screen. The owner chose to keep linked balances (2026-12-20):

1. Each linked balance is unlinked: its `checkin_id` is set to none through `save_entry`, so the change is logged and its parts, ownership, book value and notes stay as they are.
2. The check-in is soft deleted with `delete_checkin`, which now finds no linked entries.

Net worth on every date stays the same, because no entry is removed. The snapshot's date leaves the history, growth figures and charts. Annotations on that date (the import's History notes) are kept: they belong to a date, not to a check-in.

### The screen

`app/src/routes/snapshots/+page.svelte` renders `app/src/lib/SnapshotsList.svelte`:

- Title "Snapshots" and a Details that reads "Each snapshot marks a date your history and growth are measured at. Its net worth comes from each account's latest balance on that date."
- A **Why?** link beside a row's Change opens [Why it changed](041-why-it-changed.md) for the two snapshots.
- Above the table, a **Growth** card: a line chart of one growth figure at each snapshot, with a switch between Avg monthly, YoY, YoY % (shown first), 2-yr avg monthly and Current monthly. A figure with no values shows "Not enough history". With no snapshots there is no card.
- A table in three parts, with a vertical rule between them. Date; then Avg monthly, YoY, YoY %, 2-yr avg monthly and Current monthly; then Net worth with the currency in its header, Change, one column for each category, an actions column and Notes. A figure that can't be worked out is left empty. Each snapshot is one line. "Imported" follows the date of an imported snapshot (hovering shows "From the import · 23 balances"). A table too wide for the window scrolls sideways, and the date column stays at the left.
- A year-end row has a light accent tint across it (hovering shows "Year end").
- Change, the growth figures and the category cells show ▲ in the "up" colour for a gain and ▼ in the "down" colour for a loss, as on the History and Allocation screens. A zero has neither. A missing net worth shows "No rate" and the screen lists `missing_rates` once under the table, as the dashboard does.
- A **Notes** tag follows the date of a snapshot with History notes (the spreadsheet's History Notes column, imported as annotations with no account); hovering shows them.
- **Edit** turns the row into a form: Date (read only, with the hint "Its date comes from the import" when `date_locked`), Notes, Save, Cancel. Field errors show beside their field. One row is edited at a time.
- **Delete** asks in a full-width row under it: "Delete the snapshot of 2026-09-30? It leaves history and charts. Balances are kept." with Delete and Cancel. An imported snapshot adds: "Importing again restores it."
- With no snapshots: "No snapshots yet."
- The sidebar gets a **Snapshots** link after Allocation.

### Tauri commands

Each returning `Result<T, ScreenError>`: `snapshots_screen(display_currency)`, `update_snapshot(input, display_currency)`, `delete_snapshot(id, display_currency)` (the writes return the refreshed screen, so they take the display currency too). They pass `screens::today()`. Bindings are regenerated.

### Decisions made in this spec

1. An imported snapshot's date can't be edited. Its balances are dated with it, so moving only the check-in would measure history at a date its balances weren't taken on, and the next import would add the original date back. Deleting it and recording a new one is the honest way to move it.
2. Two snapshots can't be moved onto one date. Record snapshot already treats a date with a snapshot as recorded (spec 010, decision 3).
3. No undo for a delete. A snapshot is only a date, so recording it again restores it exactly; an imported one also comes back with the import. While an imported snapshot is deleted, its unlinked entries are outside the import's removal pass (which only looks at entries linked to live check-ins), so a map change that no longer produces one of them leaves it in place until the snapshot is imported again; that is accepted.
4. The screen gets its own sidebar link rather than sitting under Settings, because it is part of the regular check-in routine, not a one-time setup.

5. Notes is its own column, never wrapped, and comes after Edit and Delete so that a long note doesn't push them out of view.

## Acceptance criteria

- [x] `snapshots_screen` lists live check-ins newest first with net worth, change since the next older row, notes, `linked_balances` and `date_locked`; a date missing a rate shows no net worth and names the pair once (core tests with hand-worked numbers).
- [x] Each row splits its change by category, with brokerage cash counted as Cash and all debts in one column, and the cells add up to the change (core and component tests).
- [x] `update_snapshot` changes notes on any snapshot, changes the date of a snapshot with no linked balances, and refuses a date after today, a date that doesn't read, a date already used by another live snapshot, and a date change on a snapshot with linked balances, writing nothing when refused (core tests).
- [x] `delete_snapshot` on a recorded snapshot soft deletes it with one logged change; on an imported one it unlinks every linked entry (one logged `checkin_id` change each, parts untouched) and deletes the check-in in the same write; net worth on every date is unchanged and `Ledger::history` no longer has the date; running the import again afterwards brings the snapshot back with its entries linked (core tests, the last with the import test workbook).
- [x] Component tests for `SnapshotsList`: rows and labels, edit with a locked date, field errors, delete confirm and cancel, the empty state.
- [x] A flow test: open Snapshots from the sidebar, edit a snapshot's notes, delete one, and see the list update.
- [x] `cargo fmt`, `cargo clippy -- -D warnings`, `cargo test`, `npm run check`, `npm run test` and `npm run test:e2e` pass, and the bindings are current.
- [x] The last snapshot of each year is marked, one dated 1 to 7 January counting as the year before, and the running year's only if in December (core tests); its row is tinted (component test).
- [x] Each row has the five growth figures, matching `Ledger::history`, and the chart shows the one picked (core and component tests).
- [ ] Manual check (milestone M4 check): on the imported database, open Snapshots, check the newest net worth matches the dashboard's last snapshot, add a note to one, record a snapshot from Update all and delete it here, and see the dashboard's history drop that date.
- [x] Docs updated (ARCHITECTURE, NEXT_STEPS, BACKLOG #15, specs index, PHASE_1_PLAN).

## Open questions

None. Answered by the owner on 2026-12-20: deleting a snapshot keeps the balances linked to it and only removes the snapshot's date (they are unlinked). The other options were deleting the linked balances too, or not allowing imported snapshots to be deleted.

## Lesson

Deleting a parent row that other rows point at: the choices (refuse, cascade, unlink) and why NeWT unlinks. A short section in a later lesson rather than a lesson of its own.

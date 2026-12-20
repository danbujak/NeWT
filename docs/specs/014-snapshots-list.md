# 014: The snapshots list

Status: Ready (one owner question pending, see Open questions; the build follows the recommended answer unless the owner picks another)
Phase: 1
Depends on: [001 data model](001-data-model.md), [004 core storage](004-core-storage.md), [005 calculations](005-calculations.md), [006 spreadsheet import](006-spreadsheet-import.md), [010 Update all and Record snapshot](010-update-all.md)
Last updated: 2026-12-20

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
- A **Snapshots** screen at `/snapshots`, with a sidebar link under Update all.
- Each snapshot, newest first: date, net worth in the display currency, change since the snapshot before it, notes, and a "From the import" label with the number of balances linked to it.
- Edit a snapshot in place: its notes always, its date only when no entries are linked to it.
- Delete a snapshot, confirmed in the row.
- New core functions in `newt_core::screens::snapshots` and a Tauri command for each.

Out (and where it goes instead):
- Recording a snapshot: Record snapshot on Update all and the dashboard (spec 010, 011).
- Editing balances: the account screen (spec 007) and Update all (spec 010).
- Undoing a delete: a deleted snapshot is recorded again with Record snapshot on the same date. An imported one comes back by running the import again.
- Growth figures per snapshot (year over year, monthly averages): `newt history` and the dashboard show them. Add a column later if wanted.
- Asset allocation at each snapshot: phase 2.

## Design

### Terms

- **Linked balances** of a snapshot: the live entries whose `checkin_id` is that check-in.
- **Imported snapshot:** one with at least one linked balance. In practice these came from the spreadsheet import (or the first version of Update all).

### Core: `screens::snapshots`

```rust
pub struct SnapshotsScreen {
    pub display_currency: String,
    pub today: String,
    pub rows: Vec<SnapshotRow>,       // newest first
    pub missing_rates: Vec<String>,   // pairs missing for any row, each once
}

pub struct SnapshotRow {
    pub id: String,
    pub date: String,
    pub notes: Option<String>,
    pub net_worth: Option<Amount>,    // None when an FX rate is missing on that date
    pub change: Option<Amount>,       // net worth minus the next older row's; None for the oldest or when either is None
    pub linked_balances: u32,
    pub date_locked: bool,            // linked_balances > 0
}

pub struct SnapshotInput {
    pub id: String,
    pub date: String,
    pub notes: String,                // empty for none
}
```

`snapshots_screen(db, today, display_currency)` lists every live check-in. Two live check-ins on one date (possible in old data) are two rows with the same net worth; the change between them is 0. Rows on the same date are ordered by ID.

`update_snapshot(db, input, today, display_currency)` in one write updates the check-in's date and notes:

- `id` must be a live check-in (general error otherwise).
- `date` is required, must read as a date, and can't be after today (errors on `date`).
- A changed date is refused when the snapshot has linked balances: "This snapshot came with balances from the import, so its date can't change. Delete it and record a new one instead." (on `date`).
- A changed date is refused when another live check-in is on the new date: "A snapshot is already recorded on 2026-09-30" (on `date`).
- Notes are trimmed; empty means none.
- Nothing that didn't change is written (the write path already logs only changed columns).

It returns the refreshed `SnapshotsScreen`.

`delete_snapshot(db, id, today, display_currency)` deletes a snapshot in one write and returns the refreshed screen. With the recommended answer to the open question:

1. Each linked balance is unlinked: its `checkin_id` is set to none through `save_entry`, so the change is logged and its parts, ownership, book value and notes stay as they are.
2. The check-in is soft deleted with `delete_checkin`, which now finds no linked entries.

Net worth on every date stays the same, because no entry is removed. The snapshot's date leaves the history, growth figures and charts. Annotations on that date (the import's History notes) are kept: they belong to a date, not to a check-in.

### The screen

`app/src/routes/snapshots/+page.svelte` renders `app/src/lib/SnapshotsList.svelte`:

- Title "Snapshots" and one line: "Each snapshot marks a date your history and growth are measured at. Its net worth comes from each account's latest balance on that date."
- A table: Date, Net worth, Change, Notes, and an actions column. An imported snapshot shows "From the import · 23 balances" under its date. A missing net worth shows "No rate" and the screen lists `missing_rates` once under the table, as the dashboard does.
- **Edit** turns the row into a form: Date (read only, with the hint "Its date comes from the import" when `date_locked`), Notes, Save, Cancel. Field errors show beside their field. One row is edited at a time.
- **Delete** asks in the row: "Delete the snapshot of 2026-09-30? Its date leaves your history and charts. Account balances are kept." with Delete and Cancel. An imported snapshot adds: "Running the import again brings it back."
- With no snapshots: "No snapshots yet. Record one from Update all or the dashboard."
- The sidebar gets a **Snapshots** link after Update all.

### Tauri commands

Each returning `Result<T, ScreenError>`: `snapshots_screen(display_currency)`, `update_snapshot(input, display_currency)`, `delete_snapshot(id, display_currency)` (the writes return the refreshed screen, so they take the display currency too). They pass `screens::today()`. Bindings are regenerated.

### Decisions made in this spec

1. An imported snapshot's date can't be edited. Its balances are dated with it, so moving only the check-in would measure history at a date its balances weren't taken on, and the next import would add the original date back. Deleting it and recording a new one is the honest way to move it.
2. Two snapshots can't be moved onto one date. Record snapshot already treats a date with a snapshot as recorded (spec 010, decision 3).
3. No undo for a delete. A snapshot is only a date, so recording it again restores it exactly; an imported one also comes back with the import. While an imported snapshot is deleted, its unlinked entries are outside the import's removal pass (which only looks at entries linked to live check-ins), so a map change that no longer produces one of them leaves it in place until the snapshot is imported again; that is accepted.
4. The screen gets its own sidebar link rather than sitting under Settings, because it is part of the regular check-in routine, not a one-time setup.

## Acceptance criteria

- [ ] `snapshots_screen` lists live check-ins newest first with net worth, change since the next older row, notes, `linked_balances` and `date_locked`; a date missing a rate shows no net worth and names the pair once (core tests with hand-worked numbers).
- [ ] `update_snapshot` changes notes on any snapshot, changes the date of a snapshot with no linked balances, and refuses a date after today, a date that doesn't read, a date already used by another live snapshot, and a date change on a snapshot with linked balances, writing nothing when refused (core tests).
- [ ] `delete_snapshot` on a recorded snapshot soft deletes it with one logged change; on an imported one it unlinks every linked entry (one logged `checkin_id` change each, parts untouched) and deletes the check-in in the same write; net worth on every date is unchanged and `Ledger::history` no longer has the date; running the import again afterwards brings the snapshot back with its entries linked (core tests, the last with the import test workbook).
- [ ] Component tests for `SnapshotsList`: rows and labels, edit with a locked date, field errors, delete confirm and cancel, the empty state.
- [ ] A flow test: open Snapshots from the sidebar, edit a snapshot's notes, delete one, and see the list update.
- [ ] `cargo fmt`, `cargo clippy -- -D warnings`, `cargo test`, `npm run check`, `npm run test` and `npm run test:e2e` pass, and the bindings are current.
- [ ] Manual check (milestone M4 check): on the imported database, open Snapshots, check the newest net worth matches the dashboard's last snapshot, add a note to one, record a snapshot from Update all and delete it here, and see the dashboard's history drop that date.
- [ ] Docs updated (ARCHITECTURE, NEXT_STEPS, BACKLOG #15, specs index, PHASE_1_PLAN).

## Open questions

1. **What does deleting a snapshot do to the balances linked to it?** Asked of the owner on 2026-12-20. Options: (a) keep the balances and only remove the snapshot's date, unlinking them; (b) delete the linked balances too, so net worth on that date falls back to each account's previous balance; (c) allow deleting only snapshots with no linked balances, so imported ones stay. **Recommended: (a)**, because a snapshot is only a date and single balances can still be deleted on the account screen. The design above follows (a). If the owner picks (b), step 1 of `delete_snapshot` deletes each linked entry with `delete_entry` instead, and the confirm line says "Its 23 balances are deleted too." If (c), `delete_snapshot` refuses a snapshot with linked balances and the row shows no Delete for it.

## Lesson

Deleting a parent row that other rows point at: the choices (refuse, cascade, unlink) and why NeWT unlinks. A short section in a later lesson rather than a lesson of its own.

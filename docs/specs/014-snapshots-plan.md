# 014 build plan: the snapshots list

How to implement [spec 014](014-snapshots-list.md). The spec is the source of truth for behaviour; this plan says where each piece goes, in the order to build it. One branch, one PR against `main`, squash merged. Paste a short version of this plan into the PR description and link this file. If the build differs from this plan, say how in one line at the top of this file.

Don't build this at the same time as spec 015 or spec 010's Mark the rest unchanged addition: all three regenerate `bindings.ts` and edit `testing.ts`. Whichever merges later rebases and regenerates the bindings.

Before building, check spec 014's open question. If it still has no owner answer, build the recommended answer (a): unlink and keep the balances. If the owner picked (b) or (c), the spec says what changes; only Step 3's `delete_snapshot`, its tests and the confirm text differ.

Before starting, read [AGENTS.md](../../AGENTS.md) and spec 014, then the code this builds on:

- `crates/newt-core/src/store.rs`: `Writer::update_checkin`, `delete_checkin` (refuses while live entries point at the check-in, through `not_in_use`), `save_entry`, and `Queries::checkins` (live, ordered by date then ID), `checkin`, `entries_for_checkin`.
- `crates/newt-core/src/calc.rs`: `Ledger::load`, `Ledger::net_worth` (returns `Error::MissingFxRates { pairs, .. }` when a rate is missing), `checkin_dates`.
- `crates/newt-core/src/screens/snapshot.rs` (Record snapshot; reuse its patterns for dates and missing rates) and `screens/groups.rs` (a list edited in place).
- `crates/newt-core/src/screens/mod.rs`: `ScreenError`, `ScreenResult`, `Amount`, `parse_id`, `parse_currency`, `today()`.
- `app/src/lib/GroupsManager.svelte` and its test (edit in place, delete confirmed in the row), `Dashboard.svelte` (how missing rates are shown), `Sidebar.svelte`, `api.ts`, `testing.ts` (`fakeCore`), `app/tests/fakes.ts`.

## Build environment notes

- The Rust tests need `app/build/` to exist: run `npm run build` in `app/` once, or create an empty `app/build/index.html`.
- On a Linux container, compiling `newt-app` needs `apt-get update && apt-get install -y libwebkit2gtk-4.1-dev libgtk-3-dev`.
- Playwright in a container: use the preinstalled Chromium (`/opt/pw-browsers/chromium`) instead of running `playwright install`.
- Svelte here is new enough that `{@const}` is deprecated: use `{const x = $derived(...)}`.
- Regenerate the bindings with `cargo test -p newt-app -- --ignored write_bindings` after changing commands.

## Step 1: types (core)

New file `crates/newt-core/src/screens/snapshots.rs`; in `screens/mod.rs` add `mod snapshots;` and `pub use snapshots::*;` and mention spec 014 in the module's doc comment. The name sits beside the existing `snapshot.rs` (Record snapshot); give the new file a doc comment saying it is the list screen, and keep Record snapshot where it is.

`SnapshotsScreen`, `SnapshotRow` and `SnapshotInput` exactly as in the spec. Read structs derive `Clone, Debug, PartialEq, Eq, Serialize`; `SnapshotInput` also `Default, Deserialize`; all get `#[cfg_attr(feature = "specta", derive(specta::Type))]`. `linked_balances` is `u32`.

## Step 2: the read (core)

`pub fn snapshots_screen(db: &Db, today: NaiveDate, display_currency: &str) -> ScreenResult<SnapshotsScreen>`:

1. `let display = parse_currency("display_currency", display_currency)?;` and `let ledger = Ledger::load(db)?;`.
2. `let checkins = db.checkins()?;` (oldest first). For each, `linked_balances = db.entries_for_checkin(c.id)?.len()`. If that is one query per check-in and slow on about 60 check-ins, add a `Queries::linked_entry_counts() -> HashMap<CheckinId, u32>` with one `GROUP BY checkin_id` query over live entries; either is fine.
3. Net worth per distinct date: `ledger.net_worth(date, display)`; on `Err(Error::MissingFxRates { pairs, .. })` the row's `net_worth` is `None` and each pair is added once to `missing_rates`, formatted with the existing `pair_texts` in `screens/mod.rs` ("USD to CAD"). Any other error is returned.
4. Walk oldest to newest: `change` is this row's net worth minus the previous row's when both are `Some`. Then reverse, so rows are newest first (same-date rows by ID, newest first after the reverse is fine; keep it stable).
5. `date_locked = linked_balances > 0`. `today` goes into the screen as text.

## Step 3: the writes (core)

`pub fn update_snapshot(db: &mut Db, input: &SnapshotInput, today: NaiveDate, display_currency: &str) -> ScreenResult<SnapshotsScreen>`:

1. Parse `input.id` as a `CheckinId` (`parse_id`); load it with `db.checkin(id)`, mapping `NotFound` to `ScreenError::general("this snapshot no longer exists")`.
2. Date: empty is `ScreenError::field("date", "enter a date")`; then parse and refuse a future date with the helper `snapshot.rs` uses (`parse_screen_date` from `update_all`), keeping the field `date`.
3. If the date changed: refuse with the spec's message when `entries_for_checkin(id)` isn't empty; refuse when another live check-in (different ID) has the new date.
4. `notes`: trim; empty is `None`.
5. `db.write(|w| w.update_checkin(&updated))`, then return `snapshots_screen(...)`.

`pub fn delete_snapshot(db: &mut Db, id: &str, today: NaiveDate, display_currency: &str) -> ScreenResult<SnapshotsScreen>`:

1. Parse and load as above.
2. In one `db.write(|w| { ... })`: for each `entry` in `w.entries_for_checkin(id)?`, set `entry.checkin_id = None` and `w.save_entry(&entry)?` (the entry keeps its ID, so this is an update; parts are matched by kind and currency and unchanged, so only `checkin_id` is logged); then `w.delete_checkin(id)`.
3. Return `snapshots_screen(...)`.

Check in a test that `save_entry` on an unchanged entry with only `checkin_id` cleared writes exactly one `changes` row for that entry and none for its parts. If it writes more, fix that in `save_entry`'s comparison rather than working around it here, and say so in the PR.

## Step 4: core tests (`crates/newt-core/tests/snapshots.rs`)

Build a small fixture in the test file (or reuse `tests/support`): two accounts (one CAD cash, one USD investment), a USD to CAD rate, three check-ins (2026-03-31, 2026-06-30, 2026-09-30), entries on those dates with hand-worked amounts, the 2026-06-30 entries linked to that check-in (as the import does) and the others not. One test each:

1. The read: three rows newest first, net worth and change worked out by hand in the test comment, `linked_balances` 2 and `date_locked` true only on 2026-06-30.
2. A missing rate: delete the USD rate (or build a fixture without one); rows on dates that need it have `net_worth: None`, `change: None` next to them, and `missing_rates` names the pair once.
3. `update_snapshot` changes notes on the imported snapshot (one `changes` row) and the date of a recorded one.
4. Refusals, each writing nothing (compare the `changes` count): date after today, date that doesn't read, empty date, a date used by another snapshot, a date change on the imported snapshot, an unknown ID.
5. `delete_snapshot` on a recorded snapshot: one `changes` row; it is gone from the screen and from `Ledger::load(db)?.checkin_dates()`.
6. `delete_snapshot` on the imported one: its two entries have `checkin_id: None`, the same IDs and parts; the change log has one `checkin_id` change per entry plus the check-in's delete; net worth on 2026-06-30 and today is the same as before.
7. Re-import: in `tests/import.rs` style, import the made-up test workbook, delete one imported snapshot with `delete_snapshot`, import again, and check the snapshot is back (by date) with its entries linked and no duplicate entries.

## Step 5: Tauri commands and bindings (`app/src-tauri/src/lib.rs`)

- `snapshots_screen(db, display_currency: String) -> Result<SnapshotsScreen, ScreenError>`, `update_snapshot(db, input: SnapshotInput, display_currency: String)`, `delete_snapshot(db, id: String, display_currency: String)`, in the shape of the existing screen commands (`db.with(|db| screens::...(db, ..., screens::today(), &display_currency))`).
- Add them to `collect_commands!` after the Record snapshot commands. Regenerate `app/src/lib/bindings.ts` and commit it.

## Step 6: the UI

- `app/src/routes/snapshots/+page.svelte`: renders `<SnapshotsList />`.
- `app/src/lib/SnapshotsList.svelte`:
  - State: `screen`, `loadError`, `editing: SnapshotInput | null` (one row at a time), `editErrors` (from `fieldErrors` in `api.ts`), `confirming: string | null` (the ID being deleted), `rowError` for a refused delete.
  - `load()` calls `commands.snapshotsScreen(DISPLAY_CURRENCY)`; each write replaces `screen` with the answer.
  - The table and texts exactly as in the spec. Amounts go through `Amount.svelte`; the change is shown with its sign as the dashboard does. Under the date of a row with `linked_balances > 0`: `From the import · {n} balances` (singular "balance" for 1).
  - Edit form `<form aria-label="Edit snapshot">`: Date `<input type="date">`, `readonly` with the hint when `date_locked`; Notes `<input type="text">`; Save, Cancel. Starting a new edit or a delete confirm closes the other.
  - Delete confirm in the row with the spec's text (and the import line when `date_locked`).
  - Missing rates under the table: "Net worth isn't shown on dates missing a rate: USD to CAD", with the pair texts from the core, worded like the dashboard's note.
  - Empty state from the spec.
- `Sidebar.svelte`: add `onSnapshots = path.startsWith('/snapshots')` and a **Snapshots** item after Update all, in the same markup as the others.

## Step 7: UI tests

- `testing.ts`: a made-up `snapshotsScreen` fixture (three rows as in Step 4, one imported with 2 balances, one with `net_worth: null`) and fake answers for the three commands.
- `SnapshotsList.test.ts`:
  1. Rows newest first with date, net worth, change, notes; the imported row shows "From the import · 2 balances"; the missing-rate note shows.
  2. Edit on the imported row shows the date read only with the hint; Save sends `update_snapshot` with the input; a `date` field error shows beside the date.
  3. Edit on a recorded row lets the date change and sends it.
  4. Delete asks in the row; Cancel sends nothing; Delete sends `delete_snapshot` with the ID; the imported row's confirm says the import brings it back.
  5. Empty screen shows the empty text.
- `Sidebar.test.ts`: the Snapshots link, highlighted on `/snapshots`.
- Playwright `app/tests/snapshots.spec.ts` with stateful fakes (`fakes.ts`): click Snapshots in the sidebar, edit one row's notes, delete another, and see the table change.

## Step 8: docs in the same PR

- Spec 014: tick the acceptance criteria as they pass; Status "Done (manual check at the milestone M4 check)".
- Spec 010: in Scope "Out", the line on editing or deleting a past check-in now points to spec 014.
- Spec 004: under the write rules table, one line saying the Snapshots screen (spec 014) unlinks entries before `delete_checkin`.
- `docs/specs/README.md`: 014's status.
- `docs/BACKLOG.md`: #15 status "Done" pointing to spec 014.
- `docs/ARCHITECTURE.md`: add `screens::snapshots` and `/snapshots` where the screens are listed.
- `docs/NEXT_STEPS.md` and `docs/PHASE_1_PLAN.md`: 014 built.

## Checks before opening the PR

`cargo fmt --all`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace` (which also checks the bindings are current), and from `app/`: `npm run check`, `npm run test`, `npm run test:e2e`.

## Manual check

As in spec 014's acceptance criteria, done by the owner at the milestone M4 check.

# 010 build plan: separate balance updates from snapshots

Built as described, with two small differences: `check_update_row` also takes `today`, and an empty screen date means today. How to implement the reworked [spec 010](010-update-all.md). The spec is the source of truth for behaviour; this plan says where each piece goes, in the order to build it. One branch, one PR against `main`, squash merged. Paste a short version of this plan into the PR description and link this file.

Before starting, read [AGENTS.md](../../AGENTS.md), spec 010, and the code it replaces: `crates/newt-core/src/screens/checkin.rs`, `crates/newt-core/tests/checkin.rs`, `app/src/lib/UpdateAll.svelte` and its tests. Much of that code is reused (the row reading, differences, rate handling, sections), so move and adapt it rather than writing it fresh.

## Build environment notes

- The Rust tests need `app/build/` to exist: run `npm run build` in `app/` once, or create an empty `app/build/index.html`.
- On a Linux container, compiling `newt-app` needs `apt-get update && apt-get install -y libwebkit2gtk-4.1-dev libgtk-3-dev`.
- Playwright in a container: point it at the preinstalled Chromium (`PLAYWRIGHT_CHROMIUM_PATH=/opt/pw-browsers/chromium` if the config reads it) instead of running `playwright install`.
- Svelte here is new enough that `{@const}` is deprecated: use `{const x = $derived(...)}`.

## Step 1: migration 0002 (core)

- Add `crates/newt-core/migrations/0002_drop_checkin_draft.sql` with `DELETE FROM local_settings WHERE key = 'checkin_draft';`.
- Add `(2, include_str!("../migrations/0002_drop_checkin_draft.sql"))` to `MIGRATIONS` in `crates/newt-core/src/db.rs`. Never edit `0001_initial.sql`.
- Update the doc comment on `delete_local_setting` in `store.rs` (it mentions `checkin_draft`).
- Test (in `crates/newt-core/src/db.rs` tests or a new `tests/migrations.rs`): build a version-1 database (run only migration 1, or open, set `checkin_draft` and another key, then reset `schema_migrations` to 1), reopen, and check `checkin_draft` is gone, the other key is kept, and `SCHEMA_VERSION` is 2. Check any existing test that asserts the schema version.

## Step 2: `screens::update_all` (core)

New file `crates/newt-core/src/screens/update_all.rs`; in `screens/mod.rs` replace `mod checkin; pub use checkin::*;` with `mod update_all; mod snapshot;` and their `pub use`. Delete `checkin.rs` once everything has moved.

Types (all `Serialize`/`Deserialize` as needed, with `#[cfg_attr(feature = "specta", derive(specta::Type))]`, as in `checkin.rs`):

- `RowInput`, `RowPart` (from `DraftRow`/`DraftPart`, without `status`).
- `RateBox` (the old `fx_*` draft fields: `rate`, `typed`, `source`, `rate_date`, `for_date`), `RateView { rate: RateBox, tag: Option<String>, needs_fetch: bool, error: Option<ScreenError> }`.
- `UpdateAllScreen { date, today, display_currency, sections: Vec<UpdateSection>, summary: UpdateSummary }`, `UpdateSection { type_name, accounts: Vec<UpdateRow> }`.
- `UpdateRow`: the fields of `CheckinAccount` plus `stale: bool` and `start: RowInput`; drop the `row` index.
- `UpdateSummary { net_worth: Option<Amount>, missing_rates: Vec<String>, last_snapshot: Option<String>, change: Option<Amount>, updated: u32, total: u32, snapshot_on_date: bool }`.
- `RowCheck { parts: Vec<PartPreview>, errors: Vec<ScreenError>, changed: bool }` (keep `PartPreview`).
- `RowUndo { entry_id: String, previous: Option<EntryInput> }`, `RowSaved { row: UpdateRow, summary: UpdateSummary, undo: RowUndo }`, `RowUndone { row: UpdateRow, summary: UpdateSummary }`.
- Keep `FetchedRate`.

Internals, adapted from `checkin.rs`:

- `RowAccount` and `row_accounts(db, ledger, date)`: same, but `latest` is `ledger.latest_entry(account, date)` (on or before the screen date), and "open" means open on `date`. `fresh_row` becomes `start_input() -> RowInput`.
- `last_snapshot(ledger, date) -> Option<NaiveDate>`: the latest of `ledger.checkin_dates()` strictly before `date`. `is_updated(latest, last_snapshot)`: `latest` exists and (no snapshot, or `latest.date > snapshot`). Share both with `snapshot.rs` (make them `pub(super)`).
- `read_row(account, &RowInput) -> (Option<ReadRow>, Vec<PartPreview>, Vec<ScreenError>)`: the per-row body of `read_draft`, with field names relative to the row (`parts.1.amount`, not `rows.3.parts.1.amount`).
- `uses_rate(read, account, display)`: the `rate_needed` test from `Context::preview`, for one row.
- `read_rate(&RateBox, date) -> (RateBox, Option<Decimal>, Option<ScreenError>)`: the clearing and parsing from `read_draft`, with the error on `rate`, except that any rate whose `for_date` isn't `date` is cleared, typed or not (spec 010, "The rate box").
- `summary(ledger, accounts, date, display)`: net worth (catch `Error::MissingFxRates` as before), last snapshot, change, `updated`/`total`, `snapshot_on_date`.
- `update_row(account, ledger, display)`: builds an `UpdateRow` (the old `sections()` body for one account).

Public functions:

- `update_all_screen(db: &Db, date: &str, today: NaiveDate, display_currency: &str) -> ScreenResult<UpdateAllScreen>`; refuse a date after `today` on `date`.
- `check_update_row(db: &Db, date: &str, row: &RowInput, rate: &RateBox, display_currency: &str) -> ScreenResult<RowCheck>`. `changed` compares the read row with the start values: parts by kind and currency (an added part with amount 0 isn't a change), ownership, book value. An account that isn't open on `date` is a general error.
- `save_update_row(db: &mut Db, date: &str, row: &RowInput, rate: &RateBox, today: NaiveDate, display_currency: &str) -> ScreenResult<RowSaved>`: check, refuse the first error, then decide `save_rate`: `Some(rate)` only when `uses_rate` is true for this row and the box (after `read_rate` for `date`) is typed and reads; a typed box that doesn't read is refused on `rate`. Unlike `save_checkin`, never save a rate the row doesn't use, and never require one: a USD row saves with no rate. Then one `db.write`: save the rate, read `w.entry_on(account, date)`, convert it to `EntryInput` for `previous` (write a small `entry_input(&Entry) -> EntryInput` helper in `entries.rs`, which `entry_form` can reuse), build the entry (keep the old entry's `id`, `notes` and `checkin_id`; new entries get `checkin_id: None`), `w.save_entry`. Map `Error::Invalid { field: "parts" | "book_value" | "ownership" }` to that field, as `save_checkin` does. Reload the ledger for the returned row and summary.
- `undo_update_row(db: &mut Db, date: &str, undo: &RowUndo, today, display_currency) -> ScreenResult<RowUndone>`: no `previous` means `delete_entry`; otherwise call `entries::save_entry(db, previous)`, which updates by ID and keeps `checkin_id`. Return the refreshed row and summary.
- `rate_view(date: &str, rate: &RateBox) -> ScreenResult<RateView>` (no database needed).
- `fetch_update_rate(source: &impl RateSource, date: &str) -> ScreenResult<FetchedRate>` (the old `fetch_checkin_rate`, error on `rate`).
- `apply_update_rate(db: &mut Db, date: &str, current: &RateBox, fetched: &FetchedRate) -> ScreenResult<RateView>`: if `fetched.asked_for` isn't `date`, store nothing and return `rate_view(date, current)`. Otherwise `fx::store_bank_rate`; if `current.typed`, return `rate_view(date, current)` (the typed rate is kept); else fill the box from `stored.in_force` (rate, source, date) with `for_date = date`, `typed = false`.

Tests: replace `crates/newt-core/tests/checkin.rs` with `tests/update_all.rs`. Keep its fixture (four accounts, a USD one, a closed one, a property with book value, a check-in on 2026-09-30) and its fake rate source. Cases, one test each:

1. The screen lists open accounts in order, each from its latest entry on or before the date; an account with no entry starts at 0; a date before an entry shows the earlier entry.
2. `stale`, `updated`, `total`: an entry after the last snapshot is updated; one on the snapshot date is not; with a check-in on the screen date, entries since the previous one still count.
3. `check_update_row` differences (hand-worked numbers), `changed`, errors with relative field names, duplicate parts, and the `rate` error for a USD row with an empty box.
4. `save_update_row` writes an entry with no check-in and logs it (count `changes` rows), returns a non-stale row and the new net worth.
5. Saving onto a same-day entry keeps its ID, notes and `checkin_id`; `undo` then restores its parts, ownership and book value.
6. Undo of a new entry deletes it.
7. A typed rate is saved as `manual` only when the row uses it and the box is for that date; a USD row with an empty box saves, and the summary lists the missing pair.
8. A closed account's row fails with nothing written.
9. `rate_view` clears a fetched or typed rate for another date, tags typed and stored rates, and reports a bad number; `apply_update_rate` stores under the publication day, keeps a stored manual rate (spec 009), returns a typed box unchanged, and ignores a fetch for another date; a failed fetch is an error on `rate`.
10. A date after today is refused.

## Step 3: `screens::snapshot` (core)

New file `crates/newt-core/src/screens/snapshot.rs`.

- Types: `StaleAccount { id, name, institution: Option<String>, last_on: Option<String> }`, `SnapshotCheck { date, existing: bool, stale: Vec<StaleAccount>, net_worth: Option<Amount>, missing_rates: Vec<String>, last_snapshot: Option<String>, change: Option<Amount> }`, `SnapshotRecorded { checkin_id, date, created: bool, net_worth: Option<Amount> }`.
- `snapshot_check(db: &Db, date: &str, today, display_currency) -> ScreenResult<SnapshotCheck>`: reuse `row_accounts`, `last_snapshot`, `is_updated` and the net worth part of `summary` from `update_all.rs`.
- `record_snapshot(db: &mut Db, date: &str, rate: &RateBox, today, display_currency) -> ScreenResult<SnapshotRecorded>`: parse and refuse a future date; value the ledger on `date`; on `MissingFxRates`, if the pairs are exactly USD/CAD (either direction) and the box, after `read_rate(rate, date)`, is typed and gives a rate, save it as `manual` in the same write, otherwise return a general error naming the pairs (use `pair_texts`). In one `db.write`: find a live check-in on `date` (`w.checkins()`), or `w.create_checkin(&Checkin::new(date))`. Return `created` and net worth (valued after the write).
- `undo_snapshot(db: &mut Db, checkin_id: &str) -> ScreenResult<()>`: parse the ID, `w.delete_checkin`.

Tests in `tests/snapshot.rs` (reuse the fixture; move shared helpers into the existing `tests/support/mod.rs` if both files need them):

1. `snapshot_check` lists stale accounts in screen order with their last dates, and the net worth and change.
2. `record_snapshot` creates one check-in (one `changes` row), and `newt_core`'s `Ledger::history` then has a row for that date with the expected net worth.
3. Recording on a date that has a check-in returns it with `created: false` and writes nothing.
4. A future date and a missing rate are refused (by `snapshot_check` too); a typed rate for that date fills the gap and is saved as `manual`; a typed rate for another date is ignored.
5. `undo_snapshot` deletes the check-in.

## Step 4: account screen (core and UI)

- `crates/newt-core/src/screens/accounts.rs`: remove `EntryRow.in_checkin` and where it is set.
- `crates/newt-core/tests/screens.rs`: remove the `in_checkin` assertions (around lines 365 and 417), or it won't compile.
- `app/src/lib/AccountDetail.svelte`: remove the "not in a check-in" line. Update `AccountDetail.test.ts` and `app/src/lib/testing.ts` (`in_checkin` fields).

## Step 5: Tauri commands and bindings (`app/src-tauri/src/lib.rs`)

- Remove the five check-in commands; add `update_all_screen`, `check_update_row`, `save_update_row`, `undo_update_row`, `rate_view`, `fetch_update_rate` (takes `date` and the current `rate` box), `snapshot_check`, `record_snapshot`, `undo_snapshot`, with the same pattern as today (`db.with(...)`, `screens::today()`, a `display_currency` argument where the core takes one). `fetch_update_rate(date, rate)` copies `fetch_checkin_rate`: `spawn_blocking` the fetch, then `apply_update_rate(db, &date, &rate, &fetched)` under the lock.
- Update the `collect_commands!` list in `specta_builder`.
- Bindings fix: add `pub fn write_bindings_if_changed(path: &Path) -> Result<bool, String>` that exports to a temporary file (as `bindings_are_current` does), compares it with `path`, and writes `path` only when different, returning whether it wrote. Use it in `run()` under `#[cfg(debug_assertions)]` instead of `export_bindings`. Test: write to a temp path, call it twice; the second call returns `false` and the file's modified time is unchanged.
- Regenerate: `cargo test -p newt-app -- --ignored write_bindings`.

## Step 6: the UI

- `app/src/lib/api.ts`: export whatever the new screens need, as for the current commands.
- Rewrite `app/src/lib/UpdateAll.svelte` to the spec's screen. State it keeps: the screen (from `update_all_screen`), per row the `RowInput` being typed, its latest `RowCheck`, a `saved` map from account ID to `RowUndo`, and the `RateBox`/`RateView`. Per row: send `check_update_row` on each change and drop stale answers (a per-row request counter, as the current component does for the draft); Save calls `save_update_row`, replaces the row and summary from the answer and stores the undo; Undo calls `undo_update_row`. A date change asks in place ("Change the date? Values not yet saved will be cleared.", Change date and Cancel) only when some row has unsaved changes, then reloads. The rate box: on typing set `typed` and `for_date` and call `rate_view`; fetch on load and date change when `needs_fetch`, passing the current box (the core keeps a box that is already typed); if the owner types while the fetch runs, keep the typed box and use only the answer's error, if any (the fetched rate is stored either way); row Save off while fetching. No arithmetic, no rules: everything shown comes from the core.
- New `app/src/lib/RecordSnapshot.svelte`: props `date` (start), `rate` (a `RateBox`, empty by default) and `onchange` (called after record or undo). The button opens an in-place panel: date field, `snapshot_check` on open and on date change, the stale list, net worth and change, Record snapshot or Record anyway, the "already recorded" message, then the recorded message with Undo. Errors show in the panel.
- Update `app/src/lib/testing.ts` and `app/tests/fakes.ts`: remove the draft fixtures, add `updateAllScreen`, `rowCheck`, `snapshotCheck` fixtures with made-up data only (Example Bank, round numbers).
- Component tests (Vitest), replacing `UpdateAll.test.ts`:
  1. Rows by type with last balance and date, stale rows marked, the progress text and the bottom bar from the summary.
  2. Typing calls `check_update_row` and shows the difference and errors beside the right field; Save is off until `changed` and no errors.
  3. Save sends the row and the rate, shows Saved and Undo, and updates the bar; Undo sends the undo value and unlocks the row.
  4. A save the core refuses shows its message on the field and the row stays editable.
  5. The rate is fetched when `needs_fetch`, its tag shows, a failed fetch says to type it, and a rate typed during a fetch is kept.
  6. An added part can be removed; an existing part has no Remove.
  7. Changing the date with unsaved values asks first.
- `RecordSnapshot.test.ts`: the stale list and Record anyway; no stale accounts shows Record snapshot; an existing snapshot shows the message and no button; recording calls `record_snapshot` with the date and rate, shows the result and Undo; Undo calls `undo_snapshot`.
- Flow test, replacing `app/tests/update-all.spec.ts`: open Update all, save two rows, undo one, open Record snapshot, see the stale account listed, Record anyway, and check (through the fakes' recorded calls) that one row's entry stayed saved and one snapshot was recorded. Update the PHASE_1_PLAN testing row to match.

## Step 7: docs in the same PR

- Spec 010: tick the acceptance criteria as they pass; set Status to Done (manual check with milestone M3).
- `docs/specs/README.md`: 010's status.
- `docs/ARCHITECTURE.md`: the sequence diagram and "How data flows" section describe the new calls (the planning PR already rewrote them; check they still match what was built).
- `docs/NEXT_STEPS.md`: 010's rework done.
- `docs/DECISIONS.md`: only if something in the build needed a new decision.
- The lessons are written afterwards, in their own PR (see spec 010's Lesson section).

## Manual check

As in spec 010's acceptance criteria, done by the owner with milestone M3.

## Addition: Balance unchanged

Built after the rework (PR 31), in its own branch and PR; the steps above are already built. The behaviour is in spec 010, "Balance unchanged". Read that section, then `crates/newt-core/src/screens/update_all.rs`, `crates/newt-core/tests/update_all.rs` and `app/src/lib/UpdateAll.svelte`. Everything below reuses what is already there; nothing new is stored and there is no migration.

### Step A1: core (`crates/newt-core/src/screens/update_all.rs`)

- `UpdateRow`: add `pub offer_unchanged: bool` after `stale`, with a doc comment ("Balance unchanged can save this row: it is stale and has a latest entry."). Set it in `Context::update_row` as `self.stale(a) && a.latest.is_some()`. Since the Terms make a stale row's latest entry dated on or before the last snapshot, that entry is always before the screen date; don't add another date check.
- New public function, after `save_update_row`:

  ```rust
  pub fn save_unchanged_row(
      db: &mut Db,
      date: &str,
      account_id: &str,
      today: NaiveDate,
      display_currency: &str,
  ) -> ScreenResult<RowSaved>
  ```

  1. `let context = Context::load(db, date, today, display_currency)?;` (this refuses a bad or future date on `date`), then `let account = context.account(account_id)?;` (an account that isn't open on the date is already a general error there).
  2. `let Some(latest) = &account.latest else { return Err(ScreenError::general("nothing to carry forward: this account has no balance yet")) };` and `if !context.stale(account) { return Err(ScreenError::general("already updated since the last snapshot")) }`.
  3. Build the parts with new IDs, `let parts = latest.parts.iter().map(|p| EntryPart::new(p.kind, p.value)).collect();` (cloning `latest.parts` would reuse the old part IDs, and `entry_parts.id` is a primary key, so the insert would fail), then `let mut entry = Entry::new(&account.account, context.date, parts);` and copy `ownership` and `book_value` from `latest`. Leave `notes` empty and `checkin_id` `None` (`Entry::new`'s defaults; check them).
  4. `db.write(|w| w.save_entry(&entry))`, mapping errors as `save_update_row` does. Factor that `map_err` closure into a small `fn row_write_error(e: Error) -> ScreenError` and use it in both functions.
  5. Return `RowSaved { row, summary, undo: RowUndo { entry_id, previous: None } }`, with `row` and `summary` from `refreshed(...)`.
- `screens/mod.rs` re-exports everything in `update_all` already; check `save_unchanged_row` is reachable as `newt_core::screens::save_unchanged_row`.
- Update the module's doc comment if it lists the public functions.

### Step A2: core tests (`crates/newt-core/tests/update_all.rs`)

Use the existing fixture (check-in on 2026-09-30, entries on and before it) and a screen date after it, with `today_date()`. One test each:

1. `offer_unchanged`: true for a stale account with an entry; false after that account gets an entry dated after the snapshot (save one with `save_update_row`); false for an account with no entry. With no snapshot before the date (a screen date on or before 2026-09-30, or a fresh database with one entry and no check-in), nothing is stale and nothing is offered.
2. `save_unchanged_row` on a stale account: the new `changes` rows are only for `entries` and `entry_parts` (as in `saving_a_row_writes_one_logged_entry_with_no_checkin`), with no `fx_rates` row; the new entry's part IDs differ from the latest entry's; the account's entry on the screen date has the latest entry's parts, ownership and book value (use the property account with a book value and `f.house`, which has 50% ownership and a book value), `notes` empty and `checkin_id` `None`; the returned row has `stale: false` and `offer_unchanged: false`; `summary.updated` is one more than before; `undo.previous` is `None`.
3. A USD account is saved with no rate in the database at all, and the entry keeps its USD parts. The shared fixture stores a USD rate, so build a fresh in-memory database (`Db::open_in_memory`) with a USD account, one check-in, and one entry on or before the check-in's date, and no `fx_rates` row; then use a screen date after the check-in.
4. `undo_update_row` with the returned undo deletes the entry and the row is stale and offered again.
5. Refusals, each writing nothing (compare the `changes` count): an account with no entry (Visa), an account already updated since the snapshot, a closed account (`f.old`), and a date after today (error field `date`). Check "no entry" before "not stale", since an account with no entry is also stale.

### Step A3: Tauri command and bindings (`app/src-tauri/src/lib.rs`)

- Add `save_unchanged_row(db: State<'_, Database>, date: String, account_id: String, display_currency: String) -> Result<RowSaved, ScreenError>`, copying `save_update_row`'s shape (`db.with(|db| screens::save_unchanged_row(db, &date, &account_id, screens::today(), &display_currency))`).
- Add it to `collect_commands!` after `save_update_row`.
- Regenerate the bindings with `cargo test -p newt-app -- --ignored write_bindings` and commit `app/src/lib/bindings.ts`. `UpdateRow` gains `offer_unchanged`, so every TypeScript fixture that builds an `UpdateRow` needs the field (`app/src/lib/testing.ts`; `app/tests/update-all.spec.ts` builds rows in its `row()` helper). `npm run check` finds any that were missed.

### Step A4: the UI (`app/src/lib/UpdateAll.svelte`)

- Add `async function keepUnchanged(id: string)`, a copy of `save` that calls `commands.saveUnchangedRow(screen.date, id, DISPLAY_CURRENCY)` and handles the answer exactly as `save` does (replace the row and summary, reset `rows[id]` from `answer.row.start`, store `saved[id] = answer.undo`, clear `dirty`, `checks` and `rowError` for the row, bump `sent[id]`). Better: share the answer handling in one helper used by both.
- In the row's actions, in the not-saved branch, before Save: show `<button class="btn" type="button">Balance unchanged</button>` when `account.offer_unchanged && (!dirty[account.id] || (checks[account.id] && !checks[account.id].changed && checks[account.id].errors.length === 0))`. `checks[id]` is undefined while a check is on its way after typing, and `changed` can be false when a row doesn't read, so `!checks[id]?.changed` alone would let the button drop typed values. Disable it only while `busy[account.id]`; it doesn't depend on `fetching`, since it uses no rate. Use the row's current `RowCheck` from the core for `changed`, not a comparison in the component.
- Errors from it show in the row's general error line (`rowError[id]`), as Save's do.
- `refreshSummary` (run after Record snapshot records or undoes a snapshot) copies only `stale` from the fresh screen onto the rows. Copy `offer_unchanged` the same way (a map of both, or of the whole row's two flags), or a row could keep a button the core then refuses, or miss one it should have.
- No other screen changes. Undo after it works unchanged (it is `undo_update_row` with `previous: null`).

### Step A5: UI tests

- `app/src/lib/testing.ts`: add `offer_unchanged` to the row fixtures: `true` on one stale row with a last balance, `false` elsewhere.
- `app/src/lib/UpdateAll.test.ts`, new tests:
  1. Balance unchanged shows on the offered row only, and not on a row whose fixture has `offer_unchanged: false`.
  2. After typing a value that the fake `check_update_row` reports as changed, the button is gone; it is back when the check reports unchanged.
  3. Pressing it sends `save_unchanged_row` with the screen date and the account ID (and no row or rate), then the row shows Saved and Undo, and the bottom bar shows the answer's summary. Undo sends `undo_update_row` with `previous: null`.
  4. A refusal (the fake throws a `ScreenError` with an empty field) shows its message on the row, and the row stays editable.
  5. While a typed value's check hasn't answered yet, the button is hidden.
  6. After Record snapshot's `onchange`, a row whose fresh `update_all_screen` answer has `offer_unchanged` changed shows or hides the button accordingly.
- `app/tests/update-all.spec.ts`: add a `save_unchanged_row` handler to the fakes. Tauri sends arguments in camelCase, so it reads `({ accountId })` (see `bindings.ts`); it should set `s.entries[id] = a.amount` so the account counts as updated with its amount kept, and add `'unchanged ' + id` to `s.log`, and return `{ row, summary, undo: { entry_id: 'ent-' + id, previous: null } }` so the existing `undo_update_row` fake can read the ID). Have `row()` set `offer_unchanged: stale(s, a.id)` (every fake account has a last balance), and extend the flow: mark one stale row Balance unchanged, then open Record snapshot and check that account isn't in the stale list while the other stale one is. This changes the flow's existing assertions (progress counts, `sent.log`, `Object.keys(sent.entries)` and which accounts the snapshot panel lists); update them to match.

### Step A6: docs in the same PR

- Spec 010: tick the two new acceptance criteria and set Status back to Done (manual check with milestone M3).
- `docs/specs/README.md`: 010's status back to Done (manual check with M3).
- `docs/ARCHITECTURE.md`: in "How data flows", step 4, add one sentence: Balance unchanged (`save_unchanged_row`) writes a copy of the latest entry dated the screen date, undone the same way.
- `docs/NEXT_STEPS.md`: note that Balance unchanged is built.
- Lesson 10 gets a short paragraph on it afterwards, in the lessons PR, not here.

### Checks before opening the PR

`cargo fmt --all`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace` (which also checks the bindings are current), and from `app/`: `npm run check`, `npm run test`, `npm run test:e2e`. The build environment notes at the top of this plan apply.

## Addition: Mark the rest unchanged

Built after Balance unchanged (PR 35) and after [spec 015](015-account-names-plan.md) (both add a field to `StaleAccount` and touch `RecordSnapshot.svelte` and `UpdateAll.svelte`, so build 015 first and rebase on it). Its own branch and PR. The behaviour is in spec 010, "Mark the rest unchanged" (backlog #19). Read that section, then `crates/newt-core/src/screens/snapshot.rs`, `screens/update_all.rs` (`save_unchanged_row`, `Context`), `crates/newt-core/tests/snapshot.rs`, `app/src/lib/RecordSnapshot.svelte` and `UpdateAll.svelte` (`refreshSummary`, `rows`, `dirty`, `saved`, `checks`). Nothing new is stored and there is no migration.

### Step B1: share the copy (core, `screens/update_all.rs`)

Factor the entry building in `save_unchanged_row` into a `pub(super) fn unchanged_copy(account: &RowAccount, date: NaiveDate) -> Option<Entry>`: `None` when the account has no latest entry, otherwise the copy with new part IDs, ownership and book value, no notes and no check-in. `save_unchanged_row` keeps its refusals and calls it. Its tests must still pass unchanged.

### Step B2: core (`screens/snapshot.rs`)

- `StaleAccount`: add `pub has_balance: bool` (doc: "It has a latest entry, so Balance unchanged can save it.").
- `SnapshotCheck`: add `pub unchanged_count: u32` (doc: "Stale accounts with a balance that aren't in `skip`.").
- `snapshot_check(db, date, skip: &[String], today, display_currency)`: set both. Keep the body in a private `fn check(context: &Context, skip: &[String]) -> ScreenResult<SnapshotCheck>` so `mark_unchanged` and `undo_mark_unchanged` can build the fresh answer from a reloaded context. Update every caller (the Tauri command, tests).
- New types: `pub struct MarkedUnchanged { pub entry_ids: Vec<String>, pub account_ids: Vec<String>, pub check: SnapshotCheck }` (derives as `SnapshotRecorded`).
- `pub fn mark_unchanged(db: &mut Db, date: &str, skip: &[String], today: NaiveDate, display_currency: &str) -> ScreenResult<MarkedUnchanged>`:
  1. `require_date(date)?`, `Context::load(...)` (refuses a bad or future date on `date`).
  2. Collect, in screen order, `context.accounts` that are stale, not in `skip` (compare `a.account.id.to_string()`), and for which `unchanged_copy` gives `Some`. If none: `ScreenError::general("no accounts to mark unchanged")`.
  3. `db.write(|w| { for e in &entries { ids.push(w.save_entry(e)?) } Ok(ids) })`, mapping errors with the existing `row_write_error` in `update_all.rs`, made `pub(super)` like `parse_screen_date` and `typed_rate`.
  4. Reload the context and return `MarkedUnchanged` with `check(&context, skip)`.
- `pub fn undo_mark_unchanged(db: &mut Db, date: &str, entry_ids: &[String], skip: &[String], today: NaiveDate, display_currency: &str) -> ScreenResult<SnapshotCheck>`: parse each ID (`parse_id`), and in one write call `delete_entry` for each that `db.entry(id)` still finds live (skip `NotFound`). Return the fresh check.

### Step B3: core tests (`crates/newt-core/tests/snapshot.rs`)

Use the existing fixture (check-in on 2026-09-30) and a date after it:

1. `snapshot_check` with an empty `skip`: `has_balance` true for stale accounts with an entry, false for one with none (the Visa fixture); `unchanged_count` equals the number with a balance. With one of them in `skip`, the count drops by one and the account is still listed.
2. `mark_unchanged`: one `entries` change (plus parts) per counted account and no `fx_rates` change; each new entry copies the latest entry's parts, ownership and book value with new part IDs; the returned check lists only the account with no balance and the skipped one; `account_ids` are in screen order.
3. Refusals writing nothing: a date after today; a date where every stale account has no balance (or everything is skipped).
4. `undo_mark_unchanged` deletes them all in one write; the check lists them again; an entry already deleted in between is skipped without an error.

### Step B4: Tauri commands and bindings (`app/src-tauri/src/lib.rs`)

- `snapshot_check` gains `skip: Vec<String>`.
- Add `mark_unchanged(db, date: String, skip: Vec<String>, display_currency: String) -> Result<MarkedUnchanged, ScreenError>` and `undo_mark_unchanged(db, date: String, entry_ids: Vec<String>, skip: Vec<String>, display_currency: String) -> Result<SnapshotCheck, ScreenError>`, in the shape of `record_snapshot`, passing `screens::today()`. Add both to `collect_commands!` after `undo_snapshot`.
- Regenerate the bindings. `StaleAccount` and `SnapshotCheck` gain fields: update the fixtures in `testing.ts`, `app/tests/update-all.spec.ts` and `app/tests/dashboard.spec.ts` (and `fakes.ts` if it builds them).

### Step B5: the UI

`RecordSnapshot.svelte`:

- Props: add `skip?: string[]` (default `[]`) and `onmarked?: (date: string, accountIds: string[]) => void`.
- `refresh()` passes `skip` to `commands.snapshotCheck(day, skip, DISPLAY_CURRENCY)`.
- State: `marked: MarkedUnchanged | null`. Clear it when the panel opens, when its date changes, and after a snapshot is recorded.
- Under the stale list, when `check.unchanged_count > 0`: the button `Mark {n} unchanged` and the spec's line (with the panel's date). On click: `busy`, `commands.markUnchanged(day, skip, DISPLAY_CURRENCY)`; on success set `check = answer.check`, `marked = answer`, call `onmarked?.(day, answer.account_ids)` and `onchange?.()`; on error show it in the panel's error line.
- When `marked`: "Marked {n} accounts unchanged" (singular for 1) with **Undo**, which calls `commands.undoMarkUnchanged(day, marked.entry_ids, skip, DISPLAY_CURRENCY)`, sets `check`, calls `onmarked?.(day, marked.account_ids)` and `onchange?.()`, and clears `marked`.
- Changing `skip` while the panel is open should re-run `refresh()` (an `$effect` on `skip`, guarded by `open`), so the count stays right as rows are typed into.

`UpdateAll.svelte`:

- Pass `skip={unsavedIds}` and `onmarked={marked}`. Add `const unsavedIds = $derived(Object.keys(dirty).filter((id) => { const c = checks[id]; return !saved[id] && (!c || c.changed || c.errors.length > 0); }))`, the same test the existing `unsaved` uses for the date-change prompt, and rewrite `unsaved` as `unsavedIds.length > 0`.
- `RecordSnapshot` already calls `onchange` (which is `refreshSummary`) after marking and undo, so `marked(date, ids)` only handles rows: if `date !== screen.date`, do nothing more. Otherwise give `refreshSummary` an optional `ids: string[]` argument: from the same `update_all_screen` answer, replace each row whose ID is in `ids` in `screen.sections` with the fresh one, reset `rows[id]` from its `start`, and clear `dirty[id]`, `checks[id]` and `rowError[id]`. To avoid two fetches, have `marked` call `refreshSummary(ids)` and pass `onchange` only for records and undos of snapshots, or accept the second fetch; pick one and say which in the PR. Don't touch `saved` or other rows.

### Step B6: UI tests

- `RecordSnapshot.test.ts`:
  1. The button shows with "Mark 2 unchanged" when `unchanged_count` is 2 and not when it is 0.
  2. It sends `mark_unchanged` with the date and `skip`, then shows "Marked 2 accounts unchanged", Undo, and the answer's list, and calls `onmarked` with the account IDs.
  3. Undo sends `undo_mark_unchanged` with the entry IDs and calls `onmarked` (with the date) and `onchange` again.
  4. After Record snapshot, Undo for the marking is gone.
- `UpdateAll.test.ts`: after typing into one row, opening the panel sends that row's ID in `skip`; after `onmarked`, a marked row is no longer stale and the typed value in the other row is still there.
- `Dashboard.test.ts`: still passes `skip` as `[]` (the fake receives it), and after marking in the panel the dashboard reloads (`dashboard_screen` is called again, through `onchange`).
- `app/tests/update-all.spec.ts`: fakes for `mark_unchanged` (set `s.entries[id] = a.amount` for each stale account with a balance not in `skip`, log `'mark ' + ids`) and `undo_mark_unchanged`; extend the flow: type into one row without saving, open Record snapshot, Mark the rest unchanged, check only the typed row's account (and any with no balance) is still listed and the typed value is kept, then Record anyway.

### Step B7: docs in the same PR

- Spec 010: tick the two new acceptance criteria; Status back to "Done (... Mark the rest unchanged PR NN). The manual check waits for milestone M3."
- Spec 011: one line under "Record snapshot" that the panel's Mark the rest unchanged works there too, with an empty `skip`, and the dashboard reloads through `onchange`.
- `docs/specs/README.md`: 010's status.
- `docs/BACKLOG.md`: #19 status "Done" pointing to spec 010.
- `docs/ARCHITECTURE.md`: in "How data flows", one sentence on `mark_unchanged`.
- `docs/NEXT_STEPS.md`: note it is built.

### Checks before opening the PR

`cargo fmt --all`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`, and from `app/`: `npm run check`, `npm run test`, `npm run test:e2e`.

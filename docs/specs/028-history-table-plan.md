# 028 build plan: the history table

Later change: the date range was removed, so the screen always shows all of history (`history_screen` takes no range, and `history_for` and `default_history_from` are gone), and Select same as previous works on one date at a time. Later still, Select same as previous, the muted cells and the holdings mark were replaced by a change line under each balance. Where this plan mentions a range, From or Show all, the spec is right.

Build notes: `check_delete_entries` also takes the display currency, as the Snapshots screen's commands do, to compare net worth. `Writer::delete_entry` now gives an entry and its parts and holdings one shared delete mark, which `restore_entry` uses to bring back exactly them.

How to implement [spec 028](028-history-table.md). The spec is the source of truth for behaviour; this plan says where each piece goes, in the order to build it. One branch, one PR against `main`, squash merged. Paste a short version of this plan into the PR description and link this file. If the build differs from this plan, say how in one line at the top of this file.

Don't build this at the same time as another spec that regenerates `bindings.ts` and edits `testing.ts` (spec 027 and spec 026 part B are in flight). Whichever merges later rebases and regenerates the bindings. Spec 027 changes how balances are stored, but this plan reads them through the core's valuation, so the order doesn't matter beyond that rebase.

Before starting, read [AGENTS.md](../../AGENTS.md) and spec 028, then the code this builds on:

- `crates/newt-core/src/store.rs`: `Writer::delete_entry`, `soft_delete_row`, `save_entry`, `Queries::entries_from` and the entry readers, and how `changes` rows are written.
- `crates/newt-core/src/calc.rs`: `Ledger::load`, valuation lines, `Ledger::net_worth` (and its missing-rate error), `checkin_dates`.
- `crates/newt-core/src/screens/accounts.rs` (the Accounts list's order and its Balance formatting, which the cells reuse), `screens/snapshots.rs` (linked balances, the shape of a list screen), `screens/snapshot.rs` (`mark_unchanged`, undo by IDs).
- `crates/newt-core/src/screens/mod.rs`: `ScreenError`, `ScreenResult`, `Amount`, `parse_id`, `today()`.
- `app/src/lib/SnapshotsList.svelte` and its test, `Sidebar.svelte`, `api.ts`, `testing.ts` (`fakeCore`), `app/tests/fakes.ts`.

## Build environment notes

- The Rust tests need `app/build/` to exist: run `npm run build` in `app/` once, or create an empty `app/build/index.html`.
- On a Linux container, compiling `newt-app` needs `apt-get update && apt-get install -y libwebkit2gtk-4.1-dev libgtk-3-dev`.
- Playwright in a container: use the preinstalled Chromium (`/opt/pw-browsers/chromium`) instead of running `playwright install`.
- Svelte here is new enough that `{@const}` is deprecated: use `{const x = $derived(...)}`.
- Regenerate the bindings with `cargo test -p newt-app -- --ignored write_bindings` after changing commands.
- `npx prettier` needs the repo's options (tabs, single quotes, no trailing commas, width 100); use `npm run format` if present, not bare `npx prettier`.

## Step 1: restore in the write path (core)

In `store.rs` add `Writer::restore_entry(id)`: the mirror of `delete_entry`. It makes the entry, its holdings and its parts live again by clearing the delete mark on each row through a `restore_row` helper that is the mirror of `soft_delete_row` (same logging, a `changes` row per row). Only rows that were deleted together with the entry are restored: those marked deleted at the same moment as the entry (or, if the delete mark has no moment, the entry's holdings and parts that are deleted). Clear `checkin_id` when its check-in is no longer live. Refuse (`Error`) when the account isn't live. Unit tests: delete then restore gives back identical rows, logging one change per row each way.

## Step 2: reading (core)

New file `screens/history.rs`; add `mod history; pub use history::*;` in `screens/mod.rs` and mention spec 028 in its doc comment. Add the types exactly as the spec shows.

`history_screen`: load the ledger and entries once; order accounts as `accounts.rs` does; for each account walk its live entries oldest to newest to compute `same_as_previous` (compare valuation lines by kind, currency and amount, holdings by security and value, ownership, book value); then keep entries on or after `from`; group by date, newest first, with `cells[col]` as a list; mark `snapshot` from live check-in dates. Reuse the Accounts list's amount formatting for `balance`; show other-currency lines as "10,000.00 CAD + 500.00 USD". A closed account gets a column only if it has an entry in range. Do not read `entry_parts` directly (spec 027): go through the valuation lines and holdings.

Tests: the first three acceptance criteria's read cases, with hand-worked numbers, two currencies, a holdings entry, a note, a double entry on one date, a closed account.

## Step 3: checking and deleting (core)

`check_delete_entries`: validate IDs, count entries, distinct dates and accounts, entries with a `checkin_id`, accounts that would have no live entry left; compute `snapshots_changed` by taking net worth at each live check-in date on or after the earliest selected date from the ledger as loaded and from a ledger with those entries removed in memory (`Ledger` built from the entry list minus the selection), listing the dates where it differs. Missing rates on both sides are ignored for dates where both fail. `delete_entries`: one `db.write` calling `delete_entry` for each ID, validating first so a bad ID writes nothing; returns the IDs. `restore_entries`: one write calling `restore_entry` for each deleted entry whose account is live; returns the count restored. Tests as in the acceptance criteria, including the round trip against `Ledger` figures.

## Step 4: Tauri commands

In `app/src-tauri` add `history_screen`, `check_delete_entries`, `delete_entries`, `restore_entries` beside the snapshots commands, register them, regenerate `bindings.ts`. No logic in the commands.

## Step 5: UI

`app/src/routes/history/+page.svelte` renders `app/src/lib/HistoryTable.svelte`. Add the **History** link after Snapshots in `Sidebar.svelte` and the `fakeCore` functions in `testing.ts`.

`HistoryTable.svelte`:
- Title "History", with no line under it.
- A top bar: the range line ("Showing from 2025-12-22 · N dates · M accounts"), a From date field, **Show all**.
- The scrolling table container (`overflow: auto`, a height that fills the page with `position: sticky` header row and first column, a corner cell with a higher `z-index`). Column header: name (cut with `text-overflow: ellipsis` and a `title`), institution and last 4 digits, currency, and the column selection box. Date cell: date, Snapshot tag, row selection box. Cells: selection box and the balance; "=" marked cells muted; holdings and note marks with `title`s.
- A selection kept as a set of entry IDs; row and column boxes derive their checked and partial state from it. The set is cleared when the range changes.
- The toolbar: "N selected", **Select same as previous**, **Clear selection**, **Delete selected** (off with nothing selected). Delete selected calls `check_delete_entries`, shows the confirmation with its optional lines (Delete N entries, Cancel), then `delete_entries`, reloads, and shows the "Deleted N entries · Undo" bar; Undo calls `restore_entries` with those IDs and reloads. The bar goes away on the next delete, on leaving, or when the range changes.
- Errors from the core show in the toolbar, as on the Snapshots screen.

Tests: the component tests and the flow test in the spec's acceptance criteria; for wide tables check in the flow test that the first column and header are `position: sticky`.

## Step 6: docs and finish

Update the specs index (add 028 and the status), `docs/DECISIONS.md` (one row at the top: derived "same as previous", own-currency cells, entries only, 12 months default), `docs/REQUIREMENTS.md` (one line under the history/entries area), and the status line of spec 028 (In progress with the PR link, then Done when merged). Run `cargo fmt --all`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`, `npm run check` and `npm run test` in `app/`. Open the PR with the plan summary, run a fresh Opus reviewer pass (`/code-review`), fix findings, turn on auto-merge.

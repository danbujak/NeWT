# 028: The history table

Status: Ready (no open owner questions)
Phase: 2
Depends on: [001 data model](001-data-model.md), [004 core storage](004-core-storage.md), [007 accounts screens](007-accounts-screens.md), [010 update all and Record snapshot](010-update-all.md), [014 snapshots list](014-snapshots-list.md), [026 inline balance update](026-inline-balance-update.md)
Last updated: 2026-12-22

Build plan: [028-history-table-plan.md](028-history-table-plan.md).

## Goal

One page that shows every balance entry of every account in a single table: a column per account, a row per date that had any entry, and the account's balance in a cell only if it was entered that day. Its main job is undo in bulk. After accepting many balances as unchanged in one day, the owner can select that day's entries (or only the unchanged ones) and delete them in one go, instead of opening every account.

## Background

- An entry is one account's balance on one date ([spec 001](001-data-model.md)). An account's history is the list of its entries, shown on its own account page ([spec 007](007-accounts-screens.md)), where entries are deleted one at a time. Net worth on a date comes from each account's latest entry on or before it ([spec 005](005-calculations.md)), so deleting an entry never changes the balance an account is taken to have on other dates, except that dates after it fall back to the entry before.
- Updating from the Accounts list ([spec 026](026-inline-balance-update.md)) and Mark the rest unchanged ([spec 010](010-update-all.md)) write entries that copy the previous balance. No flag marks them, and none is added: an entry is "same as previous" when its balance equals the account's previous entry (defined below). That also covers old imported history, where a balance often repeats.
- A snapshot (check-in) is only a date and notes. Recorded snapshots have no entries pointing at them; imported ones do ([spec 014](014-snapshots-list.md), "Terms").
- Balances are read through the core's valuation and holdings, never from `entry_parts` directly, so this screen is unaffected by [spec 027](027-holdings-only-balances.md) making holdings the only balance record.

## Scope

In:
- A **History** screen at `/history`, with a sidebar link after Snapshots.
- The table described below, with a date range control, "same as previous" marking, and selection.
- Deleting the selected entries with a confirmation that counts what goes, and an Undo right after.
- New core functions in `newt_core::screens::history` and a Tauri command for each.

Out (and where it goes instead):
- Editing a balance, adding an entry, or changing an entry's date: the account page ([spec 007](007-accounts-screens.md)) and the Accounts list ([spec 026](026-inline-balance-update.md)).
- Deleting snapshots: the Snapshots screen ([spec 014](014-snapshots-list.md)). This screen deletes entries only.
- Undo that outlives the screen: after leaving the page, an entry is gone like any entry deleted on the account page (it is soft deleted and in the change log).
- A flag on entries for "entered as unchanged", or storing a "confirmed on" mark: not needed ([spec 010](010-update-all.md), decision 7).

## Design

### What the table shows

- **Columns:** accounts, in the Accounts list's order (account type order, then group, then name). Open accounts first. A closed account gets a column only when it has an entry in the date range shown, and goes after the open ones, labelled "closed".
- **Rows:** every date on which at least one account has a live entry, newest first, within the date range. A date that has a recorded or imported snapshot shows a small "Snapshot" tag beside it.
- **Cell:** empty when the account has no entry that date. Otherwise the account's balance on that date, in **the account's own currency** (the whole account, before ownership, as the Accounts list's Balance column shows it; liabilities as that column shows them). The column header names the currency, so no column mixes currencies and no exchange rate is ever needed. An entry that has lines in another currency than the account's (rare, old data) shows each currency's amount joined by " + ". A cell with a note shows a small mark whose tooltip is the note. Cells of holdings entries are marked as holdings.
- **Same as previous:** a cell is drawn muted with a "=" mark when its entry's balance equals the same account's previous live entry (the closest earlier one, by date then ID): same lines by kind, currency and amount, same holdings (security and value), same ownership and book value. The account's first entry is never "same as previous". The mark is worked out when the screen loads, from what is stored; nothing is stored for it.
- **Several entries in one cell:** two live entries for one account on one date are possible in old data. The cell stacks them, each with its own selection box.
- **Date range:** by default the last 12 months, with a From date field and a **Show all** button. History back to 2012 stays one click away, and the table stays small to open. The screen says how many rows and accounts it shows, and "Showing from 2025-12-22. Show all".
- **Usable when wide and long:** the table sits in its own scrolling area filling the page; the header row (account name, institution and last 4 digits, currency) sticks to the top and the date column sticks to the left, so both stay in view while scrolling either way. Names are cut to fit the column with the full name in a tooltip. The page also works at the narrow end by scrolling sideways; nothing is hidden.

### Selecting and deleting

- Every cell with an entry has a selection box. The date cell has a box that selects every entry in its row (and shows a partial state when some are selected), and each column header has one that selects every entry in that column within the range shown.
- A toolbar above the table shows "14 selected" and the buttons: **Select same as previous** (adds every entry marked "=" in the rows shown to the selection), **Clear selection**, and **Delete selected**. Delete is off while nothing is selected.
- **Delete selected** opens a confirmation in the toolbar (no modal), worked out by the core before anything is written: "Delete 14 entries on 1 date from 14 accounts? Balances on other dates are kept." The lines that apply are added:
  - when some entries are linked to snapshots from the import: "3 belong to snapshots from the import, which stay in place. Running the import again brings them back.";
  - when deleting changes the net worth at snapshots: "This changes the net worth of 2 snapshots (2026-12-20, 2026-09-30), because those dates fall back to an earlier balance." Deleting same-as-previous entries normally changes none, except when the exchange rate moved between the two dates, and the message says so rather than hiding it;
  - when it would leave an account with no entries at all: "Account X would have no balance."
  The buttons are **Delete 14 entries** and **Cancel**.
- After deleting, the table reloads and a bar says "Deleted 14 entries · **Undo**". **Undo** puts back exactly those entries with the same IDs, balances, holdings, notes and snapshot links, in one write. Undo is offered until the owner leaves the screen, deletes again or changes the date range's start so far that a restored entry would not show; after that the account page is the place for an entry. A second Undo is not possible (nothing is left to undo).
- Nothing is selectable or deletable on a database opened read-only if one ever exists; for now no such mode exists.

### Core: `screens::history`

```rust
pub struct HistoryScreen {
    pub today: String,
    pub from: Option<String>,          // the start of the range shown, None for all
    pub earliest: Option<String>,      // the date of the oldest entry in the database
    pub accounts: Vec<HistoryAccount>, // columns, in display order
    pub rows: Vec<HistoryRow>,         // newest first
}

pub struct HistoryAccount {
    pub id: String,
    pub name: String,
    pub institution: Option<String>,
    pub number_hint: Option<String>,   // last 4 digits
    pub currency: String,
    pub closed: bool,
}

pub struct HistoryRow {
    pub date: String,
    pub snapshot: bool,                // a live check-in is on this date
    pub cells: Vec<Vec<HistoryCell>>,  // one list per account column; empty when none
}

pub struct HistoryCell {
    pub entry_id: String,
    pub balance: String,               // formatted text of the amount(s), e.g. "12,000.00" or "10,000.00 CAD + 500.00 USD"
    pub same_as_previous: bool,
    pub holdings: bool,
    pub notes: Option<String>,
    pub linked_to_snapshot: bool,      // the entry has a check-in (imported)
}

pub struct DeleteCheck {
    pub entries: u32,
    pub dates: u32,
    pub accounts: u32,
    pub linked_to_snapshots: u32,
    pub snapshots_changed: Vec<String>, // dates of snapshots whose net worth would change
    pub accounts_emptied: Vec<String>,  // names
}
```

All read structs derive `Clone, Debug, PartialEq, Eq, Serialize`, and get `#[cfg_attr(feature = "specta", derive(specta::Type))]` as the other screens do.

- `history_screen(db, from: Option<String>, today)` loads the entries once, as the Accounts list does, and builds the table. `from` that doesn't read as a date is an error on `from`. It uses the core's valuation lines for a balance, never `entry_parts` directly. "Same as previous" compares each entry with the previous live entry of its account over the *whole* history, so the first row shown is judged correctly even though the entries before the range are not shown.
- `check_delete_entries(db, ids, today)` returns the `DeleteCheck` without writing. `snapshots_changed` compares net worth on each snapshot date on or after the earliest selected entry's date, in the display currency's own terms, before and after the delete done in memory; a date for which an exchange rate is missing is compared on the pairs that are present and is reported if it differs. An ID that isn't a live entry is an error ("this entry no longer exists"), and an empty list is an error.
- `delete_entries(db, ids, today)` deletes every listed entry (with its holdings and parts) in **one write** through the core's write path, so each carries a `changes` row, and returns the IDs deleted so the screen can offer Undo. All or nothing.
- `restore_entries(db, ids, today)` undoes it in one write: each listed entry that is soft deleted and whose account is live is made live again with its holdings and parts, through a new `Writer::restore_entry` that clears the delete mark and logs the change (the write path already soft deletes; this is its mirror). An entry whose account was deleted in between, or that is already live, is skipped, and the count restored is returned. A restored entry's snapshot link is kept when its check-in is still live and cleared when it isn't.

### Tauri commands

`history_screen(from)`, `check_delete_entries(ids)`, `delete_entries(ids)`, `restore_entries(ids)`, each returning `Result<T, ScreenError>` and passing `screens::today()`. Bindings are regenerated.

### Decisions made in this spec

1. **Cells are in the account's own currency.** A table with many accounts and two currencies has no single right currency, converting needs a rate for every date, and the owner only wants to see what was entered. Net worth belongs to the dashboard and snapshots.
2. **"Same as previous" is derived, not stored.** It needs no migration, works for old and imported entries, and stays right if an entry is edited later (an edited entry stops being "same"). Entries entered as unchanged and entries typed with the old value are treated alike, which is what undoing needs.
3. **Last 12 months by default.** The need is undoing recent work; reading and drawing hundreds of old rows each time earns nothing. Show all is one click.
4. **Delete stays on entries.** Snapshots are not deleted here; deleting entries only changes a snapshot's net worth by falling back to earlier balances, and the confirmation says when that happens.
5. **Entries linked to imported snapshots can be deleted.** Refusing would block cleaning up an old import mistake, and the entry's snapshot stays. The confirmation says so and that running the import again brings them back, as [spec 014](014-snapshots-list.md) says for a deleted snapshot.
6. **Undo is real, not a re-entry.** The entries are restored by ID with their holdings and links, so the change log shows a delete and a restore of the same rows and nothing is re-created.
7. **No page-size paging.** Even with history back to 2012, the rows are under a thousand; the date range and sticky headers keep it usable.

## Acceptance criteria

- [ ] `history_screen` returns one column per open account in the Accounts list's order, closed accounts only when they have an entry in range, one row per date with an entry newest first, and cells in each account's currency, for a database with two currencies, a holdings entry, an entry with a note and two entries for one account on one date (core tests with hand-worked amounts).
- [ ] `same_as_previous` is true for an entry equal to the account's previous live entry in lines, holdings, ownership and book value, false for the first entry and after any difference, and is judged against entries before `from` (core tests).
- [ ] `check_delete_entries` counts entries, dates, accounts and linked entries, reports snapshots whose net worth would change and accounts left with no entry, writes nothing, and rejects an empty list or an unknown entry.
- [ ] `delete_entries` deletes every listed entry with its holdings and parts in one write with a logged change each, or nothing when one is unknown; net worth on a date with another entry for each account is unchanged.
- [ ] `restore_entries` brings back the same IDs with holdings, parts, notes and a live snapshot link, skips an entry whose account was deleted, and round trips with a delete to the exact original ledger (core test comparing `Ledger` figures before and after).
- [ ] Component tests for `HistoryTable`: columns and rows, empty cells, the "=" marking, the Snapshot tag, a row, column and date box selecting, Select same as previous, the confirmation text with each optional line, Undo, and Show all.
- [ ] A flow test: open History from the sidebar, select a day's entries, delete them, undo, and see the table update.
- [ ] `cargo fmt`, `cargo clippy -- -D warnings`, `cargo test`, `npm run check` and `npm run test` pass.
- [ ] Docs updated (specs index, DECISIONS, REQUIREMENTS, mockup note if the screens list shows one).

## Open questions

None. Small calls are in "Decisions made in this spec".

## Lesson

Deleting in bulk safely: confirm with counts worked out first, one write, and a real undo by restoring the same rows. Lessons are paused for now; add one when the owner lifts the pause.

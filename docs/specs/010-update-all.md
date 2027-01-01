# 010: Update all and Record snapshot

Status: Done (first version PR 28, rework PR 31, Balance unchanged PR 35, Mark the rest unchanged: this PR). The manual check waits for milestone M4 (it includes marking the rest unchanged).
Phase: 1
Note: the Update all screen described here was **removed** by [spec 026](026-inline-balance-update.md) (its rows, row checks, rate box on the page and progress bars are gone; the sections about them are kept as the design history). Record snapshot (its button is now in the sidebar, on every screen), Balance unchanged (now the green check on an untouched box), Mark the rest unchanged and undo stay, called from the sidebar panel (where the sections below say the dashboard has the button, read the sidebar). The rate fetch is now the Accounts list's missing-rate box.
Depends on: [001 data model](001-data-model.md), [002 UI mockups](002-ui-mockups.md), [005 calculations](005-calculations.md), [007 accounts screens](007-accounts-screens.md), [009 FX fetch](009-fx-fetch.md)
Last updated: 2026-12-20

## Goal

Two separate jobs that the first version of this spec bundled into one form:

1. **Update balances.** The Update all screen is a review list of every open account with its latest balance. Typing a new balance and pressing **Save** on a row saves that entry straight away. An account whose balance didn't change since the last snapshot (a fixed-rate GIC, say) is marked updated with **Balance unchanged** instead. You can stop at any time: whatever was saved is kept.
2. **Record a snapshot.** (Once recorded, the snapshot PDF is offered: [spec 045](045-snapshot-pdf.md).) A separate **Record snapshot** button records a check-in for a chosen date, using every account's latest balance on that date. It warns, and asks before recording, when some accounts haven't been updated since the last snapshot.

Snapshots (check-ins) stay the points that `newt-cli history`, the growth figures and the charts are measured at. Balances can be updated as often as you like between them.

## Background

- Why the change: in the first version, balances were only saved by saving a whole check-in, with every row confirmed or skipped. That made a quick update of one account impossible from this screen and tied two separate decisions (this balance is right; my accounts are all up to date) to one button. The decision is in [DECISIONS.md](../DECISIONS.md) (2026-12-20, Update all saves each row as you go, and snapshots are recorded separately). It replaces spec 002's answers 10 (Confirm or Skip) and 15 (the draft).
- What the screen looks like: the "Update all" screen in [spec 002](002-ui-mockups.md) and the clickable [mockups](../mockups/index.html), minus Confirm, Skip, Start over and the single Save check-in button. Spec 002's answers 9 (type colour stripes), 11 (ownership), 12 (FX rate with a source and date tag) and 13 (book value) still apply.
- Check-ins, entries and parts: [spec 001](001-data-model.md). Net worth on a date and history at check-in dates: [spec 005](005-calculations.md). A check-in is only a date: net worth at a check-in is worked out from each account's latest entry on or before that date, so no balances are copied into it.
- Fetching the rate and its rules: [spec 009](009-fx-fetch.md). How screens talk to the core (`newt_core::screens`, `Amount`, `ScreenError`, generated TypeScript types): [spec 007](007-accounts-screens.md).

## Scope

In:
- `newt_core::screens::update_all`: the screen's read, checking a row as it is typed, saving one row, saving a stale row's balance as unchanged, undoing a row saved in this visit, and the rate box (fetch, apply, tag).
- `newt_core::screens::snapshot`: checking a date before recording (which accounts are stale, the net worth it would record), recording the snapshot, and undoing one just recorded; marking every stale account that has a balance as unchanged at once, and undoing that.
- The rewritten Update all screen, and a `RecordSnapshot` component that the dashboard (spec 011) reuses.
- Removing the draft: the `checkin_draft` key in `local_settings` is no longer used, and a migration deletes any stored one.
- Entries no longer need a check-in: Update all saves entries with no check-in, and the account screen drops its "not in a check-in" label.
- A small fix in the app shell: a debug build rewrites `app/src/lib/bindings.ts` only when its content changed (see "Bindings in debug builds").

Out (and where it goes instead):
- The Record snapshot button on the dashboard: spec 011 places the same component there.
- Editing or deleting a past check-in from a screen, other than undoing one just recorded: [spec 014](014-snapshots-list.md), the Snapshots screen (backlog #15).
- Asset allocation against targets at each snapshot: phase 2 (REQUIREMENTS). It is computed from holdings and the targets in force on the snapshot date, so nothing more is stored at a snapshot now.
- Notes on entries: the entry form (spec 007) edits notes. A same-day entry updated from Update all keeps its notes.
- Rates other than USD to CAD, and the assistant panel: as before (spec 009, phase 5).

## Design

### Terms

- **Screen date:** the date at the top of Update all, today by default. Rows show balances as of this date and new entries are dated with it. It can't be after today.
- **Last snapshot (for a date D):** the latest live check-in dated before D. A check-in on D itself doesn't count, so that saving entries on a snapshot's own date still shows as "since the last snapshot".
- **Updated since the last snapshot (for D):** the account has an entry dated after the last snapshot and on or before D. With no snapshot before D, any entry on or before D counts. An account with no entry on or before D is never updated.
- **Stale:** an account open on D that isn't updated since the last snapshot.
- **Open on D:** the account has no closing date, or one after D. Its opened date isn't checked (as in the first version), so on a back-dated screen an account created later shows with "No entries yet" and as stale.

### The Update all screen

`update_all_screen(db, date, today, display_currency)` returns:

- `date`, `today`, `display_currency`;
- `sections`: the accounts open on the screen date (no closing date, or one after it), grouped by type in type list order, and within a type by institution (A to Z, none last), sort order, then name, exactly as the first version. Each row (`UpdateRow`) carries:
  - id, name, number hint (last 4 digits, shown as "(1234)" after the name; spec 015), institution, tax treatment, type name, category, main currency;
  - `last_balance` and `last_on`: the latest entry on or before the screen date, its parts converted into the account's currency at its date, before ownership; or none ("No entries yet");
  - `stale` (see Terms);
  - `offer_unchanged`: the row can be saved with Balance unchanged, which is true when it is `stale` and has a latest entry (see "Balance unchanged");
  - `show_ownership` (the starting ownership isn't 100%) and `show_book_value` (asset accounts whose latest entry has a book value, or whose type's default part kind is `other`), as before;
  - `start`: the row's starting values as a `RowInput` (below): the latest entry's parts, ownership and book value, or for an account with no entry one part of its type's default kind in its main currency, amount `0`, and the account's default ownership;
- `summary` (`UpdateSummary`):
  - `net_worth`: actual net worth on the screen date in the display currency from what is saved (spec 005), or none with `missing_rates` naming the pairs;
  - `last_snapshot`: the last snapshot's date, and `change`: net worth minus net worth at the last snapshot;
  - `updated` and `total`: how many open accounts are updated since the last snapshot, out of how many;
  - `snapshot_on_date`: whether a live check-in already exists on the screen date.

A changed screen date reloads everything with a new `update_all_screen` call. An empty date means today, so the screen opens without asking the browser what day it is. A date that doesn't read, or is after today, is a `ScreenError` on `date`.

### A row as it is typed

```rust
pub struct RowInput {
    pub account_id: String,
    pub ownership: String,     // a percentage, `50` for half
    pub book_value: String,    // empty for none
    pub parts: Vec<RowPart>,
}

pub struct RowPart {
    pub kind: String,          // cash, invested or other
    pub currency: String,
    pub amount: String,
    pub added: bool,           // added on this screen with "+ Add part"
}
```

`check_update_row(db, date, row, rate, today, display_currency)` reads the row against the account's latest entry on or before `date` and returns a `RowCheck`:

- `parts`: per part, whether the amount differs from the latest entry's part of the same kind and currency (a part it didn't have counts as 0), and the difference, for example `+250.00 USD`. The screen turns a changed field green and shows the difference under it.
- `errors`: `ScreenError`s with fields relative to the row: `ownership`, `book_value`, `parts` (no parts, or two with the same kind and currency), `parts.1.amount`, `parts.1.kind` and `parts.1.currency`. A row never needs a rate to be saved, just as the entry form (spec 007) doesn't: a missing rate only shows in the summary's `missing_rates`. The one rate error is a typed rate that doesn't read as a number above 0 (`rate`), reported only on a row that uses the rate.
- `changed`: whether anything differs from `start` (any part, the ownership or the book value). The row's Save button is on only when `changed` is true and `errors` is empty.

The rules are the first version's: an existing part can't be removed (type 0 instead), and only a part added on this screen has Remove. A row **uses the rate** when any part, or the book value in the account's currency, is in USD or CAD and that isn't the display currency.

The UI calls `check_update_row` on every change to a row, ignores an answer that arrives after a newer change was sent, and does no arithmetic. Typed values live only in the screen: leaving the screen or changing its date drops values that weren't saved. Because a row is one Save away, nothing larger needs keeping. Changing the date while some row has unsaved changes first asks in place: "Change the date? Values not yet saved will be cleared.", with Change date and Cancel.

### Saving and undoing a row

`save_update_row(db, date, row, rate, today, display_currency)` checks the row as above (refusing with the first error, or with "nothing to save" when nothing changed), then in one write:

1. Saves the box's rate as a `manual` USD to CAD rate dated `date` (spec 009's override) when the row uses the rate, the box is typed, it is for `date` (`for_date`), and it reads; a typed rate that doesn't read is refused on `rate`. A fetched rate needs no saving: it was stored when it was fetched.
2. Saves the entry dated `date` with the row's parts, ownership and book value, with no check-in. If the account already has an entry on `date`, that entry is updated, keeping its ID, notes and check-in. Errors from the write path (for example an account closed on or before `date`) come back on the row's field (`parts`, `ownership`, `book_value`) or as a general error.

It returns `RowSaved`: the row as `update_all_screen` would now show it (`row`, no longer stale), the new `summary`, and an `undo` value (`RowUndo { entry_id, previous: Option<EntryInput> }`): `previous` is the same-day entry as it was before the save, in spec 007's `EntryInput` shape, or none when the save created the entry.

`undo_update_row(db, date, undo, today, display_currency)` puts things back in one write: with no `previous` it deletes the entry, otherwise it saves `previous` over it (its parts, ownership, book value and notes). A saved rate is left in place, since a correct rate does no harm. It returns the refreshed `row` and `summary`.

### Balance unchanged

An account whose balance really didn't change (a fixed GIC, a property not revalued, a loan with no payment due) can't be saved with Save, because an unchanged row has nothing to save. Without another way to mark it, it stays stale, and Record snapshot lists it every time. **Balance unchanged** fills that gap.

`save_unchanged_row(db, date, account_id, today, display_currency)`:

1. Refuses a date that doesn't read or is after today (on `date`), an account that isn't open on `date` (general error), and an account whose row isn't `offer_unchanged`: "nothing to carry forward: this account has no balance yet" when it has no entry on or before `date`, and "already updated since the last snapshot" when it isn't stale.
2. In one write, saves a new entry dated `date`, with no check-in and no notes, whose parts (kind, currency and amount, each with a new part ID), ownership and book value are copied from the account's latest entry on or before `date`. Because the account is stale, that entry is dated on or before the last snapshot, so there is never a same-day entry to update. No rate is read or saved: the parts keep their own currencies, as in the latest entry.
3. Returns `RowSaved`, as `save_update_row` does, with `undo` `{ entry_id, previous: None }`, so `undo_update_row` deletes the entry.

The entry is a normal entry: the account screen lists it, and its net worth in the display currency can differ from the last one when the USD to CAD rate moved, because "unchanged" means unchanged in the account's own currencies.

On the screen, a row whose `offer_unchanged` is true shows a **Balance unchanged** button beside Save while the row has no unsaved changes: nothing was typed since it was loaded or saved, or the core's latest `RowCheck` for what was typed says `changed` is false with no errors. While a check is still on its way the button is hidden, so typed values are never dropped by it. Once something is typed, Save is the way to save it and Balance unchanged is hidden. Balance unchanged stays on while a rate is being fetched, since it uses no rate. After it, the row is saved and shows Undo, as after Save.

An account with no entries isn't offered Balance unchanged: there is no balance to carry forward. Its row starts at 0, which Save treats as unchanged, so an account that truly holds 0 and has never had an entry still can't be saved from Update all; that rare case is entered on the account screen.

On the screen a saved row turns green, says "Saved", is locked, and shows **Undo**. Undo is offered until you leave the screen or change its date; after that, an entry is edited or deleted on the account screen. After Undo the row is editable again from the restored values.

### The rate box

The rate box works as in the first version, but its state lives in the screen, not in a draft:

```rust
pub struct RateBox {
    pub rate: String,          // 1 USD in CAD, as typed or fetched; empty for none
    pub typed: bool,           // true once the owner typed over it
    pub source: String,        // bank_of_canada, manual or import, for a rate that wasn't typed
    pub rate_date: String,     // the date of that stored rate
    pub for_date: String,      // the screen date the rate is for, whether fetched or typed
}
```

- `rate_view(date, rate)` returns `RateView { rate (the box as the core keeps it), tag, needs_fetch, error }`. Typing sets `typed` and sets `for_date` to the screen date. A rate whose `for_date` isn't `date`, typed or fetched, is cleared (and `typed` reset), so a rate is never used for a date it wasn't meant for. This differs from the first version, which kept a typed rate across a date change. The tag is "Typed by you" or the stored rate's source label and date ("Bank of Canada, 2026-12-18"). `needs_fetch` is true when the rate wasn't typed and the box has nothing for this date. `error` is a `ScreenError` on `rate` when the text doesn't read as a number above 0.
- `fetch_update_rate(source, date)` only asks the Bank of Canada (spec 009's `bank_rate_for`). `apply_update_rate(db, date, current, fetched)` takes the box as it is now: when `fetched` was asked for another date than `date`, it stores nothing and returns `current` unchanged; otherwise it stores the rate with `fx::store_bank_rate`, and returns `current` unchanged if it is typed (a rate typed while the fetch was on its way is kept), or else the rate in force on `date` with its source and date (a later typed or imported rate wins, as before). The Tauri command `fetch_update_rate(date, rate)` fetches on a background thread, then applies under the database lock.
- The screen fetches when it opens or the date changes and `needs_fetch` is true, keeps a rate typed while a fetch was on its way, and turns row Save buttons off while a fetch is running. **Fetch rate** fetches again at any time, even after a rate was typed (it replaces the typed rate; only a rate typed while a fetch is running is kept). A failed fetch changes nothing and shows its error under the box.

### Record snapshot

The **Record snapshot** button sits in Update all's bottom bar and opens a panel in place (no browser pop-up), with a date field that starts at the screen date.

`snapshot_check(db, date, today, display_currency)` refuses an empty date, a date that doesn't read, or a date after today (on `date`; unlike Update all, an empty date doesn't mean today), and otherwise returns `SnapshotCheck`:

- `date`, and `existing`: whether a live check-in is already on that date;
- `stale`: the stale accounts for that date, each with name, number hint (shown as "(1234)", spec 015), institution and last entry date (or none), in screen order;
- `net_worth` on that date from what is saved, or `missing_rates`;
- `last_snapshot` and `change` since it.

The panel shows the net worth it would record and the change. When `stale` isn't empty it lists them under "Not updated since the last snapshot (2026-09-30):" and the button reads **Record anyway**; otherwise **Record snapshot**. When `existing` is true it says "A snapshot for 2026-12-20 is already recorded" and offers no button, because a snapshot is only a date and recording it twice adds nothing.

`record_snapshot(db, date, rate, today, display_currency)`, in one write:

1. Refuses an empty date, a date that doesn't read, or a date after today (on `date`).
2. If net worth on that date can't be worked out because of missing rates, the only missing pair is USD to CAD (in either direction), and `rate` is typed, is for this date (`for_date`) and reads, it saves that rate as `manual` for the date and goes on. Otherwise it refuses with an error naming the missing pairs ("no USD to CAD rate on or before 2026-12-20: fetch or type it first"). The panel's date can differ from the screen date; then the box isn't used.
3. Creates the check-in for that date, or returns the live one already there.

It returns `SnapshotRecorded { checkin_id, date, created, net_worth }`. The panel then says "Snapshot recorded for 2026-12-20: 1,234,567.00 CAD" with **Undo**, and Update all reloads its summary (`last_snapshot` stays the snapshot before the screen date, so rows don't all turn stale on the snapshot's own date).

`undo_snapshot(db, checkin_id)` deletes that check-in (spec 004's `delete_checkin`, which refuses a check-in that entries still point to; new snapshots have none). Undo is offered only right after recording, and only when `created` was true.

`RecordSnapshot.svelte` takes the date to start from and a callback for when a snapshot is recorded or undone, so spec 011 can put it on the dashboard unchanged. On the dashboard it has no rate box, so it passes an empty `RateBox` and relies on stored rates.

### Mark the rest unchanged

Going through many accounts whose balances didn't change one Balance unchanged at a time is tedious just before recording a snapshot. The Record snapshot panel therefore offers to mark all of them at once (backlog #19).

`snapshot_check` takes one more argument, `skip`: account IDs to leave out of the count (Update all passes the rows that have unsaved typed values, see below; the dashboard passes none). `SnapshotCheck` gains `unchanged_count`: how many stale accounts have a latest entry on or before the date (so Balance unchanged could save them) and aren't in `skip`. Each `StaleAccount` gains `has_balance` (it has such an entry).

`mark_unchanged(db, date, skip, today, display_currency)`:

1. Refuses as `snapshot_check` does for the date (empty, unreadable or after today, on `date`), and with "no accounts to mark unchanged" when `unchanged_count` would be 0 (all have no balance, or all are skipped).
2. In one write, for each stale account with a latest entry that isn't in `skip`, saves the same entry `save_unchanged_row` would (a copy of the latest entry's parts with new part IDs, ownership and book value, dated `date`, no notes, no check-in). No rate is read or saved.
3. Returns `MarkedUnchanged { entry_ids, account_ids, check }`: the new entries, the accounts they belong to (in screen order), and the fresh `SnapshotCheck` for the date with the same `skip`.

`undo_mark_unchanged(db, date, entry_ids, skip, today, display_currency)` deletes, in one write, each of those entries that is still live, and returns the fresh `SnapshotCheck`.

In the panel, when `stale` isn't empty and `unchanged_count` is above 0, a **Mark 5 unchanged** button sits under the stale list, with the line "Repeats each last balance, dated 2026-12-20." (accounts with no balance yet stay listed). After it, the panel shows "Marked 5 accounts unchanged" with **Undo** and the refreshed list (usually only accounts with no balance are left, so the button reads Record snapshot again when none are). Undo is offered until the panel closes, its date changes, or a snapshot is recorded.

`RecordSnapshot.svelte` takes two more optional props: `skip` (account IDs) and `onmarked(date, accountIds)`, called after marking and after its undo; it also calls `onchange` then, so the dashboard reloads its charts. On Update all, `skip` is the rows with unsaved changes (the same test as the date-change prompt: typed and not saved, with no answer yet, changed, or not readable), so marking never overwrites something typed; those rows stay listed in the panel. When the panel's date is the screen date, `onmarked` reloads the screen and replaces the marked rows (and the summary), keeping every other row's typed values, saved state and Undo. The marked rows show as not stale with no row Undo; the panel's Undo covers them. When the panel's date isn't the screen date, Update all only reloads its summary.

### Entries and check-ins

- An entry's `checkin_id` stays in the schema (migration 0001 has shipped). The spreadsheet import still sets it for the entries of each imported snapshot, and the first version of Update all set it on the entries it saved. Nothing else sets it now, and no calculation reads it. Check-ins with linked entries can't be deleted (spec 004), which matters for [BACKLOG.md](../BACKLOG.md) #15.
- The account screen's `EntryRow.in_checkin` and its "not in a check-in" label are removed, since an entry made outside a snapshot is now the normal case.

### Removing the draft

Migration `0002_drop_checkin_draft.sql` deletes the `checkin_draft` row from `local_settings`. It isn't logged, since `local_settings` never is. The doc comments and specs that describe the draft are updated.

### Tauri commands

Removed: `checkin_screen`, `update_checkin_draft`, `fetch_checkin_rate`, `save_checkin`, `discard_checkin_draft`.

Added, each returning `Result<T, ScreenError>`: `update_all_screen(date)`, `check_update_row(date, row, rate)`, `save_update_row(date, row, rate)`, `save_unchanged_row(date, account_id)`, `undo_update_row(date, undo)`, `rate_view(date, rate)`, `fetch_update_rate(date, rate)` (async, fetch on a background thread then apply under the lock), `snapshot_check(date, skip)`, `mark_unchanged(date, skip)`, `undo_mark_unchanged(date, entry_ids, skip)`, `record_snapshot(date, rate)`, `undo_snapshot(checkin_id)`. Commands that need it take the display currency as the first version's did, and pass `screens::today()`. Bindings are regenerated.

### Bindings in debug builds

A debug build of the app writes `app/src/lib/bindings.ts` as it starts, to keep the UI's types in step with the commands. Today it rewrites the file on every launch, which makes the dev server see a change and reload the page while the first window is opening. It now generates the bindings to a temporary file, compares them with the file on disk, and replaces the file only when the content differs. `bindings_are_current` and `write_bindings` keep working as before.

### The screen

`app/src/routes/update-all/+page.svelte` renders `app/src/lib/UpdateAll.svelte`:

- A header with the screen date, the "1 USD in CAD" box with its tag and Fetch rate, and "6 of 9 accounts updated since 2026-09-30" with a bar (with no snapshot before the date: "6 of 9 accounts have a balance").
- One block per type with its colour stripe, one row per account: name, institution and tax treatment, "Last: 1,000.00 CAD on 2026-09-30", the ownership label when shown, one field per part (an added part has a kind choice, a currency field and Remove), the book value field when shown, "+ Add part", **Save**, and **Balance unchanged** when offered. A stale row has an amber edge and "Not updated since 2026-09-30". A saved row is green with "Saved" and Undo.
- A bar fixed at the bottom: "Net worth on 2026-12-20", "Change since 2026-09-30", and **Record snapshot**.

The sidebar link and the accounts list's Update all button stay.

### Decisions made in this spec

1. A snapshot stores only its date; its net worth is computed from the latest entries on or before it, as spec 005 already does for imported check-ins. Copying balances into the snapshot would duplicate entries and go stale when an older entry is corrected.
2. "Since the last snapshot" counts from the latest snapshot before the date in question, so a snapshot on the screen date doesn't make every account look stale.
3. Recording a snapshot on a date that already has one is a no-op rather than an error or a second check-in.
4. A row's Undo is only offered within the visit that saved it; after that the account screen is where entries are changed. This keeps undo simple and avoids keeping state between visits, which is what the draft was removed for.
5. A row never needs a rate to be saved (the entry form doesn't either); a missing rate shows in the net worth bar instead. A typed rate is saved when a row or a snapshot first uses it, only for the date it was typed for, and Undo doesn't remove it.
6. `entries.checkin_id` is kept rather than dropped by a migration: it records which entries came from each imported snapshot, and dropping a column means rebuilding the table in SQLite for no gain.
7. Balance unchanged writes a copy of the latest entry dated the screen date, rather than storing a separate "confirmed on" mark. Staleness, the progress count and Record snapshot already work from entry dates, so a new entry makes the account count as updated with no schema change, and the account's history shows that its balance was checked on that date. It is offered only on stale rows, so it never writes a same-day duplicate or a needless entry for an account already updated since the last snapshot.
8. Balance unchanged is one button per row, so each account can be looked at. The bulk version (backlog #19) came after.
9. "Mark the rest unchanged" sits in the Record snapshot panel, beside the list it acts on, not on Update all's rows: it is the step just before recording, and the panel already shows exactly which accounts it will touch. It writes the same entries as Balance unchanged, in one write with one Undo, and skips rows with unsaved typed values so nothing typed is lost.

## Acceptance criteria

- [x] `update_all_screen` lists every account open on the date, grouped and sorted as before, each starting from its latest entry on or before the date (or 0 with no entry); `stale`, `updated` and `total` follow the Terms, including a snapshot on the screen date not counting (core tests).
- [x] `check_update_row` reports per-part differences, field errors relative to the row, and `changed` (core tests with hand-worked numbers).
- [x] `save_update_row` writes one entry with no check-in, updates a same-day entry keeping its ID, notes and check-in, saves a typed rate as `manual` only when the row uses it and it is for that date, saves a USD row with no rate at all (net worth then lists the missing pair), logs every write, and returns the refreshed row and summary; a failing write saves nothing and names the field (core tests).
- [x] `undo_update_row` deletes an entry the save created and restores a same-day entry the save changed (core tests).
- [x] `offer_unchanged` is true only for a stale row with a latest entry; `save_unchanged_row` writes one logged entry dated the screen date that copies the latest entry's parts, ownership and book value with no notes and no check-in, saves no rate, returns a row that is no longer stale and a summary whose `updated` went up by one, and is undone by `undo_update_row`; it refuses an account with no entry, one already updated since the last snapshot, a closed account and a future date, writing nothing (core tests).
- [x] Component tests: Balance unchanged shows only on an offered row with no unsaved changes, hides once a value is typed, sends `save_unchanged_row` with the date and account, then shows Saved and Undo; a refusal shows its message on the row. The flow test also marks one stale row Balance unchanged and checks it is no longer listed by Record snapshot.
- [x] `rate_view` clears a rate for another date and tags typed and stored rates; `apply_update_rate` follows spec 009's rules, keeps a typed box and ignores a fetch for another date; a failed fetch changes nothing (core tests with a fake rate source).
- [x] `snapshot_check` reports `has_balance` per stale account and `unchanged_count` leaving out `skip`; `mark_unchanged` writes one logged entry per counted account in one write (copies as `save_unchanged_row` makes them, no rate saved), skips accounts in `skip` and accounts with no balance, refuses a future date and a count of 0 writing nothing, and returns a check where those accounts are no longer stale; `undo_mark_unchanged` deletes them (core tests).
- [x] Component tests: the panel shows Mark N unchanged only when `unchanged_count` is above 0, sends `mark_unchanged` with its date and `skip`, shows the message, Undo and the refreshed list, and hides Undo after recording; Update all passes its unsaved rows as `skip` and, after `onmarked`, replaces only the marked rows and keeps a typed value in another row. The flow test marks the rest unchanged and records a snapshot with no account listed except one with no balance.
- [x] `snapshot_check` lists stale accounts and the net worth to be recorded; `record_snapshot` refuses a future date and missing rates, saves a typed rate for that date when it is the only gap (and ignores one typed for another date), creates one check-in, and returns the existing one for a date that has one; `undo_snapshot` deletes it (core tests).
- [x] Migration 0002 deletes a stored `checkin_draft` and leaves other `local_settings` alone (core test).
- [x] The account screen no longer reports `in_checkin` (core and component tests updated).
- [x] A debug launch doesn't rewrite `bindings.ts` when nothing changed (unit test).
- [x] Component tests for `UpdateAll` (including the date-change prompt) and `RecordSnapshot`, and a flow test: save two rows, undo one, record a snapshot with one stale account listed and Record anyway, and only the saved row's entry and the snapshot are sent.
- [x] `cargo fmt`, `cargo clippy -- -D warnings`, `cargo test`, `npm run check`, `npm run test` and `npm run test:e2e` pass, and the bindings are current.
- [ ] Manual check (with milestone M3): on the imported database, open Update all, check the rate and its tag, change one balance and Save it, Undo it, Save it again, leave and come back to see it saved and not stale, mark one stale account Balance unchanged and see it counted as updated, open Record snapshot to see the other accounts listed as not updated and that one not listed, Record anyway, then check `newt-cli history` shows the new snapshot and its net worth.
- [x] Docs updated (ARCHITECTURE, NEXT_STEPS, BACKLOG, PHASE_1_PLAN, specs index).

The first version's manual check at the end of milestone M2 was waived by the owner on 2026-12-20, because the screen was being reworked.

## Open questions

None that need the owner. The owner chose to separate balance updates from snapshots; the smaller choices are under "Decisions made in this spec".

## Lesson

How the design changed once the owner used the screen (and, with Balance unchanged, once more: an unchanged balance is still an update): from one all-or-nothing form with a saved draft to small saves you can undo, and why a snapshot can be just a date when everything else is computed. Lesson 10 ([LEARNING.md](../LEARNING.md)) should cover this design rather than the first version's draft: written after this rework merges, or updated if it was already written.

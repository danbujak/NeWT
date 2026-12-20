# 010: Update all (check-in screen)

Status: Done (manual check at the end of milestone M2)
Phase: 1
Depends on: [001 data model](001-data-model.md), [002 UI mockups](002-ui-mockups.md), [005 calculations](005-calculations.md), [007 accounts screens](007-accounts-screens.md), [009 FX fetch](009-fx-fetch.md)
Last updated: 2026-12-20

## Goal

Record a full check-in in one pass: every open account with its last balance, a Confirm or Skip on each row, the USD to CAD rate fetched for the check-in date, and one Save that writes the check-in, its entries and its rate together. This is how the owner updates NeWT each quarter, replacing a new snapshot column in the spreadsheet.

## Background

- What the screen looks like and how it behaves: the "Update all" screen in [spec 002](002-ui-mockups.md) and the clickable [mockups](../mockups/index.html). The agreed answers that shape it are 9 (rows), 10 (Confirm or Skip, no "Confirm all unchanged"), 11 (ownership), 12 (FX rate with a source and date tag), 13 (book value) and 15 (the draft is kept in `local_settings` under `checkin_draft`).
- Check-ins, entries, parts and `local_settings`: [spec 001](001-data-model.md). Saving goes through the core's write path ([spec 004](004-core-storage.md)), so every row written is logged in `changes`; the draft is device-only and never logged.
- Net worth with the typed balances: [spec 005](005-calculations.md). A missing FX rate is reported, never guessed.
- Fetching the rate, the "never fetch over a rate typed by hand or imported" rule, and storing a fetched rate under the day it was published: [spec 009](009-fx-fetch.md).
- How screens talk to the core (`newt_core::screens`, `Amount`, `ScreenError` with a field name, generated TypeScript types): [spec 007](007-accounts-screens.md).

## Scope

In:
- A new core module, `newt_core::screens::checkin`: the screen's read, the draft (load, update, discard), the live preview (net worth with these balances, change since the last check-in, progress, differences, errors), fetching the rate for the draft, and saving the check-in.
- The Update all screen in the app, reached from the sidebar and from an Update all button on the accounts list.
- Tauri commands for the above, with generated TypeScript types.

Out (and where it goes instead):
- The dashboard the mockup goes to after saving: spec 011. Until then the screen shows a "saved" panel with a link to the accounts list.
- The assistant side panel and "From assistant" rows: phase 4.
- Notes on a check-in or on its entries: the entry form (spec 007) edits an entry's notes afterwards. An entry that already existed on the check-in date keeps its notes.
- Rates for currencies other than USD: the rate box is USD to CAD only, the pair NeWT fetches (spec 009).
- Editing or deleting a past check-in as a whole: [BACKLOG.md](../BACKLOG.md). Single entries are edited on the account screen.

## Design

### The draft

The draft is everything typed so far, kept as one JSON value in `local_settings` under the key `checkin_draft`. The screen saves it on every change, so closing the app (or moving to another screen) loses nothing. It is deleted in the same transaction that saves the check-in, or by **Start over**. Nothing in it counts in net worth until saved.

```rust
pub struct CheckinDraft {
    pub version: u32,          // 1; a draft that doesn't read as this shape is replaced by a fresh one
    pub date: String,          // the check-in date, YYYY-MM-DD as typed
    pub fx_rate: String,       // 1 USD in CAD, as typed or fetched; empty for none
    pub fx_typed: bool,        // true once the owner typed over the rate
    pub fx_source: String,     // where a rate that wasn't typed came from: bank_of_canada, manual or import
    pub fx_rate_date: String,  // the date of that stored rate
    pub fx_for: String,        // the check-in date the rate was looked up for
    pub rows: Vec<DraftRow>,
}

pub struct DraftRow {
    pub account_id: String,
    pub status: RowStatus,     // open, confirmed or skipped
    pub ownership: String,     // a percentage, `50` for half
    pub book_value: String,    // empty for none
    pub parts: Vec<DraftPart>,
}

pub struct DraftPart {
    pub kind: String,          // cash, invested or other
    pub currency: String,
    pub amount: String,
    pub added: bool,           // added in this draft with "+ Add part"
}
```

A **fresh draft** is dated today, has no rate, and has one row per account that is open today (no closing date, or one after today), in screen order. Each row starts from the account's latest entry: its parts with their amounts, its ownership and its book value. An account with no entries starts with one part of its type's default kind in its main currency, amount `0`, and the account's default ownership.

When the screen opens, the stored draft is **brought up to date** with the accounts: rows of accounts that were deleted or have closed are dropped, accounts added since get a fresh row at the end of their type, and rows are put in screen order. Statuses and typed values of the rows kept are untouched.

### Screen order and what each row shows

`checkin_screen(db, today, display_currency)` returns the draft with its preview, the date of the last check-in, and the rows grouped into sections by account type (type list order), each section with its type name for the colour stripe. Within a type, accounts sort by institution (A to Z, none last), then sort order, then name. Each account carries what doesn't change as you type:

- name, institution, tax treatment, type, category and main currency;
- the last balance (the latest entry's parts converted into the account's currency at the entry's date, before ownership) and its date, or "No entries yet";
- whether ownership shows: only when the starting ownership isn't 100% (spec 002, answer 11). It shows as "50% yours", which opens a field to change it for this entry;
- whether a book value field shows: asset accounts whose latest entry has a book value, or whose type's default part kind is `other` (Property, Vehicle and Other asset in the starting list). This is spec 002's "property and vehicles show a book value field" without naming types, because the type list is editable;
- its row number in the draft.

### Preview and the rules while typing

`update_checkin_draft(db, draft, today, display_currency)` saves the draft and returns it with a preview. The UI calls it on every change. The preview holds:

- **Per part:** whether the amount differs from the last entry's part of the same kind and currency (a part the last entry didn't have counts as 0), and the difference, for example `+250.00 USD`. The screen turns a changed field green and shows the difference under it.
- **Errors**, each a `ScreenError` naming its field: `date`, `fx_rate`, `rows.3.ownership`, `rows.3.book_value`, `rows.3.parts` (two parts with the same kind and currency), `rows.3.parts.1.amount` (and `.kind` or `.currency` for an added part), and `rows.3` for a message about the whole row. Skipped rows aren't checked, because they aren't saved.
- **Statuses:** a row marked confirmed that has an error is put back to open, with the message "fix this row before confirming" on `rows.N`. Confirming locks the row; unticking makes it editable again; a skipped row is greyed out and locked.
- **Progress:** how many rows are confirmed, skipped and left.
- **Net worth with these balances** in the display currency, as of the check-in date: each open or confirmed row whose fields all read counts with the typed values (as an entry on the check-in date), a skipped row or one with an error counts with its stored balance, and the rate in the box (if it reads) is used for USD to CAD on that date. Accounts are counted exactly as in spec 005. If a rate is missing the net worth is unavailable and the missing pairs are named.
- **Change since the last check-in:** that net worth minus net worth at the latest check-in dated before the check-in date, or nothing when there is none.
- **The rate tag:** "Typed by you" when typed, otherwise the stored rate's source label and date, for example "Bank of Canada, 2026-12-18" (spec 009's labels). Changing the date clears a rate that wasn't typed, because it was for another date.
- **`rate_needs_fetch`:** true when the rate wasn't typed and the box has no rate looked up for this date. The screen fetches the rate when it opens or the date changes and this is true.
- **`ready`:** every row confirmed or skipped, at least one confirmed, no errors, and a rate when one is needed. The Save check-in button is off until then, and the bar says what is left ("2 fields to fix", "3 to confirm or skip", "Confirm at least one account", "Type the USD to CAD rate, or fetch it").

### The rate

`fetch_checkin_rate` asks the Bank of Canada for the rate on the draft's date (spec 009's `bank_rate_for`), then `apply_checkin_rate` stores it with spec 009's rules (`fx::store_bank_rate`: saved under the day it was published, never over a rate typed by hand or imported) and puts the rate in force for the check-in date into the draft, with its source and date. If a later rate typed by hand or imported wins for the date, that one goes in the box with its tag. The two steps are separate so the network request runs without holding the database: the Tauri command fetches on a background thread, then applies.

If the fetch fails, nothing changes and the error shows under the box (for example "couldn't reach the Bank of Canada (…): type the rate instead"). A fresh draft never starts with an older stored rate, so a rate can't be reused without its tag saying so. **Fetch rate** beside the box fetches again at any time, which also undoes a typed rate. Typing in the box sets `fx_typed`.

### Saving

`save_checkin(db, draft, today, display_currency)` checks everything the preview checks, then, in one write (one transaction):

1. Every row must be confirmed or skipped ("3 accounts still need Confirm or Skip"), and at least one confirmed ("Confirm at least one account, or press Start over").
2. A rate is required when any confirmed row has an amount (a part, or the book value in the account's currency) in USD or CAD that isn't the display currency, because showing it needs the USD to CAD rate. A typed rate is saved as a `manual` USD to CAD rate dated the check-in date (spec 009's override). A fetched or stored rate is already saved; if it has since been deleted, the rate in the box is saved as `manual` too, so the check-in adds up as the preview showed.
3. The check-in record: the live check-in on that date if there is one (so the same date never has two), otherwise a new one.
4. One entry per confirmed row, dated the check-in date, in that check-in, with the row's parts, ownership and book value. If the account already has an entry on that date, that entry is updated (keeping its ID and notes) and moved into the check-in, as the core's `save_entry` does. Skipped rows write nothing.
5. The draft is deleted.

If any write fails (for example an account closed on or before the check-in date), nothing is saved, the draft stays, and the error shows on the row it belongs to (`rows.N`, or `rows.N.parts`, `rows.N.ownership` or `rows.N.book_value` when it is about one of those). The result is the check-in's date, ID, and how many entries were saved and rows skipped.

`discard_checkin_draft` deletes the draft (Start over); the screen then reloads a fresh one.

### Tauri commands

`checkin_screen`, `update_checkin_draft`, `fetch_checkin_rate` (async: fetches on a background thread, then applies under the database lock), `save_checkin` and `discard_checkin_draft`, each returning `Result<T, ScreenError>`. Bindings are regenerated as in spec 007.

### The screen

`app/src/routes/update-all/+page.svelte` renders `app/src/lib/UpdateAll.svelte`:

- A header with the check-in date, the "1 USD in CAD" box with its tag and Fetch rate, and the progress counter with a bar.
- One block per type with its colour stripe, one row per account: name, institution and tax treatment, "Last: 1,000.00 CAD" and its date, the ownership label when shown, one field per part labelled with its kind and currency (an added part has a kind choice, a currency field and Remove), the book value field when shown, "+ Add part", and Confirm and Skip checkboxes. A confirmed row is green and says "Confirmed"; a skipped row is grey and says "Skipped".
- A bar fixed at the bottom with "Net worth with these balances", "Change since 2026-09-30", what is left, Start over and Save check-in. Start over asks in place ("Start over? This clears everything typed in this check-in.") with Start over and Cancel buttons; no browser pop-up.
- After saving, a panel: "Check-in saved for 2026-12-20: 8 entries, 2 accounts skipped", with links to the accounts list and to start another check-in.

The sidebar's Update all item becomes a link, and the accounts list gets an Update all button beside Add account, as in the mockups. The UI keeps no rules: it copies only the statuses and rate fields the core returns, ignores a preview that arrives after a newer change was sent, keeps a rate typed while a fetch was on its way, and sends nothing more once the check-in is saved. Save is off while a rate is being fetched.

### Decisions made in this spec

None changes an earlier decision, so they are recorded here:

1. The preview runs in the core on every change (a full recalculation is milliseconds on a database of this size), so the UI does no arithmetic. The same call saves the draft.
2. A fresh draft starts with an empty rate and the screen fetches straight away; an older stored rate is never pre-filled, so an out-of-date rate can't slip through untagged.
3. Saving onto a date that already has a check-in reuses that check-in, and an account's existing entry on that date is updated rather than duplicated, as the core already merges same-day entries.
4. An existing part can't be removed in Update all (type 0 instead); only parts added in this draft have Remove. This keeps every row lined up with its last entry for the differences.
5. Open rows count in the preview with what is typed, as in the mockup, so the total moves as you type; skipped rows count with their stored balance.
6. A check-in needs at least one confirmed row; all-skipped is refused rather than saving an empty check-in.

## Acceptance criteria

- [x] A fresh draft lists every open account, grouped by type in list order, starting from its latest entry; accounts with no entry start at 0 (core tests).
- [x] The draft is saved in `local_settings` under `checkin_draft` on every change, survives closing and reopening (reading it back with a new `Db`), and is brought up to date when accounts are added, closed or deleted (core tests).
- [x] The preview shows differences per part, field errors, progress, net worth with the typed balances and the draft's rate, and change since the last check-in; a confirmed row with an error goes back to open (core tests, with hand-worked numbers).
- [x] Changing the date clears a fetched rate; a fetched rate is stored with source `bank_of_canada` under its publication day and tagged; a typed or imported rate for the day is kept; a failed fetch changes nothing (core tests with a fake rate source).
- [x] Save refuses rows left open, an all-skipped check-in, and a missing rate when one is needed; on success it writes one check-in, one entry per confirmed row in that check-in, the typed rate as `manual`, every write logged, and deletes the draft; skipped rows write nothing (core tests).
- [x] A save that fails part way (an account closed before the check-in date) leaves nothing written and keeps the draft, and the error names the row (core test).
- [x] Saving onto a date with a check-in reuses it and updates same-day entries, keeping their IDs and notes (core test).
- [x] Component tests for the screen, and a flow test: confirm some rows, skip others, save, and only confirmed rows are sent; the draft comes back after a reload.
- [x] `cargo fmt`, `cargo clippy -- -D warnings`, `cargo test`, `npm run check`, `npm run test` and `npm run test:e2e` pass, and the generated bindings are current.
- [ ] Manual check at the end of milestone M2: on the imported database, open Update all, check the rate and its tag against the Bank of Canada's daily rates page, change a few balances (see them turn green with the difference), confirm some, skip the rest, quit NeWT before saving and reopen it to find the draft as you left it, save, then check `newt history` and the accounts list show the new check-in and balances.
- [x] Docs updated (ARCHITECTURE, NEXT_STEPS, BACKLOG, specs index).

## Open questions

None that need the owner. The screen follows the agreed mockups and spec 002's answers; the smaller choices are listed under "Decisions made in this spec".

## Lesson

How a long form keeps its state safe: a draft saved as you type, why the preview is computed in Rust and not in the browser, one transaction for the whole save, and a background thread for the network call so the window doesn't freeze. See [LEARNING.md](../LEARNING.md).

# 026: Update a balance from the Accounts page

Status: Done (PR A: inline update, Updated column, Record snapshot on the list; PR B: entry form from the last values, Statement total, the rate box on the list, Update all removed). The manual check is pending.
Phase: 2
Depends on: [007 accounts screens](007-accounts-screens.md), [010 Update all and Record snapshot](010-update-all.md), [019 holdings screens](019-holdings-screens.md), [020 paste holdings](020-paste-holdings.md), [009 FX fetch](009-fx-fetch.md)
Last updated: 2026-12-22

## Goal

Replace the Update all page with an **Update** button on each row of the Accounts list. Pressing it turns the row's balance into a text box with three small buttons: a green check to accept and record, a red x to cancel, and a yellow pencil that opens the account's own page for the full entry form. The **Updated** column turns green when the account was updated today.

Updating one balance becomes a one-step action from the list you already look at, and the separate page, its rate box, its progress bar and its row-by-row layout go away.

## Background

- The page being replaced, its rules and its undo behaviour: [spec 010](010-update-all.md). Its holdings rows and statement check: [spec 019](019-holdings-screens.md). Paste holdings on it: [spec 020](020-paste-holdings.md). The Accounts list: [spec 007](007-accounts-screens.md).
- The core already has everything an update needs: saving one entry for one account with no check-in, saving "balance unchanged", and undoing either (spec 010's `save_update_row`, `save_unchanged_row`, `undo_update_row`). This spec adds a thin core function that builds the one-part row from a typed amount, and reuses those.

## Scope

In:
- An **Update** button on each open account's row in the Accounts list, and the inline editor it opens.
- The Updated column's green "updated today" state.
- Where every job of the Update all page goes (the table below), including accounts a single box can't represent.
- Removing the Update all page and its sidebar link, and the core code and commands only it used.
- Two additions to the entry form so nothing from Update all is lost: it can start from the last balance and holdings, and its holdings mode gets the optional **Statement total** check.
- A **Record snapshot** button on the Accounts page, and the USD to CAD rate box moving to the Accounts list's missing-rate note.

Out:
- Updating several accounts in one keystroke flow beyond Enter and Escape in the box. A "next account" shortcut can follow if wanted.
- Changing how entries, snapshots or staleness are stored or counted: unchanged from spec 010.

## What happens to each part of Update all

| Update all did | Now |
| --- | --- |
| Type a balance for an account and **Save** | **Update**, type, green check. Same entry as before: dated today, no check-in, keeps the account's ownership and book value |
| **Balance unchanged** | Press the green check with the box left as it was. If the account is stale, this saves the last balance again, dated today (spec 010's Balance unchanged). If it was already updated since the last snapshot, the check does nothing and the box closes |
| **Mark the rest unchanged** and **Record snapshot** | The Record snapshot panel (spec 010), now also opened from a **Record snapshot** button on the Accounts page (it is already on the dashboard). Mark the rest unchanged stays inside it. Rows with a box open and unsaved are skipped, as unsaved rows were |
| **Undo** after a save | A small "Saved · Undo" beside the row's balance until the page is left or the list is reloaded by a change; same undo as before |
| Screen date (back-dating) | Dropped from the list: Update always records today. Another date is entered with the entry form (the pencil, or Add entry on the account page), which already has a date |
| "6 of 9 accounts updated" bar, "Change since the last snapshot" bar | Dropped. The Record snapshot panel already lists the accounts not updated since the last snapshot and the change; the Updated column shows each account's date and green for today |
| USD to CAD rate box (fetch, type, tag) | An account in its own currency never needed it. For the list's net worth, the existing missing-rate note under the list header gets the same box: the stored rate with its tag, a field to type one, and **Fetch rate** |
| Several parts or holdings on a row, **Enter holdings** | See below: these accounts' Update button opens their account page's entry form |
| **Paste holdings** and the statement check on a holdings row | On the entry form's holdings mode (Paste holdings is already there; the Statement total check is added, see below) |
| Net worth bar at the bottom | The Accounts list header already shows net worth; nothing added |
| Sidebar link | Removed. The Accounts page's **Update all** button is removed too |

## Design

### The Update button and the inline editor

The Accounts list's row gets an **Update** button in a new last column (after Updated). Closed accounts have none. Behaviour, per row:

1. **Update** replaces the Balance cell's text with a text box starting at the account's current balance in its own currency (the whole account, before ownership, as the Balance column shows it; for an account with no entry it starts empty). The Update button is replaced by the three small buttons: green check (accept), red x (cancel), yellow pencil (full entry). The text box is focused and its text selected. **Enter** accepts and **Escape** cancels.
2. **Green check** sends the typed amount to the core, which saves the entry dated today (below). On success the box closes and the row shows its new balance, its Updated date turns green, and a small "Saved · Undo" appears. On a problem (an amount that doesn't read, a closed account) the core's message shows under the box and the box stays open.
3. **Red x** closes the box and drops what was typed.
4. **Yellow pencil** opens the account's entry form on the account page for today ([spec 007](007-accounts-screens.md)), carrying the typed amount into the main part when it is a single-part account. It saves nothing by itself.
5. Any number of boxes may be open at once, each row independent, and the Record snapshot panel skips them (see above).

The text box takes the amount as the entry form does: a debt is entered as the positive amount owed and shown labelled "owed", and the list keeps showing debts as negative. Amounts are strings; the UI does no arithmetic.

An account whose latest entry has **more than one part** (for example cash and invested in the same currency, or several currencies) or has **holdings**, or whose type is an asset with holdings tracking on, can't be one box. Its **Update** button goes straight to the entry form (the same destination as the pencil) instead of opening a box. The core says which accounts these are with one flag per row, `inline_editable`.

### Core

New `newt_core::screens::accounts` additions, using spec 010's functions:

- `AccountRow` gains `inline_editable: bool`, `updated_today: bool` (the latest entry's date equals today, computed in the core with `screens::today()`), and `edit_amount: Option<String>` (the single part's amount for the box, exactly as stored; none when the account has no entry or isn't inline editable).
- `save_inline_balance(db, account_id, amount, today, display_currency)`:
  1. Refuses an account that isn't open today, isn't `inline_editable` ("this account has several parts or holdings: use its page"), or an amount that doesn't read (error on `amount`).
  2. Builds the row from the latest entry on or before today: its one part's kind and currency with the typed amount, its ownership and book value; an account with no entry gets one part of its type's default kind in its main currency and its default ownership.
  3. If the amount equals the stored one: when the account is stale (spec 010's Terms, for today), saves the same entry as `save_unchanged_row`; otherwise returns "nothing to save" as a no-op the UI treats as a close. Otherwise saves with spec 010's `save_update_row` (a same-day entry is updated, keeping its ID and notes).
  4. Returns the refreshed `AccountRow`, the list's new totals, and the same `RowUndo` spec 010 returns.
- `undo_inline_balance(db, undo, today, display_currency)` calls `undo_update_row` and returns the refreshed row and totals.
- A new account with no entry may be saved with an amount of 0 here (the first entry). This differs from Update all, where 0 was "unchanged" and refused.
- The list's missing-rate note uses spec 010's `rate_view`, `fetch_update_rate` and `apply_update_rate` unchanged; saving a typed rate stores it as `manual` for today.

Entry form (spec 007, 019, 020):

- Opened from the pencil or from an **Update** on a multi-part or holdings account, the form is dated today and **starts from the account's latest entry** (its parts, holdings, ownership and book value), because the owner pressed Update on purpose. An **Add entry** from the account page keeps starting empty (spec 007 decision 3), so an old balance can't be saved by accident on a new date. A typed amount carried by the pencil replaces the single part's amount.
- Holdings mode gets Update all's optional **Statement total** field and the same check ("Matches the statement", "short", "over", "needs a USD to CAD rate"), as in spec 019, computed by the core and never blocking Save. Spec 020's `statement_total` now fills it on the entry form too.

### The Updated column

The cell shows the date as now. When `updated_today` is true the cell is green (green text on a light green background, with the word "today" appended so colour is not the only signal), otherwise it is plain. A stale account's date is not coloured; "stale" in the sense of spec 010 stays in the Record snapshot panel.

### Record snapshot on the Accounts page

A **Record snapshot** button sits beside Add account and opens the existing `RecordSnapshot.svelte` panel in place, starting at today. Its `skip` prop is the rows whose box is open with a typed value that differs from the stored one. After it marks accounts unchanged or records and undoes, the list reloads its rows. The dashboard's copy is unchanged.

### Removals

The Update all route, the `UpdateAll.svelte` component and its tests, the sidebar link, the Accounts page's **Update all** button, and the commands and core code that only the page used: `update_all_screen`, `check_update_row`, `RowCheck`, the holdings rows and statement check on Update all rows, `save_update_row`'s separate Tauri command (the core function stays, called by `save_inline_balance`), `undo_update_row` as a command, `save_unchanged_row` as a command. Spec 010's text for them is updated or marked superseded in the build PR. Entries and snapshots already written are untouched.

### Decisions made while building PR A

- `save_inline_balance` returns `{ saved, undo }` and `undo_inline_balance` returns nothing. The list reloads its rows with `accounts_overview` after either, so the refreshed row and totals come from the one place that works them out.
- `accounts_overview_on(db, as_of, today, ...)` is `accounts_overview` with today passed in, so the `updated_today` tests don't depend on the clock.
- Until PR B, the pencil and an Update on a multi-part account open the account page with `?entry=new&from=update[&amount=...]`, which opens the new-entry form empty. PR B makes the form start from the latest entry and carry the amount.
- The Update all page and its button stay until PR B.

### Decisions made while building PR B

- `entry_form_from_update(account_id, amount, today)` returns the form started from the latest entry. When that entry is itself dated today the form edits it (ID and notes kept), because a second entry on one date is refused; otherwise it is a new entry dated today with no notes. The typed amount only goes into a single part; with several parts or holdings it is ignored.
- `statement_check` (the check spec 019 described, now in `screens::entries`) takes the typed holdings, the form's date and the typed total, and converts with the stored USD to CAD rate in force on that date. The form asks again as holdings, date or total change. A pasted `statement_total` fills the field.
- The rate box on the list is two things: **Save rate** (`save_manual_rate`, stored as `manual` for today, and the list reloads) and **Fetch rate** (`fetch_update_rate`, with the tag shown). The old rate-box state and `rate_view` command are gone; `RecordSnapshot` still takes a rate box with its default value.
- Removed from the core: `update_all_screen`, `check_update_row`, `save_update_row`, their row types and the holdings-row code. `save_unchanged_row` now returns only the undo value and `undo_update_row` returns nothing; the list reloads its rows.
- The per-line "Last:" and difference marks on holdings lines went with the page.

### Decisions made in this spec

1. **One box means the balance.** The inline editor edits only the balance. Ownership, book value, notes, date and several parts live in the entry form, which the pencil opens. This is the request as asked and keeps the list light.
2. **Accepting an untouched box is "Balance unchanged".** It needs no separate button, and it records the account as checked today, which is what the Updated column and Record snapshot count.
3. **Today only.** Back-dating is rarer than updating now and the entry form has a date field. Dropping the screen date also drops its confirmation prompt about unsaved rows.
4. **Multi-part and holdings accounts go to their page.** One box can't express them without guessing which part is meant.
5. **The entry form starts from the last values only when you came from Update.** This is the one thing the form borrows from the Update all page, so the brokerage-statement workflow (open, paste holdings, check the total, save) is as quick as before.
6. **Backlog #38 (compact holdings rows on Update all)** has no page left to apply to. Its wording is changed to the entry form's holdings editor, which has the same tall rows.
7. **The rate box moves to the missing-rate note.** It is only needed when the list can't show net worth, so it appears only then.

## Acceptance criteria

- [ ] Every open account's row has an Update button; a closed account's does not.
- [ ] Update turns the Balance cell into a focused text box with a green check, a red x and a yellow pencil; Enter accepts, Escape cancels (component test).
- [ ] The check saves an entry dated today with no check-in, with the account's ownership and book value, updates a same-day entry keeping its notes, shows the new balance and a green Updated cell, and "Saved · Undo" puts the previous state back (core tests with hand-worked numbers; component test).
- [ ] The check with an unchanged amount on a stale account saves one "Balance unchanged" entry; on an account already updated since the last snapshot it saves nothing and closes the box (core tests).
- [ ] An account with no entry takes a first entry, including 0 (core test).
- [ ] The red x drops what was typed and saves nothing; the pencil opens the account's entry form for today with the typed amount carried in and saves nothing (component tests).
- [ ] An account with several parts or holdings has `inline_editable` false, and its Update button opens the entry form started from its latest entry (core test; component test).
- [ ] `updated_today` is true exactly when the latest entry is dated today; the Updated cell is green and says "today" then, and plain otherwise (core test; component test).
- [ ] A refused save (amount that doesn't read, closed account, account not editable inline) writes nothing and shows its message under the box.
- [ ] The entry form's holdings mode shows Statement total and the check; Paste holdings fills it; a typed total never blocks Save (core and component tests).
- [ ] The Record snapshot button on the Accounts page opens the panel, skips rows with an unsaved box, and reloads the list afterwards.
- [ ] The missing-rate note shows the rate box (tag, typed field, Fetch rate) and the list's net worth appears once a rate is stored.
- [ ] The Update all route, component, sidebar link, button and the commands only it used are gone; `cargo test`, `npm run check`, `npm run test` and the Playwright flows pass; `bindings.ts` is regenerated.
- [ ] Manual check: on the imported database, update one account's balance, press the check on an untouched box, cancel one, open the pencil, update a brokerage account from its entry form with Paste holdings and a statement total, record a snapshot from the Accounts page, and see Updated turn green for today's updates.

## Open questions

None that need the owner. Two choices he may want to veto, both recommended and already built into the spec: the screen date is dropped from the list (back-dating goes through the entry form), and multi-part and holdings accounts use their page rather than a box.

## Lesson

None planned (lessons are paused).

# 026: Update a balance from the Accounts page

Status: Done (inline update, Updated column, entry form from the last values, Update all removed, one Update button for the whole list). The manual check is pending.
Phase: 2
Depends on: [007 accounts screens](007-accounts-screens.md), [010 Update all and Record snapshot](010-update-all.md), [019 holdings screens](019-holdings-screens.md), [020 paste holdings](020-paste-holdings.md), [009 FX fetch](009-fx-fetch.md)
Last updated: 2026-12-22

## Goal

Replace the Update all page with one **Update** button on the Accounts page. Pressing it turns the balance of every open account into a text box, each with three small buttons: a green check to accept and record, a red x to cancel, and a yellow pencil that opens the account's own page for the full entry form. The **Updated** column is shaded green when the account was updated in the last week, and stands out more when it was updated today.

Updating balances happens on the list you already look at, and the separate page, its rate box, its progress bar and its row-by-row layout go away.

## Background

- The page being replaced, its rules and its undo behaviour: [spec 010](010-update-all.md). Its holdings rows and statement check: [spec 019](019-holdings-screens.md). Paste holdings on it: [spec 020](020-paste-holdings.md). The Accounts list: [spec 007](007-accounts-screens.md).
- The core already has everything an update needs: saving one entry for one account with no check-in, saving "balance unchanged", and undoing either (spec 010's `save_update_row`, `save_unchanged_row`, `undo_update_row`). This spec adds a thin core function that builds the one-part row from a typed amount, and reuses those.

## Scope

In:
- One **Update** button on the Accounts page, the update mode it switches on, and the inline editors.
- The Updated column's green shading for recent updates.
- Where every job of the Update all page goes (the table below), including accounts a single box can't represent.
- Removing the Update all page and its sidebar link, and the core code and commands only it used.
- Two additions to the entry form so nothing from Update all is lost: it can start from the last balance and holdings, and its holdings mode gets the optional **Statement total** check.
- A **Record snapshot** button (now on the Snapshots screen), and the USD to CAD rate box moving to the Accounts list's missing-rate note.

Out:
- Saving several accounts in one action. Each account is accepted on its own.
- Changing how entries, snapshots or staleness are stored or counted: unchanged from spec 010.

## What happens to each part of Update all

| Update all did | Now |
| --- | --- |
| Type a balance for an account and **Save** | **Update**, type, green check (or Enter). Same entry as before: dated today, no check-in, keeps the account's ownership and book value |
| **Balance unchanged** | Press the green check with the box left as it was. If the account is stale, this saves the last balance again, dated today (spec 010's Balance unchanged). If it was already updated since the last snapshot, the check does nothing and the box closes |
| **Mark the rest unchanged** and **Record snapshot** | The Record snapshot panel (spec 010), opened from the **Record snapshot** button on the Snapshots screen. Mark the rest unchanged stays inside it. Rows with a box open and unsaved are skipped, as unsaved rows were |
| **Undo** after a save | A small "Saved · Undo" beside the row's balance until the page is left or the list is reloaded by a change; same undo as before |
| Screen date (back-dating) | Dropped from the list: Update always records today. Another date is entered with the entry form (the pencil, or Add entry on the account page), which already has a date |
| "6 of 9 accounts updated" bar, "Change since the last snapshot" bar | Dropped. The Record snapshot panel already lists the accounts not updated since the last snapshot and the change; the Updated column shows each account's date, shaded green for the last week |
| USD to CAD rate box (fetch, type, tag) | An account in its own currency never needed it. For the list's net worth, the existing missing-rate note under the list header gets the same box: the stored rate with its tag, a field to type one, and **Fetch rate** |
| Several parts or holdings on a row, **Enter holdings** | See below: these accounts show only the pencil, which opens their account page's entry form |
| **Paste holdings** and the statement check on a holdings row | On the entry form's holdings mode (Paste holdings is already there; the Statement total check is added, see below) |
| Net worth bar at the bottom | The Accounts list header already shows net worth; nothing added |
| Sidebar link | Removed. The Accounts page's **Update all** button is removed too |

## Design

### Update mode

Under the title and net worth line, one row of buttons holds, from the left: **Update**, **Manage groups** and **Add account**, all in the ordinary bordered style. Update shows when there is at least one open account. Rows have no Update button of their own. While update mode is on, Update reads **Done**. The Group by switch and Show closed sit inside the table's card, with a smaller switch, so they don't read as more buttons. **Record snapshot** is not in this row: it is on the Snapshots screen (below).

Pressing **Update** switches the list into update mode and saves nothing. The button reads **Done** while it is on. A column appears at the right of the table for each row's small buttons.

1. Every open account that one amount can describe (below) gets a text box in its Balance cell, with the account's main currency shown under it, holding its current balance (the whole account, before ownership; empty for an account with no entry, and empty when the stored amount is in another currency and isn't zero, so it can't be saved as a figure in the account's currency), with a green check (accept), a red x (cancel) and a yellow pencil (full entry). The first box is focused, and a box's text is selected when it gets the focus.
2. **Green check** or **Enter** sends the box's text to the core, which saves the entry dated today (below). On success the box closes and the row shows its new balance, its Updated date turns green, and a small "Saved · Undo" appears. On a problem (an amount that doesn't read, a closed account) the core's message shows under the box and the box stays open. **Enter** also moves to the next box down the list, so a run of balances can be typed without the mouse.
3. **Red x** or **Escape** closes that row's box and drops what was typed. Escape also moves to the next box. A held Enter or Escape acts once, so it can't run down the list; while a row is saving its text can't be changed or cancelled.
4. **Yellow pencil** opens the account's entry form on the account page for today ([spec 007](007-accounts-screens.md)), carrying the box's amount into the main part when it is a single-part account. It saves nothing by itself.
5. **Undo** puts the previous state back and, while update mode is on, opens the row's box again.
6. An account one box can't describe (below) shows only the pencil.

**Done** leaves update mode. If any open box holds text that differs from the stored amount, nothing closes yet: a note names those accounts, with **Drop and finish** and **Keep updating**. An untouched box is dropped without a warning.

Update mode, the typed text and which rows were accepted or cancelled are kept while the app shows other pages, so coming back from a pencil (or any page) finds the list still updating. A box whose account was saved in the meantime shows the newly stored amount instead of the old text, even if the save left the amount as it was. None of this is stored: closing the app, or switching or restoring a database, ends update mode. The Record snapshot panel skips rows with unsaved typing (see below).

The text box takes the amount as the entry form does: a debt is entered as the positive amount owed and shown labelled "owed", and the list keeps showing debts as negative. Amounts are strings; the UI does no arithmetic.

An account whose latest entry has **more than one part** (for example cash and invested in the same currency, or several currencies) or has **holdings**, or whose type is an asset with holdings tracking on, can't be one box. The core says which accounts these are with one flag per row, `inline_editable`.

### Core

New `newt_core::screens::accounts` additions, using spec 010's functions:

- `AccountRow` gains `inline_editable: bool`, `updated_today: bool` (the latest entry's date equals today, computed in the core with `screens::today()`), `updated_this_week: bool` (the latest entry is dated 0 to 7 days before today), and `edit_amount: Option<String>` (the single part's amount for the box, exactly as stored; none when the account has no entry or isn't inline editable, or the amount is in another currency than the account's and isn't zero).
- `save_inline_balance(db, account_id, amount, today, display_currency)`:
  1. Refuses an account that isn't open today, isn't `inline_editable` ("this account has several parts or holdings: use its page"), or an amount that doesn't read (error on `amount`).
  2. Builds the row from the latest entry on or before today: its one part's kind, the account's main currency and the typed amount, with its ownership and book value (the old entry is not changed); an account with no entry gets one part of its type's default kind in its main currency and its default ownership.
  3. If the amount and currency equal the stored ones: when the account is stale (spec 010's Terms, for today), saves the same entry as `save_unchanged_row`; otherwise returns "nothing to save" as a no-op the UI treats as a close. Otherwise saves with spec 010's `save_update_row` (a same-day entry is updated, keeping its ID and notes).
  4. Returns the refreshed `AccountRow`, the list's new totals, and the same `RowUndo` spec 010 returns.
- `undo_inline_balance(db, undo, today, display_currency)` calls `undo_update_row` and returns the refreshed row and totals.
- A new account with no entry may be saved with an amount of 0 here (the first entry). This differs from Update all, where 0 was "unchanged" and refused.
- The list's missing-rate note uses spec 010's `rate_view`, `fetch_update_rate` and `apply_update_rate` unchanged; saving a typed rate stores it as `manual` for today.

Entry form (spec 007, 019, 020):

On an account with holdings the pencil, and Update, first offer **Manual input** and **JSON input** ([spec 027](027-holdings-only-balances.md#the-entry-form)).

- Opened from a pencil in update mode, the form is dated today and **starts from the account's latest entry** (its balances, holdings, ownership and book value), because the owner asked to update the account. A plain balance held in one currency other than the account's starts empty in the account's currency (today's own entry is shown as stored). An amount carried by the pencil is always in the account's currency, including onto today's entry. An **Add entry** from the account page keeps starting empty (spec 007 decision 3), so an old balance can't be saved by accident on a new date. A typed amount carried by the pencil replaces the amount of a single balance.
- Holdings mode has a **Statement total** check ([spec 027](027-holdings-only-balances.md#the-entry-form)), computed by the core and never blocking Save. Spec 020's `statement_total` fills it.

### The Updated column

The cell shows the date of the latest entry, shaded in three steps by how recent it is:

| Latest entry | Cell |
| --- | --- |
| Today (`updated_today`) | Green background, dark green bold text, with the word "today" appended so colour is not the only signal |
| 1 to 7 days ago (`updated_this_week`) | The same green background, black text |
| Older, or none | No background, muted text |

In dark mode the background is a deep green, today's text a light green and the week's text the normal light text. The core computes both flags; `updated_this_week` is also true for today. A stale account's date is not coloured; "stale" in the sense of spec 010 stays in the Record snapshot panel.

### Record snapshot on the Snapshots screen

A green **Record snapshot** button sits at the top right of the [Snapshots screen](014-snapshots-list.md). It is the only one: the sidebar, the Accounts page and the dashboard have none. It opens the `RecordSnapshot.svelte` panel (spec 010) under the button, starting at today's date. It shows even when there are no accounts yet. Pressing the button again, pressing Escape or going to another screen closes it. Its `skip` prop is the accounts with an amount typed on the Accounts list and not accepted, and the account whose entry form is open, so Mark the rest unchanged can't take the date the form is about to save. After it records, marks accounts unchanged or undoes either, the Snapshots list loads again.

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
5. **The entry form starts from the last values only when you came from a pencil in update mode.** This is the one thing the form borrows from the Update all page, so the brokerage-statement workflow (open, paste holdings, check the total, save) is as quick as before.
6. **Backlog #38 (compact holdings rows on Update all)** has no page left to apply to. Its wording is changed to the entry form's holdings editor, which has the same tall rows.
7. **The rate box moves to the missing-rate note.** It is only needed when the list can't show net worth, so it appears only then.
8. **One Update button for the whole list.** A button on every row made updating many accounts two presses each. One button opens all the boxes, and each account is still accepted or cancelled on its own, so pressing Update can't save anything by accident.
9. **Done warns before dropping typed amounts**, in the page rather than in a system dialog. Leaving the page instead keeps them, so no warning is needed there.
10. **The pencil leaves update mode on.** Its account's box keeps its text until that account is saved.

## Acceptance criteria

- [ ] The Accounts page has one row of buttons under its title: Update, Manage groups and Add account, all in one style; no account row has its own Update. Update turns into Done (component test).
- [ ] Update gives every open account that one amount describes a text box with a green check, a red x and a yellow pencil, and focuses the first; a closed account gets none; Enter accepts and moves to the next box, Escape cancels that row (component test).
- [ ] Done with an edited box warns and names the account; an untouched box closes without a warning; neither saves (component test).
- [ ] Update mode and typed text survive leaving the list and returning; a box whose stored amount changed shows the new one (component and flow tests).
- [ ] The check saves an entry dated today with no check-in, with the account's ownership and book value, updates a same-day entry keeping its notes, shows the new balance and a green Updated cell, and "Saved · Undo" puts the previous state back (core tests with hand-worked numbers; component test).
- [ ] The check with an unchanged amount on a stale account saves one "Balance unchanged" entry; on an account already updated since the last snapshot it saves nothing and closes the box (core tests).
- [ ] An account with no entry takes a first entry, including 0 (core test).
- [ ] The red x drops what was typed and saves nothing; the pencil opens the account's entry form for today with the typed amount carried in and saves nothing (component tests).
- [ ] An account with several parts or holdings has `inline_editable` false, shows only the pencil in update mode, and the pencil opens the entry form started from its latest entry (core test; component test).
- [ ] `updated_today` is true exactly when the latest entry is dated today, and `updated_this_week` when it is dated 0 to 7 days before today; the Updated cell is green with dark green text and says "today" for today, green with black text for the rest of the week, and plain otherwise (core test; component test).
- [ ] A refused save (amount that doesn't read, closed account, account not editable inline) writes nothing and shows its message under the box.
- [ ] The entry form's holdings mode shows Statement total and the check; Paste holdings fills it; a typed total never blocks Save (core and component tests).
- [ ] The Record snapshot button on the Snapshots screen opens the panel, skips accounts with an unaccepted amount, and the screen shown loads again afterwards (component and flow tests).
- [ ] The missing-rate note shows the rate box (tag, typed field, Fetch rate) and the list's net worth appears once a rate is stored.
- [ ] The Update all route, component, sidebar link, button and the commands only it used are gone; `cargo test`, `npm run check`, `npm run test` and the Playwright flows pass; `bindings.ts` is regenerated.
- [ ] Manual check: on the imported database, update one account's balance, press the check on an untouched box, cancel one, open the pencil, update a brokerage account from its entry form with Paste holdings and a statement total, record a snapshot from the Snapshots screen, and see Updated turn green for today's updates.

## Open questions

None that need the owner. Two choices he may want to veto, both recommended and already built into the spec: the screen date is dropped from the list (back-dating goes through the entry form), and multi-part and holdings accounts use their page rather than a box.

## Lesson

None planned (lessons are paused).

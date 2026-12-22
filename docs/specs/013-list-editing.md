# 013: Editing the account type and tax treatment lists

Status: Done (manual check at the next milestone check)
Phase: 1
Depends on: [001 data model](001-data-model.md), [004 core storage](004-core-storage.md), [007 accounts screens](007-accounts-screens.md), [008 backup and export](008-backup-and-export.md) (the Settings screen)
Last updated: 2026-12-20

Build plan: [013-list-editing-plan.md](013-list-editing-plan.md).

## Goal

Let the user change the two lists an account picks from: account types (Cash, Investment, Mortgage, ...) and tax treatments (TFSA, RRSP, ...). They can add an item, rename it, change its details, put the list in the order they want, and delete an item nothing uses. This is the phase 1 Must "The type and tax treatment lists can be edited" in [REQUIREMENTS.md](../REQUIREMENTS.md) (backlog #14).

## Background

- The two tables, their columns and their starting rows: [spec 001](001-data-model.md), "`account_types`" and "`tax_treatments`". A type has a name, a category (asset or liability), a default part kind (cash, invested or other) and a sort order. A tax treatment has a name, a tax class (tax free, tax deferred or taxable) and a sort order. Both are soft deleted.
- The core already has create, update and delete for both lists (`Writer::create_account_type`, `update_account_type`, `delete_account_type` and the same for tax treatments, in `crates/newt-core/src/store.rs`, spec 004), with these rules: a name is required and unique among live rows (exact match); a type or tax treatment still used by a live account (open or closed) can't be deleted; a type can't become a liability while its accounts' entries have a book value, nor an asset while its accounts have a credit limit.
- Where the lists are used: the account form's Type and Tax treatment choices (`form_choices`, spec 007); the accounts list sorts its sections by the type list's order and shows each account's type and tax treatment (spec 007); the dashboard groups value by type in the type list's order (spec 011); the spreadsheet import names types in its map file (spec 006).
- How screens are built: [spec 007](007-accounts-screens.md), "Core: `newt_core::screens`" (reads shaped for a screen, writes that take typed text, `ScreenError` naming the field) and "Groups" (the closest existing screen: a list edited in place).

## Scope

In:
- A **Lists** screen at `/settings/lists`, reached from a link on the Settings screen, with two cards: Account types and Tax treatments.
- For each list: add an item, edit an item in place, move an item up or down, delete an item that no account uses.
- Each row shows how many accounts use the item.
- New core functions in `newt_core::screens` for the screen's read and its writes, with the rules below, and Tauri commands for each.

Out (and where it goes instead):
- Merging two types, or moving every account of one type to another in one step: not needed for a handful of accounts; an account's type is changed on its Edit account form (spec 007). Add to the backlog if it comes up.
- Picking a type's colour by hand: colours are given automatically (see Colours).
- Editing the account groups list: already on its own screen (spec 007).
- Editing the import map when a type or tax treatment is renamed or deleted: the map is the owner's private file (spec 006); this spec only warns about it on the screen. Making `newt-cli import-map` draft from the live lists instead of the starting names: backlog #24.
- Undoing a delete: a deleted item can be added again with the same name, since names are unique only among live rows.

## Design

### Screen

`/settings/lists` shows a breadcrumb "Settings / Lists", the title "Account types and tax treatments", and one line: "These are the choices on the account form. The order here is the order accounts and charts are listed in."

**Account types card.** A table with one row per live type, in list order:

| Column | Shows |
| --- | --- |
| Name | The type's name |
| Category | Asset or Liability |
| Default part | Cash, Invested or Other: the kind of a new entry's first part |
| Accounts | How many live accounts (open or closed) have this type, `0` shown as "None" |
| Actions | Up, Down, Edit, Delete |

Under the table, an **Add a type** form: Name, Category (Asset by default), Default part (Other by default) and an Add button. A new type goes to the end of the list.

**Tax treatments card.** The same layout with columns Name, Tax class (Tax free, Tax deferred or Taxable), Accounts, Actions, and an **Add a tax treatment** form: Name, Tax class (Taxable by default), Add. Below the table: "Tax class groups treatments across countries for planning, for example a TFSA and a Roth IRA are both tax free." An account's tax treatment is optional, so this list may be emptied.

**Edit** turns the row into a form with the same fields, Save and Cancel; only one row in the whole screen is edited at a time. **Delete** asks in the row "Delete Vehicle?" with Delete and Cancel buttons; nothing is deleted until Delete is pressed. No browser pop-up dialogs. **Up** is disabled on the first row and **Down** on the last. After any write the screen reloads both lists from the core.

Errors show beside the field they name (`name`, `category`, `default_part_kind`, `tax_class`) in the form that sent them, or at the top of its card for an error about the whole row (a refused delete or move).

On the Settings screen, a new card **Lists** under "Backup and export" says "Account types and tax treatments to choose from when adding an account." with a link "Edit lists" to `/settings/lists`. The sidebar keeps Settings highlighted on the Lists screen (it already highlights every path under `/settings`).

### Rules

Checked in the core (`newt_core::screens`), on top of the write path's own rules:

1. **Name.** Trimmed; required ("Enter a name."); unique among the live items of the same list, ignoring case ("there is already a type called \"Cash\""), the same way groups are checked. This case rule is the Lists screen's; the store itself (spec 004) checks names exactly, so the import and the CLI are not affected. Renaming keeps the item's ID, so every account using it shows the new name at once.
2. **Category is locked while the type is in use.** Changing a type between asset and liability is refused while any live account (open or closed) has the type: "3 accounts use this type. Changing it between asset and liability would change the sign of their balances in net worth: move them to another type first." Field `category`. On the edit form, when the type's account count is more than 0, the Category choice is replaced by the current category as text followed by "Used by accounts, so it can't change between asset and liability." The write path's book value and credit limit checks stay as they are as a second guard; with this rule in front of them they are not reached from the screen, since they only count live accounts.
3. **Default part and tax class can always change.** They affect only new entries (the default part) or nothing yet (tax class is used by phase 3 planning).
4. **Delete is refused while in use**: "2 accounts use this type (closed accounts count too): change their type first." (or "tax treatment"). Field none. The core's own check also refuses it; the screen gives the count and the fix.
5. **The last type can't be deleted**: "Keep at least one account type: every account needs one." Tax treatments have no minimum.
6. **Moving.** Up and Down swap the item with its neighbour in the list. The core then renumbers the whole list `1..n` in its new order, writing only the rows whose `sort_order` changed, all in one write (one transaction). Renumbering also tidies up any gaps or ties left by earlier deletes or by the import. Moving the first item up or the last item down is refused with "already first" or "already last" (the UI disables those buttons, so this only guards the core).
7. **A new item** gets `sort_order` one more than the list's largest, so it goes last.
8. Every write goes through `Db::write`, so each create, update, move and delete is in the change log.

### Core: `newt_core::screens::lists`

New file `crates/newt-core/src/screens/lists.rs`, re-exported from `screens` like the others.

Read:

- `lists_screen(db) -> ListsScreen` with `types: Vec<TypeRow>` and `tax_treatments: Vec<TaxTreatmentRow>`, each in list order (`sort_order`, then name, as the store already reads them), plus the choice lists the forms need: `categories` (`asset`, `liability`), `part_kinds` (`cash`, `invested`, `other`) and `tax_classes` (`tax_free`, `tax_deferred`, `taxable`), each as a value and a label ("Asset", "Tax free").
- `TypeRow`: `id`, `name`, `category`, `default_part_kind`, `account_count` (`u32`, live accounts open or closed), `first`, `last` (booleans for disabling Up and Down).
- `TaxTreatmentRow`: `id`, `name`, `tax_class`, `account_count`, `first`, `last`.

Writes (all return `ScreenResult`):

- `save_account_type(db, &TypeInput) -> String` (the ID). `TypeInput { id, name, category, default_part_kind }`, all strings; an empty `id` adds a new type. Category and part kind are parsed with the model's `parse` and a bad value is a field error.
- `save_tax_treatment(db, &TaxTreatmentInput) -> String`. `TaxTreatmentInput { id, name, tax_class }`.
- `delete_account_type(db, id)` and `delete_tax_treatment(db, id)`.
- `move_account_type(db, id, direction)` and `move_tax_treatment(db, id, direction)`, where `direction` is the string `up` or `down` (anything else is a general error).

Labels shown to the user ("Asset", "Tax free", "Invested") come from the core in `ListsScreen`, so the UI shows text it is given and holds no list of its own.

### Tauri commands

One per core function, each a single call into `newt_core::screens` with the managed database, as in spec 007: `lists_screen`, `save_account_type`, `delete_account_type`, `move_account_type`, `save_tax_treatment`, `delete_tax_treatment`, `move_tax_treatment`. Bindings regenerated.

### UI

- `app/src/routes/settings/lists/+page.svelte`: renders `ListsManager`.
- `app/src/lib/ListsManager.svelte`: the screen above. Two cards share the row edit, confirm-delete and move behaviour; one component per card (`ListCard`-style) is fine if it keeps the file short, but there is no logic in it beyond showing what the core returns and sending what was typed.
- `app/src/lib/Settings.svelte`: the Lists card and link.
- Made-up data for tests in `app/src/lib/testing.ts`.

### Effects elsewhere

- The account form, accounts list and dashboard read the lists afresh each time they load, so a change shows the next time those screens open. Nothing to change in them.
- **Import map.** The spreadsheet import (spec 006) finds types and tax treatments by exact name, and `newt-cli import-map` drafts a map using the starting names (Cash, Investment, Property, Vehicle, TFSA, RRSP). After renaming or deleting an item, a map that still uses the old name fails with an unknown type or tax treatment error until the map is edited. The Lists screen says so once, under its opening line: "Renaming or deleting an item? The spreadsheet import map refers to types and tax treatments by name, so update it too if you import again."
- **Colours.** A renamed or added type has a colour of its own on every screen (see Colours).
- **Backups and exports** (spec 008) already include both tables; nothing to change.

### Colours

Each account type has one colour, the same on the accounts list, the dashboard and its charts, and shown beside its name on the Lists screen. The chart of a single account keeps its two colours, one for assets and one for debts.

- There are twelve colours, each with a light and a dark mode shade (`--s-type-1` to `--s-type-12` in `app/src/app.css`), chosen to be as easy to tell apart as twelve allow. Some pairs are still close for colour-blind readers, so every chart and list also names the type and colour is never the only cue.
- `newt_core::screens::type_colours` gives each live type a colour by its place in the order the types were created (their IDs are UUIDv7), counting deleted types. Renaming, moving or deleting a type therefore changes no colour. Nothing is stored. A type added while the computer's clock is set back can sort earlier and shift the colours of types added after that time.
- The starting types take the first nine: Cash teal, Investment blue, Property orange, Vehicle wine, Other asset periwinkle, Mortgage red, Loan violet, Line of credit brown, Credit card pink. A thirteenth type starts again at the first colour.
- The UI reads the colours on each page change (the `type_colours` command).

### Decisions made in this spec

Recorded here and in [DECISIONS.md](../DECISIONS.md):

1. The screen lives under Settings (`/settings/lists`) rather than a sidebar item or the accounts list, because the lists change rarely; groups stay on the accounts list, where they are used.
2. A type's category is locked while any account uses it, rather than allowed with a warning. Flipping asset and liability would silently change the sign of those accounts' whole history in net worth, and the fix (a new type, then move the accounts) is short. Default part kind and tax class stay editable, since they change no stored value.
3. Delete stays refused while an item is in use (the core rule from spec 004), with a message giving the count. Deleting with reassignment is left out (see Out).
4. Order is changed with Up and Down buttons, not drag and drop: simpler to build, to test and to use from the keyboard, and the lists are short.
5. Names are unique ignoring case, as groups are, so "cash" can't be added beside "Cash".
6. At least one account type must remain; tax treatments may be emptied.

## Acceptance criteria

- [x] Settings has a Lists card linking to `/settings/lists`, which shows both lists in order with each item's details and account count.
- [x] Types and tax treatments can be added (going last), edited in place, moved up and down, and deleted when unused; each change is one logged write (core tests check the `changes` rows).
- [x] A duplicate name (any case), an empty name, an unknown category, part kind or tax class, and a category change on a type in use are refused with the message beside the right field, and nothing is saved (core tests).
- [x] Deleting an item in use, or the last type, is refused with the message at the top of its card (core tests; component test for the display).
- [x] Moving renumbers the list `1..n` and writes only rows whose order changed (core test, including a list with tied sort orders).
- [x] A renamed type shows its new name in `form_choices` and `accounts_overview` (core test).
- [x] Up is disabled on the first row and Down on the last; the Category choice is replaced by text when the type is in use (component tests).
- [x] A Playwright flow adds a type, renames it, moves it up and deletes it, using the fakes.
- [x] No business logic in Svelte or in Tauri commands; labels come from the core.
- [x] `cargo fmt`, `cargo clippy -- -D warnings`, `cargo test`, `npm run check`, `npm run test` and `npm run test:e2e` pass, and the generated bindings are current.
- [x] Each type keeps its colour through rename, move and delete, and new types get the next one (core test).
- [ ] Manual check at the next milestone check: open Settings, Edit lists; add a type "Test type", rename it, move it up twice, check it shows in that place in the account form's Type choice, delete it; try to delete Cash and check the message gives the number of accounts.
- [x] Docs updated (DECISIONS, BACKLOG #14 and #23, NEXT_STEPS, ARCHITECTURE if the screens list changes, specs index, PHASE_1_PLAN).

## Open questions

None that need the owner. No stored data changes except through the user's own edits, deletes stay refused while anything uses an item, and the one choice that could alter what existing data means (changing a type's category) is locked while accounts use it. The smaller choices are under "Decisions made in this spec".

## Lesson

Small. A short section can go in lesson 8 (Svelte screens) or a new short lesson: editing a list in place, why sort order is renumbered in one transaction, and why the category lock protects history. The lessons owner decides.

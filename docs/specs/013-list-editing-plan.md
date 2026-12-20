# 013 build plan: editing the account type and tax treatment lists

How to implement [spec 013](013-list-editing.md). The spec is the source of truth for behaviour; this plan says where each piece goes, in the order to build it. One branch, one PR against `main`, squash merged. Paste a short version of this plan into the PR description and link this file. If the build differs from this plan, say how in one line at the top of this file, as the 010 and 011 plans do.

Before starting, read [AGENTS.md](../../AGENTS.md) and spec 013, then the code this builds on:

- `crates/newt-core/src/store.rs`: `Writer::create_account_type`, `update_account_type`, `delete_account_type`, the tax treatment equivalents, `not_in_use`, and `Queries::account_types` / `tax_treatments` (which already return live rows ordered by `sort_order, name`).
- `crates/newt-core/src/model.rs`: `AccountType`, `TaxTreatment`, and the `text_enum!` types `Category`, `PartKind`, `TaxClass` (`ALL`, `as_str`, `parse`). Note that `parse` errors name the enum (`"Category"`), not the form field, so map them to the field yourself.
- `crates/newt-core/src/screens/mod.rs` (`ScreenError`, `ScreenResult`, `parse_id`, `optional_id`) and `screens/groups.rs`, the closest existing screen: copy its shape.
- `app/src/lib/GroupsManager.svelte` and `GroupsManager.test.ts` (in-place edit, confirm-delete in the row, errors), `Settings.svelte`, `api.ts` (`fieldErrors`, `screenError`), `testing.ts` (`fakeCore`), `app/tests/fakes.ts` and `app/tests/settings.spec.ts`.

## Build environment notes

- The Rust tests need `app/build/` to exist: run `npm run build` in `app/` once, or create an empty `app/build/index.html`.
- On a Linux container, compiling `newt-app` needs `apt-get update && apt-get install -y libwebkit2gtk-4.1-dev libgtk-3-dev`.
- Playwright in a container: use the preinstalled Chromium (`/opt/pw-browsers/chromium`) instead of running `playwright install`.
- Svelte here is new enough that `{@const}` is deprecated: use `{const x = $derived(...)}`.
- Regenerate the bindings with `cargo test -p newt-app -- --ignored write_bindings` after changing commands.

## Step 1: `screens::lists` types (core)

New file `crates/newt-core/src/screens/lists.rs`; in `screens/mod.rs` add `mod lists;` and `pub use lists::*;`, and add spec 013 to the module's doc comment. Read structs derive `Clone, Debug, PartialEq, Eq, Serialize`; input structs also `Default, Deserialize`; all get `#[cfg_attr(feature = "specta", derive(specta::Type))]`.

```rust
pub struct ListsScreen {
    pub types: Vec<TypeRow>,
    pub tax_treatments: Vec<TaxTreatmentRow>,
    pub categories: Vec<ListChoice>,   // asset, liability
    pub part_kinds: Vec<ListChoice>,   // cash, invested, other
    pub tax_classes: Vec<ListChoice>,  // tax_free, tax_deferred, taxable
}

pub struct ListChoice {
    pub value: String,                 // the stored text, "tax_free"
    pub label: String,                 // what the user reads, "Tax free"
}

pub struct TypeRow {
    pub id: String,
    pub name: String,
    pub category: String,              // stored text
    pub default_part_kind: String,     // stored text
    pub account_count: u32,            // live accounts, open or closed
    pub first: bool,
    pub last: bool,
}

pub struct TaxTreatmentRow {
    pub id: String,
    pub name: String,
    pub tax_class: String,
    pub account_count: u32,
    pub first: bool,
    pub last: bool,
}

pub struct TypeInput { pub id: String, pub name: String, pub category: String, pub default_part_kind: String }
pub struct TaxTreatmentInput { pub id: String, pub name: String, pub tax_class: String }
```

Labels: a private `fn label(value: &str) -> String` in `lists.rs` that maps `asset` → "Asset", `liability` → "Liability", `cash` → "Cash", `invested` → "Invested", `other` → "Other", `tax_free` → "Tax free", `tax_deferred` → "Tax deferred", `taxable` → "Taxable" (a `match`; the `text_enum!` macro is not changed). Build the three choice lists from each enum's `ALL`.

## Step 2: the read (core)

`pub fn lists_screen(db: &Db) -> ScreenResult<ListsScreen>`:

- `db.accounts()?` once (live accounts, open and closed); count per `type_id` and per `tax_treatment_id`.
- `db.account_types()?` and `db.tax_treatments()?` are already in list order. Set `first` on index 0 and `last` on the final index.

## Step 3: the writes (core)

All in `lists.rs`, each a single `db.write(...)` so it is one logged transaction.

**Shared helpers** (private):

- `fn clean_name(text: &str) -> ScreenResult<String>`: trims; empty → `ScreenError::field("name", "Enter a name.")`.
- `fn duplicate(names: impl Iterator<Item = (String, bool)>, ...)`: or simply inline, as `save_group` does: a live item with a different ID whose name matches ignoring case (`to_lowercase`) → `ScreenError::field("name", format!("there is already a type called \"{name}\""))` (or "tax treatment").
- `fn parse_choice<T>(field: &str, text: &str, parse: fn(&str) -> Result<T>) -> ScreenResult<T>`: maps any parse error to `ScreenError::field(field, "Pick one of the choices.")`.
- `fn count_phrase(n: u32) -> String`: "1 account uses" / "3 accounts use".

**`save_account_type(db: &mut Db, input: &TypeInput) -> ScreenResult<String>`:**

1. `id = optional_id::<AccountTypeId>("id", &input.id)?`, `name = clean_name(...)`, `category = parse_choice("category", ...)`, `kind = parse_choice("default_part_kind", ...)`.
2. Duplicate check against `db.account_types()?`.
3. Editing (`Some(id)`): load the old type (`db.account_type(id)?`); if `category != old.category`, count live accounts with this `type_id`; if more than 0, return `ScreenError::field("category", format!("{} this type. Changing it between asset and liability would change the sign of their balances in net worth: move them to another type first.", count_phrase(n)))`. Keep `old.sort_order`. Then `w.update_account_type(&AccountType { id, name, category, default_part_kind: kind, sort_order })`.
4. New (`None`): `sort_order = max(existing sort_order) + 1` (or `1` when the list is empty); `w.create_account_type(...)`.
5. Return the ID as a string. Core `Error::Invalid` from the write path converts through `From<Error> for ScreenError`, which keeps its field.

**`save_tax_treatment`**: the same without the category rule; field `tax_class`.

**`delete_account_type(db: &mut Db, id: &str) -> ScreenResult<()>`:**

1. `parse_id`, then make sure it exists (`db.account_type(id)?`).
2. Count live accounts with the type; if more than 0: `ScreenError::general(format!("{} this type (closed accounts count too): change their type first.", count_phrase(n)))`.
3. If `db.account_types()?.len() == 1`: `ScreenError::general("Keep at least one account type: every account needs one.")`.
4. `db.write(|w| w.delete_account_type(id))`.

**`delete_tax_treatment`**: steps 1, 2 (wording "this tax treatment" and "change their tax treatment first") and 4; no minimum.

**`move_account_type(db: &mut Db, id: &str, direction: &str) -> ScreenResult<()>`:**

1. `parse_id`; `direction` must be `"up"` or `"down"`, else `ScreenError::general("Move up or down.")`.
2. `let mut list = db.account_types()?;` find the index (unknown ID → the not-found error the store gives for `db.account_type(id)`); `up` on index 0 → general error "This is already first."; `down` on the last → "This is already last.".
3. `list.swap(i, j)`.
4. `db.write(|w| { for (n, t) in (1..).zip(list.iter()) { if t.sort_order != n { w.update_account_type(&AccountType { sort_order: n, ..t.clone() })?; } } Ok(()) })`.

Write a small generic helper if it keeps the two move functions short (for example `fn new_order(ids: &[(Id, i64)], index, direction) -> ScreenResult<Vec<(usize, i64)>>` returning which rows need which new order), and unit-test it directly. `update_account_type` re-checks the name and the category rules; neither changes during a move, so they pass.

**`move_tax_treatment`**: the same with `update_tax_treatment`.

## Step 4: core tests

A new integration test file `crates/newt-core/tests/lists.rs`, in the style of `tests/screens.rs` (an `App` wrapper around `Db::open_in_memory()`, which seeds the starting lists; accounts added with `save_account`). Unit tests for the private move helper go in `lists.rs` itself. All data made up:

1. `lists_screen` on a new database returns the nine starting types and five tax treatments in seed order, with `first`/`last` set on the ends, counts 0, and labels "Asset", "Tax free".
2. Account counts include a closed account and exclude a deleted one.
3. Add a type: it goes last, and one `changes` row with `op` insert for `account_types` is written.
4. Add a duplicate name with different case → field `name`; empty name → field `name`; unknown category → field `category`; unknown part kind → `default_part_kind`; unknown tax class → `tax_class`. Nothing written (compare the `changes` count before and after).
5. Rename a type used by an account: `form_choices` and `accounts_overview` show the new name.
6. Change the category of a type with no accounts → saved. With one closed account → refused, field `category`, message names "1 account uses".
7. Change the default part kind and the tax class of items in use → saved.
8. Delete an unused type and an unused tax treatment → gone from `lists_screen`; deleting again → not found. Delete one in use → general error with the count; nothing written.
9. Delete every type but one, then the last → refused with the "at least one" message. Delete every tax treatment → allowed, list empty.
10. Move: Down on the first type swaps it with the second; Up on the first → "already first"; Down on the last → "already last"; bad direction → error. After a move the orders are exactly `1..n`.
11. Ties: set two types to the same `sort_order` directly through `db.write(|w| w.update_account_type(...))`, then move one; the list is renumbered `1..n` and only rows whose order changed get a `changes` row.
12. The same main cases (add, rename, refused delete, move) for tax treatments.

## Step 5: Tauri commands and bindings (`app/src-tauri/src/lib.rs`)

Add, each one line into `screens` through `db.with(...)`, following `groups_list` / `save_group` / `delete_group`:

- `lists_screen(db) -> Result<ListsScreen, ScreenError>`
- `save_account_type(db, input: TypeInput) -> Result<String, ScreenError>`
- `delete_account_type(db, id: String) -> Result<(), ScreenError>`
- `move_account_type(db, id: String, direction: String) -> Result<(), ScreenError>`
- `save_tax_treatment(db, input: TaxTreatmentInput) -> Result<String, ScreenError>`
- `delete_tax_treatment(db, id: String) -> Result<(), ScreenError>`
- `move_tax_treatment(db, id: String, direction: String) -> Result<(), ScreenError>`

Add them to `collect_commands!` in `specta_builder`, after the group commands, and regenerate `app/src/lib/bindings.ts`.

## Step 6: the Lists screen (UI)

- `app/src/routes/settings/lists/+page.svelte`: renders `<ListsManager />`, like `routes/groups/+page.svelte`.
- `app/src/lib/ListsManager.svelte`:
  - Breadcrumb `<p class="muted"><a href="/settings">Settings</a> / Lists</p>`, `<h1>Account types and tax treatments</h1>`, the `sub` line from the spec.
  - State: `screen: ListsScreen | null`, `loadError`, one `editing` value for the whole screen (`{ list: 'type' | 'tax', input }` or null) so only one row is edited at a time, `editErrors`, `confirmingDelete` (`{ list, id }` or null), and per card `addInput`, `addErrors`, and `cardError` (refused delete or move). `load()` calls `commands.listsScreen()`; every write calls `load()` afterwards.
  - Account types card: `<table>` with Name, Category, Default part, Accounts, actions. Show labels by looking up the row's stored value in `screen.categories` / `screen.part_kinds` (a lookup, not a hard-coded list). Accounts shows "None" for 0. Buttons: `Up` (`disabled={row.first}`, `aria-label="Move {name} up"`), `Down` (`disabled={row.last}`, `aria-label="Move {name} down"`), `Edit`, `Delete`.
  - Editing a type: the row becomes a `<form aria-label="Edit type">` with Name, Category `<select>` (or, when `account_count > 0`, the category label as text followed by the hint "Used by accounts, so it can't change between asset and liability."), Default part `<select>`, Save, Cancel. When the category is shown as text, send the row's current category in the input unchanged.
  - Delete: the row shows "Delete {name}?" with `Delete` and `Cancel` buttons.
  - `<form aria-label="Add a type">` with Name, Category (default `asset`), Default part (default `other`), button "Add type". On success reset the inputs.
  - The import map note once, under the opening line, from the spec.
  - Tax treatments card: the same with Tax class; forms `Edit tax treatment` and `Add a tax treatment` (Tax class default `taxable`, button "Add tax treatment"); the tax class note under the table.
  - Field errors shown with `role="alert"` beside the field, as `GroupsManager.svelte` does; `cardError` shown as `<p class="alert" role="alert">` at the top of its card.
  - If both cards make the file long, split one card into `app/src/lib/ListCard.svelte` with props for the columns; keep it presentational.
- `app/src/lib/Settings.svelte`: after the Backup and export card, a card `<h2>Lists</h2>`, the line from the spec, and `<a href="/settings/lists">Edit lists</a>`.

## Step 7: UI tests

- `testing.ts`: add a made-up `listsScreen: ListsScreen` fixture (types Cash, Investment, Mortgage with counts 2, 1, 0; tax treatments TFSA, Unregistered with counts 1, 0; the three choice lists), and its fake answer.
- `ListsManager.test.ts`:
  1. Shows both lists in order with labels and counts ("None" for 0).
  2. Up is disabled on the first row and Down on the last, for both lists.
  3. Add a type sends `save_account_type` with `{ id: '', name, category: 'asset', default_part_kind: 'other' }` and reloads; a `name` field error shows inside the add form.
  4. Edit a type in use shows the category as text, not a select; edit an unused one shows the select; Save sends the edited input; Cancel restores the row.
  5. Starting an edit in the second card closes the edit in the first (one edit at a time).
  6. Delete asks in the row; Cancel sends nothing; Delete sends `delete_account_type`; a refused delete shows the message at the top of the card.
  7. Move down sends `move_account_type` with `{ id, direction: 'down' }` and reloads.
  8. Tax treatments: add, edit, delete and move send the tax treatment commands.
  9. A failed `lists_screen` shows its message.
- `Settings.test.ts`: the Lists card links to `/settings/lists`.
- Playwright: add `app/tests/lists.spec.ts` (or extend `settings.spec.ts`) with stateful fakes (the `script` handlers in `fakes.ts`): from Settings, click Edit lists; add "Test type"; rename it to "Example type"; move it up; delete it; each step's result shows in the table.

## Step 8: docs in the same PR

- Spec 013: tick the acceptance criteria as they pass; Status "Done (manual check at the next milestone check)".
- Spec 007: in Scope "Out", the list editing line now points to spec 013.
- Spec 001: in `account_types` and `tax_treatments`, one line each: edited on the Lists screen (spec 013), which also checks names ignoring case (the store's check stays exact); a type's category is locked while accounts use it.
- `docs/specs/README.md`: 013's status.
- `docs/BACKLOG.md`: #14 status "Done" pointing to spec 013.
- `docs/ARCHITECTURE.md`: if it lists the `screens` modules or routes, add `lists` and `/settings/lists`.
- `docs/NEXT_STEPS.md`: 013 built.
- `docs/PHASE_1_PLAN.md`: the 013 row's status, if the table carries one.
- The lessons owner decides on a lesson afterwards (spec 013, Lesson).

## Manual check

As in spec 013's acceptance criteria, done by the owner at the next milestone check.

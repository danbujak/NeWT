# 019 build plan: holdings screens

How to implement [spec 019](019-holdings-screens.md). The spec is the source of truth for behaviour; this plan says where each piece goes, in the order to build it. It builds on the core of [spec 018](018-holdings-core.md) (merged) and the model of [spec 017](017-holdings-model.md).

## How the work is split

The spec is too big for one reviewable PR, so it is built as three parts, each its own branch and PR against `main`, squash merged, each leaving the app working and CI green. Build them in order, one at a time (they touch the same screens and `bindings.ts`). All three link spec 019 and tick only their own acceptance criteria; the spec's status becomes **In progress** with part A and **Done** with part C.

| Part | What it delivers | Steps |
| --- | --- | --- |
| A. Classes, securities and account classes | The Securities and asset classes screen, the account form's class fields, the Lists screen's default class | 1 to 4 |
| B. Holdings on entries and the account screen | The entry form's holdings mode and live preview, holdings on the account screen | 5 to 8 |
| C. Holdings in Update all | Holdings rows, total, statement check, undo, Enter holdings, and the final docs | 9 to 12 |

Paste a short version of the relevant part into each PR description and link this file. Before starting, read [AGENTS.md](../../AGENTS.md), spec 017, spec 018 and spec 019 in full. Then read the code this builds on:

- `crates/newt-core/src/screens/mod.rs` (`ScreenError`, `ScreenResult`, `Amount`, the `parse_*` helpers), `screens/lists.rs` and `app/src/lib/ListsManager.svelte` (the closest existing screen: copy its shape for classes and securities), `screens/groups.rs`.
- `screens/accounts.rs` (`AccountInput`, `form_choices`, `account_form`, `save_account`, `account_detail`, `EntryRow`), `screens/entries.rs` (`EntryInput`, `entry_form`, `save_entry`), `screens/update_all.rs` (`UpdateRow`, `RowInput`, `check_update_row`, `save_update_row`, `undo_update_row`, `unchanged_copy`).
- The core from spec 018, in `crates/newt-core/src/`: `store.rs` (the asset class, security and holdings writes, `Queries::asset_classes`, `securities`, `currency_security`), `model.rs` (`AssetClass`, `Security`, `Holding`, `SecurityKind`), `calc.rs` (how an entry's parts become valuation lines), and `tests/holdings.rs` for how holdings tests are built.
- UI: `app/src/lib/AccountForm.svelte`, `EntryForm.svelte`, `AccountDetail.svelte`, `UpdateAll.svelte`, `Settings.svelte`, `ListsManager.svelte`, `api.ts` (`fieldErrors`, `screenError`), `testing.ts` (`fakeCore`), `app/tests/fakes.ts` and the Playwright specs in `app/tests/`.

## Build environment notes

- The Rust tests need `app/build/` to exist: run `npm run build` in `app/` once, or create an empty `app/build/index.html`.
- On a Linux container, compiling `newt-app` needs `apt-get update && apt-get install -y libwebkit2gtk-4.1-dev libgtk-3-dev`. While building a part, run `cargo test -p newt-core` and the UI tests; run the whole workspace before pushing.
- Playwright in a container: use the preinstalled Chromium (`/opt/pw-browsers/chromium`) instead of running `playwright install`.
- Regenerate the bindings with `cargo test -p newt-app -- --ignored write_bindings` after changing a command or a struct a command uses, and commit `app/src/lib/bindings.ts`.
- Svelte here is new enough that `{@const}` is deprecated: use `{const x = $derived(...)}`.
- Every test uses made-up data ("Example Broker", "EXA", "EXC", "EXMM", round numbers). Never a real account or institution name.
- Amounts, quantities and shares are strings in every struct and every test, in Rust and TypeScript.

## Part A: classes, securities and account classes

### Step 1: `screens::securities` (core)

- New file `crates/newt-core/src/screens/securities.rs` (`mod securities; pub use securities::*;` in `screens/mod.rs`, and add spec 019 to the module's doc comment). Types from spec 019, "Core": `SecuritiesScreen`, `ClassRow`, `SecurityRow`, `ClassInput`, `SecurityInput`, reusing `ListChoice` from `lists.rs`.
- A shared helper `class_label(&[AssetClass], id) -> String` ("Equities / US equity", or the top-level name) in `screens/mod.rs`, used by every screen from now on.
- `securities_screen(db)`: classes ordered by (top-level `sort_order`, then children by `sort_order`), `depth` 0 or 1, `used_by` text built from counts of live securities, accounts, account types and target lines per class (count with the same queries `delete_asset_class` uses in the store, so the message and the refusal agree), `first`/`last` among siblings, `has_children`. Securities ordered by class label, symbol, name; `holding_count` from live `entry_holdings`; `locked` when it is above 0. `kinds`: invested ("Investment"), cash_like ("Cash-like (counts as cash)"), currency ("Cash").
- `save_asset_class`, `delete_asset_class`, `move_asset_class` (swap with the sibling neighbour and renumber the sibling list `1..n` writing only changed rows, one write, as `move_account_type` does); `save_security`, `delete_security`. Parse kind with `SecurityKind::parse`, map parse errors to field `kind`; map core refusals to fields (`name`, `parent`, `symbol`, `currency`, `class`). For Cash: empty name becomes "`CODE` cash", symbol and exchange are cleared.
- Tests in `tests/screens.rs` or a new `tests/securities_screen.rs`: add, edit, move, delete for both; each refusal in the spec's second acceptance criterion asserts the message, the field, and that `changes` didn't grow; move renumbers tied sort orders; `used_by` and `holding_count` are right.

### Step 2: account form and types' default class (core)

- `AccountInput`: `asset_class_id: String`, `classify_by_holdings: bool` (default true; `Default` for the struct must keep new forms starting with true). `form_choices` adds `classes: Vec<ListChoice>` (labelled with `class_label`) and, per type, `default_class_label`. `save_account` parses and writes them (via `update_account` / `create_account`, spec 018); a liability ignores both and keeps them unset.
- `classification_note(db, &AccountInput) -> String`, following spec 017, "Classifying value", in four sentences chosen by what is set (class set with holdings split on; class set with splitting off; no class but a type default; neither). `account_form` includes the note for the saved account. Put the sentences in one function with unit tests for each.
- `lists.rs`: `TypeInput.default_class_id`, `TypeRow.default_class_id` and `default_class_label`, `ListsScreen.class_choices`; `save_account_type` writes `default_asset_class_id`.
- Tests: a saved account round-trips both fields; "use the type's default" saves none; a deleted class is refused; each note sentence; a type's default class round-trips.

### Step 3: Tauri commands and bindings

- `securities_screen`, `save_asset_class`, `delete_asset_class`, `move_asset_class`, `save_security`, `delete_security`, `classification_note` in `app/src-tauri` next to the existing screen commands, registered in the `tauri-specta` builder. Regenerate the bindings.

### Step 4: UI for part A

- `app/src/routes/settings/securities/+page.svelte` and `app/src/lib/SecuritiesManager.svelte`, two cards as in the spec. Extract what `ListsManager.svelte` and the new component share (one-row-edit state, in-row confirm delete, move buttons, field errors) into `ListCard.svelte` or a small module, instead of copying; keep `ListsManager`'s tests passing.
- `Settings.svelte`: the Securities and asset classes card and link. `AccountForm.svelte`: the Asset class choice, the Split by holdings checkbox (asset types only) and the note, refreshed with `classification_note` when either changes (ignore stale answers, as Update all does). `ListsManager.svelte`: the Default class column and field.
- `testing.ts` and `app/tests/fakes.ts`: made-up classes and securities, and fakes for the new commands.
- Component tests: the screen shows the tree and securities; add, edit in place (only one row at a time), move disabled at the ends, confirm-delete with the core's refusal shown at the top of the card, a locked security shows kind and currency as text; the account form shows the note and sends the new fields; the Lists screen's default class. Playwright: add a class and a security, give an account a class, see the note change.
- Part A docs in the same PR: spec 019 status In progress, specs index row, ARCHITECTURE routes and screens list.

## Part B: holdings on entries and the account screen

### Step 5: entry form with holdings (core)

- `entries.rs`: `HoldingInput`, `EntryInput.holdings`, `EntryForm` additions (`holdings`, `mode`, `can_use_holdings`, `security_choices`), as in the spec. Mapping `EntryInput` to the core `Entry`: parse each holding (`parse_amount` for the value, an optional non-negative decimal for the quantity), look up its security, refuse a row with no security or a duplicate security on `holdings.N.security`, leave `parts` empty. The core's rule errors map to `holdings.N.value` / `holdings.N.quantity` by security, or `holdings`.
- `entry_form`: for a new entry, copy the latest entry's holdings as empty rows when it has holdings; for an existing entry load them; `can_use_holdings` is true for asset accounts.
- `holdings_preview(db, account_id, &[HoldingInput]) -> HoldingsPreview`: group by (`kind.part_kind()`, currency) with exact sums, using the same function the core's `save_entry` uses (expose `parts_from_holdings` as `pub` from `store.rs` and call it; don't reimplement the grouping). Skip incomplete rows and report their count in a `note`.
- `clear_entry_holdings(db, entry_id)`: one write, `delete_holding` for each live holding.
- Tests: spec 017's two holdings examples (brokerage account, money market) save with the parts and amounts stated, and the preview shows the same numbers before saving; editing one value changes one holding row and one part row in `changes`; removing a row deletes that holding; a new entry starts from the previous holdings with empty values; switching a plain entry to holdings writes parts from them; `clear_entry_holdings` leaves the parts; each screen-level refusal (no security, duplicate security, empty value, negative units, a liability account).

### Step 6: account screen (core)

- `accounts.rs`: `HoldingRow`, `EntryRow.holdings` (ordered by security name; class from `class_label`; kind label), `AccountDetail.classification_note`.
- Tests: an account with two entries (one with holdings) shows holdings on the right entry with class labels and the values as `Amount`; deleting the entry removes its holdings (core already does; assert the screen read afterwards); an account with no holdings has empty lists and the note for rule 3 or 4.

### Step 7: Tauri commands and bindings

- `holdings_preview`, `clear_entry_holdings`; existing commands carry the new fields. Regenerate the bindings.

### Step 8: UI for part B

- `app/src/lib/HoldingsEditor.svelte`: the table from the spec (security choice with New security… in place, value with the currency beside it, units, Remove, + Add holding). It takes the rows, the choices, a function to create a security, a mode (`entry` or `update`, for small text differences) and callbacks. No arithmetic. New-security creation calls `save_security` and selects the result.
- `EntryForm.svelte`: the mode link and in-place confirmation, the `HoldingsEditor`, the live "Balance: …" line from `holdings_preview` (called on each change, debounced lightly, ignoring stale answers), Stop tracking holdings with its in-place confirmation, and the error placement.
- `AccountDetail.svelte`: the Holdings (N) disclosure per entry (newest open), the Asset class line.
- Tests: the editor adds and removes rows and disables Remove on the last; New security… creates and selects; the form switches modes with confirmation, sends no parts in holdings mode, shows the preview, and shows core errors beside the row; the account screen shows holdings and opens only the newest; Stop tracking calls the command. Playwright: from an account screen enter an entry as holdings, see it listed, edit it, stop tracking.
- Part B docs: tick criteria, ARCHITECTURE if routes or screens changed.

## Part C: holdings in Update all

### Step 9: holdings rows (core)

- `update_all.rs`: new fields on `UpdateRow` (`holdings_mode`, `can_enter_holdings`, `holdings`), `RowInput` (`holdings`, `statement_total`, `use_holdings`), `RowHolding`, `HoldingCheck`, `RowTotal`, `StatementCheck`, as in the spec. `update_all_screen` builds a holdings row when the latest entry on or before the date has live holdings; `start.holdings` carries each last value and unit; `start.parts` is empty then.
- `check_update_row` for a holdings row: per-holding `changed` and difference text in the holding's own currency (same wording as parts, `+250.00 USD`), errors with fields relative to the row (`holdings`, `holdings.N.value`, `holdings.N.security`), `changed` including added and removed holdings; `RowTotal` using `Money` addition and the row's rate (only CAD and USD convert, as the rest of Update all does); `StatementCheck` comparing the typed total (parsed like any amount, separators stripped) with the total in the account's currency, with the 0.01 tolerance, `needs_rate` when a conversion is needed and no rate is available, and `none` when the field is empty or doesn't read (an unreadable total adds an error on `statement_total` that does not block Save).
- Reuse the rate-use rule that already decides whether a row "uses the rate", extended to holdings in the other of CAD and USD.

### Step 10: saving, undo and the copy paths (core)

- `save_update_row` for a holdings row: build the core `Entry` with holdings and no parts, save with the same-day matching as parts (spec 010), keep the same-day entry's ID, notes and check-in; the typed rate rule is unchanged. `RowUndo.previous` is an `EntryInput` with holdings.
- `undo_update_row`: when `previous` is none, delete the entry (its holdings with it); when `previous` has holdings, save it as a holdings entry (values and units restored, any holding the save added removed, any it removed restored); when `previous` has none but the entry now has holdings, delete each live holding then save `previous`'s parts, all in one write.
- Enter holdings: a plain row with `use_holdings` true and an empty `holdings` list is not savable (error "Add at least one holding."); with holdings, `save_update_row` writes a holdings entry, and the next `update_all_screen` returns that account as a holdings row.
- Tests with hand-worked numbers: a holdings row changing one value and adding one holding saves one entry with the right parts; removing a holding deletes it from a same-day entry; the total with and without a rate; the statement check for matches (difference 0.004), short, over, needs-rate and unreadable; Undo for each of the three cases above, including the row's later `update_all_screen` read; Balance unchanged and `mark_unchanged` copy holdings and the returned row is a holdings row; the row of an account whose latest entry has no holdings is a plain row with `can_enter_holdings` true; the net worth summary is the same whether an account's balance came from parts or from the same holdings.

### Step 11: UI for part C

- `UpdateAll.svelte`: render a holdings row with `HoldingsEditor` (mode `update`: each line shows its last value beside the field, the changed colour and difference come from `HoldingCheck`), the Total line and the Statement total field with its message from `StatementCheck`, **Enter holdings** on a plain row that offers it. The existing `check_update_row` call, stale-answer guard, fetch-running Save disabling, Saved/Undo states and the date-change prompt apply to holdings rows unchanged (typed holdings count as unsaved changes; add the typed statement total to the "unsaved" test only if something else in the row changed, since the statement total alone is not a change).
- `Mark the rest unchanged`'s `skip` list uses the same unsaved test, so no change is needed there beyond checking it with a holdings row in a test.
- Tests: component tests for a holdings row (starting values, difference display, add, remove, total with and without rate, each statement message, Save payload has holdings and no parts, Saved and Undo, Enter holdings, Balance unchanged shown on a stale holdings row); a Playwright flow with the fakes: enter holdings for an account on the account screen, open Update all, change a value, type a differing statement total and see "short", correct it and see "Matches", Save, Undo.

### Step 12: docs

- Spec 019: status Done when part C merges; tick the criteria; specs index row.
- `docs/DECISIONS.md`: the spec's decisions as one row (and one for the three-part build, noting AGENTS.md's "split into smaller specs" is met by splitting the build into three PRs that each stand on their own, with one spec).
- `docs/ARCHITECTURE.md`: the new routes, components and `screens` modules. `docs/NEXT_STEPS.md` and `docs/PHASE_2_PLAN.md`: step 3 done. `docs/BACKLOG.md` #34 is added by the spec's PR.
- The part C PR description lists the owner's manual check from spec 019 and says the agent can walk the owner through it, and that the one-off account merge (spec 018's manual check) comes after it.
- No lesson: lessons are paused.

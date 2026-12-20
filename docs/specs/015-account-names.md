# 015: Account names, institutions and last 4 digits

Status: Ready
Phase: 1
Depends on: [006 spreadsheet import](006-spreadsheet-import.md), [007 accounts screens](007-accounts-screens.md), [010 Update all and Record snapshot](010-update-all.md)
Last updated: 2026-12-20

Build plan: [015-account-names-plan.md](015-account-names-plan.md).

## Goal

Make every account easy to tell apart wherever it is listed, and make imported names consistent:

1. Update all and Record snapshot show each account's last 4 digits (backlog #16).
2. Account names leave out the institution; the institution always shows beside the name instead (backlog #18).
3. Fixing an imported account's name or type, such as an account imported as a second chequing account that is really a savings account, is a safe edit of the import map that keeps the account and its history (backlog #17).

## Background

- `accounts.number_hint` already holds the last 4 digits ([spec 001](001-data-model.md)); the account form edits it and the accounts list and account screen show "ending 1234" ([spec 007](007-accounts-screens.md)). Update all's rows (`UpdateRow`) and Record snapshot's stale list (`StaleAccount`) don't carry it ([spec 010](010-update-all.md)).
- The institution is its own field. Update all, Record snapshot's list, the accounts list (in its type-then-institution and institution-then-type groupings, as subheadings) and `newt accounts` already show it. The accounts list grouped by account group, and the account screen's title, don't.
- The import ([spec 006](006-spreadsheet-import.md)) finds an existing account by name alone. Renaming an account in the map therefore creates a new account, and the removal pass then deletes the old account's imported entries (and the old account, if nothing else is left on it). Entries saved in the app since the import stay on the old account, so the account is split in two. The map also requires names to be unique, so two "TFSA" accounts at two institutions can't both be called "TFSA".
- `newt import-map` drafts names from the latest spreadsheet spelling. When two accounts clean up to the same name it adds " (2)", " (3)", which is how names like "Chequing 2" arose.
- The owner's map is private and kept outside the repository, so the fixes to the owner's real account names are made in that file, not here (see "What the owner changes").

## Scope

In:
- Last 4 digits on Update all rows and in Record snapshot's list of accounts not updated.
- The institution shown beside the name where it is missing today: the accounts list grouped by account group, and the account screen's title.
- A hint on the account form's Name field.
- Import: accounts identified by name, institution and last 4 digits together; `previous_names` (and `loan_previous_names`) in the map to rename an account without losing it; the removal pass compares accounts by ID.
- `newt import-map` drafts names without the institution, and only adds " (2)" when name, institution and last 4 digits all match.
- `newt import --check` and `newt import` warn about each account whose name still contains its institution.

Out (and where it goes instead):
- Renaming the owner's existing accounts: done by the owner in the private map, or on each account's Edit account form (see "What the owner changes").
- Enforcing the rule in the app: the account form shows a hint and doesn't refuse a name. A user who wants the institution in a name can still have it.
- Showing the full account number: never stored, only the last 4 digits ([spec 001](001-data-model.md), open question 6).

## Design

### Naming rule

An account's name describes the account without its institution: "TFSA", "Chequing", "Savings", "12 Main St.", "Visa Infinite". The institution is its own field and is shown beside the name wherever accounts are listed. Two accounts can share a name; the institution and last 4 digits tell them apart. Recorded in [DECISIONS.md](../DECISIONS.md).

### Last 4 digits on Update all and Record snapshot

- `UpdateRow` gets `number_hint: Option<String>`; `StaleAccount` gets `number_hint: Option<String>`.
- Update all shows the row's name, then, muted, "ending 1234" when there is a hint, then the existing line with institution and tax treatment.
- Record snapshot's list shows "Chequing ending 1234 · Example Bank".

### Institution beside the name

- Accounts list, grouped by account group: the name cell shows the institution, muted, after the name and its "ending 1234": "TFSA ending 1234 · Example Bank". In the other two groupings the institution is already the subheading and isn't repeated.
- Account screen: under the title, a muted line "Example Bank · ending 1234" (either part left out when empty, the line left out when both are).
- Account form: under Name, the hint "Leave out the institution: it has its own field below."

### The import map

Each `[[account]]` gains two optional lists:

```toml
[[account]]
name = "Savings"
institution = "Example Bank"
number_hint = "5678"
previous_names = ["Chequing 2", "Example Bank Chequing 2"]   # names this account had in NeWT
type = "Cash"
currency = "CAD"
rows = ["Example Bank Chequing (5678)"]
loan_name = "12 Main St. mortgage"                          # only for assets with a loan
loan_previous_names = ["Example Bank 12 Main St. mortgage"]
```

`previous_names` are names the account had in NeWT before, not spreadsheet names (those stay in `rows`). They let the import find and rename an existing account.

**Map check.** Accounts in the map, loan accounts included, are unique by name, institution and number hint together (a loan account has its asset's institution and no number hint); two with all three equal are an error naming them. A name can't appear both as an account's `name` and in another account's `previous_names` (an error), and `loan_previous_names` needs `loan_name`.

**Finding an existing account.** For each map account (and loan account), in map order, the import picks the existing live account this way, never giving one existing account to two map accounts:

1. One whose name, institution and number hint all equal the map's.
2. Otherwise, the existing accounts whose name is the map name or one of its previous names. If exactly one is left (not already taken), that one. If more than one, it is an error naming them and asking to add the institution or number hint in the map so they can be told apart.
3. Otherwise a new account is created.

The found account is updated with the map's name, institution, number hint, type and the other fields, as today. So editing a name in the map and adding the old name to `previous_names` renames the account in place, keeping its ID, its entries (imported and app-made), notes and group.

**Removal pass.** The pass that deletes entries on imported check-ins that the new import doesn't produce, and accounts left empty by it, compares accounts by ID (the account each map account was matched to), not by name. A renamed account's entries are therefore kept.

**Groups.** An asset with a loan keeps its existing group (the asset account's `group_id`) when it has one; otherwise a group is found by the asset's name, or created, as today. A renamed asset's group is renamed with it.

### Drafting the map (`newt import-map`)

- The drafted name drops the institution when the cleaned spreadsheet name starts or ends with it, compared ignoring case and as whole words, together with a separator between them (space, "-", ":" or "·"). "Example Bank TFSA" at Example Bank becomes "TFSA"; "TFSA - Example Bank" becomes "TFSA". A name that is only the institution stays as it is.
- Names are made unique by name, institution and number hint together; " (2)" is only added when all three match. Loan names follow, as today.

### Warning about names

`import_workbook` adds a warning for each account (and loan account) whose name contains its institution as whole words, ignoring case: `"Example Bank TFSA" includes its institution "Example Bank"; account names leave it out (spec 015)`. The import still runs. `newt import --check` prints these warnings with the others.

### What the owner changes

These steps are for the owner's private map and database; they are not part of the build.

1. Pull the build, then in the private map, for each account whose name includes its institution: remove the institution from `name` and put the old name in `previous_names`. Do the same for `loan_name` with `loan_previous_names`.
2. For the account imported as a second chequing account that is really a savings account: set `name = "Savings"` (or the name the owner prefers), keep its institution and number hint, and add the old name to `previous_names`. Check its `type` while there, and the other accounts' types.
3. Run `newt import <workbook> -m <map> --check`: it should report no name warnings, and no accounts created or removed.
4. Run the import for real. The accounts are renamed in place; nothing else changes.

An account renamed on its Edit account form instead needs the same new name in the map (with the old one in `previous_names`), or a later import would not find it by step 1 and could only find it by a previous name.

### Decisions made in this spec

1. Names leave out the institution (the owner was offered both; this follows the recommendation and is recorded in DECISIONS). The institution is already a field, so repeating it in the name doubles it on every screen that shows both, and the two drift apart when either changes.
2. The import identifies an account by name, institution and number hint together, because names alone are no longer unique once the institution is left out.
3. Renames go through `previous_names` instead of a stable ID in the map. The map is hand-edited and drafted from the spreadsheet; an ID would mean copying IDs out of the database into the file.
4. The rule is a hint and an import warning, not a refusal, so the app never rejects a name the user typed.

## Acceptance criteria

- [ ] `update_all_screen` rows and `snapshot_check`'s stale accounts carry `number_hint`; Update all and Record snapshot show "ending 1234" (core and component tests).
- [ ] The accounts list grouped by account group shows each account's institution; the account screen shows "Example Bank · ending 1234" under its title; the account form shows the Name hint (component tests).
- [ ] The map check refuses two accounts with the same name, institution and number hint, accepts two with the same name at different institutions, and refuses a name that is also another account's previous name (core tests).
- [ ] Importing a map, then importing again with one account renamed (old name in `previous_names`) keeps that account's ID, its imported entries and an entry saved after the first import, and writes only the rename; with the old name left out of `previous_names` it behaves as before, creating a new account (core tests).
- [ ] Two map accounts named "TFSA" at two institutions import as two accounts, and import again with no changes (core tests).
- [ ] A loan account renamed through `loan_previous_names` keeps its ID and group (core test).
- [ ] `propose_map` drops a leading or trailing institution, keeps a name that is only the institution, and adds " (2)" only when name, institution and number hint all match (unit tests in `map.rs`).
- [ ] The import warns about a name that contains its institution and not about one that merely shares a letter run with it ("Bank" in "Embankment") (core test).
- [ ] Spec 006's map example and text describe `previous_names`, the matching order and the drafting changes; the golden test still passes locally on the owner's data with the current map (or after the owner's map edits).
- [ ] `cargo fmt`, `cargo clippy -- -D warnings`, `cargo test`, `npm run check`, `npm run test` and `npm run test:e2e` pass, and the bindings are current.
- [ ] Manual check (next milestone check): after the owner's map edits, `newt import --check` reports no name warnings and nothing created or removed; the import renames the accounts in place; Update all shows last 4 digits on each row that has them; the savings account shows as such.
- [ ] Docs updated (DECISIONS, specs 006, 007 and 010, BACKLOG #16 to #18, specs index, NEXT_STEPS, PHASE_1_PLAN).

## Open questions

None that need the owner. Backlog #18 recommended names without the institution and the owner didn't object; the owner said not to wait on non-critical choices. If the owner later prefers the institution in every name, only the drafting rule, the warning and the hint change.

## Lesson

How an import keeps a stable identity for rows it doesn't own the IDs of (matching keys, previous names, and why the removal pass must compare IDs, not names). A short section in lesson 6's follow-up or a later lesson.

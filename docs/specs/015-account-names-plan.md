# 015 build plan: account names, institutions and last 4 digits

Build note: a loan account also gets its asset's last 4 digits (`number_hint`), so two loans that share a name and institution stay distinguishable when the import looks accounts up.

How to implement [spec 015](015-account-names.md). The spec is the source of truth for behaviour; this plan says where each piece goes, in the order to build it. One branch, one PR against `main`, squash merged. Paste a short version of this plan into the PR description and link this file. If the build differs from this plan, say how in one line at the top of this file.

Spec 014's build also regenerates the bindings and edits `testing.ts`, so don't build it at the same time as this one; whichever merges second rebases and regenerates. Build this before the "Mark the rest unchanged" addition to spec 010 (its plan is in [010-update-all-plan.md](010-update-all-plan.md)): both add fields to `StaleAccount` and touch `RecordSnapshot.svelte` and `UpdateAll.svelte`, so building them one after the other avoids conflicts.

Before starting, read [AGENTS.md](../../AGENTS.md), spec 015, and spec 006's "The map file" and "How rows become data", then the code this builds on:

- `crates/newt-core/src/import/map.rs`: `MappedAccount`, `ImportMap::check`, `propose_map`, `split_number`, `match_key`, and the unit tests at the bottom.
- `crates/newt-core/src/import/apply.rs`: `import_workbook`, in particular how `existing` (accounts by name) builds the `targets`, the removal pass (`produced`, `names_by_id`, `emptied`, `target_names`), the group step and the "Save the accounts" step.
- `crates/newt-core/tests/import.rs` and its made-up workbook builder.
- `crates/newt-core/src/screens/update_all.rs` (`UpdateRow`, `Context::update_row`) and `screens/snapshot.rs` (`StaleAccount`).
- `app/src/lib/UpdateAll.svelte`, `RecordSnapshot.svelte`, `AccountsList.svelte`, `AccountDetail.svelte`, `AccountForm.svelte`, their tests, and `testing.ts`.

## Build environment notes

- The Rust tests need `app/build/` to exist: run `npm run build` in `app/` once, or create an empty `app/build/index.html`.
- On a Linux container, compiling `newt-app` needs `apt-get update && apt-get install -y libwebkit2gtk-4.1-dev libgtk-3-dev`.
- Playwright in a container: use the preinstalled Chromium (`/opt/pw-browsers/chromium`) instead of running `playwright install`.
- Svelte here is new enough that `{@const}` is deprecated: use `{const x = $derived(...)}`.
- Regenerate the bindings with `cargo test -p newt-app -- --ignored write_bindings` after changing types that cross to the UI.
- The golden test needs the owner's private workbook and map and is skipped in CI; don't try to run it in the cloud.

## Step 1: last 4 digits on the screens (core)

- `screens/update_all.rs`: add `pub number_hint: Option<String>` to `UpdateRow` after `name`, with a doc comment ("Last 4 digits of the account number."), set from `a.account.number_hint` in `Context::update_row`.
- `screens/snapshot.rs`: add `pub number_hint: Option<String>` to `StaleAccount` after `name`, set in `snapshot_check`.
- Tests: in `tests/update_all.rs` and `tests/snapshot.rs`, give one fixture account a hint and assert it on the row and the stale entry.

## Step 2: the map file (core, `import/map.rs`)

- `MappedAccount`: add `#[serde(default, skip_serializing_if = "Vec::is_empty")] pub previous_names: Vec<String>` after `name`, and `pub loan_previous_names: Vec<String>` (same attributes) after `loan_type`. Doc comments: "Names this account had in NeWT before; lets the import find and rename it." Update `propose_map` and every struct literal (tests too) to set them empty.
- `ImportMap::check`:
  - Replace the unique-name check with a unique key check. The key of an account is `(name, institution, number_hint)`; of its loan account, `(loan_name, institution, number_hint)` (the asset's institution and hint). Compare names exactly, institution and hint as `Option<&str>`. Error: `two accounts in the map are named "TFSA" at "Example Bank" with no number hint` (build the message from whichever parts are present).
  - Don't check `previous_names` against other accounts' names: a freed name can be reused, and ambiguity is caught when the import looks accounts up (Step 4).
  - `loan_previous_names` without `loan_name` is an error, as `loan_name` without `loan_type` is.
- `to_toml` needs no change (serde).

## Step 3: drafting (core, `import/map.rs`)

- New private `fn without_institution(name: &str, institution: Option<&str>) -> String`:
  - Split both into words the way `match_key` does (lowercase, split on non-alphanumerics, drop empties), but keep the original text so the returned name keeps its case.
  - If the name's leading words equal all of the institution's words, drop that prefix and any separator characters (whitespace, `-`, `:`, `·`) after it; likewise for trailing words and the separators before them. If nothing is left, return the name unchanged. Implement by walking word boundaries in the original string (for example with `char_indices`) rather than by substring search, so "Bank" never matches inside "Embankment".
- In `propose_map`, after `split_number`, apply `without_institution` with the newest institution (compute the institution before the name).
- The uniqueness loop: key `used` by `(name, institution, number_hint)` instead of the name. Loan names follow the asset as today; with the loan keyed by the asset's institution and hint, two assets that stay "12 Main" because their hints differ get loans with distinct keys.
- Unit tests: "Example Bank TFSA" → "TFSA"; "TFSA - Example Bank" → "TFSA"; "Example Bank" → "Example Bank"; "Embankment Savings" at "Bank" unchanged; two accounts that clean to "Chequing" at two institutions both stay "Chequing"; two at the same institution with hints "1234" and "5678" both stay "Chequing"; two at the same institution with no hints get "Chequing" and "Chequing (2)". `accounts_that_clean_to_one_name_get_unique_loan_names` ("12 Main (1111)" and "12 Main (2222)", no institution) now keeps both names "12 Main" with hints 1111 and 2222 and both loans "12 Main mortgage"; update its expectations and assert that `map.check()` passes on the result.

## Step 4: finding existing accounts (core, `import/apply.rs`)

- Replace `existing: HashMap<String, Account>` with `existing: Vec<Account>` and a `taken: HashSet<AccountId>`.
- Matching is two passes over every map account and loan, before the target loop builds anything (spec 015, "Finding an existing account"). Build a list of wanted keys: for each map account `(name, institution, number_hint, previous_names)`, and for its loan `(loan_name, institution, number_hint, loan_previous_names)`. Pass 1: for each wanted key, the existing account with exactly that name, institution and hint, if not taken. Pass 2: for each still unmatched, in map order, the untaken existing accounts whose name equals the wanted name and whose institution equals it or either is `None`, plus those whose name is in its previous names whatever their institution; one → it, several → `Error::Import` listing them as `"TFSA" (Example Bank, ending 1234)`, none → new. Store the result per map account and per loan (for example `Vec<Option<Account>>` twice) and mark each found ID as taken.
- In the target loop, take the match found for the account and for its loan instead of looking them up by name. Then set the name explicitly (`account.name = mapped.name.clone()`, `loan.name = loan_name.clone()`), since a found account may have had a previous name.
- Add `existed: bool` to `Target` (true when found), and in "Save the accounts" use `if target.existed { update_account } else { create_account }` in place of `existing.contains_key(&target.account.name)`.

## Step 5: the removal pass by ID (core, `import/apply.rs`)

- `produced` becomes `HashSet<(AccountId, NaiveDate)>`, filled with `targets[t].account.id`. `Account::new` gives a new account its ID at construction, so new targets have IDs too; check this.
- The `keep` test becomes `produced.contains(&(entry.account_id, entry.date))`.
- `target_names` becomes `target_ids: HashSet<AccountId>`; an emptied account is deleted only when its ID isn't a target's. Keep `names_by_id` only for the warning text.

## Step 6: groups (core, `import/apply.rs`)

In the group step, use the asset's `group_id` when it is `Some` and that group is live (look it up in `groups` by ID; turn `groups` into a list or a map by ID). Rename it to the asset's new name with `update_group` only when its current name equals the asset's name before this import (the existing account's old name) and differs from the new one; a group the user named stays. Otherwise reuse a live group with the asset's name that no other asset in this import has used (track used group IDs), or create one, so two assets that share a name get two groups.

## Step 7: the naming warning (core, `import/apply.rs`)

After the targets are built, for each target with an institution, push the spec's warning when the name contains the institution's words as a consecutive run of whole words (reuse the word splitting from Step 3; make the helper `pub(crate)` in `map.rs`). Warn once per account per import.

## Step 8: core tests (`crates/newt-core/tests/import.rs`)

Use the made-up workbook builder already there. One test each, with made-up names ("Example Bank", "Other Bank"):

1. Rename through `previous_names`: import; save an extra entry on the account through the write path (dated after the last snapshot); edit the map (new name, old one in `previous_names`); import again. Same account ID, all its imported entries and the extra entry still there, the report shows 0 created and 0 removed, and the `changes` rows written are only the account's `name` change.
2. Without `previous_names`: the same rename creates a new account, and the old one keeps the extra entry (today's behaviour, now documented).
3. Two "TFSA" accounts at two institutions: both import; a second import writes nothing.
4. Ambiguous previous name: two existing accounts both named "TFSA" and a map account named "Savings" with `previous_names = ["TFSA"]` and an institution matching neither exactly: error naming both, nothing written.
5. Loan rename through `loan_previous_names`: the loan keeps its ID and both stay in the same group, which is renamed when the asset is renamed; a group the user renamed in the app first (to "Home") keeps its name.
6. Map check errors: duplicate key; `loan_previous_names` without `loan_name`. Reusing a freed name passes: account A renamed "Savings" to "HISA" with "Savings" in its previous names, and account B renamed "Old Savings" to "Savings".
6a. Exact matches first: two existing "TFSA" accounts at Example Bank (hint 1111) and Other Bank; the map's first account is "TFSA" at Example Bank with hint 2222 (changed), the second "TFSA" at Other Bank. The second keeps its account; the first finds the Example Bank one by the fallback. A third map account "TFSA" at a new institution creates a new account.
7. Warning: an account named "Example Bank TFSA" at "Example Bank" gets the warning; "Embankment" at "Bank" doesn't.

## Step 9: the UI

- Run the bindings regeneration; `UpdateRow` and `StaleAccount` gain `number_hint`, so add it to every fixture (`testing.ts`, `app/tests/update-all.spec.ts`'s `row()`, the dashboard and snapshot fakes). `npm run check` finds any missed.
- `UpdateAll.svelte`: in the `.nm` div, after `{account.name}`, `{#if account.number_hint}<span class="muted"> ending {account.number_hint}</span>{/if}`, matching `AccountsList.svelte`.
- `RecordSnapshot.svelte`: the same after each stale account's name, before the institution.
- `AccountsList.svelte`: when `grouping === 'group'`, after the "ending" span, `{#if a.institution}<span class="muted"> · {a.institution}</span>{/if}`. Check the list's row type carries `institution`; if not, add `institution: Option<String>` to the core's accounts-list row in `screens/accounts.rs` (it is already on the account) and regenerate the bindings.
- `AccountDetail.svelte`: under `<h1>`, a `<p class="muted">` with `[detail.institution, detail.number_hint && `ending ${detail.number_hint}`].filter(Boolean).join(' · ')`, left out when empty. Keep the existing details list as it is.
- `AccountForm.svelte`: under the Name input, `<span class="hint muted">Leave out the institution: it has its own field below.</span>` (reuse an existing hint class if the form has one).

## Step 10: UI tests

- `UpdateAll.test.ts`: a row with a hint shows "ending 1234"; one without shows no "ending".
- `RecordSnapshot.test.ts`: a stale account with a hint shows it.
- `AccountsList.test.ts`: grouped by account group, a row shows its institution; grouped by type then institution, it doesn't repeat it in the row.
- `AccountDetail.test.ts`: the line under the title, and no line when both are empty.
- `AccountForm.test.ts`: the hint shows.

## Step 11: docs in the same PR

- Spec 015: tick the acceptance criteria as they pass; Status "Done (manual check at the milestone M4 check)".
- Spec 006: in "The map file", add `previous_names` and `loan_previous_names` to the example and a paragraph on the matching order and that accounts are unique by name, institution and number hint; in the drafting bullets, the institution rule and the new uniqueness key; under "Importing again changes nothing", that accounts are found as spec 015 describes; mention the naming warning. Add "Changed by spec 015" to its status line's history if it keeps one.
- Spec 007: the accounts list grouped by account group shows the institution; the account screen's line under the title; the form hint.
- Spec 010: `UpdateRow` and `StaleAccount` carry `number_hint`, shown as "ending 1234".
- Spec 001: `accounts.name`'s example becomes "TFSA" and its note says names leave out the institution (spec 015).
- `docs/BACKLOG.md`: #16, #17 and #18 status "Done" pointing to spec 015 (#17's data fix is the owner's map edit).
- `docs/specs/README.md`, `docs/NEXT_STEPS.md`, `docs/PHASE_1_PLAN.md`: 015 built.

## Checks before opening the PR

`cargo fmt --all`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace` (which also checks the bindings are current), and from `app/`: `npm run check`, `npm run test`, `npm run test:e2e`.

## Manual check

As in spec 015's acceptance criteria, done by the owner at the milestone M4 check, after editing the private map as "What the owner changes" describes.

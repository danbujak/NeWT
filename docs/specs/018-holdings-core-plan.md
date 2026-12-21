# 018 build plan: holdings core

How to implement [spec 018](018-holdings-core.md). The spec is the source of truth for behaviour, and [spec 017](017-holdings-model.md) for the model and its rules; this plan says where each piece goes, in the order to build it. One branch, one PR against `main`, squash merged. Paste a short version of this plan into the PR description and link this file.

Before starting, read [AGENTS.md](../../AGENTS.md), spec 017 and spec 018 in full. Then read the code this builds on:

- `crates/newt-core/src/db.rs`: `Db::open` (migrations, then `seed_lists` when empty), `MIGRATIONS`, `Writer::insert_row`, `update_row`, `soft_delete_row`.
- `crates/newt-core/src/store.rs`: the `*_columns` helpers, `check_parts`, `save_entry` (how parts are matched by kind and currency), `not_in_use`, `unique_name`, the `Queries` trait, `load_entries`.
- `crates/newt-core/src/model.rs`, `ids.rs` (`id_type!`), `seed.rs`, `money.rs`.
- `crates/newt-core/src/calc.rs`: `Ledger::load`, `net_worth`, `Line`, `rounded`, `FxTable::rate_for`.
- `crates/newt-core/src/rename.rs` and `crates/newt-cli/src/main.rs` (`rename_accounts`, `restore`), `crates/newt-cli/tests/cli.rs`.
- `crates/newt-core/src/backup.rs` (`write_backup`, `free_name`, `backup_folder`), `export.rs` (`TABLES`), `import/apply.rs` (`import_workbook`).
- `crates/newt-core/src/screens/update_all.rs` (`unchanged_copy`).
- Tests: `crates/newt-core/tests/storage.rs`, `calculations.rs`, `update_all.rs`, `support/`.

## Build environment notes

- The Rust tests need `app/build/` to exist: run `npm run build` in `app/` once, or create an empty `app/build/index.html`.
- On a Linux container, compiling `newt-app` needs `apt-get update && apt-get install -y libwebkit2gtk-4.1-dev libgtk-3-dev`. To save time while building, run `cargo test -p newt-core` and `cargo test -p newt-cli`; run the whole workspace before pushing.
- This PR changes no Tauri command. If `Account`, `AccountType` or `Entry` reach a screen struct that `specta` exports, the bindings test fails: regenerate with `cargo test -p newt-app -- --ignored write_bindings` and commit `app/src/lib/bindings.ts`. Don't add the new fields to any screen struct in this PR.
- Every test uses made-up data ("Example Broker", "EXA", round numbers). Never a real account or institution name.

## Step 1: migration 0003

- Add `crates/newt-core/migrations/0003_holdings.sql` and register it in `MIGRATIONS` in `db.rs`; bump `SCHEMA_VERSION` to 3.
- Tables and indexes exactly as spec 018, "Migration and starting rows", in the style of `0001_initial.sql` (`STRICT`, `TEXT` IDs, `deleted_at TEXT`, partial unique indexes `WHERE deleted_at IS NULL`).
- `ALTER TABLE account_types ADD COLUMN default_asset_class_id TEXT REFERENCES asset_classes(id);` `ALTER TABLE accounts ADD COLUMN asset_class_id TEXT REFERENCES asset_classes(id);` `ALTER TABLE accounts ADD COLUMN classify_by_holdings INTEGER NOT NULL DEFAULT 1 CHECK (classify_by_holdings IN (0, 1));`
- `CHECK (kind IN ('currency','cash_like','invested'))` on `securities`.
- Test (`tests/storage.rs`): a database opened fresh has schema version 3; a phase 1 database fixture (build it in the test by applying only migrations 1 and 2 through a test helper, or keep a small SQL fixture under `tests/data/` made of made-up rows) opens, migrates, and its accounts, entries, parts and `changes` are unchanged.

## Step 2: IDs and types

- `ids.rs`: `id_type!` for `AssetClassId`, `SecurityId`, `HoldingId`, `TargetSetId`, `TargetLineId`.
- `model.rs`: `SecurityKind` (with `as_str`, `parse`, `part_kind`), `AssetClass`, `Security`, `Holding`, `Share` (`new` returns `Error::Invalid` outside 0..=1; `value()`), `TargetSet`, `TargetLine`; new fields on `Account`, `AccountType`, `Entry` as in spec 018, "Types". Put constructors (`AssetClass::new`, `Security::new`, `Holding::new`) next to the existing ones.
- Fix every struct literal of `Account`, `AccountType` and `Entry` across the workspace (`grep -rn "Entry {" crates/`), adding `holdings: Vec::new()` and the account defaults. No behaviour change yet.
- Unit tests: `Share::new` refuses `-0.01` and `1.01`, accepts `0` and `1`; `SecurityKind` round-trips.

## Step 3: reads

- `store.rs`: `asset_class_columns`, `security_columns`, `holding_columns`, `target_set_columns`, `target_line_columns`; extend `account_columns`, `account_type_columns`, `read_account`, `read_account_type`.
- `Queries`: `asset_classes`, `asset_class`, `securities`, `security`, `currency_security`, `target_sets`, `target_set_in_force`, `has_any_holding_row` (live or deleted), plus `has_ever_had_asset_class`.
- `load_entries`: load live `entry_holdings` for the entries read, ordered by security name then ID, into `Entry::holdings`.

## Step 4: writes for classes, securities and target sets

- `Writer::create_asset_class`, `update_asset_class`, `delete_asset_class`: rule 1 (parent is live and top level; a class with live children can't take a parent; `unique_name`), the move rules from spec 017 ("A class can't be moved ... while a live target line uses it"), and rule 7 via `not_in_use` against `securities`, `accounts`, `account_types`, `allocation_target_lines`, and live children.
- `create_security`, `update_security`, `delete_security`: rule 2; kind and currency locked while a live holding uses it; class must be live; rule 7 against `entry_holdings`.
- `pub(crate) fn ensure_currency_security(&mut self, currency) -> Result<SecurityId>`: returns the live one, or creates "`CODE` cash" under the live top-level class named Cash, or refuses (spec 018 wording).
- `save_target_set`, `delete_target_set`: rule 6 (top-level live lines sum to exactly 1; children's lines need their parent's line and sum to exactly 1; one live set per date). Lines matched by class like parts.
- `update_account` and `update_account_type`: write and validate the new columns (class must be live).
- Tests in a new `tests/holdings.rs`, one per rule, each asserting the error and that `changes` didn't grow.

## Step 5: seeding

- `seed.rs`: `STARTING_ASSET_CLASSES` (spec 017's table, in order) and `STARTING_TYPE_CLASSES` (type name → class name). `seed_lists` writes the classes and sets the starting types' defaults (create the types with the class IDs set).
- `pub(crate) fn seed_holdings(w)` for an existing database: classes, type defaults by name (ignoring case, live types only, only where `default_asset_class_id` is empty), and `ensure_currency_security` for each distinct currency of live parts.
- `Db::open`: after migrations, if the database wasn't empty (so `seed_lists` didn't run) and `!has_ever_had_asset_class()`, run `db.write(seed_holdings)`.
- Tests: fresh database has the classes and defaults; phase 1 fixture gets classes, defaults and a currency security per currency used, all with `changes` rows; reopening writes nothing; a database whose classes were all deleted isn't reseeded.

## Step 6: entries with holdings

- `store.rs`: `fn parts_from_holdings(&self, holdings: &[Holding]) -> Result<Vec<EntryPart>>` (group by kind and currency, exact sums, sorted for stable output).
- `save_entry`, following spec 018, "Saving an entry with holdings": validate holdings (rules 3, 4, duplicate security); work out parts; refuse a non-empty `e.parts` that differs; refuse empty holdings when the stored entry has live holdings; then save parts as today and holdings matched by `security_id` (update / insert / soft delete). Reuse the existing parts loop by passing the derived parts into it.
- `delete_holding(id)`: soft delete it; if others remain, rewrite parts from them via the same code path; otherwise leave parts.
- `delete_entry`: soft delete its holdings first.
- `screens/update_all.rs` `unchanged_copy`: when `latest.holdings` is not empty, copy them with `HoldingId::new()` and leave `parts` empty.
- Tests: the "brokerage account with holdings" and "money market fund" examples (parts and their amounts); editing one holding's value updates one holding row and one part row in `changes`; removing a holding from the list soft deletes it and its part if its group is gone; `delete_holding` of the last one keeps the parts; a liability entry with holdings is refused; a negative cash holding is accepted; a negative quantity refused; a quantity on a currency holding refused; Balance unchanged and Mark the rest unchanged copy holdings (extend `tests/update_all.rs`).

## Step 7: allocation

- `calc.rs`: load classes, securities (by ID), and account classes into `Ledger` in `Ledger::load` (and keep `with_unsaved` working: it only adds entries).
- Types from spec 018, "Allocation", plus `AllocationClass`. `Ledger::allocation(date, currency)`:
  1. `let v = self.net_worth(date, currency)?;`
  2. For each `Line`, find its entry (by `entry_id`) and account; decide the class(es) by spec 017's four rules. For a holdings split, collect the entry's holdings whose `security.kind.part_kind() == line.kind` and currency equals `line.amount.currency`; value each as `rounded(h.value * line.ownership * line.fx.rate)` signed like `line.net`; put `line.net - sum(pieces)` onto the last piece.
  3. Sum into a `BTreeMap<AllocationClass, Decimal>`, then build rows: top-level amount = its own (`NotSplit`) + children; shares as spec 017.
- `pub fn compare_with_targets(...)` and `TargetComparison { lines: Vec<TargetRow> }` with `TargetRow { class, level, target_share, actual_share, target_amount, to_move }` (`Option`s as spec 018).
- Tests in `tests/allocation.rs`: every 017 worked example that involves allocation, with exact numbers; "adds up to net worth" over several dates and currencies; cancelling holdings (cash −1,000 beside a 5,000 fund); a three-holding split at an FX rate that forces a rounding remainder; classify_by_holdings = false; rule 4's Unclassified; a missing rate returns `MissingFxRates`; targets in force (latest on or before; none before the first; deleted set ignored).

## Step 8: merge

- New `crates/newt-core/src/merge.rs`, `pub mod merge;` in `lib.rs`. `merge_accounts(w, source, target) -> Result<MergeReport>` following spec 017's steps and spec 018's settled details:
  1. Load both accounts and their entries; check category, holdings, source book value, closed dates.
  2. Merge dates (sorted set). For each: latest target entry ≤ date and latest source entry ≤ date (none on or after source `closed_on`); check ownership; sum parts by (kind, currency), skipping zero source parts; the target's book value kept as is (note in the report when it has one); notes and check-in as spec 018.
  3. `let before = snapshot_totals(&Ledger::load(w)?, &dates)` before any write (net worth and totals by part kind in the target's currency and CAD, skipping a date whose valuation is missing a rate).
  4. `save_entry` for each target entry; soft delete the source's entries (`delete_entry`) and account (via a `pub(crate)` soft delete that skips the "in use" check, since its entries are going too); move annotations (`update_annotation` with the target's ID); append notes; group; `set_setting("accounts_merged", "true")`.
  5. `let after = snapshot_totals(&Ledger::load(w)?, &dates)`; if `after != before`, return `Error::Invalid { field: "merge", message: "the merge would change net worth on <date>; nothing was saved" }`.
- Tests in `tests/merge.rs`: spec 017's "Merging a cash account" example exactly; a target with book values (kept unchanged; the report notes it); source closed part way; source starting before the target (ownership taken from source); each refusal (category, ownership, holdings, source book value, target closed) writes nothing; annotations and notes moved; the setting is written.

## Step 9: import guard and export

- `import/apply.rs` `import_workbook`: at the start, refuse when `w.has_any_holding_row()?` or `w.setting("accounts_merged")?.is_some()` with spec 018's message. Test in `tests/import.rs`.
- `export.rs` `TABLES`: add the five tables (after `entry_parts`, before the change log if ordering matters for CSV names). Extend `tests/export.rs` to check they're present.

## Step 10: CLI

In `crates/newt-cli/src/main.rs`, new subcommands with `--db` like the others: `asset-classes`, `securities`, `holdings --account <name> [--institution <i>] [--as-of <date>]`, `allocation [--as-of <date>] [--currency CAD|USD] [--targets]`, `targets`, `merge-accounts --from <name> --into <name> [--from-institution] [--into-institution] [--dry-run]`. Find accounts by name the way `rename.rs` does (move that lookup to a shared `pub fn find_account(q, name, institution, number_hint)` in the core if it isn't already). Output format as spec 018's examples; amounts with thousands separators as the existing commands do.

`merge-accounts` without `--dry-run`: `backup::write_backup(&db, &free_name(backup_folder(&db)?, "before-merge", now))` first, print its path, then `db.write(|w| merge_accounts(w, s, t))`, print the report. `--dry-run`: run inside `db.write` and return a sentinel error after capturing the report, print it, exit 0.

Tests in `crates/newt-cli/tests/cli.rs`: each command on an empty database and on a small made-up database built through the core (add a test helper that writes classes, a security, an entry with holdings); `merge-accounts --dry-run` leaves the database file unchanged (compare `changes` count); a real run writes the backup file and the merged entries.

## Step 11: docs

- Spec 018: status Done when merged, tick the criteria; `docs/specs/README.md` index row for 018 (already added, update its status).
- `docs/DECISIONS.md`: the spec's decisions are already logged; add a row only for a choice made while building.
- `docs/ARCHITECTURE.md`: the new tables and `merge` module. `README.md` and `AGENTS.md` CLI tables: the new commands. `docs/NEXT_STEPS.md` and `docs/PHASE_2_PLAN.md`: step 2 done.
- The PR description lists the owner's manual check from spec 018 and says the agent can run it on the owner's Mac.

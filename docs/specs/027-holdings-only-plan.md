# 027 build plan: Holdings as the only balance record

Spec: [027](027-holdings-only-balances.md). Build after spec 026 part B (it changes `EntryForm.svelte` and removes Update all) and spec 023 have merged, so this starts from a form and a Tauri command set that are not moving. Three PRs, one at a time (all touch `bindings.ts` or the same core files). Review each with the Opus reviewer; no lesson.

## PR A: schema, general securities, conversion (core only)

1. **Migration `0004_general_securities.sql`.** Rebuild `securities` (STRICT tables can't drop NOT NULL in place) with `kind` accepting `other`, a `general` column and nullable `asset_class_id`; keep every index. Add a partial unique index on (`kind`, `currency`) where `general = 1` and live. Leave `entry_parts` alone.
2. **Types.** `SecurityKind::Other` (`part_kind()` gives `PartKind::Other`); `Security.general: bool` and `asset_class_id: Option<_>` (required unless general); a `GeneralSecurity` helper `ensure_general(kind, currency)` in `holdings.rs` creating it in the caller's write. Rules from the spec as errors with tests (mixing, duplicates, edit/delete of a general security, real holding on a liability).
3. **Store.** `save_entry` writes only `entry_holdings`; `Entry` keeps `holdings` and gets a derived `lines()` (group by part kind and currency, exact sum) instead of `parts`. Delete `part_columns` and the entry_parts branches (`store.rs` ~550 to 620 and the read at ~1392). For this PR keep a read-only `Entry::parts()` built from `lines()` so callers outside the core's inner modules compile unchanged.
4. **Calc.** Build valuation lines from `entry.lines()`; classification per the spec's rules (class `NULL` follows the account, then the currency security for cash). No result changes; the existing calc and allocation tests must pass untouched.
5. **Conversion** in a new `crates/newt-core/src/convert.rs`, called from `Db::open` after migrations when live `entry_parts` exist: safety backup (reuse `backup.rs`), one `Db::write` transaction, then the proof (valuation lines, net worth, totals by kind, allocation and missing rates on every entry, check-in and snapshot date, exact decimals), roll back and return a clear error on any difference. Unit-test every shape in the spec, plus a forced mismatch that rolls back and a backup that can't be written.
6. **Seed and sample** write general holdings (`seed.rs` ~125 no longer reads `entry_parts`; `sample.rs`). **Import** (`import/apply.rs`) writes balance entries; golden test unchanged.
7. **Merge, export.** `merge.rs` adds general holdings by kind and currency; `export.rs` drops `entry_parts` from `TABLES`, groups holdings for the `balances` CSV with the same columns, and adds `format_version`. Update the tests in `tests/` that build entries from parts (`tests/support/full.rs`, `merge.rs`, `backup.rs`, `update_all.rs`, `snapshot.rs`, `holdings.rs`) to use the same helper.
8. **Tests for old backups:** a checked-in tiny made-up phase 1 backup fixture restored through `restore` and converted.
9. **Docs.** Spec 027 status In progress; DECISIONS row; ARCHITECTURE; specs 001, 017, 018 and 008 where they describe parts.

## PR B: screens use balances, not parts

1. Core screens: replace `PartInput` and the parts half of `EntryForm`/`EntryInput` in `screens/entries.rs` with a balance list (kind, currency, amount, general security name) and a mode (`balance` or `holdings`); `save_entry` handles the replace-on-switch; `accounts.rs`, `inline_balance.rs`, `snapshot.rs`, `dashboard.rs` and `update_all.rs` (if still present) read balances through `lines()`. Remove the temporary `Entry::parts()`.
2. Tauri commands follow; regenerate `app/src/lib/bindings.ts` (`cargo test -p newt-app -- --ignored write_bindings`).
3. Securities screen hides general securities.
4. Core tests: every worked example from 017 again through the new path; switching a balance entry to holdings and back; liability accepts only a balance.

## PR C: the entry form

1. `EntryForm.svelte`: radio for **One balance** and **Holdings** (liabilities: One balance only); a legacy entry with several general holdings opens as an editable list with no add button, and choosing Holdings replaces it with a notice. Remove "Add part" and the old parts wording on `AccountDetail.svelte`.
2. `EntryForm.test.ts` and a Playwright flow: enter one balance, switch to holdings (with the replace notice), edit a legacy two-balance entry, liability form.
3. Docs: spec 019 (entry form), 007, 026 (form text), REQUIREMENTS line about parts, spec 027 Done, README index.

## Before PR A runs on the owner's real database

The owner has seen and approved the plan. The conversion makes its own safety backup and refuses to keep itself if the proof fails, but the first run on his data is done with him looking at the proof summary (net worth on every snapshot date before and after).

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

## PR B: screens use balances, not parts (built)

PR A differs from steps 2 to 4 above, and this PR follows the code as built. `Entry.parts` is still a field, worked out on load from whichever holdings the entry has; there is no `Entry::lines()`, no temporary `Entry::parts()` and no `Security.general` (general securities are left out of every securities read). The core's in-memory `Entry.parts` and `EntryPart` keep their names: renaming them would touch calculations, merge, import and export without changing anything they do. What changed is the contract between the core and the screens:

1. `EntryInput.parts` is `balances: Vec<BalanceInput>` (kind, currency, amount; no name, since the form labels a balance from its kind and currency). `EntryForm.default_parts` is `default_balances`, `mode` is `balance` or `holdings`, `HoldingsPreview.parts` is `balances`, and `EntryRow.parts` is `balances: Vec<BalanceRow>`. Errors name `balances` and `balances.N.amount`.
2. `save_entry` (screens) replaces one kind with the other in one write, so balances can be saved over an entry that had holdings. The core's `Writer::save_entry` still refuses that on its own.
3. `accounts.rs`, `history.rs`, `snapshot.rs` and `inline_balance.rs` read the derived `Entry.parts`, so they needed no change in what they work out.
4. The entry form and account screen look and behave as before. PR C changes them.

## PR C: the entry form (built)

The design is in [spec 027, "The entry form"](027-holdings-only-balances.md#the-entry-form). Build it from there.

1. **Core.** `statement_check` returns `total: Option<Amount>` (the holdings' total in the account's currency, also when no statement total is typed; `None` when a rate is missing or a currency can't be converted) and `totals_by_currency: Vec<Amount>` for that case. When any holding is in a currency other than the account's, a difference of up to 0.5% of the statement total is `matches`, with `difference` set and the message naming it; otherwise the difference must be under 0.01, as now. Tests for both sides of each limit. Add to `EntryForm` nothing else: `entry_form_from_update` already gives the last holdings with their values, `save_entry` already switches either way, and Paste holdings already asks only about new and ambiguous lines and returns the statement total.
2. **`EntryForm.svelte`.** A new entry on an account whose latest entry has holdings (from Add entry, or the pencil or Update on the Accounts list) starts with **Manual input** and **JSON input**. Both load `entry_form_from_update`. JSON input then shows `PasteHoldings` (with those holdings as `current`), replaces only the holding rows, and opens the same form. Holdings total and Statement total sit side by side with the explanation and the three colours; the check runs on every change, including an empty statement total. One balance shows one amount field and a small link **Use holdings instead** (assets only). An entry with several balances lists them, editable and removable, with no way to add one. Remove "Add part", the Kind and Currency inputs for a single balance, and the word "parts" on this form and on `AccountDetail.svelte`.
3. **Tests.** `EntryForm.test.ts` and the Playwright flows (`holdings.spec.ts`, `paste.spec.ts`): the two choices, manual and JSON input, each statement colour, one balance, switching each way, an older entry with two balances, a liability.
4. **Docs.** Specs 019, 020, 026 and 007 rewritten where they describe the old form, the REQUIREMENTS line about parts, spec 027 Done, README index.

## Before PR A runs on the owner's real database

The owner has seen and approved the plan. The conversion makes its own safety backup and refuses to keep itself if the proof fails, but the first run on his data is done with him looking at the proof summary (net worth on every snapshot date before and after).

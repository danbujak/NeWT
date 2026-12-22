# 022 build plan: the allocation tab

How to implement [spec 022](022-allocation-tab.md). The spec is the source of truth for behaviour. This is one PR; it is small enough to review in one sitting. Read [AGENTS.md](../../AGENTS.md), specs 017, 018 and 022, then the code this copies: `crates/newt-core/src/screens/dashboard.rs` (currency parsing, missing-rate error, the `dashboard_currency` read and save), `screens/mod.rs` (`Amount`, `ScreenError`), `crates/newt-core/src/calc.rs` (`Allocation`, `AllocationRow`, `ClassAmount`, `AllocationClass`), `app/src/lib/Dashboard.svelte`, `Sidebar.svelte`, `api.ts`, `testing.ts` and `app/tests/fakes.ts`.

Build environment notes are the same as in [019's plan](019-holdings-screens-plan.md): `app/build/` must exist for Rust tests, Linux needs the webkit/gtk packages for `newt-app`, use the preinstalled Chromium for Playwright, regenerate bindings with `cargo test -p newt-app -- --ignored write_bindings`, amounts and shares are strings, made-up data only.

## Steps

1. **Core screen.** Add `screens/allocation.rs` (`mod allocation; pub use allocation::*;` in `screens/mod.rs`) with the types and `allocation_screen` from the spec. Date list: `Ledger`/`db.checkins()` dates up to today, newest first, behind a "Today" entry. Flatten `Allocation::rows`: top line, then children; label `(not split)` rows as the core names them; Unclassified last (the core already orders it). `share_text`: round the exact share times 100 to one decimal with `Decimal::round_dp_with_strategy(1, MidpointAwayFromZero)` and add `%`. Map `MissingFxRates` as the dashboard does; reject a future or malformed date with a field error on `date`.
2. **Core tests** (`crates/newt-core/tests/allocation_screen.rs`): build ledgers from spec 017's worked examples with the test helpers used in `tests/holdings.rs`. Cover: totals add up exactly; children add up to their parent; share rounding (for example 1/3 gives "33.3%"); zero and negative net worth give no shares; a past snapshot differs from today; a class with value only in the past; a future date refused; a missing rate error; the date list order and contents; Unclassified last and `has_unclassified`.
3. **Tauri command and bindings.** `allocation_screen(date, display_currency)` next to `dashboard_screen` in `app/src-tauri/src/lib.rs`, registered in the builder; regenerate `bindings.ts`. Reuse the existing commands that read and save the dashboard currency.
4. **UI.** `Allocation.svelte` and `routes/allocation/+page.svelte`; Sidebar item between Accounts and Update all (`onAllocation` derived like the others, update `Sidebar.test.ts`). The table, share bar, Unclassified hint, empty and error states as in the spec. Ignore stale answers when the date or currency changes quickly (the pattern Update all uses).
5. **UI tests.** Add fakes in `testing.ts` and `app/tests/fakes.ts`. Component tests listed in the acceptance criteria; one Playwright flow.
6. **Docs in the same PR.** Spec 022 status In progress then Done, the specs index row, PHASE_2_PLAN step 5 (link and "built"), ARCHITECTURE (route, screen, command), and BACKLOG: add #39 "Pick any date on the allocation tab" and #40 "Show which accounts make up an asset class". Run the whole workspace tests, clippy and `npm run check` before pushing.

## Review

A fresh Opus reviewer pass on the PR, findings fixed, then squash merge once CI is green.

# Build plan for spec 040: past asset mix

Spec: [040-past-mix.md](040-past-mix.md). Three PRs in order, each leaving the app working, then loading the figures.

## PR 1: store the mix and import it

Nothing visible changes.

- Migration with the next free number (0017 when this was written): table `past_mix`, with a unique index on (`from_date`, `asset_class_id`) for live rows.
- `ids.rs`: `PastMixId`. New `past_mix.rs`: `PastMixPeriod { from, to, shares }`, read, and replace-all through the write path (`changes` rows).
- New `past_mix_import.rs`: parse the TOML, every refusal in the spec, safety backup, following `income_import.rs`.
- `holdings.rs`: deleting an asset class also checks `past_mix`. `export.rs`: add the table and raise `FORMAT_VERSION`.
- `newt-cli import-past-mix`, and its row in the AGENTS.md command table. The dry run's before and after lines come with PR 2; until then it prints the ranges read.
- Tests: round trip, replace and clear, each refusal, class in use, export.

## PR 2: the estimate, on Allocation

- `calc.rs`: `Ledger::load` reads the periods. Add `allocation_with_past_mix(date, currency, today)` beside `allocation`, which stays as it is for today's screens and for the checks in `convert.rs`. It works on the Unclassified sources, so class amounts are sums of sources. `ClassAmount` and `AllocationSource` gain `estimated`.
- `screens/allocation.rs` uses it and marks lines and parts; `Allocation.svelte` shows "≈" and "≈ Estimate"; regenerate `bindings.ts`.
- `newt-cli allocation` marks estimates; the import's dry run prints before and after for each past snapshot date in a range.
- Tests: the two examples, "(not split)" money, debts, rounding remainders, net worth identical on every date, today and uncovered dates unchanged, sources adding up.
- Update specs 022 and ARCHITECTURE.

## PR 3: Charts, Targets and the chat

- `screens/dashboard_charts.rs` (Allocation over time) and `screens/milestones.rs` (passed milestones) use the new call and carry the mark. Recorded milestone figures keep priority.
- `assistant/tools.rs`: the allocation lookup adds `estimated`.
- Tests for each, including a recorded milestone that doesn't change. Update specs 024, 037 and 039 and mark this spec Done.

Check for open work on the Charts screen before starting, and build on top of it.

## Loading the figures (no PR)

After PR 3, on the owner's computer, with NeWT closed:

1. Write the private file from the Portfolio tab, outside the repository, using the cells' unrounded values: one range per half year; each row within stocks as its share of the stocks row, scaled so those rows add up to that row; the combined US and Canada row divided by today's ratio; bonds to Fixed income; the income and speculative rows to their classes under stocks. The first range starts on 1 January 2023; the last ends on the last day of its half year.
2. Run `--dry-run`, and compare a date in each half with the Portfolio tab. Explain any class that differs by more than a few points (usually an account whose class is set).
3. Import (a safety backup is written first) and confirm net worth is unchanged.

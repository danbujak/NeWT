# 005: Net worth calculations and growth metrics

Status: Done
Phase: 1
Depends on: [001 data model](001-data-model.md), [004 core storage](004-core-storage.md), [PHASE_1_PLAN.md](../PHASE_1_PLAN.md)
Last updated: 2026-12-20

## Goal

Compute what the spreadsheet's Summary and History tabs show, from stored entries: net worth as of any date in CAD or USD, totals by category, type, tax treatment, tax class, institution, currency, group, part kind and account, appreciation from book values, and the growth metrics (change since the last check-in, year-over-year change and percentage, average monthly growth since the start, over two years and for the latest period). A missing FX rate is reported, never guessed.

## Background

- The definition of net worth as of a date, the sign rules and the worked examples: [spec 001](001-data-model.md), sections "Signs", "Net worth as of a date" and "Worked examples". This spec builds exactly that.
- The growth metrics come from the spreadsheet's History tab ([SPREADSHEET.md](../SPREADSHEET.md)), which reports average monthly growth since the start, YoY change and %, a 2 year average and the current monthly growth. The spreadsheet counts a month as 30 days.
- Reads go through `Queries` from [spec 004](004-core-storage.md).

## Scope

In:
- `FxTable`: finding the rate for a pair on a date.
- `Ledger`: loads everything once, then computes valuations and history in memory.
- `Valuation`: net worth as of a date, with every line that makes it up, assets, liabilities, rollups, book value and appreciation.
- `HistoryRow` and `Ledger::history` / `Ledger::growth`: net worth and growth metrics at each check-in date.

Out (and where it goes instead):
- `newt-cli networth` on the command line: spec 006.
- Screens and charts: specs 010 and 011, which call these functions through Tauri commands.
- Fetching FX rates: spec 009. This spec only reads stored rates.
- The spreadsheet's History category columns (Asset, Appreciation, Debt, Invest, Cash, Credit): spec 006's golden test builds them from rollups for its comparison report.
- Contributions versus growth (a Should in REQUIREMENTS): later, once contributions are recorded.

## Design

### The code

All of it is in `crates/newt-core/src/calc.rs`. It only reads.

```rust
let ledger = Ledger::load(&db)?;                       // one read of everything
let v = ledger.net_worth(date, Currency::CAD)?;       // Valuation or MissingFxRates
v.net_worth; v.assets(); v.liabilities(); v.appreciation();
v.rollup(RollupBy::AccountType);                       // Vec<(RollupKey, Money)>
let rows = ledger.history(Currency::CAD)?;             // one HistoryRow per check-in date
let latest = ledger.growth(today, Currency::CAD)?;     // the row for the latest check-in on or before today
```

`Ledger::load` reads live accounts, account types, tax treatments, entries, check-ins and FX rates once. Computing a valuation doesn't touch the database again, so a chart of 50 dates costs one read. A `Ledger` is a snapshot: load a new one after writing. `Ledger::entry_dates()` returns every date with a live entry (the dashboard's chart dates, spec 011), and `years_before(date, years)` is public.

### FX rates

`FxTable::rate(date, from, to)` returns an `FxQuote` (the rate, the date of the stored rate used, and whether it was inverted):

1. If `from` and `to` are the same, the rate is 1.
2. Otherwise it takes the latest stored rate on or before `date` for `from → to`, and the latest on or before `date` for `to → from`.
3. Whichever is more recent is used, the opposite pair as `1 / rate`. When both have the same date, `from → to` wins.
4. If neither exists, there is no rate.

Spec 001 says "the latest rate dated on or before D for that pair, or the inverse of the opposite pair". Choosing the more recent of the two (step 3) means an old rate in one direction never beats a newer one in the other.

An inverse rate is a `Decimal` division, exact to 28 significant digits.

### Net worth as of a date

`Ledger::net_worth(date, currency)` follows spec 001:

1. For each live account: if `closed_on` is on or before `date`, skip it. Otherwise take its latest live entry on or before `date`; if there is none, skip it.
2. For each part of that entry: `value = amount × ownership × rate(date, part currency → currency)`. The rate is for the date asked about, not the entry's date.
3. `value` is rounded to 10 decimal places, far below a cent. An inverse rate has 28 significant digits, and without this, totals of such values added in a different order (net worth versus a rollup) could differ in the last digit, and a net worth that should be exactly zero could be a tiny remainder.
4. Each part becomes a `Line` with its account, entry, kind, category, type, tax treatment and class, institution, group, the stored amount, ownership, the rate used, `value`, and `net` (`value` for assets, `−value` for liabilities).
5. `net_worth` is the sum of every line's `net`.

A zero amount (a part or a book value) is zero in any currency, so it needs no rate: when none is stored, it converts with a rate of 1 and no rate date, and its value is 0. This keeps an account with a zero balance in a foreign currency, on a date before any rate for that currency, from failing the whole valuation.

If any part, or any book value, needs a rate that doesn't exist, the result is `Error::MissingFxRates { date, pairs }`, listing every missing `(from, to)` pair once, sorted. No partial total is returned, because a total missing some accounts looks right and isn't.

Accounts with no entry yet, and dates before any entry, count as zero, so net worth before the first entry is zero.

### Rollups

`Valuation::rollup(by)` totals the lines' `net` into buckets, sorted by key, leaving out empty buckets. The totals of any rollup add up to net worth. Liabilities are negative in every rollup except `assets()` and `liabilities()`, which are both positive.

| `RollupBy` | Bucket key | Notes |
| --- | --- | --- |
| `Category` | asset or liability | |
| `AccountType` | account type ID | |
| `TaxTreatment` | tax treatment ID, or none | |
| `TaxClass` | tax free, tax deferred, taxable, or none | |
| `Institution` | institution text, or none | |
| `Currency` | the currency the part is held in | amounts are still in the valuation currency |
| `Group` | group ID, or none | a property and its mortgage net out in their group |
| `PartKind` | cash, invested or other | |
| `Account` | account ID | for per-account charts |

### Appreciation

For each counted asset entry with a `book_value`, a `BookLine` holds your share of the book value and of the entry's value (all its parts), both in the valuation currency. The book value is in the account's main currency and is converted at the same date's rate. Book values are rounded to 10 decimal places like line values. `Valuation::book_value()` and `Valuation::appreciation()` total them; appreciation is value minus book value.

### Growth metrics

`Ledger::history(currency)` returns one `HistoryRow` per distinct check-in date, oldest first. "Start" is the first check-in date. "Per month" means per 30 days, as in the spreadsheet: `change × 30 / days`.

| Field | Definition | `None` when |
| --- | --- | --- |
| `net_worth` | net worth as of the check-in date | never |
| `change_since_previous` | net worth now minus at the previous check-in date | first row |
| `current_monthly` | `change_since_previous` per month | first row |
| `avg_monthly_since_start` | (net worth now minus at the start) per month over the days since the start | first row |
| `yoy_change` | net worth now minus at the snapshot for the same date one year earlier (below) | that date is before the start |
| `yoy_percent` | `yoy_change` divided by net worth a year earlier (0.25 is 25%) | as above, or net worth a year earlier is less than half a cent either way |
| `avg_monthly_2y` | (net worth now minus at the snapshot for the same date two years earlier) per month over the days since that snapshot | that date is before the start |

"The same date a year earlier" is the same calendar day, with 29 February becoming 28 February. Growth compares with a snapshot, not with that day itself: balances are saved one at a time, so a date between snapshots can hold one side of a money move and not the other ([spec 011](011-dashboard.md), Points). The snapshot used is the last check-in date on or before that day, or one up to 31 days after it (and before the row's own) when that one is nearer, the older when two are as near. So check-ins that drift by a few days still compare about a year, and a gap in check-ins compares more than a year, never a few weeks. The spreadsheet instead looked for a History row dated exactly a year earlier and left YoY blank when there wasn't one; NeWT always has a value once a year of history exists.

`Ledger::growth_from(date, previous, worth)` works out one check-in's figures from net worth values the caller already has. A figure that needs a date with no value is `None` and the others are still given; the Snapshots list uses it ([spec 014](014-snapshots-list.md)), and `history` uses it for its own rows.

`Ledger::growth(date, currency)` is the row for the latest check-in on or before `date` (the dashboard's "now"), or `None` before the first check-in.

A missing rate on any date the history needs fails the whole history with `Error::MissingFxRates`, for the same reason as above.

### Hand-worked growth table

The tests use one CAD cash account with an entry and a check-in on each date below.

| Date | Net worth | Since previous | Current monthly | Avg monthly since start | YoY change | YoY % | 2 year avg monthly |
| --- | --- | --- | --- | --- | --- | --- | --- |
| 2023-01-01 | 10,000 | | | | | | |
| 2023-07-01 | 11,810 | 1,810 | 1,810 × 30 / 181 = 300 | 300 | | | |
| 2024-01-01 | 13,650 | 1,840 | 1,840 × 30 / 184 = 300 | 3,650 × 30 / 365 = 300 | 3,650 | 0.365 | |
| 2025-01-01 | 9,990 | −3,660 | −3,660 × 30 / 366 = −300 | −10 × 30 / 731 = −0.4104 | −3,660 | −0.268132 | −0.4104 (two years back is the start) |
| 2025-01-31 | 10,290 | 300 | 300 × 30 / 30 = 300 | 290 × 30 / 761 = 11.4323 | −3,360 (against 13,650 at 2024-01-01) | −0.246154 | 290 × 30 / 761 = 11.4323 (against 10,000 at 2023-01-01) |

### Decisions made here

None of these changes what is stored. They fix how numbers the user sees are worked out where spec 001 and the spreadsheet left room.

1. **The more recent of a pair's rate and its opposite's inverse is used**, the pair itself on a tie.
2. **A missing rate fails the whole valuation**, listing every missing pair, rather than returning a partial total.
3. **A month is 30 days** in every "per month" figure, matching the spreadsheet, so the numbers can be compared with it.
4. **YoY and the 2 year average compare with a snapshot** near the same date earlier, rather than requiring a check-in on exactly that date, and never with a date between snapshots, where balances may be partly entered. A snapshot up to 31 days after the date counts when it is nearer, because check-ins that drift by a few days would otherwise compare a year with one check-in period more.
5. **Several check-ins on one date make one history row.**
6. **Line values are rounded to 10 decimal places**, so totals add up exactly whatever order they are added in; nothing else is rounded in the core, and screens round for display.

## Acceptance criteria

- [x] Each worked example in spec 001 is a test with its stated numbers (brokerage with cash and invested, two currencies, joint property with mortgage and appreciation, USD account on two dates, credit card, closed account).
- [x] The growth metrics match the hand-worked table above.
- [x] A missing FX rate is reported with its pair, for net worth and for history.
- [x] A zero amount in a currency with no stored rate counts as zero instead of failing.
- [x] Net worth for a date before any entry is zero.
- [x] Every rollup adds up to net worth.
- [x] Ownership comes from each entry, so making an account joint doesn't change past totals.
- [x] `cargo fmt`, `cargo clippy -- -D warnings` and `cargo test` pass.
- [x] Docs updated (DECISIONS, ARCHITECTURE, NEXT_STEPS, specs index).

## Open questions

None. Where the spreadsheet and spec 001 left room, the choices are listed under "Decisions made here".

## Lesson

Lesson 5 in [LEARNING.md](../LEARNING.md): traits, iterators and closures through `calc.rs` (`Queries` as a trait that both `Db` and `Writer` implement, `partition_point` to find the latest entry, `rollup` grouping with a `BTreeMap`), and unit tests (in `calc.rs`) versus integration tests (`tests/calculations.rs`), with spec 001's worked examples as tests.

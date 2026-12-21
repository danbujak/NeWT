# 012: CLI query commands

Status: Done
Phase: 1
Depends on: [005 calculations](005-calculations.md), [006 spreadsheet import](006-spreadsheet-import.md)
Last updated: 2026-12-20

## Goal

Let the owner look at imported data from the command line before the screens exist: every account with its balance, grouped the way the accounts screen will group them, and a summary of one date with totals and growth figures. Together with `newt-cli networth` and `newt-cli history` from spec 006, this completes milestone M1.

## Background

- Net worth, rollups, book value, appreciation and growth metrics come from `Ledger` and `Valuation` ([spec 005](005-calculations.md)).
- The accounts screen groups accounts by type, then institution ([spec 002](002-ui-mockups.md), [PHASE_1_PLAN.md](../PHASE_1_PLAN.md) spec 007). The CLI list follows the same grouping.
- The CLI only parses arguments, calls the core and prints (AGENTS.md).

## Scope

In:
- `Valuation::accounts()` in the core: one row per counted account.
- `newt-cli accounts` and `newt-cli growth`.

Out (and where it goes instead):
- Net worth on one date and history at every check-in: `newt-cli networth` and `newt-cli history`, spec 006.
- Editing data from the command line: not planned; the app's screens do that (spec 007).

## Design

### Core

`Valuation::accounts() -> Vec<AccountValue>` (`crates/newt-core/src/calc.rs`) gathers a valuation's lines by account, in account order:

| Field | Meaning |
| --- | --- |
| `account_id` | The account |
| `entry_date` | The date of the entry used (latest on or before the valuation date) |
| `category` | Asset or liability |
| `ownership` | The entry's ownership share |
| `parts` | The entry's parts as stored, in their own currencies, for the whole account |
| `value` | Your share in the valuation currency (for a liability, the amount owed as a positive number) |
| `net` | What it adds to net worth (negative for a liability) |

The sum of `net` over all rows is the valuation's net worth. Accounts that are closed on or before the date, or have no entry yet, aren't in the list, as in the valuation.

### `newt-cli accounts [--as-of <date>] [--currency CAD] [--all] [--db <file>]`

Lists accounts on a date (default today), values in the chosen currency (default CAD):

```
Accounts on 2022-12-01, values in CAD

Cash
  Example Bank
    Example Chequing (1234)            2022-12-01            CAD 8,000.00         8,000.00
  Total Cash                                                                      8,000.00

Credit card
  Example Bank
    Example Visa                       2022-12-01              CAD 500.00          -500.00
  Total Credit card                                                                -500.00

Net worth: CAD 238,000.00
```

- Grouped by account type (in the types' sort order), then institution ("No institution" when empty), then account sort order and name, case ignored.
- Each account shows its name with its number hint, the date of the entry used, its parts as stored joined with " + " (followed by the share, for example " x 50%", when it isn't 100%), and what it adds to net worth in the chosen currency.
- Each type ends with its total, and the list ends with net worth.
- `--all` also lists closed accounts ("closed <date>") and accounts with no entry yet ("no entry yet").
- Amounts are rounded to cents for display and use thousands separators. A missing FX rate is an error, as in `newt-cli networth`.

### `newt-cli growth [--as-of <date>] [--currency CAD] [--db <file>]`

Summarizes one date (default today):

- Net worth, assets, liabilities (owed), book value and appreciation.
- Totals by account type (in the types' sort order, as in `newt-cli accounts`) and by tax treatment ("None" for accounts without one).
- Growth at the latest check-in on or before the date: its date, change since the check-in before, year over year change and %, and average monthly growth since the start, over the last two years and for the latest period (spec 005's definitions). A metric that can't be computed yet shows "-". With no check-in yet, it says so.

## Acceptance criteria

- [x] `Valuation::accounts()` sums to net worth, keeps parts as stored and ownership, and shows liabilities as owed and negative net (core test).
- [x] `newt-cli accounts` on the made-up workbook groups by type, then institution, shows totals and ends with the net worth that matches the History tab; closed accounts appear only with `--all`.
- [x] `newt-cli growth` on the made-up workbook shows the totals and the change since the previous check-in.
- [x] Both commands work on an empty database, and report a missing FX rate as an error.
- [x] `cargo fmt`, `cargo clippy -- -D warnings` and `cargo test` pass
- [x] Docs updated

## Open questions

None.

## Lesson

None of its own. Lesson 6 (spreadsheet import) can end by using these commands to look at the imported data.

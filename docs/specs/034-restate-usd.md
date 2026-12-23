# 034: Restate old balances as USD

Status: Done
Phase: 3
Depends on: [006](006-spreadsheet-import.md), [009](009-fx-fetch.md)
Last updated: 2026-12-23

## Goal

USD figures that were imported as CAD become USD, so old net worth uses the exchange rate of the day.

## Background

The spreadsheet's oldest layout had no Currency column, so it added USD figures as CAD and the import did the same ([spec 006](006-spreadsheet-import.md)). The import refuses a database that has holdings, so the figures are corrected in place.

## Scope

In: `newt-cli restate-usd --through <date> [--from <date>] [--account <name>]... [--kind cash|invested|other]... [--dry-run]`.

Out: any other currency pair; a screen in the app; a change to the import or its map.

## Design

- One account can hold both real CAD figures and USD ones, so the dates and the kinds of balance can be narrowed (`--from`, `--kind`).
- The command picks entries dated on or before `--through`, on accounts whose currency is USD (all the asset accounts, or those named), that hold a non-zero CAD balance. A liability changes only when named, because the spreadsheet kept what is owed in CAD.
- Each CAD balance becomes USD with the same number. An asset's entry that has no cost basis gets the restated "other" amount as its cost basis when the account has a cost basis on another entry, because the import left it out. If the spreadsheet also had an appreciation row, that amount includes it, so check the lines marked as setting a cost basis.
- For each entry date the Bank of Canada rate published on or before it is fetched and saved. A rate already stored for that day is kept. If a rate can't be fetched, nothing is changed.
- Everything is one write through the core's write path (`restate.rs`), so each change is in the change log.
- A safety backup `newt-before-restate-usd-<timestamp>.sqlite` is written first.
- It prints each figure changed and CAD net worth on each changed date and on any later check-in it moves, before and after. `--dry-run` prints the same and saves nothing.
- It stops without changing anything if a named account isn't a USD account, or a selected entry has holdings or already holds a non-zero USD balance of a kind being changed.
- Running it again changes nothing.

## Acceptance criteria

- [x] Only CAD balances of USD accounts through the date change, and net worth uses the day's rate
- [x] A dry run saves nothing, including rates
- [x] A stored rate is kept
- [x] A missing cost basis is filled in
- [x] `cargo fmt`, `cargo clippy -- -D warnings` and `cargo test` pass

## Open questions

None.

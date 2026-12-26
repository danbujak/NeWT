# 041: Why net worth changed

Status: Done (the owner's check of the built screen pending)
Phase: 3
Depends on: [005 calculations](005-calculations.md), [014 snapshots list](014-snapshots-list.md), [027 holdings-only balances](027-holdings-only-balances.md), [032 display currency](032-display-currency.md)
Last updated: 2026-12-26

## Goal

Say why net worth moved between two dates, without the owner typing anything: how much was the exchange rate, market prices, property, and money in or out. This is the "contributions and growth" item of [REQUIREMENTS.md](../REQUIREMENTS.md).

## Background

NeWT stores balances, not transactions: there is no record of a deposit, a dividend or a transfer. A holding can carry the number of units held ([spec 017](017-holdings-model.md)), which is what makes a price movement measurable. Cost basis is one figure per account and is not used here.

## Scope

In:
- A **Why it changed** screen at `/why`, opened from "Why?" beside "since the last snapshot" on the dashboard, and from a **Why?** link on each Snapshots row.
- A split of the change by cause, and by account within each cause.

Out:
- Recording deposits, dividends or transfers; importing transactions.
- Price fetching.
- Charts of the causes over time, and totals by year (the Income screen has typed yearly saving and investment growth, [spec 036](036-income.md)).

## Design

### Dates

**From** is a snapshot date before today. **To** is today or a snapshot date. Without a choice, To is today and From is the last snapshot before To. Opened from a Snapshots row, they are the snapshot before it and that snapshot. From must be before To. The dashboard's link starts at its last snapshot, and is not shown when that snapshot is today. With no earlier snapshot the screen says "No earlier snapshot to compare with." With a missing exchange rate on either date it names the pair and date and shows no figures.

Net worth on each date is [spec 005](005-calculations.md)'s, in the display currency, so the screen's change matches the dashboard and Snapshots.

### Causes

Each account's change is split in this order. **Money in and out** is always what is left, so the causes add up to the change exactly.

1. **Exchange rate:** what was held on From, in another currency than the display one, valued at To's rate minus at From's. The detail line names the rates. Money that arrived later is counted at To's rate and has no exchange effect.
2. **Sold or removed:** an asset account's property or vehicle value (parts of kind `other`) on From with none on To, closed accounts included. Only that value counts here; any cash or investments in the same account go through the steps below. Loans that were netted against its asset type ([spec 022](022-allocation-tab.md)) and are gone on To go with it. The sale money is not known to be sale money, so it is in Money in and out.
3. **Bought or added:** the same the other way round, which includes an account first entered in NeWT.
4. **Everything else about a liability** is Money in and out: a card balance, or a mortgage payment (which cancels the cash that paid it).
5. **Property and vehicle values:** the change in the `other` value of an asset account.
6. **Market prices (estimate):** for each invested security with units on both dates, units on From times the change in price per unit (value ÷ units), times ownership, at To's rate. Money market funds are cash and have no price effect.
7. **Investments without units:** when an account's invested value on either date is not all covered by units, the change in the uncovered value: its growth and new money can't be told apart. Something with units that was bought or sold outright is covered. If the account had nothing invested on one of the dates, it is a purchase or sale and counts as money.
8. **Money in and out:** the rest: pay, sale money, dividends and interest, less spending, and buying or selling with units known. Moving money between two accounts raises one and lowers the other, so it cancels.

Known limits: a stock split between the two dates reads as a price fall offset by money in; dividends reinvested count as money in; the price movement of something bought or sold between the dates is not measured.

### The screen

- The change and its currency sit on the line with the From and To selects.
- One compact row for each cause whose total is at least a cent: its name, the signed amount beside it, then a bar, green up and red down. Market prices is tagged "estimate".
- The bars form a waterfall between a first row, net worth on From, and a last row, net worth on To. A line joins the end of each bar to the start of the next. Under them a scale marks round net worths (steps of 1, 2 or 5 times a power of ten, at most five steps after rounding out; every other label is hidden where the bars are narrow), with a faint line up from each. The scale does not start at zero, so the changes are large enough to see.
- A row opens to one line saying what the cause is (also its tooltip) and its accounts, largest first, each linking to the account.
- A Details line: "NeWT stores balances, not each payment. Exchange rate, property and market prices are worked out first; money in and out is what is left."
- A narrow window drops the bars.

On Snapshots, a row has a **Why?** link beside its Change when there is an older snapshot on an earlier date; the oldest row has nothing to compare with.

### Core

`screens::why_screen(db, today, from, to, display_currency)` returns everything shown, including each bar's position and width as percentages, so the UI does no arithmetic. It reads only. The Tauri command is `why_screen(from, to, display_currency)`.

## Acceptance criteria

- [x] Price, exchange and money effects are separated for holdings with units, and add up to the change (core test).
- [x] Investments without units are listed apart (core test).
- [x] A sold property and its mortgage are one cause (core test).
- [x] Date defaults and refusals, and a missing rate (core tests).
- [x] Rows, estimate tag, account links and the empty state (component tests).
- [x] A flow test from a Snapshots row to the screen.
- [ ] The owner checks the screen on the real database.

## Open questions

None.

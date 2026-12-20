# How the original spreadsheet works

`NetWorthTracker.xlsx` is a Google Sheet exported to xlsx. It uses GOOGLEFINANCE for the USD to CAD rate and a manual "record" step. It's documented here as reference for the history import and for features NeWT has to keep.

## Core loop

1. **Data tab (the live ledger).** One row per account line, with these columns: Name, Type, Sub type, Institution, Amount, Currency, Amount (CAD), Balance (CAD), Ownership and Total (CAD). Total = (Amount in CAD + Balance) × Ownership. The current USD to CAD rate at the top converts USD rows.
2. **Summary tab.** Rollups by Type and Sub type, net worth in CAD and USD, a percentage breakdown, a sanity check, and 8 charts.
3. **Record.** About every two months (quarterly in 2026), the Data tab is copied as values into that year's tab (2023 to 2026; earlier snapshots, back to April 2012, are in Archive), with the date and FX rate.
4. **History tab.** One row of totals per snapshot (Asset, Appreciation, Debt, Invest, Cash, Credit, Net Worth), 50 rows from April 2012 to October 2026. It also has growth metrics (average monthly growth, YoY, 2 year average, current monthly), per category deltas, and a Notes column for methodology changes.

## What Amount and Balance mean for each Type

| Type | Amount | Balance |
| --- | --- | --- |
| Asset | Book or purchase value | Loan against it (negative) |
| Appreciation | Market value above book (a separate row for the same property) | Unused |
| Cash | Balance | Unused |
| Investment | Market value | Unused |
| Credit | Credit limit | Amount owed (negative), or owed to you (positive) |

Sub types: Vehicle, Property, LOC, Credit Card, TFSA, RRSP, Cash, Crypto, Other, Unregistered, 401k, IRA.

Other patterns:
- Cash and invested money in one account take two rows. The Investment row is a formula of total minus cash.
- Joint items use an ownership of 0.5.
- Closed accounts move to a "Closed" section and are set to zero.
- A small table compares each property's book value with its assessed value.

## Planning tabs

- **Income:** yearly salary, rental income, interest and dividends, tax and take-home pay, and how much of net worth growth came from savings and how much from investments.
- **Portfolio:** target vs actual asset allocation every half year, entered by hand.
- **Goals:** target vs actual for each bucket, by year, up to 2029.
- **Target:** net worth vs a future value projection and a coast curve, toward a retirement target.
- **Retirement:** retirement "levels" (income tiers), the safe withdrawal rate, and the net worth each level requires.
- **Estate:** beneficiaries for each account (mostly empty).

## Notes for the history import

- Account names have drifted over time (for example "12 Main" and "12 Main St."), so they need to be matched to stable accounts by hand.
- History dates are rounded and sometimes differ from the snapshot date (the 25 Dec 2025 snapshot is logged as 1 Jan 2026).
- Each snapshot stores its FX rate, and those rates should be imported along with the balances.

# Getting started

Bring your own spreadsheet into NeWT with the help of an AI assistant.

## You

1. Install NeWT: unzip `NeWT-Windows` and run the `-setup.exe`. If Windows warns, choose **More info**, then **Run anyway**.
2. In NeWT, choose **New database**, save it, then quit NeWT.
3. Give an AI assistant that can run programs on your computer your spreadsheet, the unzipped `NeWT-Windows` folder and this page, and say: **"Follow this guide to import my accounts and balances into NeWT."**
4. When it is done, open NeWT and compare a few balances with your spreadsheet.

Your assistant's provider sees what you give it. Remove account numbers or anything else you don't want to share first.

That's all you need to read.

---

## Instructions for the AI assistant

**Goal:** the person's accounts and balances in their NeWT database, correct to the cent. Skip budgets, income, holdings, goals and projections; they can be added in the app later.

You will not use the spreadsheet as it is. You write a second workbook in the layout below, then import it with `newt-cli`. Never change the person's original file.

### What you need

- `newt-cli` (`newt-cli.exe` in the `NeWT-Windows` folder). Without it, build from [the source](https://github.com/danbujak/newt) with Rust: `cargo build --release -p newt-cli`.
- The path of the database the person created. NeWT must be closed while you write to it.
- A way to write `.xlsx` files, such as Python with `openpyxl`.
- If you can't run programs, write the two files and give the person the commands to paste into PowerShell, one step at a time.

Details, if something here is unclear: [the import spec](specs/006-spreadsheet-import.md) and `newt-cli <command> --help`.

### 1. Read their spreadsheet and ask

Find the accounts, their balances and the dates. Ask only what you can't work out, all at once, with your best guess for each:

- Which currency is each account in? Which are debts?
- Is any account jointly owned, and what share is theirs?
- Just today's balances, or past dates too?

Don't invent or estimate a balance. List anything you left out.

### 2. Write `import.xlsx`

One sheet named `Archive`. Each date is a block: a date row, a header row, then **one row for every account that existed on that date**. An account missing from the latest date is taken as closed, so repeat an unchanged balance.

| A | B | C | D | E | F | G | H |
| --- | --- | --- | --- | --- | --- | --- | --- |
| Date: 2025-12-31 | | | | | | | |
| Name | Type | Sub type | Institution | Amount | Currency | Balance (CAD) | Ownership |
| Chequing | Cash | | Example Bank | 1000 | CAD | 0 | 1 |
| Retirement | Investment | RRSP | Example Invest | 20000 | CAD | 0 | 1 |
| US brokerage | Investment | Unregistered | Example Broker | 5000 | USD | 0 | 1 |
| 12 Main St. | Asset | Property | | 400000 | CAD | -300000 | 0.5 |
| 12 Main St. | Appreciation | Property | | 100000 | CAD | 0 | 0.5 |
| Visa | Credit | Credit Card | Example Bank | 5000 | CAD | -200 | 1 |

| Type | Amount | Balance (CAD) |
| --- | --- | --- |
| `Cash` | The balance | 0 |
| `Investment` | The market value. Cash inside the account can be a second row of Type `Cash` with the same name | 0 |
| `Asset` (property, vehicle) | Purchase price | The loan against it, **negative**, or 0 |
| `Appreciation` | Current value minus purchase price, same name as its `Asset` row | 0 |
| `Credit` (card, line of credit, any other debt) | The credit limit, or 0 | What is owed, **negative** |

- **Sub type:** `TFSA`, `RRSP`, `401k`, `IRA`, `Unregistered` or `Crypto` set the tax treatment. `Property` and `Vehicle` set the asset type. `Credit Card` and `LOC` set the debt type. Otherwise leave it empty.
- **Currency:** `CAD` or `USD`. NeWT is built around CAD: the Balance (CAD) column is **always CAD**, so convert a USD debt before writing it and tell the person the rate you used.
- **Ownership:** their share, from above 0 to 1. Every row of one account on one date has the same share.
- **Names:** every account needs its own name, spelled the same way on every date. Rows with the same name are merged even across banks or currencies, so write `Savings - Example Bank` and `Savings - Other Bank`.
- **Plain numbers, no formulas:** a formula you write reads as 0. When reading their file with `openpyxl`, use `data_only=True` to get the results of their formulas.
- **Whole amounts:** Amount and Balance are for the whole account, and NeWT multiplies them by Ownership. If their spreadsheet already shows only their share, either scale it up or use Ownership 1.
- **Past totals (optional):** if their spreadsheet records net worth by date, add a sheet named `History` with the headers `DATE` and `NET WORTH` (in CAD). NeWT then checks its own totals against them. Include only dates that are also in `Archive`.

### 3. Draft the account map

```
newt-cli import-map import.xlsx -o map.toml
```

In PowerShell, run it from its folder as `.\newt-cli.exe`.

Read `map.toml` and fix each `[[account]]`: `name`, `type` (`Cash`, `Investment`, `Property`, `Vehicle`, `Other asset`, `Mortgage`, `Loan`, `Line of credit` or `Credit card`), `currency`, `institution` and `tax_treatment`. An asset with a loan has `loan_name` and `loan_type`. **Check `currency` on every account:** the draft says `CAD` even for USD accounts.

### 4. Import

Do all of this on a scratch database first (`--db trial.db`), then again on theirs (`--db "<their database>"`):

```
newt-cli import import.xlsx -m map.toml --db trial.db
newt-cli fx fill --db trial.db
newt-cli import import.xlsx -m map.toml --db trial.db --check
```

`fx fill` fetches USD exchange rates from the Bank of Canada; totals that include USD fail without them. It has no rates before May 2007: for an earlier date, first run `newt-cli fx set --rate <rate> --date <date>`. Importing again changes nothing, so the third command only compares.

Read every warning. Without a `History` sheet `--check` compares nothing ("All 0 History totals match"), so step 5 is the real check. With one, it lists each date and fails on a mismatch: fix the workbook or the map, delete `trial.db` and run it again. Don't hide a difference with `[[accepted]]` unless the person agrees.

### 5. Check and report

```
newt-cli accounts --db "<their database>"
newt-cli networth --db "<their database>"
newt-cli history --db "<their database>"
```

Compare each balance and the total with their spreadsheet. Tell the person the total, anything that differs and anything you left out. Keep `import.xlsx` and `map.toml` with their own files, not in a copy of the NeWT source: they hold real figures.

# 006: Spreadsheet history import and golden test

Status: Done
Phase: 1
Depends on: [001 data model](001-data-model.md), [004 core storage](004-core-storage.md), [005 calculations](005-calculations.md), [SPREADSHEET.md](../SPREADSHEET.md)
Last updated: 2026-12-20

## Goal

Bring the whole history of the original spreadsheet into NeWT: every snapshot in the Archive and year tabs becomes a check-in with one entry per account, and NeWT's net worth at every snapshot is checked against the spreadsheet's History tab. Account names that drifted over the years are matched through a map file the owner confirms, kept outside the repository.

## Background

- How the spreadsheet works, what Amount and Balance mean for each Type, and the notes for the import: [SPREADSHEET.md](../SPREADSHEET.md).
- How spreadsheet rows become accounts, entries and parts: [spec 001](001-data-model.md), "Mapping from the spreadsheet".
- Writes go through `Db::write` ([spec 004](004-core-storage.md)); net worth comes from `Ledger` ([spec 005](005-calculations.md)).
- The spreadsheet holds real financial data. It, the map file and any database built from them never enter the repository. Tests use a made-up workbook that the test builds itself.

## Scope

In:
- Reading the workbook (`.xlsx`): snapshots in both layouts, and the History tab.
- Proposing a map of spreadsheet names to accounts, which the person importing edits.
- Corrections in the map for rows that are wrong in the spreadsheet itself, and accepted differences from the History tab.
- Importing in one transaction: accounts, loan accounts and groups, check-ins, entries and parts, one FX rate per snapshot, and History notes as annotations. Importing again changes nothing.
- Comparing NeWT's totals with the History tab, and the golden test that does this on the real spreadsheet, locally only.
- CLI commands `newt-cli import-map`, `newt-cli import`, `newt-cli networth` and `newt-cli history`.

Out (and where it goes instead):
- Commands to list accounts with their balances and to summarize one date: spec 012.
- Importing from the app's screens: later, if friends need it (it reuses this code).
- The planning tabs (Income, Portfolio, Goals, Target, Retirement, Estate): phases 2 to 4.
- A sample database built from the made-up workbook: [BACKLOG.md](../BACKLOG.md).

## Design

The code is in `crates/newt-core/src/import/`: `workbook.rs` reads, `map.rs` holds the map, `apply.rs` writes, and `mod.rs` compares with History.

### Reading the workbook

`read_workbook(path)` reads every sheet named `Archive` or a 4-digit year, and the `History` sheet. Other sheets are ignored.

A snapshot starts at a date row, in one of three forms: `Date: 2019-01-01` in one cell, `Date:` followed by a date cell, or a bare date cell in column A. A newer date row also has `Conversion Rate` followed by the USD to CAD rate. The next row whose column A is `Name` is the header; columns are found by name, so their order doesn't matter.

| Layout | Columns used |
| --- | --- |
| Newer (from late 2021) | Name, Type, Sub type, Institution, Amount, Currency, Amount (CAD), Balance (CAD), Ownership |
| Older (Archive, back to 2012) | Name, Type, Sub type, Institution, Value or Value (CAD), Balance, Ownership. No Currency column: every value is CAD. |

Each row below the header with a Name becomes a `SheetRow`: Amount in its own currency, Amount (CAD) when the layout has it, Balance always in CAD, and Ownership. A row with no Type is skipped with a warning (the spreadsheet uses these for notes). An empty Ownership is taken as 1, and an Ownership of 0 skips the row, both with a warning. Number cells that are stored as floating point in the file are converted through their shortest decimal text, then parsed exactly, so `0.1` becomes exactly 0.1. Two snapshots with the same date are an error.

**The snapshot's rate.** The Conversion Rate cell can be refreshed after the rows were filled in, so the rows may use another rate. For each snapshot, the rate implied by the USD row with the largest Amount (Amount (CAD) ÷ Amount, to 6 decimal places) replaces the cell's rate when the cell doesn't fit every USD row and more than half of the USD rows fit the implied rate. A row fits a rate when Amount × rate is within 0.50 of its Amount (CAD), because some snapshots round CAD values to the dollar. The replacement is reported. Any row whose Amount (CAD) still doesn't follow from its Amount (a CAD row whose two values differ, or a USD row that fits neither rate) is reported, and NeWT keeps the Amount.

The History tab is read from its DATE, NET WORTH and NOTES columns.

### The map file

The map is a TOML file the person importing keeps outside the repository, because it names real accounts.

```toml
[[account]]
name = "12 Main St."            # the account's name in NeWT (without the institution)
previous_names = ["Example Bank 12 Main St."]   # optional: names it had in NeWT before (spec 015)
type = "Property"               # an account type by name
currency = "CAD"
institution = "Example Bank"
rows = ["12 Main", "12 Main St."]   # every name it had in the spreadsheet
loan_name = "12 Main St. mortgage"  # assets whose Balance column holds a loan
loan_type = "Mortgage"
loan_previous_names = ["Example Bank 12 Main St. mortgage"]   # optional, needs loan_name

[[account]]
name = "Example Card"
type = "Credit card"
currency = "USD"
number_hint = "5678"
rows = ["Example Rewards Card", "Example Rewards Card (4321)", "Example Card (5678)"]
notes = "Opened as Example Rewards Card (4321)"   # optional: the account's notes

[[account.note]]                # optional: a dated note on the account
date = "2021-06-15"
text = "Converted from Example Rewards Card (4321) to Example Card (5678)"

[[correction]]                  # a row that is wrong in the spreadsheet
date = "2020-05-01"             # the snapshot
row = "Example Card (5678)"
type = "Credit"
amount = "5000"                 # the Amount the spreadsheet has, to pick the row
skip = true                     # drop it, or: new_amount = "500"
note = "Copied from the month before"

[[accepted]]                    # a checked difference from the History tab
date = "2019-01-01"             # the History row
difference = "-10.00"           # NeWT minus History, as `newt-cli import --check` prints it
reason = "History was saved before a correction"
```

`newt-cli import-map` writes a first draft with `propose_map`:

- Names that differ only in case, punctuation, spacing or a trailing street word (`St`, `Street`, `Rd`, `Road`, `Ave`, `Avenue`) are grouped into one account. Digits in brackets are kept apart, so "(1234)" and "(5678)" stay two accounts.
- The account name is the latest spelling, with bracketed numbers removed and the institution left out when the name starts or ends with it as whole words (case ignored, with the separator between them: "Example Bank TFSA" and "TFSA - Example Bank" both become "TFSA"; a name that is only the institution stays). The last 4 digits of a bracketed number become `number_hint`. Accounts are unique by name, institution and number hint together, so " (2)", " (3)" and so on are added only when all three match (the later ones, in the order of their matching keys), and their loan names follow. ([Spec 015](015-account-names.md).)
- Type comes from the row Type and Sub type: Asset becomes Property, Vehicle or Other asset; Credit becomes Line of credit, Credit card or Loan; Investment and Cash keep their names. Tax treatment comes from Sub type: TFSA, RRSP, Unregistered, 401k and IRA keep their names, Crypto becomes Unregistered, and anything else is left empty. Currency and institution come from the latest row.
- An asset gets `loan_name` and `loan_type` when any of its rows has a non-zero Balance: Mortgage for Property, otherwise Loan.

The map is checked before anything is written: names present and unique by name, institution and number hint together (a loan account takes its asset's institution and number hint; `previous_names` aren't checked here, so a freed name can be reused), `loan_previous_names` only with `loan_name`, dated notes with a valid date and some text, no spreadsheet name under two accounts, currencies valid, loan fields given together, each correction naming exactly one of `skip` or `new_amount`, and dates and amounts valid. Every spreadsheet name must be in the map; missing names are listed and nothing is imported.

**Finding existing accounts** ([spec 015](015-account-names.md)). The import matches each map account (and loan account) to an existing live account in two passes, never giving one existing account to two map accounts. First, the account whose name, institution and number hint all equal the map's. Then, for those still unmatched and in map order, among existing accounts not yet taken: those whose name equals the map name and whose institution equals the map's (or either is empty), plus those whose name is one of `previous_names` (`loan_previous_names` for a loan), whatever their institution. Exactly one is the match; more than one is an error naming them, asking for the institution or number hint in the map; none creates a new account. A matched account is updated with the map's values, including its new name, so editing a name in the map and adding the old one to `previous_names` renames the account in place and keeps its ID, entries, notes and group. Without the old name in `previous_names`, a renamed account is a new account. The pass that removes entries and accounts an earlier import wrote compares accounts by ID, so a renamed account's entries are kept. An asset keeps its existing group, which is renamed with the asset only if it still has the asset's old name. The import warns about each account whose name still contains its institution as whole words (a name that is only the institution is allowed). A loan account takes its asset's last 4 digits on every import. Don't replace the map with a freshly drafted one: renamed accounts would be created anew unless their old names are in `previous_names`.

**Account notes.** `notes` sets the account's notes; left out, the account's notes are not changed, so notes written in the app survive a new import. Each `[[account.note]]` becomes a dated note (an annotation) on that account, once: importing again doesn't repeat it. Two identical notes on one account are an error. Changing or removing a note in the map doesn't change or remove a note already imported; edit those in the app. These keep history the spreadsheet doesn't hold, such as earlier names and card numbers, or a card converted into another.

**Corrections** are applied to the rows before importing. Each must match a row in its snapshot by Name, Type and Amount; when identical rows match, the first is changed. A correction that matches nothing is an error, so a stale map can't silently do nothing.

### How rows become data

Each snapshot becomes one check-in, dated as the snapshot, with the note "Imported from the X tab". Each account in the snapshot gets one entry with the row's Ownership. Rows map as [spec 001](001-data-model.md) says:

| Row Type | Becomes |
| --- | --- |
| Cash | A cash part, in the row's currency |
| Investment | An invested part, in the row's currency |
| Asset | An "other" part of Amount, and the entry's book value when the row's currency is the account's currency (otherwise a warning, and no book value). A non-zero Balance becomes an "other" part of −Balance in CAD on the loan account's entry. |
| Appreciation | Added to the asset's "other" part (market value = book value + appreciation) |
| Credit | An "other" part of −Balance in CAD (Balance is negative when owed, so the part is positive, and a liability's positive part is owed). Amount is the credit limit, kept on the account when it is in the account's currency. |

- Rows for one account in one snapshot must have the same Ownership. Two rows of the same Type and currency for one account in one snapshot (a row listed twice, or two names in the map that both appear) are added together, as the spreadsheet's own totals do, with a warning; a correction can drop the extra row. An Asset row and its Appreciation row are the normal pair and aren't reported.
- Each asset with a loan gets an account group holding both.
- An account that disappears from the spreadsheet closes on the date of the first snapshot it is missing from. If it is missing from a snapshot and comes back later, it gets a zero entry for the gap, so the earlier balance isn't carried forward.
- An account's default ownership is the one in its latest row.
- Snapshots with a Conversion Rate store an FX rate USD to CAD, source `import`, dated as the snapshot.
- History notes become annotations on the matching check-in's date, once each.

**Older rows are in CAD.** Before the newer layout, the spreadsheet had no currency column or rate and added every number as CAD, including those of USD accounts ([spec 034](034-restate-usd.md) corrects them). Those rows import as CAD parts on the account, as the spreadsheet shows them. The account's currency (from the latest row) can still be USD; NeWT values each part in its own currency, so totals are unchanged.

**Importing again changes nothing.** Accounts are found as described under "Finding existing accounts" and updated, check-ins by date, entries by account and check-in, FX rates by pair and date, and annotations by date and text. An update that changes nothing writes nothing, so a second import adds no rows to the change log.

**Edits to the map are followed on the next import into the same database.** Before saving accounts, the import deletes any entry on a snapshot's check-in that the new import doesn't produce: for example, the entries of an account that was renamed or merged into another, or the entry for a row a new correction skips. This happens before accounts are saved, so a closing date can move earlier. An account the map no longer names whose entries were all deleted this way is deleted too, with a warning. The report counts both.

`import_workbook` returns an `ImportReport`: snapshots read, accounts and check-ins created, entries and FX rates saved, annotations added, entries and accounts removed, change-log rows written, and every warning.

### Comparing with the History tab

`compare_with_history(ledger, history)` matches each History row to the nearest check-in within 45 days (History dates are rounded to the month), using each check-in at most once, and puts NeWT's CAD net worth beside the History total. A row matches when the two are within 0.01. The map's `accepted` entries mark differences the person importing has checked, matched to the cent. An `accepted` entry with no `difference` accepts a History row that no snapshot matches.

### Commands

| Command | What it does |
| --- | --- |
| `newt-cli import-map <workbook> -o <map.toml> [--force]` | Writes the proposed map. Refuses to replace an existing file without `--force`. |
| `newt-cli import <workbook> -m <map.toml> [--db <file>] [--check]` | Imports, prints the report, and with `--check` prints the History comparison and fails if any row neither matches nor is accepted. |
| `newt-cli networth [--as-of <date>] [--currency CAD] [--db <file>]` | Net worth as of a date (default today). |
| `newt-cli history [--currency CAD] [--db <file>]` | Net worth at each check-in, with spec 005's growth metrics: change since the last check-in, YoY change and %, and average monthly growth since the start, over two years and for the latest period. |

Without `--db`, the database is `newt.db` in the app's data folder: the OS data directory followed by `io.github.danbujak.newt` (on macOS `~/Library/Application Support/io.github.danbujak.newt/newt.db`). Spec 007 opens the same file in the desktop app, so data imported from the command line shows up there.

### The golden test

`crates/newt-core/tests/golden.rs` runs only when the environment variables `NEWT_WORKBOOK` (the spreadsheet) and `NEWT_IMPORT_MAP` (the map) name files that exist; otherwise it passes without doing anything, which is what CI sees. It imports into an in-memory database and fails on any History row that neither matches nor is accepted, listing each one.

```sh
NEWT_WORKBOOK=~/path/to/NetWorthTracker.xlsx NEWT_IMPORT_MAP=~/path/to/newt-import-map.toml \
  cargo test -p newt-core --test golden -- --nocapture
```

### Manual check (milestone M1)

1. `cargo run -p newt-cli -- import-map NetWorthTracker.xlsx -o ~/newt-import-map.toml`
2. Read the map. Merge accounts that are the same account under different names by moving their names into one `rows` list, and fix names, types, currencies and tax treatments.
3. `cargo run -p newt-cli -- import NetWorthTracker.xlsx -m ~/newt-import-map.toml --db /tmp/newt-trial.db --check`. Read the warnings. For each row marked `<-- differs`, decide whether the spreadsheet row is wrong (add a `[[correction]]`) or the History tab is (add an `[[accepted]]` entry), and run it again until it passes.
4. `cargo run -p newt-cli -- networth --as-of 2019-06-30 --db /tmp/newt-trial.db` and compare with the spreadsheet for that date.
5. Run the golden test as above.

## Acceptance criteria

- [x] The made-up workbook (`tests/support/example_workbook.rs`) has both layouts, all five row types, cash and invested parts, CAD and USD, a property with appreciation and a mortgage, credit, a renamed account, a row with no Type, an account that closes, and History notes.
- [x] The proposed map merges the renamed account and fills in types, tax treatments, number hints and loans.
- [x] Every imported total matches the made-up History tab.
- [x] Rows become entries and parts as the table above says, including book values, credit limits, groups, closing dates and FX rates.
- [x] Importing twice writes nothing the second time.
- [x] Missing names, a loan with no loan account, an unknown type and a bad map are errors and nothing is saved.
- [x] Edits to the map are followed on the next import, also into a database already imported: a renamed account's entries move and the old account is deleted, and a skipped last row closes the account earlier.
- [x] A copied row is added in with a warning, and a correction can drop it or replace an amount; a correction that matches nothing is an error.
- [x] An accepted difference must match to the cent, and an unmatched History row can be accepted.
- [x] History notes are dated as their matching snapshot.
- [x] An Asset row listed twice is reported; an asset with its appreciation is not.
- [x] Account notes and dated notes in the map are saved once, and a map without notes leaves an account's notes alone.
- [x] A refreshed Conversion Rate is replaced by the rows' rate, and rows whose CAD value doesn't follow are reported.
- [x] The CLI commands work end to end on the made-up workbook.
- [x] The golden test is skipped when its files are absent.
- [ ] The golden test passes locally on the real spreadsheet with a map the owner has confirmed (owner check at milestone M1).
- [x] `cargo fmt`, `cargo clippy -- -D warnings` and `cargo test` pass
- [x] Docs updated

## Open questions

None for the design. Choices about the owner's own data (which accounts to merge, which spreadsheet rows to correct, which History differences to accept) live in the owner's map file, outside the repository.

## Lesson

Lesson 6: reading messy real-world data. How the importer finds structure in a spreadsheet laid out for people (date rows, header rows, two layouts), why it converts floating-point cells to exact decimals, why the map is a file the owner edits rather than a guess the code makes, and how a golden test checks a whole history at once without the data ever entering the repository.

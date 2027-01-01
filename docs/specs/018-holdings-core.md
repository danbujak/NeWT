# 018: Holdings core

Status: Done
Phase: 2
Depends on: [spec 017](017-holdings-model.md) (the model this builds), [spec 004](004-core-storage.md) (write path), [spec 005](005-calculations.md) (valuation), [spec 008](008-backup-and-export.md) (backups, export), [PHASE_2_PLAN.md](../PHASE_2_PLAN.md) (step 2)
Last updated: 2026-12-21

> Changed by [spec 027](027-holdings-only-balances.md): where this spec says parts are written or stored, they are now worked out from holdings on load, and a plain balance is stored as general holdings.

## Goal

Build spec 017's model in `newt-core` and the CLI: store asset classes, securities, holdings and target sets; write an entry's parts from its holdings; compute allocation as of any date and compare it with the targets in force; and merge one account into another with its history, so a brokerage's separately kept cash account can be folded into its main account. No screen changes: the screens come in step 3 (spec 019).

## Background

- The model, its rules and its worked examples: [spec 017](017-holdings-model.md). This spec doesn't repeat them; it says how they are built and settles the details 017 left to it. Where this spec and 017 differ, this spec wins and 017 links here.
- The write path (`Db::write`, `Writer`, one `changes` row per row written): [spec 004](004-core-storage.md) and `crates/newt-core/src/db.rs`, `store.rs`.
- Valuation lines, rounding and missing FX rates: [spec 005](005-calculations.md) and `crates/newt-core/src/calc.rs`.
- A bulk change run from the CLI in one logged write: [spec 016](016-rename-accounts.md) (`rename.rs`).
- The build plan, step by step: [018-holdings-core-plan.md](018-holdings-core-plan.md).

## Scope

In:
- Migration `0003` with spec 017's tables and columns, and filling in its starting rows on a new and an existing database.
- Domain types, reads and writes (create, update, delete) for asset classes, securities and target sets, with every rule in spec 017's "Rules the core enforces".
- Entries with holdings: saving, deleting one holding, parts written from holdings, Balance unchanged and Mark the rest unchanged copying holdings.
- `Ledger::allocation` (allocation as of a date at both levels) and the comparison with targets.
- Merging accounts (`newt_core::merge`), with a dry run and a safety backup.
- The spreadsheet import refusing to write once holdings or a merge exist.
- The new tables in the JSON and CSV export.
- CLI commands: `asset-classes`, `securities`, `holdings`, `allocation`, `targets`, `merge-accounts`.

Out (and where it goes instead):
- Any screen, and Tauri commands for the new data: step 3 (spec 019) and later.
- Adding or editing securities, holdings or targets from the CLI: the screens do that (step 3 and 5). The core functions exist and are tested now.
- Everything spec 017 lists as out.

## Design

### Migration and starting rows

`crates/newt-core/migrations/0003_holdings.sql` creates `asset_classes`, `securities`, `entry_holdings`, `allocation_targets`, `allocation_target_lines` and the columns `account_types.default_asset_class_id`, `accounts.asset_class_id`, `accounts.classify_by_holdings` (default `1`), as spec 017 lists them, `STRICT`, with live-only unique indexes in the style of `0001_initial.sql`:

- `asset_classes`: unique `lower(name)` among live rows.
- `securities`: unique (`lower(symbol)`, `coalesce(exchange, '')`) among live rows where `symbol` is not null; unique `currency` among live rows where `kind = 'currency'`.
- `entry_holdings`: unique (`entry_id`, `security_id`) among live rows; index on `entry_id`.
- `allocation_targets`: unique `effective_on` among live rows.
- `allocation_target_lines`: unique (`target_id`, `asset_class_id`) among live rows.

A migration is plain SQL and can't make UUIDv7 IDs or `changes` rows, so it creates no rows. The starting rows are written by Rust through the write path, like the starting lists (`seed.rs`):

- **New database:** `seed_lists` also writes the starting asset classes (spec 017, "Starting rows") and sets the starting types' `default_asset_class_id` (spec 017's type table).
- **Existing database:** when `Db::open` finds that the `asset_classes` table has never had a row (no live or deleted row), it writes the starting classes, fills in `default_asset_class_id` for live types whose names match the starting type names (ignoring case), and creates a `currency` security for each currency used by a live part, all in one write. A database that has had classes is never seeded again, so deleting all classes in the app is respected.

The currency security is named "`<CODE>` cash" (for example "CAD cash"), class Cash. When a later write needs a currency security that doesn't exist (a holding or a merge in a new currency), the core creates it in the same write, under the live top-level class named Cash (ignoring case); if there is none, the write is refused with "There is no Cash class for the new USD cash security; add one first." Reads never create securities.

### Types

As in spec 017, "Rust types", in `model.rs` and `ids.rs`, with these refinements:

- New ID types `AssetClassId`, `SecurityId`, `HoldingId`, `TargetSetId`, `TargetLineId` with the `id_type!` macro.
- `SecurityKind` stored as `currency`, `cash_like`, `invested`; `SecurityKind::part_kind()` gives `PartKind::Cash` for the first two and `PartKind::Invested` for the third.
- `AssetClass` gains `sort_order: i64`; `Security` gains `notes: Option<String>`.
- `Holding { id, security_id, value: Decimal, quantity: Option<Decimal> }`. Its currency is its security's, so it isn't stored twice.
- `Share` is a newtype with `Share::new(Decimal) -> Result<Share>` refusing values outside 0 to 1; serialized as its decimal string.
- `TargetSet { id, effective_on, notes, lines: Vec<TargetLine> }` with `TargetLine { id, asset_class_id, share }`.
- `Entry` gains `holdings: Vec<Holding>` (empty for a plain entry). `Entry::new` sets it empty.
- `Account` gains `asset_class_id: Option<AssetClassId>` and `classify_by_holdings: bool` (default `true`); `AccountType` gains `default_asset_class_id: Option<AssetClassId>`.

### Writes and the rules

`Writer` gains, each validating spec 017's rules and logging every row:

- `create_asset_class`, `update_asset_class`, `delete_asset_class` (rules 1 and 7 and 017's move rules).
- `create_security`, `update_security`, `delete_security` (rules 2 and 7). A security's kind and currency can't change while a live holding uses it, because that would change the parts of entries already saved; its class and name can.
- `save_target_set`, `delete_target_set` (rule 6). Saving a set with an existing ID edits it in place (lines matched by class, like parts by kind and currency); a new `effective_on` with a new ID adds a set.
- `save_entry` handles holdings (below). `delete_holding(id)` soft deletes one holding and writes the entry's parts from those left; when it was the last, the parts stay as they were and the entry is a plain entry again. `delete_entry` also deletes the entry's holdings.
- `update_account` and `update_account_type` accept the new columns; a class they name must be live.

**Saving an entry with holdings.** In `save_entry`, when `e.holdings` is not empty:

1. Rules 3 and 4 are checked (value present, quantity not negative, no quantity on a currency holding, security live, account is an asset, no two holdings of the same security).
2. The parts are worked out from the holdings: grouped by (`security.kind.part_kind()`, security currency), each group's amount the exact sum of its values. If `e.parts` is not empty and differs from the result (by kind, currency and amount), the write is refused with "This entry's balance comes from its holdings; change the holdings instead."; an empty `e.parts` is filled in.
3. Parts are saved exactly as today (matched by kind and currency, the rest soft deleted). Holdings are saved the same way, matched by security: a match keeps its ID, new ones are inserted, missing ones are soft deleted.

When `e.holdings` is empty and the stored entry has live holdings, the write is refused with the same message (rule 5): removing holdings is `delete_holding`. When neither has holdings, `save_entry` works as in phase 1.

A holding of zero value is allowed (a position sold during the period that the statement still lists). A group whose holdings sum to zero still writes its part, with amount zero.

**Copying an entry.** `unchanged_copy` in `screens/update_all.rs` (used by Balance unchanged and Mark the rest unchanged) copies the latest entry's holdings with new IDs, the same securities, values and quantities, and leaves `parts` empty when there are holdings, so `save_entry` writes them.

**Reads.** `Queries` gains `asset_classes()`, `asset_class(id)`, `securities()`, `security(id)`, `currency_security(currency)`, `target_sets()` (live, oldest first, with lines) and `target_set_in_force(date)`. `load_entries` loads each entry's live holdings, so every entry read carries them.

### Allocation

`calc.rs` gains:

```rust
pub struct ClassAmount {
    pub class: AllocationClass,          // Class(AssetClassId) | NotSplit(AssetClassId) | Unclassified
    pub amount: Money,                   // in the valuation currency, signed (liabilities negative)
    pub share: Option<Decimal>,          // of net worth (top level) or of the parent (second level); None when the base is zero or negative
}

pub struct AllocationRow {               // one top-level class, or Unclassified
    pub top: ClassAmount,
    pub children: Vec<ClassAmount>,      // second-level classes with value, then "(not split)" if any
}

pub struct Allocation {
    pub date: NaiveDate,
    pub currency: Currency,
    pub net_worth: Money,
    pub rows: Vec<AllocationRow>,        // in class sort order, Unclassified last; classes with zero amount left out
    pub classes: Vec<AssetClass>,        // the live classes, so a comparison can show targets for classes with no value
}

impl Ledger {
    pub fn allocation(&self, date: NaiveDate, currency: Currency) -> Result<Allocation>;
}
```

The "(not split)" row is returned only for a top-level class that has classes below it (the screens leave it out when it is alone, [spec 022](022-allocation-tab.md)). `Ledger` loads asset classes, securities and account classes in `Ledger::load`. `allocation` calls `net_worth(date, currency)` and splits each of its `Line`s by spec 017's "Classifying value" and "Allocation as of a date": a line from a part built from holdings is split into one piece per holding of that kind and currency (value × ownership × the line's rate, rounded to 10 places, signed like the line), and the rounding difference goes to the last piece. The test `allocation adds up to net worth` checks `sum(rows.top.amount) == net_worth` exactly for every date in the test ledgers. A missing FX rate returns the same `MissingFxRates` error as `net_worth`.

**Against targets.** `pub fn compare_with_targets(allocation: &Allocation, set: Option<&TargetSet>) -> TargetComparison` gives, for each class with a target line (even one with no value yet), the target share, actual amount, actual share, target amount and amount to move (spec 017, "Against targets"), at both levels; `None` for the set gives an empty comparison. Which amounts they are a share of, and when they are `None`, is in spec 017. Amounts are rounded to cents only for display.

### Merging accounts

`newt_core::merge::merge_accounts(w: &mut Writer, source: AccountId, target: AccountId) -> Result<MergeReport>` does spec 017's "Merging one account into another" in one write, with these details settled:

- **Book values** (decided, see "Open questions"). The target's book value on each merge date is kept as it is; the source adds nothing to it. A source with any book value is refused. Book values are used for property and vehicles, so a brokerage account normally has none and this changes nothing; if the target does have one, its appreciation goes up by the cash merged in, and the CLI report says so.
- **Zero parts.** A source part of amount zero adds nothing, so a cash account that ended at zero doesn't put a zero cash part on every later entry of the target.
- **Ownership.** Refused when the two accounts' entries differ in ownership on a merge date where both count. On a date where only the source has value so far (no target entry yet), the new target entry takes the source's ownership.
- **Check-ins.** A new target entry made on a date where the source's entry belonged to a check-in gets that check-in; otherwise none.
- **Notes.** The source's account notes are appended to the target's ("Merged from Example Exchange Cash: …"). An entry's notes are kept on the target's entry for that date; when both have notes they are joined with " / ".
- **Group.** If the source is in a group and the target isn't, the target joins it; if both are in different groups the target keeps its own.
- **The marker.** The merge writes the synced setting `accounts_merged` = `true`; the import checks it (below).
- **Check after.** Inside the same write, before it commits, the merge computes net worth and the totals by part kind at every merge date and check-in date, in the account's currency and in CAD, before and after, from `Ledger::load(w)`; if any differs, it returns an error and the write rolls back. A missing FX rate is skipped for that comparison (it would be missing in both), not an error. Two amounts count as the same when they differ by less than 0.000001, because each valuation line is rounded to 10 decimal places and adding two parts before converting can differ in the last digit.
- **Extra merge dates.** The target's `closed_on` is a merge date too: if the source still counts then, the merge is refused (the source's value would vanish when the target closes). A date where the merged entry would have no non-zero part keeps the source's zero parts, so the entry still ends what the source held before. This includes a source that closed before the target's first entry: the closing date gets a target entry with zero parts, ending what earlier merged entries held. Changing an account's type, or a type's category, to a liability is refused while its entries have holdings.

`MergeReport` lists each merge date with the target's parts before and after, and the count of entries added, updated and deleted.

The CLI's `merge-accounts` writes a safety backup with `backup::write_backup` into the backup folder (named like restore's safety copy, `before-merge-<timestamp>.db`) before the write, unless `--dry-run`. `--dry-run` runs the merge inside a write and returns an error at the end so nothing is kept, then prints the report. Accounts are named as in `rename-accounts` (name, narrowed by `--source-institution`/`--target-institution` when two share a name).

For the owner's database there is one such merge to run: a separate cash account into its main account. The account names stay in the owner's database, never in the repository, pull requests or commit messages.

### The import refuses after holdings or a merge

`import_workbook` returns `Error::Import("This database has holdings or merged accounts, so the spreadsheet import can't write to it. Use --check, or import into a new database.")` when `entry_holdings` has any row (live or deleted) or the setting `accounts_merged` is set. `--check` still works: `newt-cli import --check` on such a database skips the import, says so, and compares what is stored with the spreadsheet's history.

### Export

`export.rs` `TABLES` gains the five new tables, so the JSON and CSV export include them. Backups are database copies and need no change; restoring a phase 1 backup migrates and seeds it on open like any older database.

### CLI

Each takes `--db <path>` like the others, reads only (except `merge-accounts`), and prints plain tables. Made-up example output:

```text
$ newt-cli asset-classes
Equities
  Canadian equity
  US equity
  International equity
Fixed income
Real estate
Cash
Other

$ newt-cli securities
Symbol  Exchange  Name                    Kind      Currency  Class
EXA               Example US Equity ETF   invested  USD       US equity
        —         CAD cash                currency  CAD       Cash

$ newt-cli holdings --account "Brokerage TFSA" [--as-of 2027-03-31]
2027-03-31  Brokerage TFSA
EXC   Example CA Equity ETF   4,000.00 CAD
EXA   Example US Equity ETF  10,000.00 USD   125.5 units
      CAD cash                1,000.00 CAD
Total 15,000.00 (parts: invested 4,000.00 CAD, invested 10,000.00 USD, cash 1,000.00 CAD)

$ newt-cli allocation --as-of 2027-03-31 --currency CAD [--targets]
Class                   Amount        Share   Target  Move
Equities              700,000.00      70%     75%    +50,000.00
  US equity           420,000.00      60%     65%    +35,000.00
  ...
Unclassified                0.00
Net worth           1,000,000.00

$ newt-cli targets
Effective   Lines
2027-01-01  Equities 75%, Real estate 15%, Cash 10% (US equity 65%, ...)

$ newt-cli merge-accounts --from "Crypto cash" --into "Crypto" [--dry-run]
```

`holdings` without holdings prints the account's latest entry's parts and "No holdings recorded."; `allocation --targets` adds the comparison with the set in force on the date; `--as-of` defaults to today.

## Acceptance criteria

- [x] Migration 0003 runs on an empty database and on a phase 1 database (a test fixture made with migrations 0001 and 0002 and made-up rows); every phase 1 value is unchanged; the starting classes, type defaults and currency securities are written with `changes` rows; opening again writes nothing more.
- [x] Each of spec 017's rules 1 to 9, and each refusal in "Merging accounts", has a test showing the bad write is rejected and nothing is saved.
- [x] Saving an entry with holdings writes the matching parts and every `changes` row in one transaction; editing a holding updates only the rows that changed; `delete_holding` of the last holding keeps the parts.
- [x] Every worked example in spec 017 is a test with its numbers (holdings, money market, real estate, before holdings, against targets, merging a cash account).
- [x] `allocation` adds up exactly to net worth at every date of the test ledgers, including a part whose holdings cancel out and a three-way split with a rounding remainder; a missing FX rate is reported.
- [x] A merge leaves net worth and totals by part kind unchanged at every entry and check-in date and the source's `closed_on`; a target's book values are kept unchanged; the merge writes the `accounts_merged` setting; the import then refuses and `--check` still runs.
- [x] Balance unchanged and Mark the rest unchanged on an account whose latest entry has holdings copy the holdings, and the copy's allocation matches the original's.
- [x] The export includes the new tables.
- [x] CLI tests for `asset-classes`, `securities`, `holdings`, `allocation` (with and without `--targets`), `targets` and `merge-accounts` (dry run writes nothing; a real run writes a safety backup first).
- [x] No float for quantities, shares or amounts anywhere.
- [x] `cargo fmt`, `cargo clippy --workspace --all-targets -- -D warnings` and `cargo test --workspace` pass; `bindings.ts` unchanged or regenerated.
- [x] Docs updated: DECISIONS, ARCHITECTURE (new module `merge`, new tables), README CLI table and AGENTS.md command table, NEXT_STEPS, PHASE_2_PLAN, this spec's status and the specs index.

## Manual check (owner, end of step 2)

On a copy of your database first, then on the real one (close the app while it runs):

1. `newt-cli merge-accounts --from "<cash account>" --into "<main account>" --dry-run` lists each date and the main account's parts before and after.
2. Run it without `--dry-run`; note the safety backup it names.
3. Open NeWT: net worth on the dashboard and on every snapshot is the same as before; the cash account is gone and its history shows as cash in the main account.
4. `newt-cli allocation --as-of <today>` adds up to your net worth; investment accounts without a class show as Unclassified (classes are set in step 3).

The agent offers to run these on the owner's Mac (Remote Control) instead of the owner typing them.

## Open questions

None open.

1. **When the account being merged into has a book value, what happens to it?**
   Decided: it is left as it is (spec 017 refused the merge instead). Book values are used for property and vehicles, so the brokerage accounts a merge is for normally have none.

## Lesson

Lesson for step 2: how a migration adds to a live database without losing anything (plain SQL for structure, Rust for rows that need IDs and the change log), storing a derived value safely (parts from holdings, checked on every write), and checking a risky bulk change inside its own transaction before it commits (the merge's before-and-after check).

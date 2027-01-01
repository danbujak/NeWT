# 027: Holdings as the only balance record

Status: Done
Phase: 2
Depends on: [017 holdings model](017-holdings-model.md), [018 holdings core](018-holdings-core.md), [019 holdings screens](019-holdings-screens.md), [026 inline balance update](026-inline-balance-update.md) (its part B changes the same entry form, so this is built after it)
Last updated: 2026-12-22

## Goal

An entry's balance is stored as holdings and nothing else. The separate "parts" (cash, invested, other) go away: every existing part becomes a holding of an equivalent name and kind, and net worth, allocation and every total come out exactly as before. The entry form ends up with two choices, **one balance** or **holdings**.

## Background

- Parts were the balance record before holdings existed. [Spec 017](017-holdings-model.md) kept them and had the core write an entry's parts from its holdings, so everything built on parts (net worth, charts, import, export, backups) needed no change. The cost is two records of one balance that the core must keep equal, and a form with "parts" and "holdings" side by side. This spec removes the duplication.
- Where parts are used today: the `entry_parts` table; `Entry.parts` in `model.rs`; one query in `store.rs` (`save_entry` and `entries_from`); valuation lines in `calc.rs` (one line per part); `import/apply.rs`, `merge.rs`, `export.rs`, `sample.rs`, `seed.rs`; `screens/entries.rs`, `accounts.rs`, `inline_balance.rs`, `update_all.rs`, `dashboard.rs`, `snapshot.rs`; the entry form and account page in the UI.
- Part kinds (`cash`, `invested`, `other`) feed the dashboard's cash and invested totals and each valuation line's `kind`. They stay as a reporting category, now taken from the security.

## Scope

In:
- Migration `0004` and a one-time conversion of existing data, verified before it is kept.
- General securities: the holdings that stand for "one balance".
- The core reading and writing balances through holdings only; calculations, allocation, import, merge, export, sample data and seed adjusted.
- The entry form's two choices; one-balance updating from the Accounts list unchanged for the user.
- Backups and exports (see below).

Out:
- Removing the `entry_parts` table. It stays in the schema, empty and unread, so that an old backup still migrates cleanly (see "Old backups").
- Prices, cost basis and anything else from [017](017-holdings-model.md)'s out list.
- Holdings on liabilities (decided below: not needed).

## Design

### General securities (what "one balance" is)

A **general security** is a built-in security that stands for an unspecified balance, so that a plain number (chequing 5,000, a house 800,000, a debt) is still just one holding.

`securities` gains a column and one more kind:

| Change | Detail |
| --- | --- |
| `kind` | gains `other`, used only by general securities: value that is neither cash nor an investment (a house, a vehicle, a loan). `currency`, `cash_like` and `invested` stay as in 017 |
| `general` (INTEGER, default 0) | `1` for a general security |
| `asset_class_id` | becomes nullable. It is `NULL` only for a general security, meaning "use the account's class" |

Rules:
- There is at most one live general security per (kind, currency). It is named from them, for example "Cash (CAD)", "Invested (CAD)", "Other (USD)" (cash uses kind `cash_like`). The core creates one the first time it is needed, in the same write, as it does for currency securities. Reads never create them.
- A general security has no symbol, exchange, notes or quantity, can't be renamed, edited or deleted by the user, and is not listed on the securities screen (it appears by name on the entry form and account page). A real security can't be marked general.
- An entry is either a **balance entry** or a **holdings entry**:
  - A balance entry has only general holdings, at most one per (kind, currency), exactly as parts were. One plain number is a balance entry with one general holding. Entries imported from the spreadsheet and old entries with "cash and invested" are balance entries with two or more general holdings.
  - A holdings entry has at least one real holding (spec 017), on asset accounts only. It may list general holdings beside the real ones, at most one per (kind, currency), for example some funds and "General Invested" for the rest. They are part of its holdings: listed, editable and counted with the others.
  - A form that ends up with only general rows saves a balance entry, and so does deleting the last real holding. Saving a holdings entry over a balance entry (or the reverse) replaces the other kind in the same write.
- Which general security a plain number uses: kind from the account type's `default_part_kind`, currency from the account. An account with a part in another currency or kind (a legacy entry) keeps those as separate general holdings.

### Debts

Spec 017 rule 4 stays: real holdings are only for asset accounts. A debt, whatever its currency count, is a balance entry. The entry form for a liability offers only **one balance** (and lists the balances of a legacy entry that has several, editable). Nobody enters a liability's funds; a debt in two currencies is rare and is covered by one general holding per currency.

### Valuation and the totals (no change in results)

Valuation lines keep their shape: one line per (entry, kind, currency), where kind comes from the security (`currency` and `cash_like` count as cash, `invested` as invested, `other` as other) and the line's amount is the exact sum of the holdings in that group. Grouping is done when the ledger loads, not stored. Because a balance entry has one general holding per (kind, currency), and a holdings entry grouped the same way the parts were, every line has the amount, kind and currency it has today, so rounding (10 decimal places per line) and net worth don't move. Nothing in the net worth math reads parts any more.

### Allocation (no change in results)

For an entry's classification, replace [017](017-holdings-model.md)'s rules 2 to 4 with:

1. The account's class `C` is `accounts.asset_class_id`, else its type's `default_asset_class_id`, else none.
2. A **holdings entry** with `classify_by_holdings` on: each real holding goes to its security's class. A general holding in it goes where the same balance would in a balance entry (rules 3 and 4), so it follows the account's class.
3. A **balance entry**, or a holdings entry with `classify_by_holdings` off: if `C` exists the whole entry goes to `C`.
4. Otherwise: a cash holding goes to the class of its currency's currency security (Cash unless changed), or Unclassified if none; every other holding goes to Unclassified.

These are 017's rules with "has holdings" read as "has real holdings", so allocation as of any date comes out the same. 017's cash rule applies on top: cash in an asset account of a type other than Cash is in Cash, whatever these say. Unclassified still shows what has no class, so the old "invested, 48,000" in an unclassed account is Unclassified until the account is given a class.

### Conversion of an existing database

Runs once, when a database is opened and live `entry_parts` rows exist (so a restored or imported old file converts the same way), after migration `0004` has added the columns:

1. **Safety backup first**, as restore does ([spec 008](008-backup-and-export.md)), into the backup folder, named `newt-before-holdings-conversion-<timestamp>.sqlite`; if the chosen folder can't be written, into `backups` beside the database. If it can't be written, nothing converts.
2. **One transaction**, which also applies the migration, so a failure leaves the file as an older NeWT reads it. For every live entry (and every deleted entry, whose parts become holdings deleted with the same mark, so that undoing the delete still works):
   - An entry with real holdings: its parts were derived from them, so they are simply soft deleted.
   - Any other entry: each live part becomes a general holding (kind from the part's kind: `cash` to `cash_like`, `invested`, `other`; currency; value = the part's amount; no quantity), creating general securities as needed, then the parts are soft deleted. Entries with no parts stay empty.
   - Every row written has its `changes` row, like any write.
3. **Proof before commit.** The core compares, from the stored data before and after: (a) the valuation lines of every entry (entry, kind, currency, amount) are identical; (b) net worth, the total by part kind, and allocation by class on every entry date, check-in date and snapshot date, in each currency that has the needed rates, are identical to the exact decimal; (c) the same set of missing rates. Any difference rolls back the whole conversion and the app reports it without opening the data for writing.
4. It is triggered by live parts existing, not by a flag, so once none are left a later open does nothing, and an old backup restored into the same file converts again.

The conversion is exercised on the sample database and on a made-up database with every shape: one part, cash plus invested, other, several currencies, a holdings entry, a merged account, a closed account, a liability.

### Old backups, imports and exports

- **Restore** of a backup from before this change migrates it with `0004` and the conversion runs on open, so it works as today ([spec 008](008-backup-and-export.md)). Backups made after this change contain no live parts. A backup from after this change can't be restored by an older NeWT (as for any newer schema).
- **Spreadsheet import** ([spec 006](006-spreadsheet-import.md)) writes balance entries with general holdings in place of parts; its map and the data it reads are unchanged. Spec 017's refusal once real holdings or a merge exist stays (a database with only general holdings is still importable).
- **Merging accounts** ([spec 018](018-holdings-core.md)) adds the two accounts' general holdings with the same kind and currency, as it added parts, and keeps its other conditions.
- **JSON and CSV export** ([spec 008](008-backup-and-export.md)): the `entry_parts` table is no longer exported; `entry_holdings` and `securities` (now with `general`) carry the balances. The `balances` CSV keeps its columns (kind, currency, amount) and is produced by grouping holdings as above, so spreadsheets that read it keep working. The export gains a `format_version` line so a reader can tell the two layouts apart. This is a change to the JSON layout (it loses `entry_parts`); it is the only one.

### The entry form

The "Add part" list and the separate holdings mode are replaced as follows. Until this form is built, the form of [019](019-holdings-screens.md) stands.

**Where it starts.** A new entry that opens the entry form (**Add entry** on the account page, or the pencil or **Update** on the Accounts list) first offers two choices on an investment account, and on any other asset account whose latest entry has holdings. An investment account is an asset account whose type keeps its balances as `invested`, whether or not it has ever had holdings. The two choices:

Both choices start from the latest entry: ownership carries over (as does the cost basis, [007](007-accounts-screens.md)), and if that entry is dated today the form edits it, as the pencil does in [026](026-inline-balance-update.md).

- **Manual input** lists the latest entry's holdings with their last values, ready to change, add to or remove from.
- **JSON input** is one text box with a **Copy the prompt** button ([020](020-paste-holdings.md)). After pasting, the resulting lines are shown, and the only questions are about securities NeWT hasn't seen before (the class of a new one) or can't tell apart.

**Investment accounts have no one-balance form.** Their plain balances are typed as holdings rows, so two totals can still be all that is entered. Both **Add entry** and **Edit** show each balance as a **General Invested**, **Cash** or **General Other** row with its currency, filled with the last values (empty for an account with no entry: one row of the type's kind in the account's currency). There is no **Use one balance instead** link there.

The security list offers **General Invested** and **Cash** in the account's currency, CAD and USD, ahead of the securities. These rows have no units and no cost ([spec 047](047-cost-and-untaxed.md)). A currency's cash security ("CAD cash", as a paste makes it) is listed only on a row that already uses it, so there is one "Cash" to choose.

**Use holdings instead** (below) leads to the same two choices, so another kind of account that has only ever had one balance can start from a paste.

**Edit** on an existing entry opens the form directly, with **Paste holdings** still available above the holdings.

**The form**, the same after either choice: **date**, **ownership**, the **holdings** and their **total**, **statement total** and **notes**. Ownership and notes stay where they were.

**Statement total** sits right beside the holdings total, with the explanation "Checks that nothing is missing." Its colour says how the check stands, and a message says the same in words:

| Colour | When |
| --- | --- |
| Yellow | No statement total entered yet, or the two can't be compared (a USD to CAD rate is missing, or a currency can't be converted) |
| Green | It matches the holdings |
| Red | It doesn't match; the message shows by how much |

The **holdings total** is shown in the account's currency, converted at the entry date's rate; when a rate is missing it is listed by currency.

"Matches" means a difference under 0.01. When the account holds a currency other than its own (CAD and USD together), the statement's exchange rate can differ a little from NeWT's, so a difference of up to 0.5% of the statement total also counts as a match, and the amount is still shown. JSON input fills the statement total when the paste has one. It is a check only: a yellow or red form still saves, and the typed total is not stored.

**Parts are gone.** Any other account without holdings asks for **one balance**, with a small link to use holdings instead (asset accounts only; a liability has only the balance). A new entry's holdings form has the matching link back to one balance, and a saved entry keeps **Stop tracking holdings for this entry**. An entry with several general holdings (old "cash and invested") opens as a list of those balances, each editable or removable, with no way to add another. Switching from one to the other shows what will be replaced and does it on Save.

The Accounts list's inline Update ([026](026-inline-balance-update.md)) keeps working for single-balance accounts and opens the form for the others, as before.

## Acceptance criteria

- [ ] Migration `0004` and the conversion run on a phase 1 database, on a phase 2 database with holdings and merges, and on the sample; each leaves every entry's valuation lines, net worth, totals by kind and allocation on every date identical to the exact decimal, or rolls back with a clear message.
- [ ] A safety backup exists before conversion; if it can't be written nothing converts. A second open converts nothing.
- [ ] Every rule above has a test showing a bad write is rejected and nothing is saved (two general holdings of one kind and currency, a real holding on a liability, a general security edited or deleted).
- [ ] An old backup restores and converts; a newly made backup holds no live parts.
- [ ] The import writes general holdings; the golden test still passes; import still refuses on a database with real holdings or a merge.
- [ ] Merge, export (JSON, CSV, `balances` CSV with unchanged columns), sample data, seed and Balance unchanged / Mark the rest unchanged copying work from holdings.
- [x] The entry form works as described under "The entry form": manual and JSON input for a holdings account, one balance otherwise, the statement total's three colours and the 0.5% allowance; a liability has only the balance; older entries with several balances are editable and can be replaced by holdings.
- [ ] No code reads or writes `entry_parts` except the conversion and the migration.
- [ ] No float anywhere; `cargo fmt`, `cargo clippy -- -D warnings`, `cargo test --workspace`, `npm run check`, `npm run test` and the flow tests pass.
- [ ] Docs updated: specs 001, 017, 018, 019, 007 and 008 where they describe parts; ARCHITECTURE; DECISIONS.

## Open questions

Neither blocks the build; both have a recommendation and the owner can overrule them.

1. **How should a converted balance be named?** Recommendation: by kind and currency ("Cash (CAD)", "Invested (CAD)", "Other (USD)"), not by account, since the account already names it and the same few names cover all history.
2. **Should a general balance be classifiable by itself?** Recommendation: no. It follows its account's class, as parts did, which keeps allocation unchanged. To classify old totals, give the account a class, or enter real holdings.

## Lesson

None for now (lessons are paused).

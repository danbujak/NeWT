# 017: Holdings and allocation data model

Status: Ready (open questions answered by the owner)
Phase: 2
Depends on: [spec 001](001-data-model.md) (data model, "How later features attach"), [spec 005](005-calculations.md) (net worth as of a date), [PHASE_2_PLAN.md](../PHASE_2_PLAN.md)
Last updated: 2026-12-21

## Goal

Define what NeWT stores for phase 2 and the rules that keep it consistent: what a brokerage account holds and what each holding was worth, which asset class every account's value belongs to, and dated target allocations. Every phase 2 step (holdings core, screens, allocation tab, targets, charts) is built against this model, so it has to cover what the spreadsheet's Portfolio tab does today without changing how net worth is computed.

## Background

- The phase 2 steps and their order: [PHASE_2_PLAN.md](../PHASE_2_PLAN.md).
- The phase 1 model this builds on, including the place holdings and targets were reserved: [spec 001](001-data-model.md), "How later features attach".
- How net worth as of a date is computed, and why line values are not rounded to cents: [spec 005](005-calculations.md).
- How the spreadsheet tracks allocation today: [SPREADSHEET.md](../SPREADSHEET.md), "Planning tabs". The Portfolio tab holds one column of target percentages and a column of actual percentages for each half year, typed in by hand. Its targets are a share of the whole net worth at the top level (stocks, real estate, other, cash), and a share of stocks one level down (for example US and Canadian equity, international equity, bonds, speculative). Real estate is counted as equity: property value minus its mortgage.

A few terms used below:

- **Security:** something you can hold a quantity of, such as a fund, a stock or a cryptocurrency, or a plain currency (CAD cash).
- **Holding:** one security inside one entry: what it was worth on the entry's date (and, optionally, how many units), as read off the statement.
- **Asset class:** a category that value is allocated to, such as US equity or real estate. Classes form a tree of two levels.
- **Allocation:** net worth on a date split by asset class.
- **Target set:** the target share of each asset class, in force from its effective date until the next set.

## Scope

In:
- New tables and new columns for phase 2, with their constraints.
- How holdings set an entry's parts.
- How every account's value is placed in an asset class, for any date, including dates before holdings were recorded.
- How allocation as of a date is computed, and how it is compared with targets.
- Merging one account into another with its history (to fold a separate cash account into its brokerage account).
- The Rust types and the rules the core enforces.

Out (and where it goes instead):
- Migrations, storage code and CLI commands: step 2 (spec 018).
- Screens and Update all changes: step 3 (spec 019).
- The allocation tab and setting targets on it: steps 5 and 6 (specs 022, 023).
- Reading a statement file with the built-in LLM to fill in holdings: a later phase, with the statement upload (phase 5).
- Prices and fetching them: not planned. Holdings are entered as values read off statements; [BACKLOG.md](../BACKLOG.md) #32 keeps the idea.
- Charts: step 7 (spec 024).
- Goal buckets for phase 3. They classify holdings their own way (a holding can count toward one goal bucket while being in a different asset class), so phase 3 adds its own mapping and doesn't reuse asset classes.
- Cost basis and unrealized gains per holding: [BACKLOG.md](../BACKLOG.md) #29.
- A fund that holds several asset classes split across them (for example a balanced fund counted 60% equity, 40% bonds): [BACKLOG.md](../BACKLOG.md) #30. Each security belongs to one class for now.
- Targets per account or per group: [BACKLOG.md](../BACKLOG.md) #31. Targets are for the whole net worth.

## Design

The storage conventions of spec 001 apply to every new table: UUIDv7 text IDs, exact decimal strings for amounts, quantities and fractions, `YYYY-MM-DD` dates, soft deletes, and every write through the core's write path with its `changes` row.

### New tables

#### `asset_classes` (editable list)

| Column | Type | Notes |
| --- | --- | --- |
| `id` | TEXT PK | |
| `name` | TEXT | Unique among live rows ignoring case, for example "US equity" |
| `parent_id` | TEXT NULL FK → `asset_classes` | `NULL` for a top-level class. A parent must itself be top level, so the tree has at most two levels |
| `sort_order` | INTEGER | Order among its siblings |
| `deleted_at` | TEXT NULL | |

**Starting rows.** A new database, and the migration on an existing one, fills in these classes. They can be renamed, added, moved or removed in the app (step 3):

| Top level | Below it |
| --- | --- |
| Equities | Canadian equity, US equity, International equity |
| Fixed income | |
| Real estate | |
| Cash | |
| Other | |

A class can't be deleted while a security, account, account type or live target line uses it, and a class with live children can't be deleted. A class can't be moved under another class while it has children, and a class can't be moved to a different parent while a live target line uses it, because a second-level share is a share of its parent and the move would change what past target sets mean.

#### `securities`

| Column | Type | Notes |
| --- | --- | --- |
| `id` | TEXT PK | |
| `kind` | TEXT | `currency` (plain cash in one currency), `cash_like` (a money market fund or similar, held like a fund but counted as cash) or `invested` (everything else) |
| `symbol` | TEXT NULL | Ticker as the statement shows it, for example "EXA". `NULL` for a currency and for things with no ticker, such as a private investment or a workplace plan fund |
| `exchange` | TEXT NULL | Optional, to tell apart two listings with the same symbol, for example "TSX" |
| `name` | TEXT | For example "Example US Equity ETF", or "USD cash" |
| `currency` | TEXT | The currency it is valued in |
| `asset_class_id` | TEXT FK → `asset_classes` | |
| `notes` | TEXT NULL | |
| `deleted_at` | TEXT NULL | |

Unique among live rows: (`symbol`, `exchange`) when `symbol` is set, comparing symbols ignoring case and treating a missing exchange as a value of its own (so two "EXA" rows with no exchange clash), and one `currency` security per currency. The migration creates a currency security ("CAD cash", class Cash) for every currency already used in parts, and the core creates one the first time any other currency is needed in a write, so cash never has to be set up by hand. Reads never create securities.

#### `entry_holdings`

| Column | Type | Notes |
| --- | --- | --- |
| `id` | TEXT PK | |
| `entry_id` | TEXT FK → `entries` | |
| `security_id` | TEXT FK → `securities` | |
| `value` | TEXT | Market value on the entry's date, in the security's currency, as on the statement |
| `quantity` | TEXT NULL | Optional units held, for example `"125.5"`, kept for reference when the statement shows them. Net worth never uses it; [spec 041](041-why-it-changed.md) estimates price moves from it |
| `deleted_at` | TEXT NULL | |

Unique: one live holding per (`entry_id`, `security_id`).

A holding is entered as its value, read off the statement (open question 1). NeWT doesn't price securities: no prices are stored or fetched, and a holding's value is exactly what was entered, so nothing can fall out of step. A `currency` holding's value is the amount of cash, and it has no quantity.

#### `allocation_targets` and `allocation_target_lines`

As reserved in spec 001, with the tree of classes made explicit.

`allocation_targets`:

| Column | Type | Notes |
| --- | --- | --- |
| `id` | TEXT PK | |
| `effective_on` | TEXT | Date the set takes effect. Unique among live sets |
| `notes` | TEXT NULL | |
| `deleted_at` | TEXT NULL | |

`allocation_target_lines`:

| Column | Type | Notes |
| --- | --- | --- |
| `id` | TEXT PK | |
| `target_id` | TEXT FK → `allocation_targets` | |
| `asset_class_id` | TEXT FK → `asset_classes` | Unique among the set's live lines |
| `share` | TEXT | Fraction from 0 to 1, for example `"0.6"` |
| `deleted_at` | TEXT NULL | |

A top-level class's share is a share of net worth, and the live top-level lines of a set add up to exactly `"1"`. A second-level class's share is a share of its parent, as on the Portfolio tab ("international is 10% of stocks"); if a set has lines for any children of a class, it has a line for that parent and the children's lines add up to exactly `"1"`. A class with no line has no target. Sets are never edited into a different meaning: changing targets adds a new set with a new `effective_on`, a set entered by mistake is soft deleted, and fixing a typo in a set's own lines is an edit of that set.

### New columns on existing tables

Spec 001 expected phase 2 to need no changes to its tables. Classifying accounts that have no holdings needs two:

| Table | Column | Type | Notes |
| --- | --- | --- | --- |
| `account_types` | `default_asset_class_id` | TEXT NULL FK → `asset_classes` | The class an account of this type is in when the account doesn't name one |
| `accounts` | `asset_class_id` | TEXT NULL FK → `asset_classes` | Overrides the type's default for this account |
| `accounts` | `classify_by_holdings` | INTEGER | `1` (the default): entries with holdings are split by their holdings' classes. `0`: the whole account counts in its class even when it lists holdings (for an account kept as one pot, for example a speculative account). Cash is the exception: it stays in Cash (see "Where each value goes") |

The migration fills in `default_asset_class_id` for the starting types, matched by their starting names (types renamed or added since are left empty):

| Type | Default class |
| --- | --- |
| Cash | Cash |
| Investment | none (split by holdings, see below) |
| Property, Mortgage | Real estate |
| Vehicle, Loan, Other asset | Other |
| Credit card, Line of credit | Cash |

A liability counts against its class, so a mortgage in Real estate makes Real estate the equity in the property, as on the Portfolio tab, and a credit card balance reduces Cash.

### How holdings set an entry's parts

> Changed by [spec 027](027-holdings-only-balances.md): holdings are the only stored balance. Parts are no longer written; they are worked out from the holdings on load.

Parts stay the balance record for every entry, so net worth, rollups, history, the import, exports and backups all keep working unchanged. An entry either has holdings or it doesn't:

- **An entry with no live holdings** works exactly as in phase 1: its parts are entered directly.
- **An entry with at least one live holding** has its parts written by the core from its holdings, in the same write as the holdings. Holdings are grouped by part kind and currency, and each group becomes one part whose amount is the exact sum of its holdings' values:
  - `currency` and `cash_like` holdings make `cash` parts, one per currency.
  - `invested` holdings make `invested` parts, one per currency.

  Existing parts are kept and updated where their kind and currency still occur, new ones are added and the rest are soft deleted, so the change log shows only what moved. Parts of an entry with holdings can't be written directly; the core refuses. Deleting an entry's last holding leaves its parts as they were, and the entry becomes a plain entry again.

This is a deliberate exception to spec 001's "no derived columns" convention: the parts are derived from the holdings but stored, so that everything that reads balances (and a phase 1 backup) needs no change. The core is the only writer of both, in one transaction, and the rule "an entry's parts match its holdings" is checked on every write. The future sync spec must keep that rule when it merges changes from two devices (for example by writing the parts again from the merged holdings), since spec 001 listed "no derived columns" among the things that prepare for sync.

**Copying an entry.** Balance unchanged and Mark the rest unchanged ([spec 010](010-update-all.md)) copy an account's latest entry to a new date. When that entry has holdings, the copy gets the same holdings with the same values and quantities, and the core writes its parts from them, so the copy is classified the same way as the entry it copies.

**The spreadsheet import.** The spreadsheet import ([spec 006](006-spreadsheet-import.md)) is for bringing history in; it writes plain parts and knows nothing of holdings or merges. Once a database has any holding or a merged account, `newt-cli import` refuses to write to it (a `--check` run still works), explaining why, so a second import can't undo a merge or write parts onto entries that have holdings.

### Classifying value: which asset class each amount belongs to

For an account's latest entry on or before a date (the same entry net worth uses), its value is placed in classes like this:

**Cash is Cash wherever it is held.** Every `cash` part of an asset account whose type is not a Cash type (default part kind `cash`), money market funds included, counts in the Cash class, whatever class its account or security has. A Cash type's account follows rules 1 to 4, so one given another class keeps it. A security already classed in Cash, or below it, keeps that class. Rules 2 to 4 place everything else. Liabilities follow rules 1 to 4 as written. What it's made of on the dashboard goes by the same rule ([spec 011](011-dashboard.md)).

1. **The account's class**, `C`, is `accounts.asset_class_id`, or else its type's `default_asset_class_id`, or else none.
2. If `classify_by_holdings` is `1` and the entry has holdings, each holding's value goes to its security's class.
3. Otherwise, if the account has a class `C`, the whole entry goes to `C`.
4. Otherwise (no holdings to split by and no class): the entry's `cash` parts go to the class of the currency security of their currency (Cash, unless changed), or to **Unclassified** if there is no such security, and its other parts go to **Unclassified**.

Rule 4 is what values an investment account on dates before its holdings were recorded: its cash parts count as cash, and the rest shows as Unclassified unless the account is given a class (for example Equities) for those years. Every dated value always lands somewhere, so allocation always adds up to net worth.

### Allocation as of a date

For a date D and display currency C, allocation is net worth split by class:

1. Take the same valuation lines as net worth on D (spec 005: each part of each counted entry, times ownership, converted at D's rate, signed by category, rounded to 10 decimal places).
2. Split each line across classes by the rules above. A part made from several holdings is split by valuing each holding the same way as the line (its value × ownership × the rate, signed, rounded to 10 decimal places); the rounding difference between those pieces and the line, if any, goes to the last piece, so the pieces add up to the line exactly. Nothing is divided, so a part whose holdings cancel out (negative cash beside a fund) splits correctly.
3. Sum by class. Each top-level class's amount includes its children's amounts and any amount placed on the top-level class itself, which shows at the second level as "Equities (not split)".

So allocation adds up to net worth exactly, and a missing FX rate is reported, never guessed, as for net worth.

Shares: a top-level class's actual share is its amount divided by net worth; a second-level class's share is its amount divided by its parent's amount. When net worth (or the parent's amount) is zero or negative, shares that depend on it aren't shown. When net worth is, no target amounts or amounts to move are.

**Against targets.** The targets in force on D are the latest live set with `effective_on` on or before D. For each class with a target line, the comparison gives the target share, the actual share, the target amount (target share × net worth; at the second level, target share × the parent's target amount, or × the parent's actual amount if the parent has no target) and the amount to move to reach it (target amount − actual amount). Unclassified and classes without a line have no target. Before the first set, there are no targets. A past snapshot is compared with the set in force on its own date. The amounts to move add up to zero only when every class with value has a target line and nothing is Unclassified; at the second level, an amount shown as "(not split)" has no target of its own.

### Merging one account into another

Folds a source account into a target account with its history, for example an account that only held a brokerage's cash into that brokerage's main account. Done once from the command line in step 2, after an automatic safety backup like restore's (spec 008):

1. The merge dates are every date with a live entry in either account, plus the source's `closed_on` if it has one.
2. On each merge date, the target's entry becomes the target's latest entry on or before that date (its parts, ownership and book value; nothing if the target has no entry yet, in which case ownership comes from the source) plus the source's latest entry on or before that date (its parts). For dates on or after the source's `closed_on`, the source adds nothing. Parts with the same kind and currency are added together. If the target already has an entry that day it is updated, otherwise one is added.
3. The source account, its entries and their parts are soft deleted. The source's annotations move to the target, and its notes, if any, are added to the end of the target's notes. Its group membership goes with it. Check-ins are untouched.
4. All of it is one write with its `changes` rows.

The merge is refused when:
- the two accounts aren't the same category;
- their entries' ownership differs on any merge date where both count (the sum would change net worth);
- either account has an entry with holdings, or the source has a `book_value` (the merge is meant to run before holdings are entered; a target's book values are kept as they are, see [spec 018](018-holdings-core.md));
- the target is closed on or before any merge date on which the source still counts. Net worth at every date, and the totals by part kind, are the same before and after; totals by account, type, institution and tax treatment change, because the money now belongs to the target.

### Rust types (in `newt-core`)

A guide for the builder; spec 018 can refine them.

```rust
pub struct AssetClassId(Uuid);           // and SecurityId, HoldingId, TargetSetId, TargetLineId

pub enum SecurityKind { Currency, CashLike, Invested }

pub struct AssetClass { pub id: AssetClassId, pub name: String, pub parent_id: Option<AssetClassId> }

pub struct Security {
    pub id: SecurityId,
    pub kind: SecurityKind,
    pub symbol: Option<String>,
    pub exchange: Option<String>,
    pub name: String,
    pub currency: Currency,
    pub asset_class_id: AssetClassId,
}

pub struct Holding {
    pub id: HoldingId,
    pub security_id: SecurityId,
    pub value: Decimal,                  // in the security's currency
    pub quantity: Option<Decimal>,       // for reference only
}

pub struct Share(Decimal);               // 0 <= value <= 1

pub struct TargetSet { pub id: TargetSetId, pub effective_on: NaiveDate, pub lines: Vec<(AssetClassId, Share)> }
```

`Entry` (spec 001) gains `holdings: Vec<Holding>`. A holding's value is a `Money` in its security's currency.

### Rules the core enforces

On every write, adding to spec 001's rules:

1. An asset class's parent is a live top-level class; a class with children can't get a parent; names are unique ignoring case.
2. A `currency` security has no symbol, and its holdings have no quantity. Symbols (with exchange) are unique among live securities.
3. A holding has a value (which may be negative, for example a margin cash balance). Quantity, when given, is not negative. Its security is live.
4. Holdings are only allowed on entries of asset accounts.
5. An entry with holdings has parts that exactly match them (by kind, currency and sum), and its parts can't be written on their own.
6. A target set's live top-level lines add up to exactly 1; where a set has lines for a class's children, it has a line for that class and the children add up to exactly 1. Shares are from 0 to 1. One live set per `effective_on`.
7. Something in use (a class used by a security, account, type or target line; a security used by a live holding) can't be deleted.
8. A merge meets the conditions in "Merging one account into another".
9. The spreadsheet import doesn't write to a database that has holdings or a merged account.

### Worked examples (made-up numbers)

**A brokerage account with holdings.** "Brokerage TFSA" at Example Broker, CAD, ownership 1. Entry on 2027-03-31 with holdings: EXC (an `invested` Canadian equity fund, CAD) 4,000.00, EXA (an `invested` US equity fund, USD) 10,000.00, CAD cash 1,000.00 and USD cash 500.00. The core writes parts `invested CAD 4,000.00`, `invested USD 10,000.00`, `cash CAD 1,000.00`, `cash USD 500.00`. With USD→CAD at 1.4000 on 2027-03-31, the entry counts 4,000.00 + 14,000.00 + 1,000.00 + 700.00 = 19,700.00 CAD: Canadian equity 4,000.00, US equity 14,000.00, Cash 1,700.00.

**A money market fund.** Same account, plus EXMM (`cash_like`, CAD, class Cash) 2,000.00. The `cash CAD` part becomes 3,000.00; Cash becomes 3,700.00.

**Real estate as equity.** "12 Main St." (Property, value 800,000.00, ownership 0.5) and its mortgage (300,000.00 owed, ownership 0.5), both in Real estate by their types' defaults. Real estate counts 400,000.00 − 150,000.00 = 250,000.00.

**Before holdings were recorded.** "Brokerage RRSP", Investment, no class set. Its entry on 2025-06-30 has parts `cash CAD 2,000.00` and `invested CAD 48,000.00` and no holdings. Cash gets 2,000.00 and Unclassified 48,000.00. If the account is given the class Equities, Equities gets 48,000.00 (rule 3: with no holdings, the entry goes to the account's class), shown as "Equities (not split)" below Equities, and the cash stays in Cash.

**Against targets.** Net worth 1,000,000.00 on 2027-03-31: Equities 700,000.00 (of which US equity 420,000.00, Canadian equity 175,000.00, International equity 105,000.00), Real estate 200,000.00, Cash 100,000.00. The set in force (effective 2027-01-01) has Equities 0.75, Real estate 0.15, Cash 0.10, and below Equities, US equity 0.65, Canadian equity 0.25 and International equity 0.10. Equities: actual 70%, target 75%, target amount 750,000.00, move +50,000.00. Real estate: 20% against 15%, move −50,000.00. Cash: on target. US equity: 60% of Equities against 65%, target amount 0.65 × 750,000.00 = 487,500.00, move +67,500.00. Canadian equity: 25% against 25%, target amount 187,500.00, move +12,500.00. International equity: 15% against 10%, target amount 75,000.00, move −30,000.00.

**Merging a cash account.** "Crypto" (USD) has entries on 2025-01-01 (`invested USD 10,000.00`) and 2025-07-01 (`invested USD 12,000.00`); "Crypto cash" (USD) has entries on 2025-01-01 (`cash USD 500.00`) and 2025-04-01 (`cash USD 800.00`). After the merge, "Crypto" has 2025-01-01: invested 10,000.00 and cash 500.00; 2025-04-01: invested 10,000.00 and cash 800.00; 2025-07-01: invested 12,000.00 and cash 800.00. Net worth on every date is unchanged.

## Acceptance criteria

This spec is a design. It is done when it is Ready (open questions answered) and merged; specs 018 to 024 build it and must meet these:

- [ ] A numbered migration creates every new table and column above, with the starting asset classes and the type defaults, on an empty database and on a phase 1 database, leaving every phase 1 value unchanged.
- [ ] The Rust types exist; `Share` and the security kinds can't hold invalid values.
- [ ] Each rule in "Rules the core enforces" has a test showing a bad write is rejected and nothing is saved.
- [ ] Saving holdings writes the matching parts and every `changes` row in one transaction.
- [ ] Each worked example is a test with the stated numbers.
- [ ] Allocation as of any date adds up exactly to net worth on that date; a missing FX rate is reported.
- [ ] A merge leaves net worth and the totals by part kind unchanged at every entry and check-in date and at the source's `closed_on`.
- [ ] Balance unchanged on an account whose latest entry has holdings copies the holdings, and the copy's allocation matches the original's.
- [ ] No float for quantities, shares or amounts anywhere, including TypeScript.
- [ ] `cargo fmt`, `cargo clippy -- -D warnings` and `cargo test` pass.
- [ ] Docs updated (DECISIONS, REQUIREMENTS, ARCHITECTURE, NEXT_STEPS as needed).

## Open questions

All answered by the owner. Kept with their answers so the reasoning stays with the design.

1. **Enter holdings as quantities and prices, or as values?**
   Answered: values. Each holding is entered as its value from the statement; units can be noted but nothing uses them.
2. **Where do prices come from?**
   Answered: nowhere; NeWT doesn't fetch prices. Values are typed in from the latest statement. Reading a statement file with the built-in LLM comes in a later phase.
3. **Should the dashboard revalue holdings at today's prices between updates?**
   Answered: no. A brokerage account shows what its last update recorded, like every other account.
4. **Does allocation cover the whole net worth, in two levels, with liabilities counted against their class?** That is, real estate counts as property minus mortgage, cash accounts and credit cards count in Cash, and vehicles and their loans in Other, as on the Portfolio tab.
   Answered: yes, as designed above.
5. **What about history before holdings were recorded?**
   Answered: no backfill now. Past snapshots get their allocation from account classes and cash parts (rule 4 above). Past statements can be entered later, as dated entries with holdings, to fill in history.
6. **How do targets get in?**
   Answered: a Set targets action on the allocation tab saves the current targets as a dated set (a snapshot of the targets), and setting them again later adds a new set, so past dates keep being compared with the targets of their time. Typed by hand; there is no target history to import.
7. **Do money market funds count as cash?**
   Answered: yes. A security can be marked as cash-like: it adds to the Cash total and the Cash class.

## Lesson

A lesson in [LEARNING.md](../LEARNING.md) on modelling holdings: why parts stay the balance record and holdings write them (and when storing a derived value is the right trade), why holdings store the statement's values instead of pricing securities, trees of categories with a parent column, and how allocation splits each valuation line so totals stay exact.

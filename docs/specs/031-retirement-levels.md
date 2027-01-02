# 031: Retirement levels

Status: Done
Phase: 3
Depends on: [029 goals](029-goals.md) (built), [PHASE_3_PLAN.md](../PHASE_3_PLAN.md) (step 3)
Last updated: 2027-01-02

## Goal

The owner sees which yearly incomes today's money covers. It replaces the spreadsheet's Retirement tab, keeping what each figure includes.

## Background

- The spreadsheet lists income levels, groups money into sources with a total rate and a cash rate, counts them four ways, and marks by hand how far each level is covered. See [SPREADSHEET.md](../SPREADSHEET.md).
- What there is today, split into asset classes, comes from [spec 017](017-holdings-model.md). Sources were made of goal buckets until [spec 037](037-milestones-from-allocation.md), which also says how the placing was carried over.

## Scope

In: the Retirement screen; editing levels and sources; a command-line load and print.

Out: tax (after-tax figures are typed), inflation, past dates, showing amounts in USD, other people's figures (step 4).

## Design

Pensions and other income are added to what the sources pay: [spec 043](043-pensions.md).

### Sources

A **source** has a name, an optional note, a kind, a **total rate** and a **cash rate**. Kinds:

- **Investment** and **Real estate:** made of asset classes. A class is in one source or none; a second-level class in none follows its parent.
- **Residence** (at most one): made of the accounts picked as the home, such as the property and its mortgage. Those accounts are left out of their classes. Without a residence source the picks are remembered but take nothing out.

A source's value is what its classes (or home accounts) are worth today, placed as Allocation places it, in the dashboard's currency ([spec 032](032-display-currency.md)). It pays `value × rate` a year; a value of zero or less pays nothing. Money in no source pays nothing but counts in net worth.

### Four ways of counting

Each is a running total: its heading after the first starts with "+".

| Way | A year pays |
| --- | --- |
| **Cash income only** | every investment and real estate source × its cash rate |
| **+ Investments** | every investment source × its total rate. No real estate, so no rent |
| **+ Real Estate** | + Investments plus every real estate source × its total rate |
| **+ Primary Residence** | + Real Estate plus the residence × its total rate (sell the home and invest it) |

### Levels

A level has a name, an income a year (above zero) and optionally an after-tax amount a month. Levels are ordered by income. Its status is the first that applies:

| Status | When |
| --- | --- |
| **Cash Only** | Cash income only pays the income |
| **RE Bonus** | + Investments pays it |
| **With Real Estate** | + Real Estate pays it |
| **With Residence** | + Primary Residence pays it |
| **Not Started** | otherwise |

**Next milestones** are worked out: the lowest level that is Not Started (net worth needed counting the residence), and the lowest level that isn't Cash Only (net worth needed on cash income only). With none to show, the card says whether nothing is left to reach or no source pays anything yet.

### Screen

The sidebar gains **Retirement**, after Charts (`/retirement`). Top to bottom (the simulation parts of [spec 048](048-retirement-simulation.md) go between 2 and 3):

1. **Current retirement income** and **Next Milestones**, side by side. The income is what + Real Estate pays today (investments and real estate, the home not sold): a year, and a twelfth of it as a month before tax. Under it are the four ways as four figures, each with its heading and colour. Next Milestones shows how far net worth is toward each.
2. **Income levels:** a small card per level: name, income, after tax a month, status, and at the bottom one progress bar per way (Cash Only, RE Bonus, With Real Estate, With Residence) showing how much of the level's income that way pays today, rounded down and at most 100%. A **+** at the top right adds one. Pointing at a card (or focusing it) shows edit and delete icons. Delete asks first.
3. **Setup: sources, pensions, birth year, inflation:** a section that is closed at first; which way it was left is remembered on this computer. While closed, its heading carries the notes that need action: **Check the sources of: …** and "Add your birth year to count these.". It holds:
   - **Sources:** value, total rate and cash rate. **Edit** turns this into a form: sources (name, note, kind, rates, delete, add), which source each asset class is in, and which accounts are the home. One **Save**. Above the table, **Check the sources of: …** names classes to look at after [spec 037](037-milestones-from-allocation.md)'s change, until a save.
   - Pensions and other income, birth year and inflation ([spec 043](043-pensions.md)).

Without sources and incomes, part 1 is left out.

With a missing exchange rate the screen says which and shows the levels without status.

### Data (migration 0008; every write logged)

| Table or column | Holds |
| --- | --- |
| `retirement_levels` | `name`, `income`, `monthly` (optional), `deleted_at` |
| `retirement_sources` | `name`, `note`, `kind`, `total_rate`, `cash_rate` (fractions as exact text), `sort_order`, `deleted_at` |
| `asset_classes.source_id` | The class's source, nullable (migration 0014; `goal_buckets.source_id` is kept, unused) |
| `accounts.is_home` | 0 or 1 |
| `settings` row `retirement_desired_income` | Written by earlier versions; no longer read. Level incomes are CAD, or marked `USD` (spec 032) |

A rate is a percent from 0 to 100 with at most two decimals. The home takes accounts, not classes. The JSON export gains the two tables and columns (format 6; the class column, format 12).

### Command line

`newt-cli retirement --db <path>` prints the levels, sources and what each way pays. `newt-cli import-retirement <file.toml> --db <path> [--dry-run]` replaces the levels, sources, class placing and home accounts with the file's, after a safety backup (a `desired_income` line from an older file is read and ignored):

```toml
home = ["12 Main St."]

[[level]]
name = "Basics"
income = "30000"
monthly = "2200"

[[source]]
name = "Growth stocks"
kind = "investment"      # investment, real_estate or residence
total_rate = "4"
cash_rate = "1.25"
classes = ["Equities"]
```

An unknown class or account refuses the whole file. `--dry-run` refuses whatever a real run would.

The sample database has made-up levels, sources and a home.

## Acceptance criteria

- [x] Core tests with made-up round numbers: the four ways, statuses, milestones, the home, money in no source, refused input
- [x] Levels, sources and home can be changed on the screen
- [x] `cargo fmt`, `cargo clippy -- -D warnings`, `cargo test --workspace`, `npm run check`, `npm run test` and the flow tests pass
- [x] Docs updated

Manual check by the owner: compare the screen with the spreadsheet's Retirement tab.

## Open questions

None.

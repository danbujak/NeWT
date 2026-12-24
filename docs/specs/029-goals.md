# 029: Goals

On screen, this is the **Milestones** section of **Targets** (`/targets`), and a goal set is called a **milestone**: a dated goal with targets by asset class. The code and the tables keep the names goals and goal sets.

Status: Done
Phase: 3
Depends on: [027 holdings as the only balance record](027-holdings-only-balances.md) (built), [PHASE_3_PLAN.md](../PHASE_3_PLAN.md) (step 1)
Last updated: 2026-12-23

Build plan: [029-goals-plan.md](029-goals-plan.md).

## Goal

The owner sets targets for each bucket by date and sees them all, in one table, against what they have today, without sorting holdings by hand. It replaces the spreadsheet's Goals tab.

## Background

- The spreadsheet has, per year, a target, an actual and a gap for each bucket, grouped, with group totals and net worth, plus a yearly income the buckets would pay. See [SPREADSHEET.md](../SPREADSHEET.md).
- A **bucket** is a group the owner sets a target for, such as "Bonds" or "House fund". Buckets are their own list, separate from asset classes ([spec 017](017-holdings-model.md)).
- Balances are holdings ([spec 027](027-holdings-only-balances.md)). The core works out net worth as lines per account, kind and currency ([spec 005](005-calculations.md)).
- NeWT makes no LLM call. Sorting uses a copied prompt and a pasted answer, as [Paste holdings](020-paste-holdings.md) does.

## Scope

In: the Goals screen; editing buckets and goal sets; sorting by prompt, paste and hand; past years; bringing over the spreadsheet's past figures.

Out (in [BACKLOG.md](../BACKLOG.md) where noted): bucket breakdowns or group totals for far-off years (#48); buckets that change over time (#49); keeping a whole account in one bucket while it has holdings (#50); goal charts and projections (projections are the next phase 3 feature).

## Design

### What gets a bucket

There are two kinds of item:

| Item | Covers |
| --- | --- |
| A **security** (not a currency security or a general one) | That security's value in every account, including money market funds |
| An **account** | Everything else in it: its cash and any general balance, or, for an account without holdings, its whole balance. Debts and property are accounts like any other |

An item has one bucket or none. Sorting is remembered, so more of a sorted security goes to the same bucket in any account. A mortgage follows its property by being put in the same bucket; there is no special rule.

**A new credit card starts in the bucket that holds the cash**, so what is owed on it comes off the cash without being sorted by hand:

- A credit card is an account, added with the account form, whose type is a liability with "credit card" in its name. Loans, mortgages and lines of credit are not.
- The cash accounts are the open asset accounts of a type that holds cash. Cash in a brokerage account doesn't count.
- Only a bucket with a cash account in it can be chosen. A fund sorted by itself into another bucket adds nothing to that bucket, even when a cash account holds it.
- When they are in more than one bucket, the card goes in the bucket with the most of that cash today, in CAD. With nothing in them, or a missing exchange rate, it is the first of those buckets in order.
- When no cash account is in a bucket, the card stays unsorted.
- It is set once, when the card is added. The owner can move it like any item, and accounts that already exist are left as they are.

### Actuals

The actual for a date is that date's net worth ([spec 005](005-calculations.md)), split: for each valuation line, each holding of a real security goes to the security's bucket, and the rest of the line goes to the account's bucket. Value with no bucket is **Not in a bucket yet**. Debts count as negative. All buckets plus "Not in a bucket yet" equal net worth exactly (decimal; any rounding residue goes to the line's last piece). A missing exchange rate is reported as on other screens.

Amounts are in the dashboard's currency, CAD or USD ([spec 032](032-display-currency.md)).

### Goal sets

A **goal set** is what the owner types for one date: a target per bucket, or a net worth total when there are no bucket targets, a rent target, and, once the date has passed, stored actuals. Any date can be picked, and there is one set per date.

- **A set dated before today (passed):** if it has stored actuals, those are shown. Otherwise the actuals are worked out from the last snapshot in the twelve months up to its date, using the buckets items are in now. With neither, the actual is blank.
- So moving an item to another bucket also changes passed sets that are worked out from snapshots, as changing an asset class changes past allocation. Stored actuals never change.
- **A set dated today or later:** compared with today's actual.
- **Gap** is actual minus target; green when zero or above, red below.
- A set's **net worth target** is the sum of its bucket targets. A set with no bucket targets has a typed total.

### Income

Each bucket counts toward retirement income in one of three ways: **Income investment** (the income stocks bucket, at the income rate), **Other investment** (other investment buckets, at the withdrawal rate), or **Not counted**. The two rates are settings, starting at 6% and 4%. Net rental income (rent for a year, minus the rental's costs) is typed: a target and, once passed, an actual in each goal set, and today's figure. Retirement income is rent plus each rate times the sum of its buckets, for targets and for actuals.

### Data (new migrations; every write logged)

| Table or column | Holds |
| --- | --- |
| `goal_buckets` | `name` (unique among live), `group_name`, `description` (optional), `income` (`none`, `income`, `withdrawal`), `sort_order`, `deleted_at` |
| `securities.bucket_id`, `accounts.bucket_id` | The item's bucket, nullable |
| `goal_years` | A goal set's own figures: `date` (unique among live), `net_worth_target`, `rent_target`, `rent_actual` (all optional), `deleted_at` |
| `goal_amounts` | `date`, `bucket_id`, `target`, `actual` (optional; unique live per date and bucket), `deleted_at` |
| `settings` rows | `goals_income_rate`, `goals_withdrawal_rate`, `goals_rent_now` (today's net rental income) |

Money is exact decimal text, in CAD unless marked `USD` (spec 032). The tables are in the JSON export. Sets were once yearly: migration 0007 dates each year's figures 31 December of that year and copies this year's rent actual to `goals_rent_now`. Merging accounts keeps the target account's bucket. Old backups restore with no buckets.

Deleting a bucket is refused while any goal set has a target or stored actual for it (rename it, or clear those first). Otherwise its items become unsorted.

### Screens

The sidebar has **Targets**, after Allocation. Its first section is **Milestones**, with the line "Dated goals with targets by asset class". It starts closed, showing the next milestone's date and net worth target and how many items are not in a bucket; **Back** from Sort holdings returns with it open. With no buckets it says what a bucket is and offers **Edit buckets**.

Open, the section holds **Edit buckets** and then, top to bottom:

1. A banner when anything with a value today is unsorted: how many items and their total, with **Sort holdings** and **Details…**. **Details…** opens a list of those items, each with its accounts, its CAD value and a bucket dropdown that moves it at once.
2. **The goals table:** all goal sets in one table that scrolls sideways, with the row names kept in view. Columns run from the newest date on the left to the oldest on the right: the sets still to come (**Target**, **Gap** against today), **Today** (**Actual**), then the passed sets (**Target**, **Actual**, **Gap** each, with where the actuals come from). It opens with the next set and today in view. Each date's columns are a box of their own, with a shaded heading and a gap before the next, and there is room above **Yearly income**. Passed sets are greyed slightly and stay easy to read; **Today** and the next set (the earliest dated today or later) are tinted and outlined in the accent colour; later sets have no tint. Rows are buckets under their groups (a group row shows its totals, "N% of net worth" today and, under each target, the share the set gives the group), "Not in a bucket yet" (when not zero), net worth, then **Yearly income**: net rental income, the income rate line, the withdrawal rate line and retirement income.
3. **What is in each bucket:** closed until its title is clicked; each bucket's items with a value today, each with a dropdown to move it (including "No bucket").

**Editing** is one column at a time:

- Each date's heading, and **Today**'s, has its own **Edit**. It makes that column's typed figures fields in their cells: for a goal set, its date, bucket targets, the net worth total when there are no bucket targets, the rent target, and for a passed set the actuals (an empty one shows the snapshot's figure) and rent actual; for **Today**, today's rent. The other columns' **Edit**, **Add milestone** and **Edit buckets** wait until it is done.
- **Save** in the heading writes that column only; **Cancel** drops what was typed. Sums, gaps and shares, in every column they affect, follow what is typed; while a figure or date can't be read yet, the last ones stay. Empty means no figure.
- A stored set being edited has **Delete**, which asks "Delete this milestone?" and removes it on a second **Delete**; **Keep** goes back.
- **Add milestone**, above the table, asks for a date and adds an empty column in edit mode. A date that already has a set is refused. The set is stored on **Save**, even if left empty.

**Edit buckets:** add, rename, reorder and delete buckets; for each, its group (typed, with existing groups offered), a few words on what belongs in it, and how it counts toward income. The two rates are edited here. Groups appear in the order of their first bucket.

### Sorting

**Sort holdings** shows, on one page:

1. The buckets, with a link to Edit buckets.
2. **Copy prompt.** The prompt names the buckets (name, group, description) and lists the unsorted items, numbered. A security gives its name, symbol, kind and asset class. An account gives its name, institution, account type and account group, marked as cash when it has holdings. It never contains amounts, units, ownership or account numbers; the screen says so.
3. **Paste its answer:** a JSON list, `[{"item": 1, "name": "Example dividend fund", "bucket": "Income stocks"}]`. Text around the list is ignored, as in spec 020. **Convert** reads it. Item and bucket names match ignoring capitals and the changes a chat app makes when copying: curly or straight quotes, long dashes or hyphens (with or without spaces around them), extra, unusual or invisible spaces, and ®, ™, © and ℠. A wrong number, a name that doesn't match the numbered item (the list changed since copying) or an unknown bucket leaves that item unfilled, with the reason shown.
4. **Check and save:** every unsorted item with its accounts and a bucket dropdown, filled from the answer. The dropdowns work without any paste. Above **Save**, the page says how many items have no bucket and lists each with why (the answer's problem, **Not in the answer**, or **No bucket picked**). After reading an answer it also says, beside the paste box, how many have a bucket and that nothing is saved yet. Save writes the chosen ones in one write; the rest stay unsorted.

### Past figures from the spreadsheet

`newt-cli import-goals <file.toml> --db <path> [--dry-run]`, run by an agent for the owner. The file is private and never committed.

```toml
[[bucket]]
name = "Bonds"
group = "Investments"
income = "withdrawal"

[[year]]
year = 2025
rent_target = "6000.00"
rent_actual = "6000.00"
net_worth_target = "900000.00"   # only for a year with no bucket targets

[year.buckets]
"Bonds" = { target = "70000.00", actual = "60000.00" }
```

A `[[year]]` entry is the goal set of 31 December of that year; `date = "2027-06-30"` in place of `year` names any other date. Buckets are matched by name, ignoring case; existing ones are left as they are. A bucket the file names that isn't there is reported, and the import is refused unless `--create-buckets` is given, so a different spelling can't make a second bucket. The figures of each set listed are replaced, in one write, after a safety backup: a figure the file leaves out of a listed set is removed, and a set left with none is deleted. The rent actual of a set not yet passed is kept. An `actual` for a date from today on is refused. `--dry-run` lists the buckets matched, missing and not named, and every figure that would be added, replaced or removed. A file that changes nothing writes nothing.

### Built so far

All five PRs of the [build plan](029-goals-plan.md). PR A: the buckets tables, Edit buckets (without the income setting), "What is in each bucket", today's actuals and the unsorted banner. PR B: the Sort holdings page (`/targets/sort`), which the banner opens. Choices made while building:

- A bucket's group may be left empty. **Up** and **Down** move a bucket within its group; at the top or bottom of the group, the whole group moves past its neighbour.
- Amounts on this screen are whole dollars, as in the design.
- The prompt leaves out an account's last digits, and any number of six or more digits (also one written with spaces or hyphens), from account, security, institution and group names. Text the owner typed for buckets and types goes as typed, and the whole prompt is shown before copying. The answer repeats the name as the prompt gives it.
- An answer line without a name is not filled. Two lines that disagree about one item leave it unfilled. An item the answer leaves out says so and keeps what was picked.
- **Edit buckets** opens on the sorting page itself. Saving returns to Goals.

PR C: the target tables and the delete rule. PR D: the income setting of each bucket, the two rates and **Yearly income**. PR E: stored actuals and `import-goals`.

The separate yearly tables and the **Edit targets** form of PRs C to E were then replaced by the one goals table above. A single **Edit** for the whole table was later replaced by one for each column. Choices made while building:

- A figure of 1,000,000,000,000,000 or more is refused. Money fields show a `$` inside them, the table says once which currency the amounts are in, and a pasted `$` or thousands separators are accepted.
- A group's target adds up the buckets that have one, and is blank when none does. Figures that aren't there are blank; a gap is always signed (`+0` when on target).
- While a bucket has a target, the net worth total is not a field, and saving drops a total typed earlier.
- The stored actuals of a set not yet passed are never shown or changed.
- A set has stored actuals when any bucket has one. Its net worth actual is then their sum, and a bucket without one is blank.
- A rate is a percent from 0 to 100 with at most two decimals, stored as an exact fraction, with its own **Save rates** button in **Edit buckets**. An income line's target adds up the buckets that have one, and retirement income adds up the lines that have a figure. When no bucket counts, the screen says "No income buckets." and links to **Edit buckets**.
- Only an item with a value today can be moved between buckets. Something sold or emptied before it was sorted stays in "Not in a bucket yet" in a set worked out from a snapshot; typing that set's actuals is the way round it ([backlog #51](../BACKLOG.md)).

## Acceptance criteria

- [x] For any date, the buckets plus "Not in a bucket yet" equal net worth, with securities held in two accounts, cash, a money market fund, a debt, partial ownership and two currencies.
- [x] A passed goal set shows stored actuals if any, else the last snapshot in the year up to its date with today's sorting, else blank.
- [x] Gaps, group shares and income match worked examples with made-up round numbers.
- [x] The prompt contains no amount, units or account number; a bad answer (not JSON, unknown bucket, wrong number or name) saves nothing and says why.
- [x] Every typed figure can be edited in place, one column at a time; a goal set can be added for any date, moved to another and deleted; a bucket with figures can't be deleted.
- [x] `import-goals` brings in a made-up file; `--dry-run` writes nothing.
- [x] A new credit card goes in the bucket with the most cash; loans and lines of credit, and accounts that already exist, don't move.
- [x] The sample database has made-up buckets and targets.
- [x] `cargo fmt`, `cargo clippy -- -D warnings`, `cargo test --workspace`, `npm run check`, `npm run test` and the flow tests pass.
- [x] Docs updated (ARCHITECTURE, DECISIONS, NEXT_STEPS, AGENTS.md command table).

Manual check by the owner: compare the Goals table with the spreadsheet's Goals tab for this year, next year, a past year and a far-off year; then add a goal set for a mid-year date, edit it in place and delete it.

## Open questions

None.

## Lesson

None for now (lessons are paused).

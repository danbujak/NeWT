# 037: Net worth milestones filled from target allocation

Status: Ready
Phase: 3
Depends on: [023 set targets](023-set-targets.md), [029 goals](029-goals.md), [031 retirement levels](031-retirement-levels.md)
Last updated: 2026-12-24

## Goal

The target allocation is the one mix the owner maintains. A milestone is a date and a net worth, and NeWT works out what each asset class should then hold, so Targets and Allocation can't disagree. This replaces goal buckets.

## Background

- Allocation and its targets: [spec 017](017-holdings-model.md), [022](022-allocation-tab.md), [023](023-set-targets.md). Classes form two levels and are edited in Settings.
- Goals have their own buckets, with typed amounts ([spec 029](029-goals.md)). Retirement sources are made of those buckets ([spec 031](031-retirement-levels.md)). Two groupings of the same money drift apart.

## Scope

In: milestone targets by asset class; the new milestones table; retirement sources by class; removing buckets from the screens, and yearly income with them (Retirement is the one place for income).

Out: any change to the Allocation screen, which keeps Set targets, target amounts, To move and its bars; automatic sorting of holdings into classes.

## Design

### Milestones table

The section of Targets is **Net worth milestones**. Its rows are the asset classes, as Allocation lists them, then Unclassified when it has value, then Net worth.

Every column is one milestone with **Target**, **Actual** and **Gap** (actual minus target), newest on the left. There is no separate Today column. A milestone's editable figures are its date and net worth.

- **Class target:** the class's share times the milestone's net worth. A second-level class is its share of its parent's target. Amounts are whole dollars, and the rounding remainder goes to the largest shares so that rows add up to the total above them. A class with no share has a blank target. Debts are netted inside their class, as on Allocation.
- **Which shares:** a milestone dated today or later uses the target set in force today, so changing the targets updates every coming milestone. A passed one uses the set in force on its date, and is blank when there is none.
- **Coming milestones:** actual is today's allocation. The header shows a progress bar (today's net worth over the target) and the time left.
- **The next milestone** (the earliest dated today or later) is highlighted. Its gaps are coloured and carry Allocation's bar, with the same thresholds. Gaps of later milestones are grey.
- **Passed milestones:** class actuals come from the last snapshot in the twelve months up to the date. Net worth actual is that snapshot's, or else the sum of the stored bucket actuals. Only the net worth gap is coloured. The header shows the share of the target reached.

A milestone's typed net worth wins over the sum of any old bucket targets. A milestone that has only bucket targets uses their sum until a total is typed.

### Old typed figures

Nothing is deleted. Bucket targets and actuals, rental income figures and the two income rates typed earlier stay in the database and the export, and the bucket and rental figures show in a closed, read-only section, **Earlier typed targets**, under the table. The section is left out when there are none.

### Retirement sources by class

A source of kind investment or real estate is made of asset classes. A class is in one source or none, and a second-level class in none follows its parent. Money counts in the class Allocation puts it in, so uninvested brokerage cash is in Cash and a debt is netted in its class. The home stays a list of accounts, whose value is taken out of their classes. `import-retirement` takes `classes` in place of `buckets`.

### Migration

A new column, `asset_classes.source_id` (migration 0013). It is filled from the buckets once, when the database is opened:

- A class gets a source when at least 99% of its money today that is in a bucket is in that one source (balances at face value), so a few dollars of stray cash don't leave it without one. A class with no money today goes by its live securities.
- A parent class is left empty if a class below it holds bucketed money and gets no source of its own, since that class would follow the parent.
- Money in no bucket is not considered, so it starts counting when its class gets a source.
- Empty balances and holdings don't count. Exchange rates don't matter, so a missing one changes nothing.

The result can differ from what buckets gave: a class holding money from two sources is left empty (splitting it into two second-level classes and sorting the securities into them gives the old result back), money in no bucket can start counting, and brokerage cash follows the Cash class. The Retirement screen names every class with more than 1% of its money counting differently (**Check the sources of: …**) until the sources are saved.

Bucket tables and columns are kept. The export format number goes up.

### Removed

Edit buckets, Sort holdings, What is in each bucket, the unsorted banner, the rule that puts a new credit card in a bucket, and yearly income on milestones with its rates and rent fields.

## Build plan

Two PRs, in order, each leaving the app working.

1. **Retirement sources by class.** The migration, the Retirement screen and `import-retirement`. A core test shows that made-up data placed by bucket gives the same source values, pay and level statuses once placed by the matching classes.
2. **Milestones by class.** The table above, Earlier typed targets, and removing the bucket screens. The sample database gets Bonds and Income stocks classes, a target set and milestones. Specs 029 and 031 are updated to match.

## Acceptance criteria

- [ ] Changing the target set changes the class targets of every coming milestone, and no passed one that has an earlier set.
- [ ] Class targets add up to their parent and to net worth exactly, with shares that don't divide evenly.
- [ ] Actuals add up to net worth, matching Allocation on the same date.
- [ ] Figures typed before this change are still shown and exported.
- [x] Retirement results match before and after for equivalent placing.

Manual check by the owner: make Bonds and Income stocks classes, set targets, then compare the next milestone with Allocation and check the Retirement screen.

## Open questions

None.

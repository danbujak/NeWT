# 037: Net worth milestones filled from target allocation

Status: Done
Phase: 3
Depends on: [023 set targets](023-set-targets.md), [029 goals](029-goals.md), [031 retirement levels](031-retirement-levels.md)
Last updated: 2026-12-28

## Goal

The target allocation is the one mix the owner maintains. A milestone is a date, a net worth and an optional note, and NeWT works out what each asset class should then hold, so Targets and Allocation can't disagree. This replaces goal buckets.

## Background

- Allocation and its targets: [spec 017](017-holdings-model.md), [022](022-allocation-tab.md), [023](023-set-targets.md). Classes form two levels and are edited in Settings.
- Goals have their own buckets, with typed amounts ([spec 029](029-goals.md)). Retirement sources are made of those buckets ([spec 031](031-retirement-levels.md)). Two groupings of the same money drift apart.

## Scope

In: milestone targets by asset class; the new milestones table; retirement sources by class; removing buckets from the screens, and yearly income with them (Retirement is the one place for income).

Out: any change to the Allocation screen, which keeps Set targets, target amounts, To move and its bars; automatic sorting of holdings into classes.

## Design

### Milestones table

The sidebar has **Targets**, after Allocation. Its first section is **Net worth milestones**. It starts closed, showing the next milestone's date and net worth.

Open, it holds **Add milestone**, then one table that scrolls sideways with the row names kept in view. The rows are the asset classes, as Allocation lists them (second-level classes and "(not split)" indented under their parent; "(not split)" only when a class below that parent is listed too), then Unclassified when it has value, then Net worth, then **Note** when any milestone has one. A class is listed when it has a target or a value in any column. Each row name shows its share in the targets in force today ("50%", or "60% of Equities").

Every column group is one milestone with **Target**, **Actual** and **Gap** (actual minus target, always signed), newest on the left. There is no separate Today column. It opens with the next milestone beside the row names. Amounts are whole dollars in the dashboard's currency ([spec 032](032-display-currency.md)).

- **Heading:** every milestone has the same three lines: the date and net worth target with Edit at the right; a bar of the share of the goal reached; then how far it has got in words ("95% of goal", with the time left for one still to come) and, at the right, the goal ("+$50,000 from Dec 2026", see below). The earliest has none, nor does one with no target or nothing to start from. A passed milestone with nothing to compare says why in place of the share.
- **Class target:** Allocation's calculation ([spec 023](023-set-targets.md)) on the milestone's net worth: a class's share of it, and a second-level class's share of its parent's target (a milestone has no holdings of its own, so this is Allocation's rule for a parent holding nothing). Each amount is rounded down and the dollars left over go to the largest, so rows add up to the row above them. A class with no share has a blank target, and there are none unless the net worth target is above zero.
- **Estimated actuals:** a passed milestone with no recorded class figures reads its snapshot with the past mix filling what is Unclassified ([spec 040](040-past-mix.md)). The actuals and gaps of classes that include such money read "≈ 1,200". Targets and net worth are not estimates.
- **Recorded by class:** a passed milestone can hold its own target and actual for any asset class, typed or worked out before milestones existed. When it has any, those are what its class rows show (nothing is calculated, and a class without one is blank), and net worth actual is the sum of the stored bucket actuals, or else of the top-level class actuals. A figure marked as estimated reads "≈ 1,200" (its target, actual and gap), with "≈ Estimate" under the table. There is no screen to type them; they are written through the core (`save_goal_set`). Editing, moving and deleting the milestone keep, move and delete them, and a class with figures can't be deleted.
- **Which shares:** a milestone dated today or later uses the target set in force today, so changing the targets updates every coming milestone. A passed one uses the set in force on its date, and is blank when there is none. With no set in force today the screen says "No targets set on Allocation."
- **Coming milestones:** actual is today's allocation. The header shows a progress bar (the share of the goal reached), that share as a percentage and the time left (days under 60, whole months under 24, then whole years).
- **The goal** is the step from where the milestone before left off to this target. A passed milestone leaves off at the net worth it reached (its target when there is none), and one still to come at its target. From 500,000 to a target of 750,000 the goal is 250,000, so a net worth of 750,000 is 100% of it and 1,000,000 is 200%. The share is worked out with every amount at today's exchange rate, so it is the same in either currency. It never reads below 0%, and a figure short of the target never reads 100%. The earliest milestone, one with nothing before it to start from, and one whose target is not above the start have no step: they read "$500 to go" (a passed one "$500 short"), "$500 over target" or "Target reached", and the bar is the share of the whole target.
- **Over is good here.** On the next milestone, a class over its target has a solid green bar and a green gap, where Allocation shows it red as something to sell. A net worth gap of zero or more is green in every column.
- **The next milestone** (the earliest dated today or later) is highlighted. Its class gaps are coloured, and it has a fourth column, **Off target**, with Allocation's bar (the same thresholds below the target) and how far off the class is ("7% under", "12% over", "On target"): a percentage of the target amount, rounded to a whole percent, or "Target is zero" when something is held against a zero target. Gaps of later milestones are grey.
- **Passed milestones:** class actuals come from the last snapshot in the twelve months up to the date, shown on hovering its Actual heading ("Snapshot of …", or "No snapshot", which leaves them blank). Net worth actual is that snapshot's, or else the sum of the stored bucket actuals. Only the net worth gap is coloured.

**Editing** is one milestone at a time:

- **Add milestone** asks for a date, a net worth and a note. A net worth is required, and a date that already has a milestone is refused.
- **Edit** in a heading turns that milestone's date, net worth and note into fields. The targets follow what is typed. **Save** writes it, **Cancel** drops what was typed, and **Delete** asks first ("Delete this milestone?", adding "and its typed targets" when the date has old typed figures, which go with it).
- A typed net worth wins over the sum of old bucket targets. A milestone that has only bucket targets uses their sum, shown as the empty field's hint; clearing a typed net worth goes back to it.
- A net worth keeps the currency it was typed in; one left as shown is not rewritten.

### Old typed figures

Nothing is deleted by the change. Bucket targets and actuals, rental income figures and the two income rates typed earlier stay in the database and the export, and the bucket and rental figures show in a closed, read-only section, **Earlier typed targets**, under the table. The section is left out when there are none. It has a Target and an Actual column per date, newest first, with the buckets under their group names, net rental income, and today's typed net rental income.

The figures stay where [spec 029](029-goals.md) put them (`goal_years`, one row per milestone date, and `goal_amounts`). Migration 0015 adds `goal_years.notes`, the milestone's note, which is in the JSON and CSV exports (format 13). `newt-cli import-goals` keeps a milestone's note. Migration 0016 adds `goal_classes` (date, asset class, target, actual, estimated), also exported (format 14) and kept by `import-goals`.

### Retirement sources by class

A source of kind investment or real estate is made of asset classes. A class is in one source or none, and a second-level class in none follows its parent. Money counts in the class Allocation puts it in, so uninvested brokerage cash is in Cash and a debt is netted in its class. The home stays a list of accounts, whose value is taken out of their classes. `import-retirement` takes `classes` in place of `buckets`.

### Migration

A new column, `asset_classes.source_id` (migration 0014). It is filled from the buckets once, when the database is opened:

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
2. **Milestones by class.** The table above, Earlier typed targets, and removing the bucket screens. The sample database gets a Bonds class, Income stocks under Equities, target sets and milestones. Specs 029 and 031 are updated to match.

## Acceptance criteria

- [x] Changing the target set changes the class targets of every coming milestone, and no passed one that has an earlier set.
- [x] Class targets add up to their parent and to net worth exactly, with shares that don't divide evenly.
- [x] Actuals add up to net worth, matching Allocation on the same date.
- [x] Figures typed before this change are still shown and exported.
- [x] Retirement results match before and after for equivalent placing.

Manual check by the owner: make Bonds and Income stocks classes (Income stocks may sit under the stocks class), set targets, then compare the next milestone with Allocation and check the Retirement screen.

## Open questions

None.

# Phase 3 build plan

Last updated: 22 Dec 2026. Status: agreed (order, and the outline of Goals). Each step starts only when the owner says go.

This is the map of phase 3 (planning). It has four features, designed and built **one at a time**, in this order. Only Goals is designed; each of the others is designed with the owner when its turn comes. Each feature gets its own spec in [specs/](specs/) before it is built, and where a spec and this doc disagree, the spec wins.

## The steps

| Step | Feature | Replaces in the spreadsheet | Status |
| --- | --- | --- | --- |
| 1 | **Goals:** targets per bucket and year, against the actual | Goals tab | Outline below |
| 2 | **Projections:** net worth carried forward, with a coast curve (no further savings) | Target tab | Not designed |
| 3 | **Retirement levels:** which yearly incomes your money covers, at a safe withdrawal rate | Retirement tab | Not designed |
| 4 | **Comparisons:** other people you track, from numbers entered by hand | Target tab's comparison column | Not designed |

## Step 1: Goals

### What you see

A Goals screen:

- A table of buckets, grouped (for example investments, cash, property), for this year and next: **target**, **actual**, **gap** (actual minus target), and next year's target with what is still to go. Group totals show their share of net worth, actual and target. The last row is net worth.
- **Far-off years** can have totals only, with no bucket breakdown.
- **Yearly income** the buckets would pay: rental cashflow (typed), a percentage of the income stocks bucket, and a percentage of the other investment buckets. The percentages can be changed; they start at the spreadsheet's 6% and 4%.
- What is in each bucket, where any item's bucket can be changed.

### Buckets and sorting

- A **bucket** is a group you set a target for, such as "Bonds" or "House fund". The owner types the list: a name, a group and optionally a few words on what belongs in it. Buckets are their own list, separate from asset classes.
- What gets a bucket: each security (so the same fund follows in every account), each account's cash, and each account without holdings, including property and debts. Nothing has to be sorted by hand.
- **Sort holdings** works like [Paste holdings](specs/020-paste-holdings.md): NeWT supplies a prompt with the buckets and the unsorted items (names, kinds and asset classes only, never amounts or account numbers), the owner pastes it into an LLM they already use, pastes the JSON answer back, checks it in a table and saves. NeWT makes no LLM call. Every choice can also be picked or changed by hand.
- The first time, the list holds everything; after that, only new items. Unsorted value still counts in net worth and shows as **Not in a bucket yet**, so the rows add up.

### Years and history

- A finished year's actual is the last snapshot of that year.
- The spreadsheet's past targets and actuals are brought over once. NeWT can't work out old bucket values itself, because it has no holdings from then, so those actuals are stored as typed.
- The yearly net worth targets are what step 2 plots on its projection chart, and step 3 reuses the same buckets, so both build on this data.

### For the spec to settle

The tables and migration; how the past targets and actuals are brought in (no real numbers in the repository); how a mortgage follows its property; whether changing an item's bucket changes past years that are computed from snapshots.

### How it is tested

Core tests for the bucket sums (every bucket plus "Not in a bucket yet" equals net worth), gaps, frozen years and reading the pasted answer; component tests for the two screens; then the owner checks against the spreadsheet's Goals tab.

## Later phases

Income, tax and savings rate tracking, and reading statements with a built-in LLM, are not part of this plan.

# Phase 3 build plan

Last updated: 23 Dec 2026. Status: agreed (order, and the outlines of Goals and Projections). Each step starts only when the owner says go.

This is the map of phase 3 (planning). It has four features, designed and built **one at a time**, in this order. Each is designed with the owner when its turn comes. Each feature gets its own spec in [specs/](specs/) before it is built, and where a spec and this doc disagree, the spec wins.

## The steps

| Step | Feature | Replaces in the spreadsheet | Status |
| --- | --- | --- | --- |
| 1 | **Goals:** targets per bucket and year, against the actual | Goals tab | [Spec 029](specs/029-goals.md), built |
| 2 | **Projections:** net worth carried forward, with a coast curve (no further savings) | Target tab | [Spec 030](specs/030-projections.md), built |
| 3 | **Retirement levels:** which yearly incomes your money covers, at a safe withdrawal rate | Retirement tab | Built, [spec 031](specs/031-retirement-levels.md) |
| 4 | **Your own series:** dated values typed by hand, plotted beside net worth | Target tab's comparison column | Built, [spec 033](specs/033-series.md) |

Since these steps were built, Goals is the Milestones section of **Targets**, the series are kept there too, and the Projection screen is **Charts**. The specs describe the screens as they are now; the outlines below are the plan as agreed.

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

### Spec and build

[Spec 029](specs/029-goals.md) settles the details, including the tables, how past figures come in and how re-sorting affects past years. Its [build plan](specs/029-goals-plan.md) splits the work into five small PRs.

## Step 2: Projections

[Spec 030](specs/030-projections.md) settles the details.

### What you see

A Projection screen:

- One chart of net worth by year:
  - **Actual**, from your history.
  - **Still saving:** today's net worth carried forward, adding your yearly saving.
  - **Coast:** what you get if you stop saving today and your money just grows.
  - **Original plan:** a faint line from the plan you started with, to show how far ahead or behind you are.
  - **Yearly goals:** the net worth targets from Goals, as points at the end of their year.
  - **Target:** a flat line at the amount you type.
- A switch picks how many years ahead the chart looks: 1, 3, 5, 10 or 20.
- The year (and your age) when you reach the target, both still saving and coasting.
- Three fields to play with: **Target**, **Saving per year** and **Growth per year**. The chart follows as you type.
- Under **Details...**: the original plan's start year, starting amount, yearly saving and growth, and your birth year.

### How it works

- Both forward lines start from the latest net worth, so they move with each update.
- Growth compounds yearly. Inflation is not included, as in the spreadsheet.
- Amounts follow the dashboard's CAD/USD switch.
- The target is typed. It is not worked out from a retirement income; that belongs to step 3.
- Lines typed by hand, such as another person's figures, belong to step 4.

## Step 4: Your own series

[Spec 033](specs/033-series.md) settles the details. A series has a name and dated values; it is plotted on the Projection chart and used in no calculation.

## Later phases

Income, tax and savings rate tracking, and reading statements with a built-in LLM, are not part of this plan.

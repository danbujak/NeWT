# Phase 2 build plan

Last updated: 21 Dec 2026. Status: agreed (steps); each step starts only when the owner says go.

This is the map of phase 2 (holdings and allocation, see the [README](../README.md)): the steps, what each adds, the order they are built in and how each is tested. Each step gets its own spec in [specs/](specs/) before it is built. The data model for the whole phase is [spec 017](specs/017-holdings-model.md); the later specs build it. Where a spec and this doc disagree, the spec wins and this doc gets fixed.

## What phase 2 delivers

By the end of phase 2, NeWT replaces the spreadsheet's Portfolio tab and the holdings half of the quarterly check-in:

- Each brokerage account can list what it holds (securities and cash, each in its own currency), and the account's balance comes from those holdings.
- Prices are fetched for the date you update, so updating a brokerage account is mostly confirming quantities.
- Every account's value is placed in an asset class (two levels, for example Stocks, then US equity), so allocation covers the whole net worth: investments, real estate, cash and other assets.
- Target allocations are set as dated sets, and the dashboard and every snapshot show actual allocation against the targets in force on that date.
- The dashboard gets the spreadsheet's remaining Summary charts plus allocation charts, and you choose which charts it shows.

## How phase 2 is run

Phase 2 is run one step at a time, unlike phase 1's milestones. The owner says go before each step starts, and checks each step by hand before the next one starts. Inside a step, the usual workflow in [AGENTS.md](../AGENTS.md) applies: spec (and a build plan for a large step), one PR per spec, tests and CI, a fresh reviewer, merge, then the lesson.

## The steps

| Step | What it adds | Spec | Depends on | What you can do at the end |
| --- | --- | --- | --- | --- |
| 1. Plan and data model | This plan and the holdings data model: asset classes, securities, prices, holdings on entries, how holdings set an entry's parts, how every account's value is classified, dated targets, and folding a separate cash account into its main account. Docs only. | [017](specs/017-holdings-model.md) | Phase 1 | Read the model and answer its open questions |
| 2. Holdings core | The migration for spec 017's tables, the domain types and validation in `newt-core`, saving an entry with holdings (parts written from the holdings in the same write), allocation as of any date, merging one account into another with its history (used to fold a brokerage's separately kept cash account into its main account), and CLI commands to list securities, holdings and allocation. No screen changes. | 018 | 017 | Run `newt-cli holdings` and `newt-cli allocation --as-of <date>` on your database; merge a separate cash account and see net worth unchanged at every snapshot |
| 3. Holdings screens | Lists screens for asset classes and securities, an account's holdings on its account screen (add, edit, history), each account's asset class on the account form, and holdings rows on Update all, where quantities carry forward from the last update and the row's total is checked against the statement. | 019 | 018 | Enter the holdings of each brokerage account and update them in Update all |
| 4. Automatic prices | Fetches the closing price of each security for a date from a price provider (chosen in that spec), stores it with its source and date, lets you override it by hand, and falls back to typing when offline, the same pattern as the Bank of Canada rates in [spec 009](specs/009-fx-fetch.md). Update all fills in the prices. | 020 | 019 | Open Update all and see each holding priced for the date, ready to save |
| 5. Target allocation | A Targets screen to set the share of each asset class as a dated set, view past sets, and add a new set when targets change. Replaces the target column of the Portfolio tab. | 021 | 018 | Enter your current targets and see their history |
| 6. Allocation view | Allocation against targets on the dashboard (today) and for each snapshot (on its date, against the targets in force then), as percentages and amounts, with the amount to move to reach each target. | 022 | 019, 021 | See today's allocation and past snapshots' allocation against targets |
| 7. Charts | The spreadsheet's Summary charts not yet in NeWT (year-over-year growth over time, assets with appreciation stacked, the breakdown by asset class), allocation charts (share by asset class, allocation over time), and choosing which charts the dashboard shows ([BACKLOG.md](BACKLOG.md) #7). | 023 | 022 | Pick your dashboard charts and see allocation over time |

Spec numbers for steps 2 to 7 are the expected next numbers; each is assigned when its spec is written. A step whose spec is large (likely 2, 3 and 6) also gets a build plan next to it, as in phase 1.

## Build order

```
017 plan and data model (docs)
 └─ 018 holdings core
     ├─ 019 holdings screens
     │   └─ 020 automatic prices
     └─ 021 targets
         └─ 022 allocation view (needs 019 and 021)
             └─ 023 charts
```

Steps 4 and 5 don't touch the same files and could run side by side, but phase 2 is run one step at a time, in the order above, so the owner can check each step.

## How it is tested

The kinds of tests are the same as phase 1's ([PHASE_1_PLAN.md](PHASE_1_PLAN.md), "How it is tested"), with made-up data only.

| Step | Main tests |
| --- | --- |
| 2 | One test per rule in spec 017's "Rules the core enforces" showing a bad write is rejected and nothing is saved. Saving holdings writes the matching parts and their `changes` rows in one transaction. Every worked example in spec 017 as a test with its numbers. Net worth at every date is unchanged by merging two accounts. Allocation rows add up to net worth. CLI tests for the new commands. |
| 3 | Component tests for each new screen and form, including errors from the core; a flow test updating a holdings account in Update all; core tests for any new screen reads. |
| 4 | The provider's answer parsed from saved samples (no network in tests); weekends and holidays use the previous trading day; offline falls back to typing; a typed price is never replaced by a fetch. |
| 5 | A set whose shares don't add up is refused; the set in force on a date is the latest one on or before it; deleting a set brings back the one before. |
| 6 | Allocation at a past snapshot uses the targets in force on its date; when every class with value has a target and nothing is Unclassified, the top-level amounts to move add up to zero; accounts with no class show as Unclassified. |
| 7 | Each chart gets the right series from made-up data; the chosen charts are kept per computer. |

## Lessons alongside

Each step gets a lesson once its spec merges, written by the lessons thread as in phase 1 (see [LEARNING.md](LEARNING.md)). Step 1's lesson covers modelling holdings: why parts stay the balance record, why prices used are stored with the holding, and trees of categories (asset classes).

## Answered questions

Kept with their answers so the reasoning stays with the plan.

1. **Is cash a holding?** Answered by the owner: yes. Cash in a brokerage account is listed with the other holdings, one cash holding per currency, so a brokerage account's holdings add up to its whole balance.
2. **What happens to an account that only held a brokerage's cash, kept separately from that brokerage's investments?** Answered by the owner: it is folded into the main account in phase 2, keeping its history as cash parts of the main account. Step 2 builds the merge.
3. **Do parts stay?** Answered by the owner: yes. Parts stay the balance record for every entry, and where an entry has holdings, its parts are worked out from them.
4. **Where do charts go?** Settled when the steps were agreed: charts, including the spreadsheet's other Summary charts and choosing the dashboard's charts, are step 7, after the allocation view, because the allocation charts need holdings and targets. Charts that don't need holdings could move earlier if the owner asks.

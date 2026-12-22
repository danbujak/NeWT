# Phase 2 build plan

Last updated: 22 Dec 2026. Status: agreed (steps); each step starts only when the owner says go.

This is the map of phase 2 (holdings and allocation, see the [README](../README.md)): the steps, what each adds, the order they are built in and how each is tested. Each step gets its own spec in [specs/](specs/) before it is built. The data model for the whole phase is [spec 017](specs/017-holdings-model.md); the later specs build it. Where a spec and this doc disagree, the spec wins and this doc gets fixed.

## What phase 2 delivers

By the end of phase 2, NeWT replaces the spreadsheet's Portfolio tab and the holdings half of the quarterly check-in:

- Each brokerage account can list what it holds (securities and cash, each in its own currency, each with its value from the statement), and the account's balance comes from those holdings.
- Every account's value is placed in an asset class (two levels, for example Equities, then US equity), so allocation covers the whole net worth: investments, real estate, cash and other assets.
- An allocation tab shows allocation today and at every snapshot, and Set targets on it saves the targets as a dated set, so each date is compared with the targets in force then.
- The dashboard gets the spreadsheet's remaining Summary charts plus allocation charts, and you choose which charts it shows.

NeWT doesn't fetch security prices: holdings are entered as values from statements, typed in or pasted as JSON that the owner's own LLM made from a statement ([spec 020](specs/020-paste-holdings.md)). NeWT itself makes no LLM call; reading a statement file with the built-in LLM comes in a later phase (3 or 4, chosen when those phases are planned) and reuses the same JSON format.

## How phase 2 is run

Phase 2 is run one step at a time, unlike phase 1's milestones. The owner says go before each step starts, and checks each step by hand before the next one starts. Inside a step, the usual workflow in [AGENTS.md](../AGENTS.md) applies: spec (and a build plan for a large step), one PR per spec, tests and CI, a fresh reviewer, merge, then the lesson.

## The steps

| Step | What it adds | Spec | Depends on | What you can do at the end |
| --- | --- | --- | --- | --- |
| 1. Plan and data model | This plan and the holdings data model: asset classes, securities, holdings on entries (values from statements), how holdings set an entry's parts, how every account's value is classified, dated targets, and folding a separate cash account into its main account. Docs only. | [017](specs/017-holdings-model.md) | Phase 1 | Read the plan and the model |
| 2. Holdings core | The migration for spec 017's tables, the domain types and validation in `newt-core`, saving an entry with holdings (parts written from the holdings in the same write), allocation as of any date, merging one account into another with its history (used to fold a brokerage's separately kept cash account into its main account), and CLI commands to list securities, holdings and allocation. No screen changes. | [018](specs/018-holdings-core.md) (done) | 017 | Merge the separate cash account and see net worth unchanged at every snapshot; the holdings and allocation commands work on your database |
| 3. Holdings screens (built) | Lists screens for asset classes and securities, an account's holdings on its account screen (add, edit, history), each account's asset class on the account form, and, on the entry form, a Statement total check of the holdings (Update all, where this was first built, was replaced by [spec 026](specs/026-inline-balance-update.md)). | [019](specs/019-holdings-screens.md) | 018 | Enter the holdings of each brokerage account and update them from the entry form |
| 4. Paste holdings (built) | A **Paste holdings** box on the entry form: paste the JSON your own LLM made from a statement (using a prompt NeWT supplies), review the lines, and save. Unknown securities are created after you pick a class once. NeWT makes no LLM call. | [020](specs/020-paste-holdings.md) | 019 | Update a brokerage account by pasting its statement |
| 5. Allocation tab (built) | An allocation tab: allocation by asset class today and at each snapshot, as percentages and amounts, at both levels. | [022](specs/022-allocation-tab.md) | 020 | See today's allocation and past snapshots' allocation |
| 6. Set targets (built) | Set targets on the allocation tab: the share of each asset class, saved as a dated set (a snapshot of your targets); setting them again adds a new set. The tab then compares each date with the targets in force on it, with the amount to move to reach each target, and lists past sets. Replaces the Portfolio tab's target column. | [023](specs/023-set-targets.md) (done; [plan](specs/023-set-targets-plan.md)) | 022 | Set your targets and see allocation against them, today and at past snapshots |
| 7. Charts (built) | The spreadsheet's Summary charts not yet in NeWT (year-over-year growth over time, assets with appreciation stacked, the breakdown by asset class), allocation charts (share by asset class, allocation over time), and choosing which charts the dashboard shows ([BACKLOG.md](BACKLOG.md) #7). | [024](specs/024-charts.md) (Done; [plan](specs/024-charts-plan.md)) | 023 | Pick your dashboard charts and see allocation over time |

Spec numbers for steps 2 to 7 are the expected next numbers; each is assigned when its spec is written. A step whose spec is large (likely 2, 3, 4 and 6) also gets a build plan next to it, as in phase 1.

## Build order

```
017 plan and data model (docs)
 └─ 018 holdings core
     └─ 019 holdings screens
         └─ 020 paste holdings
             └─ 022 allocation tab
                 └─ 023 set targets
                     └─ 024 charts
```

Phase 2 is run one step at a time, in the order above, so the owner can check each step.

## How it is tested

The kinds of tests are the same as phase 1's ([PHASE_1_PLAN.md](PHASE_1_PLAN.md), "How it is tested"), with made-up data only.

| Step | Main tests |
| --- | --- |
| 2 | One test per rule in spec 017's "Rules the core enforces" showing a bad write is rejected and nothing is saved. Saving holdings writes the matching parts and their `changes` rows in one transaction. Every worked example in spec 017 as a test with its numbers. Net worth at every date is unchanged by merging two accounts. Allocation rows add up to net worth. CLI tests for the new commands. |
| 3 | Component tests for each new screen and form, including errors from the core; a flow test updating a holdings account from its entry form; core tests for any new screen reads. |
| 4 | Reading a paste: the format's fields and every problem message, matching in its order (cash, symbol and exchange, name), new securities created in one write with the chosen class, nothing written by reading, the worked example end to end. Component tests for the panel and a flow test on the entry form and on an Update all row. |
| 5 | Allocation at past snapshots from made-up data, at both levels; accounts with no class show as Unclassified; allocation adds up to net worth. |
| 6 | A set whose shares don't add up is refused; the set in force on a date is the latest one on or before it; deleting a set brings back the one before; allocation at a past snapshot uses the targets in force on its date; when every class with value has a target and nothing is Unclassified, the top-level amounts to move add up to zero. |
| 7 | Each chart gets the right series from made-up data; the chosen charts are kept per computer. |

## Lessons alongside

Each step gets a lesson once its spec merges, written by the lessons thread as in phase 1 (see [LEARNING.md](LEARNING.md)). Step 1's lesson covers modelling holdings: why parts stay the balance record, why holdings store statement values, and trees of categories (asset classes).

## Answered questions

Kept with their answers so the reasoning stays with the plan.

1. **Is cash a holding?** Answered by the owner: yes. Cash in a brokerage account is listed with the other holdings, one cash holding per currency, so a brokerage account's holdings add up to its whole balance.
2. **What happens to an account that only held a brokerage's cash, kept separately from that brokerage's investments?** Answered by the owner: it is folded into the main account in phase 2, keeping its history as cash parts of the main account. Step 2 builds the merge.
3. **Do parts stay?** Answered by the owner: yes. Parts stay the balance record for every entry, and where an entry has holdings, its parts are worked out from them.
4. **Quantities and prices, or values?** Answered by the owner: values from statements. NeWT doesn't fetch prices or revalue holdings between updates.
5. **Read statements with the built-in LLM in phase 2?** Answered by the owner: no, NeWT makes no LLM call in phase 2; reading statements with the built-in LLM comes in phase 3 or 4. But the owner wants to avoid retyping holdings at every buy or sell, so step 4 adds Paste holdings: he pastes a statement into an LLM he already uses with a prompt NeWT supplies, and pastes the JSON it returns into NeWT.
6. **Does allocation cover the whole net worth?** Answered by the owner: yes, like the Portfolio tab (spec 017, open question 4).
7. **How are targets set?** Answered by the owner: with Set targets on the allocation tab, saved as a dated set each time.
8. **History before holdings?** Answered by the owner: no backfill now; past statements can be entered later.
9. **Where do charts go?** Settled when the steps were agreed: charts, including the spreadsheet's other Summary charts and choosing the dashboard's charts, are step 6, after setting targets, because the allocation charts need holdings and targets. Charts that don't need holdings could move earlier if the owner asks.

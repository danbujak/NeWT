# 040: Past asset mix from the spreadsheet's splits

Status: Ready
Phase: 3
Depends on: [017 holdings model](017-holdings-model.md), [022 allocation tab](022-allocation-tab.md), [024 charts](024-charts.md), [037 net worth milestones](037-milestones-from-allocation.md); [build plan](040-past-mix-plan.md)
Last updated: 2026-12-26

## Goal

Older dates show how net worth was split by asset class instead of mostly Unclassified, using the half-yearly splits the owner already recorded in the spreadsheet. Net worth stays the same on every date, and what is estimated says so.

## Background

- The history imported from the spreadsheet has cash and invested amounts per account, but not which funds were held. Money with no holdings and no account class is Unclassified ([spec 017](017-holdings-model.md), "Classifying value"; [spec 027](027-holdings-only-balances.md)).
- The spreadsheet's Portfolio tab has, for each half year from 2024, the share of net worth in stocks, real estate, other and cash, and within stocks the share in broad market, income, international, bonds and speculative. It has nothing like it before 2024.
- NeWT already places a lot of older money correctly: cash, property, and any account with a class. Only the rest is unknown.

## Scope

In: storing a mix for date ranges; filling Unclassified money from it; marking the result as an estimate; an import from a private file.

Out: a screen to type or edit a mix; any estimate for dates no range covers; changing stored entries, holdings, account classes or recorded milestone figures; reading statements to get real past holdings ([spec 039](039-ai-chat.md), or the entry form).

## Design

### What is stored

A **past mix** is a date range (both ends included) with a share of net worth for each of some asset classes. Table `past_mix`, one row per range and class: `id` (UUIDv7), `from_date`, `to_date`, `asset_class_id`, `share` (decimal text, a fraction), `deleted_at`. Ranges don't overlap. A range names no class together with a class above or below it. Rows are written through the core's write path, are in the JSON and CSV exports (the format number goes up), and a class a mix names can't be deleted or moved under another class.

### When it applies

On a date D, in `Ledger`, all of these must hold:

1. D is before today. Today is always what NeWT holds now.
2. A range contains D.
3. Net worth on D is above zero.
4. Unclassified on D, placed as [spec 022](022-allocation-tab.md) places it, is above zero.

### Filling Unclassified

Only the Unclassified amount moves. Everything NeWT can already place stays where it is, so real holdings and account classes always win over the estimate, account by account and date by date.

1. Scale the range's shares so they add up to 1. Each named class's **wanted** amount is its share of net worth.
2. Its **gap** is wanted minus what is already in it and in the classes below it that the mix doesn't name, and never below zero.
3. Money sitting on a parent itself ("(not split)") where the mix names classes below it comes off those gaps, in proportion, up to their total.
4. Unclassified is shared among the classes in proportion to their gaps. The gaps add up to at least the Unclassified amount, so no class is filled past its wanted amount, except when money already placed is negative (a debt in a class the mix doesn't name, or on a parent it names classes below). The Unclassified money is still shared in the same proportions then, so classes go past their wanted amounts and net worth is unchanged. If every gap is zero, nothing moves.

Each account's and holding's Unclassified part is split in the same proportions, so the list behind a class still adds up to its amount. Amounts are exact: any remainder of a division goes to the largest part. The classes add up to net worth, and net worth is the same with or without a mix.

Invented example, net worth 1,000,000, mix US equity 30%, International equity 20%, Fixed income 15%, Real estate 20%, Cash 15%:

| Already placed | Unclassified | Result |
| --- | --- | --- |
| Real estate 150,000; Cash 100,000 | 750,000 | US 300,000; International 200,000; Fixed income 150,000; Real estate 200,000; Cash 150,000: the mix exactly |
| Real estate 100,000; Cash 250,000 | 650,000 | Cash stays 250,000. The gaps (300,000; 200,000; 150,000; 100,000) total 750,000, so each is filled to 650/750: US 260,000; International 173,333.33; Fixed income 130,000; Real estate 186,666.67 |

### Where it shows

The estimate is used wherever a **past** date is split by class. An amount that includes estimated money reads "≈ 1,200", with "≈ Estimate" below, as on the milestones ([spec 037](037-milestones-from-allocation.md)).

| Place | Change |
| --- | --- |
| Allocation, a past snapshot | Class rows, the accounts behind them and shares use the estimate; "≈" on the estimated amounts |
| Charts, Allocation over time | Estimated columns use the estimate; "≈" on their date in the hover details and "≈ Estimate" under the chart |
| Targets, a passed milestone with no recorded class figures | Actuals and gaps use the estimate, marked. Recorded figures still win and are not recalculated |
| `newt-cli allocation` and the chat's allocation lookup | The same figures, marked estimated |

Today's figures, coming milestones, Retirement, projections and the dashboard's What it's made of don't change.

### Bringing the mix in

`newt-cli import-past-mix <file.toml> [--dry-run] --db <path>` replaces all stored ranges with the file's. The file holds real figures, so it stays outside the repository. Invented example:

```toml
[[period]]
from = "2020-01-01"
to = "2020-06-30"

[period.shares]          # percent of net worth, as text
"US equity" = "30"
"International equity" = "20"
"Fixed income" = "15"
"Real estate" = "20"
"Cash" = "15"
```

It refuses, writing nothing, on: an unknown class name; overlapping ranges; `to` before `from`; a negative share; a range naming a class with one above or below it; shares that add up to less than 97 or more than 103 (rounded figures rarely add up to 100). A file with no `period` removes the mix. `--dry-run` prints, for each past snapshot date in a range, the split before and after and the net worth, and writes nothing. Without it a safety backup is written first.

## Decisions

- **Only Unclassified is filled**, rather than replacing the whole split with the spreadsheet's percentages, so nothing NeWT knows is overwritten and real holdings entered later for a past date take over without removing anything. Where NeWT already knows more of a class than the mix says, that date differs from the spreadsheet.
- **Which dates a half year covers:** the first half is 1 January to 30 June and the second 1 July to 31 December. No blending between halves. The dates are written in the file, not built in.
- **Before 2024:** the first recorded half also covers 2023, as the recorded 2023 milestone figures already borrow it. Earlier dates get no estimate and stay as they are.
- **Rounded percentages:** the unrounded values behind the spreadsheet's cells are used where there are any, and the shares are scaled to 100% when used.
- **T-bills:** the spreadsheet's cash and bond figures are used as typed, since it can't say which part of either is a T-bill fund. Where NeWT has the fund itself as a holding, its class decides (cash).
- **One combined row for two classes** (the spreadsheet has US and Canada together) is divided in the file, using today's ratio between them.

## Acceptance criteria

- [ ] Net worth on every date, in each currency, is identical with and without a mix.
- [ ] Both examples above give the stated amounts, and class amounts add up to net worth exactly.
- [ ] A date with real holdings for all invested money shows the same split with and without a mix.
- [ ] Today, a date outside every range and a date with nothing Unclassified are unchanged.
- [ ] The accounts listed behind a class add up to its amount.
- [ ] Each place in "Where it shows" marks estimates; recorded milestone figures are unchanged.
- [ ] Every refusal above has a test and writes nothing; `--dry-run` writes nothing; export includes the mix.
- [ ] `cargo fmt`, `cargo clippy -- -D warnings`, `cargo test`, `npm run check` and `npm run test` pass
- [ ] Docs updated: specs 022, 024, 037, 039, ARCHITECTURE, AGENTS.md command table

Manual check by the owner: pick a 2024 snapshot on Allocation, compare with that half on the Portfolio tab, and confirm net worth is the same as before.

## Open questions

None.

## Lesson

None.

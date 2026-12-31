# 044: The plan

Status: Done
Phase: 3
Depends on: [007 accounts screens](007-accounts-screens.md), [011 dashboard](011-dashboard.md), [022 allocation tab](022-allocation-tab.md)
Last updated: 2026-12-29

## Goal

The owner records what they mean to do with their money: trades and purchases to make on or after a date, things not to buy until a date, and notes to keep. It is in view where the gaps to the targets are.

## Scope

In: steps with a date, ticked off when done; "don't buy" entries with an end date; one free note; a Plan screen; a card on the Dashboard; a link from Allocation.

Out: changing balances or holdings when a step is done; working out trades or amounts; checking a holding against a "don't buy"; repeating steps (the note holds monthly habits); the chat and `newt-cli`.

## Design

### Data (migration 0020; every write logged)

| Table or row | Holds |
| --- | --- |
| `plan_steps` | `due_on` (optional), `or_later`, `account_id` (optional), `what`, `amount`, `done_on`, `deleted_at` |
| `plan_holds` | `what`, `until`, `account_id` (none means any account), `reason`, `deleted_at` |
| `settings` row `plan_notes` | The notes |

`what` is required, and `until` on a hold. `amount` is text as typed ("US$5,000", "40 shares", "All"): no sum or conversion uses it. Deleting an account leaves its steps and holds, naming no account; merging moves them to the account kept. The JSON and CSV exports include both tables (format 18).

### Order and labels

- Steps to do are ordered by date, undated last. `when` reads "Jan 8", "Today", "Overdue · Jan 8"; with **That day or later** it reads "Feb 16 or later" until the day, then "Today", then "Now". A date more than 300 days from today shows its year. Steps that can be done today stand out in orange.
- Done steps are ordered by the day they were ticked off, latest first.
- A hold is in force while today is before `until`, which is the first day the thing may be bought. It shows the days left. After that it is under **Ended don't-buys**.

### Plan screen

Route `/plan`, sidebar item **Plan** between Allocation and Targets.

- **Add step** and **Add don't-buy** open a form on the page. One form is open at a time: the add and Edit buttons are off until it is saved or cancelled.
- An account that is closed is still offered while the plan names it.
- **Don't buy** (hidden when nothing is in force), **To do**, then **Notes**, a text box saved when left.
- **Done** and **Ended don't-buys** are folded.
- Every row has Edit and Delete (which asks first). A step to do has **Done**; a done step has **Put back**.
- A form or note not yet saved makes Quit warn ([spec 025](025-databases-as-documents.md)).

### Elsewhere

- **Dashboard:** a **Due next** card with the first two steps, each with Done, the things not to buy, and a link to the plan. Hidden when there is neither.
- **Allocation:** an orange banner above the table, always shown: how many steps there are and the next one, the things not to buy, and an **Action this** button that opens the plan.

The sample database has a made-up plan.

## Acceptance criteria

- [x] Core tests with made-up data: order and labels, done and put back, holds ending, notes, refused input, a deleted account
- [x] Screen tests: add, edit, tick off, delete, notes, the Dashboard card and the Allocation banner
- [x] `cargo fmt`, `cargo clippy -- -D warnings`, `cargo test --workspace`, `npm run check` and `npm run test` pass
- [x] Docs updated

## Open questions

None.

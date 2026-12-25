# 038: Assessed values of property

Status: Done
Phase: 4
Depends on: [001 data model](001-data-model.md), [007 accounts screens](007-accounts-screens.md), [017 holdings model](017-holdings-model.md) (asset classes)
Last updated: 2026-12-25

## Goal

Keep what each property is assessed at beside the value on the owner's books, and show how the two compare against a target.

## Background

A property account's entries hold the value on the books (purchase plus appreciation) and the cost basis ([spec 001](001-data-model.md)). Its mortgage is a separate account in the same group. An assessed value comes from a taxing authority or an appraisal, has its own date, and is only ever a comparison.

## Scope

In:
- Assessed values by date for each property, on its account screen.
- One typed target: the books as a percent of the assessed value.
- A combined comparison of all assessed properties at the owner's share.

Out:
- A page listing properties.
- Importing assessed values from a file.
- Charts of assessed values.

## Design

### Data

Table `assessments`: `id`, `account_id`, `date`, `value` (decimal text, more than zero, for the whole property), `currency`, `deleted_at`. One live row per account and date; saving a date again replaces it. A value is typed in the account's currency and stored with it. The target is the `settings` key `assessed_target`, a percent; empty means none. Writes go through the core's logged write path. The JSON export (format 11) and CSV export include `assessments`. Deleting an account deletes them. Merging accounts moves the values to the account kept, except on a date it already has one.

An assessed value is not part of any balance, total, net worth figure or chart.

### Which accounts

An asset account whose asset class (its own, else its type's) is named "Real estate", or any asset account that already has an assessed value.

### The card

The account screen has an **Assessed value** card above the value chart:

- **On your books:** the account's latest entry on or before today, the whole value before ownership.
- **Loan:** the latest balances of the open liability accounts in the same group, shown only when there are any. **Equity** is the books less the loan.
- **Assessed:** the newest value and its date.
- **Books ÷ assessed:** a percent to one decimal, with a bar. With a target, a mark on the bar and "On target" or "N points under target" / "over target".

Figures are in the account's currency; another currency converts at the latest rate on or before today. A figure with no rate is left out.

**Add assessed value** (then **Update**) takes a value and a date, today unless changed and never later than today. **Set target** takes the percent, shared by all properties. **All assessed values** lists every one with **Delete**, which asks first.

With two or more open properties that have an assessed value, **All properties, your share** shows books, loan, equity, assessed and the percent in the display currency. Each property counts at its latest entry's ownership and each loan at its own. A loan shared by two properties in one group counts once. A property with no entry, or a missing rate, leaves this block out.

## Acceptance criteria

- [x] The figures, target wording, totals, replace and delete are covered by `crates/newt-core/tests/assessed.rs`, including that net worth is unchanged.
- [x] The card is covered by `app/src/lib/AssessedCard.test.ts`.
- [x] `cargo fmt`, `cargo clippy -- -D warnings` and `cargo test` pass.
- [x] Docs updated (DECISIONS, REQUIREMENTS, spec index).

### Manual check

Open a property's account, add an assessed value and a target, and check the percent. Net worth on the dashboard stays the same.

## Open questions

None.

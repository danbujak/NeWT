# 047: Cost per holding and untaxed net worth

Status: Done
Phase: 6
Depends on: [spec 017](017-holdings-model.md) (holdings), [spec 020](020-paste-holdings.md) (the JSON format), [spec 027](027-holdings-only-balances.md) (the entry form), [spec 011](011-dashboard.md) (dashboard), [spec 039](039-ai-chat.md) (chat drafts)
Last updated: 2027-01-01

## Goal

The owner sees how much of net worth has not been taxed yet: what sits in pre-tax accounts, and the gains on taxable holdings that have not been sold.

## Scope

In:
- An optional **total cost** on each holding, typed, pasted or drafted by the chat.
- The cost and gain of each holding on the account screen.
- An **Untaxed** card on the dashboard.

Out:
- Purchase lots, short-term and long-term gains ([BACKLOG.md](../BACKLOG.md)).
- Estimating the tax that would be owed.
- Depreciation claimed on rental property.

## Design

### Cost

- A holding has an optional cost: the total paid for what is held (not per unit), in the security's currency, zero or more. Migration 0024 adds `entry_holdings.cost` (text, as every amount).
- Cash and general balances have no cost. Invested and cash-like securities may.
- The cost is part of the entry, like units: a new entry or Update all that keeps the holdings keeps their costs.

### Entry form

The holdings table has a **Cost** box on each line that can have one, after **Total value**, headed "Cost (optional)". It takes no part in "Fill any two of units, price and total".

### Paste and chat

- The [spec 020](020-paste-holdings.md#the-json-format-version-1) format gains the optional field `cost`, read like `value` but never negative. The version stays 1: older pastes still read. The prompt asks for the total cost basis and says not to give a price or average cost per unit.
- Combined lines sum their costs. If any of them has none, the sum has none.
- The review shows a **Cost** column. A paste replaces the lines. A line without a cost keeps the cost of the account's latest holding of that security when both have the same number of units; otherwise it has none.
- Chat drafts take the same field, and the draft card shows each line's cost.

### Account screen

The holdings of an entry gain **Cost** and **Gain** (value less cost) columns, shown when any of its holdings has a cost.

### What is untaxed

Worked out in the core for today, in the display currency, from each open asset account's latest entry, times the ownership share. Liabilities are not part of it.

1. **Pre-tax accounts** (tax treatment of class `tax_deferred`): the whole value.
2. **Tax-free accounts** (class `tax_free`): nothing.
3. **Every other account** (class `taxable`, or no tax treatment), **gains not yet sold**:
   - Cash (parts and holdings) counts nothing.
   - A holding with a cost counts value less cost. A loss lowers the total.
   - A cash-like holding without a cost counts nothing.
   - If no holding of the account has a cost and the account has a cost basis ([spec 007](007-accounts-screens.md)), the account counts its value, less cash, less the cost basis. This covers property and other assets typed as one figure.
   - Anything else invested or other has an **unknown cost**. It counts nothing and is listed.

**Untaxed** is 1 plus 3. A cost converts at the same rate as the value, today's, so a currency's own movement against the display currency is not separated out.

### Dashboard card

Under the two cards at the top, shown when there is an untaxed figure or an unknown cost:

- **Untaxed**: the amount, with "of net worth *N* (*P*%)" when net worth is above zero.
- **In pre-tax accounts** and **Gains not yet sold**.
- When costs are unknown, one line: "Cost missing for *n* accounts."
- **Details...**: a table of the accounts that add to the figure (account, pre-tax or gains, amount), then each account with an unknown cost and the value left out.

A missing exchange rate, even one needed only for a cost, hides the card, as the dashboard's other figures are already left out with a note.

## Acceptance criteria

- [x] Cost is stored, logged, kept on edit and on Update all, and refused on cash and general balances and when negative.
- [x] Paste and chat drafts read `cost`; combined lines sum it; a paste without it still reads.
- [x] The account screen shows cost and gain.
- [x] The dashboard figure follows the rules above, with a test per rule using made-up data.
- [x] The JSON export includes the cost.

## Manual check (owner)

1. In Settings, Lists, check that each tax treatment has the right tax class, Roth included (tax free).
2. Copy the prompt again, paste a brokerage statement that shows cost basis, and save. Check cost and gain on the account screen against the broker.
3. Open Details on the dashboard's Untaxed card and check no account is counted wrongly or missing a cost.

## Open questions

None.

# Lesson 15: Modelling what an account holds

Goes with: [spec 017](../specs/017-holdings-model.md) (holdings and allocation data model) and [PHASE_2_PLAN.md](../PHASE_2_PLAN.md). Reading time: about 12 minutes. Before this: [lesson 5](05-net-worth-math.md) (net worth math) and [lesson 4](04-sqlite-and-the-change-log.md) (SQLite and the change log). Unlike most lessons, this one explains a design that is not built yet: specs 018 to 024 build it. There is no phase 2 code to link to, so the links go to the spec.

## What you'll learn

- How to add a feature to a database without disturbing everything that already reads it.
- When storing a value you could calculate is the right trade, and what it costs.
- Why a holding stores the value from the statement instead of a quantity times a price.
- How a tree of categories fits in one table with a `parent_id` column.
- How allocation is split so that the pieces always add up to net worth exactly.

## 1. The problem

Today an entry says "this account was worth these parts on this date": for example `invested 48,000.00` and `cash 2,000.00`. That is enough for net worth, but the spreadsheet's Portfolio tab asks a different question: of all the money, how much is in US stocks, how much in bonds, how much in cash, and how far is that from the target?

Answering that needs two new facts:

- **What a brokerage account holds.** Which funds, and what each was worth on the statement date.
- **Which asset class everything belongs to.** Including accounts that hold nothing you list, such as a house, a car or a credit card.

Spec 017 designs both. Read its "Design" section alongside this lesson.

## 2. New tables beside the old ones

The spec adds tables and leaves the existing ones alone:

| Table | What a row is |
| --- | --- |
| `asset_classes` | A category such as "Equities" or "US equity" |
| `securities` | Something you can hold: a fund, a stock, or plain cash in one currency |
| `entry_holdings` | One security inside one entry, with its value |
| `allocation_targets` and `allocation_target_lines` | A dated set of target shares |

Each follows the conventions you already know from [lesson 4](04-sqlite-and-the-change-log.md): UUIDv7 text IDs, amounts as exact decimal strings, soft deletes, and every write through the core's write path with its `changes` row.

Two small columns are added to existing tables (`accounts.asset_class_id` and `account_types.default_asset_class_id`), and the spec says plainly that this breaks its own earlier expectation that phase 2 needed no changes to old tables. Saying so in the spec is the habit to copy: when a design changes an earlier decision, write the change down where the next reader will look.

## 3. A tree in one table

Asset classes form two levels: "Equities" contains "US equity", "Canadian equity" and "International equity". A tree like this needs only one extra column, `parent_id`, which points at another row of the same table (a **self-reference**). A top-level class has `parent_id` empty.

```
id  name              parent_id
1   Equities          (none)
2   US equity         1
3   Canadian equity   1
4   Cash              (none)
```

The database can't stop you from making a three-level tree or a loop, so the core checks it on every write (rule 1 in the spec): a parent must itself be top level. Limiting the depth to two levels is what keeps this simple. Reading "everything under Equities" is one condition (`parent_id = 1`), where an unlimited tree would need a recursive query.

The same limit explains an odd-looking rule: a class can't move to a different parent while a live target line uses it. A second-level target is a share *of its parent* ("international is 10% of equities"). Moving the class under another parent would silently change what every past target set meant. When a value's meaning depends on where it sits, moving it must be refused or it rewrites history.

## 4. Why a holding stores a value, not units times a price

The obvious model for a fund is `quantity × price`. It is also the model that needs a price for every fund on every date, from somewhere: a feed to fetch, a table to keep, a missing price to handle, and a number that goes stale the moment you stop fetching.

NeWT's owner decided against it (spec 017, open questions 1 to 3). A holding is the **value printed on the statement**. The quantity, if you have it, is kept for reference and nothing uses it. This removes a whole class of problems:

- No price source to depend on or to be offline from.
- Nothing can fall out of step: the value is exactly what you typed.
- A brokerage account shows what its last update recorded, the same as every other account.

The trade is that NeWT can't revalue between statements. For a tool that records net worth at dates, that is the right trade, and the spec keeps the idea of prices in the backlog instead of building it now. The general lesson: **don't build the general mechanism until the data forces you to**. A value you can type is simpler than a price you must fetch.

## 5. Keeping parts, and storing a derived value

Here is the main design decision. Everything that reads balances today (net worth, history, rollups, exports, backups, the import) reads an entry's **parts**. If holdings replaced parts, all of that would need rewriting.

So parts stay, and the core writes them from the holdings in the same transaction. An entry with holdings gets one `invested` part and one `cash` part per currency, each the exact sum of its holdings. "Money market fund" holdings count as cash.

This is a **derived value that is stored**: parts could always be calculated from holdings, but they are saved too. Spec 001 had a convention against that, because a stored copy can disagree with its source. The spec calls this a deliberate exception and says what makes it safe:

- The core is the only writer of both, in one transaction, so they can't diverge through normal use.
- The rule "an entry's parts match its holdings" is checked on every write, and parts of an entry with holdings can't be written directly.
- The future sync design must keep the rule when it merges changes from two computers (for example by rewriting the parts from the merged holdings).

When is storing a derived value right? When many existing readers depend on the stored form, when the single writer is under your control, and when you can name the check that keeps it honest. When any of those fails, calculate it on read instead.

## 6. Which class does a dollar belong to?

Every dollar of net worth must land in exactly one class, including on dates before you recorded any holdings. The spec's rules, in order, for an account's latest entry on or before a date:

1. The account's class is its own, else its type's default, else none.
2. If the entry has holdings, each holding goes to its security's class.
3. Otherwise, if the account has a class, the whole entry goes there.
4. Otherwise, cash parts go to the Cash class and everything else goes to **Unclassified**.

Rule 4 is why there is an "Unclassified" bucket: an investment account's old entries have no holdings, so most of their value can't be placed. Showing it as Unclassified is honest. Dropping it would make the total wrong, and guessing would make it misleading. Because every amount lands somewhere, allocation always adds up to net worth.

A liability counts **against** its class. A mortgage sits in Real estate with the property, so Real estate shows the equity (value minus mortgage), and a credit card balance reduces Cash. That is the spreadsheet's behaviour, and it follows from the signs net worth already uses.

## 7. Splitting so the pieces add up exactly

Net worth takes each valuation line (a part, times ownership, converted at the day's rate, signed by category, rounded to 10 decimal places) and sums them. Allocation takes the same lines and splits each across classes. Splitting money has a trap: if you divide and round each piece, the pieces can add up to a hair more or less than the line.

The spec avoids dividing at all. A part made from several holdings is split by valuing each *holding* the same way as the line, and the tiny rounding difference, if any, goes to the last piece so the pieces equal the line exactly. This is the same idea as [lesson 5](05-net-worth-math.md): round at the end, once, and make the totals the arithmetic's own result rather than something compared afterwards. It also handles holdings that cancel out, such as a negative cash balance beside a fund, which a percentage-based split would get wrong.

Target comparison is arithmetic on the result: target amount = target share × net worth (at the second level, × what the parent holds, or the parent's target amount when it holds nothing), and the amount to move = target amount − actual amount. The spec shows a full made-up example. When net worth or a parent's amount is zero or negative, shares aren't shown at all, since a share of nothing has no meaning.

## 8. Targets are dated sets

Changing your targets never edits the old ones. It adds a new set with an `effective_on` date, and each past date is compared with the latest set on or before it. If targets were edited in place, last year's allocation would silently be judged against this year's goals. This is the same instinct as the change log: keep what was true then.

## Recap

- New features add new tables and few columns; the existing readers keep working.
- A tree of two levels is one table with a `parent_id`, with the depth rule checked in the core.
- Holdings store statement values, because prices would add a source that can fail and go stale.
- Parts stay the balance record and are written from holdings in the same transaction, a stored derived value that is safe because one writer enforces a rule on every write.
- Every dollar lands in a class (or Unclassified) so allocation adds up to net worth exactly; splitting uses the same rounded lines, never fresh division.
- Targets are dated sets, never edited into a different meaning.

## Exercise

Work in a text editor with the spec open, no code needed. Use only made-up numbers.

1. Take the spec's "A brokerage account with holdings" example. Change the USD rate to 1.3000 and recompute the four lines and the class totals. Check that the classes add up to the entry's total.
2. Add a holding "EXMM" (a money market fund, CAD) of 2,000.00 to that account. Which part changes, and what is Cash now? Compare with the spec's "A money market fund" example.
3. "Brokerage RRSP" has an entry on an old date with `cash CAD 2,000.00` and `invested CAD 48,000.00` and no holdings. Where does each amount go with no class set? With the class Equities set? Which rule from section 6 applies each time?
4. Take the spec's "Against targets" example and change the set to Equities 0.80, Real estate 0.10, Cash 0.10. Recompute the amounts to move at the top level. Do they add up to zero? Why (see the end of "Against targets" in the spec)?
5. Design question, no right answer in the spec: a balanced fund is 60% equity and 40% bonds. The spec gives each security one class and backlogs the split (#30). Write down what table or column you would add to support it, and what rule would have to hold for allocation to still add up to net worth.

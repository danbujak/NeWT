# 023: Set targets on the allocation tab

Status: Done
Phase: 2
Depends on: [spec 017](017-holdings-model.md) (target sets and their rules), [spec 018](018-holdings-core.md) (`compare_with_targets`, `save_target_set`, `delete_target_set`, `newt-cli targets`), [spec 022](022-allocation-tab.md) (the allocation tab)
Last updated: 2026-12-29

## Goal

Let the owner set his target allocation, and see every date's allocation against the targets that were in force on it, with the amount to move to reach each target. This replaces the Portfolio tab's single target column. Each time targets change, a new dated set is saved, so past snapshots keep being compared with the targets of their time.

## Background

- The model, its rules and worked example ("Against targets") are in [spec 017](017-holdings-model.md): the `allocation_targets` and `allocation_target_lines` tables, rule 6 (shares add up), and "Against targets". The core already stores, reads, validates and compares (`Writer::save_target_set`, `Writer::delete_target_set`, `Queries::target_sets`, `Queries::target_set_in_force`, `calc::compare_with_targets`). This spec adds the screen work on top, in the style of [spec 022](022-allocation-tab.md): reads and writes in `newt_core::screens`, no arithmetic in the UI.
- The spreadsheet's Portfolio tab has one column of targets: top-level classes are a share of net worth, and second-level classes are a share of their parent (for example "International is 10% of stocks"). NeWT keeps that meaning.
- The owner's decision: targets are set with **Set targets** on the allocation tab and saved as a dated set each time ([PHASE_2_PLAN.md](../PHASE_2_PLAN.md), answered question 7).

## Scope

In:
- A **Set targets** button on the allocation tab opening an editor: an effective date, one share per class, a note, Save.
- The allocation table gains **Target amount**, **Target %**, **To move** and **Actual / target** columns, the last with a bar showing closeness to the target, taken from the set in force on the chosen date.
- A **Target history** list of the saved sets, where a set can be edited (through Set targets) or deleted.
- Messages for sets that don't add up, a date that is already used, and dates before the first set.

Out (and where it goes instead):
- Targets per account or per group: [backlog](../BACKLOG.md) #31.
- Charts of allocation against targets: spec 024.
- Anything that moves money, such as a rebalance plan or trades: not planned. The table only shows the amount to move.
- Changing the core's storage or rules: none needed; rule 6 and the date rule already exist.

## Design

### The table with targets

With a set in force the columns are: Class, Amount, **Target amount**, **Target %**, **To move**, **Actual / target** (the bar, then the class's actual and target percentages as "62.5% / 60.0%").

The columns are tight, with a shorter bar than on milestones, so that all six fit the app's default window; with amounts too long for it, or in a narrower window, the table scrolls sideways.

| Column | Content |
| --- | --- |
| Actual / target | The bar, then the share as in spec 022, a slash, and the class's target share with one decimal ("–" for a share or target there isn't). At the second level both are shares of the parent. Hovering the bar says how close it is ("93% of target, a little under"). |
| Target % | The class's target share with one decimal ("–" without one; at the second level a share of the parent), in bold, larger type: it is what this screen sets, so it stands out. The Total reads 100.0%. |
| Target amount | The target in money, in the display currency: the target share of net worth, or at the second level of what the parent **holds**, so under on percentage is always buy and over is always sell. A parent holding nothing has no percentages, so its own target amount stands in. Blank in the same cases as To move. |
| To move | Target amount minus actual amount, in the display currency, signed: **+** means the class is under target (buy more), **−** means over (sell). Blank when the class has no target, when net worth is zero or negative, or, under a parent with no target, when the parent's amount is. **+** has ▲ and **−** has ▼, to show the direction at a glance; zero has neither. The arrow is the colour of the row's bar; the figure is plain. The header says "To move (+ buy, − sell)". |

**The bar.** While a set is in force the bar sits in the **Actual / target** column and shows how close the class is to its target instead: the amount over the target amount. A mark shows where 100% of target is, and the bar's length is in proportion to the amount. Below 75% of the target amount it is red, from 75% up to 95% yellow, and from 95% up to 102% green. Above 102% it is striped red and runs past the mark, up to 150%. A class with no target amount has no bar. A zero target is full green when nothing is held and red when something is. With no set in force the bar is the share, as in spec 022. The colour, on the bar and on To move's arrow, shows closeness to the target; only the arrow's shape shows the direction.

A second-level class's percentages, To move and bar all measure against what its parent holds, so they always agree. How much to move into or out of the parent as a whole is the parent's own row: a class inside can read buy while the parent reads sell. A parent's "(not split)" value counts in the parent but in no class below it.

The set used is the latest live set whose effective date is on or before the chosen date ([spec 017](017-holdings-model.md), "Against targets"), so Today uses the newest set and a past snapshot the one of its time. Rules for what appears:

- A class that has a target but no value on the date still appears, with amount 0.00, so the table shows the full amount to move to reach it. Classes with neither value nor target stay out, as before.
- Unclassified and "(not split)" rows have no target.
- Above the table, a line says "Targets in force: set of 2027-01-01", or "No targets on this date." before the first set (with no sets at all, "No targets set."). With no set in force the four new columns are hidden.
- The Total row shows the 100.0% target percentage and no target amount or move.
- When a set is in force and the Unclassified row has value, or a class with value has no target, a note says "Some value has no target." (Details: "So the amounts to move don't add up to zero.") (the core decides when; spec 017 says the top-level moves add up to zero only when every class with value has a target and nothing is Unclassified.)
- Shares and moves depend only on amounts, so the currency switch recomputes them; a set's shares don't depend on the currency.

### Target history

Below the table, a **Target history** card lists every live set, newest first: effective date, a one-line summary of its top-level shares ("Equities 75%, Real estate 15%, Cash 10%"), its note, and a marker "In force today" on the one that is. Each has **Edit** (opens Set targets on that date) and **Delete** (after a confirmation: "Delete the targets from 2027-01-01? Later dates use the set before, or none."). Deleting a set is a soft delete through the write path and is logged like every write. A set that is not the newest can be deleted too; the dates it covered fall back to the set before it.

### Set targets (the editor)

A panel (not a new route) opened from the **Set targets** button in the header, with:

1. **Effective from**: a date, default today. It may be in the past, so an earlier plan can be recorded, but not in the future (decided here, so "today" is always compared with a set that exists). Changing it reloads the shares:
   - If a live set has exactly that date, the panel is **editing that set**: the title says "Edit the targets of 2027-01-01" and Save changes that set in place.
   - Otherwise it is **adding a new set**, with the shares prefilled from the set in force on that date (or empty when there is none), so changing one number does not mean retyping the rest.
2. **Shares**, one row per live asset class in sort order, second-level classes indented under their parent, each with a percent input ("60" or "62.5"; up to two decimals, so shares are exact, and no float is used anywhere). A blank input means no target for that class. Unclassified has no row.
3. **Totals as you type.** Beside each group the editor shows its running total: "Top level: 100.0% of net worth" and, for each class that has children with shares, "Within Equities: 100.0%", with an "OK" or "must be 100%" marker. The totals are computed by the core (a `check_targets` read called on each change) so the screen does no arithmetic.
4. **Note**: free text, optional ("Moved 5% from bonds to equities").
5. **Save** and **Cancel**. Save is refused with the core's message when the set breaks rule 6: the top-level shares must add up to exactly 100%; where any child of a class has a share, the class has a share and its children's shares add up to exactly 100%; each share from 0 to 100%. A date already used by another set can't happen through the panel (it edits that set), but the core's check stays as the backstop.
6. After a successful Save the panel closes and the table reloads on the same date.

Shares are typed as percents because the Portfolio tab is read that way. The core converts a percent string to the exact fraction (divide by 100), and shows a stored fraction back as a percent without trailing noise ("0.625" is shown as "62.5").

### Core: `newt_core::screens::allocation` (extended)

The existing `AllocationScreen` and `AllocationLine` gain targets, and the module gains the editor's reads and writes. Types are listed here; names may be adjusted while building if the spec's behaviour stays the same.

```rust
// added to AllocationScreen
pub targets: Option<TargetsInForce>,     // None when no set is in force on the date
pub target_sets: Vec<TargetSetRow>,      // newest first; independent of the chosen date
pub has_untargeted_value: bool,          // the "don't add up to zero" note

pub struct TargetsInForce { pub effective_on: String, pub notes: Option<String> }

pub struct TargetSetRow {
    pub id: String,
    pub effective_on: String,
    pub notes: Option<String>,
    pub summary: String,                 // "Equities 75%, Real estate 15%, Cash 10%"
    pub in_force_today: bool,
}

// added to AllocationLine
pub target_share_text: Option<String>,   // "75.0%"
pub target_amount: Option<Amount>,       // None when not shown
pub gauge: Option<TargetGauge>,          // fill (0 to 1.5), far / near / on / over, "93% of target"
pub to_move: Option<Amount>,             // signed; None when not shown
```

Rows are built from `Ledger::allocation` and `compare_with_targets` for the set from `target_set_in_force(date)`. Target-only classes are added as lines with amount zero in their sort position.

```rust
pub fn target_editor(db: &Db, effective_on: Option<&str>, today: NaiveDate) -> ScreenResult<TargetEditor>;
pub fn check_targets(db: &Db, input: &TargetsInput, today: NaiveDate) -> ScreenResult<TargetsCheck>;
pub fn save_targets(db: &mut Db, input: &TargetsInput, today: NaiveDate) -> ScreenResult<String>; // returns the set id
pub fn delete_targets(db: &mut Db, id: &str) -> ScreenResult<()>;

pub struct TargetEditor {
    pub effective_on: String,
    pub editing_id: Option<String>,      // the live set with exactly that date
    pub notes: Option<String>,
    pub classes: Vec<TargetClassRow>,    // sort order, children after their parent
    pub check: TargetsCheck,
}
pub struct TargetClassRow { pub class_id: String, pub name: String, pub depth: u8, pub percent: Option<String> }

pub struct TargetsInput {
    pub effective_on: String,
    pub notes: Option<String>,
    pub shares: Vec<(String, Option<String>)>,   // class id, percent text; blank = no target
}
pub struct TargetsCheck { pub groups: Vec<GroupTotal>, pub ok: bool }
pub struct GroupTotal { pub label: String, pub total_text: String, pub ok: bool }
```

- `target_editor` with `None` uses today. A date after today is a field error on `effective_on`.
- `save_targets` parses each percent text (a number from 0 to 100 with at most two decimals, else a field error naming the class), builds a `TargetSet`, reuses the existing set's ID when one has that date (editing in place), and calls `Writer::save_target_set`. The core's rule 6 messages are passed through, reworded in percents.
- `check_targets` never fails for a sum that is wrong; it reports `ok: false` for the group, so the editor can show it while typing. Unparseable text is reported against the class.
- `delete_targets` calls `Writer::delete_target_set`.
- Tauri commands wrap each: `allocation_screen` (extended), `target_editor`, `check_targets`, `save_targets`, `delete_targets`. Bindings are regenerated.

### UI

`Allocation.svelte` gets the four columns, the bar, the targets line, the notes and the history card; a new `TargetsEditor.svelte` is the panel. Follow `Allocation.svelte`, `HoldingsEditor.svelte` and `ListsManager.svelte` for loading, error, confirmation and form styling. No chart library.

## Acceptance criteria

- [x] With the worked example in [spec 017](017-holdings-model.md) ("Against targets"), `allocation_screen` returns the stated target shares, target amounts and moves (Equities +50,000.00, Real estate −50,000.00, US equity +35,000.00, International equity −35,000.00).
- [x] The bar is red below 75% of the target amount, yellow below 95%, green up to 102% and striped red above, with a mark at 100%, capped at 150%, and absent without a target amount.
- [x] A past snapshot is compared with the set in force on its own date; a date before the first set has no targets and the columns are hidden.
- [x] A class with a target and no value on the date still shows, with amount 0.00 and its move.
- [x] When every class with value has a target and nothing is Unclassified, the top-level moves add up to zero; otherwise `has_untargeted_value` is true and the note shows.
- [x] `save_targets` adds a new set for a new date; for a date that already has a set it edits that set in place (lines added, changed and removed, all logged); two live sets never share a date.
- [x] A set whose top-level shares don't add up to exactly 100%, or whose children of a class don't, or with a child share but no parent share, or a share outside 0 to 100, or more than two decimals, is refused with a field error and nothing is saved.
- [x] A future effective date is refused.
- [x] Deleting a set removes it and its lines (soft delete, with `changes` rows); the dates it covered use the set before it; deleting the only set leaves no targets.
- [x] `check_targets` reports group totals while typing without saving anything.
- [x] `target_editor` prefills from the set in force on the chosen date, and from the exact set when one has that date.
- [x] Percent text and stored fractions convert both ways exactly ("62.5" and `0.625`).
- [x] Component tests: the table with and without targets (columns hidden, blank cells, signed moves, target-only rows, the note), the history card (marker, edit, delete confirmation), the editor (prefill, totals marker, validation errors from the core, add versus edit title, cancel). A Playwright flow: open Allocation, Set targets, save, see the columns, pick an older snapshot and see the earlier set, delete the new set.
- [x] `cargo fmt`, `cargo clippy --workspace --all-targets -- -D warnings` and `cargo test --workspace` pass; `npm run check` and the UI tests pass; `bindings.ts` is current.
- [x] Docs updated: specs index, [PHASE_2_PLAN.md](../PHASE_2_PLAN.md) (step 6 status), ARCHITECTURE (screen and commands), and REQUIREMENTS if it needs it.

## Decisions made while writing this spec

These fit decisions already recorded, so they were decided here rather than asked:

- Shares are typed as percents with up to two decimals; the core stores the exact fraction. Typing fractions would be easy to get wrong and the spreadsheet uses percents.
- A date that already has a set is edited rather than refused, so the owner never meets a "date in use" error; the panel's title says which it is doing.
- The effective date may be in the past but not in the future.
- The editor is a panel on the allocation tab, not a route, because it is one small form that returns to the table.
- Deleting a set is allowed for any set, not only the newest; sets are only data about plans, and the dates it covered fall back to the set before.
- To move is shown signed, ▲ for buy and ▼ for sell in the bar's colour, no arrow at zero, and no Total for it.
- The bar is green from 95% to 102% of the target amount (950 to 1,020 for a target of 1,000), yellow from 75% and red below, so small market moves don't change its colour and being close shows before being there.
- Target-only classes appear with amount 0.00, so a new target for an empty class can be seen.

## Open questions

None.

## Lesson

None planned (no new lessons are being written for now).

## Notes from the build

- Decided while building: the "don't add up to zero" note (`has_untargeted_value`) looks at top-level lines only, because the top-level moves are what must sum to zero; second-level classes without targets don't trigger it.
- The editor's rows, errors and percent text are all produced by the core (`TargetEditor`, `TargetsCheck`, `RowError`); a group's `problem` carries the percent-worded message that `save_targets` returns as a `shares` field error. A share typed for one class is reported on `shares.<class id>`.
- A set must have at least one top-level share: an empty set adds up to 0%, not 100%, so it is refused.

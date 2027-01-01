# 022: The allocation tab

Status: Done
Phase: 2
Depends on: [spec 017](017-holdings-model.md) (allocation rules), [spec 018](018-holdings-core.md) (`Ledger::allocation`), [spec 019](019-holdings-screens.md) (classes on accounts), [spec 011](011-dashboard.md) (the display currency switch), [spec 014](014-snapshots-list.md) (snapshots)
Last updated: 2026-12-29

## Goal

Show how net worth is split by asset class, today and as it was at each snapshot, at both levels (for example Equities, then US equity), as amounts and percentages. This is the spreadsheet Portfolio tab's "actual" columns, computed instead of typed. Targets come in spec 023 and charts in spec 024; this spec only reads.

## Background

- The model and rules for classifying value, and how allocation always adds up to net worth: [spec 017](017-holdings-model.md), "Classifying value" and "Allocation as of a date".
- The core already computes it: `Ledger::allocation(date, currency)` ([spec 018](018-holdings-core.md), "Allocation") and `newt-cli allocation`. This spec adds a screen on top, in the same style as the dashboard: a read in `newt_core::screens`, amounts as `Amount`, no arithmetic in the UI ([spec 007](007-accounts-screens.md)).
- The plan for the step: [PHASE_2_PLAN.md](../PHASE_2_PLAN.md), step 5.

## Scope

In:
- An **Allocation** item in the sidebar and a screen at `/allocation`.
- A date choice: Today, or any snapshot date.
- The display currency, shared with the dashboard.
- A table of top-level classes with their second-level classes below, amounts and shares, the Unclassified row, and the total.
- Opening a class to see the accounts and holdings that make up its amount.
- Clear messages for a missing exchange rate and for a database with no holdings or classes set yet.

Out (and where it goes instead):
- Targets, the comparison with them and Set targets: spec 023. The table is laid out so a target column can be added.
- Charts of allocation, and allocation over time: spec 024.
- Picking an arbitrary date that is not a snapshot: backlog #40.

## Design

### The screen

Route `/allocation`, sidebar item **Allocation** between Accounts and Snapshots.

1. **Header controls.** A date select. The CAD / USD switch is in the sidebar.
   - The select lists **Today** first, then every snapshot date newest first, each labelled with the date ("2026-12-31"). Dates after today are not offered. The default is Today.
   - The switch sits at the bottom of the sidebar ([spec 032](032-display-currency.md)). It reads and saves the `dashboard_currency` key.
2. **Summary line.** "Net worth on 2026-12-31: 1,000,000.00 CAD". For Today the line says "Net worth today".
3. **The table**, one row per class:

   | Column | Content |
   | --- | --- |
   | Class | The class name. Second-level classes are indented under their parent. |
   | Amount | In the display currency, which the heading names ("Amount (CAD)") so that no figure in the table repeats it, signed (a class with more debt than assets is negative and shown in red as elsewhere). |
   | Actual % | A percentage with one decimal (for example "62.5%") and a thin horizontal bar of that share. A top-level class's share is of net worth; a second-level class's share is of its parent, as on the Portfolio tab (the cell's title text says "of net worth" or "of Equities"). A bar for a negative or missing share is empty. |

   Top-level rows (Unclassified among them) are set apart from the classes under them by a shaded background, bold text and a coloured stripe on the left. Each group of classes under a top-level class opens with a caption ("Within Equities: % of Equities"), and their percentages are smaller, quieter and set in from the top-level ones. The Total row reads 100.0% under Actual % (when shares are shown) and, with targets, reads "100.0% / 100.0%" under Actual / target.

   Rows are in the classes' sort order, each top-level class followed by its children, with **Unclassified** last. Classes with no value on the date are left out (spec 018). A top-level class with some value placed on itself directly shows a child row "(not split)" only when another class below it is listed too. Alone, that row would only repeat the parent, so it and the "Within" line are left out. The last row is **Total**, equal to net worth.
4. **Shares are not shown** (a dash instead) when net worth, or the parent's amount, is zero or negative, as spec 017 says.
5. **Unclassified hint.** When the Unclassified row is shown, a note below the table says "Some value has no asset class." with a link to Accounts. Its Details read: "It shows as Unclassified. Give the account a class on its account form, or enter its holdings, so it is counted in the right place."
6. **Empty state.** When there is no value at all on the chosen date (no entries yet), the screen says "Nothing to show on this date." and shows no table.
7. **Missing rate.** When a rate is missing for the date, the screen shows the core's message naming the missing rates (the same wording as the dashboard) and no table. It does not guess.
8. **What is behind a class.** Each class with something behind it has a ▸ before its name. Clicking the name opens the row and lists what makes up its amount, grouped by account: accounts in name order (ignoring case), and within one account the largest first (debts, being negative, last). Each line has the account's name, the holding's ticker (its name without a ticker) after it when the value comes from a holding, and the amount. A top-level class counts everything in the classes below it; a second-level class, "(not split)" and Unclassified count only their own. The account name links to the account's page. The lines add up to the row's amount, since they are the same pieces the allocation placed. Clicking again closes the row. Several rows can be open, and they stay open when the date or currency changes; nothing is saved between visits.
9. **No holdings yet.** When no entry has holdings and no account has a class, everything of investments shows as Unclassified; the hint above covers it. Nothing else special is needed.
10. **Past mix estimate** ([spec 040](040-past-mix.md)). On a date before today that a stored mix covers, the Unclassified money is shared among the classes of the mix. A row, a part behind it and an amount to move that include estimated money read "≈ 1,200", with "≈ Estimate" under the table. Net worth and the Total row are the same as without a mix, and are not marked. `newt-cli allocation` marks the same amounts.

Changing the date or currency reloads the screen. The chosen date is not saved between visits (Today is the default every time); the currency is.

### Core: `newt_core::screens::allocation`

A new module `crates/newt-core/src/screens/allocation.rs`, read only apart from sharing the currency setting that `dashboard.rs` already saves.

```rust
pub fn allocation_screen(db: &Db, date: Option<&str>, display_currency: &str, today: NaiveDate)
    -> ScreenResult<AllocationScreen>;
```

- `date` is `None` for Today, or a `YYYY-MM-DD` string that must be today or earlier (otherwise a field error on `date`). Any valid past date is accepted by the core, so the CLI or a later screen can ask for one; the UI only offers snapshot dates.
- `display_currency` is parsed as in `dashboard_screen` (CAD or USD).

```rust
pub struct AllocationScreen {
    pub date: String,                     // the date shown
    pub is_today: bool,
    pub currency: String,
    pub dates: Vec<DateChoice>,           // Today first, then snapshot dates newest first; `value` is "" for Today
    pub net_worth: Option<Amount>,       // None when a rate is missing
    pub missing_rate: Option<String>,    // the message naming the missing rates; then `rows` is empty
    pub rows: Vec<AllocationLine>,
    pub has_unclassified: bool,
}

pub struct DateChoice { pub value: String, pub label: String }

pub struct AllocationLine {
    pub label: String,                    // class name, "(not split)", or "Unclassified"
    pub estimated: bool,                  // includes past mix money (spec 040); also on ClassPart
    pub depth: u8,                        // 0 top level, 1 second level
    pub parent_label: Option<String>,     // for the "of Equities" text
    pub amount: Amount,
    pub share: Option<String>,            // exact fraction as a string, None when not shown
    pub share_text: Option<String>,       // "62.5%", rounded to one decimal here, not in the UI
    pub parts: Vec<ClassPart>,            // by account name, then largest first
}

pub struct ClassPart {
    pub account_id: String,
    pub account: String,
    pub holding: Option<String>,          // ticker, or name; None for a balance not listed as a holding
    pub amount: Amount,
}
```

It calls `Ledger::load` and `Ledger::allocation_with_past_mix(date, currency, today)` (whose `sources` give each account's and holding's part of each class) and flattens each `AllocationRow` into lines (the top amount, then its children). A missing rate is not an error: the screen comes back with `missing_rate` set to the dashboard's wording, `net_worth` empty and no rows, so `dates` stays on offer and another date can be picked. Shares are rounded half away from zero to one decimal place only for `share_text`. No float anywhere, and the UI does no arithmetic.

A Tauri command `allocation_screen(date: Option<String>, display_currency: String)` wraps it and the currency read/save reuse the dashboard's commands. Bindings are regenerated.

### UI

`app/src/lib/Allocation.svelte` and `app/src/routes/allocation/+page.svelte`, plus the sidebar item. The share bar is a plain styled element (no chart library). Colours follow the existing negative-amount style. The component follows `Dashboard.svelte` for loading, error and currency handling.

## Acceptance criteria

- [x] `allocation_screen` for a made-up ledger returns rows whose top-level amounts add up exactly to `net_worth`, with children's amounts adding up to their parent's amount.
- [x] Each worked example in [spec 017](017-holdings-model.md) that has allocation numbers (a brokerage with holdings, a money market fund, real estate as equity, before holdings were recorded) gives its stated amounts on the screen.
- [x] Shares are a fraction of net worth at the top level and of the parent at the second level, rounded to one decimal in `share_text`; they are `None` when the base is zero or negative.
- [x] A past snapshot date shows that date's allocation, including a class that had value then and none now (and the reverse).
- [x] A future date is refused with a field error; a missing FX rate gives the dashboard's error and no table.
- [x] The date list holds Today and every snapshot date newest first, none in the future.
- [x] Unclassified shows last and only when it has value, with the hint; "(not split)" shows only beside another class below the same parent.
- [x] Opening a row lists its accounts and holdings, which add up to its amount; a top-level class includes those of the classes below it.
- [x] The currency switch is shared with the dashboard, and switching reloads the table in the new currency.
- [x] Component tests for the table (indentation, negative amounts, dashes for missing shares, Unclassified hint, empty state, error state) and for the date and currency controls; a Playwright flow: open Allocation, pick a snapshot, switch currency.
- [x] `cargo fmt`, `cargo clippy -- -D warnings` and `cargo test` pass; `npm run check` and the UI tests pass; `bindings.ts` is current.
- [x] Docs updated: specs index, PHASE_2_PLAN (step 5 spec link and status), ARCHITECTURE (route and screen), REQUIREMENTS if needed, BACKLOG (#40, #41).

## Decisions made while writing this spec

These fit decisions already recorded, so they were decided here rather than asked:

- Dates are Today plus snapshots only (an arbitrary date picker is backlog #40), because snapshots are the dates the owner compares in the spreadsheet.
- The currency setting is shared with the dashboard so the two screens agree.
- No chart on this screen; allocation charts are spec 024.

## Open questions

None.

## Lesson

None planned (no new lessons are being written for now).

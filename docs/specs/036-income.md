# 036: Income and the yearly money flow

Status: Done (the owner's figures are still to be loaded; see the [build plan](036-income-plan.md))
Phase: 4
Depends on: [005 calculations](005-calculations.md), [032 display currency](032-display-currency.md), [009 FX rates](009-fx-fetch.md)
Last updated: 2027-01-01

## Goal

An **Income** screen that replaces the spreadsheet's yearly income table and the separate yearly money-flow diagram: what came in each year, where it went, and how much of net worth growth came from saving and how much from investments.

## Background

The owner's spreadsheet has one row per year, typed by hand (see [SPREADSHEET.md](../SPREADSHEET.md)). A second spreadsheet has one tab per year listing what came in and went out, one total per category, which is pasted into a diagram tool to draw a Sankey diagram (boxes joined by bands whose width is the amount). The two don't always agree with each other. [Build plan](036-income-plan.md).

## Scope

In:

- Past years kept exactly as typed.
- Yearly lines (one amount per category, or several that add up), from which new years are worked out.
- A table of years, four headline figures, two charts and a money-flow (Sankey) diagram for each section.
- Named sections, each holding the lines of one period within a year, with a one-page editor and a way to start one from another's rows.
- Bringing both spreadsheets' figures in from a private file.

Out:

- Help with gathering each year's figures, and importing from a budgeting app ([backlog](../BACKLOG.md)).
- Entering single transactions.
- Tax calculation.
- Any change to Targets, Retirement or their typed rental income ([spec 029](029-goals.md)).

## Design

### The records

**Category.** Something lines are filed under. It has:

| Field | Meaning |
| --- | --- |
| name | Unique within its type, ignoring capitals |
| type | `income`, `deductions`, `saving`, `spending` or `rental` |
| counts as | Which table figure it feeds: `salary`, `interest` (interest and dividends), `capital_gains`, `rent`, `rental_cost`, `rental_tax`, `not_tax` (a deduction left out of total tax) or `none` |
| usual direction | `in` or `out` |
| sort order | Order in lists and diagrams |

`salary`, `interest` and `capital_gains` are allowed only on `income`; `rent`, `rental_cost` and `rental_tax` only on `rental`; `not_tax` only on `deductions`. A deductions category is a **Tax** unless it is **Not tax**, such as insurance: it is still listed and drawn, but is not part of total tax or take home. Saving needs no "counts as": the whole type is savings growth.

A database starts with no categories. When the first section is made or shown with an empty list, these are created, all editable: income (Salary and Bonus as `salary`, Interest and dividends as `interest`, Capital gains as `capital_gains`, Employer match and Other income as `none`), deductions (Income tax, Payroll tax, Benefits as `not_tax`), saving (Investments, Retirement savings, Cash savings), spending (Housing, Food, Transport, Other spending), rental (Rent as `rent`, Rental expenses as `rental_cost`, Rental tax as `rental_tax`, Mortgage prepayment as `none`). Income and Rent are `in`; the rest are `out`.

**Section.** The lines of one period:

| Field | Meaning |
| --- | --- |
| name | Any text, unique ignoring capitals, such as `2030` or `2030-Q1`. The section named after its year (`2030`) **is that year** in the Years table and charts; any other only draws its own money flow, so nothing is added up twice. A name that is a year needs dates in that year (the Add pop-up sets them) |
| from, to | The first and last day of the period, both in the same year |

**Line.** One amount in one section:

| Field | Meaning |
| --- | --- |
| section | The section it is in |
| year | The year it counts in: its section's. A row's own dates can differ, so a tax refund is entered in the section for the year it is for, not the year it arrives |
| from, date | The first and last day it covers. A single payment has both the same |
| category | As above |
| amount | Exact decimal, **signed: money in is positive, money out is negative** |
| currency | CAD or USD |
| whole period | Whether the amount is a total for the section's whole period rather than a payment on its dates |
| source | Optional short text: who paid or was paid |
| note | Optional |
| blank | A row still to be filled in. Its amount is 0, and nothing adds it up, draws it or imports over it |

**Year.** At most one record per year, with an optional **typed USD to CAD rate** (overrides the year's average) and optional typed figures, all in CAD: salary, gross rent, interest and dividends, gross, net salary, net rental, net interest and dividends, net, total tax, take home, capital gains, net worth at close, savings growth. A year with any typed figure is a **typed year**.

**Average rate.** One per year, worked out by NeWT and never typed (below).

All of these are written through the core's write path with `changes` rows, use UUIDv7 ids and are in the JSON export. Old backups restore with none.

### Converting currencies

**The year's rate** is the typed rate if there is one, else the year's **average rate**.

The average is the mean of the Bank of Canada's daily USD to CAD rates for that year, to four places ([spec 009](009-fx-fetch.md) series: `FXUSDCAD` from 2017, the noon rate `IEXE0101` before). For a finished year this is the Bank's annual average. For the current year it covers the days published so far. An average asked for before its year was over is fetched again, at most once a day, until it has been asked for after the year, when it is final. There is no average before 2008, the first whole year of daily rates. It is fetched when the Income screen is shown in USD and a year on it has neither a typed rate nor a final average, and in either view when such a year has a USD line, a bank figure typed in USD, or lines while a counted bank account holds USD ("Change in bank balance"). It is kept, so the screen works offline afterwards. A failed fetch says so in one line and changes nothing.

Every line of a year is converted at **the year's rate**, so the year's figures all use one rate: amounts are entered in the currency on the document, such as a salary in USD from a tax slip. A line's date does not choose its rate; its year does. Only when the year has no rate at all (no typed rate, and no average yet) is the latest stored rate on or before the line's date used until the average is fetched. With no rate at all, the line is shown unconverted and every total that needs it is blank, with one line naming the missing rate.

Figures follow the app's CAD / USD switch ([spec 032](032-display-currency.md)). In the USD view a CAD line is divided by the same rate. A typed year's amounts are divided by the year's rate, else the latest stored rate on or before 31 December. Its net worth at close is a balance rather than a total, so it uses the typed rate, else the latest stored rate on or before 31 December, else the average. With no rate, the column is blank, as are the running totals from that year on. Nothing is rewritten by switching.

### Yearly figures

A **typed year** shows its figures exactly as typed, including ones that aren't the sum of their parts. An empty figure stays empty. Lines for that year feed only the money flow.

Any other year that has lines in the section named after it is **worked out**. A "sum" below adds the signed, converted lines of that section:

| Figure | Worked out as |
| --- | --- |
| Salary (gross and net) | Sum of `salary` categories |
| Gross rent | Sum of `rent` |
| Interest and dividends (gross and net) | Sum of `interest` |
| Gross | Salary + gross rent + interest and dividends |
| Net rental | Sum of `rent` and `rental_cost` (costs are negative lines, so they subtract). Before tax |
| Net | Salary + net rental + interest and dividends |
| Total tax | Minus the sum of the `deductions` lines that are tax and the `rental_tax` lines, so a refund lowers it |
| Take home | Net − total tax |
| Capital gains | Sum of `capital_gains` |
| Savings growth | Minus the sum of all `saving` lines |
| At close | Net worth at the last snapshot of that year ([spec 005](005-calculations.md)) |

A figure with no lines behind it is blank, not zero. A total leaves out blank parts and is blank only when all its parts are.

For every year, typed or worked out:

- **Growth** = at close − the year before's at close (typed if that year is typed, else its snapshot). Blank if either is blank or both are zero.
- **% growth** = growth ÷ the year before's at close, whole percent. Blank if that is zero or blank.
- **Investment growth** = growth − savings growth. Blank if either is.
- **Added up over all years shown**: running totals of Salary, Gross, Net and Take home from the earliest year to this one. Salary here is gross salary.

In the USD view growth is the difference of the two converted closes.

### The Income screen

A sidebar entry **Income**, after Retirement, with a **Years / Sankey** switch beside the title. It opens on Years. On the right of the title row, on both views, are **Add** and **Edit**; while editing they are **Done** and **Cancel** in the same place, and the row stays at the top of the window as the page scrolls. "Section" below is the record; the screen calls it an entry.

- **Add** opens a pop-up in the middle of the window, **Add income**: **Name**, **From**, **To** (this year to begin with) and **Start with the rows of** (Nothing, or any section; the latest to begin with), then **Create** and **Cancel**. To can't be in a later year than this one. Create makes the section and opens it for editing.
- **Edit** opens the editor ([Editing](#editing)) in place of what is under the summary card, showing the section picked in the card. The charts are left out while editing. From Sankey it switches to Years. A year with only typed totals opens on Typed totals.
- **Done** saves what is typed and goes back to the table; a refused save stays in the editor. **Cancel** drops what is typed and goes back. While something is unsaved, the Sankey switch is held.

**Years:**

- One **summary card**, above everything on both views and while editing, with an **Income entry** dropdown and four figures for the entry picked: Gross income, Take home, Savings growth, Investment growth. It is the only place a section is picked. It lists every section by name, and each year of typed totals that has no section named after it, newest year first with the year's own entry first. An entry named after its year shows that year's figures; any other shows what its own lines add up to, and no investment growth. It opens on the entry of the latest finished year with figures. A missing figure shows as a dash. While something is unsaved the dropdown is held.
- Chart **Income by year**: lines for Gross, Salary (gross), Net, Take home and Capital gains.
- Chart **Where net worth growth came from**: stacked bars of savings growth and investment growth, negative parts below zero. Each part has its share of what grew net worth that year, to a whole percent, the two adding to 100%. A negative part counts as nothing and has no share, so the other is 100%. A year where a part is unknown, or neither is above zero, has no shares. Shares show on hover, and at full size also inside the bars (in a part at least 6% of the chart's height) and in the table. The Charts screen fetches missing rates as the Income screen does.
- Both charts are small here. A click on a chart, or on its title, opens the [Charts screen](030-projections.md) at that chart, under an **Income** heading after the dashboard's charts. There it is full width and tall, with its own **1Y / 3Y / 5Y / All** switch (1Y, 3Y and 5Y show that many years and can be dragged back; with one year, two show) and **Show as a table** with every year's figures.
- The table: a column per year, newest first, scrolling sideways with the row names kept in view. Rows, under headings: *Gross income* (Salary, Rental (gross), Interest + dividends, **Gross**), *Net income* (Salary, Rental, Interest + dividends, **Net**, Total tax, **Take home**, Capital gains), *Net worth* (**At close**, Growth, % growth, Savings growth, Investment growth), *Added up over all years shown* (Salary, Gross, Net, Take home). The year's rate is the first row, muted when it is the average. The current year's heading says "so far".
- The table itself is not editable. Typed totals are changed from the editor.

**Typed totals** is the last choice in the card's dropdown while editing; the card keeps the figures of the year picked before. It shows the table with the typed figures and rates as fields, saved by **Done**. The fields are in CAD in either view, and the currency switch is held meanwhile. Only years that were changed are saved, and a year saved elsewhere since it was opened is refused. Emptying every figure of a year is refused: use **Delete** under the year, which takes effect at once (it asks first, and says the year will then be worked out from its lines, or disappear if it has none) and keeps the rate. A rate can be typed for any year shown; left empty, the average is used. **+ Add a past year** (up to the current year) adds a typed column for a year that has no lines; it needs at least one figure. 

Charts skip blank values: a chart with no figures at all is left out, and a line joins the years on either side of a gap. The charts run from the oldest year to the newest and include the current one, labelled "so far". In the USD view a year with no rate has no figures, so the summary card lists only the years that can be shown. With no years and no lines the screen says "No income yet."

**Sankey:** under the summary card, for the section picked in it, **Where 2030-Q1's money came from and went** (made-up section) and, if it has rental lines, a second **Rental** diagram. Nothing is edited here: **Edit** opens the shown section. A small **$ / % / ✕** switch (Amounts, Percent, Hidden) at the top right of the first diagram's card chooses what the diagrams write, on the boxes and on hover: the dollar amount, the share of the middle box (**Income**, or **Rental income** for rental), or the names alone. No dollar amount shows anywhere on the view in the last two (the summary card's figures read •••), so a diagram can be shared; the bands keep their widths. It starts on Amounts each time the Income screen is opened. The snapshot PDF is not affected. For a year with no section it says "No amounts entered for 2030.", and for a section with nothing to draw, "No amounts to draw for 2030-Q1 yet."

### Editing

The editor sits under the summary card, and shows the section picked there. For a year with no section and no typed totals it says "No income entries yet. Press Cancel, then Add."

- Copying brings every row of the chosen section, with blank amounts and its category, source, note and currency. A row for the whole period covers the new period. A dated row keeps its place in the period (the same day a year later, say) if it still fits inside, else it covers the whole period. From one year to another, years named in notes are moved on by the same number. The new section and its rows are saved at once.
- The first section made on an empty category list creates the starting categories (above).

Below the buttons is the shown section:

- Titled "2030 income", with **Edit categories**. **Done** and **Cancel** in the title row save and drop what is typed.
- **Entry name**, **From**, **To** and **Delete entry** (asks first; deletes the section and its rows). Changing the period moves the rows that cover the whole period with it.
- With something unsaved, the dropdown and the Sankey switch are held.
- Under that: "Enter each amount once: income before tax under Income, then where it went. Type a minus for money back." **Details…** says where it went (Deductions, Saving or Spending, with Rental separate), how stock pay is entered, that money put into savings or investments is Saving, what is left out (other transfers between own accounts, credit card payments, investments rising or falling in value), that large "Small differences" (or "Left over") usually means something is missing or counted twice, that empty boxes are left out, each row is CAD or USD, and that the diagram is on Sankey after Done.
- Each type has one line on what goes in it and where to find it: pay statements and tax slips (income), the last pay statement (deductions), pay and account statements (saving), a budgeting app or bank and card statements (spending), rental records (rental).
- A table with a part for each type (income, deductions, saving, spending, rental), listing every category, including those with nothing in them.
- Columns: category, source, from, to, whole year (**Whole period** when the section isn't a calendar year), note, the section's amount and currency. No other section's amounts are shown. A new row starts in the currency its category used in the section with the same days a year earlier, else in the latest that ended before this one started, else CAD.
- Each line is a row under its category, and a category with none has one empty row. **+ Add a row** under every category adds a whole-period total in the currency of its last row.
- Every row has **From** and **To** dates and the tick box. Ticked, the dates are the section's, greyed out; new rows start so. Unticked, they can be set, and From can't be after To.
- **×** at the end of a row removes it. Nothing is deleted until Done.
- Amounts are in the category's usual direction: a minus means money going the other way, such as a tax refund. 0 means there was nothing.
- A row with an empty amount and a source or note is kept on Done as a row to fill in, shown in yellow. It adds to no total, table or diagram. One with neither is no line, and emptying such a line deletes it; a copied row that never had either stays until it is removed.
- Above the table, **N of M filled in** counts the rows that have an amount, a source, a note or were saved, and **Show only what's left** hides the rest. Each part's heading counts its own.
- Each part's heading shows the total of what is typed, in the display currency; rental has none. One with a line that can't be converted shows none.
- On a typed year a note says the Years table keeps its typed totals and these entries feed Sankey only.
- **+ Add a category** under each part, and **Edit categories**, open the category list. A category can be added with amounts unsaved; what is typed stays and the new category gets an empty row. Opened from a part, the list closes once the category is added. Changing, moving and deleting existing categories wait until nothing is unsaved, so that a change never reinterprets what is typed, and the list says so. The table, Done and Cancel wait until the list is closed.
- With something unsaved, the currency switch is held and the lines stay as opened.
- **Done** writes the section and the changed lines in one write. A line left as it was is not rewritten. If the section or its lines were changed elsewhere since it was opened, the save is refused. A refused line is marked.

**Edit categories:** add, rename, change what it counts as and its usual direction, reorder within a type, and delete. A category with lines can't be deleted and its type can't change. Changing the usual direction changes how amounts are shown, not the stored amounts.

### Lines from before sections

Opening a database that has lines in no section makes, for each of their years, one section named after the year and covering it, and puts the lines in it. Nothing else of a line changes, and it is written through the core's write path like any other change. Upgrading a file that has income lines writes a safety backup (`newt-before-income-sections-…`) first.

### The diagrams

A diagram draws one section's lines; the Years table and the charts add up the section named after each year. The diagrams also show what is not in the table's totals, such as insurance under Deductions; rental tax is drawn in the rental diagram.

Each category's lines in the section are first netted into one signed, converted amount. Categories netting to zero are left out.

*Main diagram*, left to right: sources → **Income** → **Deductions**, **Saving**, **Spending** → categories.

- Every non-rental category that nets positive is a source into Income. For a category that is usually `out` (refunds bigger than payments) its label adds "(money back)".
- A deductions, saving or spending category that nets negative hangs off its group.
- An income category that nets negative (a purchase bigger than a sale) hangs straight off Income.
- What is left over (what came in less what went out) is split in two when the bank change is known (below): **Change in bank balance** and **Small differences**. Either can be negative, and then it is a source into Income instead of an end box.
- When the bank change isn't known, one box takes it: **Left over** if more came in than went out, else a source **From savings**.

*Rental diagram*: rental categories that net positive → **Rental income** → those that net negative, with **Cash** taking what is left, or a source **Shortfall** supplying what is missing. A usually `out` category that nets positive is marked "(money back)" here too.

If a line can't be converted, the diagram it belongs in is left out.

The diagrams are drawn with ECharts' Sankey chart. Each box shows its name and, as the switch says, its amount, its share or nothing more. A share is to one decimal, and one that would round to nothing is `<0.1%`. The core returns the boxes and bands, with amounts and shares; the UI only draws them.

### Change in bank balance

*Which balances.* Asset accounts whose name or type name contains "checking" or "chequing", and liability accounts whose type name contains "credit card". Nothing else, so that moves between savings and investments don't count. A card's balance is what is owed, so owing less is an improvement. Balances are the owned share.

*Which dates.* The start is judged at the day before the section's From, the end at its To (today, for a period still running). For each account: the last balance on or before that day, or a later one within 31 days if it is closer. With none on or before it: zero if the account opened after it, else the first balance within 92 days after it. A closed account is zero from its closing date.

The change is the end less the start, added up per currency and then converted at the section's year rate (as its lines are), so that exchange rate moves don't count.

The change isn't known when no account counts, when a counted account has no balance for the start or end (the accounts are named), or when no counted account has a balance dated after its starting one.

*Typed figures.* Two per section, each with its currency, CAD or USD: **Change in bank balance** (used instead of the balances; negative when they fell) and **Last year's refund received** (negative for tax paid instead). Both are optional and kept on the section. Copying a section doesn't copy them.

*The split.* Rent received and rental costs go through the bank too, so the section's rental cash (what the rental diagram leaves as **Cash**, negative for a **Shortfall**) is taken off. Kept = bank change less the refund less the rental cash. If a rental line can't be converted, the change counts as not known. Small differences = what is left over less kept. A refund counts in the income of the year it is for, so it is never added to this section's income; it only explains part of the bank change.

*On screen*, under the diagrams, a card **Change in bank balance** lists, in the display currency: how much bank and card balances went up or down; last year's refund (when typed); the rental cash (when there is any); then, after either, **Kept from {section} income** (or **Taken from the bank in {section}** when negative); **Small differences**; **Total left over**. One line says where the change came from (typed, or the first and last balance dates used). **Details…** says what counts and lists each account with the balance and date used at both ends, in its own currency. When the change isn't known, one line says why and no figures are listed. **Type the figures** opens the two boxes with **Save** and **Cancel**; while they are open, the year dropdown, Add, Edit, the view switch, the figures switch and the currency switch are held. With the diagrams set to **Percent**, the card shows each figure as a share of the Income box; with **Hidden**, no figures. Either way it writes no dollar amount, so the account table and **Type the figures** are left out.

### Bringing figures in

`newt-cli import-income <file.toml> --db <path> [--dry-run]`, run by an agent for the owner. The file is private and never committed. All values here are made up:

```toml
[[year]]
year = 2029
usd_rate = "1.25"
salary = "100000"
gross = "110000"
at_close = "500000"
savings_growth = "20000"
# Also gross_rent, interest, net_salary, net_rental, net_interest, net,
# total_tax, take_home and capital_gains.

[[category]]
type = "spending"
name = "Food"

[[category]]
type = "rental"
name = "Rental tax"
counts_as = "rental_tax"
direction = "out"

[[line]]
year = 2029
date = "2029-12-31"
type = "rental"
category = "Rental tax"
amount = "1000"
currency = "CAD"
whole_year = true
sign = "opposite"
```

- Amounts are strings. A line's `amount` carries **the sign it has in the spreadsheet**. A year's figures are copied as typed; a dash or an empty cell is left out.
- Lines go in the section named after the year, which is made (covering the whole year) if there is none; other sections of that year are left alone. `add-income-rows` does the same.
- `whole_year` defaults to `false` and is never guessed from the date. A whole-year total is dated 31 December of its year.
- A line may also have `source` and `note`. Its `date`, `type`, `category`, `amount` and `currency` are required, and a zero amount is refused. Amounts have no thousands separators.
- `counts_as` defaults to `none`; `direction` defaults to `in` for income and `out` otherwise. Categories are matched by type and name ignoring capitals; an existing one keeps its settings, except that a `counts_as` the file gives replaces its own (the preview says so). A line naming a category that is neither there nor in the file refuses the import.
- Both `[[year]]` entries and lines are **replaced by year**: a year in the file's `[[year]]` list has its typed figures and rate set to the file's; a year that has `[[line]]` entries has all the lines of its section named after the year replaced by them. Other years and sections are untouched.
- A safety backup is written first, then everything in one write. A file that changes nothing writes nothing.

**Signs are never changed silently.** A line is *against the usual direction* when an `out` category has a positive amount or an `in` category a negative one.

- In deductions this is a refund: it is stored as written and listed under "Money back".
- Anywhere else the line needs a `sign` answer: `"as-typed"` stores it as written; `"opposite"` stores it negated and adds "Typed as 1000 in the spreadsheet" to its note. Without an answer the import is refused. `"opposite"` on any other line, a deductions refund included, is refused.

A stored line that already says what a file's line says is kept rather than replaced. After saving, the average rate is fetched for each year with a USD line that lacks one; a failed fetch says so and leaves the import saved.

`newt-cli add-income-rows <file.toml> --db <path> [--dry-run]` sets up a year's rows to fill in from a private file of `[[row]]` entries (`year`, `type`, `category`, `currency`, `source`, `note`, optional `date`). It writes and changes no amount. Rows go in the year's section named after the year. Each row takes at most one stored row of that section and category: one with the same source and note, else one with neither, which is given the row's. The rest are added blank. Categories must exist. A safety backup is written first.

`--dry-run` lists the categories matched and created; per year, the typed figures to be set and the totals of the lines by type; every line marked whole year, and every other line dated 31 December; every "Money back" line; and every line against the usual direction with its answer, or "needs an answer" and the year's totals both ways.

## Acceptance criteria

- [x] A row with a source or note is kept with no amount and counts for nothing
- [x] A section can be made with any name and period in one year, empty or with another's rows blank
- [x] Only the section named after a year is added into it, and each section draws its own money flow
- [x] Lines from before sections are put in one section per year, nothing else of them changed
- [x] A typed year shows exactly the typed figures; empty ones are blank
- [x] A year without typed figures is worked out as in the table above, with blanks where there are no lines
- [x] Growth, % growth, investment growth and the running totals follow the rules above
- [x] Every line of a year converts at the typed rate, else the year's average, in both directions
- [x] Total tax is taxes on deductions plus rental tax, less refunds; net rental is before tax; insurance is listed and not counted
- [x] The screen has the summary card, both charts, the table, both diagrams, the editor and Edit categories
- [x] The screen has only Years and Sankey; Add is a pop-up, and Edit shows the editor under the summary card until Done or Cancel
- [x] The editor saves only changed lines, deletes emptied ones and refuses a stale save
- [x] Both diagrams balance: every box's inflow equals its outflow or it is an end box
- [x] `import-income` never changes a sign without a `sign = "opposite"` answer, and `--dry-run` writes nothing
- [x] `cargo fmt`, `cargo clippy -- -D warnings`, `cargo test` and the UI checks and tests pass
- [x] Docs updated (DECISIONS, REQUIREMENTS, ARCHITECTURE, NEXT_STEPS, BACKLOG, AGENTS command row)

## Open questions

None. The owner approved the plan and the mockups, and decided that new years are worked out from yearly lines, that spending is one total per category, and that there is a new diagram every year. The owner later chose named sections, with any name and period, each copyable to start another; one rate per year for every line, total tax as above, and refunds counted in the year they are for, so that the table and the diagrams give one set of numbers.

## Lesson

Drawing flows from data: turning signed lines into a diagram's boxes and bands in the core, and keeping typed history apart from worked-out figures.

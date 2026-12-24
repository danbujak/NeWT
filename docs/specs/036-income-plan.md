# 036 build plan: Income

Spec: [036](036-income.md). Five PRs, each small enough for its own short piece of work and useful on its own. All rules live in `newt-core`; the screen contract goes in a new `screens/income.rs`. Each PR adds core and component tests, regenerates `bindings.ts` if it changes a command, and marks its part of the spec.

| PR | What the owner gets | Work | Needs |
| --- | --- | --- | --- |
| 1 | An Income screen with the past-years table, editable | Migration `0011_income.sql` with **all three** tables (`income_categories`, `income_lines`, `income_years`); model, write path, JSON export; typed years, average rates (`fx::year_average`, `income_rates` table), growth and running totals in a new `income.rs`; `import-income` for `[[year]]` in `income_import.rs`; sidebar entry, `Income.svelte` with `IncomeTable.svelte`, Edit, Add a past year, Delete typed figures | — |
| 2 | The four tiles and two charts | `IncomeCharts.svelte` from the data PR 1 already returns; chart option builders in `charts.ts` | 1 |
| 3 | Yearly lines, and years worked out from them | Category and line writes, starter categories, the conversion rules and the whole-year tick box, fetching the year's average rate, worked-out years in `income.rs`; the Money flow view with `IncomeLines.svelte`, the line form and Edit categories (no diagram yet); income data in the sample database | 1 |
| 4 | The money-flow diagrams | Boxes and bands in a new `income_flow.rs`; register ECharts `SankeyChart` in `echarts.ts`; `IncomeFlow.svelte` above the lines table | 3 |
| 5 | Lines can be brought in from a file | `[[category]]`, `[[line]]`, the sign rules and the dry-run lists in `income_import.rs`, including `whole_year` | 3 |

**In parallel:** 2 with 3, then 4 with 5. 1 and 3 each go alone before what depends on them. PRs 2 and 3 both add a line to `Income.svelte`, so whichever merges second merges `main` first.

## Loading the owner's figures (last, not a PR)

After all five have merged, the agent writes the import file outside the repository from the owner's two spreadsheets:

- **Past years:** every year that has figures in the yearly income table, cell values as typed. The sheet's year rates are a simplification, so they are left out and NeWT's average is used; the preview shows any year where the two differ by more than a cent in the dollar. Years before 2008 keep the sheet's rate. The sheet's computed columns (growth, investment growth, running totals) are not imported.
- **Lines:** years that have a line list are copied line for line, including source names (lines have no rate of their own), skipping rows with no amount. The oldest year is not laid out as a list, so it is taken from the matching column of the sheet's summary tab: one CAD line per category, dated 31 December and marked whole year. Totals dated 31 December on other tabs are marked too.

It runs `--dry-run`, shows the owner the preview with each line that needs a sign answer and a recommended answer, and loads only after their go-ahead. The safety backup is written by the command. Afterwards it checks each typed year on screen against the sheet, and each year's line totals against the summary tab, and reports differences rather than fixing them.

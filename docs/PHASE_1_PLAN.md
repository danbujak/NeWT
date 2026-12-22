# Phase 1 build plan

Last updated: 20 Dec 2026. Status: agreed.

This is the map of phase 1 (core net worth, see the [README](../README.md)): the stages, what each spec adds, the order they are built in, and how each one is tested. Each spec still gets written in full in [specs/](specs/) before it is built, and is built straight away unless it raises an open question for the owner (see "Working without waiting on the owner" in [AGENTS.md](../AGENTS.md)). This doc is the overview that ties them together; where a spec and this doc disagree, the spec wins and this doc gets fixed.

## Milestones

Phase 1 is built in three milestones, plus a fourth for the polish found by using it. Each one ends with something the owner can run and check.

| Milestone | Specs | What you can do at the end |
| --- | --- | --- |
| **M1. The core works from the command line** | 003, 004, 005, 006, 012 | Run `newt-cli import` on the spreadsheet, then `newt-cli networth --as-of 2019-06-30` and get the same total as the spreadsheet's History tab, for all 50 snapshots (or a difference you have checked and accepted); look at accounts, history and growth with `newt-cli accounts`, `newt-cli history` and `newt-cli growth` |
| **M2. The app works on real data** | 007, 009, 010 | Open NeWT on macOS or Windows, see your accounts and their history, add and edit accounts, update balances from the Accounts list (first built as an Update all page, replaced by [spec 026](specs/026-inline-balance-update.md)) with the USD to CAD rate fetched for you, and record snapshots |
| **M3. Phase 1 complete** | 011, 008 | See the dashboard and charts from the mockups, export everything to CSV or JSON, and back up and restore the whole database |
| **M4. Polish** | 013, 015, 010 addition (Mark the rest unchanged), 014 | Edit the type and tax treatment lists, see last 4 digits and institutions wherever accounts are listed, have accounts named consistently after a map update, mark every unchanged account at once before a snapshot, and list, edit and delete past snapshots |

## The specs

Spec 007 ("phase 1 screens") is split into three specs (007, 010, 011) so that each PR can be reviewed in one sitting, and fetching FX rates gets its own spec (009), because it was promoted to a Must after the first list of specs was made. Spec numbers are IDs, not the build order; the order is in the next section.

| # | Spec | What it adds | Depends on |
| --- | --- | --- | --- |
| 003 | Repository scaffold and CI | The Cargo workspace with empty `newt-core` and `newt-cli` crates, the Tauri 2 + SvelteKit app showing one window that calls one core function (the app version) through a typed command, and CI on macOS and Windows. No features yet: it proves every layer is wired together and builds on both platforms. | none |
| 004 | Core types and storage | The domain types from [spec 001](specs/001-data-model.md) (`Money`, `Currency`, `Ownership`, account, entry, part, FX rate, check-in, group, annotation), the first numbered migration that creates every table, the single write path that saves a record and its `changes` row in one transaction, and create, read, update and delete for each record, with every validation rule from spec 001. Seeds the starting type and tax treatment lists. | 003 |
| 005 | Net worth calculations and growth metrics | Net worth as of any date in any display currency, rollups (category, type, tax treatment, tax class, institution, currency, group, part kind), appreciation, and the spreadsheet's growth metrics (change since last check-in, YoY change and %, average monthly growth since start, over 2 years and for the latest period). Missing FX rates are reported, never guessed. | 004 |
| 006 | Spreadsheet history import and golden test | `newt-cli import` in the CLI: reads the Archive and year tabs, maps the spreadsheet's rows onto accounts, entries and parts as spec 001's mapping table describes, matches drifted account names through a mapping file you confirm (kept outside the repository), and creates one check-in and FX rate per snapshot. `newt-cli networth --as-of` prints the total. | 004, 005 |
| 012 | CLI query commands | `newt-cli accounts` (accounts grouped by type, then institution, with their latest balances) and `newt-cli growth` (one date's net worth, totals by category and type, appreciation and growth metrics), so imported data can be looked at before the screens exist. `newt-cli history` (net worth and growth at every check-in) comes with 006. | 005, 006 |
| 007 | App shell and accounts screens | The real app layout and navigation, the accounts list (grouped by type, then institution), account detail with its entry history, and the forms to add, edit and close accounts, add and edit single entries, and manage groups. Commands are generated with `tauri-specta`; no rules in Svelte. | 004 |
| 009 | FX rates from the Bank of Canada | Fetches the USD to CAD rate for a date (latest business day on or before it) from the Bank of Canada's public API, stores it with its source and date, allows a manual override, and falls back to typing the rate when offline. | 004 |
| 010 | Update all and Record snapshot (the Update all page was replaced by spec 026) | Every open account with its last balance, accounts not updated since the last snapshot marked, a Save (and Undo) on each row that writes its entry straight away, the fetched FX rate shown with its source, and a separate Record snapshot button that records a check-in for a chosen date, warning about stale accounts. (The first version, built in M2, had Confirm or Skip on every row, a saved draft and one all-or-nothing save; it was reworked before M3.) | 005, 007, 009 |
| 011 | Dashboard and charts | The dashboard from the mockups: net worth and value by type (ring chart), the large stacked chart by type with net worth as a line, the trend carousel, history charts for one account and one type, the growth metrics, the CAD/USD display toggle, and the Record snapshot button (spec 010's `RecordSnapshot` component). Charts use ECharts. | 005, 007, 010 |
| 008 | Export, daily backup, and restore | Export everything to CSV or JSON, export to one backup file and restore from it (same data back, IDs included), and an automatic daily copy of `newt.db`. Its open questions (backup file format, replace or merge on restore) are answered in the spec. | 004 (screens after 007) |
| 013 | Editing the type and tax treatment lists | A Lists screen under Settings to add, edit, reorder and delete account types and tax treatments, with each item's account count; a type's category is locked while accounts use it, and an item in use can't be deleted. Closes the last phase 1 Must with no spec (backlog #14). Added after M3 was built and since built; its manual check goes with the next milestone check. | 007, 008 |
| 015 | Account names, institutions and last 4 digits | Last 4 digits on the account rows and Record snapshot; account names leave out the institution, which shows beside the name instead; the import finds accounts by name, institution and last 4 digits and renames them through `previous_names`, so the owner can fix imported names (backlog #16 to #18). Built (manual check at the M4 check). | 006, 007, 010 |
| 010+ | Mark the rest unchanged | A button in the Record snapshot panel that marks every stale account with a balance as Balance unchanged in one write, with one Undo (backlog #19). An addition to spec 010, built after 015. | 010, 015 |
| 014 | The snapshots list | A Snapshots screen listing every snapshot with its net worth and change, to edit its notes or date and delete one (backlog #15). Built one after the other with 015 (in either order), since both change the generated bindings and shared test fixtures. Built (manual check at the M4 check). | 004, 005, 010 |

## Build order

```
003 scaffold
 └─ 004 core types and storage
     ├─ 005 calculations ──┬─ 006 import ── 012 CLI queries ... M1 done
     │                     │
     ├─ 009 FX fetch ──────┤
     ├─ 007 accounts UI ───┴─ 010 update all ........ M2 done
     │                         └─ 011 dashboard
     └──────────────────────── 008 export and backup  M3 done
                               └─ 013, 015, 010+, 014 . M4 done
```

1. **003, then 004, one after the other.** Everything else depends on them.
2. **After 004, two tracks can run in parallel** because they touch different files: the core track (005, then 006, then 012) and the UI track (007). 009 fits in either gap.
3. **010 and 011** come once their dependencies are in. They both touch the app's layout, so they go one after the other.
4. **008 last**, so that it exports the final shape of the data.
5. **M4 polish:** 013, 015, the 010 addition and 014 (all built, one at a time, because each regenerates the bindings and edits shared test fixtures).

Each spec is one branch and one PR, as described in [AGENTS.md](../AGENTS.md).

## How it is tested

### Kinds of tests

| Kind | What it checks | Where it lives | Runs in CI |
| --- | --- | --- | --- |
| **Unit tests** | One function or type on its own, for example that `Money` refuses to add CAD to USD | Next to the code, in `#[cfg(test)]` modules in `newt-core` | Yes |
| **Core integration tests** | The core used the way the app uses it, against a real SQLite database created fresh in a temporary folder for each test | `crates/newt-core/tests/` | Yes |
| **CLI tests** | Running the `newt-cli` command and checking its output | `crates/newt-cli/tests/` | Yes |
| **Import tests on a made-up workbook** | The importer on a small spreadsheet with invented accounts and round numbers, built by the test itself (spreadsheet files are never committed, so the test writes one into a temporary folder) | `crates/newt-core/tests/` | Yes |
| **Golden test** | The import of the real spreadsheet: NeWT's net worth for each of the 50 snapshots matches the History tab or has an accepted difference | `crates/newt-core/tests/`, reads the spreadsheet from a path you give it | No: local only, skipped when the file isn't there |
| **UI component tests** | A Svelte screen on its own, with the Tauri commands replaced by fakes that return made-up data (Tauri provides `mockIPC` for this) | `app/src/**/*.test.ts`, run with Vitest | Yes |
| **UI flow tests** | A full flow such as updating a balance and recording a snapshot, clicked through in a real browser against the built UI with faked commands | `app/tests/`, run with Playwright | Yes, on Ubuntu |
| **Type and lint checks** | `cargo fmt`, `cargo clippy -- -D warnings`, `svelte-check`, and that the generated TypeScript types match the Rust commands | CI | Yes |
| **App build** | The Tauri app compiles and bundles on each platform | CI | Yes: Windows on each merge, macOS nightly (spec 003) |
| **Manual check** | The owner opens the app at the end of each milestone and follows a short checklist in the spec | The spec's acceptance criteria | No |

The UI tests use fake commands rather than driving the real desktop window, because automated testing of the real window isn't supported on macOS. The real wiring between UI, shell and core is covered by the core and CLI tests, the generated types check, and the manual check.

### What each spec proves

| Spec | Main tests |
| --- | --- |
| 003 | A core unit test, a CLI test (`newt-cli --version`), a UI component test, the generated types check, and the app building on macOS and Windows. Proves CI catches a failure in each layer. |
| 004 | One test per validation rule in spec 001, showing a bad write is rejected **and nothing is saved**. Each write produces exactly one `changes` row with the right values. Migrations run on an empty database and on one from the previous version. `Money`, `Currency` and `Ownership` can't be built with invalid values. No `f32`/`f64`/`REAL` for money anywhere (a check in CI). |
| 005 | Every worked example in spec 001 as a test with its stated numbers. Growth metrics against small hand-worked tables in the spec. A missing FX rate is reported as missing. Net worth for a date before any entry is zero. |
| 006 | The made-up workbook covers each row type in spec 001's mapping table (cash plus invested, two currencies, property with appreciation, credit, a renamed account). Running the import twice doesn't duplicate anything. The golden test passes locally on the real spreadsheet. |
| 012 | CLI tests on the made-up workbook for each command, including an empty database and a missing FX rate. |
| 007 | Component tests for each screen and form, including validation errors coming back from the core. Core tests for any new commands. |
| 009 | The Bank of Canada response is parsed from a saved sample (no network in tests). Weekend and holiday dates pick the previous business day. Offline falls back to manual entry. A manual override is stored with its source. |
| 010 | A flow test: save two rows, undo one, record a snapshot after the stale accounts are listed, and only the saved entry and the snapshot are written. A failed row save leaves nothing half written. |
| 011 | Component tests that each chart gets the right series from made-up data, and that the CAD/USD toggle changes every amount. |
| 008 | Export then restore gives back identical data, IDs included, checked record by record. CSV and JSON exports match a known expected file for a made-up database. The daily backup is written once a day and old ones are pruned. |

### Rules that apply to every spec

- Tests are written with the code, by the same builder, in the same PR.
- Test data is always made up ("Example Bank", "12 Main St.", round numbers).
- Money in tests is `Decimal` or a string, never a float, including in TypeScript.
- CI must be green before review. No test is skipped or disabled to get there.
- A fresh reviewer agent reviews each PR, and it merges once CI is green and the reviewer's findings are fixed. The owner checks the result at each milestone.

## Lessons alongside

Lessons follow the specs and are listed in [LEARNING.md](LEARNING.md). Each lesson is written in its own PR after its spec merges, so it can link to real code without touching the builder's files: lesson 2 after 003, lessons 3 and 4 after 004, lesson 5 after 005, lesson 6 after 006, lessons 7 and 8 after 007, then one each after 009, 010, 011 and 008. The agentic workflow lesson can come any time after 003.

## Answered questions

Kept with their answers so the reasoning stays with the plan.

1. **Split the screens into three specs (007 accounts, 010 update all, 011 dashboard)?** Answered: yes, one screen area per PR keeps each review to one sitting.
2. **Test the UI with fake commands (Vitest and Playwright) plus a manual check per milestone, instead of automating the real desktop window?** Answered: yes. Real-window automation isn't supported on macOS, and the core carries the rules anyway.
3. **Build the desktop app on every platform for every PR, not only after merging?** Answered: yes, on macOS and Windows. Ubuntu is not a target for now (see [DECISIONS.md](DECISIONS.md)), so CI doesn't run on it. Building on both platforms for every PR catches a Windows-only break before it lands. Since changed: builds run after merging, macOS nightly ([spec 003](specs/003-repo-scaffold.md#ci-githubworkflowsciyml)).

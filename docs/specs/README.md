# Specs

A spec describes one piece of work well enough that someone (a person or an AI agent) can complete it with no other context. Write one before any feature or phase. Every later change in behaviour, however small, updates the spec it touches or gets a new one, so that the specs together describe the whole app and could be used to rebuild it. A bug fix that makes the code match what a spec already says needs no spec change.

## How to write one

1. Copy [TEMPLATE.md](TEMPLATE.md) to `NNN-short-name.md`, using the next free number.
2. Fill in every section. Link to existing docs instead of repeating them.
3. Put any choice the owner has to make under **Open questions**, with a recommendation. A spec with open questions stays in Draft.
4. Add it to the index below.

## Status values

- **Draft:** being written, or has open questions.
- **Ready:** questions answered, can be handed off.
- **In progress:** someone is building it (link the PR).
- **Done:** merged and acceptance criteria met. A design spec that other specs build (such as 001) is Done once those specs are Done.
- **Superseded:** replaced by a newer spec (link it).

## Index

| # | Spec | Phase | Status |
| --- | --- | --- | --- |
| 001 | [Data model](001-data-model.md) (accounts, entries, parts, FX rates, annotations, check-ins, change log; holdings-ready) | 1 | Done (built by 004, 005, 006) |
| 002 | [UI mockups](002-ui-mockups.md) (dashboard, accounts list, account detail, update all; clickable, made-up data) | 1 | Done |
| 003 | [Repository scaffold and CI](003-repo-scaffold.md) (Cargo workspace, Tauri + SvelteKit app, CI; Windows checks paused) | 1 | Done |
| 004 | [Core types and storage](004-core-storage.md) (migrations, write path, validation) | 1 | Done |
| 005 | [Net worth calculations and growth metrics](005-calculations.md) | 1 | Done |
| 006 | [Spreadsheet history import and golden test](006-spreadsheet-import.md) (map file, corrections, CLI import) | 1 | Done |
| 007 | [App shell and accounts screens](007-accounts-screens.md) (sidebar, accounts list, account screen, account, entry and group forms) | 1 | Done |
| 008 | [Export, daily backup, and restore](008-backup-and-export.md) (backup folder you pick, daily copy of the database, restore replaces after a safety copy, CSV and JSON export; [build plan](008-backup-plan.md)) | 1 | Done |
| 009 | [FX rates from the Bank of Canada](009-fx-fetch.md) (fetch, source and date tag, manual override, `newt-cli fx`) | 1 | Done |
| 010 | [Update all and Record snapshot](010-update-all.md) (the Update all page was replaced by spec 026; save each balance as you go, fetched rate, separate snapshots, Mark the rest unchanged; [build plan](010-update-all-plan.md)) | 1 | Done (manual check with M4) |
| 011 | [Dashboard and charts](011-dashboard.md) (net worth and growth, value by type, stacked history chart, trends, CAD / USD switch, account value chart; [build plan](011-dashboard-plan.md)) | 1 | Done |
| 012 | [CLI query commands](012-cli-queries.md) (`newt-cli accounts`, `newt-cli growth`) | 1 | Done |
| 013 | [Editing the type and tax treatment lists](013-list-editing.md) (Lists screen under Settings: add, edit, reorder, delete; category locked while in use; [build plan](013-list-editing-plan.md)) | 1 | Done (manual check at the next milestone check) |
| 014 | [The snapshots list](014-snapshots-list.md) (list every snapshot with net worth and change, edit notes or date, delete; [build plan](014-snapshots-plan.md)) | 1 | Done (manual check at the milestone M4 check) |
| 015 | [Account names, institutions and last 4 digits](015-account-names.md) (last 4 digits on account rows, institution beside the name not in it, import renames through `previous_names`; [build plan](015-account-names-plan.md)) | 1 | Done (manual check at the milestone M4 check) |
| 016 | [Rename accounts in bulk](016-rename-accounts.md) (`newt-cli rename-accounts <file>`: fix many names in the live database in one logged write) | 1 | Done |
| 017 | [Holdings and allocation data model](017-holdings-model.md) (asset classes, securities, holdings entered as values that write an entry's parts, cash as a holding, classifying every account, dated targets, merging accounts) | 2 | Ready |
| 018 | [Holdings core](018-holdings-core.md) (migration, holdings writing parts, allocation and targets in the core, merging accounts, CLI); [build plan](018-holdings-core-plan.md) | 2 | Done |
| 019 | [Holdings screens](019-holdings-screens.md) (securities and asset classes screen, account asset class, holdings on the entry form and account screen, Statement total check on the entry form; the Update all rows it first built are removed by spec 026); [build plan](019-holdings-screens-plan.md), built in three parts | 2 | Done |
| 020 | [Paste holdings](020-paste-holdings.md) (paste JSON made by the owner's own LLM from a statement into the entry form; shipped prompt, matching by ticker, new securities created once with a class; no LLM call in NeWT); [build plan](020-paste-holdings-plan.md) | 2 | Done |
| 021 | [Open database, new database and the sample data](021-open-database-and-sample.md) (choose which database file NeWT uses, remembered between runs; a made-up sample to try features safely; its sample special cases and banner are replaced by 025) | 2 | Done |
| 022 | [The allocation tab](022-allocation-tab.md) (net worth by asset class today and at each snapshot, both levels, amounts and shares, Unclassified; read only); [build plan](022-allocation-tab-plan.md) | 2 | Done |
| 023 | [Set targets](023-set-targets.md) (Set targets on the allocation tab saves a dated set of target shares; the table shows target and amount to move from the set in force on each date; target history; [build plan](023-set-targets-plan.md)) | 2 | Done |
| 024 | [Charts and choosing the dashboard's charts](024-charts.md) (year-over-year growth, assets and appreciation, allocation pie and allocation over time as Trends cards; Choose charts, kept per computer); [build plan](024-charts-plan.md) | 2 | Done |
| 025 | [Databases as documents](025-databases-as-documents.md) (every database is an ordinary file with its own name: open, close, save as, rename, recent list, Load Sample; no sample special case); [build plan](025-databases-as-documents-plan.md) | 2 | Done |
| 026 | [Update a balance from the Accounts page](026-inline-balance-update.md) (one Update button that gives every account a text box with accept, cancel and pencil; Updated column shaded green for the last week; the entry form starts from the last values and has the Statement total check; the Update all page is removed); [build plan](026-inline-balance-update-plan.md) | 2 | Done (manual check pending) |
| 027 | [Holdings as the only balance record](027-holdings-only-balances.md) (parts become general holdings, converted and proved equal; entry form has holdings (manual or JSON input) or one balance; liabilities stay one balance); [build plan](027-holdings-only-plan.md) | 2 | Done |
| 028 | [The history table](028-history-table.md) (one page with net worth on each date, a column per account and a row per date with an entry, balances in each account's own currency, each balance's change from the one before, select entries and delete them in one go with a confirmation and Undo; [build plan](028-history-table-plan.md)) | 2 | Done |
| 029 | [Goals](029-goals.md) (the stored figures of the earlier goal buckets and their import; screens replaced by 037; [build plan](029-goals-plan.md)) | 3 | Superseded by 037 |
| 030 | [Projections](030-projections.md) (the Charts screen: net worth carried forward with and without saving, a typed target, milestones and series on one chart, and the dashboard's charts at full size) | 3 | Done |
| 031 | [Retirement levels](031-retirement-levels.md) (income levels and how far each is covered, what money pays a year four ways, the sources behind it, net worth needed for a desired income) | 3 | Done |
| 032 | [One display currency](032-display-currency.md) (the CAD / USD switch applies to the whole app) | 3 | Done |
| 033 | [Your own series](033-series.md) (named lines, typed or worked out from a plan, kept on Targets and plotted on the projection chart) | 3 | Done |
| 034 | [Restate old balances as USD](034-restate-usd.md) (a command that turns old CAD figures of USD accounts into USD, with the rate of each date) | 3 | Done |
| 035 | [Freeze recorder](035-freeze-recorder.md) (a local log that shows afterwards which part of a frozen app stopped) | 3 | Done |
| 036 | [Income and the yearly money flow](036-income.md) (past years as typed, yearly lines, charts, a Sankey diagram for each year, import from a private file; [build plan](036-income-plan.md)) | 4 | Done |
| 037 | [Net worth milestones filled from target allocation](037-milestones-from-allocation.md) (a milestone is a date and a net worth; class amounts follow the target allocation; replaces goal buckets) | 3 | Done |
| 038 | [Assessed values of property](038-assessed-values.md) (on each property's account screen, beside the value on the books) | 4 | Done |
| 039 | [AI chat pane](039-ai-chat.md) (chat button on every screen, questions answered from read-only lookups, statements read into draft entries you confirm, your own Claude plan or API key; [build plan](039-ai-chat-plan.md)) | 5 | Done |
| 040 | [Past asset mix from the spreadsheet's splits](040-past-mix.md) (half-yearly splits fill the Unclassified money of past dates, marked as estimates; net worth unchanged; [build plan](040-past-mix-plan.md)) | 3 | Done |
| 041 | [Why net worth changed](041-why-it-changed.md) (the change between two dates split into exchange rate, market prices, property and money in or out) | 3 | Done |
| 042 | [Beneficiaries and the estate summary](042-estate-summary.md) (optional beneficiaries on each account, and a PDF of every open account for an executor) | 5 | Done |
| 043 | [Pensions and other retirement income](043-pensions.md) (yearly incomes from an age, added to what money pays on Retirement) | 3 | Done |
| 044 | [The plan](044-plan.md) (steps to tick off, things not to buy until a date and notes; a Plan screen, a Dashboard card and a link from Allocation) | 3 | Done |
| 045 | [Snapshot PDF](045-snapshot-pdf.md) (where things stand, on phone-shaped pages, made from each row of the Snapshots screen) | 3 | Done |
| 046 | [Help](046-help.md) (a Help screen with an overview and a topic per screen, opened from a ? button in the sidebar) | 5 | Done |
| 047 | [Cost per holding and untaxed net worth](047-cost-and-untaxed.md) (an optional total cost on each holding, and a dashboard card of pre-tax money and unsold gains) | 6 | Done |
| 048 | [Retirement simulation and a shorter Retirement screen](048-retirement-simulation.md) (saved plans, random and past markets, spending cuts) | 6 | Draft |

Specs 003 to 016 are the phase 1 build. What each adds, the order they are built in and how each is tested are in [PHASE_1_PLAN.md](../PHASE_1_PLAN.md). Spec 017 starts phase 2; the steps and the specs that build it are in [PHASE_2_PLAN.md](../PHASE_2_PLAN.md).

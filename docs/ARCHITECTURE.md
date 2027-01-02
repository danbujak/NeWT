# Architecture

Last updated: 19 Dec 2026. Why each choice was made is in [DECISIONS.md](DECISIONS.md).

NeWT is **local-first**, modeled on [Actual Budget](https://actualbudget.org) (what it borrows is in [CONTEXT.md](CONTEXT.md#reference-design-actual-budget)). It runs on macOS and Windows (Ubuntu may be added later). The app and your data live on your own computer. Nothing needs a server or a sign-in to work. A sync service can be added later to share data between your own devices, and it will only ever see encrypted changes.

## The big picture

```
┌──────────────────────── NeWT.app (one process) ────────────────────────┐
│                                                                         │
│   UI  (SvelteKit + TypeScript, shown in a native webview window)        │
│        │  invoke("add_entries", {...})        ▲  returns data / errors  │
│        ▼                                       │                         │
│   Tauri shell  (Rust)  ── thin layer of commands, settings, file paths  │
│        │  plain Rust function calls                                     │
│        ▼                                                                │
│   newt-core  (Rust library)  ── all the rules and the money math       │
│        │  SQL in transactions                                           │
│        ▼                                                                │
│   newt.db  (one SQLite file, in the OS app-data folder)                 │
└─────────────────────────────────────────────────────────────────────────┘
                     (later) ⇅ encrypted changes only
                ┌──────────────────────────────────┐
                │  newt-sync server (small, Rust)  │
                └──────────────────────────────────┘
```

### Diagrams

**Components.** What runs inside the app, and what comes later (dashed).

```mermaid
flowchart TB
    subgraph APP["NeWT app (one process on your computer)"]
        UI["UI<br/>SvelteKit + TypeScript<br/>screens and charts"]
        SHELL["Tauri shell (Rust)<br/>typed commands, settings,<br/>file paths, keychain"]
        CORE["newt-core (Rust library)<br/>types, money math, rules,<br/>import, export"]
        DB[("newt.db<br/>SQLite file")]
        UI -- "invoke(command, args)" --> SHELL
        SHELL -- "return data or error" --> UI
        SHELL -- "Rust function calls" --> CORE
        CORE -- "SQL in transactions" --> DB
    end
    CLI["newt-cli (dev tool)<br/>import, quick queries"] --> CORE
    XLSX[/"NetWorthTracker.xlsx"/] -. "one-time import" .-> CLI
    SYNC["newt-sync server<br/>(later)"]
    LLM["Claude API<br/>(later, your own key)"]
    CORE -. "encrypted changes" .-> SYNC
    CORE -. "statement text, questions" .-> LLM
```

**Updating a balance and recording a snapshot.** What happens when you update a balance from the Accounts list, and when you record a snapshot ([spec 026](specs/026-inline-balance-update.md), [spec 010](specs/010-update-all.md)).

```mermaid
sequenceDiagram
    actor You
    participant UI as Svelte UI
    participant Shell as Tauri shell
    participant Core as newt-core
    participant DB as newt.db
    You->>UI: Open Accounts
    UI->>Shell: invoke("accounts_overview", ...)
    Shell->>Core: screens::accounts_overview()
    Core->>DB: SELECT accounts, entries, rates, check-ins
    Core-->>UI: rows with balances, which can be edited inline, which were updated today
    You->>UI: Press Update, then type balances in the boxes
    You->>UI: Press the green check (or Enter) on one account
    UI->>Shell: invoke("save_inline_balance", account, amount)
    Shell->>Core: screens::save_inline_balance()
    Core->>DB: BEGIN, entry + holdings + changes rows, COMMIT
    Core-->>UI: saved, with an undo value
    UI->>Shell: invoke("accounts_overview", ...)
    Core-->>UI: the list as it is now (balance, green Updated cell, net worth)
    You->>UI: Press Record snapshot
    UI->>Shell: invoke("snapshot_check", date)
    Core-->>UI: accounts not updated since the last snapshot, net worth
    You->>UI: Record anyway
    UI->>Shell: invoke("record_snapshot", date, rate)
    Core->>DB: BEGIN, check-in + changes row, COMMIT
    Core-->>UI: snapshot recorded
```

**How the code is split.** Arrows point from a piece of code to the code it depends on. Nothing depends on the UI or the shells, so the core can be tested alone.

```mermaid
flowchart LR
    WEB["app/src<br/>Svelte UI"] -->|"generated TS types"| TAURI["app/src-tauri<br/>Tauri shell"]
    TAURI --> CORE["crates/newt-core"]
    CLI["crates/newt-cli"] --> CORE
    SERVE["newt serve<br/>(later)"] -.-> CORE
    SYNCC["sync client<br/>(later, inside core)"] -.-> CORE
    CORE --> RUSQ["rusqlite<br/>(SQLite bundled)"]
    CORE --> DEC["rust_decimal"]
    CORE --> CAL["calamine<br/>(xlsx reader)"]
    CORE --> CHR["chrono, uuid<br/>(dates, UUIDv7 IDs)"]
```

**Where your data lives, now and later.**

```mermaid
flowchart LR
    subgraph MAC["Your computer"]
        A1["NeWT app"] --> D1[("newt.db")]
        D1 --> B1[("daily backups")]
    end
    subgraph PHONE["Your phone (later)"]
        A2["NeWT mobile"] --> D2[("newt.db copy")]
    end
    subgraph FRIEND["A friend's computer"]
        A3["NeWT.app"] --> D3[("their own newt.db")]
    end
    S["newt-sync server (later)<br/>stores encrypted changes only"]
    D1 -. "encrypted changes" .-> S
    S -. "encrypted changes" .-> D2
```


## Where files live

Tauri's path API picks the app-data folder for each platform, so the code never hard-codes a path. The folder is named after the app's bundle identifier, `io.github.danbujak.newt`:

| Platform | Data folder (typical) |
| --- | --- |
| macOS | `~/Library/Application Support/io.github.danbujak.newt` |
| Windows | `%APPDATA%\io.github.danbujak.newt` |
| Ubuntu (later) | `~/.local/share/io.github.danbujak.newt` |

The app also writes a small `freeze.log` in the platform's log folder (on macOS `~/Library/Logs/io.github.danbujak.newt/`), holding screen routes, command names, counts and times but no data ([spec 035](specs/035-freeze-recorder.md)).

## Components

**`newt-core` (Rust library crate).** The heart of the app, and where most of the Rust is.
- Domain types: `Account`, `Entry` (dated balance), `EntryPart` (cash, invested, and so on), `FxRate`, `Annotation`, and a `Money` type that is a `rust_decimal::Decimal` plus a currency. It is never a float.
- Calculations (`calc.rs`): net worth as of any date (latest entry on or before the date, times ownership %, converted with that date's stored FX rate), totals by category, type, tax treatment, institution, currency, group and part kind, appreciation, and the spreadsheet's growth metrics. A `Ledger` reads the database once and computes in memory. Details in [spec 005](specs/005-calculations.md).
- Storage: SQLite via `rusqlite` (with SQLite bundled in, so there is nothing to install), plus numbered schema migrations (`crates/newt-core/migrations/`) that run when the file is opened. Reads go through the `Queries` trait; writes go through `Db::write`, which runs a closure in one transaction. Details in [spec 004](specs/004-core-storage.md).
- Import (`import/`): reads the spreadsheet's Archive, year and History tabs (via the `calamine` crate), proposes a map of spreadsheet names to accounts that the person importing edits (a TOML file kept outside the repository), writes accounts, check-ins, entries, FX rates and notes in one transaction, and compares NeWT's totals with the History tab. Details in [spec 006](specs/006-spreadsheet-import.md).
- FX rates (`fx.rs`): fetches the USD to CAD rate for a date from the Bank of Canada's Valet API with one HTTPS request (the `ureq` crate, using the operating system's TLS), and stores it tagged with its source and the day it was published. This is the only network call NeWT makes in phase 1; the network sits behind a `RateSource` trait, so tests use a saved sample. Details in [spec 009](specs/009-fx-fetch.md).
- Screens (`screens/`): what each app screen reads, already converted and formatted for display, and the parsing of what its forms send, so no rule lives in the UI or the Tauri commands. Amounts cross to the UI as strings. Details in [spec 007](specs/007-accounts-screens.md); the Lists screen (`screens::lists`, route `/settings/lists`) edits the account type and tax treatment lists, see [spec 013](specs/013-list-editing.md); the Securities and asset classes screen (`screens::securities`, route `/settings/securities`) edits asset classes and securities, see [spec 019](specs/019-holdings-screens.md); Updating a balance from the Accounts list is in [spec 026](specs/026-inline-balance-update.md), Record snapshot, Balance unchanged and Mark the rest unchanged in [spec 010](specs/010-update-all.md), and the holdings lines, total and statement check on the entry form in [spec 019](specs/019-holdings-screens.md); paste holdings (`screens::paste_holdings` and the `PasteHoldings.svelte` panel on the holdings table: reads JSON from the owner's own LLM, matches it to securities, creates new ones in one write) is in [spec 020](specs/020-paste-holdings.md); the Snapshots screen (`screens::snapshots`, route `/snapshots`) lists, edits and deletes past snapshots, see [spec 014](specs/014-snapshots-list.md); Why it changed (`screens::why`, route `/why`) splits the change in net worth between two dates by cause, see [spec 041](specs/041-why-it-changed.md); the History screen (`screens::history`, route `/history`) shows every balance entry in one table and deletes selected entries in one write with an undo (`Writer::restore_entry`), see [spec 028](specs/028-history-table.md); the dashboard's Untaxed card (`screens::untaxed`) adds pre-tax accounts to unsold gains from each holding's cost, see [spec 047](specs/047-cost-and-untaxed.md).
- Assistant (`assistant/`): the AI chat's fixed instructions and its read-only lookups. `tool_definitions` describes them and `run_tool` runs one, returning the JSON to send and a plain line for the pane. It takes `&Db`, so it can't write (its one other tool, `propose_entries`, only checks drafts and hands them back), and it reads figures through `Ledger` and the screen readers, so they match what the screens show. See [spec 039](specs/039-ai-chat.md). The same module keeps the connection and model choices (`assistant.json` in the app-data folder) and works out an API key chat's cost with `Decimal`.
- Backup and export (`backup.rs`, `export.rs`): a backup is a copy of the database written with SQLite's `VACUUM INTO`, daily to a folder the user picks and on demand; restore checks a backup, saves a safety copy of the current data, and copies the backup into the open database with SQLite's online backup API, keeping this device's own settings. Exports write every live record to JSON or to CSV files for reading elsewhere. Details in [spec 008](specs/008-backup-and-export.md).
- Database files (`files.rs`, `recent.rs`, `sample.rs`): `files::open_existing` checks that a picked file is a sound NeWT database before opening it, `files::create_new` makes an empty one, `files::save_as` makes a consistent copy under a new name, and the database's name is the synced setting `database_name`. `recent` keeps the per-computer list of recent databases in `recent-databases.json` in the app-data folder, outside every database. `sample::create_at` builds the made-up sample at a file the user chooses, as an ordinary database named "Sample". Details in [spec 025](specs/025-databases-as-documents.md) (and [021](specs/021-open-database-and-sample.md) for the file checks).
- Milestones (`goals.rs`, `screens::milestones`, route `/targets`): a milestone is a date, a net worth and a note (`goal_years`). `screens::milestones` makes one column per milestone, with class targets from `calc::compare_with_targets` and actuals from `Ledger::allocation` today, or `allocation_with_past_mix` at a snapshot. The bucket tables and figures of [spec 029](specs/029-goals.md) are kept, shown read only, and can still be imported (`goals_import.rs`, `newt-cli import-goals`). See [spec 037](specs/037-milestones-from-allocation.md).
- Past mix (`past_mix.rs`, `past_mix_import.rs`, `newt-cli import-past-mix`): the share of net worth in each asset class over past date ranges, one row per range and class (`past_mix`). `Ledger::allocation_with_past_mix` uses it to share out the Unclassified money of a past date, marked as estimated, for past dates on the Allocation tab, Allocation over time, passed milestones on Targets and `newt-cli allocation`; `Ledger::allocation` stays without it, for today's figures and the conversion's checks. See [spec 040](specs/040-past-mix.md).
- Retirement (`retirement.rs`, `screens::retirement`, route `/retirement`): levels and sources are their own tables; an asset class points at its source and an account can be marked as the home, whose accounts are split out of their classes. Values are placed as Allocation places them, so sources and what is in none add up to net worth. `retirement_carry.rs` carried the earlier bucket placing over to classes (spec 037). The four ways of counting, the statuses and the milestones are worked out on read. Levels, sources and placing can be loaded from a file (`newt-cli import-retirement`). See [spec 031](specs/031-retirement-levels.md). Pensions and other income (`retirement_incomes.rs`, spec 043) are added to what the sources pay today, and again at the last age one starts.
- Retirement simulation ([spec 048](specs/048-retirement-simulation.md)): `retirement_plans.rs` keeps plans, saved results and each asset class's behaviour, and gathers what a run works from; `simulation.rs` is the arithmetic alone, with no database; `market_history.rs` is the yearly US history it draws on, built into the program. Nothing it works out is stored except a result the owner saves.
- Snapshot PDF (`report/`): phone-shaped pages of the figures the screens show, read through `screens` and drawn with `pdf-writer`. See [spec 045](specs/045-snapshot-pdf.md).
- The plan (`plan.rs`, `screens::plan`, route `/plan`): steps, "don't buy" entries and a note. Dashboard and Allocation read the same screen for their card and banner. It takes no part in net worth. See [spec 044](specs/044-plan.md).
- Series (`series.rs`, `screens::series`): named lines, either typed points (`series` and `series_points`) or a plan carried forward (columns of `series`). Targets reads them with `screens::series_screen`; `screens::projection_screen` draws the ones switched on for Charts. They take no part in net worth. See [spec 033](specs/033-series.md).
- Income (`income.rs`, `screens::income`, route `/income`): one record per year of typed figures (`income_years`), and each year's average USD to CAD rate (`income_rates`), which the screen asks for after it loads (in USD, or for a year with a USD line), so no request runs while the database is held. Categories and yearly lines, and their conversion between CAD and USD, are in `income_lines.rs`; Lines sit in named sections (`income_sections.rs`), each a period within a year; only the section named after a year is added into it. Lines from before sections are filed into one per year when the database is opened. `screens::income_lines` serves the section editor, the Add pop-up and the Sankey view. The money-flow diagrams are built in `income_flow.rs` as boxes and bands, which the UI only draws (ECharts Sankey). Years with no typed figures, growth and running totals are worked out on read. Figures can be brought in from a file (`income_import.rs`, `newt-cli import-income`). See [spec 036](specs/036-income.md).
- Holdings and allocation (`holdings.rs`, `merge.rs`, allocation in `calc.rs`): asset classes (two levels), securities, holdings on entries (values read off statements, or general holdings for a plain balance; holdings are the only stored balance, and `convert.rs` moves an older database over when it is opened), dated target sets, allocation of net worth by class as of any date (each valuation line is split so the classes add up to net worth exactly), and merging one account into another with its history (checked inside its own transaction, so a merge that would change net worth is rolled back). `restate.rs` turns old CAD figures of USD accounts into USD ([spec 034](specs/034-restate-usd.md)). Details in [spec 017](specs/017-holdings-model.md) and [spec 018](specs/018-holdings-core.md).
- Every write goes through one function that saves the change **and** a row in a `changes` table (what changed, when, on which device) inside the same transaction. IDs are UUIDv7, so two devices can create records offline without clashing.

**Tauri shell (`app/src-tauri`, Rust binary).** Kept thin on purpose. At start it opens the database that was open at the last quit (the newest entry of the recent list; an install from before spec 025 is seeded from `newt.db` and `last-database.txt` once), or shows the start screen when none was open or that file can't be opened; nothing is created until the user picks a file. That open, and the slow commands (opening, creating, copying, backup, restore, export), run off the window's thread, and the UI blocks itself with a message meanwhile (spec 025). It keeps the open database in Tauri's managed state behind a mutex, exposes core functions to the UI as typed commands (each one a call into `newt_core::screens`; fetching the FX rate runs the network request on a background thread first, so the window doesn't freeze), opens the system file and folder pickers through `tauri-plugin-dialog`, runs the daily backup check on a background thread (once at start, then hourly), stores settings, and, once the chat pane is built, saves the API key through `newt_llm::keys`. `tauri-specta` generates TypeScript types from the Rust command signatures, so the UI and the core can't drift apart.

**UI (`app/`, SvelteKit + TypeScript).** Built as static files that Tauri loads into its window. These are the screens: dashboard, accounts list, account detail, targets (`Targets.svelte`, `SeriesPanel.svelte`, `Goals.svelte`, `SortHoldings.svelte`, `BucketsEditor.svelte` and `GoalsTable.svelte`), charts (`/charts`, `Charts.svelte`, `Projection.svelte`, `NetWorthChart.svelte`, and the Trends cards in `TrendCards.svelte`, shared with the dashboard; `screens::charts_screen` returns them with none hidden, and `chartLinks.ts` links a dashboard chart to the same one here), allocation (`/allocation`, `Allocation.svelte`, read from `screens::allocation_screen`, which flattens `Ledger::allocation` into rows, words the shares and attaches the target and amount to move from the set in force; the Set targets panel is `TargetsEditor.svelte`, backed by `screens::{target_editor, check_targets, save_targets, delete_targets}`, which parse percents into exact shares and share one function for the group sums between the live totals and the save, [spec 023](specs/023-set-targets.md)), snapshots, import, and settings. Each route in `app/src/routes/` is a thin wrapper around a component in `app/src/lib/` (for example `AccountsList.svelte`), which calls the generated commands and shows what the core returns; it does no arithmetic on amounts. Charts use ECharts, which only `app/src/lib/echarts.ts` imports; `Chart.svelte` and the option builders in `charts.ts` sit on top of it, and the core's `screens::dashboard` works out everything a chart shows, so the UI only maps fields. The dashboard's four extra cards (yearly growth, assets and appreciation, allocation pie, allocation over time) come from `screens/dashboard_charts.rs`, which reads only `Ledger` results; `ChartChooser.svelte` and `screens::set_dashboard_hidden_charts` keep the cards the owner hid in the device-only `local_settings` key `dashboard_hidden_charts` ([spec 024](specs/024-charts.md)). Svelte was picked because it is the least code per screen of the mainstream options, which helps someone new to front-end work.

**Later, not in phase 1:**
- `newt-sync`: a small server that stores and forwards encrypted change-log rows between your devices. It never holds a readable copy of your data.
- `newt-llm` (phase 5): the provider interface is in place (`Provider` starts a `Session`, each turn runs lookups through a `ToolRunner` the caller passes in and reports `Event`s; a scripted fake, behind the `fake` feature, stands in for a model in tests). The Claude plan provider (`claude_code`) runs the user's own Claude Code, one process per chat, and offers it the lookups through an MCP server on `127.0.0.1` with a token made for the chat. The API key provider (`claude_api`) runs the lookup loop on Anthropic's official Rust SDK (beta, pinned), with the key from a `KeyStore` (`keys`: macOS Keychain or Windows Credential Manager, in memory elsewhere). The lookups, instructions and draft checks are rules, so they live in `newt-core`; lookups take `&Db` and can't write. See [spec 039](specs/039-ai-chat.md).
- The chat in the app: `app/src-tauri/src/assistant.rs` joins the two. It keeps one chat (the provider's session), starts a new one when the database, connection or model changes, locks the database only while a lookup runs or a draft card is worked out, saved or undone, keeps each chat's draft cards (`screens/drafts.rs` in the core saves one only on the user's OK), and reports a turn to the page as `ChatEvent`s over a Tauri channel. `app/src/lib/assistant.svelte.ts` holds the pane's messages outside any screen, so they stay as the tabs change. Attached files are paths until Send: the core (`assistant/attachments.rs`) checks their kinds and sizes, then reads them, and the shell hands them to the provider as `Part::File`.
- A `newt serve` mode: the same core behind a small Axum web server on localhost, for a browser instead of the desktop window.
- Phone: Tauri 2 can build iOS and Android apps from the same code once sync exists.

## How data flows: updating balances and recording a snapshot

1. The Accounts list asks the core for its rows (`accounts_overview`). Each row says whether its balance can be edited in one box (`inline_editable`: one part, in the account's currency, no holdings), the box's starting amount, and whether the account was updated today (`updated_today`).
2. Accepting the box (`save_inline_balance`) writes that one entry dated today and its `changes` rows in one transaction, and returns an undo value. An untouched box on a stale account saves the last balance again, dated today (`save_unchanged_row`, "Balance unchanged"); on an account already updated since the last snapshot it saves nothing. Undo (`undo_inline_balance`) deletes the entry or restores the same-day entry it replaced. The list then reloads its rows, so every figure comes from the core.
3. The pencil, and Update on an account with several balances or holdings, open the account's entry form for today (`entry_form_from_update`), started from the latest entry with a typed amount carried into a single balance. In holdings mode the holdings total and the Statement total check come from the core (`statement_check`), which never blocks a save.
4. When the list can't show net worth for lack of a USD to CAD rate, its note offers a box to type a rate (`save_manual_rate`, stored as `manual`) and a Fetch rate button (`fetch_update_rate`, which makes the request on a background thread, then the core stores the rate with spec 009's rules).
5. Record snapshot (`snapshot_check`, then `record_snapshot`) lists the accounts not updated since the last snapshot, then records a check-in for the chosen date. Mark the rest unchanged (`mark_unchanged`, undone by `undo_mark_unchanged`) saves every stale account's last balance again in one write, skipping the rows with an open, edited box. A check-in is only a date: `newt-cli history` and the growth figures work out net worth at each one from the entries on or before it.

## Repository layout

```
NeWT/
├── Cargo.toml              Rust workspace (lists the crates below)
├── crates/
│   ├── newt-core/          Library: types, math, storage, import, export
│   │   ├── src/
│   │   └── tests/          Integration tests, incl. the spreadsheet golden test
│   ├── newt-llm/           Library: the chat's provider interface, the Claude plan and API key providers, the key store and a scripted fake; no rules about money
│   └── newt-cli/           Command-line tool: `newt-cli import-map`, `newt-cli import`, `newt-cli networth`, `newt-cli history`, `newt-cli accounts`, `newt-cli growth`, `newt-cli fx`, and the phase 2 commands `asset-classes`, `securities`, `holdings`, `allocation`, `targets`, `merge-accounts` and `restate-usd`
├── app/
│   ├── src/                SvelteKit UI: routes/ (one folder per screen), lib/ (components, *.test.ts component tests); lib/bindings.ts is generated
│   ├── tests/              Playwright flow tests, with faked Tauri commands
│   ├── src-tauri/          Tauri shell (Rust)
│   └── package.json
├── AGENTS.md               How to work in this repository (CLAUDE.md points here)
├── docs/                   These documents; specs/ holds work specs
└── .github/workflows/      CI: fmt, clippy, tests, svelte-check, Vitest, Playwright on Ubuntu; macOS nightly with the app build
```

The database, the spreadsheet and any statements stay outside the repository. `.gitignore` already blocks them.

## Testing

- Most tests live in `newt-core`, because that is where the rules are. They run on any machine with `cargo test`. No UI is needed.
- **Golden test:** import the spreadsheet and check that NeWT's net worth for each of the 50 snapshots matches the spreadsheet's History tab, or differs by an amount the owner has checked and accepted in the import map. This runs locally only, because the spreadsheet is never committed.
- CI on GitHub runs formatting, lint and tests on every push.

## Phase 1 scope

In: accounts, entries with parts, stored FX rates, net worth and rollups, growth metrics, the four core screens, net worth and breakdown charts, spreadsheet import, CSV/JSON export, export to a backup file and restore from it, and an automatic daily backup copy of `newt.db`.

Not yet: sync, phone, LLM, holdings, the localhost server mode, and signed installers for friends. Phase 1 must build and run on macOS and Windows; CI checks every PR on Ubuntu and tests macOS nightly; Windows checks are paused (spec 003). Ubuntu is not a target for now.

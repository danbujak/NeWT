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

**Updating balances and recording a snapshot.** What happens when you save a row in Update all, and when you record a snapshot ([spec 010](specs/010-update-all.md)).

```mermaid
sequenceDiagram
    actor You
    participant UI as Svelte UI
    participant Shell as Tauri shell
    participant Core as newt-core
    participant DB as newt.db
    You->>UI: Open "Update all"
    UI->>Shell: invoke("update_all_screen", date)
    Shell->>Core: screens::update_all_screen()
    Core->>DB: SELECT accounts, entries, rates, check-ins
    Core-->>UI: rows with latest balances, which are stale, net worth
    UI->>Shell: invoke("fetch_update_rate", date, rate box)
    Shell->>Core: fetch on a background thread, then store the rate
    You->>UI: Type a balance
    UI->>Shell: invoke("check_update_row", row)
    Core-->>UI: differences and errors (nothing saved)
    You->>UI: Press Save on the row
    UI->>Shell: invoke("save_update_row", row, rate)
    Shell->>Core: screens::save_update_row()
    Core->>DB: BEGIN, entry + parts + typed rate + changes rows, COMMIT
    Core-->>UI: the row as saved, new net worth, an undo value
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

## Components

**`newt-core` (Rust library crate).** The heart of the app, and where most of the Rust is.
- Domain types: `Account`, `Entry` (dated balance), `EntryPart` (cash, invested, and so on), `FxRate`, `Annotation`, and a `Money` type that is a `rust_decimal::Decimal` plus a currency. It is never a float.
- Calculations (`calc.rs`): net worth as of any date (latest entry on or before the date, times ownership %, converted with that date's stored FX rate), totals by category, type, tax treatment, institution, currency, group and part kind, appreciation, and the spreadsheet's growth metrics. A `Ledger` reads the database once and computes in memory. Details in [spec 005](specs/005-calculations.md).
- Storage: SQLite via `rusqlite` (with SQLite bundled in, so there is nothing to install), plus numbered schema migrations (`crates/newt-core/migrations/`) that run when the file is opened. Reads go through the `Queries` trait; writes go through `Db::write`, which runs a closure in one transaction. Details in [spec 004](specs/004-core-storage.md).
- Import (`import/`): reads the spreadsheet's Archive, year and History tabs (via the `calamine` crate), proposes a map of spreadsheet names to accounts that the person importing edits (a TOML file kept outside the repository), writes accounts, check-ins, entries, FX rates and notes in one transaction, and compares NeWT's totals with the History tab. Details in [spec 006](specs/006-spreadsheet-import.md).
- FX rates (`fx.rs`): fetches the USD to CAD rate for a date from the Bank of Canada's Valet API with one HTTPS request (the `ureq` crate, using the operating system's TLS), and stores it tagged with its source and the day it was published. This is the only network call NeWT makes in phase 1; the network sits behind a `RateSource` trait, so tests use a saved sample. Details in [spec 009](specs/009-fx-fetch.md).
- Screens (`screens/`): what each app screen reads, already converted and formatted for display, and the parsing of what its forms send, so no rule lives in the UI or the Tauri commands. Amounts cross to the UI as strings. Details in [spec 007](specs/007-accounts-screens.md); the Lists screen (`screens::lists`, route `/settings/lists`) edits the account type and tax treatment lists, see [spec 013](specs/013-list-editing.md); the Securities and asset classes screen (`screens::securities`, route `/settings/securities`) edits asset classes and securities, see [spec 019](specs/019-holdings-screens.md); Update all and Record snapshot are in [spec 010](specs/010-update-all.md), and Update all rows for accounts split by holdings (holdings lines, total, statement check) are in [spec 019](specs/019-holdings-screens.md); paste holdings (`screens::paste_holdings` and the `PasteHoldings.svelte` panel on the holdings table: reads JSON from the owner's own LLM, matches it to securities, creates new ones in one write) is in [spec 020](specs/020-paste-holdings.md); the Snapshots screen (`screens::snapshots`, route `/snapshots`) lists, edits and deletes past snapshots, see [spec 014](specs/014-snapshots-list.md); the History screen (`screens::history`, route `/history`) shows every balance entry in one table and deletes selected entries in one write with an undo (`Writer::restore_entry`), see [spec 028](specs/028-history-table.md).
- Backup and export (`backup.rs`, `export.rs`): a backup is a copy of the database written with SQLite's `VACUUM INTO`, daily to a folder the user picks and on demand; restore checks a backup, saves a safety copy of the current data, and copies the backup into the open database with SQLite's online backup API, keeping this device's own settings. Exports write every live record to JSON or to CSV files for reading elsewhere. Details in [spec 008](specs/008-backup-and-export.md).
- Database files (`files.rs`, `recent.rs`, `sample.rs`): `files::open_existing` checks that a picked file is a sound NeWT database before opening it, `files::create_new` makes an empty one, `files::save_as` makes a consistent copy under a new name, and the database's name is the synced setting `database_name`. `recent` keeps the per-computer list of recent databases in `recent-databases.json` in the app-data folder, outside every database. `sample::create_at` builds the made-up sample at a file the user chooses, as an ordinary database named "Sample". Details in [spec 025](specs/025-databases-as-documents.md) (and [021](specs/021-open-database-and-sample.md) for the file checks).
- Holdings and allocation (`holdings.rs`, `merge.rs`, allocation in `calc.rs`): asset classes (two levels), securities, holdings on entries (values read off statements; the core writes the entry's parts from them in the same write), dated target sets, allocation of net worth by class as of any date (each valuation line is split so the classes add up to net worth exactly), and merging one account into another with its history (checked inside its own transaction, so a merge that would change net worth is rolled back). Details in [spec 017](specs/017-holdings-model.md) and [spec 018](specs/018-holdings-core.md).
- Every write goes through one function that saves the change **and** a row in a `changes` table (what changed, when, on which device) inside the same transaction. IDs are UUIDv7, so two devices can create records offline without clashing.

**Tauri shell (`app/src-tauri`, Rust binary).** Kept thin on purpose. At start it opens the database that was open at the last quit (the newest entry of the recent list; an install from before spec 025 is seeded from `newt.db` and `last-database.txt` once), or shows the start screen when none was open or that file can't be opened; nothing is created until the user picks a file. It keeps the open database in Tauri's managed state behind a mutex, exposes core functions to the UI as typed commands (each one a call into `newt_core::screens`; fetching the FX rate runs the network request on a background thread first, so the window doesn't freeze), opens the system file and folder pickers through `tauri-plugin-dialog`, runs the daily backup check on a background thread (once at start, then hourly), stores settings, and later keeps the LLM API key in the OS keychain (macOS Keychain, Windows Credential Manager, or the Secret Service on Ubuntu). `tauri-specta` generates TypeScript types from the Rust command signatures, so the UI and the core can't drift apart.

**UI (`app/`, SvelteKit + TypeScript).** Built as static files that Tauri loads into its window. These are the screens: dashboard, accounts list, account detail, allocation (`/allocation`, `Allocation.svelte`, read from `screens::allocation_screen`, which flattens `Ledger::allocation` into rows, words the shares and attaches the target and amount to move from the set in force; the Set targets panel is `TargetsEditor.svelte`, backed by `screens::{target_editor, check_targets, save_targets, delete_targets}`, which parse percents into exact shares and share one function for the group sums between the live totals and the save, [spec 023](specs/023-set-targets.md)), update all, import, and settings. Each route in `app/src/routes/` is a thin wrapper around a component in `app/src/lib/` (for example `AccountsList.svelte`), which calls the generated commands and shows what the core returns; it does no arithmetic on amounts. Charts use ECharts, which only `app/src/lib/echarts.ts` imports; `Chart.svelte` and the option builders in `charts.ts` sit on top of it, and the core's `screens::dashboard` works out everything a chart shows, so the UI only maps fields. The dashboard's four extra cards (yearly growth, assets and appreciation, allocation pie, allocation over time) come from `screens/dashboard_charts.rs`, which reads only `Ledger` results; `ChartChooser.svelte` and `screens::set_dashboard_hidden_charts` keep the cards the owner hid in the device-only `local_settings` key `dashboard_hidden_charts` ([spec 024](specs/024-charts.md)). Svelte was picked because it is the least code per screen of the mainstream options, which helps someone new to front-end work.

**Later, not in phase 1:**
- `newt-sync`: a small server that stores and forwards encrypted change-log rows between your devices. It never holds a readable copy of your data.
- `newt-llm`: a `trait` for the LLM provider, implemented first for Claude through Anthropic's official Rust SDK. It parses statements into draft entries you confirm, and answers trend questions using read-only query tools. Each user supplies their own API key.
- A `newt serve` mode: the same core behind a small Axum web server on localhost, for a browser instead of the desktop window.
- Phone: Tauri 2 can build iOS and Android apps from the same code once sync exists.

## How data flows: updating balances and recording a snapshot

1. The Update all screen asks the core for every account open on the screen date with its latest balance on or before that date, which accounts haven't been updated since the last snapshot, and net worth on that date (`update_all_screen`).
2. The screen fetches the USD to CAD rate for the date (`fetch_update_rate`). The Tauri command makes the request on a background thread, so the window keeps working, then the core stores the rate with spec 009's rules and returns it with its source and date.
3. As you type in a row, the screen sends that row (`check_update_row`). The core answers with each field's difference from the latest balance and any errors. Nothing is saved and the UI does no arithmetic.
4. Save on a row (`save_update_row`) writes that one entry, a typed rate if the row needs it, and their `changes` rows in one transaction, and returns the row as saved with an undo value. Undo (`undo_update_row`) deletes the entry or restores the one it replaced. Balance unchanged (`save_unchanged_row`) writes a copy of the account's latest entry dated the screen date, with no rate, and is undone the same way.
5. Record snapshot (`snapshot_check`, then `record_snapshot`) lists the accounts not updated since the last snapshot, then records a check-in for the chosen date. Mark the rest unchanged (`mark_unchanged`, undone by `undo_mark_unchanged`) saves every stale account's last balance again in one write, skipping the rows the screen says hold unsaved typing. A check-in is only a date: `newt-cli history` and the growth figures work out net worth at each one from the entries on or before it.

## Repository layout

```
NeWT/
├── Cargo.toml              Rust workspace (lists the crates below)
├── crates/
│   ├── newt-core/          Library: types, math, storage, import, export
│   │   ├── src/
│   │   └── tests/          Integration tests, incl. the spreadsheet golden test
│   └── newt-cli/           Command-line tool: `newt-cli import-map`, `newt-cli import`, `newt-cli networth`, `newt-cli history`, `newt-cli accounts`, `newt-cli growth`, `newt-cli fx`, and the phase 2 commands `asset-classes`, `securities`, `holdings`, `allocation`, `targets` and `merge-accounts`
├── app/
│   ├── src/                SvelteKit UI: routes/ (one folder per screen), lib/ (components, *.test.ts component tests); lib/bindings.ts is generated
│   ├── tests/              Playwright flow tests, with faked Tauri commands
│   ├── src-tauri/          Tauri shell (Rust)
│   └── package.json
├── AGENTS.md               How to work in this repository (CLAUDE.md points here)
├── docs/                   These documents; specs/ holds work specs
└── .github/workflows/      CI on macOS and Windows: fmt, clippy, tests, svelte-check, Vitest, Playwright, app build
```

The database, the spreadsheet and any statements stay outside the repository. `.gitignore` already blocks them.

## Testing

- Most tests live in `newt-core`, because that is where the rules are. They run on any machine with `cargo test`. No UI is needed.
- **Golden test:** import the spreadsheet and check that NeWT's net worth for each of the 50 snapshots matches the spreadsheet's History tab, or differs by an amount the owner has checked and accepted in the import map. This runs locally only, because the spreadsheet is never committed.
- CI on GitHub runs formatting, lint and tests on every push.

## Phase 1 scope

In: accounts, entries with parts, stored FX rates, net worth and rollups, growth metrics, the four core screens, net worth and breakdown charts, spreadsheet import, CSV/JSON export, export to a backup file and restore from it, and an automatic daily backup copy of `newt.db`.

Not yet: sync, phone, LLM, holdings, the localhost server mode, and signed installers for friends. Phase 1 must build and run on macOS and Windows; CI builds and tests on both for every PR. Ubuntu is not a target for now.

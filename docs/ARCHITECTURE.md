# Architecture

Last updated: 19 Dec 2026. Why each choice was made is in [DECISIONS.md](DECISIONS.md).

NeWT is **local-first**, modeled on [Actual Budget](https://actualbudget.org). The app and your data live on your own computer. Nothing needs a server or a sign-in to work. A sync service can be added later to share data between your own devices, and it will only ever see encrypted changes.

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
│   newt.db  (one SQLite file, in ~/Library/Application Support/NeWT)     │
└─────────────────────────────────────────────────────────────────────────┘
                     (later) ⇅ encrypted changes only
                ┌──────────────────────────────────┐
                │  newt-sync server (small, Rust)  │
                └──────────────────────────────────┘
```

### If you think in embedded terms

| NeWT piece | Embedded analogy |
| --- | --- |
| `newt-core` | Hardware-independent application logic: a library with no idea how it is displayed, tested on the host with unit tests |
| Tauri shell | The board support package plus `main()`: wires the logic to the real platform (windows, file paths, OS keychain) |
| Tauri `invoke` calls | A message bus or RPC between the display task and the logic task |
| Svelte UI | The display driver and screens. It holds no business rules. |
| SQLite file | Flash storage with atomic, transactional writes (it survives power loss mid-write) |
| Change log table | A write-ahead journal. Every change is recorded, which is what makes sync and an audit trail possible later. |

## Components

**`newt-core` (Rust library crate).** The heart of the app, and where most of the Rust is.
- Domain types: `Account`, `Entry` (dated balance), `EntryPart` (cash, invested, and so on), `FxRate`, `Annotation`, and a `Money` type that is a `rust_decimal::Decimal` plus a currency. It is never a float.
- Calculations: net worth as of any date (latest entry on or before the date, times ownership %, converted with that date's stored FX rate), totals by category, type, institution and currency, and the spreadsheet's growth metrics.
- Storage: SQLite via `rusqlite` (with SQLite bundled in, so there is nothing to install), plus versioned schema migrations that run on startup.
- Import: reads the spreadsheet's year tabs and History tab (via the `calamine` crate) into accounts and entries.
- Export: everything to CSV or JSON.
- Every write goes through one function that saves the change **and** a row in a `changes` table (what changed, when, on which device) inside the same transaction. IDs are UUIDv7, so two devices can create records offline without clashing.

**Tauri shell (`app/src-tauri`, Rust binary).** Kept thin on purpose. It opens the database file, exposes core functions to the UI as typed commands, stores settings, and later keeps the LLM API key in the macOS Keychain. `tauri-specta` generates TypeScript types from the Rust command signatures, so the UI and the core can't drift apart.

**UI (`app/`, SvelteKit + TypeScript).** Built as static files that Tauri loads into its window. These are the screens: dashboard, accounts list, account detail, update all, import, and settings. Charts use ECharts. Svelte was picked because it is the least code per screen of the mainstream options, which helps someone new to front-end work.

**Later, not in phase 1:**
- `newt-sync`: a small server that stores and forwards encrypted change-log rows between your devices. It never holds a readable copy of your data.
- `newt-llm`: a `trait` for the LLM provider, implemented first for Claude through Anthropic's official Rust SDK. It parses statements into draft entries you confirm, and answers trend questions using read-only query tools. Each user supplies their own API key.
- A `newt serve` mode: the same core behind a small Axum web server on localhost, for a browser instead of the desktop window.
- Phone: Tauri 2 can build iOS and Android apps from the same code once sync exists.

## How data flows: an "update all" check-in

1. The update-all screen asks the core for every open account with its last balance (`invoke("list_open_accounts_with_latest")`).
2. You type new balances and press Save. The UI sends one `add_entries` command with the list.
3. The Tauri command calls `newt_core::entries::add_many(...)`.
4. The core validates the input (known account, currency matches, parts add up), then writes the entries and their `changes` rows in a single transaction. Either everything is saved or nothing is.
5. The core returns the new net worth and the change since the last check-in. The UI re-renders the dashboard.

## Repository layout

```
NeWT/
├── Cargo.toml              Rust workspace (lists the crates below)
├── crates/
│   ├── newt-core/          Library: types, math, storage, import, export
│   │   ├── src/
│   │   └── tests/          Integration tests, incl. the spreadsheet golden test
│   └── newt-cli/           Small dev tool: `newt import`, `newt networth --as-of`
├── app/
│   ├── src/                SvelteKit UI (routes, components, charts)
│   ├── src-tauri/          Tauri shell (Rust)
│   └── package.json
├── docs/                   These documents
└── .github/workflows/      CI: cargo fmt, clippy, test; svelte-check
```

The database, the spreadsheet and any statements stay outside the repository. `.gitignore` already blocks them.

## Testing

- Most tests live in `newt-core`, because that is where the rules are. They run on any machine with `cargo test`. No UI is needed.
- **Golden test:** import the spreadsheet and check that NeWT's net worth for each of the 51 snapshots matches the spreadsheet's History tab. This runs locally only, because the spreadsheet is never committed.
- CI on GitHub runs formatting, lint and tests on every push.

## Phase 1 scope

In: accounts, entries with parts, stored FX rates, net worth and rollups, growth metrics, the four core screens, net worth and breakdown charts, spreadsheet import, CSV/JSON export, and an automatic daily backup copy of `newt.db`.

Not yet: sync, phone, LLM, holdings, the localhost server mode, and signed installers for friends.

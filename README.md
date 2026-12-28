# NeWT (Net Worth Tracker)

NeWT is a personal, local-first net worth tracker that replaces Dan's NetWorthTracker spreadsheet. You create your accounts, add dated balance entries for them, and NeWT turns that history into net worth totals, trends and charts.

![The NeWT dashboard, showing sample data](docs/images/dashboard.png)

*The dashboard, with made-up sample data.*

## Why build it

- **A better version of the spreadsheet.** The spreadsheet has worked since 2012 and holds 50 snapshots of history, but it relies on workarounds. Columns change meaning by account type, one account can take two or three rows, rows are linked only by matching names, and planning numbers are typed in by hand. See [docs/SPREADSHEET.md](docs/SPREADSHEET.md).
- **One tool for everything the spreadsheet does.** That means net worth first, then holdings, then goals, projections, retirement levels and income.
- **Learning.** The project is also a way to learn Rust, agentic development, application architecture, and how to publish software for others.
- **Open to others later.** Friends come first, and the project may become open source after that.

## What it does (planned)

| Phase | What it covers |
| --- | --- |
| 1. Core net worth | Accounts, dated balance entries (with parts such as cash and invested), multi-currency with stored FX rates, one Update button for all account balances, history imported from the spreadsheet, charts, growth metrics and export |
| 2. Holdings | Holdings per brokerage account (cash included) entered as values from statements, asset classes for the whole net worth, an allocation tab with dated targets, more charts. Plan: [docs/PHASE_2_PLAN.md](docs/PHASE_2_PLAN.md) |
| 3. Planning | Net worth milestones, projections and coast curve, retirement levels, and your own typed or calculated series on the projection chart. Plan: [docs/PHASE_3_PLAN.md](docs/PHASE_3_PLAN.md) |
| 4. Income | Income, tax and savings rate, with the import of the annual Sankey diagram |
| 5. Built-in AI | A chat on every screen: answers questions about your figures, and reads pasted or attached statements into entries you confirm. It uses your own Claude plan or API key. [Spec](docs/specs/039-ai-chat.md) |
| 6. Less typing, more insight | Filling in income and assessed values from statements, gathering each year's income and spending, notes and more charts. Items are in the [backlog](docs/BACKLOG.md) |
| 7. More devices and people | Sync between your devices, encryption, a phone version, app lock and sharing with friends. Items are in the [backlog](docs/BACKLOG.md) |

## Install

New here with your own spreadsheet? Start with [Getting started](docs/GETTING_STARTED.md).

NeWT is not published yet. To try it, download a build from CI:

1. On GitHub, open the [Actions tab](https://github.com/danbujak/newt/actions/workflows/ci.yml), pick the latest green run on `main` that lists your download under **Artifacts** on its Summary page (you must be signed in to GitHub). Builds come from the nightly run, or from "Run workflow" on the CI workflow. The Windows installer is built only on request: run the [Windows installer](https://github.com/danbujak/newt/actions/workflows/windows.yml) workflow ("Run workflow"), then download `NeWT-Windows` from that run.
2. Download `NeWT-macOS` (Apple Silicon Macs only) or `NeWT-Windows` and unzip it.
3. **macOS:** open the `.dmg` and drag NeWT.app into Applications. The first launch is blocked because the app is signed but not notarized: choose Done, then open System Settings > Privacy & Security and click **Open Anyway** next to the message about NeWT. **Windows:** run the `-setup.exe`. If SmartScreen warns about an unknown publisher, choose "More info", then "Run anyway".

To build from source instead, install Rust, Node and Tauri's platform tools (prerequisites in [AGENTS.md](AGENTS.md#build-and-run)), then run:

```
cd app
npm install
npm run tauri dev
```

## Using NeWT

- **First launch.** NeWT starts with an empty database stored in the app's data folder on your computer. Nothing leaves your machine.
- **Accounts.** Add accounts from the Accounts screen (type, tax treatment, currency, owner). The type and tax lists can be edited under Settings > Lists. People coming from the spreadsheet can import its history with the CLI (see below and [spec 006](docs/specs/006-spreadsheet-import.md)).
- **Update a balance.** Press Update on an account row, type the new balance and accept it, or accept an untouched box to mark the balance unchanged; the pencil opens the full entry form. Foreign currency amounts use stored FX rates, fetched from the Bank of Canada. See [spec 010](docs/specs/010-update-all.md).
- **Record snapshot.** When the balances are right, record a snapshot: it is the dated point in your history that the dashboard and charts are built from. The Snapshots screen lists them. See [spec 014](docs/specs/014-snapshots-list.md).
- **Dashboard.** Net worth, trends, growth and breakdowns over time. See [spec 011](docs/specs/011-dashboard.md).
- **Backups.** A backup of the whole database is written daily to a folder you choose in Settings. You can also back up by hand, restore a backup, or export everything to CSV or JSON. See [spec 008](docs/specs/008-backup-and-export.md).

The [lessons](docs/lessons/) explain how each part is built, and the [specs](docs/specs/) describe each screen in full.

## Command-line tool

`newt-cli` is an optional command-line tool that uses the same database. It imports the spreadsheet history, renames accounts in bulk, prints net worth, history, accounts and growth, shows holdings and allocation, and merges one account into another. You don't need it to use the app. Commands are listed in [AGENTS.md](AGENTS.md#build-and-run) and run with `cargo run -p newt-cli -- --help`.

## Documents

| Document | What it holds |
| --- | --- |
| [AGENTS.md](AGENTS.md) | Start here to work on the code: rules, conventions and workflow (for people and AI agents) |
| [docs/CONTEXT.md](docs/CONTEXT.md) | Who it's for, goals, the reference design, platforms and constraints |
| [docs/PHASE_1_PLAN.md](docs/PHASE_1_PLAN.md) | The phase 1 build: milestones, what each spec adds, build order and how it is tested |
| [docs/PHASE_2_PLAN.md](docs/PHASE_2_PLAN.md) | The phase 2 build (holdings and allocation): steps, specs, order and tests |
| [docs/PHASE_3_PLAN.md](docs/PHASE_3_PLAN.md) | The phase 3 plan (planning features): the order, and the outline of Goals |
| [docs/specs/](docs/specs/) | One spec per piece of work, ready to hand off |
| [docs/LEARNING.md](docs/LEARNING.md) | Learning goals and the lessons plan |
| [docs/REQUIREMENTS.md](docs/REQUIREMENTS.md) | Requirements ranked Must, Should and Could. Kept up to date as they change. |
| [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) | How the app is built: components, data flow, repository layout, phase 1 scope |
| [docs/DECISIONS.md](docs/DECISIONS.md) | A log of what was decided, when and why |
| [docs/NEXT_STEPS.md](docs/NEXT_STEPS.md) | The ordered list of next steps |
| [docs/OPEN_QUESTIONS.md](docs/OPEN_QUESTIONS.md) | Project-wide questions not answered yet |
| [docs/BACKLOG.md](docs/BACKLOG.md) | The running list of ideas and later work |
| [docs/SPREADSHEET.md](docs/SPREADSHEET.md) | How the original spreadsheet works, for reference and history import |

## Status

Requirements are drafted and the tech stack is chosen: a local-first desktop app for macOS and Windows with a Rust core, SQLite and Tauri (see [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md)). The data model and UI mockups are agreed, and the phase 1 build is planned in [docs/PHASE_1_PLAN.md](docs/PHASE_1_PLAN.md). The repository scaffold is in place (spec 003): the desktop app opens and shows its version from the Rust core, and CI checks every PR, and builds the macOS app nightly (Windows checks are paused). Build and run commands are in [AGENTS.md](AGENTS.md).

`NetWorthTracker.xlsx` in this folder is the original spreadsheet. NeWT only reads it.

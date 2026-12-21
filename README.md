# NeWT (Net Worth Tracker)

NeWT is a personal, local-first net worth tracker that replaces Dan's NetWorthTracker spreadsheet. You create your accounts, add dated balance entries for them, and NeWT turns that history into net worth totals, trends and charts.

## Why build it

- **A better version of the spreadsheet.** The spreadsheet has worked since 2012 and holds 50 snapshots of history, but it relies on workarounds. Columns change meaning by account type, one account can take two or three rows, rows are linked only by matching names, and planning numbers are typed in by hand. See [docs/SPREADSHEET.md](docs/SPREADSHEET.md).
- **One tool for everything the spreadsheet does.** That means net worth first, then holdings, then goals, projections, retirement levels and income.
- **Learning.** The project is also a way to learn Rust, agentic development, application architecture, and how to publish software for others.
- **Open to others later.** Friends come first, and the project may become open source after that.

## What it does (planned)

| Phase | What it covers |
| --- | --- |
| 1. Core net worth | Accounts, dated balance entries (with parts such as cash and invested), multi-currency with stored FX rates, an "update all" screen, history imported from the spreadsheet, charts, growth metrics and export |
| 2. Holdings | Holdings per brokerage account (cash included) entered as statement values or read from a statement by the built-in LLM, asset classes for the whole net worth, an allocation tab with dated targets, more charts. Plan: [docs/PHASE_2_PLAN.md](docs/PHASE_2_PLAN.md) |
| 3. Planning | Goals by bucket and year, projections and coast curve, retirement levels, and comparing progress with other people you track |
| 4. Income and import | Income, tax and savings rate, plus statement upload parsed by an LLM into entries you confirm |

## Documents

| Document | What it holds |
| --- | --- |
| [AGENTS.md](AGENTS.md) | Start here to work on the code: rules, conventions and workflow (for people and AI agents) |
| [docs/CONTEXT.md](docs/CONTEXT.md) | Who it's for, goals, the reference design, platforms and constraints |
| [docs/PHASE_1_PLAN.md](docs/PHASE_1_PLAN.md) | The phase 1 build: milestones, what each spec adds, build order and how it is tested |
| [docs/PHASE_2_PLAN.md](docs/PHASE_2_PLAN.md) | The phase 2 build (holdings and allocation): steps, specs, order and tests |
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

Requirements are drafted and the tech stack is chosen: a local-first desktop app for macOS and Windows with a Rust core, SQLite and Tauri (see [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md)). The data model and UI mockups are agreed, and the phase 1 build is planned in [docs/PHASE_1_PLAN.md](docs/PHASE_1_PLAN.md). The repository scaffold is in place (spec 003): the desktop app opens and shows its version from the Rust core, and CI checks every PR on macOS and Windows. Build and run commands are in [AGENTS.md](AGENTS.md).

`NetWorthTracker.xlsx` in this folder is the original spreadsheet. NeWT only reads it.

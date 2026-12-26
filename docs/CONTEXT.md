# Project context

Last updated: 19 Dec 2026. The background that shapes NeWT's requirements and design. For what the app does, see [REQUIREMENTS.md](REQUIREMENTS.md); for how it is built, see [ARCHITECTURE.md](ARCHITECTURE.md).

## Who it's for

1. **The owner (Dan)** first. NeWT replaces a spreadsheet that has tracked his net worth since 2012 (see [SPREADSHEET.md](SPREADSHEET.md)).
2. **Friends** next. Each runs their own copy with their own data file.
3. **Maybe open source** later. So the repository must never hold secrets or personal data, and setup must be documented.

Home currency is CAD with many USD accounts, so multi-currency is a core need, not an extra. There is no preference for where any future server is hosted.

## Goals

- **Replace the spreadsheet** with something cleaner: stable accounts, one entry per account per date, real history, no overloaded columns.
- **One tool for everything.** Net worth first, then holdings, then goals, projections and retirement levels, then income and statement import. All of them read the same data. No separate apps.
- **Learn while building.** The project is deliberately a learning exercise in:
  - Rust (most of the code),
  - application architecture (local-first, sync, desktop),
  - agentic development (work is specified in docs and handed to AI agents),
  - publishing software for others (installers, open source).
  
  Short lessons accompany milestones; see [LEARNING.md](LEARNING.md).

## How the owner uses it

- Updates all accounts at once at a check-in (about every two months, quarterly lately), but the app must never force that. Any account can get an entry on any date.
- Enters values by hand or from downloaded statements. No bank linking through an aggregator.
- Wants holdings tracking right after core net worth.
- Wants Claude (or another agent) to do the routine repository work, including merging PRs once CI is green and a reviewer agent has reviewed them.

## Reference design: Actual Budget

[Actual Budget](https://actualbudget.org) is the model for NeWT's architecture. What NeWT borrows from it:

- **Local-first.** The full app and data run on the user's device. Nothing needs a server to work.
- **Engine in the client, data in SQLite.** All logic runs locally against one SQLite file per budget (for NeWT, per user).
- **Change messages for sync.** Every change is recorded as a small message (in Actual, a CRDT-style message with a timestamp), so devices can exchange changes and converge.
- **Thin, optional, encrypted sync server.** The server only stores and forwards encrypted messages and never sees readable data.

Where NeWT differs: the engine is Rust (`newt-core`) rather than JavaScript, the desktop shell is Tauri rather than Electron, and the domain is balances and holdings over time rather than budget transactions.

## Platforms

macOS and Windows, through Tauri 2. Ubuntu was dropped for now and may come back later. The owner develops on a Mac. Phones later, through Tauri's mobile targets, once sync exists.

## Constraints

- Money is exact decimal with a currency, never floating point.
- Data stays on the user's device unless they turn on sync, and sync only ever sends encrypted changes.
- LLM features use the user's own Claude plan or API key, and the user sees what is sent.
- The original spreadsheet is read only. NeWT imports from it; nothing writes to it.

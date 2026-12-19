# Decision log

Newest first. Each entry records what was decided and why. To change a decision, add a new entry rather than editing an old one.

| Date | Decision | Why |
| --- | --- | --- |
| 2026-12-19 | Spec-driven development: spec, then an agent's plan approved by the owner, then one branch and PR per spec, with tests and CI as the guardrail, an optional agent review before the owner reviews, and parallel work only where files don't overlap. Details in AGENTS.md. | Agents work best from a written spec and small, verifiable tasks, and tests catch their mistakes. The plan step and owner review keep the owner in control and learning. |
| 2026-12-19 | Repository docs are the complete record. AGENTS.md (with CLAUDE.md pointing to it) holds working rules, docs/CONTEXT.md holds background, and docs/specs/ holds one spec per piece of work | Work is handed to AI agents that start with no history, so anything of value must be in the repository |
| 2026-12-19 | No preference for where a future sync server is hosted | Not a constraint for the owner. Revisit when sync is designed. |
| 2026-12-19 | Target platforms: macOS, Windows and Ubuntu | The owner and friends use all three. Tauri builds for each from one codebase. |
| 2026-12-19 | Tauri rather than Electron for the desktop shell | Much smaller installers and memory use (uses the OS webview instead of bundling Chromium), and the backend is Rust, which matches the learning goal. Actual Budget uses Electron; NeWT keeps its architecture but not its shell. |
| 2026-12-19 | Requirements change: data lives in a local file per user, and sign-in only applies to the future sync service | Follows from local-first. Replaces "sign-in is required even while only Dan uses the app" and "every record belongs to a user". Records instead get globally unique IDs and a change log so sync can be added without a rewrite. |
| 2026-12-19 | LLM: the Claude API through Anthropic's official Rust SDK, behind a provider trait. Each user supplies their own API key, kept in the OS keychain. | No shared key or server is needed, users choose what to send, and a local model can be added behind the same trait |
| 2026-12-19 | Sync later through a small Rust server that only stores and forwards encrypted change-log rows | Allows multiple devices (and a phone) without the server ever holding readable financial data. Deferred until after phase 1. |
| 2026-12-19 | UI: SvelteKit + TypeScript built as static files, with ECharts for charts and tauri-specta for shared types | Mature charting and components, and the least code per screen for someone new to front-end work. The same UI can later be served in a browser. |
| 2026-12-19 | Desktop shell: Tauri 2 | Rust-native, small binaries, and the same code can later target iOS and Android. A localhost web mode (`newt serve`) can reuse the core. |
| 2026-12-19 | Storage: SQLite via rusqlite (bundled), one file per user, with money as exact decimals (rust_decimal) | Embedded, zero setup, transactional, and one file is easy to back up. No database server to run. |
| 2026-12-19 | All logic lives in a Rust library crate, `newt-core`, which the shells only call | Keeps the rules testable without a UI and lets desktop, CLI, localhost server and sync reuse one core |
| 2026-12-19 | Local-first architecture, modeled on Actual Budget, instead of a hosted server with Postgres and sign-in | Dan's data and friends' data stay on their own devices, nothing to host or secure in phase 1, works offline. Trade-offs: sync is deferred and must be designed for now, friends install an app, and each user needs their own LLM key. See ARCHITECTURE.md. |
| 2026-12-19 | Track progress in markdown docs (README, requirements, decisions, next steps) in this folder | Keeps the plan beside the code, and the docs can move into the GitHub repository later |
| 2026-12-19 | Friends are the first outside users, and the project may be open sourced later | So every record belongs to a user from day one, and the repository must never contain secrets or personal data |
| 2026-12-19 | No bank linking. Values come from manual entry or uploaded statement exports | Aggregators cost money and their Canadian coverage is patchy. Statement upload with LLM parsing covers the convenience. |
| 2026-12-19 | Keep all of the spreadsheet's planning features, in phases: 1 core net worth, 2 holdings, 3 planning, 4 income and import | Dan wants to keep everything the spreadsheet does. Holdings come before goals because goal buckets (bonds, SCHD, growth stocks) are groups of holdings, so goal numbers can be calculated instead of typed. |
| 2026-12-19 | Holdings tracking is the first feature after core net worth | Dan wants it soon. It changes how account value is calculated, so the data model allows it from day one. |
| 2026-12-19 | "Update all" is the usual flow but is never enforced | Dan updates everything at check-ins, but any account can get an entry on any date. Net worth carries each account's latest balance forward. |
| 2026-12-19 | Build one tool rather than separate apps | Planning features read the same accounts and history, so one shared data store avoids retyping numbers |
| 2026-12-19 | Build an LLM into the tool | Dan wants it to parse and check pasted entries, and to answer questions about trends |
| 2026-12-19 | Use Rust for at least part of the stack, most likely the backend | Dan wants to learn Rust, and it isn't a major hurdle for this kind of app |
| 2026-12-19 | Start from a new data model instead of copying the spreadsheet's structure | The spreadsheet's overloaded columns, multi-row accounts and name-based linking are what we're fixing. Its history will be imported. |

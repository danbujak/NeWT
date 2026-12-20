# Next steps

Last updated: 20 Dec 2026. The ordered list of what to do next. Unresolved questions are in [OPEN_QUESTIONS.md](OPEN_QUESTIONS.md), and ideas and later work are in [BACKLOG.md](BACKLOG.md).

## Next steps (in order)

1. [x] **Tech stack.** Local-first: Rust core + SQLite, Tauri desktop app, SvelteKit UI, sync and LLM later. See [ARCHITECTURE.md](ARCHITECTURE.md).
2. [x] **Data model.** Design accounts, entries with parts, FX rates, annotations and the change log, with holdings in mind. Specified in [spec 001](specs/001-data-model.md) (Ready). Built by the storage, calculations and import specs.
3. [x] **UI mockups.** Clickable mockups of the dashboard, accounts list, account detail, "update all" and the assistant panel are in [docs/mockups/](mockups/), with every design question answered in [spec 002](specs/002-ui-mockups.md) (Done). Spec 007 builds the screens from it.
4. [x] **Lessons plan.** Markdown lessons in [docs/lessons/](lessons/), one per spec, written after each spec merges and in parallel with the build. Plan and index in [LEARNING.md](LEARNING.md); lesson 1 is written.
5. [x] **GitHub repository.** Created at [danbujak/NeWT](https://github.com/danbujak/NeWT) (public), with these docs in it.
6. [ ] **Build phase 1.** Core net worth tracking, including the history import from the spreadsheet. Milestones, specs, build order and testing are in [PHASE_1_PLAN.md](PHASE_1_PLAN.md). Done: [spec 003](specs/003-repo-scaffold.md), the repository scaffold, [spec 004](specs/004-core-storage.md), core types and storage, [spec 005](specs/005-calculations.md), calculations, [spec 006](specs/006-spreadsheet-import.md), spreadsheet import, and [spec 012](specs/012-cli-queries.md), CLI query commands, which complete milestone M1. Milestone M2 is done and accepted by the owner: [spec 009](specs/009-fx-fetch.md), FX rates from the Bank of Canada, [spec 007](specs/007-accounts-screens.md), the app shell and accounts screens, and [spec 010](specs/010-update-all.md), Update all. Spec 010 was then reworked so balances are saved row by row and snapshots are recorded separately (built to its [build plan](specs/010-update-all-plan.md); the owner's hands-on check comes with M3). A Balance unchanged button for accounts whose balance didn't change is specified in spec 010 and planned in its build plan, ready to build. Next: milestone M3 (specs 011 and 008).

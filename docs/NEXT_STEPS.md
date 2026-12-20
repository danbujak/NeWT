# Next steps and open items

Last updated: 20 Dec 2026.

## Next steps (in order)

1. [x] **Tech stack.** Local-first: Rust core + SQLite, Tauri desktop app, SvelteKit UI, sync and LLM later. See [ARCHITECTURE.md](ARCHITECTURE.md).
2. [x] **Data model.** Design accounts, entries with parts, FX rates, annotations and the change log, with holdings in mind. Specified in [spec 001](specs/001-data-model.md) (Ready). Built by the storage, calculations and import specs.
3. [x] **UI mockups.** Clickable mockups of the dashboard, accounts list, account detail, "update all" and the assistant panel are in [docs/mockups/](mockups/), with every design question answered in [spec 002](specs/002-ui-mockups.md) (Done). Spec 007 builds the screens from it.
4. [ ] **Lessons plan.** Decide the format of the lessons that accompany the build. Goals, options and topics are in [LEARNING.md](LEARNING.md).
5. [x] **GitHub repository.** Created at [danbujak/NeWT](https://github.com/danbujak/NeWT) (private), with these docs in it.
6. [ ] **Build phase 1.** Core net worth tracking, including the history import from the spreadsheet.

## Open items

| Item | Notes |
| --- | --- |
| Lessons | One short lesson per milestone, tied to the code just written. Format still open; see [LEARNING.md](LEARNING.md). |
| LLM privacy | Provider decided (Claude, user's own key). Still open: what financial data is acceptable to send, and how to show the user what is sent |
| Sync design | How encrypted changes merge between devices, and where the sync server runs |
| Distribution to friends | Signed installers (Apple notarization costs $99/yr), auto-updates |
| License | Which license to use if it becomes open source |

## Ideas list

A running list of Dan's ideas, with a first take on each. When an idea is settled, it moves to [DECISIONS.md](DECISIONS.md) and, if it adds a requirement, to [REQUIREMENTS.md](REQUIREMENTS.md).

| # | Idea | Added | Status | First take |
| --- | --- | --- | --- | --- |
| 1 | Use Rust for at least part of it | 2026-12-19 | Decided | The backend is the natural fit (data model, net worth math, imports). Expect a slower start while learning. |
| 2 | Built-in LLM to parse and check pasted entries and answer trend questions | 2026-12-19 | Decided, phase 4 | Pasted text becomes suggested entries that you confirm before saving. For questions, it looks up real numbers rather than guessing. |
| 3 | One tool covering goals, retirement levels and holdings | 2026-12-19 | Decided | One app made of parts that share one data store, built in phases |
| 4 | Discuss the right tech stack | 2026-12-19 | Decided | Local-first, see ARCHITECTURE.md |
| 5 | Lessons so Dan understands what's being built | 2026-12-19 | Open | Next step 4, see [LEARNING.md](LEARNING.md) |
| 6 | Capture everything of value in repository docs so work can be handed to agents | 2026-12-19 | Decided | AGENTS.md, CONTEXT.md and specs/ |
| 7 | Choose which trend charts show on the dashboard | 2026-12-20 | Backlog | The Trends carousel in [spec 002](specs/002-ui-mockups.md) has a "Choose charts" button reserved for this |
| 8 | Export all data and import it again, to make backups | 2026-12-20 | Planned, phase 1 | Export to CSV/JSON was already a Must; restoring from the export is now one too. Built in spec 008. The backup file's format, and whether restore replaces or merges with existing data, are open questions for that spec. |

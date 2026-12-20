# Backlog and ideas

Last updated: 20 Dec 2026.

A running list of ideas and later work, with a first take on each. Add new items at the bottom with the next number. When an idea is settled, it moves to [DECISIONS.md](DECISIONS.md) and, if it adds a requirement, to [REQUIREMENTS.md](REQUIREMENTS.md).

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
| 9 | Turn on a strict Content Security Policy in the app window | 2026-12-20 | Backlog | `tauri.conf.json` has `csp: null` (Tauri's default), which is fine while the app loads nothing remote. Set a restrictive policy (for example `default-src 'self'`) before real data is stored, and check that `npm run tauri dev` still works. |
| 10 | "Try with sample data": a sample database new users can explore before entering their own | 2026-12-20 | Backlog | Build it from the made-up workbook that the spreadsheet import tests ([spec 006](specs/006-spreadsheet-import.md)) already create, offered as an option on first launch. Not phase 1. |
| 11 | Generate an estate planning document | 2026-12-20 | Backlog | One document (for example a PDF) listing every open account with its institution, type, tax treatment, owner or owners, beneficiaries and an approximate current value, for an executor or estate planner. It replaces the spreadsheet's work-in-progress Estate tab. Needs a beneficiaries field on accounts, which the data model doesn't have yet (see "How later features attach" in [spec 001](specs/001-data-model.md)); ownership already exists per entry. Builds on the Could requirement for beneficiary and estate notes in [REQUIREMENTS.md](REQUIREMENTS.md). |

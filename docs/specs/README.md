# Specs

A spec describes one piece of work well enough that someone (a person or an AI agent) can complete it with no other context. Write one before any feature or phase. Every later change in behaviour, however small, updates the spec it touches or gets a new one, so that the specs together describe the whole app and could be used to rebuild it. A bug fix that makes the code match what a spec already says needs no spec change.

## How to write one

1. Copy [TEMPLATE.md](TEMPLATE.md) to `NNN-short-name.md`, using the next free number.
2. Fill in every section. Link to existing docs instead of repeating them.
3. Put any choice the owner has to make under **Open questions**, with a recommendation. A spec with open questions stays in Draft.
4. Add it to the index below.

## Status values

- **Draft:** being written, or has open questions.
- **Ready:** questions answered, can be handed off.
- **In progress:** someone is building it (link the PR).
- **Done:** merged and acceptance criteria met.
- **Superseded:** replaced by a newer spec (link it).

## Index

| # | Spec | Phase | Status |
| --- | --- | --- | --- |
| 001 | [Data model](001-data-model.md) (accounts, entries, parts, FX rates, annotations, check-ins, change log; holdings-ready) | 1 | Ready |
| 002 | [UI mockups](002-ui-mockups.md) (dashboard, accounts list, account detail, update all; clickable, made-up data) | 1 | Done |
| 003 | Repository scaffold: Cargo workspace, Tauri + SvelteKit app, CI | 1 | Not written |
| 004 | Core storage and migrations | 1 | Not written |
| 005 | Net worth calculations and growth metrics | 1 | Not written |
| 006 | Spreadsheet history import and golden test | 1 | Not written |
| 007 | Phase 1 screens | 1 | Not written |
| 008 | Export, daily backup, and restore from a backup file | 1 | Not written |

The list after 002 is a first cut and will change once the data model is agreed.

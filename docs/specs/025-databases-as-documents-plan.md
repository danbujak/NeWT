# 025 build plan: databases as documents

How to implement [spec 025](025-databases-as-documents.md). The spec is the source of truth. Read [AGENTS.md](../../AGENTS.md), specs 021 and 008, then the code this changes: `app/src-tauri/src/lib.rs` (the `Database`/`Source` types, `switch`, `remember`, `open_database`, the daily backup), `crates/newt-core/src/{files,sample,backup}.rs`, `screens/settings.rs` (`DatabaseInfo`), `app/src/lib/{Databases,DatabaseBanner,Settings,Sidebar}.svelte`, `api.ts`, `testing.ts`, `app/tests/fakes.ts`. Build environment notes are as in [019's plan](019-holdings-screens-plan.md). Made-up data only.

Two PRs, one after the other (Opus review on each, it is code):

## PR A: core and shell

1. **Name.** `newt_core::screens::settings`: `database_name(db) -> Option<String>` and `rename_database(db, name)` using the `database_name` setting (trim, 80 characters, blank clears by deleting the setting if no delete exists, store an empty value and treat empty as unset). `DatabaseInfo` becomes `{ path, name, notice }` (name falls back to the file stem); drop `kind` and `sample_path`.
2. **Sample.** Remove `is_sample`, the marker write and Reset from `sample.rs`; `create_at(path, today)` also sets the name "Sample". Keep `fill` and `check_in_dates`. Existing `sample_data` rows stay and are ignored.
3. **Save as** in `files.rs`: `save_as(db, target)` refusing an existing file or a missing folder, copying with the SQLite online backup, then deleting `local_settings` keys `update_all_draft` and the backup status keys (see `backup.rs` constants), keeping `device_id`. Tests in `tests/files.rs`.
4. **Recent list** in a new `newt_core::recent` module (pure file code, takes the app-data folder): load/save `recent-databases.json`, `push(path, name)`, `remove`, `set_open(bool)`, cap 10, `exists` flag computed on read, one-time `seed(own_dir)` from `last-database.txt` then `newt.db`. Tests with temp folders.
5. **Shell.** Replace `Source { sample, notice }` with `Source { path: Option<PathBuf>, notice }`; the `db` mutex holds "no database open" as a distinct state. Delete `counts_as_sample`, `deny_in_sample`, `is_own_file`, `deny_own_file_target`, `sample_path`, `open_sample`, `reset_sample`, `open_own` and `NOT_IN_SAMPLE`; add the commands in the spec. Every `switch` pushes to the recent list. The daily backup runs for whichever database is open; the backup name includes the file stem (`backup.rs` name builder and the "done today" check; update spec 008's tests). Backups, exports and Save as refuse the open file or its side files only. At start: seed, open the first recent entry if the last state was "open", otherwise or on failure start closed with a notice. Stop creating `newt.db` on first run.
6. Regenerate `bindings.ts` (`cargo test -p newt-app -- --ignored write_bindings`). Update shell tests that check `newt.db` bytes: keep one that opens a second file and asserts the first is unchanged.

## PR B: screens and docs

7. **Start screen** at `/` when no database is open (`StartScreen.svelte`): recent list (greyed missing entries, Remove), Open, New, Load Sample. Data routes redirect there; the sidebar hides data items. Dialog helpers stay in `Databases.svelte` (default file names `Sample.db`, `Untitled.db`).
8. **Header and title.** Replace `DatabaseBanner.svelte` with a name display in `Sidebar.svelte` and set the window title from the name. Delete the banner, its tests and the `sample`/`other` fixtures in `testing.ts` and `fakes.ts`.
9. **Settings > Database card:** name field with Rename, Save as…, Close database, Open, New, Load Sample, Recent list. Remove "Back to my data", "Open the sample data", "Reset the sample data" and the hidden-backup-card rule.
10. **Tests:** component tests for the start screen, header name, card, recent list; a Playwright flow: load sample, rename, save as, close, reopen from recent.
11. **Docs:** update spec 021 (what stays: Open and New and the file checks; mark replaced sections), spec 008 (sample rules, backup name), ARCHITECTURE (where data lives), REQUIREMENTS, backlog, specs README; set spec 025 to Done.

Do not touch spec 022 to 024 files; if a conflict appears in shared docs, keep both sides.

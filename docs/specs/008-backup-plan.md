# 008 build plan: export, daily backup, and restore

How to implement [spec 008](008-backup-and-export.md). The spec is the source of truth for behaviour; this plan says where each piece goes, in the order to build it. One branch, one PR against `main`, squash merged. Paste a short version of this plan into the PR description and link this file. If the code has to differ from the plan, keep to the spec, and note the difference at the top of this file in the same PR.

Before starting, read [AGENTS.md](../../AGENTS.md), spec 008, and the code this builds on: `crates/newt-core/src/db.rs` (opening, migrations, `local_settings`, the change log clock), `crates/newt-core/src/store.rs` (`set_local_setting`), `crates/newt-core/src/screens/mod.rs` (`ScreenError`, `ScreenResult`), `app/src-tauri/src/lib.rs` (the `Database` state and command pattern), `crates/newt-cli/src/main.rs`, `app/src/lib/Sidebar.svelte` and `app/src/lib/testing.ts`.

## Build environment notes

- The Rust tests need `app/build/` to exist: run `npm run build` in `app/` once, or create an empty `app/build/index.html`.
- On a Linux container, compiling `newt-app` needs `apt-get update && apt-get install -y libwebkit2gtk-4.1-dev libgtk-3-dev`.
- Playwright in a container: use the preinstalled Chromium instead of running `playwright install`.
- Svelte here is new enough that `{@const}` is deprecated: use `{const x = $derived(...)}`.
- After changing Tauri commands, regenerate the bindings with `cargo test -p newt-app -- --ignored write_bindings`; never edit `bindings.ts` by hand.

## Step 1: `Db` remembers its path (core)

- In `db.rs`, add `path: Option<PathBuf>` to `Db`; `open` sets it, `open_in_memory` leaves it `None`. Add `pub fn path(&self) -> Option<&Path>`.
- Add `pub(crate) fn local_settings(&self) -> Result<Vec<(String, String)>>` if nothing equivalent exists (reads every `local_settings` row, ordered by key).
- No schema change, so no migration.

## Step 2: backup files and the folder (core)

New file `crates/newt-core/src/backup.rs`, `pub mod backup;` in `lib.rs`. Errors: add variants to `Error` in `error.rs` as needed (for example `NotABackup`, `BackupDamaged`, `BackupTooNew { found, known }`, `Io { path, source }`), each with a plain message as in the spec. Use `std::fs` and `std::path` only.

- `pub fn write_backup(db: &Db, path: &Path) -> Result<()>`: `partial = path + ".partial"`; remove `partial` if present; `db.conn().execute("VACUUM INTO ?1", [partial])`; `std::fs::rename(partial, path)` (replaces an existing file on macOS and Windows). On error remove `partial`. Create the parent folder with `create_dir_all` first.
- `pub const DAILY_KEEP: usize = 30;` and the key names `backup_folder`, `backup_last_ok`, `backup_last_error` as constants.
- `pub fn default_backup_folder(db_path: &Path) -> PathBuf`: `db_path.parent()/backups`.
- `pub fn backup_folder(db: &Db) -> Result<PathBuf>`: the `backup_folder` local setting, else the default from `db.path()`; for an in-memory database with no setting, an error.
- `pub fn set_backup_folder(db: &mut Db, folder: Option<&Path>) -> Result<()>`: `None` deletes the setting. `Some`: must be absolute, exist, be a directory, and accept writing and removing `.newt-write-test`; otherwise `Error::invalid("folder", …)`. Store with `set_local_setting`.
- `pub fn daily_name(date: NaiveDate) -> String` (`newt-daily-YYYY-MM-DD.sqlite`), `fn parse_daily_name(name: &str) -> Option<NaiveDate>` (exact match only).
- `pub fn prune(folder: &Path, keep: usize) -> Result<Vec<PathBuf>>`: list the folder, keep only names `parse_daily_name` accepts, sort by date descending, keep the first `keep`, and of the rest keep the earliest per (year, month); delete and return the others.
- `pub enum DailyOutcome { Written(PathBuf), AlreadyDone }` and `pub fn run_daily(db: &mut Db, today: NaiveDate, now: NaiveDateTime) -> Result<DailyOutcome>`: folder from `backup_folder`; if `daily_name(today)` exists return `AlreadyDone`; else `write_backup`, `prune(folder, DAILY_KEEP)`, set `backup_last_ok` to `now` (`YYYY-MM-DDTHH:MM:SS`) and delete `backup_last_error`. On any error, set `backup_last_error` to the message and return the error.

Tests in a new `crates/newt-core/tests/backup.rs` (use `tempfile` folders; put shared made-up data in `tests/support` if a builder already lives there):

1. `write_backup` then open the copy: same rows; no `.partial` file left; writing again over an existing file works.
2. `run_daily` on 2026-12-20 writes `newt-daily-2026-12-20.sqlite`, sets `backup_last_ok`; a second call the same day is `AlreadyDone`; on 2026-12-21 writes a new one.
3. Pruning: create empty files for 60 consecutive days plus `NeWT backup 2026-01-01.sqlite`, `newt-before-restore-2026-01-01-090000.sqlite`, `newt-daily-2026-01-01.sqlite.partial`, `notes.txt` and `newt-daily-bad.sqlite`; prune with 30; check exactly the 30 newest plus the earliest of each older month remain, and every other file is untouched.
4. A folder that can't be written (use a path under a regular file, so it works on Windows too): `run_daily` fails, `backup_last_error` is set; after fixing the folder, the next success clears it.
5. `set_backup_folder`: relative path, missing folder, a file instead of a folder are refused on `folder`; a good one is stored; `None` goes back to the default.
6. The default folder is `backups` beside the database file.

## Step 3: inspect and restore (core)

In `backup.rs`:

- `pub struct BackupSummary { pub schema_version: i64, pub newest_change: Option<String>, pub accounts: u32, pub entries: u32, pub checkins: u32 }` (live rows; `newest_change` is the date part of `MAX(changes.at)`).
- `pub fn inspect(path: &Path) -> Result<BackupSummary>`: open with `OpenFlags::SQLITE_OPEN_READ_ONLY` (not `Db::open`, which would migrate and write). Map an open or read failure to `NotABackup`; run `PRAGMA integrity_check` and require `ok`, else `BackupDamaged`; check the four tables exist in `sqlite_master`, else `NotABackup`; read `MAX(version)` from `schema_migrations` and refuse above `SCHEMA_VERSION` with `BackupTooNew`; then count.
- `pub fn summary(db: &Db) -> Result<BackupSummary>` for the current data (same counts), so the screen can compare.
- `pub struct RestoreReport { pub safety_copy: PathBuf, pub summary: BackupSummary }`.
- `pub fn restore(db_path: &Path, backup: &Path, now: NaiveDateTime) -> Result<RestoreReport>`. The caller must have dropped its `Db`. Steps, as in the spec:
  1. `inspect(backup)?`.
  2. `let current = Db::open(db_path)?`; read its `local_settings` and `backup_folder`; `write_backup(&current, folder/newt-before-restore-<now:%Y-%m-%d-%H%M%S>.sqlite)?`; drop `current`.
  3. `tmp = db_path + ".restoring"`; remove if present; `std::fs::copy(backup, tmp)`; `Db::open(tmp)` (migrates; note that `Db::open` seeds lists only into an empty database, and a backup isn't empty); in one plain transaction on its connection, `DELETE FROM local_settings` then insert the saved rows; `PRAGMA wal_checkpoint(TRUNCATE)`; drop it. Remove `tmp-wal`/`tmp-shm` if any remain.
  4. Remove `db_path-wal` and `db_path-shm` if present; `std::fs::rename(tmp, db_path)`.
  5. On an error in steps 3 or 4 (before the rename finishes), remove `tmp` and its `-wal`/`-shm`, and return the error.
  The `local_settings` replacement is a direct SQL write, not through `Db::write`: that table is never logged (spec 004), and this keeps the device ID that `Db::open` would otherwise read from the backup. Do not go through `set_local_setting`, which refuses `device_id`.

Tests (in `tests/backup.rs`):

7. Round trip: build a made-up database with every table filled (two types used, a tax treatment, a group, three accounts including a USD one and a closed one, entries with several parts, a soft deleted entry, a check-in, FX rates of each source, an annotation, a setting). Back it up. Then change it (add an account, edit an entry, delete one). Restore. Compare every table except `local_settings`, row by row and column by column, with the database as it was when backed up (read with `SELECT * … ORDER BY` the key; write a small helper that dumps a table as `Vec<Vec<rusqlite::types::Value>>`). Also compare `changes`.
8. Restore keeps the current `device_id` and `backup_folder`, even when the backup came from a database with another device ID; the safety copy exists, and restoring it gives back the changed data from test 7.
9. Version 1 backup: make a database, set `schema_migrations` back to only version 1 the way the migration test in spec 010's build did (or build one by running only migration 1); restore it; the result opens at `SCHEMA_VERSION`.
10. Refusals: a text file, an empty file, a SQLite file with an unrelated table, a NeWT backup with bytes overwritten in the middle (truncate it, or overwrite a page, so `integrity_check` or open fails), and a backup whose `schema_migrations` has `SCHEMA_VERSION + 1`. Each returns its error, and the current database file's bytes are unchanged (compare a hash or the bytes before and after) and no safety copy is written.
11. Failure after the safety copy: a backup whose migration fails (for example insert a row into a table that the next migration can't handle, or, more simply, make `tmp` impossible to create by placing a directory named `newt.db.restoring` beside the database); `newt.db` is unchanged and no `.restoring` file is left.
12. After a restore, `Db::open` and a new write work, and the new `changes` row sorts after every restored one.

## Step 4: exports (core)

New file `crates/newt-core/src/export.rs`, `pub mod export;`. Add the `csv` crate to `newt-core` (current version from crates.io).

- A fixed list of exported tables in order: `account_types, tax_treatments, account_groups, accounts, checkins, entries, entry_parts, fx_rates, annotations, settings`. For each, read its column names with `PRAGMA table_info`, drop `deleted_at`, select live rows (`WHERE deleted_at IS NULL` where the column exists) ordered by `id` (`key` for `settings`).
- Values: read as `rusqlite::types::Value`; `Text` stays a string, `Integer` a number, `Null` is `null` (JSON) or an empty cell (CSV). There is no `Real` column (CI's no-floats check); return an error if one ever appears rather than converting it.
- `pub fn write_json(db: &Db, path: &Path, now: DateTime<Utc>) -> Result<()>`: build a `serde_json::Map` that keeps insertion order (enable serde_json's `preserve_order` feature in the workspace if it isn't on, and check nothing else depends on sorted keys), write pretty JSON to `path.partial`, then rename.
- `pub fn write_csv(db: &Db, parent: &Path, today: NaiveDate) -> Result<PathBuf>`: pick the folder name (`NeWT export YYYY-MM-DD`, then ` (2)`, ` (3)`…), create it, write each table file and `balances.csv` with a UTF-8 BOM (`\u{FEFF}`) and `csv::WriterBuilder::new().terminator(csv::Terminator::CRLF)`. On any error remove the folder and return the error.
- `balances.csv`: one SQL query joining `entry_parts`, `entries`, `accounts`, `account_types` and `tax_treatments` (left join), live rows only, ordered by `entries.date, accounts.name, entry_parts.kind, entry_parts.currency`.

Tests in a new `crates/newt-core/tests/export.rs`, using the same made-up database as the backup tests (move its builder to `tests/support` so both use it):

13. JSON: parse the file, replace every ID value with a stable label (the first ID seen is `id1`, and so on, applied to `id` and every `*_id` field), and compare with an expected file in `crates/newt-core/tests/data/export.json`. The soft deleted entry is absent; amounts such as `0.10` come out as the string `"0.10"`.
14. CSV: same ID replacement on each file's text; compare each with expected files in `tests/data/export-csv/`. Check the BOM and `\r\n`. A second export on the same day creates `NeWT export YYYY-MM-DD (2)`.
15. A failing CSV export (parent folder not writable, or a file named like the export folder) leaves no folder behind.

## Step 5: the Settings screen (core)

New file `crates/newt-core/src/screens/settings.rs` (with `pub use` in `screens/mod.rs`), structs with `#[cfg_attr(feature = "specta", derive(specta::Type))]` like the others:

- `SettingsScreen { backup_folder: String, folder_is_default: bool, last_backup: Option<String>, last_error: Option<String> }`, with `last_backup` formatted for display ("20 Dec 2026, 9:30").
- `BackupSummaryView { newest_change: Option<String>, accounts: u32, entries: u32, checkins: u32 }` and `RestorePreview { backup: BackupSummaryView, current: BackupSummaryView, safety_folder: String }`.
- Functions returning `ScreenResult`: `settings_screen(db)`, `set_backup_folder(db, folder: Option<String>)` (error on `folder`), `back_up_now(db, path) -> String` (the path written), `inspect_backup(db, path) -> RestorePreview`, `export_json(db, path, now) -> String`, `export_csv(db, parent, today) -> String` (the folder written), `suggested_backup_name(today)`, `suggested_export_name(today)`. Restore itself is `restore_backup(db_path, backup, now) -> ScreenResult<String>` (the safety copy path), since it can't take a `&mut Db`.

Add a few cases to `crates/newt-core/tests/screens.rs` for the formatting and the error fields.

## Step 6: CLI

In `crates/newt-cli/src/main.rs`, following the existing subcommands and `--db` handling:

- `Backup { file: Option<PathBuf>, #[arg(long)] daily: bool, db }`: exactly one of `file` or `--daily`.
- `Restore { file, #[arg(long)] yes: bool, db }`: print the summary from `backup::inspect`, ask on stdin unless `--yes`, call `backup::restore` with the database path (the CLI must not hold a `Db` open while restoring), print the safety copy path.
- `Export { #[command(subcommand)] format: ExportFormat }` with `Json { file, db }` and `Csv { folder, db }`.

Tests in `crates/newt-cli/tests/cli.rs`: `backup` then `restore --yes` round trip on a temp database (check an account added between the two is gone), `restore` of a text file fails with its message, `export json` and `export csv` write their files, `backup --daily` twice writes one file.

## Step 7: the shell

- Add `tauri-plugin-dialog` (Rust crate in `app/src-tauri/Cargo.toml`, via the workspace if the others are, and `@tauri-apps/plugin-dialog` in `app/package.json`), register it with `.plugin(tauri_plugin_dialog::init())`, and add `"dialog:allow-open"` and `"dialog:allow-save"` to `capabilities/default.json`.
- Change `Database` so the shell can take the `Db` out for a restore and keep the path to reopen: for example `struct Database { db: Mutex<Result<Db, String>>, path: Option<PathBuf> }`, keeping `with` as it is.
- Commands (each one line into `newt_core::screens::settings`, added to `collect_commands!`): `settings_screen`, `set_backup_folder`, `back_up_now`, `inspect_backup`, `export_json`, `export_csv`, `suggested_names`, and `restore_backup(path)`: lock, `std::mem::replace` the `Db` out with `Err("restoring")`, drop it, call `restore_backup`, then always put back `open_database` of the same folder, returning the restore's result. Pass the local date and time from `chrono::Local` (the core takes them as arguments so tests can fix them).
- Daily backup: in `setup`, after managing the state, spawn a `std::thread` that loops: `with` the database, call `backup::run_daily(db, today, now)` (errors are already recorded by the core; print to stderr too), then `thread::sleep(Duration::from_secs(3600))`. Get the state in the thread through the `AppHandle` (`app.handle().clone()` and `handle.state::<Database>()`).
- Extend the existing shell tests: `restore_backup` with a temp folder reopens the database (commands work after), and a failed restore still leaves the database usable.
- Regenerate `bindings.ts`.

## Step 8: the UI

- `app/src/lib/Settings.svelte` (+ `Settings.test.ts`) and `app/src/routes/settings/+page.svelte` (thin wrapper, as the other routes).
- `Sidebar.svelte`: a **Settings** link to `/settings` at the bottom, above the version line, highlighted on `/settings` (update `Sidebar.test.ts`).
- Pickers: `open({ directory: true })` for Change folder and Export to CSV, `save({ defaultPath, filters })` for Back up now and Export to JSON, `open({ filters: [{ name: 'NeWT backup', extensions: ['sqlite'] }] })` for Restore. A cancelled dialog (`null`) does nothing. `defaultPath` joins the backup folder and the suggested name from the core; let the core produce the full default path, so the UI does no path handling.
- Restore flow on the screen: after a file is picked, call `inspectBackup`, show the two summaries side by side and the warning text from the spec, with **Restore** and **Cancel**. On success show the message and then `goto('/accounts')`.
- Each button disabled while its own request runs; outcomes and errors shown under the buttons; the folder error shown on the folder field.
- Component tests with `mockIPC` (extend `testing.ts` with fakes for the new commands and for `plugin:dialog|open` and `plugin:dialog|save`): the screen shows the folder, default marker and last backup; the error line when `lastError` is set; Back up now shows the path; Restore shows the preview and calls `restore_backup` only after Restore is pressed, and Cancel calls nothing; a cancelled picker calls nothing; Change folder shows a folder error.
- One Playwright flow in `app/tests/settings.spec.ts` with faked commands: open Settings from the sidebar, restore a backup through the preview, land on Accounts.

## Step 9: docs, in the same PR

- Spec 008: Status In progress with the PR link, then Done on merge; tick the acceptance criteria that tests prove (leave the manual check for milestone 3). Update the specs index row.
- `docs/ARCHITECTURE.md`: replace the one-line Export bullet with a short description of `backup` and `export` (backup file = SQLite copy, daily thread, restore replaces the file), and add Settings to the UI screens and dialog plugin to the shell paragraph.
- `docs/REQUIREMENTS.md`: note under Data in and out that backups go daily to a folder the user picks, and restore replaces after a safety copy.
- `docs/NEXT_STEPS.md`: spec 008 done.
- `docs/PHASE_1_PLAN.md`: nothing, unless the tests differ from its row for 008.
- `docs/DECISIONS.md` already has the spec's decisions; add a row only for a new choice made while building.

## Order and size

Steps 1 to 4 are the core and can be one commit each; 5 to 8 build on them. If the PR gets too large to review in one sitting, split after step 6 (core and CLI in one PR, shell and UI in a second), each updating spec 008's status line.

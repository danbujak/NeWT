# 008 build plan: export, daily backup, and restore

How to implement [spec 008](008-backup-and-export.md). The spec is the source of truth for behaviour; this plan says where each piece goes, in the order to build it. One branch, one PR against `main`, squash merged. Paste a short version of this plan into the PR description and link this file. If the code has to differ from the plan, keep to the spec, and note the difference at the top of this file in the same PR.

Before starting, read [AGENTS.md](../../AGENTS.md), spec 008, and the code this builds on: `crates/newt-core/src/db.rs` (opening, migrations, `local_settings`, the change log clock), `crates/newt-core/src/store.rs` (`set_local_setting`), `crates/newt-core/src/screens/mod.rs` (`ScreenError`, `ScreenResult`), `app/src-tauri/src/lib.rs` (the `Database` state and command pattern), `crates/newt-cli/src/main.rs`, `app/src/lib/Sidebar.svelte` and `app/src/lib/testing.ts`.

> **Differences made while building.** After a restore the Settings screen stays open and shows the message with a **Go to Accounts** link, instead of navigating away at once, so the safety copy's path stays readable (the spec's "After" step says the same). The expected CSV files in `crates/newt-core/tests/data/export-csv/` end in `.expected` and are marked `-text` in `.gitattributes`: `.gitignore` blocks `*.csv`, and the files must keep their `\r\n` line endings. Review fixes: backups and exports refuse to write over `newt.db` or its `-wal`, `-shm` and `.restoring` files; restore copies the picked backup through `VACUUM INTO` (so a `-wal` beside it is included) and picks a free name for safety copies (` (2)`); the unopenable restore is offered by the CLI only when `is_unusable_file` says the file itself can't be used, moves the old `-wal` and `-shm` aside until the new file is in place, and writes its raw safety copy through a `.partial`; the app can inspect and restore a backup when the database failed to open; the daily check also prunes when today's file already exists. `Db::local_settings` and `local_setting` already existed on the `Queries` trait, so step 1 added no helper for them.

## Build environment notes

- The Rust tests need `app/build/` to exist: run `npm run build` in `app/` once, or create an empty `app/build/index.html`.
- On a Linux container, compiling `newt-app` needs `apt-get update && apt-get install -y libwebkit2gtk-4.1-dev libgtk-3-dev`.
- Playwright in a container: use the preinstalled Chromium instead of running `playwright install`.
- Svelte here is new enough that `{@const}` is deprecated: use `{const x = $derived(...)}`.
- After changing Tauri commands, regenerate the bindings with `cargo test -p newt-app -- --ignored write_bindings`; never edit `bindings.ts` by hand.

## Step 1: `Db` remembers its path (core)

- In `db.rs`, add `path: Option<PathBuf>` to `Db`; `open` sets it, `open_in_memory` leaves it `None`. Add `pub fn path(&self) -> Option<&Path>`.
- `local_settings()` already exists as a private method of `trait Queries` (`store.rs`, near the other `local_settings` code). Make it reachable from the `backup` module (`pub(crate)` on a helper, or a `pub` method) rather than writing a second one.
- Add the `backup` feature to `rusqlite` in `crates/newt-core/Cargo.toml` (`features = ["bundled", "backup"]`), for `Connection::restore`.
- Add `pub(crate) fn after_restore(&mut self) -> Result<()>` that re-reads the change log's clock (`self.clock.set(Hlc::resume(&self.conn)?)`), and `pub(crate) fn conn_mut(&mut self) -> &mut Connection` for the restore.
- In `screens/mod.rs`, next to `today()`, add `pub fn now_local() -> NaiveDateTime`, so the shell (which has no `chrono` dependency) gets the local time from the core.
- No schema change, so no migration.

## Step 2: backup files and the folder (core)

New file `crates/newt-core/src/backup.rs`, `pub mod backup;` in `lib.rs`. Errors: add variants to `Error` in `error.rs` as needed (for example `NotABackup`, `BackupDamaged`, `BackupTooNew { found, known }`, `Io { path, source }`), each with a plain message as in the spec. Use `std::fs` and `std::path` only.

- `pub fn write_backup(db: &Db, path: &Path) -> Result<()>`: `partial = path + ".partial"`; remove `partial` if present; `db.conn().execute("VACUUM INTO ?1", [partial])`; open `partial` with a plain `rusqlite::Connection`, run `PRAGMA journal_mode=DELETE`, close it; open it with `std::fs::File::open` and call `sync_all()`; then `std::fs::rename(partial, path)` (replaces an existing file on macOS and Windows). On error remove `partial`. The parent folder must exist (the callers below create it).
- `fn ensure_folder(folder: &Path, is_default: bool) -> Result<()>`: `create_dir_all` for the default folder; for a chosen one, `create_dir` only (fails if its parent is gone, for example an unplugged drive). Used by `run_daily`, and by the safety copy.
- `pub const DAILY_KEEP: usize = 30;` and the key names `backup_folder`, `backup_last_ok`, `backup_last_error` as constants.
- `pub fn default_backup_folder(db_path: &Path) -> PathBuf`: `db_path.parent()/backups`.
- `pub fn backup_folder(db: &Db) -> Result<PathBuf>`: the `backup_folder` local setting, else the default from `db.path()`; for an in-memory database with no setting, an error.
- `pub fn set_backup_folder(db: &mut Db, folder: Option<&Path>) -> Result<()>`: `None` deletes the setting. `Some`: must be absolute, exist, be a directory, and accept writing and removing `.newt-write-test`; otherwise `Error::invalid("folder", …)`. Store with `set_local_setting`.
- `pub fn daily_name(date: NaiveDate) -> String` (`newt-daily-YYYY-MM-DD.sqlite`), `fn parse_daily_name(name: &str) -> Option<NaiveDate>` (exact match only).
- `pub fn prune(folder: &Path, keep: usize) -> Result<Vec<PathBuf>>`: list the folder, keep only names `parse_daily_name` accepts, sort by date descending, keep the first `keep`, and of the rest keep the earliest per (year, month); delete and return the others.
- `pub enum DailyOutcome { Written(PathBuf), AlreadyDone }` and `pub fn run_daily(db: &mut Db, today: NaiveDate, now: NaiveDateTime) -> Result<DailyOutcome>`: folder from `backup_folder`; if `daily_name(today)` exists return `AlreadyDone`; else `write_backup`, `prune(folder, DAILY_KEEP)`, set `backup_last_ok` to `now` (`YYYY-MM-DDTHH:MM:SS`) and delete `backup_last_error`. On any error, set `backup_last_error` to the message and return the error.

Tests in a new `crates/newt-core/tests/backup.rs` (use `tempfile` folders; put shared made-up data in `tests/support` if a builder already lives there):

1. `write_backup` then open the copy: same rows; no `.partial` file left; writing again over an existing file works.
2. The backup file is in rollback journal mode (`PRAGMA journal_mode` reads `delete`) and opens read-only with no `-wal` or `-shm` file created beside it.
3. `run_daily` on 2026-12-20 writes `newt-daily-2026-12-20.sqlite`, sets `backup_last_ok`; a second call the same day is `AlreadyDone`; on 2026-12-21 writes a new one.
4. Pruning: create empty files for 60 consecutive days plus `NeWT backup 2026-01-01.sqlite`, `newt-before-restore-2026-01-01-090000.sqlite`, `newt-daily-2026-01-01.sqlite.partial`, `notes.txt` and `newt-daily-bad.sqlite`; prune with 30; check exactly the 30 newest plus the earliest of each older month remain, and every other file is untouched.
5. A folder that can't be written (use a path under a regular file, so it works on Windows too): `run_daily` fails, `backup_last_error` is set; after fixing the folder, the next success clears it.
6. A chosen folder whose parent doesn't exist is not created: `run_daily` fails with the error recorded. The default folder is created with its parents.
7. `set_backup_folder`: relative path, missing folder, a file instead of a folder are refused on `folder`; a good one is stored; `None` goes back to the default.
8. The default folder is `backups` beside the database file.

## Step 3: inspect and restore (core)

In `backup.rs`:

- `pub struct BackupSummary { pub schema_version: i64, pub newest_change: Option<String>, pub accounts: u32, pub entries: u32, pub checkins: u32 }` (live rows; `newest_change` is the date part of `MAX(changes.at)`).
- `pub fn inspect(path: &Path) -> Result<BackupSummary>`: open with `OpenFlags::SQLITE_OPEN_READ_ONLY` (not `Db::open`, which would migrate and write). Map an open or read failure to `NotABackup`; run `PRAGMA integrity_check` and require `ok`, else `BackupDamaged`; check the four tables exist in `sqlite_master`, else `NotABackup`; require at least one `changes` row, else `NotABackup` (an empty file would otherwise be seeded with starting lists by `Db::open`); read `MAX(version)` from `schema_migrations` and refuse above `SCHEMA_VERSION` with `BackupTooNew`; then count.
- `pub fn summary(db: &Db) -> Result<BackupSummary>` for the current data (same counts), so the screen can compare.
- `pub struct RestoreReport { pub safety_copy: PathBuf, pub summary: BackupSummary }`.
- `fn prepare(backup: &Path, tmp: &Path, settings: &[(String, String)]) -> Result<()>`: remove `tmp` (and `tmp-wal`, `tmp-shm`) if present; `std::fs::copy(backup, tmp)`; `Db::open(tmp)` (runs migrations); in one plain transaction on its connection, `DELETE FROM local_settings` then insert `settings`; `PRAGMA wal_checkpoint(TRUNCATE)`; drop it. The `local_settings` replacement is direct SQL, not through `Db::write`: that table is never logged (spec 004). Do not use `set_local_setting`, which refuses `device_id`.
- `pub fn restore(db: &mut Db, backup: &Path, now: NaiveDateTime) -> Result<RestoreReport>`, the normal path, with the database open:
  1. `let summary = inspect(backup)?`.
  2. Folder from `backup_folder(db)`, `ensure_folder`; `write_backup(db, folder/newt-before-restore-<now:%Y-%m-%d-%H%M%S>.sqlite)?`.
  3. `tmp = <db path> + ".restoring"`; `prepare(backup, tmp, &current local_settings)`.
  4. `db.conn_mut().restore(DatabaseName::Main, &tmp, None::<fn(Progress)>)` (rusqlite's wrapper around SQLite's online backup API; it takes the locks and retries while another connection is busy, and fails cleanly if it can't). Both files use SQLite's default 4096-byte pages, which copying into a database in WAL mode requires; if this ever fails with a page size error, say so in the error.
  5. `db.after_restore()?`; remove `tmp` (and its `-wal`, `-shm`).
  6. On an error in steps 3 to 5, remove `tmp` and return the error. The open database is unchanged unless step 4 completed.
- `pub fn restore_unopenable(db_path: &Path, backup: &Path, now: NaiveDateTime) -> Result<RestoreReport>`, only for a database that `Db::open` refuses (the caller holds no `Db`):
  1. `inspect(backup)?`.
  2. Folder: `default_backup_folder(db_path)`, `ensure_folder(.., true)`. `std::fs::copy` `db_path` to `newt-before-restore-<now>-unreadable.sqlite`, and `db_path-wal` (if present) to the same name plus `-wal`. Then `sync_all` each.
  3. Settings for `prepare`: try to read `device_id` from the broken file with a read-only plain connection; if that fails, make a new one with `DeviceId::new()` (see `ids.rs`, as `db.rs::device_id` does). Keep the backup's other `local_settings` (pass them through unchanged by reading them from the backup).
  4. `prepare(backup, tmp, ..)`; remove `db_path-wal` and `db_path-shm`; `std::fs::rename(tmp, db_path)`.
  5. On error before the rename, remove `tmp`.

Tests (in `tests/backup.rs`):

9. Round trip: build a made-up database with every table filled (two types used, a tax treatment, a group, three accounts including a USD one and a closed one, entries with several parts, a soft deleted entry, a check-in, FX rates of each source, an annotation, a setting). Back it up. Then change it (add an account, edit an entry, delete one). Restore. Compare every table except `local_settings`, row by row and column by column, with the database as it was when backed up (read with `SELECT * … ORDER BY` the key; write a small helper that dumps a table as `Vec<Vec<rusqlite::types::Value>>`). Also compare `changes`.
10. Restore keeps the current `device_id` and `backup_folder`, even when the backup came from a database with another device ID; the safety copy exists, and restoring it gives back the changed data from test 9.
11. Version 1 backup: build a version-1 file the way `crates/newt-core/tests/storage.rs` does (see the migration 2 test that deletes the version-2 row, and the file built with only migration 1 in `a_first_open_that_stopped_before_seeding_is_seeded_next_time`); restore it; the result reads `SCHEMA_VERSION`.
12. Refusals: a text file, an empty file, a SQLite file with an unrelated table, a NeWT-shaped file with no `changes` rows, a NeWT backup with bytes overwritten in the middle (truncate it, or overwrite a page, so `integrity_check` or open fails), and a backup whose `schema_migrations` has `SCHEMA_VERSION + 1`. Each returns its error, and the current database file's bytes are unchanged (compare a hash or the bytes before and after) and no safety copy is written.
13. Failure after the safety copy: a version-1 backup (as in test 11) with its `local_settings` table dropped, so migration 2 fails on it; the current data is unchanged (dump and compare) and no `.restoring` file is left.
14. A second plain `rusqlite::Connection` open on the same `newt.db` during the restore: the restore succeeds, and the second connection then reads the restored rows.
15. `restore_unopenable`: write garbage over a database file (keep its device ID readable in another test case and lost in one), restore a backup into it; the raw safety copy is in the default folder, `Db::open` now works and shows the backup's data, and the device ID is kept when it could be read and new otherwise.
16. After a restore, `Db::open` and a new write work, and the new `changes` row sorts after every restored one.

## Step 4: exports (core)

New file `crates/newt-core/src/export.rs`, `pub mod export;`. Add the `csv` crate to `newt-core` (current version from crates.io).

- A fixed list of exported tables in order: `account_types, tax_treatments, account_groups, accounts, checkins, entries, entry_parts, fx_rates, annotations, settings`. For each, read its column names with `PRAGMA table_info`, drop `deleted_at`, select live rows (`WHERE deleted_at IS NULL` where the column exists) ordered by `id` (`key` for `settings`).
- Values: read as `rusqlite::types::Value`; `Text` stays a string, `Integer` a number, `Null` is `null` (JSON) or an empty cell (CSV). There is no `Real` column (CI's no-floats check); return an error if one ever appears rather than converting it.
- `pub fn write_json(db: &Db, path: &Path, now: DateTime<Utc>) -> Result<()>`: keys must come out in table and column order. Do **not** turn on serde_json's `preserve_order` feature: it would apply to the whole workspace and change the key order of the change log's stored `old_values`/`new_values`. Instead hold rows as `Vec<(String, serde_json::Value)>` and serialize them through a small wrapper type with a hand-written `Serialize` (`serialize_map`), and the same for the top-level object. Write pretty JSON to `path.partial`, then rename.
- `pub fn write_csv(db: &Db, parent: &Path, today: NaiveDate) -> Result<PathBuf>`: pick the folder name (`NeWT export YYYY-MM-DD`, then ` (2)`, ` (3)`…), create it, write each table file and `balances.csv` with a UTF-8 BOM (`\u{FEFF}`) and `csv::WriterBuilder::new().terminator(csv::Terminator::CRLF)`. On any error remove the folder and return the error.
- `balances.csv`: one SQL query joining `entry_parts`, `entries`, `accounts`, `account_types` and `tax_treatments` (left join), live rows only, ordered by `entries.date, accounts.name, entry_parts.kind, entry_parts.currency`.

Tests in a new `crates/newt-core/tests/export.rs`, using the same made-up database as the backup tests (move its builder to `tests/support` so both use it):

17. JSON: parse the file, replace every ID value with a stable label (the first ID seen is `id1`, and so on, applied to `id` and every `*_id` field), and compare with an expected file in `crates/newt-core/tests/data/export.json`. The soft deleted entry is absent; amounts such as `0.10` come out as the string `"0.10"`.
18. CSV: same ID replacement on each file's text; compare each with expected files in `tests/data/export-csv/`. Check the BOM and `\r\n`. A second export on the same day creates `NeWT export YYYY-MM-DD (2)`.
19. A failing CSV export (parent folder not writable, or a file named like the export folder) leaves no folder behind.

## Step 5: the Settings screen (core)

New file `crates/newt-core/src/screens/settings.rs` (with `pub use` in `screens/mod.rs`), structs with `#[cfg_attr(feature = "specta", derive(specta::Type))]` like the others:

- `SettingsScreen { backup_folder: String, folder_is_default: bool, last_backup: Option<String>, last_error: Option<String> }`, with `last_backup` formatted for display ("20 Dec 2026, 9:30").
- `BackupSummaryView { newest_change: Option<String>, accounts: u32, entries: u32, checkins: u32 }` and `RestorePreview { backup: BackupSummaryView, current: BackupSummaryView, safety_folder: String }`.
- Functions returning `ScreenResult`: `settings_screen(db)`, `set_backup_folder(db, folder: Option<String>)` (error on `folder`), `back_up_now(db, path) -> String` (the path written), `inspect_backup(db, path) -> RestorePreview`, `export_json(db, path, now) -> String`, `export_csv(db, parent, today) -> String` (the folder written), `suggested_backup_name(today)`, `suggested_export_name(today)`. Restore is `restore_backup(db: &mut Db, backup, now) -> ScreenResult<String>` (the safety copy path), plus `restore_unopenable_backup(db_path, backup, now) -> ScreenResult<String>` for a database that failed to open.

Add a few cases to `crates/newt-core/tests/screens.rs` for the formatting and the error fields.

## Step 6: CLI

In `crates/newt-cli/src/main.rs`, following the existing subcommands and `--db` handling:

- `Backup { file: Option<PathBuf>, #[arg(long)] daily: bool, db }`: exactly one of `file` or `--daily`.
- `Restore { file, #[arg(long)] yes: bool, db }`: print the summary from `backup::inspect`, ask on stdin unless `--yes`, open the database and call `backup::restore`; if `Db::open` fails, say "The database can't be opened; restoring over it. Close NeWT first.", ask again unless `--yes`, and call `backup::restore_unopenable`. Print the safety copy path.
- `Export { #[command(subcommand)] format: ExportFormat }` with `Json { file, db }` and `Csv { folder, db }`.

Tests in `crates/newt-cli/tests/cli.rs`: `backup` then `restore --yes` round trip on a temp database (check an account added between the two is gone), `restore` of a text file fails with its message, `export json` and `export csv` write their files, `backup --daily` twice writes one file.

## Step 7: the shell

- Add `tauri-plugin-dialog` (Rust crate in `app/src-tauri/Cargo.toml`, via the workspace if the others are, and `@tauri-apps/plugin-dialog` in `app/package.json`), register it with `.plugin(tauri_plugin_dialog::init())`, and add `"dialog:allow-open"` and `"dialog:allow-save"` to `capabilities/default.json`.
- Keep the path of `newt.db` in `Database` (for example `struct Database { db: Mutex<Result<Db, String>>, path: Option<PathBuf> }`, keeping `with` as it is), so a database that failed to open can be restored.
- Commands (each one line into `newt_core::screens::settings`, added to `collect_commands!`): `settings_screen`, `set_backup_folder`, `back_up_now`, `inspect_backup`, `export_json`, `export_csv`, `suggested_names`, and `restore_backup(path)`: lock the mutex directly (not through `with`, which refuses when the database failed to open). If it holds `Ok(db)`, call `screens::settings::restore_backup(db, ..)`. If it holds `Err`, call `restore_unopenable_backup` with the stored path, then replace the state with `open_database` of the same folder. Pass `screens::today()` and `screens::now_local()` from the core (the core takes them as arguments so tests can fix them).
- Daily backup: in `setup`, after managing the state, spawn a `std::thread` that loops: `with` the database, call `backup::run_daily(db, today, now)` (errors are already recorded by the core; print to stderr too), then `thread::sleep(Duration::from_secs(3600))`. The backup runs while holding the lock on purpose (see the spec). Get the state in the thread through the `AppHandle` (`app.handle().clone()` and `handle.state::<Database>()`).
- Extend the existing shell tests: `restore_backup` with a temp folder restores and commands work after; a `Database` holding `Err` (as in `commands_report_a_database_that_did_not_open`, but with a real broken file at the path) is restored and then works; a failed restore leaves the database usable.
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

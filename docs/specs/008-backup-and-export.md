# 008: Export, daily backup, and restore

Status: Done ([build plan](008-backup-plan.md))
Phase: 1
Depends on: [004 core types and storage](004-core-storage.md), [007 app shell and accounts screens](007-accounts-screens.md)
Last updated: 2026-12-20

## Goal

Keep the owner's data safe and portable: a backup of the whole database is written every day to a folder the owner picks, a backup can be made by hand at any time, and any backup can be restored on the same computer or a new one, giving back exactly the same data, IDs included. Separately, everything can be exported to CSV or JSON to read in a spreadsheet or another tool.

## Background

- The requirements: "Data in and out" in [REQUIREMENTS.md](../REQUIREMENTS.md). Export to CSV or JSON is a Must, and so is a single backup file that restores exactly the same data (the 2026-12-20 entry in [DECISIONS.md](../DECISIONS.md) that made restore a phase 1 Must).
- The data: every table is described in [spec 001](001-data-model.md) and created by the migrations in `crates/newt-core/migrations/` ([spec 004](004-core-storage.md)). All of it lives in one SQLite file, `newt.db`, in the app-data folder ([ARCHITECTURE.md](../ARCHITECTURE.md), "Where files live"). The app and the CLI open the same file.
- Two tables are special. `changes` is the append-only change log (every write adds a row; triggers refuse updates and deletes). `local_settings` holds values that belong to one device only, such as its `device_id`; it is never logged or synced.
- `Db::open` runs any migrations the file needs and refuses a file whose schema is newer than the code knows (`Error::SchemaTooNew`). So an older backup can be brought up to date simply by opening it.
- SQLite can write a consistent copy of an open database to a new file with `VACUUM INTO 'path'`. The copy is compacted, includes everything committed (also what is still in the write-ahead log), and is an ordinary SQLite file that any SQLite tool can open.

## Scope

In:
- **Backup file:** a copy of the whole database (every table, the change log, every ID, soft deleted rows too), made with `VACUUM INTO`.
- **Backup folder:** a folder the owner picks in Settings (stored for this device only), defaulting to a `backups` folder in the app-data folder.
- **Daily backup:** written to the backup folder once a day while the app runs, with old daily backups pruned.
- **Back up now:** a button that writes a backup to a file the owner names.
- **Restore:** pick a backup file, see what is in it, confirm, and it replaces all current data, after a safety copy of the current data is written to the backup folder.
- **Export to JSON:** one file with every live record.
- **Export to CSV:** a folder with one CSV per table plus a `balances.csv` that is easy to use in a spreadsheet.
- **Settings screen** in the app holding all of the above, and a Settings item in the sidebar.
- **CLI commands:** `newt-cli backup`, `newt-cli restore`, `newt-cli export json` and `newt-cli export csv`.

Out (and where it goes instead):
- Merging a backup into existing data. Restore replaces; combining data from two places is what sync will do later.
- Restoring from a JSON or CSV export. Exports are for reading elsewhere; only a backup file restores. [BACKLOG.md](../BACKLOG.md) item 20.
- Encrypting backups (the Could requirement for encryption at rest): [BACKLOG.md](../BACKLOG.md) item 21.
- Editing the type and tax treatment lists, which will also live on the Settings screen: backlog item 14.
- Importing the spreadsheet from the app: the CLI does it (spec 006).

## Design

### Backup files

A backup file is a SQLite database file with the same schema as `newt.db` at the time it was written. It is written with `VACUUM INTO` to a temporary file beside the database (so that saves are not held up by a slow backup drive), then copied to a temporary name in the target folder (the final name plus `.partial`), set to SQLite's ordinary rollback journal mode (`PRAGMA journal_mode=DELETE`, so it never needs `-wal` or `-shm` files beside it and can be read from a read-only drive), flushed to disk (`sync_all`), and then renamed (after removing any `-journal`, `-wal` or `-shm` file left beside a file being replaced), so a crash, power cut or full disk never leaves a half-written file under a backup's name. `VACUUM INTO` refuses to write over an existing file, so the temporary file is removed first if a previous attempt left one.

Names (dates are the computer's local date, times its local time):

| Kind | Name | Where |
| --- | --- | --- |
| Daily | `Family-3fa9c1d2-daily-2026-12-20.sqlite` (the database's file name, eight hex digits from its full path, then the date; spec 025) | Backup folder |
| Back up now | `Family backup 2026-12-20.sqlite` suggested (the database's file name); the owner can rename it | Wherever the owner saves it; the save dialog opens in the backup folder |
| Safety copy before a restore | `newt-before-restore-2026-12-20-093000.sqlite` | Backup folder |

The extension `.sqlite` says what the file is, so it can be opened with any SQLite tool if NeWT is ever unavailable.

A backup holds everything in `newt.db`, including `local_settings`. On restore, `local_settings` is not taken from the backup (see Restore).

### The backup folder

- Stored in `local_settings` under `backup_folder` as an absolute path, because a folder belongs to one computer and must not sync to another.
- When unset, it is `backups` inside the folder that holds `newt.db` (the app-data folder for the app and the CLI's default database). The core works it out from the database's own path, so the app and the CLI agree.
- The Settings screen shows the folder and has **Change folder…**, which opens the system folder picker. The chosen folder must exist and be writable: the core writes and removes a small test file before saving the setting, and otherwise refuses with a message on the folder field. **Use default** clears the setting.
- Changing the folder does not move or delete backups already written. Daily backups and pruning use only the current folder.
- The folder is created if it is missing when a backup is written: the default folder with all its parents, a chosen folder only if its parent still exists (so a path on a drive that isn't plugged in is never rebuilt on the main disk). If it can't be created or written, the backup fails and the error is recorded (see Status).

### Daily backup

- The app checks when it starts, and then once an hour while it runs. If the backup folder has no `<key>-daily-<today>.sqlite` for the open database, it writes one. The key is the file name plus a few digits of its full path, so two databases that share a backup folder (even with the same file name) never overwrite each other's backups (spec 025). So a backup is written at most once per local calendar day, and only on days the app is opened.
- The check runs on a background thread in the shell and calls the core; it waits for the database the same way commands do, so it never runs in the middle of another write. It holds the database for the whole backup, which takes well under a second at NeWT's size; don't copy outside the lock, which could capture a half-finished write.
- Nothing is written while no database is open. The daily backup, Back up now, Restore and the exports work on whichever database is open, with no sample exception; a backup, export or Save as target that is the open file or one of its side files is refused. A database opened during a session is backed up soon after it opens.
- Spec 025 removed the in-app way to restore over a database that failed to open: such a file leaves the app closed with a notice. Open a backup file directly (backups are databases), or use `newt-cli restore`.
- **Pruning** runs after each daily backup. Among files in the backup folder named exactly `<key>-daily-YYYY-MM-DD.sqlite` for the open database, it keeps the 30 newest, and of the older ones keeps the earliest in each calendar month; the rest are deleted. It never touches any other file: not "Back up now" files, safety copies, partial files or anything else in the folder.
- The outcome is recorded in `local_settings`: `backup_last_ok` (local timestamp of the last successful daily backup) and `backup_last_error` (the message from the last failed attempt, cleared by the next success).

### Back up now

The Settings screen has **Back up now…**, which opens the system save dialog in the backup folder with the suggested name. The core writes the backup to the chosen path (the `.partial` then rename rule applies; an existing file at that path is replaced, since the save dialog has already asked). The screen then says "Backed up to <path>".

### Restore

**Restore from backup…** opens the system file picker (filtering on `.sqlite`, with an option to show all files). Then:

1. **Check the file.** The core opens it read-only and refuses it, changing nothing, unless all of these hold: SQLite can open it; `PRAGMA integrity_check` returns `ok`; it has the `schema_migrations`, `changes`, `accounts` and `entries` tables; it has at least one `changes` row (every NeWT database has some, from its starting lists); and its schema version is at most the one the code knows. Each refusal has its own message, for example "This file isn't a NeWT backup", "This backup is damaged", or "This backup was made by a newer version of NeWT. Update NeWT, then restore it."
2. **Show what is in it.** The screen shows a summary: when the backup's newest change was made (the date of its newest `changes.at`), and the number of accounts, entries and check-ins in it (live rows), next to the same numbers for the current data. Below it: "Replaces all current data. A copy is saved first to <backup folder>."
3. **Confirm.** **Restore** (and **Cancel**). On Restore, with the database still open:
   1. The core writes a safety copy of the current data to the backup folder (`newt-before-restore-…`), as a backup file. If that fails, the restore stops and nothing has changed.
   2. The core copies the backup file to a temporary file beside `newt.db` (`newt.db.restoring`), opens it with `Db::open` (which runs any newer migrations), replaces its `local_settings` rows with the current database's (so this computer keeps its own device ID and backup folder), and closes it.
   3. The core copies the prepared file into the open database with SQLite's online backup API (`Connection::restore`). SQLite does this as one locked operation: other connections to `newt.db`, such as the CLI while the app is open, wait or get "database is busy" and then see either all of the old data or all of the restored data, never a mix, and nothing is deleted or renamed underneath them. Afterwards the change log's clock is read again from the restored log.
   4. The temporary file is removed.
   If any step fails, the current data is untouched (SQLite rolls back a backup copy that doesn't finish) and the temporary file is removed.

   **When the current database can't be opened** (`newt-cli restore` only; the app no longer offers this, see spec 025), restore is the way out, so it must still work. The safety copy is then a plain copy of the `newt.db` file and any `newt.db-journal` or `newt.db-wal` beside it, into the default backup folder (the chosen folder is stored inside the file that can't be read), named `newt-before-restore-…-unreadable.sqlite` (and `…-unreadable.sqlite-journal` or `-wal`). The prepared file keeps the backup's `local_settings` except `device_id`, which gets a new ID unless one can be read from the broken file. Then it is renamed over `newt.db`, after removing `newt.db-journal`, `newt.db-wal` and `newt.db-shm`. The CLI says to close the app first; the app does this only when its own database failed to open, so it holds no connection.
4. **After.** The screen says "Restored. A copy of your previous data is in <path>." with a **Go to Accounts** link. The app stays on Settings so the message and the path stay visible; every other screen reads the database again each time it is opened, so none shows stale data.

What restore gives back: every row of every table except `local_settings`, exactly as it was in the backup, IDs and soft deleted rows included, and the backup's change log. Nothing is logged for the restore itself: it replaces the database's contents wholesale rather than writing records, and the restored log is the true history of the restored data. Changes made after a restore carry on from it; the change log's clock always moves forward from the newest entry it holds or the current time, whichever is later (spec 004).

### Export to JSON

**Export to JSON…** opens the save dialog with `NeWT export 2026-12-20.json`. The file is UTF-8, pretty printed with two-space indents:

```json
{
  "format": "newt-export",
  "format_version": 4,
  "schema_version": 2,
  "exported_at": "2026-12-20T14:30:00Z",
  "account_types": [ { "id": "0193…", "name": "Cash", "category": "asset", "default_part_kind": "cash", "sort_order": 0 } ],
  "tax_treatments": [ … ],
  "account_groups": [ … ],
  "accounts": [ { "id": "0193…", "name": "Everyday Chequing", "institution": "Example Bank", "currency": "CAD", "default_ownership": "1", … } ],
  "checkins": [ … ],
  "entries": [ … ],
  "asset_classes": [ … ],
  "securities": [ { "id": "0193…", "kind": "cash_like", "name": "Cash (CAD)", "currency": "CAD", "general": 1, … } ],
  "entry_holdings": [ { "id": "0193…", "entry_id": "0193…", "security_id": "0193…", "value": "1000", "quantity": null } ],
  "fx_rates": [ … ],
  "annotations": [ … ],
  "settings": [ { "key": "…", "value": "…" } ]
}
```

- One key per table, in the order above, each an array of objects whose keys are the table's columns as stored, in column order. Values are as stored: text stays text (so amounts, rates and ownership are strings, never numbers), integers are numbers, and empty columns are `null`.
- Live rows only: rows with `deleted_at` set are left out, and the `deleted_at` column is omitted. The `changes` and `local_settings` tables are left out. (A backup file is the complete record; an export is what the data says now.)
- Rows are ordered by `id` (UUIDv7, so in the order they were created), `settings` by `key`.
- `exported_at` is UTC, RFC 3339, to the second.

### Export to CSV

**Export to CSV…** opens the folder picker. The core creates a folder `NeWT export 2026-12-20` inside the chosen one (adding ` (2)`, ` (3)` and so on if the name is taken) and writes:

- Format 2 has no `entry_parts` ([spec 027](027-holdings-only-balances.md)): balances are in `entry_holdings` and `securities`. `balances.csv` keeps its columns, with each entry's holdings added up by kind and currency.
- Format 3 adds `goal_buckets` and the `bucket_id` of accounts and securities; format 4 adds `goal_years` and `goal_amounts` ([spec 029](029-goals.md)); format 13 adds `goal_years.notes` ([spec 037](037-milestones-from-allocation.md)).
- One file per table with the same tables, columns, rows and order as the JSON export: `account_types.csv`, `tax_treatments.csv`, `account_groups.csv`, `goal_buckets.csv`, `goal_years.csv`, `goal_amounts.csv`, `accounts.csv`, `checkins.csv`, `entries.csv`, `asset_classes.csv`, `securities.csv`, `entry_holdings.csv`, `allocation_targets.csv`, `allocation_target_lines.csv`, `fx_rates.csv`, `annotations.csv`, `settings.csv`. A header row names the columns; an empty column is an empty cell.
- `balances.csv`: one row per live entry part, for use in a spreadsheet, with the columns `date, account, institution, type, tax_treatment, kind, currency, amount, ownership`. Names replace IDs; amounts are exact decimal strings as stored. Ordered by date, then account name, then kind, then currency.

Format: comma separated, a header row, fields quoted only when needed (RFC 4180), line endings `\r\n`, UTF-8 with a byte order mark at the start of each file so Excel reads accented names correctly.

If writing any file fails, the export folder is removed and the error is shown; a partial export is never left behind.

### Settings screen

A new route `/settings`, opened by a gear labelled **Settings** at the bottom of the sidebar, beside the CAD / USD switch ([spec 032](032-display-currency.md)). The screen ends with the app's version line ("NeWT 1.2.3", left out if the core does not answer). For now it has one section, **Backup and export**:

- **Backup folder:** the path, "(default)" when it is the default, **Change folder…** and, when a folder is chosen, **Use default**.
- **Daily backup:** "Last backup: 20 Dec 2026, 9:30" from `backup_last_ok`, or "No backup yet". When `backup_last_error` is set, a red line "The last daily backup failed: <message>".
- **Back up now…**, **Restore from backup…**
- **Export:** **Export to JSON…**, **Export to CSV…**

Each button shows its outcome (the path written, or the error) below the buttons. Buttons are disabled while their own request runs. The restore summary and confirmation appear in place on the screen, not in a separate window.

The UI only collects paths from the system dialogs and calls the commands; every rule above (names, checks, pruning, formats) is in the core.

### Core API

A new module `newt_core::backup` (files: `backup.rs`, `export.rs`) and a `screens::settings` module for the screen. Main functions:

- `backup::write_backup(db: &Db, path: &Path) -> Result<()>`
- `backup::backup_folder(db: &Db) -> Result<PathBuf>`, `backup::set_backup_folder(db: &mut Db, folder: Option<&Path>) -> Result<()>`
- `backup::run_daily(db: &mut Db, today: NaiveDate, now: NaiveDateTime) -> Result<DailyOutcome>` (`Written(path)`, `AlreadyDone`, with pruning and the status settings)
- `backup::prune(folder: &Path, keep: usize) -> Result<Vec<PathBuf>>`
- `backup::inspect(path: &Path) -> Result<BackupSummary>`
- `backup::restore(db: &mut Db, backup: &Path, now: NaiveDateTime) -> Result<RestoreReport>`: restores into the open database.
- `backup::restore_unopenable(db_path: &Path, backup: &Path, now: NaiveDateTime) -> Result<RestoreReport>`: for a database that can't be opened; requires that no `Db` is open on it.
- `export::write_json(db: &Db, path: &Path, now: DateTime<Utc>) -> Result<()>`, `export::write_csv(db: &Db, parent: &Path, today: NaiveDate) -> Result<PathBuf>`

`Db` remembers the path it was opened from (`Db::path() -> Option<&Path>`, `None` in memory), so the shell and CLI don't pass it around separately.

### CLI

All take `--db <path>` like the other commands:

- `newt-cli backup <file>`: writes a backup to `<file>`.
- `newt-cli restore <file>`: prints the summary, asks "Replace all data in <db> with this backup? [y/N]" (or `--yes` to skip the question), then restores, printing where the safety copy went.
- `newt-cli export json <file>`, `newt-cli export csv <folder>`: as the app does.
- `newt-cli backup --daily`: runs the daily backup once (writes today's if missing, prunes), for testing and for scheduling outside the app.

### Shell

- Adds `tauri-plugin-dialog` for the folder, save and open pickers, with permissions `dialog:allow-open` and `dialog:allow-save` in `capabilities/default.json`.
- Commands, each a thin call into `newt_core::screens::settings`: `settings_screen`, `set_backup_folder`, `back_up_now`, `inspect_backup`, `restore_backup`, `export_json`, `export_csv`. `restore_backup` calls `backup::restore` on the open database; when the database failed to open, it calls `restore_unopenable` instead and then opens the database again.
- Starts the daily backup thread in `setup`.

## Acceptance criteria

- [x] A backup of a made-up database, restored into a fresh data folder, gives back every row of every table except `local_settings`, compared column by column, IDs and soft deleted rows included, and the change log (core test).
- [x] Restore keeps the current `local_settings` (device ID and backup folder) and writes a safety copy that itself restores to the data as it was before (core test).
- [x] A backup made at schema version 1 restores and is migrated to the current version (core test).
- [x] Restore refuses, changing nothing, a file that isn't SQLite, a SQLite file that isn't a NeWT database, a damaged file, and a backup with a newer schema version, each with its own message (core tests).
- [x] A restore that fails after the safety copy (for example the backup can't be migrated) leaves the current data exactly as it was and no temporary file behind (core test).
- [x] Restore works while a second connection has `newt.db` open, and that connection then reads the restored data (core test).
- [x] A database file that can't be opened is restored from a backup, with a raw safety copy of the broken file in the default folder (core test).
- [x] The daily backup is written once per day: a second run the same day writes nothing; the next day writes a new one (core test with given dates).
- [x] Pruning keeps the 30 newest daily backups and the earliest of each older month, and never deletes any other file in the folder (core test with made-up file names).
- [x] A failed daily backup (folder not writable) records `backup_last_error`; the next success clears it (core test).
- [x] Setting a folder that doesn't exist or can't be written is refused on the folder field (core test).
- [x] The JSON and CSV exports of a made-up database match known expected files, after replacing each ID with a stable label (core tests).
- [x] Amounts in both exports are strings exactly as stored; nothing in export goes through a float (core test with an amount such as `0.10`).
- [x] CLI tests for `backup`, `restore --yes`, `export json` and `export csv`.
- [x] Settings screen component tests: shows the folder and last backup or error, Back up now shows the written path, Restore shows the summary and only restores after Restore is pressed, exports show their outcome; system dialogs and commands are faked. A Playwright flow restores a backup through the preview.
- [x] `cargo fmt`, `cargo clippy -- -D warnings`, `cargo test`, `npm run check` and `npm run test` pass.
- [x] Docs updated (REQUIREMENTS, ARCHITECTURE, NEXT_STEPS, specs index; no new decision or backlog item came up).
- [ ] Manual check (milestone 3): pick a backup folder, see the daily backup appear, Back up now, add an entry, restore the earlier backup and see the entry gone and the safety copy in the folder, then restore the safety copy and see it back. Export to CSV and open `balances.csv` in a spreadsheet.

## Open questions

None left. Answered by the owner on 2026-12-20, and recorded in [DECISIONS.md](../DECISIONS.md):

1. **What is the backup file?** A copy of the SQLite database, as designed above. It is exact by construction (every table, ID, soft deleted row and the change log), it is the same kind of file as the daily backups so either can be restored, and older backups are upgraded by the normal migrations. The alternative, a JSON file restored by rebuilding every table, would need code for every table, could drift from the schema, and would lose or have to rebuild the change log. JSON and CSV stay available as exports for reading.
2. **Does restore replace or merge?** Replace, after writing a safety copy of the current data. Replace is simple and predictable, and the safety copy makes it reversible. Merging would need rules for records changed in both places, which is the problem sync will solve later with the change log.

Decided while writing the spec, within existing decisions: the folder setting is per device and defaults to `backups` beside `newt.db`; one daily backup per day the app runs, keeping the 30 newest and the earliest of each older month; exports hold live rows only; CSV files carry a byte order mark for Excel.

## Lesson

Files and safety: why a backup is written to a temporary name, flushed and then renamed, what `VACUUM INTO`, SQLite's online backup API and its write-ahead log are, why restore replaces the data wholesale instead of writing records, and how a device-only table keeps two computers apart. Also how a desktop app uses system dialogs (Tauri plugins and permissions) and runs work on a background thread.

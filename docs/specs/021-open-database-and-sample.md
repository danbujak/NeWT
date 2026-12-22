# 021: Open database, new database and the sample data

Status: Done (its sample special cases are replaced by [025](025-databases-as-documents.md))
Phase: 2
Depends on: [001 data model](001-data-model.md), [008 backup and export](008-backup-and-export.md), [007 accounts screens](007-accounts-screens.md)
Last updated: 2026-12-21

> **Replaced by [spec 025](025-databases-as-documents.md):** `newt.db` is no longer special, there is no sample flag, banner, reset or "back to my data", and the sample is built by Load Sample at a file the user chooses. What stays from this spec: Open and New, the checks that refuse a file that isn't a NeWT database or that already exists, and the one-file-at-a-time rule. The sections below describe the earlier behaviour.

## Goal

Let the user choose which database file NeWT works on, like a document app: open a file, make a new one, or open a built-in sample of made-up data. This makes it safe to try new features: the sample can be changed and thrown away without any chance of touching the user's own data.

## Background

NeWT keeps everything in one SQLite file, `newt.db`, in the operating system's app-data folder ([ARCHITECTURE.md](../ARCHITECTURE.md)). Before this spec the app always opened that file. A backup ([spec 008](008-backup-and-export.md)) is a copy of the same kind of file.

## Scope

In:
- Settings gets a **Database** card: the open file, **Open database…**, **New database…**, **Open the sample data**, **Reset the sample data** (sample only) and **Back to my data**.
- One database is open at a time. NeWT's own file (`newt.db`) is closed while another file is open, so nothing can write to it.
- The last file opened is remembered and opened again at the next start.
- A banner on every screen whenever the open file is not NeWT's own.
- The sample database: made-up accounts, two years of month-end check-ins, holdings and one set of targets.

Out (and where it goes instead):
- Saving a copy under another name: **Back up now** in Settings already does it ([spec 008](008-backup-and-export.md)).
- A list of recent files, or several databases open at once. Not needed yet.
- Choosing where the sample lives, or several samples.

## Design

### Which file is open

The shell keeps the open file's path and whether it is a sample next to the open connection, both changed together while the connection is locked. NeWT's own file is the default: `newt.db` in the app-data folder.

The path of the last non-default file is written to `last-database.txt` beside `newt.db` (a plain text file, not part of any database). Going back to NeWT's own file deletes it. At start, if the file names a database that opens, it is used; if it can't be opened (moved, deleted, damaged) NeWT opens its own data, says why on the Settings Database card, and forgets the entry.

### Opening and creating (`newt_core::files`)

- `open_existing(path)`: the file must exist and be a sound NeWT database from this version or older. It is checked read-only first (the same check restore uses), so a file that isn't a NeWT database, such as a text file or another program's SQLite file, is refused and not changed. An older NeWT file is brought up to date when opened, like `newt.db`.
- `create_new(path)`: refuses a file that already exists and a folder that doesn't; otherwise makes an empty database with the starting lists.
- The new file is opened before the old one is closed, so a failure changes nothing.
- Opening a file that turns out to be NeWT's own `newt.db` counts as being on NeWT's own data.

### The sample (`newt_core::sample`)

- The sample file is `sample/newt-sample.db` in the app-data folder. **Open the sample data** opens it, making it the first time.
- A database is a sample when it carries the setting `sample_data = true`, written when it is built. The setting travels with the file, so opening the sample file by hand still shows the sample banner.
- Contents, dated relative to today so the dashboard looks current: Chequing, Savings, TFSA, RRSP, a US-dollar brokerage account, 12 Main St. with its mortgage in a group, and a Visa; 24 month-end check-ins ending at the last month end; USD to CAD rates for each; holdings (funds, an ETF and cash) on the TFSA, RRSP and brokerage entries; one dated set of targets; a note. Everything is written through the normal write path, so the change log is filled like any database. No real names or amounts.
- **Reset the sample data** deletes the sample file and builds it again. It works only while the sample is open, and `create_at` refuses to replace any file that isn't a sample, so it can't delete anything else.

### Safety rules

- While the sample is open: Back up now, Restore, and the automatic daily backup are off, and Settings hides the backup card. The backup folder is for real data.
- The daily backup runs only while NeWT's own file is open. Another file can be backed up by hand with Back up now.
- Opening or making a file never changes NeWT's own `newt.db`. While another file is open, Back up now and the exports refuse a target that is `newt.db` or a file beside it.
- NeWT's own file is never treated as the sample, even if a restored backup carried the sample marker into it; Reset only ever rebuilds `sample/newt-sample.db`.
- Opening a file brings an older NeWT file up to date in place, as it does for `newt.db`, so open a copy of a backup rather than the backup itself if it must stay untouched.

### Screens

- **Banner** (every screen, sticky at the top): amber, "SAMPLE DATA. These are made-up numbers. Your own data is not open." for the sample; blue, "Another database is open: `Family.db`. Your own data is not open." for any other file; a **Back to my data** button. Nothing is shown for NeWT's own data.
- **Settings > Database card** as listed in Scope. After any switch the app starts over on the dashboard, so no screen shows the previous file's numbers. Dialogs only pick paths; every check is in the core.

### Commands

`database_info`, `open_database_file(path)`, `new_database_file(path)`, `open_sample_database`, `reset_sample_database`, `use_own_database`.

## Acceptance criteria

- [x] The sample fills the dashboard, accounts with holdings, allocation targets and snapshots; every write is in the change log (`tests/sample.rs`).
- [x] Opening or writing in the sample or another file leaves `newt.db` byte for byte unchanged (shell tests).
- [x] Resetting rebuilds the sample; reset is refused on a database that isn't a sample, and `create_at` leaves any other file alone (tests).
- [x] A file that isn't a NeWT database is refused and left unchanged; a new file never replaces an existing one (`tests/files.rs`).
- [x] The last file is opened again at start; a missing one falls back to NeWT's own data with a notice.
- [x] Backups, restore and the daily backup are off in the sample.
- [x] The banner shows for the sample and for another file, never for NeWT's own data; Back to my data works (component and flow tests).
- [x] `cargo fmt`, `cargo clippy -- -D warnings`, `cargo test`, `npm run check`, `npm run test`, `npm run test:e2e` pass.

## Manual check

1. `cd app && npm run tauri dev`. Open Settings. The Database card says "Your own data".
2. Press **Open the sample data**. The dashboard shows an amber SAMPLE DATA banner and a chart. Change something (add an account).
3. Settings > **Reset the sample data**. Your change is gone.
4. **Back to my data**. The banner disappears and your own numbers are back, unchanged.
5. **New database…**, name it, and see the blue banner and an empty app. **Back to my data**.
6. Quit while the sample is open, start again: the sample (and its banner) is open; go back.

## Open questions

None.

## Lesson

None for now (lessons are paused).

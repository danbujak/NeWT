# 025: Databases as documents

Status: Done
Phase: 2
Depends on: [021 open database and sample](021-open-database-and-sample.md), [008 backup and export](008-backup-and-export.md), [001 data model](001-data-model.md)
Last updated: 2026-12-23

## Goal

Make NeWT behave like a document app. Any database can be opened, closed, saved under a new file name and renamed; each has a name that is shown whenever it is open; recently opened databases are one click away; and the sample is just a database you create with a **Load Sample** button. Nothing treats the sample, or NeWT's own file, as a special case.

## Background

[Spec 021](021-open-database-and-sample.md) added Open and New database but kept two special cases: NeWT's own `newt.db` (the default; other files show a blue banner) and the sample (an amber banner, a `sample_data` setting, Reset, and backups switched off). The banner exists so test data is not mistaken for real data; a visible database name does that job without special rules. This spec merges backlog items 37 (save as), 39 (databases as ordinary documents) and 42 (recent list).

## Scope

In:
- A **name** stored in each database, shown on every screen and in the window title, and renamable.
- **Close** (back to a start screen), **Open**, **New**, **Load Sample**, **Save as**, **Rename**.
- A **recent databases** list per device.
- Removing the sample special cases from specs 021 and 008.

Out:
- Several databases open at once.
- "Save" as a separate step: SQLite saves every change as it is made, so only Save as exists.
- Moving a database between computers, and the shared backup folder ([backlog 22](../BACKLOG.md)).

## Design

### Name

- The name is the synced setting `database_name` (set with `set_setting`, so it is logged and travels with the file). When it is not set, the screens show the file name without its extension.
- Shown in the sidebar header (replacing the banner position) and the window title (`Family plan - NeWT`). Renaming is on **Settings > Database**: the name field saves on its own button; blank clears it back to the file name. Names are trimmed and limited to 80 characters.
- No banner of any kind. The previous banner, the sample flag and its tests are removed.

### Which database is open

- NeWT opens the most recent entry of the recent list at start. If that file can't be opened (moved, deleted, damaged) it says why on the start screen and does not open another one.
- An existing install has `newt.db` and may have `last-database.txt`. At the first start of the new version the recent list is seeded from `last-database.txt` if it exists, otherwise from `newt.db`, so existing users see their data exactly as before. `last-database.txt` is deleted after the seed. A fresh install (no `newt.db`, no recent list) shows the start screen.
- NeWT no longer creates `newt.db` on first run. **New database** and **Load Sample** ask for a file name and folder (default folder: the app-data folder's `databases` subfolder), and nothing is created until the user chooses.
- `newt.db` keeps working as an ordinary file. Its special treatment (the closed-while-another-is-open rule, "Back to my data", the own-file checks) is removed: only one file is ever open, and every open file is held by exactly one connection.

### Close and the start screen

**Quit.** While a database is open, a power icon at the bottom of the sidebar, to the right of the Settings gear, quits NeWT. It always asks first: a dialog in the middle of the window, with the rest of the window dimmed and blocked, shows "Quit NeWT?" with **Quit** and **Cancel** (Cancel has the focus, and Escape also cancels). When something typed would be lost, it shows "Unsaved changes will be lost." with **Quit anyway** instead. That covers an amount not accepted on the Accounts list; an open entry form, account form, Set targets editor, bucket editor, retirement sources editor, baseline series form or plan form or note; an edit of goals, a retirement level, a snapshot, group, list row, class or security; a refused Projection or desired income field; or text typed but not saved in Sort holdings, an add form or the database name. Quitting with the button keeps the database recorded as open. The start screen has no sidebar and so no Quit button.

**Close database** (Settings > Database, and the File-style link in the sidebar header) closes the connection and shows the **start screen** at `/`: the recent list, **Open database…**, **New database…** and **Load Sample**. With no database open every other route redirects to the start screen and every data command returns "no database is open". Quitting while a database is open reopens it at the next start; quitting after Close starts on the start screen (Close removes nothing from the recent list; it records "none open").

### Save as

**Save as…** (Settings > Database) picks a new file name. It refuses an existing file and a folder that doesn't exist, makes a consistent copy of the open database with SQLite's online backup (the same call backups use, so a copy made while the app is running is sound), opens the copy and closes the original. The original is not changed. The copy keeps the name setting. Device-only settings are copied except the last-backup status, which describes the original; the device ID stays (it is this computer's). A target with a leftover `-wal`, `-shm` or `-journal` file beside it is refused too, so old data isn't replayed into the copy.

### Load Sample

**Load Sample** picks a new file name (default `Sample.db`) and builds the sample there with `newt_core::sample` (made-up data, dated relative to today so the dashboard looks current), names it "Sample", and opens it like any other database. It refuses an existing file. The sample is generated by code rather than shipped as a binary file, because its dates are relative to today and `.gitignore` blocks database files. The `sample_data` setting is no longer written; files that carry it are ordinary databases, and the setting is ignored. **Reset the sample data** is removed: to start over, create another sample or restore a backup.

The sample is built once: a sample file made by an older version keeps what it was built with, so load a new one to see newer features. Its contents (all made up; dates count back from the day it is built):

- **History:** 120 month-end check-ins (ten years), each with a USD to CAD rate. Markets have a few bad years, so charts go down as well as up.
- **Accounts:** chequing, savings, TFSA, RRSP, a US-dollar brokerage, a crypto account, a car and its loan, 12 Main St. with its mortgage in a group, and a credit card. Accounts appear as the story goes (car, home, brokerage, crypto); an old savings account and the car loan are closed. Invested accounts hold made-up funds; the home and car have a cost basis. A few dated notes mark the changes.
- **Allocation:** one set of targets from the first month and another from the sixth year.
- **Goals:** eight buckets, with the world fund and the card left unsorted so sorting can be tried; targets for the five finished years (some buckets and years met, some missed, actuals worked out from the snapshots), this year and next by bucket, two later years as totals, and net rental income figures.
- **Projection:** every field, an original plan from the first year end, and one series, "Baseline".
- **Retirement:** four levels, four sources and a home.

### Recent databases

- Stored per device, outside every database, in `recent-databases.json` in the app-data folder (paths belong to the computer): a list of `{path, name}` newest first, at most 10, plus whether a database was open at quit.
- Opening, creating, Load Sample and Save as add the file to the top (a repeated path moves up); renaming updates the stored name.
- Shown on the start screen and as a **Recent** list on Settings > Database under the Open button. A file that no longer exists is shown greyed as "not found" and can't be opened; every entry has a **Remove** button. Entries beyond 10 drop off the end. The sample appears like any other file.

### Backups and exports

Spec 008's rules that depend on the sample or on `newt.db` are replaced:
- Back up now, Restore, the exports and the daily backup work on whichever database is open, with no sample exception. The daily backup name carries the database's file name and eight hex digits worked out from its full path (`Family-3fa9c1d2-daily-2026-12-22.sqlite`), so databases sharing the backup folder never overwrite each other, even with the same file name, and the daily "already backed up today" check and pruning look at that name only. Manual backups are suggested as `Family backup 2026-12-22.sqlite`.
- Restore still replaces the open database's data after a safety copy (spec 008). Backups, exports and Save as refuse a target that is the open file or one of its SQLite side files.

### While NeWT is busy

Work that can take more than a moment says so, and the window keeps responding.

- **What runs off the window's thread:** opening the last database at start; open, new, Load Sample and Save as; back up, checking a backup, restore and the exports. Updating an older database ([027](027-holdings-only-balances.md)) happens as part of opening or restoring.
- **What the screen shows:** a message over a dimmed window, which takes no clicks or keys until the work ends. It becomes visible only after 0.4 seconds, so quick work doesn't flash it.

| Work | Message |
| --- | --- |
| Start, or opening a database | "Opening your database…" |
| The same, when the database has to be updated first | "Updating your database. This happens once." |
| New database, Load Sample, Save as | "Creating your database…", "Loading the sample data…", "Saving a copy…" |
| Back up, checking a backup, restore, export | "Backing up…", "Checking the backup…", "Restoring your backup…", "Exporting…" |

- **Closing NeWT during work** is safe: every change to a database is one transaction, so a conversion or restore that is cut off leaves the data as it was. The conversion runs again next time; a restore has to be started again. A file being newly written (a new database, a copy, an export) may be left incomplete; the original data is never affected.
- The daily backup copies in the background through its own connection to the file, without a message, and nothing on screen waits for it. A restore waits for it to finish.

### Commands

`recent_databases`, `open_database_file(path)`, `new_database_file(path)`, `load_sample_database(path)`, `save_database_as(path)`, `close_database`, `rename_database(name)`, `remove_recent_database(path)`; `database_info` returns the path, name and notice. `startup_message` and `database_opening_message(path)` give the words for the start and for opening. `open_sample_database`, `reset_sample_database` and `use_own_database` are removed. Dialogs only pick paths; every check is in the core.

## Acceptance criteria

- [x] Name: set, shown, cleared back to the file name, trimmed and limited; logged as a normal write; shown in the sidebar and window title; no banner exists (core and component tests).
- [x] Close shows the start screen; data routes redirect there; data commands refuse with a clear message; reopening works.
- [x] Save as makes a consistent copy that opens, leaves the original unchanged, refuses an existing file or missing folder, and does not copy the last-backup status (core tests).
- [x] Load Sample builds a database at the chosen file, named "Sample", opened like any other, with no sample flag or special rule; it refuses an existing file; a file still carrying `sample_data` behaves as an ordinary database.
- [x] Recent list: newest first, moved to top on reopen, at most 10, missing files greyed and removable, seeded once from `last-database.txt` or `newt.db`, last-open state restored at start; an unreadable last file shows a notice on the start screen.
- [x] Backup, restore, export and daily backup work in any open database; the daily backup name carries the file name and a short path key; two databases don't overwrite each other's backups.
- [x] Specs 008 and 021 and their tests are updated (sample-only rules, Reset, banner removed).
- [x] `cargo fmt`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`, `npm run check`, `npm run test` and `npm run test:e2e` pass.
- [x] Docs updated (ARCHITECTURE data location, REQUIREMENTS, BACKLOG, specs README).
- [x] Quit: the button always asks, and warns when something typed would be lost (component tests).
- [x] Busy message: the start and each slow action show their message and block the screen (component and UI tests); a conversion killed part way leaves the data unchanged and converts at the next open (core test).

## Manual check

While NeWT is busy: **Load Sample** on a slow computer shows "Loading the sample data…", and the window can still be moved while it shows.

1. `cd app && npm run tauri dev`. Your own data opens as before, with its file name shown in the header.
2. Settings > Database: rename it, and see the name in the header and window title.
3. **Save as…** under a new name: the copy opens; reopen the original from **Recent**; its data is unchanged.
4. **Close database**: the start screen lists both.
5. **Load Sample** to a new file: it opens like any database, with no banner. Change something, then open your own database from Recent.
6. Quit with the sample open and restart: the sample reopens.
7. Press the power icon at the bottom of the sidebar: NeWT asks, then closes, and reopens the same database. Type an amount on the Accounts list first: it warns that it will be lost.


## Open questions

None. Choices made and logged in [DECISIONS.md](../DECISIONS.md): Close returns to a start screen; no automatic `newt.db`; the sample is generated by code at a chosen file; Save as switches to the copy; the recent list is stored outside the databases; backups are named after the database.

## Lesson

None for now (lessons are paused).

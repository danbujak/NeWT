# 004: Core types and storage

Status: Done
Phase: 1
Depends on: [001 data model](001-data-model.md), [003 repository scaffold](003-repo-scaffold.md), [PHASE_1_PLAN.md](../PHASE_1_PLAN.md)
Last updated: 2026-12-20

## Goal

Build the foundation every other spec stands on: the domain types from spec 001 in `newt-core`, the SQLite database with every table, one write path that saves each record together with its change-log row, and create, read, update and delete for every record with all of spec 001's validation rules. After this, the calculations (005), the import (006) and the screens (007 onwards) only call these functions.

## Background

- What is stored and the rules: [spec 001](001-data-model.md). This spec doesn't repeat its tables; it says how they are built and the choices spec 001 left to it.
- Where this code sits: `crates/newt-core`, see [ARCHITECTURE.md](../ARCHITECTURE.md).
- Hard rules that shape it (AGENTS.md): money is `Decimal`, never a float; every write is logged; IDs are UUIDv7; no `unwrap()` outside tests; errors with `thiserror`.

## Scope

In:
- `Currency`, `Money`, `Ownership`, one ID type per table, the enums (`Category`, `PartKind`, `FxSource`, `TaxClass`, `ChangeOp`) and a struct per record.
- Migration runner and migration `0001_initial.sql` creating every table in spec 001.
- The write path: one transaction per `Db::write` call, each row written with its `changes` row.
- Create, read, update and delete for account types, tax treatments, groups, accounts, check-ins, entries with parts, FX rates, annotations, settings and local settings.
- The starting account types and tax treatments in a new database.
- Tests for every rule, the change log, and a check that no floating point is used anywhere.

Out (and where it goes instead):
- Net worth, rollups and growth metrics: spec 005.
- `newt-cli import` and the CLI's database commands: spec 006.
- Tauri commands and screens: spec 007. The app doesn't open a database yet.
- Where the app keeps `newt.db` on disk (Tauri's app-data folder): spec 007, which first opens it. `Db::open` takes any path.
- Sync, merging changes from other devices, trimming the change log: the future sync spec.

## Design

### Crates

`newt-core` adds `rusqlite` (with SQLite bundled), `rust_decimal`, `uuid` (v7), `chrono` (dates and timestamps), `thiserror` and `serde_json` (change-log values). Tests add `tempfile` for real database files.

### Modules

| Module | Holds |
| --- | --- |
| `money` | `Currency` (validated against the ISO 4217 list), `Money` (a `Decimal` plus a `Currency`), `Ownership` (more than 0, at most 1) |
| `ids` | `AccountId`, `EntryId` and one more per table: UUIDv7, stored as 36-character text |
| `model` | The enums and one struct per record, mirroring spec 001's tables |
| `db` | `Db` (open, migrate, `write`), `Writer` (the logged write path), the hybrid logical clock |
| `store` | The validated writes on `Writer`, and the reads in the `Queries` trait |
| `seed` | The starting account types and tax treatments |
| `error` | `Error`, the one error type the core returns |

### Types that can't hold invalid values

`Currency::new`, `Ownership::new` and the ID parsers check their input and return an error, so a value of these types that exists is always valid. `Money` has `checked_add` and `checked_sub`, which return `Error::CurrencyMismatch` for two currencies. The `+` and `-` operators exist for code that already knows both sides share a currency; mixing currencies with them panics, because that is a bug, not bad input.

### Database file

- `Db::open(path)` opens or creates the file; `Db::open_in_memory()` is for tests.
- Every connection turns on foreign keys and uses SQLite's rollback journal (`journal_mode=DELETE`); a database still in write-ahead log mode is switched when opened. Not the write-ahead log: on macOS and Linux a process loses all its locks on a file when anything in it, such as a file dialog, closes that file, and another program would then remove the log from under NeWT and lose later saves.
- A write takes the write lock when its transaction starts, so two writers queue instead of one failing part way. Its commit waits for readers (up to 5 seconds), so anything that copies the database reads it quickly.
- Known limits: if the locks are dropped in the middle of a write and another program opens the file in that same moment, it can damage the file; and a `newt-cli` built before this change must not be used on a database the app has open, because it switches the file back to the write-ahead log.
- Before an existing file is checked for opening, a `-journal` left by a crash is rolled back, which puts the file back as it was before the unfinished save.
- All tables are SQLite `STRICT` tables, so a column declared `TEXT` can't silently hold a number.
- Unique rules apply to live rows only, as partial unique indexes (`WHERE deleted_at IS NULL`): live account type and tax treatment names, one entry per account and date, one part per entry, kind and currency, one FX rate per date and pair.
- `changes` has triggers that abort any `UPDATE` or `DELETE`, so the log is append-only even outside NeWT's code.

### Migrations

- `schema_migrations (version, applied_at)` records each migration that has run.
- Migrations are SQL files in `crates/newt-core/migrations/`, numbered `NNNN_name.sql`, listed in order in `db.rs` and compiled into the binary.
- On open, every migration newer than the file's version runs, each in its own transaction with its `schema_migrations` row.
- A file whose version is newer than the code knows is refused with `Error::SchemaTooNew`, rather than risk writing to a shape the code doesn't understand.
- A migration is never edited once it has shipped; a change is a new numbered file. With only migration 1 so far, "a database from the previous version" is an empty file; the reopen test checks that opening an up-to-date file changes nothing.

### Device ID

On first open, a UUIDv7 is generated and stored in `local_settings` as `device_id`. It never changes (setting or removing it is rejected) and is written into each `changes` row.

### The write path

`db.write(|w| { ... })` runs the closure in one transaction. If the closure returns `Ok`, everything it wrote is committed together; if it returns `Err`, the transaction is rolled back and nothing is saved. Callers that save several things at once (a check-in and its entries, an import) do it in one `write` call.

Inside, `Writer` has three low-level operations that every validated write uses, and nothing else writes to synced tables:

| Operation | Writes | `changes` row |
| --- | --- | --- |
| insert | the row, after checking its ID has never been used in that table, even by a deleted row (otherwise `Error::Invalid` on `id`) | `op = insert`, `old_values = NULL`, `new_values` = every column except `id` |
| update | only the columns whose value changed | `op = update`, `old_values` and `new_values` = only the changed columns. If nothing changed, nothing is written and no change is logged |
| soft delete | `deleted_at` = now, on a live row | `op = delete`, `old_values = {"deleted_at": null}`, `new_values = {"deleted_at": "<timestamp>"}` |

So each row written produces exactly one `changes` row. Saving an entry with two parts writes three rows and three changes. Values in the JSON are strings for text and decimals (`"48000.00"`), numbers for `sort_order`, and `null` for empty. Amounts and book values that are zero are stored as `0`, never `-0`, so negating a zero balance doesn't count as a change.

`settings` rows are keyed by `key`, which is the `row_id` in their changes. `local_settings` is written directly and never logged.

### Hybrid logical clock

`changes.at` is `<UTC time to the millisecond> <counter, 6 digits> <device id>`, for example `2026-12-20T09:30:00.000Z 000000 0193…`. The counter goes up when two changes happen in the same millisecond, or when the system clock steps back. If it would pass 999999, the time moves on by one millisecond and the counter starts again at 0, so the counter always has six digits and `at` always increases on a device and sorts correctly as text. On open, the clock resumes from the newest `at` in the log. A failed write puts the clock back.

### Writes and their rules

Every write first checks its rules and returns `Error::Invalid { field, message }` without writing anything if one fails. `field` names the input that was wrong, so a screen can show the message beside it. Rules 1 to 9 are spec 001's; the others are choices this spec makes (see "Decisions made here").

| Write | Rules checked |
| --- | --- |
| `create_account_type`, `update_account_type` | name not blank and unique among live types; a type can't change from liability to asset while any of its accounts has a credit limit (rule 6), or from asset to liability while any of its accounts' live entries has a book value |
| `delete_account_type` | no live account uses it |
| `create_tax_treatment`, `update_tax_treatment` | name not blank and unique among live treatments |
| `delete_tax_treatment` | no live account uses it |
| `create_group`, `update_group` | name not blank |
| `delete_group` | no live account is in it |
| `create_account`, `update_account` | name not blank; type, tax treatment and group exist and are live; credit limit only on a liability type (rule 6); number hint is 1 to 4 digits; `closed_on` not before `opened_on`; on update, `closed_on` after the date of every live entry, and the type can't change to a non-asset type while any live entry has a book value |
| `delete_account` | soft deletes the account, its live entries and their parts, and its annotations. Closing (setting `closed_on`) is the normal way to retire an account |
| `create_checkin`, `update_checkin` | none beyond the types |
| `delete_checkin` | no live entry belongs to it (the Snapshots screen, [spec 014](014-snapshots-list.md), unlinks an imported snapshot's entries first, in the same write) |
| `save_entry` | an existing entry can't move to another account; account exists and is live, entry date before `closed_on` (rule 2); check-in exists if set; book value only on asset accounts; at least one part, no two with the same kind and currency (rule 1); ownership valid by type (rule 4); currencies valid by type (rule 5); amounts may be negative (rule 8); one live entry per account and date (rule 3, see below) |
| `delete_entry` | soft deletes the entry and its parts |
| `save_fx_rate` | rate more than 0, currencies differ (rule 7); one live rate per date and pair (see below) |
| `delete_fx_rate` | the rate is live |
| `create_annotation`, `update_annotation` | text not blank; account exists and is live if set |
| `delete_annotation` | the annotation is live |
| `set_setting` | key not blank |
| `set_local_setting`, `delete_local_setting` | key not blank; `device_id` can't be changed or removed |

Every write runs inside the transaction, so rule 9 (all or nothing, with its `changes` row) holds for each of them and for any group of them in one `write` call.

**Saving an entry.** `save_entry(entry)` returns the ID the entry was saved under:
1. If `entry.id` is a live entry, it is updated. Its date may change, unless the account already has another live entry on the new date, which is rejected.
2. Otherwise, if the account already has a live entry on `entry.date`, that entry is updated and its ID returned. This is spec 001's "saving a second one for the same day is an edit of the first".
3. Otherwise the entry is inserted.

When an entry is updated, its parts are matched to the stored ones by kind and currency. A match keeps its ID and only its amount is updated (and logged if it changed); a new kind and currency is inserted; a stored part missing from the new list is soft deleted. So editing one amount in a three-part entry logs one change.

**Saving an FX rate.** `save_fx_rate(rate)` edits the live rate for the same date and pair if there is one (keeping its ID and logging only what changed), so a manual rate replaces a fetched one by editing it, as spec 001 says. Otherwise it inserts.

### Reads

The `Queries` trait is implemented by both `Db` and `Writer`, so code inside a write sees its own transaction's rows. The raw SQLite connection stays private to the core (`Queries` is a sealed trait), so code outside `newt-core` can't write around the logged write path. Reads return live rows only; asking for a deleted or unknown ID returns `Error::NotFound`. Each list has a fixed order:

| Read | Order |
| --- | --- |
| `account_types()`, `tax_treatments()` | `sort_order`, then name |
| `groups()` | name |
| `accounts()` (open and closed) | `sort_order`, then name |
| `checkins()` | date |
| `entries()`, `entries_for_account(id)`, `entries_for_checkin(id)` | date, then account; each entry with its live parts |
| `entry(id)`, `entry_on(account, date)` | |
| `fx_rates()` | date, then pair; `fx_rate_on(date, from, to)` gets one |
| `annotations()` | date |
| `setting(key)`, `local_setting(key)` | |
| `settings()`, `local_settings()` | key |
| `changes()` | `at`, the order the changes happened |

Decimals are parsed strictly, written and read: digits, an optional leading minus and a decimal point only, with no spaces, separators or exponents. A stored value that can't be read back as its type (for example an ownership of `2` written into the file by another program) returns `Error::Corrupt` instead of being used.

### Starting lists

When `Db::open` finds a database that has never been written to (no change in the log and no account type, live or deleted), it writes spec 001's starting account types (Cash, Investment, Property, Vehicle, Other asset, Mortgage, Loan, Line of credit, Credit card) and tax treatments (TFSA, RRSP, Unregistered, 401k, IRA) through the normal write path, in one transaction, so they appear in the change log like any other row. Deciding from the data rather than from whether a migration just ran means a first open that stopped part way still gets the lists next time, while a database whose types were all deleted on purpose doesn't get them back.

### Decisions made here

These fill gaps spec 001 left. None changes what the user sees or what data is stored beyond spec 001.

1. **Deletes that would orphan rows are rejected** (a type, tax treatment or group still used by an account, a check-in still holding entries), rather than cascading. Deleting an account is the exception: it cascades to its entries, parts and annotations, because an account deleted by mistake should take its mistaken history with it.
2. **Closing an account that has entries on or after the closing date is rejected.** Otherwise rule 2 (no entry on or after `closed_on`) would be broken by the close rather than by a new entry.
3. **Book value only on asset accounts**, matching "credit limit only on liabilities": book value only means something for property, vehicles and other assets.
4. **The number hint is 1 to 4 digits**, enforcing spec 001's "last 4 digits only".
5. **An update that changes nothing writes nothing**, so the change log only holds real changes.
6. **The starting lists are written through the logged write path** when a database is created, so a future sync sees them like any other row. Two devices that each create a new database get separate copies of the lists; the sync spec deals with that.
7. **`changes.at` format** as described under "Hybrid logical clock".
8. **An entry can't move to another account**, and **an ID is never reused**, even after its row is soft deleted, so every change-log row points at one record's history.

## Acceptance criteria

- [x] Migration `0001_initial.sql` creates every table in spec 001 with its columns, keys and live-only unique constraints, as `STRICT` tables.
- [x] `Money`, `Currency` and `Ownership` can't be built with invalid values; adding two `Money` values of different currencies is an error.
- [x] One test per rule in spec 001 (1 to 9) shows the bad write is rejected and that no table, including `changes`, gained a row. Same for each rule in the table above.
- [x] Each insert, update and soft delete produces exactly one `changes` row with the right `op`, `old_values` and `new_values`; an update that changes nothing produces none; the log can't be edited or deleted.
- [x] A failure part way through a `write` call saves nothing.
- [x] A new database has the starting lists; reopening a file keeps its data and device ID and doesn't add the lists again; a file from a newer version is refused.
- [x] No `f32`, `f64` or floating-point SQL column anywhere in the workspace, checked by a test (`crates/newt-core/tests/no_floats.rs`) that CI runs.
- [x] `cargo fmt`, `cargo clippy -- -D warnings` and `cargo test` pass.
- [x] Docs updated (DECISIONS, ARCHITECTURE, NEXT_STEPS, specs index).

## Open questions

None. The choices left open by spec 001 are listed under "Decisions made here".

## Lesson

Lessons 3 and 4 in [LEARNING.md](../LEARNING.md):
- Lesson 3, Rust through NeWT's types: `money.rs` (newtypes that can't be invalid, `Result`, `Decimal`), `ids.rs` (a macro that writes one ID type per table), `model.rs` (structs and enums), `error.rs` (`thiserror`).
- Lesson 4, SQLite with `rusqlite`: `migrations/0001_initial.sql`, the migration runner and `Db::write` in `db.rs` (transactions, rollback on error), the change log and the hybrid logical clock.

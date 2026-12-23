# Lesson 4: SQLite, transactions and the change log

Goes with: [spec 004](../specs/004-core-storage.md) (core types and storage), the storage half. Reading time: about 20 minutes. Next: lesson 5 (net worth calculations, spec 005).

## What you'll learn

- What is inside `newt.db`, and how to look at it yourself.
- How the tables are defined, and why money is stored as text.
- How migrations bring an old database file up to date.
- How a transaction makes a save all or nothing, and how `Db::write` uses one.
- Why every write goes through one path that also records a row in the `changes` table.
- Closures and lifetimes, the two new pieces of Rust this code needs.

The files: [`migrations/0001_initial.sql`](../../crates/newt-core/migrations/0001_initial.sql), [`src/db.rs`](../../crates/newt-core/src/db.rs) and [`src/store.rs`](../../crates/newt-core/src/store.rs), plus the tests in [`tests/storage.rs`](../../crates/newt-core/tests/storage.rs).

## 1. What is inside `newt.db`

SQLite keeps a whole database in one ordinary file. Inside, the file is a series of fixed-size **pages** (4096 bytes each by default). Each table and each index is a **B-tree**: a sorted tree of pages, so SQLite can find one row among millions by reading only a handful of pages. You never deal with pages directly. You send SQL, and SQLite reads and writes the pages for you.

The library is compiled into NeWT (the `bundled` feature of the `rusqlite` crate in [`Cargo.toml`](../../crates/newt-core/Cargo.toml)), so there's no database server to install or start.

NeWT uses SQLite's **rollback journal**, set in `Db::from_connection`:

```rust
conn.pragma_update(None, "journal_mode", "DELETE")?;
```

During a save, SQLite first copies the pages it is about to change into a second file, `newt.db-journal`, then changes `newt.db` and deletes the journal. If the app stops part way, the next open uses the journal to undo the half-written save. SQLite also has a **write-ahead log** (WAL) mode, which NeWT used at first. It left it because on macOS and Linux a program loses its locks on a file when anything in it, such as a file dialog, closes that file. Another program could then delete the log while NeWT was still writing to it, and those saves were lost.

The other pragma turns on **foreign keys**:

```rust
conn.pragma_update(None, "foreign_keys", true)?;
```

SQLite only checks `REFERENCES` rules (next section) when this is on, and it's off by default for historical reasons.

## 2. The tables

[`0001_initial.sql`](../../crates/newt-core/migrations/0001_initial.sql) creates every table from spec 001. Here is `entries`:

```sql
CREATE TABLE entries (
    id         TEXT PRIMARY KEY NOT NULL,
    account_id TEXT NOT NULL REFERENCES accounts (id),
    date       TEXT NOT NULL,
    checkin_id TEXT REFERENCES checkins (id),
    ownership  TEXT NOT NULL,
    book_value TEXT,
    notes      TEXT,
    deleted_at TEXT
) STRICT;
CREATE UNIQUE INDEX entries_live_account_date ON entries (account_id, date) WHERE deleted_at IS NULL;
```

Reading it line by line:

- **`id TEXT PRIMARY KEY`**: the UUIDv7 from lesson 3, stored as its 36-character text.
- **`REFERENCES accounts (id)`**: a **foreign key**. SQLite refuses an entry whose `account_id` isn't an existing account.
- **Money as `TEXT`**: `ownership` and `book_value` are text such as `"0.5"` or `"250000.00"`. SQLite's number type for fractions, `REAL`, is a binary float, so storing money there would bring back the rounding problem from lesson 1. Text keeps the exact digits, and the core turns them into `Decimal`.
- **Dates as `TEXT`** in `YYYY-MM-DD` form, which sorts correctly as text.
- **`STRICT`**: by default SQLite lets you put any type of value in any column. A `STRICT` table rejects, for example, a number in a `TEXT` column.
- **The partial unique index**: at most one entry per account per date, but only among rows where `deleted_at IS NULL`. That's how the "one entry per account per date" rule from spec 001 sits alongside soft deletes.

**Soft delete** means a deleted row isn't removed. Its `deleted_at` column is set to the time of deletion, and reads skip it. NeWT does this because sync (later) needs to tell your other devices that something was deleted, which it can't do if the row is gone.

Other tables use **`CHECK`** constraints for fixed lists, for example `category TEXT NOT NULL CHECK (category IN ('asset', 'liability'))`. Those match the `text_enum!` enums in `model.rs`, so the database and the Rust code agree on the allowed values.

At the bottom are two **triggers**: SQL that runs automatically before an `UPDATE` or `DELETE` on `changes` and aborts it. The change log can only grow.

## 3. Migrations

A **migration** is a numbered script that changes the database's structure. When a future spec adds a column, it adds `0002_....sql` instead of editing `0001`. In [`db.rs`](../../crates/newt-core/src/db.rs):

```rust
const MIGRATIONS: &[(i64, &str)] = &[(1, include_str!("../migrations/0001_initial.sql"))];
```

`include_str!` is a macro that reads the SQL file while compiling and puts its text into the program, so the app never has to find the file on disk.

Every time a database opens, `migrate` runs:

1. It makes sure a `schema_migrations` table exists. That table records which migrations have run.
2. It reads the highest version recorded. If the file was written by a newer NeWT than this one, it stops with `Error::SchemaTooNew` rather than risk damaging data it doesn't understand.
3. It runs each migration with a higher number, in order, each inside its own transaction, and records it.

This is why the rule in AGENTS.md says **never edit a migration that has shipped**. Someone's `newt.db` has already run version 1. If you change `0001_initial.sql`, their file won't get the change (version 1 is recorded as done), and a new database would differ from an old one.

A new database also gets the starting account types and tax treatments from [`seed.rs`](../../crates/newt-core/src/seed.rs), written through the normal write path, so they appear in the change log like everything else.

## 4. Transactions and `Db::write`

A **transaction** groups several changes so they're saved together or not at all. `BEGIN` starts one, `COMMIT` saves it, and `ROLLBACK` undoes everything since `BEGIN`. SQLite guarantees this even if the computer loses power halfway: after a restart, the database contains either all of the transaction or none of it.

NeWT never writes outside a transaction. The only way to write is `Db::write`:

```rust
pub fn write<T>(&mut self, f: impl FnOnce(&mut Writer<'_>) -> Result<T>) -> Result<T> {
    let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
    ...
    match f(&mut writer) {
        Ok(value) => match writer.tx.commit() { ... },
        Err(error) => {
            // Dropping the transaction rolls it back.
            drop(writer);
            ...
            Err(error)
        }
    }
}
```

It takes a **closure**, a small unnamed function written inline. Callers use it like this:

```rust
db.write(|w| {
    w.create_checkin(&checkin)?;
    w.save_entry(&entry_1)?;
    w.save_entry(&entry_2)
})?;
```

`|w| { ... }` is the closure; `w` is its argument, the `Writer`. `impl FnOnce(&mut Writer<'_>) -> Result<T>` in the signature means "any closure that takes a `&mut Writer`, returns a `Result`, and is called once".

`write` starts a transaction, runs the closure, and then:

- if the closure returned `Ok`, it commits;
- if it returned `Err`, for example because `save_entry` rejected the second entry, it drops the transaction. `rusqlite`'s `Transaction` rolls back when it's dropped without being committed, so nothing the closure did is saved.

Combined with `?` from lesson 3, this is neat: any failed step returns `Err` straight out of the closure, and the whole save is undone. This is the "update all" guarantee from lesson 1. The test `rule_9_a_failure_part_way_through_saves_nothing` in [`tests/storage.rs`](../../crates/newt-core/tests/storage.rs) proves it: it writes a check-in and a good entry, then a bad one, and checks that every table has exactly as many rows as before.

### Lifetimes: `Writer<'db>`

```rust
pub struct Writer<'db> {
    tx: Transaction<'db>,
    device_id: &'db str,
    clock: &'db Cell<Hlc>,
}
```

`'db` is a **lifetime**: a name for "how long a borrow lasts". The `Writer` holds borrows of things owned by the `Db`, the open transaction and the device ID. Writing `<'db>` tells the compiler "a `Writer` must not outlive the `Db` it borrows from". The compiler then rejects any code that would keep a `Writer` around after its transaction is finished. You'll mostly see lifetimes in types that hold references, and `'_` in signatures where the compiler can work the lifetime out itself.

## 5. One write path, enforced

Every rule in spec 001 is checked in [`store.rs`](../../crates/newt-core/src/store.rs), in methods on `Writer` such as `create_account`, `save_entry` and `delete_entry`. For example, `save_entry` checks that the account exists and isn't closed on that date, that only assets have a book value, and that the entry has at least one part with no two the same, before it writes anything.

Underneath, all of them call three functions in `db.rs`: `insert_row`, `update_row` and `soft_delete_row`. Each one writes the row **and** calls `log`, which inserts a row into `changes`, in the same transaction.

To make sure nobody can write around this path, the raw database connection never leaves the core:

- `Db::conn()` and `Writer::conn()` are `pub(crate)`: visible anywhere inside `newt-core`, invisible outside it.
- Reading is done through the `Queries` trait at the bottom of `store.rs`, implemented by both `Db` and `Writer`. It's built on a private trait (`sealed::Connected`), so code outside the core can call `db.accounts()` but can never get the connection and run its own `INSERT`.

That means the Tauri shell, the CLI and the UI physically can't break the rule "every write is logged". The compiler enforces it.

## 6. The change log

Each row in `changes` records one write:

| Column | Example |
| --- | --- |
| `id` | a UUIDv7 |
| `at` | `2026-12-20T09:30:00.000Z 000000 0192...` |
| `device_id` | the device that made the change |
| `table_name`, `row_id` | which row changed |
| `op` | `insert`, `update` or `delete` |
| `old_values`, `new_values` | JSON of the columns before and after |

Two details are worth knowing.

**Updates log only what changed.** `update_row` compares old and new values column by column and writes only the differences. If nothing changed, it writes nothing at all (the test `an_update_that_changes_nothing_writes_nothing`).

**The `at` column uses a hybrid logical clock.** For sync, changes must be put in the order they happened. A plain timestamp isn't enough: two changes can land in the same millisecond, and a computer's clock can jump backwards when it syncs with a time server. The `Hlc` struct in `db.rs` keeps the last reading. Each new change gets the current time, or, if the clock hasn't moved forward, the same time with the counter increased by one. The text form (time, then a six-digit counter, then the device ID) sorts in the order the changes happened. The test `changes_are_in_order_even_within_one_millisecond` checks it.

The device ID itself is made the first time a database opens and kept in `local_settings`, a table that is never synced or logged.

## 7. How the storage is tested

The tests in [`tests/storage.rs`](../../crates/newt-core/tests/storage.rs) are **integration tests**: they use the core from outside, through its public functions only, the way the app will. Most open a fresh database with `Db::open_in_memory()`, which SQLite keeps entirely in memory, so each test starts clean and leaves no files behind. The few that need a real file use the `tempfile` crate to make a temporary folder that is deleted when the test ends.

Two helpers make the rule tests short:

- `snapshot(db)` counts the rows in every table.
- `assert_rejected(db, field, write)` runs a write that must fail, checks it failed on the expected field, and checks the snapshot didn't change.

So every rule in spec 001 has a test showing both "this is refused" and "nothing was saved".

## Recap

- `newt.db` is one SQLite file: pages, B-trees, and a journal file beside it only during a save.
- Tables are `STRICT`, money and dates are text, foreign keys and `CHECK`s guard values, and a partial unique index works alongside soft delete.
- Numbered migrations run in order on every open, and a shipped migration is never edited.
- `Db::write` runs a closure in a transaction: `Ok` commits, `Err` rolls everything back.
- Every write goes through `Writer`, which logs a `changes` row in the same transaction, and the connection is sealed inside the core so nothing can skip it.
- The change log is append-only, records only what changed, and orders changes with a hybrid logical clock.

## Exercise: look inside a real `newt.db`

macOS comes with the `sqlite3` command-line tool, so you can open the file NeWT writes.

1. From the repository root, have the CLI create a database in a scratch location (not your real data folder):

   ```
   cargo run -p newt-cli -- networth --db /tmp/newt-lesson.db
   ```

   It prints `Net worth on <today>: CAD 0`. The database was created, migrated and filled with the starting lists.

2. Open it: `sqlite3 /tmp/newt-lesson.db`. Then try these (each SQL statement ends with `;`, and dot commands don't need one):

   ```
   .tables
   .schema entries
   SELECT name, category FROM account_types;
   SELECT * FROM schema_migrations;
   SELECT COUNT(*) FROM changes;
   SELECT at, table_name, op, new_values FROM changes LIMIT 3;
   ```

   Before you run the `COUNT`, predict it from [`seed.rs`](../../crates/newt-core/src/seed.rs): one change per starting account type and per starting tax treatment. (The answer here is 14.)

3. Now try to rewrite history:

   ```
   DELETE FROM changes;
   ```

   SQLite refuses with an error ending in `the change log is append-only`. That's the trigger from the migration.

4. Try to sneak a bad value past the schema:

   ```
   INSERT INTO account_types (id, name, category, default_part_kind) VALUES ('x', 'Test', 'maybe', 'cash');
   ```

   The `CHECK` constraint refuses `'maybe'`. Note that this only protects the shape of the data. The rules about meaning (a closed account can't get new entries, for example) live in the core, which is why everything goes through it.

5. Type `.quit`, then delete the file: `rm /tmp/newt-lesson.db`.

# Lesson 12: Backup, restore and export: files you can trust

Goes with: [spec 008](../specs/008-backup-and-export.md) (export, daily backup and restore). Reading time: about 24 minutes. Before this: [lesson 4](04-sqlite-and-the-change-log.md) (SQLite and the change log).

## What you'll learn

- The difference between a backup and an export, and why NeWT has both.
- How to write a file so that a crash or power cut never leaves a broken one behind: temporary name, flush, rename.
- What SQLite's write-ahead log is, and why copying `newt.db` with a plain file copy can lose data.
- How old daily backups are thinned out, and why that code touches nothing it didn't create.
- How restore swaps all of your data at once, with a safety copy first, while another program may have the file open.
- Why a device-only table stays with the computer, not the data.
- How exports keep amounts exact, in a format a spreadsheet reads well.
- How a desktop app asks the system for a file or folder (Tauri plugins and permissions).

## 1. Two kinds of file

Spec 008 adds a Settings screen with five buttons, and the same features in the CLI (`newt-cli backup`, `newt-cli restore`, `newt-cli export`). They make two different kinds of file:

| | Backup | Export |
| --- | --- | --- |
| What it is | A complete copy of the SQLite database | JSON, or a folder of CSV files |
| What's in it | Everything: every table, every ID, deleted rows, the change log | Live records only, as they are now |
| What it's for | Getting your data back, on this computer or a new one | Reading it elsewhere: a spreadsheet, another tool |
| Can NeWT restore it? | Yes | No |

The owner chose the backup format: a copy of the database, not a JSON file rebuilt into tables on restore ([DECISIONS.md](../DECISIONS.md), spec 008's answered questions). A copy is exact by construction: nothing can be forgotten, because nothing is chosen. A JSON restore would need code for every table, could drift from the schema as it changes, and would have to rebuild the change log. And an old backup needs no special handling: opening it runs the normal migrations (lesson 4) and brings it up to date.

The code lives in two new core modules, [`backup.rs`](../../crates/newt-core/src/backup.rs) and [`export.rs`](../../crates/newt-core/src/export.rs), plus [`screens/settings.rs`](../../crates/newt-core/src/screens/settings.rs) for the screen. The Svelte page, [`Settings.svelte`](../../app/src/lib/Settings.svelte), only collects paths and shows results.

## 2. Writing a file safely

Writing a file looks like one step, but it isn't. The program writes bytes; the operating system keeps them in memory for a while (its **page cache**) and puts them on the disk later. If the power goes out in between, or the disk fills up halfway, you get a file with the right name and the wrong contents. For a backup, that's the worst outcome: you'd only find out when you need it.

`write_backup` avoids it with a pattern worth remembering:

```rust
pub fn write_backup(db: &Db, path: &Path) -> Result<()> {
    refuse_database_files(db, path)?;
    let partial = with_suffix(path, ".partial");
    remove_if_present(&partial);
    let result = write_partial(db, &partial).and_then(|()| {
        // Replaces an existing file on macOS and Windows.
        fs::rename(&partial, path).map_err(io_error(path))
    });
    if result.is_err() {
        remove_if_present(&partial);
    }
    result
}
```

1. **Write to a temporary name** beside the target: `NeWT backup 2026-12-20.sqlite.partial`.
2. **Flush it** (`sync_all`, inside `write_partial`): wait until the operating system says the bytes are really on the disk.
3. **Rename** it to the real name. Within one folder, a rename is **atomic**: other programs see either the old file or the new one, never something in between.
4. If anything failed, remove the `.partial` file.

So a file named like a backup is always a complete backup. `.and_then(|()| ...)` runs the rename only if writing succeeded, passing an error straight through otherwise. `refuse_database_files` stops you choosing `newt.db` itself (or its `-wal` file) as the target, which would destroy the data being copied.

The same pattern appears in `copy_and_sync`, and the export uses a cousin of it: if any CSV file fails, the whole new export folder is deleted, so a half export is never left behind.

## 3. Copying a database that's in use

Why not just copy `newt.db` with the file system? Because of how NeWT opens it. Lesson 4 mentioned that `Db::open` sets SQLite's **write-ahead log** mode (WAL):

```rust
conn.pragma_update(None, "journal_mode", "WAL")?;
```

In WAL mode SQLite doesn't write changes into `newt.db` straight away. It appends them to a second file, `newt.db-wal`, and folds them into the main file later, at a **checkpoint**. Readers look in both. This makes writes fast and lets readers and a writer work at the same time. But it means `newt.db` on its own can be missing your most recent changes: copy just that file and you can lose the last few minutes, or get a copy from the middle of a write.

So NeWT asks SQLite itself to make the copy:

```rust
fn write_partial(db: &Db, partial: &Path) -> Result<()> {
    db.conn().execute("VACUUM INTO ?1", [path_text(partial)?])?;
    {
        let copy = Connection::open(partial)?;
        copy.pragma_update(None, "journal_mode", "DELETE")?;
    }
    let file = fs::OpenOptions::new().write(true).open(partial).map_err(io_error(partial))?;
    file.sync_all().map_err(io_error(partial))
}
```

- **`VACUUM INTO 'file'`** writes a fresh, compacted database containing everything committed, whether it's in the main file or still in the log. Because it runs as one read, the copy is consistent: a single moment in time.
- The copy is then switched to the ordinary **rollback journal** (`journal_mode = DELETE`). A file in that mode never needs a `-wal` or `-shm` file beside it, so a backup is one self-contained file you can put on a USB stick or a read-only drive.
- The inner `{ ... }` block is a scope: `copy` is dropped (closed) at the closing brace, before the file is reopened to be flushed. On Windows, flushing needs the file open for writing, hence `.write(true)`.

The extension is `.sqlite` on purpose: any SQLite tool can open a backup, even if NeWT ever can't.

## 4. A daily backup, and thinning old ones

The app writes `newt-daily-2026-12-20.sqlite` into the backup folder once per day it's open. In the Tauri shell:

```rust
fn start_daily_backups(handle: tauri::AppHandle) {
    std::thread::spawn(move || {
        loop {
            handle.state::<Database>().run_daily_backup();
            std::thread::sleep(std::time::Duration::from_secs(3600));
        }
    });
}
```

A plain operating-system thread that checks, sleeps an hour, and checks again. `run_daily_backup` takes the database `Mutex` (lesson 7) for the whole backup, so it can't copy in the middle of another command's write, and every command waits a fraction of a second at most. If today's file already exists, the check does nothing. Lesson 10 used `async` and `spawn_blocking` for the rate fetch; here a simple thread fits better, because nothing waits for its answer.

Thirty days of daily backups is plenty of recent history, but keeping every day forever would fill the folder. `prune` keeps the 30 newest and, older than that, the earliest backup of each month:

```rust
daily.sort_by_key(|(date, _)| std::cmp::Reverse(*date));
let mut older: Vec<(NaiveDate, PathBuf)> = daily.into_iter().skip(keep).collect();
// Oldest first, so the first file seen in each month is its earliest.
older.sort_by_key(|(date, _)| *date);
let mut seen_months = std::collections::HashSet::new();
for (date, path) in older {
    if seen_months.insert((date.year(), date.month())) {
        continue;
    }
    fs::remove_file(&path).map_err(io_error(&path))?;
}
```

- `std::cmp::Reverse` flips an ordering, so sorting by it puts the newest first. `.skip(keep)` passes over the 30 to keep.
- The rest are sorted oldest first. `HashSet::insert` returns `true` if the value wasn't there yet, so the *first* file seen in each (year, month) is kept (`continue`), and every later one in that month is deleted.

Just as important is what it never deletes. The list is built only from files whose name parses as exactly `newt-daily-YYYY-MM-DD.sqlite`. A "Back up now" file, a safety copy, or anything else you put in the folder is never touched. Code that deletes files should be as narrow as possible about which ones.

The result of each run goes in `local_settings` (`backup_last_ok`, `backup_last_error`), so the Settings screen can say "The last daily backup failed: …" instead of failing silently.

## 5. Restore: replace everything, but carefully

Restore is the riskiest operation in the app: it replaces all your data. `backup::restore` does it in steps, each of which can fail without harm:

1. **Check the file** (`inspect`). Open it read-only and refuse it, changing nothing, unless SQLite can open it, `PRAGMA integrity_check` says `ok`, it has NeWT's tables and a change log, and its schema isn't newer than this version of NeWT knows. Each refusal has its own message ("This backup was made by a newer version of NeWT…"). The screen then shows what's in it next to what you have now, and waits for **Restore**.
2. **Safety copy.** Write a backup of the current data to the backup folder (`newt-before-restore-2026-12-20-093000.sqlite`). If that fails, stop: nothing has changed. This is what makes "replace" reversible: restoring the safety copy undoes the restore.
3. **Prepare** a temporary copy, `newt.db.restoring`:

   ```rust
   let source = Connection::open_with_flags(backup, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
   source.execute("VACUUM INTO ?1", [path_text(tmp)?])?;
   // Runs any migrations the backup needs.
   drop(Db::open(tmp)?);
   // ... then, in one transaction, replace its local_settings with this computer's
   ```

   `drop(Db::open(tmp)?)` opens the copy only for the side effect of running migrations, then closes it straight away. An old backup becomes a current one.
4. **Swap.** Copy the prepared file into the open database with SQLite's **online backup API**:

   ```rust
   db.conn_mut().restore("main", &tmp, rusqlite::backup::NO_PROGRESS)
   ```

   SQLite does this under a lock, as one operation. Another program with `newt.db` open, such as the CLI while the app runs, waits, then sees either all of the old data or all of the new, never a mix. No file is deleted or renamed underneath it. If the copy doesn't finish, SQLite rolls it back.
5. **Tidy up.** `after_restore` re-reads the change log's clock from the restored log (so the next change sorts after everything restored; lesson 4's hybrid logical clock), and the temporary file is removed.

Notice what restore *doesn't* do: write records through the normal write path, or log a `changes` row for each. It replaces the database's contents wholesale, and the restored change log is the true history of the restored data. Logging "I restored" as thousands of fake changes would make that history wrong.

There's also a path for when `newt.db` won't open at all (damaged). Restore is then the way out, so it still has to work: it copies the broken file aside as a raw safety copy, and renames a prepared backup into place. It's only allowed when nothing holds the file open.

## 6. What stays with the computer

A backup contains every table, including `local_settings`. But restore keeps **this computer's** `local_settings` and throws away the backup's:

```rust
let tx = conn.transaction()?;
tx.execute("DELETE FROM local_settings", [])?;
for (key, value) in settings {
    tx.execute(
        "INSERT INTO local_settings (key, value) VALUES (?1, ?2)",
        params![key, value],
    )?;
}
tx.commit()?;
```

Why? That table holds things that describe the machine, not your money: its `device_id`, its backup folder path, the dashboard's currency choice. Restore your laptop's backup onto a new desktop and you want the desktop to keep its own device ID, or later sync would think two computers are the same one, and its own backup folder, because the laptop's path may not exist there. This is the payoff of separating device-only data from real data back in spec 001.

`params![key, value]` is rusqlite's macro for passing values of different types to `?1`, `?2`. As always, values go in as parameters, never pasted into the SQL text, so a value can never be read as SQL.

## 7. Exports that stay exact

The JSON export writes one key per table, each an array of rows. The core doesn't list each table's columns by hand. It asks SQLite:

```rust
let mut columns: Vec<String> = conn
    .prepare(&format!("SELECT name FROM pragma_table_info('{table}')"))?
    .query_map([], |row| row.get(0))?
    .collect::<rusqlite::Result<_>>()?;
```

So when a migration adds a column, the export includes it automatically. (Pasting `table` into SQL is safe here only because it comes from a fixed list in the code, never from a person.)

Each value comes back as rusqlite's `Value` enum: `Integer`, `Text`, `Real` (a float), `Blob` or `Null`. NeWT stores money, rates and ownership as text, so the export refuses to continue if it ever finds a `Real`:

```rust
if matches!(value, Value::Real(_) | Value::Blob(_)) {
    return Err(Error::Corrupt(format!(
        "{table} holds a value that is neither text nor a whole number"
    )));
}
```

Text stays text in JSON (`"amount": "1000"`), so a JSON reader can't turn `0.10` into `0.1` or `0.1000000000000000055`. The expected test file shows a rate of `1.30` next to one of `1.4`: exactly as stored, never reformatted.

One more `serde` detail. `serde_json`'s ordinary map sorts keys alphabetically, but the spec wants columns in table order (`id` first). So `export.rs` implements `Serialize` by hand for a small wrapper, `Ordered`, which writes the keys in the order given:

```rust
impl Serialize for Ordered<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(Some(self.0.len()))?;
        for (key, value) in self.0 {
            map.serialize_entry(key, value)?;
        }
        map.end()
    }
}
```

Lesson 7 used `#[derive(Serialize)]`, where serde writes this for you. Writing it yourself is how you control the output exactly.

The CSV export uses the `csv` crate, which handles quoting a field that contains a comma or a quote (RFC 4180). Two small touches make spreadsheets happy: line endings are `\r\n`, and each file starts with a **byte order mark** (the three bytes `EF BB BF`), which tells Excel the file is UTF-8 so an accented name like "Crédit" isn't garbled. Besides one file per table, there's `balances.csv`, with names instead of IDs, ready to open in a spreadsheet.

## 8. Asking the system for a file

"Change folder…", "Back up now…" and "Restore from backup…" open the system's own Save and Open dialogs. A web page can't do that by itself; the webview is deliberately cut off from your files. Tauri provides it through a **plugin**, `tauri-plugin-dialog`, registered in the shell:

```rust
.plugin(tauri_plugin_dialog::init())
```

and called from Svelte:

```ts
import { open, save } from '@tauri-apps/plugin-dialog';
const picked = await open({ directory: true, defaultPath: screen?.backup_folder });
```

A plugin's abilities are off until a **capability** file allows them. [`app/src-tauri/capabilities/default.json`](../../app/src-tauri/capabilities/default.json):

```json
"permissions": ["core:default", "dialog:allow-open", "dialog:allow-save"]
```

The window may show Open and Save dialogs, and nothing else from that plugin. This is **least privilege**: if something ever went wrong in the UI (say, a malicious string that ran as code), it could do only what's listed. Notice that the UI gets file *paths*, not file access. It hands the path to a core command, and the core, which has all the rules (names, checks, the `.partial` dance), does the writing.

## 9. How it's tested

[`tests/backup.rs`](../../crates/newt-core/tests/backup.rs) has 24 tests. Some worth reading:

- `restore_gives_back_every_row_and_the_safety_copy_restores_the_rest`: back up, change things, restore, and compare every table **column by column** with how it was; then restore the safety copy and get the changed data back. A **round trip**: out and back in, and nothing lost.
- `restore_works_while_another_connection_has_the_file_open`: the online backup API's promise, tested.
- `a_restore_that_fails_after_the_safety_copy_changes_nothing` and `files_that_are_not_backups_are_refused_and_nothing_changes`: the failure paths, which matter more than the happy one.
- `pruning_keeps_30_newest_and_the_earliest_of_each_older_month`: made-up file names, no real dates needed.

[`tests/export.rs`](../../crates/newt-core/tests/export.rs) compares exports against **golden files** in `tests/data/` (`export.json`, `export-csv/*.expected`). IDs are new every run (UUIDv7 includes the time), so `label_ids` replaces each with a stable label (`id1`, `id2`…) before comparing. When the format changes on purpose, running the test with `NEWT_UPDATE_EXPECTED=1` rewrites the golden files, and the diff in the PR shows exactly what changed.

## Recap

- A backup is an exact copy of the database; an export is for reading elsewhere. Only a backup restores.
- Write to a `.partial` name, flush, then rename: a backup's name never points at a broken file.
- In WAL mode, `newt.db` alone can be missing recent changes. `VACUUM INTO` copies through SQLite, consistently, and the copy is switched to a self-contained journal mode.
- Daily backups run on a thread under the database lock; pruning keeps 30 days plus one per month, and deletes only files it recognizes.
- Restore checks the file, writes a safety copy, migrates a prepared copy, then swaps it in with SQLite's online backup API, all or nothing.
- `local_settings` belongs to the computer, so restore keeps this machine's.
- Exports read columns from the schema, keep text as text, refuse floats, and write CSV the way spreadsheets expect.
- System dialogs come from a Tauri plugin, allowed by a capability file; the UI only passes paths to the core.

## Exercise: back up, break, restore

This uses a practice database, so your real data isn't touched. Run it from the repository folder (lesson 2's exercise). Each command below runs the command-line tool, `newt-cli`, through `cargo run -q -p newt-cli --` (`-q` hides Cargo's build messages).

1. **Make some data and back it up.**

   ```sh
   mkdir -p ~/newt-practice
   P=~/newt-practice/practice.db
   cargo run -q -p newt-cli -- fx set --rate 1.3750 --date 2026-12-18 --db $P
   cargo run -q -p newt-cli -- backup ~/newt-practice/before.sqlite --db $P
   ls ~/newt-practice
   ```

   While a program has `practice.db` open, SQLite keeps `practice.db-wal` and `practice.db-shm` beside it (when the last connection closes, it folds the log in and removes them). `before.sqlite` never needs them. Check the journal modes:

   ```sh
   sqlite3 $P "PRAGMA journal_mode;"
   sqlite3 ~/newt-practice/before.sqlite "PRAGMA journal_mode;"
   ```

   `wal` for the live database, `delete` for the backup.

2. **Change something, export, then restore.**

   ```sh
   cargo run -q -p newt-cli -- fx set --rate 1.5000 --date 2026-12-19 --db $P
   cargo run -q -p newt-cli -- fx show --date 2026-12-19 --db $P
   cargo run -q -p newt-cli -- export csv ~/newt-practice --db $P
   cargo run -q -p newt-cli -- restore ~/newt-practice/before.sqlite --yes --db $P
   cargo run -q -p newt-cli -- fx show --date 2026-12-19 --db $P
   ```

   Before the restore, 2026-12-19 uses 1.5000. After it, it uses 1.3750 from 2026-12-18: the later rate is gone. Open the new `NeWT export <date>` folder in `~/newt-practice` and open `balances.csv` or `fx_rates.csv` in a spreadsheet. See the byte order mark with `head -c 3 ~/newt-practice/NeWT\ export\ */fx_rates.csv | xxd` (`efbb bf`).

3. **Undo the restore.** The restore printed where it saved the safety copy, in `~/newt-practice/backups/`. Restore that file, and `fx show` gives 1.5000 again. Look in `backups/`: restoring wrote a second safety copy, so even undoing is undoable.

4. **Break pruning.** In [`crates/newt-core/src/backup.rs`](../../crates/newt-core/src/backup.rs), in `prune`, change `.skip(keep)` to `.skip(keep - 1)`. Predict what that does (keeps 29 recent days, and the 30th becomes "older" and can be deleted), then run `cargo test -p newt-core --test backup`. One test fails: `pruning_keeps_30_newest_and_the_earliest_of_each_older_month`. Off-by-one mistakes in "how many to keep" are common and quiet; this is why the test counts exactly. Put it back.

When you're done, delete `~/newt-practice`.

# Lesson 10: A long form that keeps your work

Goes with: [spec 010](../specs/010-update-all.md) (Update all, the check-in screen). Reading time: about 22 minutes. Before this: [lesson 7](07-how-the-ui-talks-to-rust.md) (how the UI talks to Rust) and [lesson 8](08-svelte-screens.md) (Svelte screens).

## What you'll learn

- Where a half-finished form is kept so that quitting the app loses nothing, and why that data is kept apart from your real records.
- How to read stored JSON that might be from an older version of the app.
- Why the live totals on Update all are worked out in Rust on every keystroke, not in the page.
- What goes wrong when answers come back in a different order than the questions went out, and how the screen guards against it.
- How one transaction makes Save all or nothing.
- How a slow network call runs without freezing the window.
- How tests prove each of these, including a test that controls exactly when a fake answer arrives.

## 1. The problem

Update all is the longest form in NeWT: one row per open account, often twenty or more, each with a balance or two, plus a Confirm or Skip and an exchange rate. You might fill in half, go and find a statement, and close the laptop. The screen has to keep everything you typed, show a running net worth as you type, and then save it all at once, or not at all.

The work is split as in lesson 7. The core module [`screens/checkin.rs`](../../crates/newt-core/src/screens/checkin.rs) keeps the draft, works out the preview and saves. [`UpdateAll.svelte`](../../app/src/lib/UpdateAll.svelte) holds the text in the fields and shows what the core says. Five Tauri commands connect them: `checkin_screen`, `update_checkin_draft`, `fetch_checkin_rate`, `save_checkin` and `discard_checkin_draft`.

## 2. Where the draft lives

The draft is everything typed so far, as one Rust struct:

```rust
pub struct CheckinDraft {
    pub version: u32,
    pub date: String,
    pub fx_rate: String,
    pub fx_typed: bool,
    // ... the rate's source and date ...
    pub rows: Vec<DraftRow>,
}
```

Every field is a `String`, for the reason lesson 7 gave: the draft must hold what you typed, even `"12x"`, so the screen can show it back and the core can say what's wrong with it.

It is stored in the database file, in a small table that the first migration created:

```sql
CREATE TABLE local_settings (
    key   TEXT PRIMARY KEY NOT NULL,
    value TEXT NOT NULL
) STRICT;
```

One row, key `checkin_draft`, value the draft as JSON. Saving it is two lines in `save_draft`:

```rust
let json = serde_json::to_string(draft).map_err(Error::from)?;
db.write(|w| w.set_local_setting(DRAFT_KEY, &json))?;
```

`serde_json::to_string` is `serde` (lesson 6 and lesson 7) writing the struct as text. `set_local_setting` in [`store.rs`](../../crates/newt-core/src/store.rs) runs:

```sql
INSERT INTO local_settings (key, value) VALUES (?1, ?2)
ON CONFLICT (key) DO UPDATE SET value = excluded.value
```

This is an **upsert**: insert the row, or if a row with that key exists, replace its value. `excluded` means "the row you tried to insert".

Why this table, and not `settings` or a table of its own?

- **It belongs to this device.** `local_settings` is for values that never sync to another device (spec 001). A half-typed check-in on your laptop shouldn't appear on another computer.
- **It isn't a record.** Every write to real data adds a `changes` row (lesson 4), because those rows are your history and what sync will send. Typing a digit isn't history. `set_local_setting` writes the table directly and logs nothing, so typing in Update all doesn't fill the change log. Nothing in the draft counts in net worth until it's saved.
- **It survives anything the file survives.** Quitting the app, a crash, a restart: the draft is in `newt.db`, written on every change.

Why not keep it in the page? A web page can store data in the browser (`localStorage`), but in NeWT that would put your data in a second place, inside the webview's own storage, where a backup of `newt.db` wouldn't include it. One file holds everything.

## 3. Reading JSON from an older version

The draft is read back with:

```rust
fn stored_draft(db: &Db) -> ScreenResult<Option<CheckinDraft>> {
    Ok(db
        .local_setting(DRAFT_KEY)?
        .and_then(|json| serde_json::from_str::<CheckinDraft>(&json).ok())
        .filter(|d| d.version == DRAFT_VERSION))
}
```

Read it as a pipeline on an `Option` (lesson 3):

1. `local_setting(...)?` gives `Option<String>`: the JSON, or `None` if there's no draft.
2. `.and_then(...)` runs only if there is one. `from_str::<CheckinDraft>` tries to read the JSON as a draft, which gives a `Result`; `.ok()` turns that into an `Option`, so JSON that doesn't fit becomes `None` instead of an error.
3. `.filter(...)` keeps it only if its `version` is the current one.

So if a future version of NeWT changes the draft's shape, an old draft is quietly replaced by a fresh one instead of breaking the screen. That's a choice: losing a half-typed draft once after an upgrade is acceptable; a screen that won't open is not. Real records never get this treatment: they change shape only through migrations (lesson 4).

`::<CheckinDraft>` is Rust's **turbofish**: it says which type `from_str` should produce when the compiler can't tell from context.

## 4. A draft that has gone stale

Between closing and reopening Update all you might add, close or delete an account. `reconcile` brings the stored draft up to date:

```rust
fn reconcile(mut draft: CheckinDraft, accounts: &[RowAccount]) -> CheckinDraft {
    let mut stored: HashMap<String, DraftRow> = draft
        .rows
        .drain(..)
        .map(|r| (r.account_id.clone(), r))
        .collect();
    draft.rows = accounts
        .iter()
        .map(|a| {
            stored
                .remove(&a.account.id.to_string())
                .unwrap_or_else(|| a.fresh_row())
        })
        .collect();
    draft
}
```

- `.drain(..)` moves every row out of the list (leaving it empty) so they can be put into a `HashMap` keyed by account ID, a lookup table (lesson 5).
- Then it walks today's open accounts in screen order. For each, `remove` takes that account's stored row if there is one. `unwrap_or_else(|| a.fresh_row())` makes a fresh row only if there wasn't (the closure runs only when needed).
- Rows of accounts that are gone are left in the map and dropped at the end of the function.

The result: everything you typed for accounts that still exist is kept, new accounts appear, and gone ones disappear.

## 5. Every keystroke goes to Rust

Each field calls `changed()` on input:

```svelte
<input bind:value={part.amount} oninput={changed} />
```

`changed` sends the whole draft to `update_checkin_draft`, which saves it and answers with a **preview**: differences from the last balance (`+250.00 USD`), errors with their field (`rows.3.parts.1.amount`), progress, net worth with these balances, and change since the last check-in. The screen does no arithmetic.

Why ask Rust on every keystroke instead of adding up in the page?

- **One set of rules.** Net worth is defined once, in the core (lesson 5). A second copy in TypeScript would drift.
- **Exact money.** JavaScript's numbers are floats; `0.1 + 0.2` is `0.30000000000000004` there too (lesson 1). The core uses `Decimal`.
- **It's fast enough.** A call is a message inside one process, not a trip over the internet, and recalculating a few thousand entries takes milliseconds.

How does the core work out net worth "with these balances" without saving them? [`calc.rs`](../../crates/newt-core/src/calc.rs) gains `Ledger::with_unsaved`:

```rust
pub fn with_unsaved(mut self, entries: Vec<Entry>, rates: &[FxRate]) -> Ledger {
    for entry in entries { /* replace the account's entry on that date */ }
    for rate in rates { self.fx.insert(rate); }
    self
}
```

It takes the ledger **by value** (`self`, not `&self`): it consumes the in-memory copy that was loaded from the database, adds the typed entries to it, and hands it back. The usual net worth code then runs on that copy. The database is never touched. This reuse is the point: the preview and the real net worth go through the same function, so they can't disagree.

## 6. Answers that arrive out of order

Each command is a request and an answer, and the page doesn't wait for one answer before sending the next keystroke. Type "1", "2", "5" quickly and three requests are in flight. Usually the answers come back in order, but nothing promises that. If the answer for "12" arrived after the answer for "125", the screen would show a stale preview.

`changed` numbers its requests:

```ts
let sent = 0;

async function changed() {
	if (!draft || saving || saved) return;
	const mine = ++sent;
	const state = await commands.updateCheckinDraft($state.snapshot(draft), DISPLAY_CURRENCY);
	if (mine !== sent || !draft) return;   // a newer change was sent: ignore this answer
	state.draft.rows.forEach((row, i) => {
		if (draft?.rows[i]) draft.rows[i].status = row.status;
	});
	adoptRate(state.draft);
	preview = state.preview;
}
```

(Shortened; the real one has a `try`/`catch`.) `++sent` adds one and gives the new value, so each call remembers its own number in `mine`. When the answer comes, if `sent` has moved on, a newer request exists and this answer is dropped. `sent` is a plain `let`, not `$state`, because nothing on screen shows it.

Notice what it copies back: only the statuses and the rate, never the whole draft. Between sending and the answer you may have typed more. Replacing `draft` with the core's copy would wipe those keystrokes. The core can change exactly two things you didn't type: it puts a confirmed row with an error back to open, and it fills in a fetched rate. So the page copies those two and keeps its own text.

The rate fetch has the same problem, slower. It can take a second or two, and you might type a rate by hand meanwhile:

```ts
// Keep a rate typed while this one was coming, and ignore a rate for another date.
const stillWanted = draft.date === date && draft.fx_typed === typed;
if (stillWanted) adoptRate(state.draft);
```

`date` and `typed` were saved when the fetch started. If either changed, the fetched rate is no longer wanted. The core does the same check on its side: `apply_checkin_rate` ignores a fetch for a date the draft no longer has.

The reviewer of spec 010 found exactly these two bugs before it merged. Races like this don't show up when you click slowly, which is why there are tests for them (section 9).

## 7. Save: all or nothing

`save_checkin` first runs the same checks as the preview (every row confirmed or skipped, at least one confirmed, a rate if one is needed). Then everything happens inside one `db.write`, so one SQLite transaction (lesson 4):

```rust
let result = db.write(|w| {
    if let Some(rate) = save_rate {
        w.save_fx_rate(/* the typed rate, as manual */)?;
    }
    let checkin_id = /* the check-in on that date, or a new one */;
    for (i, (row, read)) in draft.rows.iter().zip(&reading.rows).enumerate() {
        if row.status != RowStatus::Confirmed {
            continue;
        }
        let (Some(read), Some(account)) = (read, by_id.get(&row.account_id)) else {
            continue;
        };
        failing = Some(i);
        // build the entry, keeping the ID and notes of a same-day entry
        w.save_entry(&entry)?;
        entries += 1;
    }
    failing = None;
    w.delete_local_setting(DRAFT_KEY)?;
    Ok((checkin_id, entries))
});
```

New pieces of Rust:

- `.zip(&reading.rows)` walks two lists side by side, giving pairs: the draft row and what was read from it. `.enumerate()` adds the index `i`. So the loop gets `(i, (row, read))`.
- `let (Some(read), Some(account)) = (...) else { continue; };` is let-else (lesson 5) on two values at once: carry on only if both are there.
- `failing` remembers which row was being saved, so an error can be pinned to it.

If any `?` fails, the closure returns the error, `db.write` rolls the whole transaction back, and **nothing** is written: no check-in, no entries, no rate, every `changes` row undone. The draft is deleted *inside the same transaction*, so it's also undone: the draft is still there for you to fix. If everything works, the check-in is saved and the draft is gone in the same instant. There is no moment where both or neither exist.

After the write, the error is moved onto the row it came from:

```rust
Err(Error::Invalid { field, message }) if failing.is_some() => {
    let i = failing.unwrap_or_default();
    let field = match field {
        "parts" | "book_value" | "ownership" => format!("rows.{i}.{field}"),
        _ => format!("rows.{i}"),
    };
    Err(ScreenError::field(field, message))
}
```

The `if` after a pattern is a **match guard**: this arm applies only to an `Invalid` error while a row was being saved. `"parts" | "book_value"` matches any of those strings. So "an account closed before the check-in date" from deep in the write path ends up as `rows.4`, and the screen shows it on that row.

## 8. A slow network call without freezing the window

Lesson 7 said a plain `fn` command runs on the main thread, the one that also keeps the window responsive, and lesson 9 said `ureq` **blocks**: the thread waits, doing nothing, until the Bank of Canada answers. Doing that on the main thread would freeze the window. The rate command is written differently:

```rust
#[tauri::command]
async fn fetch_checkin_rate(
    db: State<'_, Database>,
    draft: CheckinDraft,
    display_currency: String,
) -> Result<CheckinState, ScreenError> {
    let date = draft.date.clone();
    let fetched = tauri::async_runtime::spawn_blocking(move || {
        screens::fetch_checkin_rate(&BankOfCanada::new(), &date)
    })
    .await
    .map_err(|e| ScreenError::general(format!("the rate fetch stopped: {e}")))??;
    db.with(|db| {
        screens::apply_checkin_rate(db, draft, &fetched, screens::today(), &display_currency)
    })
}
```

- `async fn` makes Tauri run it off the main thread.
- `spawn_blocking(move || ...)` runs the blocking request on a thread kept for exactly that kind of work. `move` gives the closure its own copy of `date`, because the closure may outlive this function's variables.
- `.await` waits for it without blocking anything else.
- `??` is two `?` in a row. The outer `Result` says whether the background thread itself finished (it could panic); `map_err` turns that failure into a `ScreenError`, and the first `?` returns it. The inner `Result` is the fetch's own answer ("couldn't reach the Bank of Canada"), and the second `?` returns that.

Notice the order: fetch first, *then* take the database. The core function is split in two for this: `fetch_checkin_rate` touches only the network, `apply_checkin_rate` only the database. The `Mutex` from lesson 7 lets one command use the database at a time; if the fetch held it for two seconds, every keystroke's `update_checkin_draft` would queue behind it. To make the split possible, spec 010 also split `fx::store_bank_rate` out of spec 009's `fetch_usd_cad`, so storing a rate no longer needs the network.

## 9. Testing it

Each guarantee above has a test.

**Core** ([`tests/checkin.rs`](../../crates/newt-core/tests/checkin.rs)), with a real database:

- `the_draft_survives_closing_and_reopening_the_database` opens a database **file** in a temporary folder, types into a draft, drops the `Db` (closing the file), opens it again with a new `Db`, and checks the draft is there, and that no `changes` row mentions `local_settings`. An in-memory database couldn't prove this, because it vanishes when closed.
- `a_save_that_fails_part_way_writes_nothing_and_keeps_the_draft` closes an account before the check-in date, saves, and checks the error names the row (`rows.0`), no new check-in was made, the number of `changes` rows didn't move, and the draft is still stored.
- The fetch tests use a fake `RateSource` (lesson 9's trait), including one that always fails, so they never touch the network.

**Components** ([`UpdateAll.test.ts`](../../app/src/lib/UpdateAll.test.ts)) use `fakeCore` from lesson 8, with one new trick. To test the race in section 6, the fake rate fetch returns a promise the test resolves when it chooses:

```ts
fetch_checkin_rate: (args) => {
	// ...
	return new Promise<CheckinState>((resolve) => (answer = () => resolve(state)));
}
```

A `Promise` is a value that will arrive later; `resolve` is the function that delivers it. The test keeps `resolve` in `answer`, then types `1.40` in the rate box while the fetch is still "on its way", and only then calls `answer(...)`. Finally it checks the box still says `1.40` and the core was last sent a typed rate. Without control over timing, this bug could only be caught by luck.

**Flow** ([`app/tests/update-all.spec.ts`](../../app/tests/update-all.spec.ts)): Playwright fills in some rows, confirms two, skips one, then calls `page.reload()` and checks everything is still there before saving. Its fake core keeps the draft in the page's `localStorage`, standing in for `local_settings`, so it survives the reload the way the real one survives a restart.

## Recap

- The draft is JSON in `local_settings`: in the same file as your data, device-only, not logged, saved on every change.
- Stored JSON that doesn't match the current shape is replaced, not trusted; `reconcile` fits an old draft to today's accounts.
- The page sends every change to the core; the core saves the draft and works out the preview with the same code as real net worth (`Ledger::with_unsaved`).
- Numbered requests drop stale answers; the page copies back only what the core may change.
- Save is one transaction, and deleting the draft is part of it: all or nothing.
- The network call runs on a background thread and only then takes the database.
- Tests reopen a real file, fail a save part way, and control exactly when a fake answer arrives.

## Exercise: watch the draft, then break it

Parts 2 and 3 need the repository built (lesson 2's exercise). Don't commit anything.

1. **See the draft on disk.** Run the app (`npm run tauri dev` in `app/`, or your installed NeWT) and open Update all. Wait for the rate tag to appear (fetching the rate saves a rate, which is a real change). In Terminal, with the app still open:

   ```sh
   DB="$HOME/Library/Application Support/io.github.danbujak.newt/newt.db"
   sqlite3 -readonly "$DB" "SELECT count(*) FROM changes;"
   ```

   Now type a few balances and confirm a row, then run the same command again. Before you do, predict the number. (It hasn't moved: draft writes aren't logged.) Then look at the draft itself:

   ```sh
   sqlite3 -readonly "$DB" "SELECT value FROM local_settings WHERE key = 'checkin_draft';" | python3 -m json.tool | head -30
   ```

   Find what you just typed, as text, and the row you confirmed. Quit the app, open it again and go back to Update all: it's as you left it. Press **Start over** when you're done, so the practice draft is cleared. (Nothing in a draft counts until you press Save.)

2. **Stop saving the draft.** In [`crates/newt-core/src/screens/checkin.rs`](../../crates/newt-core/src/screens/checkin.rs), in `update_checkin_draft`, comment out the line `save_draft(db, &draft)?;`. Predict which tests fail, then run `cargo test -p newt-core --test checkin`. (Three: the one that reopens the database, the one that brings a stored draft up to date, and the failed-save one, because there's no stored draft left to keep.) Put the line back.

3. **Remove the race guard.** In [`app/src/lib/UpdateAll.svelte`](../../app/src/lib/UpdateAll.svelte), in `fetchRate`, change `if (stillWanted) adoptRate(state.draft);` to just `adoptRate(state.draft);`. In `app/`, run `npx vitest run src/lib/UpdateAll.test.ts`. One test fails: "a rate typed while the fetch is on its way is kept". Read the test and work out what you would have seen in the app: you type a rate, and a second later the fetched one silently replaces it. Undo with `git checkout app/src/lib/UpdateAll.svelte`.

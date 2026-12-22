# Lesson 10: Small saves, and a snapshot that's just a date

Goes with: [spec 010](../specs/010-update-all.md) (Update all and Record snapshot). Reading time: about 30 minutes. Before this: [lesson 7](07-how-the-ui-talks-to-rust.md) (how the UI talks to Rust) and [lesson 8](08-svelte-screens.md) (Svelte screens).

> **Note:** the Update all page this lesson walks through was removed by [spec 026](../specs/026-inline-balance-update.md), which replaced it with an Update button on the Accounts list. The files it names (`UpdateAll.svelte`, its test and `update-all.spec.ts`) exist only in the git history before that change. The ideas (small saves, undo, a snapshot that is just a date) still apply to the code that remains.

## What you'll learn

- Why a screen was redesigned after it was built, and what got simpler.
- How a migration removes data that a newer version no longer uses.
- Why a snapshot can be stored as nothing but a date.
- How one row is checked as you type, saved in one transaction, and undone.
- How "Balance unchanged" reuses an existing idea (an entry) instead of adding a new one.
- How "Mark the rest unchanged" saves many entries in one write, and why its Undo checks before it deletes.
- Why Undo writes to the change log instead of erasing from it.
- How a screen keeps answers from the core in the right order when several are in flight.
- How a slow network call runs without freezing the window.
- How the tests prove each of these, and how to find a guard that no test covers.

## 1. One form became two buttons

The first version of Update all was one long form: every account on one page, a Confirm or Skip on each row, and a single Save that recorded a check-in with all its balances at once. Because a form that long takes a while to fill in, it kept a **draft** of everything typed, saved on every keystroke, so quitting the app lost nothing.

Using it showed the problem ([DECISIONS.md](../DECISIONS.md), 2026-12-20). Balances get updated a few at a time, whenever a statement arrives. Saying "my accounts are all up to date as of today" is a different decision, made less often. One button for both made a quick update of one account impossible, and the draft existed only to protect a form that was too big.

So spec 010 was rebuilt as two jobs:

1. **Update balances.** Each row on Update all has its own **Save**, which saves that account's balance straight away. **Undo** puts it back while you're still on the screen. Stop whenever you like: what you saved is kept.
2. **Record a snapshot.** A separate **Record snapshot** button records a check-in for a date, listing the accounts not updated since the last one and asking before recording anyway.

The general lesson: building the first version was how the real requirement was found. Because everything was a small, reviewed PR with tests, the rework could replace a whole module (`screens/checkin.rs`, about 970 lines, deleted) with two smaller ones, [`screens/update_all.rs`](../../crates/newt-core/src/screens/update_all.rs) and [`screens/snapshot.rs`](../../crates/newt-core/src/screens/snapshot.rs), and the tests said when it worked again.

## 2. Removing the draft with a migration

The first version stored its draft as JSON in the `local_settings` table under the key `checkin_draft`. The new version doesn't use it, but some databases already had one. A new migration removes it, [`0002_drop_checkin_draft.sql`](../../crates/newt-core/migrations/0002_drop_checkin_draft.sql):

```sql
-- Update all no longer keeps a draft (spec 010): rows are saved as they are
-- confirmed. Delete any draft left by the first version. local_settings is
-- never logged.
DELETE FROM local_settings WHERE key = 'checkin_draft';
```

Lesson 4 showed how migrations work: numbered files the core runs once, in order, on every database, recording which have run. Two rules from AGENTS.md show up here:

- **Never edit a migration that has shipped.** `0001` was already run on real databases, so changing it would do nothing for them. The cleanup is a new file, `0002`, which every database runs exactly once on its next open.
- **Schema and stored data change only through migrations**, so every copy of the database, on any computer, ends up the same.

No `changes` row is written for this delete: `local_settings` holds values that belong to one device and never sync, so it's never logged.

The first version also put each entry it saved into a check-in (`entries.checkin_id`). The column stays: migration `0001` shipped, the spreadsheet import still uses it to link each imported snapshot's entries, and removing a column in SQLite means rebuilding the table for no gain (spec 010, decision 6).

## 3. A snapshot is just a date

What does a snapshot need to store? Lesson 5 showed that net worth on any date is worked out from each account's **latest entry on or before that date**. So given only a date, the core can already compute everything a snapshot shows. A check-in row is:

```rust
w.create_checkin(&Checkin::new(day))
```

an ID and a date, nothing more. Copying the balances into the snapshot would store the same numbers twice, and the copies would go wrong the moment you corrected an older entry. Computing from one source of truth means a correction shows up everywhere.

What the snapshot date *does* give you is a point that `newt-cli history`, the growth figures and the charts are measured at, and a way to ask "what hasn't been updated since?". Spec 010 defines **stale** carefully:

- The **last snapshot** for a date D is the latest check-in *before* D. One *on* D doesn't count, so recording today's snapshot doesn't instantly make every account look out of date.
- An account is **updated since the last snapshot** if it has an entry after that snapshot and on or before D.
- An open account that isn't updated is **stale**. Update all gives it an amber edge, and Record snapshot lists it.

Edge cases like "a snapshot on the same day" are where bugs live, so the spec writes them down and a test checks each (`entries_after_the_last_snapshot_count_as_updated` in [`tests/update_all.rs`](../../crates/newt-core/tests/update_all.rs)).

## 4. One row, checked as you type

A row on the screen is a `RowInput`:

```rust
pub struct RowInput {
    pub account_id: String,
    pub ownership: String,     // a percentage, `50` for half
    pub book_value: String,    // empty for none
    pub parts: Vec<RowPart>,   // each with kind, currency, amount as typed
}
```

All strings, as lesson 7 explained: the row must hold exactly what you typed, even `12x`, and the core decides if it reads.

Every change to a row calls `check_update_row`, which answers with a `RowCheck`: for each part, whether it differs from the last balance and by how much (`+250.00 USD`, which turns the field green), any errors with the field they belong to (`parts.1.amount`), and `changed`. The row's Save button is on only when `changed` is true and there are no errors. The page does no arithmetic, for the reasons in lesson 7: one set of rules, and exact `Decimal` money instead of JavaScript's floats.

## 5. Saving one row

`save_update_row` checks the row again (the page might be out of date; the core never trusts it), refuses "nothing to save: this row hasn't changed", then writes in one transaction:

```rust
let result = db.write(|w| {
    if let Some(rate) = save_rate {
        w.save_fx_rate(/* the typed USD to CAD rate, as manual */)?;
    }
    let same_day = w.entry_on(account.account.id, day)?;
    let previous = same_day.as_ref().map(entry_input);
    let mut entry = Entry::new(&account.account, day, read.parts.clone());
    if let Some(old) = same_day {
        entry.id = old.id;
        entry.notes = old.notes;
        entry.checkin_id = old.checkin_id;
    }
    entry.ownership = read.ownership;
    entry.book_value = read.book_value;
    let id = w.save_entry(&entry)?;
    Ok((id, previous))
});
```

Reading it:

- A rate you typed in the box is saved only if this row actually needs it (it has USD while you view in CAD, for example). Either the rate and the entry are both saved, or neither.
- An account has at most one entry per day. If you already saved one today, this save **updates** it, keeping its ID, notes and check-in, instead of adding a second.
- `same_day.as_ref().map(entry_input)` keeps a copy of that entry *as it was*, in the shape the entry form uses (`EntryInput`, spec 007). That copy is what Undo needs. `.as_ref()` borrows what's inside the `Option` so `same_day` can still be used on the next line.

If the write fails, `result.map_err(row_write_error)?` pins the error to a field:

```rust
fn row_write_error(e: Error) -> ScreenError {
    match e {
        Error::Invalid { field, message }
            if matches!(field, "parts" | "book_value" | "ownership") =>
        {
            ScreenError::field(field, message)
        }
        Error::Invalid { message, .. } => ScreenError::general(message),
        other => other.into(),
    }
}
```

The `if` after the pattern is a **match guard**: that arm applies only when it's true. `matches!` is a macro that asks "does this value fit this pattern?" and gives a `bool`; `"parts" | "book_value" | "ownership"` means any of those. `..` in `Error::Invalid { message, .. }` means "ignore the other fields". So "an account closed on or before this date" from deep in the write path ends up on the row, and nothing was written.

The answer, `RowSaved`, has the row as the screen should now show it (no longer stale), the new totals, and `undo`.

## 6. Undo is a new change, not an erased one

```rust
pub struct RowUndo {
    pub entry_id: String,
    pub previous: Option<EntryInput>,  // None when the save created the entry
}
```

The page keeps this value for each row it saved, and sends it back if you press Undo. `undo_update_row` then does one of two things:

- `previous` is `None`: the save made a new entry, so Undo deletes it.
- `previous` is `Some`: the save changed an existing same-day entry, so Undo saves the old values over it.

Either way, it goes through the normal write path. Lesson 4 showed that the change log is **append-only**: a trigger refuses to edit or delete its rows. So Undo doesn't make the save disappear from history. The log ends up with the save *and* the undo, and your data is back as it was. That's what a history should say, and it's what sync will need later: another device has to hear about both.

Undo is offered only until you leave the screen or change its date (decision 4). After that, the account screen is where an entry is edited or deleted. The point of the rework was to stop keeping screen state between visits; an Undo that survived a restart would need exactly the kind of saved draft that was removed.

## 7. Balance unchanged: saving a copy

Some balances really don't change between snapshots: a fixed-rate GIC, a house you haven't revalued, a loan with no payment due. Save can't record that, because it refuses a row with nothing changed. So the account would stay stale, and Record snapshot would list it every time.

A stale row with at least one entry shows a **Balance unchanged** button. It calls `save_unchanged_row`, which refuses an account with no balance yet or one already updated, then saves a **copy** of the latest entry, dated the screen date. The copy is built by `unchanged_copy` (section 9 reuses it):

```rust
pub(super) fn unchanged_copy(account: &RowAccount, date: NaiveDate) -> Option<Entry> {
    let latest = account.latest.as_ref()?;
    let parts = latest
        .parts
        .iter()
        .map(|p| EntryPart::new(p.kind, p.value))
        .collect();
    let mut entry = Entry::new(&account.account, date, parts);
    entry.ownership = latest.ownership;
    entry.book_value = latest.book_value;
    Some(entry)
}
```

The `?` after `as_ref()` works on an `Option` the way it works on a `Result`: if there's no latest entry, the function returns `None` right there.

Why a copied entry, and not a flag saying "checked, no change"? Because "updated since the last snapshot" (section 3) is defined by entries. A new entry fits that definition with no new rule, no new column and no migration. The account screen lists it like any other entry, and history, growth and sync treat it the same way too.

A few details:

- `EntryPart::new` makes each part fresh, with a new ID. The copy shares nothing with the original, so editing one later can't change the other.
- Notes aren't copied, and there's no check-in.
- No rate is used. "Unchanged" means unchanged in the account's own currencies: 10,000.00 USD stays 10,000.00 USD. Its value in CAD can still move with the exchange rate, which is right.
- Undo needs no new code. A stale account can't already have an entry on the screen date (that entry would make it updated), so this save always creates a new entry. It returns `RowUndo { entry_id, previous: None }`, and the existing `undo_update_row` deletes it.
- With a second save function, two places needed to turn a write error into a row field, so this `match` moved out of `save_update_row` into the shared function `row_write_error` shown in section 5. Moving duplicated code into one place as soon as a second copy appears keeps the copies from drifting apart.

On the page, the button shows only while the row has no unsaved changes. Once you type something, Save is the way to save it. While a check of what you typed is still on its way (`pending` in the component), the button stays hidden, so it can never throw away values the core hasn't looked at yet. The reviewer found that race too.

## 8. Recording a snapshot

The Record snapshot panel first calls `snapshot_check`, which lists stale accounts and the net worth that would be recorded, so the button can say **Record anyway** when something is out of date. Then `record_snapshot`:

1. If a snapshot already exists on that date, it returns that one with `created: false`. Recording a date twice would add nothing, so it's a no-op, not an error (decision 3).
2. If net worth on that date can't be worked out because a rate is missing, and the rate you typed in Update all's box would fill exactly that gap, it saves that rate. Otherwise it refuses: "no USD to CAD rate on or before 2026-12-20: fetch or type it first". NeWT never guesses a rate.
3. It creates the check-in.

Step 2 asks "would this rate fix it?" without writing anything:

```rust
let filled = typed.is_some_and(|r| {
    let fx = FxRate::new(day, Currency::USD, Currency::CAD, r, FxSource::Manual);
    ledger
        .clone()
        .with_unsaved(Vec::new(), &[fx])
        .net_worth(day, display)
        .is_ok()
});
```

`Ledger` is the in-memory copy of everything needed for net worth (lesson 5). `.clone()` makes a second copy, `with_unsaved` adds the typed rate to that copy only, and the ordinary `net_worth` runs on it. If that works, the rate is saved for real. The same function answers both "what if" and "what is", so they can't disagree. `is_some_and` is true only if `typed` holds a rate *and* the closure returns true.

`undo_snapshot` deletes the check-in through `delete_checkin`, which refuses one that entries still point to (`not_in_use` in [`store.rs`](../../crates/newt-core/src/store.rs)). A snapshot made by this button has none, so it can always be undone; an imported one with linked entries can't be removed this way.

[`RecordSnapshot.svelte`](../../app/src/lib/RecordSnapshot.svelte) is a component of its own, taking a start date and a callback, so the dashboard (spec 011) can reuse it unchanged.

## 9. Mark the rest unchanged: many copies, one Undo

Pressing Balance unchanged on ten accounts, one at a time, just before recording a snapshot gets tedious. So the Record snapshot panel, under its list of stale accounts, offers **Mark 5 unchanged**: it saves the same copy as section 7 for every stale account that has a balance, all at once. The button sits in the panel, not on Update all's rows, because the panel already lists exactly which accounts it will touch.

`mark_unchanged` in [`screens/snapshot.rs`](../../crates/newt-core/src/screens/snapshot.rs) builds every copy first, then saves them in **one write**:

```rust
for a in context.accounts.iter().filter(|a| context.stale(a)) {
    let id = a.account.id.to_string();
    if skip.contains(&id) {
        continue;
    }
    if let Some(entry) = unchanged_copy(a, context.date) {
        account_ids.push(id);
        entries.push(entry);
    }
}
// ...
let ids = db
    .write(|w| {
        entries
            .iter()
            .map(|e| w.save_entry(e))
            .collect::<Result<Vec<_>, _>>()
    })
    .map_err(row_write_error)?;
```

Three things to notice:

- **The copy is shared code.** `unchanged_copy` from section 7 builds each entry, so the button on a row and the bulk button can't drift apart. Its `None` (no balance yet) means the account is left out and simply stays listed.
- **Collecting `Result`s.** `.map(|e| w.save_entry(e))` gives one `Result` per entry. Collecting into `Result<Vec<_>, _>` turns "many results" into "one result": all the IDs if every save worked, or the first error, and it stops there. Returning that error from the `write` closure rolls back the transaction (lesson 4), so you never end up with half the accounts marked.
- **`skip` protects typing.** Update all passes the IDs of rows that have unsaved typed values. Marking leaves them out, so it never overwrites a number you typed but haven't saved. The check's `unchanged_count` uses the same `skip`, so the button's "5" is exactly what will be saved.

**One Undo for the whole batch.** The answer, `MarkedUnchanged`, carries the new entry IDs, and the panel's Undo sends them back to `undo_mark_unchanged`, which deletes them in one write. But time passes between the two presses. Maybe you then typed a real balance into one of those rows on Update all and saved it. That save updates the same-day entry and keeps its ID (section 5), so the ID the panel remembers now holds *your* balance. Deleting it would throw your work away. So undo first compares each entry with the account's earlier entry, and leaves it alone if they differ:

```rust
if earlier.is_some_and(|e| !same(&entry, &e)) {
    continue;
}
```

An entry that has already gone (deleted some other way) is skipped too, instead of failing the whole undo. The general rule: an Undo that runs later must check that what it is undoing is still what it created.

On the page, after marking, Update all reloads and replaces only the rows that were marked, keeping every other row's typed values and Undo. The marked rows show as up to date with no row Undo of their own; the panel's Undo covers them.

## 10. State that lives in the page

With no draft, everything you type lives only in [`UpdateAll.svelte`](../../app/src/lib/UpdateAll.svelte), in `$state` (lesson 8) kept **per row**, keyed by account ID:

```ts
let rows = $state<Record<string, RowInput>>({});      // what each row holds as typed
let checks = $state<Record<string, RowCheck>>({});    // the core's latest check of each
let saved = $state<Record<string, RowUndo>>({});      // rows saved in this visit
let dirty = $state<Record<string, boolean>>({});      // rows typed in since load or save
```

`Record<string, T>` is TypeScript for "an object used as a lookup table from string keys to `T`", like a `HashMap` in Rust.

Leaving the screen drops unsaved values; that's the deal, and it's fine because each row is one Save away. Changing the date reloads every row for the new date, so if any row has unsaved values the page asks first ("Change the date? Values not yet saved will be cleared."). "Unsaved" is a `$derived`:

```ts
const unsaved = $derived(
	Object.keys(dirty).some((id) => {
		const c = checks[id];
		// Typed in and not yet answered, changed, or not readable.
		return !saved[id] && (!c || c.changed || c.errors.length > 0);
	})
);
```

### Answers that arrive out of order

Each command is a request and an answer, and the page doesn't wait for one answer before sending the next. Type "1", "2", "5" quickly and three checks are in flight. Nothing promises the answers come back in order; if the check for "12" arrived after the one for "125", the row would show a stale difference.

So the page numbers its requests and drops answers to older ones. Per row:

```ts
const sent: Record<string, number> = {};

async function runCheck(id: string) {
	const mine = (sent[id] = (sent[id] ?? 0) + 1);
	const day = screen.date;
	const answer = await commands.checkUpdateRow(day, $state.snapshot(rows[id]), /* ... */);
	if (mine === sent[id] && !saved[id] && screen?.date === day) checks[id] = answer;
}
```

(Shortened.) Each call remembers its number in `mine`. When the answer comes back, it's used only if no newer check was sent for that row, the row hasn't been saved since, and the date hasn't changed. `sent` is a plain object, not `$state`, because nothing on screen shows it. The same idea appears four times in the component: `sent` per row, `loads` for whole-screen reloads, `fetches` for rate fetches, and `rateSent` for typed rates. The reviewer of this spec found several of these races; they don't show up when you click slowly, which is why they need tests (section 12).

## 11. A slow network call without freezing the window

The rate box fetches the Bank of Canada's USD to CAD rate for the screen date. Lesson 9 said `ureq` **blocks**: the thread waits until the answer comes. Lesson 7 said a plain `fn` command runs on the main thread, which also keeps the window responsive. So this command is different:

```rust
#[tauri::command]
async fn fetch_update_rate(
    db: State<'_, Database>,
    date: String,
    rate: RateBox,
) -> Result<RateView, ScreenError> {
    let asked = date.clone();
    let fetched = tauri::async_runtime::spawn_blocking(move || {
        screens::fetch_update_rate(&BankOfCanada::new(), &asked)
    })
    .await
    .map_err(|e| ScreenError::general(format!("the rate fetch stopped: {e}")))??;
    db.with(|db| screens::apply_update_rate(db, &date, &rate, &fetched))
}
```

- `async fn` makes Tauri run it off the main thread.
- `spawn_blocking(move || ...)` runs the blocking request on a thread meant for that kind of work. `move` gives the closure its own `asked`, because the thread may outlive this function's variables. That's also why `date` is cloned first: the original is still needed on the last line.
- `.await` waits without blocking anything else.
- `??` is two `?` in a row. The outer `Result` says whether the background thread finished at all (it could panic); `map_err` turns that into a `ScreenError` and the first `?` returns it. The inner `Result` is the fetch's own answer ("couldn't reach the Bank of Canada"), returned by the second `?`.

Fetch first, *then* take the database. The core splits the work for this: `fetch_update_rate` touches only the network, `apply_update_rate` only the database. The `Mutex` from lesson 7 lets one command use the database at a time; if the fetch held it for two seconds, every row check would queue behind it. `apply_update_rate` also ignores a fetch for a date the screen no longer shows, and keeps a rate you typed while the fetch was on its way.

## 12. How it's tested

**Core**, with a real database ([`tests/update_all.rs`](../../crates/newt-core/tests/update_all.rs), [`tests/snapshot.rs`](../../crates/newt-core/tests/snapshot.rs)), for example:

- `saving_onto_a_same_day_entry_keeps_its_id_notes_and_checkin_and_undo_restores_it`
- `a_row_save_that_the_core_refuses_names_the_field_and_writes_nothing`
- `a_usd_row_saves_without_any_rate_and_the_summary_lists_the_missing_pair`
- `recording_on_a_date_that_has_a_snapshot_writes_nothing`, which counts `changes` rows before and after
- the rate tests, with a fake `RateSource` (lesson 9) so they never touch the network.

**Components** ([`UpdateAll.test.ts`](../../app/src/lib/UpdateAll.test.ts), [`RecordSnapshot.test.ts`](../../app/src/lib/RecordSnapshot.test.ts)) use `fakeCore` from lesson 8, with one more trick for races. The fake rate fetch returns a promise that the test resolves when it chooses:

```ts
fetch_update_rate: () => new Promise<RateView>((resolve) => (answer = () => resolve(fetchedView)))
```

A `Promise` is a value that arrives later, and `resolve` is the function that delivers it. The test keeps `resolve`, types a rate while the fetch is "on its way", only then delivers the fetched rate, and checks the typed one is still in the box. Without control over timing, a race could only be caught by luck.

**Flow** ([`app/tests/update-all.spec.ts`](../../app/tests/update-all.spec.ts)): Playwright saves two rows, undoes one, opens Record snapshot, sees the stale account listed, presses Record anyway, and checks that only the saved row's entry and the snapshot were sent.

## Recap

- Using the first version showed two jobs in one form. Splitting them removed the draft and most of the complexity.
- Data a newer version doesn't use is removed by a new migration; shipped migrations are never edited.
- A snapshot stores only its date. Net worth at that date is computed from the latest entries, so corrections flow through.
- Each row is checked by the core as you type and saved in one transaction with its rate; a same-day entry is updated, not duplicated.
- Undo is a new logged write that restores the old values. The change log keeps both.
- Balance unchanged saves a copy of the latest entry, so "updated" stays defined by entries alone.
- Mark the rest unchanged saves those copies for every stale account in one write; its Undo deletes only entries that still hold the copy.
- "Would this rate fix it?" runs on a clone of the ledger, with the same net worth code.
- Typed values live in the page, per row. Numbered requests drop stale answers.
- The network call runs on a background thread and only then takes the database.

## Exercise: watch a save and an undo, then break things

Parts 2 to 5 need the repository built (lesson 2's exercise). Don't commit anything.

1. **Watch the change log.** Run NeWT and open Update all. In Terminal, with the app still open:

   ```sh
   DB="$HOME/Library/Application Support/io.github.danbujak.newt/newt.db"
   sqlite3 -readonly "$DB" "SELECT count(*) FROM local_settings WHERE key = 'checkin_draft';"
   ```

   It says `0`: migration 0002 ran when the app opened the database. Now note the number of changes:

   ```sh
   sqlite3 -readonly "$DB" "SELECT count(*) FROM changes;"
   ```

   Change one balance, press **Save**, and run the count again. Then press **Undo** and predict the count before you run it a third time. (It goes up again: Undo is a new write.) See the last few:

   ```sh
   sqlite3 -readonly "$DB" "SELECT table_name, op FROM changes ORDER BY rowid DESC LIMIT 6;"
   ```

   Your balances are back as they were; the log says what happened. Then open **Record snapshot**, read the list of accounts not updated since your last snapshot, and close it without recording (or record one if your balances are up to date: it's only a date, and Undo removes it).

2. **Break the snapshot no-op.** In [`crates/newt-core/src/screens/snapshot.rs`](../../crates/newt-core/src/screens/snapshot.rs), in `record_snapshot`, change `.find(|c| c.date == day)` to `.find(|c| c.date == day && false)`, so it never finds the existing snapshot. Predict which test fails, then run `cargo test -p newt-core --test snapshot`. (`recording_on_a_date_that_has_a_snapshot_writes_nothing`: the second record now writes.) Put it back.

3. **Break a race guard.** In [`app/src/lib/UpdateAll.svelte`](../../app/src/lib/UpdateAll.svelte), in `fetchRate`, change `if (rateSent !== typedAt) {` to `if (false) {`. In `app/`, run `npx vitest run src/lib/UpdateAll.test.ts`. One test fails: "a rate typed while the fetch is on its way is kept". Work out what you'd have seen in the app: you type a rate, and a second later the fetched one silently replaces it. Undo with `git checkout app/src/lib/UpdateAll.svelte`.

4. **Break the batch undo's check.** In `undo_mark_unchanged` in `snapshot.rs`, change `if earlier.is_some_and(` to `if false && earlier.is_some_and(`. Run `cargo test -p newt-core --test snapshot`. Predict the failing test from section 9 before you look. (`undo_leaves_a_marked_entry_alone_once_a_balance_was_saved_over_it`: Undo now deletes the balance saved after marking.) Put it back, then in `mark_unchanged` change `if skip.contains(&id)` to `if false && skip.contains(&id)` and run the tests again. Two fail: marking now saves rows it was told to skip, and when every row is skipped it saves them instead of refusing. Put it back.

5. **Find an untested guard (harder).** Now, in `runCheck`, remove `mine === sent[id] && ` from the `if`, and run the `UpdateAll.test.ts` tests from part 3 again. They all pass: no test sends two checks for one row and answers them out of order. Try writing that test in `UpdateAll.test.ts`, using the delayed-promise pattern from the rate test: type twice, deliver the second check's answer, then the first, and check the row shows the second. Run it with the guard removed (it should fail) and with it back (it should pass). That's how you know a test actually tests something. Undo your changes to the component when you're done.

# Lesson 13: Editing a list without breaking history

Goes with: [spec 013](../specs/013-list-editing.md) (editing the account type and tax treatment lists) and [spec 014](../specs/014-snapshots-list.md) (the Snapshots screen, section 7). Reading time: about 17 minutes. Before this: [lesson 4](04-sqlite-and-the-change-log.md) (SQLite and the change log) and [lesson 8](08-svelte-screens.md) (Svelte screens).

## What you'll learn

- Why a rename is safe when records point at IDs, and where names still matter.
- Why one harmless-looking edit (asset to liability) is locked while anything uses it.
- How reordering a list works: swap, then renumber the whole list in one transaction.
- How two layers can guard the same rule, and why that can hide a bug from a test.
- What to do when deleting a row that other rows point at: refuse, cascade or unlink, and why deleting a snapshot unlinks.
- How one Svelte component serves two different lists, and why the "which row is being edited" state lives in the parent.

## 1. What spec 013 adds

Settings gets a **Lists** screen (`/settings/lists`) with two cards: account types (Cash, Investment, Mortgage, …) and tax treatments (TFSA, RRSP, …). For each you can add an item, edit it in place, move it up or down, and delete it if nothing uses it. Each row shows how many accounts use it.

The core already had create, update and delete for both tables (spec 004). The new file, [`screens/lists.rs`](../../crates/newt-core/src/screens/lists.rs), adds the screen's read and the rules a person needs on top: friendlier messages, a few extra checks, and moving.

## 2. Renaming is safe because of IDs

An account doesn't store the text "Investment". It stores `type_id`, the type's UUIDv7 (lesson 3). The name lives in one row of `account_types`. So renaming a type updates that one row, and every account, the accounts list and the dashboard show the new name the next time they load. Nothing else is touched, and the change log records one update.

That's the general reason databases use IDs as references instead of names: names change, IDs don't.

There's one place where names *are* the reference: your spreadsheet import map (spec 006) finds types by name, and it lives outside the database, in a file the app never edits. So the screen says so under its title: "The spreadsheet import map refers to types and tax treatments by name, so update it too if you import again." When a reference leaves the database, the database can't keep it correct for you.

Names must be unique among live items, ignoring case, so you can't add "cash" beside "Cash":

```rust
if existing
    .iter()
    .any(|t| Some(t.id) != id && t.name.to_lowercase() == name.to_lowercase())
{
    return Err(duplicate_error(&name, "type"));
}
```

`Some(t.id) != id` skips the item being edited, so saving a type with its own name isn't a clash. The store underneath (spec 004) checks names exactly; the case-insensitive rule is the screen's, so the import and CLI behave as before.

## 3. The one edit that's locked

A type has a **category**: asset or liability. It looks like a label, but it decides the sign of every balance of every account of that type in net worth (lesson 5): a liability counts as negative. Switch a mortgage type to "asset" and years of history would silently flip from debt to wealth.

So `save_account_type` refuses a category change while any account uses the type:

```rust
if category != old.category {
    let users = db.accounts()?.iter().filter(|a| a.type_id == id).count();
    if users > 0 {
        return Err(ScreenError::field(
            "category",
            format!(
                "{} this type. Changing it between asset and liability would change the sign of their balances in net worth: move them to another type first.",
                count_phrase(users)
            ),
        ));
    }
}
```

`db.accounts()` includes closed accounts, because their history still counts. The message gives the count and the fix. On the edit form, the Category choice is even replaced by plain text when the type is in use, so you can't try. The other fields, default part kind and tax class, stay editable, because they change no stored value: one only affects new entries, the other isn't used until phase 3.

The rule of thumb in spec 013's decisions: **an edit that changes what existing data means is locked; an edit that changes only what you see or future defaults is allowed.**

## 4. Moving: swap, then renumber

Each item has a `sort_order` number, and lists are shown in that order. Moving an item up one place:

```rust
pub fn move_account_type(db: &mut Db, id: &str, direction: &str) -> ScreenResult<()> {
    let id: AccountTypeId = parse_id("id", id)?;
    let mut list = db.account_types()?;
    let i = position(list.iter().position(|t| t.id == id))?;
    let j = swap_target(list.len(), i, direction)?;
    list.swap(i, j);
    db.write(|w| {
        for (n, t) in (1..).zip(list.iter()) {
            if t.sort_order != n {
                w.update_account_type(&AccountType {
                    sort_order: n,
                    ..t.clone()
                })?;
            }
        }
        Ok(())
    })?;
    Ok(())
}
```

- `list.swap(i, j)` swaps two items in the `Vec`, in memory.
- Then every item gets its position as its new `sort_order`: `(1..)` is an endless range 1, 2, 3, … and `.zip` pairs it with the list, stopping when the list ends.
- `AccountType { sort_order: n, ..t.clone() }` is **struct update syntax**: a new value with `sort_order` set and every other field copied from `t`.
- Only rows whose number actually changed are written.
- It's all one `db.write`, so one transaction: either the whole list is renumbered or none of it is. Half a renumbering could leave two items with the same number.

Why renumber the whole list instead of just swapping two numbers? Because the numbers may already be messy: deletes leave gaps, and the spreadsheet import can create ties (two items with the same number, whose order is then decided by name). Swapping two tied numbers changes nothing. Renumbering `1..n` from the order you see fixes all of that as a side effect.

`swap_target` is a small `match` with guards (lesson 10) that refuses moving the first item up or the last one down. The UI disables those buttons, but the core never trusts the UI.

## 5. Two guards, and a test that can't tell

The core's write path (lesson 4) has its own rule: `update_row` in [`db.rs`](../../crates/newt-core/src/db.rs) compares the old and new columns and **writes and logs nothing** when nothing changed. So even if `move_account_type` called `update_account_type` for every row, unchanged rows would add no `changes` row.

That's good design: the change log stays clean no matter who calls the write path. But it has a side effect you'll see in the exercise: the test `moving_renumbers_ties_and_writes_only_changed_rows` counts `changes` rows, and the lower guard catches the mistake before the test can see it. When two layers enforce the same rule, a test of the upper one may really be testing the lower one. That's fine as long as you know which layer you're relying on.

The category lock is similar: the store already refuses some asset/liability switches (when entries have a book value or accounts have a credit limit). The screen's rule is stricter and comes first, so it gives the better message and covers the cases the store doesn't.

## 6. Deleting

Delete is refused while an item is used ("2 accounts use this type (closed accounts count too): change their type first."), and the last account type can't be deleted ("Keep at least one account type: every account needs one."). Tax treatments may be emptied, because an account's tax treatment is optional.

A delete is a **soft delete** (lesson 4): the row stays, with `deleted_at` set, so history and the change log still make sense. Names are unique only among live rows, so a deleted name can be added again; that's how a mistaken delete is undone.

## 7. Deleting a row that others point at: refuse, cascade or unlink

Spec 014 adds a **Snapshots** screen (`/snapshots`, in the sidebar under Update all) that lists every snapshot with its net worth and change, and lets you fix its notes or date, or delete it. Deleting a snapshot raises the same question as deleting a type, with a different answer.

A snapshot (a row in `checkins`) can have entries pointing at it: the spreadsheet import sets each imported entry's `checkin_id`. When a parent row is deleted while child rows point at it, there are three classic choices:

- **Refuse**: "this is still in use, deal with the children first". That's what deleting a type does (section 6), and what `delete_checkin` in [`store.rs`](../../crates/newt-core/src/store.rs) does on its own, through `not_in_use`.
- **Cascade**: delete the children too. Deleting an imported snapshot would then delete its balances.
- **Unlink**: keep the children and clear their pointer (`checkin_id` set to none).

Which is right depends on what the link means. An account *needs* a type, so a type can't go while accounts use it: refuse. But an entry doesn't need a snapshot. A balance is a fact about an account on a date; the snapshot only marks a date where history is measured. Cascading would throw real balances away and change net worth on every later date. Refusing would make imported snapshots impossible to delete. So NeWT unlinks, which is what the owner chose. `delete_snapshot` in [`screens/snapshots.rs`](../../crates/newt-core/src/screens/snapshots.rs) does both steps in one write:

```rust
db.write(|w| {
    for mut entry in w.entries_for_checkin(checkin.id)? {
        entry.checkin_id = None;
        w.save_entry(&entry)?;
    }
    w.delete_checkin(checkin.id)
})?;
```

Unlinking first means `delete_checkin`'s own refuse rule finds nothing linked and lets the delete through, so the store's guard stays in place for everyone else. Each unlink goes through `save_entry`, so it's one logged `checkin_id` change per entry, with parts, notes and amounts untouched. Net worth on every date is the same afterwards; only that date drops out of the history and charts.

**Why the database can't do this for you.** SQL has all three built in: a column declared `REFERENCES checkins (id)` can add `ON DELETE CASCADE` or `ON DELETE SET NULL`, and NeWT turns foreign keys on (`foreign_keys` in [`db.rs`](../../crates/newt-core/src/db.rs)). But those rules fire when a row is really removed. NeWT soft deletes: it only sets `deleted_at`, which to SQLite is an ordinary update. So the rule has to live in the core's code, and the refuse check, the unlink and the tests for them are all there.

Two related rules on the same screen:

- **An imported snapshot's date is locked.** Its balances were taken on that date; moving only the snapshot would measure history on a day those balances don't belong to, and the next import would add the original date back. The screen says so, and suggests deleting it and recording a new one.
- **No Undo for a delete.** A snapshot is only a date, so recording it again on the same date restores it exactly, and running the import again brings back an imported one, re-linking its entries (the import finds snapshots by date and entries by account and date).

## 8. One component, two lists

The two cards behave the same way: a table with Up, Down, Edit and Delete, and an add form. They differ only in their fields (a type has Category and Default part; a tax treatment has Tax class). So there's one component, [`ListCard.svelte`](../../app/src/lib/ListCard.svelte), and [`ListsManager.svelte`](../../app/src/lib/ListsManager.svelte) uses it twice, describing each list's fields as data:

```ts
const typeFields = $derived<ListField[]>([
	{
		key: 'category',
		label: 'Category',
		choices: screen?.categories ?? [],
		initial: 'asset',
		lockedHint: "Used by accounts, so it can't change between asset and liability."
	},
	{ key: 'default_part_kind', label: 'Default part', choices: screen?.part_kinds ?? [], initial: 'other' }
]);
```

The choices and their labels ("Asset", "Tax free") come from the core in `ListsScreen`, so the UI holds no list of its own.

Each card gets callbacks as props (lesson 8): `onsave`, `ondelete`, `onmove`, `onedit`. The card doesn't know which Tauri command to call; the parent decides.

The spec says only one row on the whole screen can be edited at a time, across both cards. If each card kept its own "row being edited", the cards couldn't know about each other. So that state lives in the parent, and each card receives it:

```svelte
<ListCard
	{editing}
	onedit={(id) => (editing = id)}
	...
/>
```

This is called **lifting state up**: when two components need to agree on something, keep it in their common parent and pass it down. Pressing Edit in the tax card sets `editing`, and the type card, seeing a different ID, closes its open row.

## Recap

- Records point at IDs, so renaming changes one row. References that leave the database (the import map) don't get that protection.
- An edit that changes what stored data means (a type's category) is locked while anything uses it; edits that change only display or defaults are free.
- Moving swaps in memory, then renumbers `1..n` in one transaction, writing only changed rows and fixing gaps and ties.
- The write path skips no-op updates, a second guard under the screen's own.
- Delete is refused while in use; soft delete keeps history; a deleted name can come back.
- Deleting a parent row: refuse when the children need it, unlink when they don't. Deleting a snapshot unlinks its balances, so no balance is lost. With soft deletes, SQL's `ON DELETE` rules never fire, so the core does this.
- One `ListCard` serves both lists, configured with fields as data; the "which row is being edited" state is lifted to the parent.

## Exercise: move, lock, find the second guard, and delete a snapshot

1. **Try it in the app.** Open NeWT, go to Settings and press **Edit lists**. Add a type called "Test type", rename it, and move it up twice. Open **Add account** and check it appears in the Type choice in that position. Try to delete Cash: the message gives how many accounts use it. Edit Cash and notice there's no Category choice, just text saying why. Then delete "Test type" (it's used by nothing, so Delete works).

   For a look under the hood, before and after one move run:

   ```sh
   sqlite3 -readonly "$HOME/Library/Application Support/io.github.danbujak.newt/newt.db" \
     "SELECT table_name, op, new_values FROM changes ORDER BY rowid DESC LIMIT 3;"
   ```

   A single move up writes two `account_types` updates, each with only `sort_order` in `new_values`, unless the list had gaps or ties, in which case you'll see more.

2. **Unlock the category.** In [`crates/newt-core/src/screens/lists.rs`](../../crates/newt-core/src/screens/lists.rs), in `save_account_type`, change `if users > 0 {` to `if users > 999 {`. Predict which test fails, then run `cargo test -p newt-core --test lists`. (`category_changes_only_while_no_account_uses_the_type`.) Put it back.

3. **Find the second guard.** In `move_account_type`, change `if t.sort_order != n {` to `if true || t.sort_order != n {`, so every row is "written". Predict: does `moving_renumbers_ties_and_writes_only_changed_rows` fail? Run the same tests. They all pass. Work out why from section 5: open `update_row` in [`crates/newt-core/src/db.rs`](../../crates/newt-core/src/db.rs) and find the line that returns early when nothing changed. Put the code back.

4. **Snapshots that others point at.** With NeWT open, count the balances linked to each of your oldest imported snapshots:

   ```sh
   sqlite3 -readonly "$HOME/Library/Application Support/io.github.danbujak.newt/newt.db" \
     "SELECT c.date, count(e.id) FROM checkins c JOIN entries e ON e.checkin_id = c.id AND e.deleted_at IS NULL WHERE c.deleted_at IS NULL GROUP BY c.id ORDER BY c.date LIMIT 3;"
   ```

   Open **Snapshots** and find the same numbers in the "From the import · N balances" labels. Press **Delete** on one of those rows, read the message (balances kept, the import brings it back), and press **Cancel**. Then record a snapshot for today from Update all, delete it here (nothing points at it, so the message is shorter), and check the dashboard's history no longer has today.

5. **Forget to unlink.** In [`crates/newt-core/src/screens/snapshots.rs`](../../crates/newt-core/src/screens/snapshots.rs), in `delete_snapshot`, comment out `entry.checkin_id = None;`. Predict what happens, then run `cargo test -p newt-core --test snapshots`. Two tests fail, both with "this check-in is still used by N entries": the store's refuse rule caught it, so nothing was deleted. Put it back.


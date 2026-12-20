# Lesson 14: Knowing which account is which

Goes with: [spec 015](../specs/015-account-names.md) (account names, institutions and the last 4 digits). Reading time: about 12 minutes. Before this: [lesson 6](06-importing-messy-data.md) (importing messy data) and [lesson 13](13-editing-lists-safely.md) (renaming by ID).

## What you'll learn

- How an import finds "the same account" again when the file it reads has no IDs.
- Why the match runs in two passes, and what the `taken` list protects.
- Why renames are written as `previous_names` in the map instead of as IDs.
- Why the clean-up pass must compare IDs, not names.
- How "whole words" checks keep a name rule from firing on the wrong text.

## 1. What spec 015 changes

Three small things a person sees:

- **Names leave out the institution.** "TFSA" at "Example Broker", not "Example Broker TFSA". The institution has its own field, and the screens show it beside the name.
- **The last 4 digits show where you pick an account.** Update all and Record snapshot show "TFSA ending 1234", and the account screen shows "Example Broker · ending 1234" under the title ([`AccountDetail.svelte`](../../app/src/lib/AccountDetail.svelte)).
- **The account form says so.** Under the name field: "Leave out the institution: it has its own field below."

The interesting part is underneath. Once names leave out the institution, two accounts can share a name: a "TFSA" at two different banks. Until now the import found an existing account by its name alone. That no longer works, and fixing it is what this lesson is about.

## 2. Identity without IDs

Inside the database every account has a UUIDv7 ID, and everything points at that ID ([lesson 13](13-editing-lists-safely.md) showed why renaming is then free). But the import reads a spreadsheet and a map file that you edit by hand. Neither holds IDs. So on every import NeWT has to answer: "this account in the map, is it one I already have?"

The answer is a **composite key**: name, institution and number hint (the last 4 digits) together. Two TFSAs at two banks have different keys. The map check in [`map.rs`](../../crates/newt-core/src/import/map.rs) refuses a map where two accounts share all three:

```rust
let key = (
    name.as_str(),
    a.institution.as_deref(),
    a.number_hint.as_deref(),
);
if !keys.insert(key) {
    // "two accounts in the map are named "TFSA" at "Example Broker" ending 1234"
```

`keys` is a `BTreeSet`; `insert` returns `false` when the value was already there. A tuple of three values works as a set key with no extra code, because Rust compares tuples field by field.

## 3. Two passes and the `taken` list

The matching lives in `match_existing` in [`import/apply.rs`](../../crates/newt-core/src/import/apply.rs). It returns, for each map account (and each loan), the index of the existing account it is, or `None` for a new one.

**Pass 1, exact matches.** Name, institution and hint all equal:

```rust
for (k, (_, _, want)) in wanted.iter().enumerate() {
    if let Some(e) = existing.iter().enumerate().position(|(e, a)| {
        !taken[e]
            && a.name == want.name
            && a.institution.as_deref() == want.institution
            && a.number_hint.as_deref() == want.hint
    }) {
        taken[e] = true;
        found[k] = Some(e);
    }
}
```

**Pass 2, looser matches**, only for map accounts still unmatched. A candidate is an existing account not yet taken that has the same name (with the same institution, or one side has none), or whose name is in the map account's `previous_names`. Then:

- exactly one candidate: that's the account;
- none: it's a new account;
- more than one: the import stops with an error naming them, for example `"TFSA" in the map could be "TFSA" (Example Bank) and "TFSA" (Example Broker); add the institution or number hint in the map so they can be told apart`. Nothing is saved, because the whole import runs in one transaction.

Refusing to guess is the important design choice. Picking the first of two candidates would quietly move one account's history onto another.

`taken` is a `Vec<bool>`, one per existing account. Once an account is claimed, no other map account can claim it. Without it, two map entries could both decide they are the same stored account.

Why two passes? Say you have two TFSAs at Example Bank, ending 1111 and 5678, and you change the first one's hint to 2222 in the map. In a single pass, the first map entry (now 2222) finds no exact match and falls back to "same name, same bank", where both accounts fit; whichever it grabs might be the 5678 one. With exact matches first, 5678 is claimed by its own map entry before any fallback runs, so 2222 can only land on the account that's left. The test `exact_matches_win_at_the_same_institution_too` in [`tests/import.rs`](../../crates/newt-core/tests/import.rs) builds exactly this case.

## 4. Renames: `previous_names`, not IDs

When you rename an account in the map, its key changes, so the import can't find it by key any more. Two ways to fix that:

1. Put the account's ID in the map.
2. Tell the map what it used to be called.

NeWT does the second:

```toml
[[account]]
name = "Chequing"
previous_names = ["Example Chequing"]
institution = "Example Bank"
rows = ["Example Chequing (1234)"]
```

The map is a file a person edits. A UUID like `01936f2a-…` means nothing to the person reading it, is easy to break when copying, and has to be looked up in the database first. An old name is something you already know. Loans get the same thing as `loan_previous_names`.

With the old name listed, pass 2 finds the existing account, the import updates its name, and the ID, entries and group stay. Re-importing writes one change: the rename. Without `previous_names` the import sees a new account called "Chequing", creates it, moves the imported entries to it, and the old account is deleted if every entry it had came from the import (or kept, with its app-made entries, if not). Section 6 lets you watch both.

## 5. The clean-up pass compares IDs

After writing everything, the import removes entries it made earlier that the map no longer produces (for example, a row you now skip). It used to remember what it produced as `(account name, date)` pairs and check each stored entry by looking up its account's **stored** name.

That breaks with renames. The stored account's name, read before the import started, is still "Example Chequing", but the map now produces "Chequing". By names, "Example Chequing" looks unproduced, so its entries and then the account itself would be deleted, the exact history a rename is meant to keep.

Spec 015 keys both sides by ID:

```rust
produced.insert((targets[t].account.id, snapshot.date));
// ...
let keep = produced.contains(&(entry.account_id, entry.date));
```

and the "delete accounts the map no longer has" step checks `target_ids`, a set of IDs, too. The rule to take away: **match by whatever you have (names, keys), then switch to IDs as soon as you know them.** Names are for finding things; IDs are for everything after.

Groups follow the same idea. An asset with a loan keeps its own group. The group is renamed with the asset only if the group's name still equals the asset's old name. A group you named yourself keeps your name (`a_group_the_user_named_keeps_its_name_when_the_asset_is_renamed`).

## 6. Whole words

Two helpers in `map.rs` deal with institutions inside names:

- `without_institution` is used when drafting a map: "Example Bank TFSA" or "TFSA - Example Bank" becomes "TFSA" (dropping the separator too).
- `name_includes_institution` drives an import warning: `"Example Bank Chequing" includes its institution "Example Bank"; account names leave it out (spec 015)`.

Both split text into lowercase words first (`words` returns runs of letters and digits) and compare runs of whole words. A plain `contains` would flag "Embankment Savings" at an institution called "Bank". Comparing words doesn't.

It's a warning, not an error. A few real names do include the bank ("Example Bank Rewards Visa" might be the card's actual name), and the import shouldn't refuse your data over a naming preference.

## Recap

- Without IDs, identity is a composite key: name + institution + last 4 digits.
- Match exact first, then loose; never take one account twice; refuse when two fit.
- Renames are recorded as old names, because a person edits the map.
- Once matched, compare by ID. Comparing by name after a rename deletes the history you meant to keep.
- Text rules work on whole words.

## Exercise

This works with your own spreadsheet. As in lesson 6, keep every file **outside the repository**, and import only into scratch databases in `/tmp`, never the app's real one.

1. Draft a map and import into a scratch database:

   ```
   cargo run -p newt-cli -- import-map path/to/workbook.xlsx --out /tmp/map.toml
   cargo run -p newt-cli -- import path/to/workbook.xlsx --map /tmp/map.toml --db /tmp/newt-a.db
   cp /tmp/newt-a.db /tmp/newt-b.db
   ```

   Look at the drafted names: are institutions gone from them? Is `number_hint` filled in where a row name had an account number in brackets?

2. Copy the map twice. In `/tmp/renamed.toml`, rename one account and add its old name under `previous_names`. In `/tmp/norename.toml`, make the same rename without `previous_names`.

3. Import each into its own database. Predict the summaries first.

   ```
   cargo run -p newt-cli -- import path/to/workbook.xlsx --map /tmp/renamed.toml --db /tmp/newt-a.db
   cargo run -p newt-cli -- import path/to/workbook.xlsx --map /tmp/norename.toml --db /tmp/newt-b.db
   ```

   With `previous_names`: 0 accounts created and 1 change written (the rename). Without: 1 account created, the old one's entries removed, and a warning that the old account was deleted. Same totals either way, but only the first keeps the account's ID, its notes and anything you added in the app.

4. Put the institution back into one name (for example "Example Bank Chequing") and import it into `/tmp/newt-c.db`. Find the warning.

5. Break the matcher. In `match_existing`, change pass 1's condition from `!taken[e]` to `false && !taken[e]`, so only the loose pass runs. Run `cargo test -p newt-core --test import`. Which test fails, and why is it the only one? (Re-read the end of section 3.) Then put it back and instead replace `|| want.previous.contains(&a.name)` in pass 2 with `|| false`. Four tests fail now; read their names to see everything that rests on previous names.

6. Delete the scratch files: `rm /tmp/newt-a.db /tmp/newt-b.db /tmp/newt-c.db /tmp/map.toml /tmp/renamed.toml /tmp/norename.toml`.

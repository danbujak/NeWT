# Lesson 5: Net worth math with traits, iterators and tests

Goes with: [spec 005](../specs/005-calculations.md) (net worth calculations and growth metrics). Reading time: about 18 minutes. Next: lesson 6 (the spreadsheet import, spec 006).

## What you'll learn

- How `calc.rs` turns stored entries into net worth, rollups and growth metrics.
- Traits as a way to write one function that works with several types (`Queries`).
- The standard collections: `Vec`, `HashMap`, `BTreeMap`, `BTreeSet`.
- Iterators and closures: `map`, `filter`, `sum`, `collect`.
- Why exact decimals still need rounding once you divide.
- The difference between unit tests and integration tests, and how spec examples become tests.

All of it is in [`crates/newt-core/src/calc.rs`](../../crates/newt-core/src/calc.rs) and [`crates/newt-core/tests/calculations.rs`](../../crates/newt-core/tests/calculations.rs).

## 1. The shape of `calc.rs`

Spec 001 defines net worth as of a date: for each account, take its latest entry on or before the date (unless the account closed on or before it), multiply each part by the entry's ownership, convert it at the FX rate for that date, then add assets and subtract liabilities.

`calc.rs` does this in three layers:

| Type | What it is |
| --- | --- |
| `Ledger` | Everything the math needs, read from the database once: accounts, account types, tax treatments, entries, check-in dates and FX rates |
| `Valuation` | Net worth on one date in one currency, plus every `Line` (one part of one entry) that went into it |
| `HistoryRow` | Net worth at one check-in, with the spreadsheet's growth metrics |

`Ledger::load` reads once, and then every calculation runs in memory. A chart with 50 dates doesn't go back to the database 50 times.

Nothing in `calc.rs` writes. It only reads and computes, which makes it easy to test.

## 2. Traits as "anything that can do this"

Here is how a ledger is loaded:

```rust
pub fn load(q: &impl Queries) -> Result<Ledger> {
    let accounts = q.accounts()?;
    ...
}
```

`&impl Queries` means "a borrowed value of any type that implements the `Queries` trait". Lesson 4 showed that both `Db` and `Writer` implement it. So the same `load` works on an open database and inside a transaction, where it sees the transaction's own unsaved writes. The import (lesson 6) relies on that.

The trait is defined at the bottom of [`store.rs`](../../crates/newt-core/src/store.rs):

```rust
pub trait Queries: sealed::Connected {
    fn accounts(&self) -> Result<Vec<Account>> { ... }
    fn entries(&self) -> Result<Vec<Entry>> { ... }
    ...
}

impl Queries for Db {}
impl Queries for Writer<'_> {}
```

Two things to notice:

- The functions have bodies. These are **default methods**: a type that implements the trait gets them for free. That's why the `impl` blocks are empty.
- `Queries: sealed::Connected` means "to implement `Queries`, a type must first implement `Connected`", which supplies the database connection the default methods use. `Connected` is in a private module, so no type outside the core can implement it. That's the sealing from lesson 4.

When Rust compiles `load` for `Db` and again for `Writer`, it makes a separate copy for each type. This is called **static dispatch**, and it costs nothing at run time.

## 3. Collections

`Ledger` keeps its data in a few standard collections from `std::collections`:

```rust
pub struct Ledger {
    accounts: Vec<Account>,
    types: HashMap<AccountTypeId, AccountType>,
    entries: HashMap<AccountId, Vec<Entry>>,
    checkin_dates: Vec<NaiveDate>,
    ...
}
```

| Collection | What it's for | In NeWT |
| --- | --- | --- |
| `Vec<T>` | A growable list, in order | accounts, each account's entries |
| `HashMap<K, V>` | Look up a value by key, fast, in no particular order | an account's type by its ID |
| `BTreeMap<K, V>` | The same, but kept sorted by key | rollup totals, so they come out in a stable order |
| `BTreeSet<T>` | A sorted set of unique values | check-in dates, missing FX pairs |

This is why the ID types from lesson 3 derive `Hash` (to be `HashMap` keys) and `Ord` (to be `BTreeMap` keys).

A common pattern for grouping, from `load`:

```rust
let mut entries: HashMap<AccountId, Vec<Entry>> = HashMap::new();
for entry in q.entries()? {
    entries.entry(entry.account_id).or_default().push(entry);
}
```

`.entry(key)` finds the slot for that key, `.or_default()` puts an empty `Vec` there if there isn't one yet, and `.push(entry)` adds to it. One line groups every entry under its account.

## 4. Iterators and closures

An **iterator** is a sequence of values you can transform step by step. You get one from a collection with `.iter()` (borrowing each item) or `.into_iter()` (taking ownership of each item). From `load`:

```rust
let types = q.account_types()?.into_iter().map(|t| (t.id, t)).collect();
```

Read it left to right: get the account types, go through them one at a time, turn each type `t` into a pair `(id, type)`, and collect the pairs. `collect` builds whatever the variable's type asks for, here the `HashMap<AccountTypeId, AccountType>` field. The same `collect` could build a `Vec` or a `BTreeMap`.

`|t| (t.id, t)` is a closure, as in lesson 4: an inline function with argument `t`.

`Valuation` uses closures as arguments to its own helper:

```rust
pub fn assets(&self) -> Money {
    self.sum(|l| l.category == Category::Asset, |l| l.value)
}

fn sum(&self, keep: impl Fn(&Line) -> bool, pick: impl Fn(&Line) -> Money) -> Money {
    Money::new(
        self.lines.iter().filter(|l| keep(l)).map(|l| pick(l).amount).sum(),
        self.currency,
    )
}
```

`sum` takes two closures: `keep` decides which lines count, and `pick` decides which amount to take from each. `liabilities()` is the same call with a different `keep`. Iterators are **lazy**: `filter` and `map` do nothing until `sum` asks for values, and the whole chain compiles down to one loop, as fast as writing the loop by hand.

`impl Fn(&Line) -> bool` is the closure version of `impl Trait`. Rust has three closure traits: `Fn` (only reads what it captures), `FnMut` (can change what it captures) and `FnOnce` (can be called only once, like the one `Db::write` takes).

## 5. Finding the latest entry

For each account, net worth needs the latest entry on or before the date. Entries are sorted by date, so `latest_entry` uses a binary search instead of scanning the whole list:

```rust
fn latest_entry(&self, account: AccountId, date: NaiveDate) -> Option<&Entry> {
    let list = self.entries.get(&account)?;
    let after = list.partition_point(|e| e.date <= date);
    after.checked_sub(1).map(|i| &list[i])
}
```

- `self.entries.get(&account)?`: `get` returns an `Option`. In a function returning `Option`, `?` returns `None` early, the same way it returns `Err` early for `Result`. An account with no entries gives `None`.
- `partition_point` finds the first position where the condition stops being true. Every entry before that position is on or before the date.
- `checked_sub(1)` subtracts 1, giving `None` instead of underflowing if `after` is 0 (no entry that early). So "no entry yet" is handled without a special case.

## 6. Walking through `net_worth`

The heart of `Ledger::net_worth` is a loop over accounts. A few pieces of syntax are new:

```rust
for account in &self.accounts {
    if account.closed_on.is_some_and(|closed| closed <= date) {
        continue;
    }
    let Some(entry) = self.latest_entry(account.id, date) else {
        continue;
    };
    ...
}
```

- `is_some_and(...)`: true if the `Option` is `Some` and the closure says yes. An open account (`None`) is never skipped.
- `let Some(entry) = ... else { continue; };` is **let-else**: if the pattern matches, `entry` is bound and the code carries on; if not, the `else` block runs and must leave (here, skip to the next account). It keeps the main path unindented.

For each part, it looks up the FX rate. If there isn't one, it doesn't guess or skip silently: it adds the currency pair to a `missing` set and keeps going, so that at the end it can report **every** missing pair at once with `Error::MissingFxRates`. A screen can then ask for all the missing rates together.

Liabilities are stored as positive amounts owed, and the sign is applied here:

```rust
let net = match account_type.category {
    Category::Asset => value,
    Category::Liability => -value,
};
```

`-value` works because `Money` implements `Neg` (lesson 3).

## 7. Exact, then rounded on purpose

`Decimal` adds and multiplies exactly. Division is different: `1 / 1.37` has no exact decimal form, so `Decimal` keeps 28 significant digits and stops. When NeWT only has a USD to CAD rate and needs CAD to USD, it uses the inverse, and those 28-digit values can make the same total come out different in the last digit depending on the order things are added.

So `calc.rs` rounds each line's value to 10 decimal places (`VALUE_DECIMAL_PLACES`), far below a cent. After that, totals add up exactly whatever the order. The test `totals_add_up_exactly_with_an_inverse_rate` checks it. Screens round to cents only when they display a number.

## 8. Growth metrics and a caching closure

`history_of` computes the spreadsheet's growth metrics at each check-in: change since the previous check-in, change over a year (amount and percent), and average change per month (per 30 days, as in the spreadsheet) since the start, over two years and for the latest period. Several of those need net worth at the same earlier dates over and over. A closure with its own cache avoids recomputing:

```rust
let mut worth_on: HashMap<NaiveDate, Money> = HashMap::new();
let mut worth = |date: NaiveDate| -> Result<Money> {
    if let Some(found) = worth_on.get(&date) {
        return Ok(*found);
    }
    let found = self.net_worth(date, currency)?.net_worth;
    worth_on.insert(date, found);
    Ok(found)
};
```

The closure **captures** `worth_on` from the surrounding function and changes it, so it's an `FnMut` closure and has to be declared `let mut`. Each date is computed once, however many metrics ask for it.

A metric that can't be computed yet is `None`, not zero: there's no year-over-year change in the first year, and no percent change against a net worth of zero.

## 9. Unit tests and integration tests

NeWT's calculations are tested in two places.

**Unit tests** sit at the bottom of `calc.rs` in `#[cfg(test)] mod tests`. Because they're inside the module, they can test private pieces directly. For example, the `FxTable` tests build a table from a few rates and check which rate is picked for a date, with no database involved.

**Integration tests** are in [`tests/calculations.rs`](../../crates/newt-core/tests/calculations.rs). They use only the public API, with a real in-memory database. A small helper struct, `Book`, keeps them readable:

```rust
#[test]
fn credit_card_counts_as_negative() {
    let mut b = Book::new();
    let mut card = b.account("Example Bank Visa", "Credit card", CAD);
    card.credit_limit = Some(dec!(10000.00));
    b.save(&mut card);
    b.entry(&card, "2026-10-01", &[(Other, dec!(1200.00), CAD)]);
    assert_eq!(b.worth("2026-10-01", CAD), dec!(-1200.00));
    ...
}
```

The first tests in the file are **spec 001's worked examples**, one test each, with the numbers written in the spec: a brokerage account with cash and invested money, cash in two currencies, a joint property with a mortgage, and so on. The growth-metric test checks a small hand-worked table from spec 005. If a test and the spec disagree, one of them is wrong, and the spec says which. That's spec-driven development in practice: the spec's examples become the tests.

Run just these with `cargo test -p newt-core --test calculations`, or one test by name with `cargo test -p newt-core --test calculations credit_card`.

## Recap

- `Ledger` loads once; `Valuation` is one date; `HistoryRow` adds growth metrics. Nothing writes.
- `&impl Queries` accepts any type with that trait; default methods and a sealed super-trait make `Queries` work for `Db` and `Writer`.
- `Vec`, `HashMap`, `BTreeMap` and `BTreeSet`, and the `.entry().or_default()` grouping pattern.
- Iterator chains with closures (`map`, `filter`, `sum`, `collect`) compile to plain loops. `Fn`, `FnMut`, `FnOnce`.
- `partition_point` plus `checked_sub` finds the latest entry; let-else and `is_some_and` keep the loop flat.
- Missing FX rates are all reported, never guessed. Lines are rounded to 10 places so totals are order-independent.
- Unit tests in the module, integration tests in `tests/`, and spec examples as tests.

## Exercise: write your own worked example

1. Open [`tests/calculations.rs`](../../crates/newt-core/tests/calculations.rs) and add this test at the end of the file:

   ```rust
   #[test]
   fn my_first_test() {
       let mut b = Book::new();
       let chequing = b.account("Example Bank Chequing", "Cash", CAD);
       let card = b.account("Example Bank Visa", "Credit card", CAD);
       let k = b.account("Example US Bank 401k", "Investment", USD);
       b.entry(&chequing, "2026-10-01", &[(Cash, dec!(1000.00), CAD)]);
       b.entry(&card, "2026-10-01", &[(Other, dec!(250.00), CAD)]);
       b.entry(&k, "2026-10-01", &[(Invested, dec!(100.00), USD)]);
       b.rate("2026-10-01", dec!(1.40));
       assert_eq!(b.worth("2026-10-01", CAD), dec!(0));
   }
   ```

2. Work out the right answer by hand first: $1,000 in chequing, $250 owed on the card, and US$100 at 1.40. Put your answer in place of `dec!(0)` and run `cargo test -p newt-core --test calculations my_first`. (Answer: 890.00.)

3. Add a second assertion for the same date in USD: `assert_eq!(b.worth("2026-10-01", USD), dec!(0));`. Run it and read the failure. Why does the answer have so many digits, and which rate did NeWT use? (Section 7 explains it. NeWT only has a USD to CAD rate, so it uses the inverse. The answer is 635.7142857143.)

4. Change the date in `b.worth(...)` to `"2026-09-30"`, the day before any entry. Predict the answer before running it.

5. Delete your test when you're done, or keep it locally. It's yours to experiment with, but don't commit it.

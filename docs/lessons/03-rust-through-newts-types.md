# Lesson 3: Rust through NeWT's types

Goes with: [spec 004](../specs/004-core-storage.md) (core types and storage), the types half. Reading time: about 20 minutes. Next: lesson 4 (SQLite storage, the other half of spec 004).

## What you'll learn

- How `newt-core` is split into modules, and what each file holds.
- How a struct with a private field and a checking constructor makes an invalid value impossible to build.
- `Result`, `Option` and the `?` operator: how Rust handles errors and missing values without exceptions or null.
- Enums that carry data, `match`, and traits such as `Display` and `Add`.
- Ownership and borrowing, just enough to read NeWT's function signatures.
- How macros write repetitive code, and how `thiserror` builds the error type.

All the code is in [`crates/newt-core/src/`](../../crates/newt-core/src/). Open the files side by side with this lesson.

## 1. The map of `newt-core`

[`lib.rs`](../../crates/newt-core/src/lib.rs) is the crate's front door. It lists the modules:

```rust
pub mod calc;
pub mod db;
pub mod error;
pub mod ids;
pub mod import;
pub mod model;
pub mod money;
mod seed;
pub mod store;
```

Each `mod name;` line tells the compiler "there is a module called `name` in `name.rs` (or `name/mod.rs`)". `pub mod` makes it visible to other crates; plain `mod seed` keeps it private to the core.

| File | What it holds | Lesson |
| --- | --- | --- |
| `money.rs` | `Currency`, `Money`, `Ownership` and decimal parsing | this one |
| `ids.rs` | One ID type per table (`AccountId`, `EntryId`, ...) | this one |
| `model.rs` | The records: `Account`, `Entry`, `EntryPart`, `FxRate`, ... and small enums like `Category` | this one |
| `error.rs` | The `Error` enum every function returns | this one |
| `db.rs` | Opening the database, migrations, transactions, the change log | 4 |
| `store.rs` | Create, read, update and delete for each record, with the validation rules | 4 |
| `seed.rs` | The starting account types and tax treatments | 4 |
| `calc.rs` | Net worth, rollups and growth metrics | 5 |
| `import/` | The spreadsheet import (a folder module with its own `mod.rs`) | 6 |
| `migrations/0001_initial.sql` | The database tables (not Rust) | 4 |

Below the module list, lines like `pub use money::{Currency, Money, Ownership};` **re-export** the most used types, so callers can write `newt_core::Money` instead of `newt_core::money::Money`.

## 2. A value that is always valid

The most important idea in this lesson is in [`money.rs`](../../crates/newt-core/src/money.rs). Here is `Ownership`, your share of an entry:

```rust
/// The share of an entry that is yours: more than 0 and at most 1.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Ownership(Decimal);
```

This is a **tuple struct**: a struct whose fields have positions instead of names. It wraps one `Decimal`. The struct is `pub`, but the field inside it is not (there's no `pub` before `Decimal`). So code outside `money.rs` can use an `Ownership` but can't build one directly or reach inside it. The only way in is the constructor:

```rust
impl Ownership {
    pub const FULL: Ownership = Ownership(Decimal::ONE);

    pub fn new(value: Decimal) -> Result<Self> {
        if value > Decimal::ZERO && value <= Decimal::ONE {
            Ok(Ownership(value))
        } else {
            Err(Error::invalid(
                "ownership",
                format!("{value} must be more than 0 and at most 1"),
            ))
        }
    }

    pub fn value(&self) -> Decimal {
        self.0
    }
}
```

- `impl Ownership { ... }` holds the functions that belong to the type.
- `new` takes no `self`, so it's called on the type: `Ownership::new(...)`. Rust has no special constructor syntax; `new` is just the usual name.
- `value` takes `&self`, so it's called on a value: `share.value()`. `self.0` is the first (and only) field.
- `Self` means "the type this `impl` is for", here `Ownership`.
- `const FULL` is a value fixed at compile time: `Ownership::FULL`.

The result: **if you hold an `Ownership`, it is between 0 and 1.** Nothing later has to check it again, and no test needs to ask "what if ownership is 7?". `Currency` works the same way (it can only hold one of the ISO 4217 codes in the list at the top of the file), and so does every ID type. This pattern, a small type wrapping a plain value so that the compiler enforces a rule, is often called a **newtype**.

`Currency` stores its code as `[u8; 3]`: an array of exactly three bytes. That makes it small and cheap to copy, unlike a `String`, which would need memory allocated for it.

## 3. `Result`, `?` and `Option`

`new` returns `Result<Self>`. A `Result` is one of two things:

- `Ok(value)`: it worked, here is the value.
- `Err(error)`: it failed, here is why.

There are no exceptions in Rust. A function that can fail says so in its return type, and the caller has to deal with both cases before it can get at the value. The compiler won't let you use a `Result<Ownership>` as if it were an `Ownership`.

[`error.rs`](../../crates/newt-core/src/error.rs) ends with a shortcut:

```rust
pub type Result<T, E = Error> = std::result::Result<T, E>;
```

`T` is a **type parameter**: a placeholder filled in at each use. So `Result<Ownership>` means "either an `Ownership` or NeWT's `Error`". The `E = Error` part sets a default, so NeWT's code rarely has to name the error type.

The **`?` operator** is how you pass an error up without writing a `match` each time. From `Money`:

```rust
pub fn checked_add(self, other: Money) -> Result<Money> {
    self.same_currency(other)?;
    Ok(Money::new(self.amount + other.amount, self.currency))
}
```

`self.same_currency(other)?` means: if this returned `Err`, return that error from `checked_add` right now; if it returned `Ok`, carry on. You'll see `?` on almost every line of `store.rs`.

`Option` is the same idea for "might be missing". It's either `Some(value)` or `None`. In [`model.rs`](../../crates/newt-core/src/model.rs), `Account` has fields like:

```rust
pub institution: Option<String>,
pub closed_on: Option<NaiveDate>,
```

Rust has no null. A field that can be empty says so in its type, and the compiler makes you handle `None` before you can use the value. An open account has `closed_on: None`.

## 4. Structs, enums and `match`

The records in `model.rs` are ordinary structs with named fields: `Account`, `Entry`, `EntryPart`, `FxRate` and so on. They mirror the database tables from spec 001. An `Entry` holds its parts in a `Vec<EntryPart>`, Rust's growable list.

An **enum** is a type that is exactly one of a fixed set of **variants**. The simplest kind is a list of names, like `Category`:

```rust
pub enum Category { Asset, Liability }
```

(In the file you'll see these written through a macro, `text_enum!`; section 7 explains why.)

Rust enums can also carry data in each variant. NeWT's `Error` is one:

```rust
pub enum Error {
    Invalid { field: &'static str, message: String },
    CurrencyMismatch { left: Currency, right: Currency },
    MissingFxRates { date: chrono::NaiveDate, pairs: Vec<(Currency, Currency)> },
    NotFound { table: &'static str, id: String },
    // ...
}
```

Each variant has its own fields. An `Invalid` error knows which field was wrong, so a screen can show the message next to that field. A `MissingFxRates` error lists every currency pair that had no rate.

`match` takes an enum apart, and the compiler checks that every variant is handled. From `Money`'s `+` operator:

```rust
match self.checked_add(other) {
    Ok(sum) => sum,
    Err(_) => panic!("added {} to {}: use checked_add ...", other.currency, self.currency),
}
```

Each **arm** names a pattern and what to do when it matches. `Ok(sum)` matches a success and binds the value to `sum`. `_` means "anything, and I don't need it".

`panic!` stops the program with a message. NeWT only panics for bugs in the calling code, never for bad input from a person. Here, using `+` on two amounts that might be in different currencies is a programming mistake, and `checked_add` is the safe version.

## 5. Traits: teaching a type new tricks

A **trait** is a set of functions a type can provide. When a type implements a trait, any code written for that trait works with it. Three show up all over `money.rs`.

**`Display`** controls how a value prints:

```rust
impl fmt::Display for Money {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} {}", self.currency, self.amount)
    }
}
```

Now `println!("{money}")` prints `CAD 1250.40`. `Debug` is the same idea for developer output (`{:?}`), used in test failures.

**`FromStr`** makes `.parse()` work:

```rust
impl FromStr for Ownership {
    type Err = Error;
    fn from_str(s: &str) -> Result<Self> {
        Ownership::new(parse_decimal("ownership", s)?)
    }
}
```

So `"0.5".parse::<Ownership>()` gives `Ok(...)` and `"half".parse::<Ownership>()` gives `Err(...)`. The `::<Ownership>` tells `parse` which type to produce. `type Err = Error` says which error type this trait uses.

**`Add`, `Sub`, `Neg`** make the `+`, `-` and unary `-` operators work on `Money`. In Rust, `a + b` is shorthand for `a.add(b)`.

Some traits are so standard that the compiler can write them for you, with `#[derive(...)]`:

```rust
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct Money { ... }
```

- `PartialEq`, `Eq`: `==` works, comparing field by field.
- `Hash`: the value can be a key in a `HashMap`.
- `Clone`: `.clone()` makes a copy.
- `Copy`: the value is copied automatically on assignment, instead of being moved (next section). Only small types made entirely of `Copy` parts can be `Copy`. `Money` qualifies; `Account`, which holds `String`s, does not.

## 6. Ownership and borrowing, in brief

Rust has no garbage collector. Instead, every value has one **owner**, and the value is freed when its owner goes out of scope. Three rules are enough to read NeWT's signatures:

1. **Passing a value moves it**, unless the type is `Copy`. After `let b = a;` with a `String`, `a` can't be used any more: `b` owns the text now.
2. **`&T` borrows** a value: the function gets to read it, and the caller keeps ownership. You can have many `&` borrows at once.
3. **`&mut T` borrows with permission to change** it, and while that borrow lasts, nothing else can read or write the value.

Now look at these signatures from `model.rs`:

```rust
impl Entry {
    pub fn new(account: &Account, date: NaiveDate, parts: Vec<EntryPart>) -> Self { ... }
}
```

- `account: &Account`: the entry only needs to read the account (to copy its ID and default ownership), so it borrows it. You still have your account afterwards.
- `date: NaiveDate`: a small `Copy` value, so it's just copied.
- `parts: Vec<EntryPart>`: the list is moved into the new entry, which owns it from then on.

And from `Account`:

```rust
pub fn new(name: impl Into<String>, type_id: AccountTypeId, currency: Currency) -> Self
```

`impl Into<String>` means "anything that can be turned into a `String`", so callers can pass a literal like `"Example Bank TFSA"` or a `String` they already have.

You'll also see `&str` and `String`. A `String` owns its text. A `&str` borrows text that lives somewhere else. Functions that only read text take `&str`.

Lesson 4 adds one more piece: **lifetimes**, the `'db` in `Writer<'db>`.

## 7. Macros that write code

[`ids.rs`](../../crates/newt-core/src/ids.rs) needs ten ID types: one for each table. They're all identical except for their names. Writing each one by hand would be ten copies of the same 50 lines. Instead, a `macro_rules!` macro is a template:

```rust
macro_rules! id_type {
    ($(#[$doc:meta] $name:ident),* $(,)?) => {$(
        pub struct $name(Uuid);
        impl $name {
            pub fn new() -> Self { $name(Uuid::now_v7()) }
            ...
        }
        ...
    )*};
}

id_type!(
    /// Identifies a row in `accounts`.
    AccountId,
    /// Identifies a row in `entries`.
    EntryId,
    ...
);
```

The pattern on the left matches a comma-separated list of names, each with a doc comment. `$( ... )*` repeats the code inside once per name. The compiler expands this before compiling, so the result is exactly as if you'd written out ten structs.

Why ten types instead of one `Id` type? Because then the compiler catches mixing them up. A function that takes an `AccountId` won't accept an `EntryId`, even though both are UUIDs underneath. That's the newtype idea from section 2 again.

Every ID is a **UUIDv7**: 128 bits, starting with a timestamp, the rest random. Two devices can make IDs offline without ever clashing (lesson 1), and later IDs sort after earlier ones. The test `later_ids_sort_after_earlier_ones` checks that.

`model.rs` uses a second macro, `text_enum!`, for the small enums (`Category`, `PartKind`, `FxSource`, `TaxClass`). Each one needs the same extras: the text it's stored as in the database, a way to read that text back, and a list of all values. The macro writes those for each enum.

## 8. Errors with `thiserror`

Back in `error.rs`, the attributes on the enum do most of the work:

```rust
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{field}: {message}")]
    Invalid { field: &'static str, message: String },

    #[error("database error: {0}")]
    Sqlite(#[from] rusqlite::Error),
    ...
}
```

`thiserror` is a crate whose derive macro writes the `Display` and `std::error::Error` implementations from the `#[error("...")]` strings. `{field}` fills in the variant's field.

`#[from]` is the useful one: it writes a conversion from `rusqlite::Error` into NeWT's `Error`. With it, `?` converts automatically, so a database failure deep in `store.rs` turns into `Error::Sqlite` without any extra code. This is the "errors with `thiserror` in libraries" convention from AGENTS.md.

## 9. `Decimal` instead of floats

In lesson 1 you saw `0.10 + 0.20` come out as `0.30000000000000004` with `f64`. Here is the test in `money.rs` that proves NeWT doesn't have that problem:

```rust
#[test]
fn money_math_is_exact() {
    let a = Money::new(dec!(0.10), Currency::CAD);
    let b = Money::new(dec!(0.20), Currency::CAD);
    assert_eq!((a + b).amount, dec!(0.30));
    ...
}
```

`dec!(0.10)` is a macro from `rust_decimal` that turns the literal into an exact `Decimal` while compiling. A `Decimal` stores a whole number plus a count of decimal places (0.10 is 10 with 2 places), so adding never loses anything.

`parse_decimal` at the bottom of `money.rs` is deliberately strict: it rejects spaces, commas, `+1` and `1e3`, so a typo in an amount is an error instead of a guess.

And so a float can't sneak in later, [`tests/no_floats.rs`](../../crates/newt-core/tests/no_floats.rs) scans every Rust file and migration in the repository and fails if it finds a floating-point type.

## Recap

- Modules split the core into files; `pub` controls what other crates can see.
- A private field plus a checking `new` makes invalid values impossible: `Ownership`, `Currency`, the IDs.
- `Result` and `?` for errors, `Option` for missing values; no exceptions, no null.
- Enums can carry data, and `match` must handle every variant.
- Traits add behaviour (`Display`, `FromStr`, `Add`); `derive` writes the standard ones.
- Move, `&` borrow, `&mut` borrow. `Copy` types are copied instead of moved.
- `macro_rules!` writes repeated code; `thiserror` writes the error plumbing; `Decimal` keeps money exact.

## Exercise: try to break the rules

You'll need the repository built once (lesson 2's exercise).

1. **Try to cheat the constructor.** Create a file `crates/newt-core/tests/scratch.rs` with:

   ```rust
   use newt_core::{Decimal, Ownership};

   #[test]
   fn try_to_cheat() {
       let share = Ownership(Decimal::TWO);
       println!("{share}");
   }
   ```

   Run `cargo test -p newt-core --test scratch`. Before you do, guess what happens. You should get `error[E0423]: cannot initialize a tuple struct which contains private fields`. The program never even builds. That's the newtype rule enforced by the compiler.

2. **Do it the right way.** Replace the body of the test with:

   ```rust
   let ok = Ownership::new(Decimal::ONE);
   let bad = Ownership::new(Decimal::TWO);
   println!("{ok:?}");
   println!("{bad:?}");
   assert!(bad.is_err());
   ```

   Run it with `cargo test -p newt-core --test scratch -- --nocapture` (`--nocapture` shows the `println!` output, which tests normally hide). Read the two lines: one `Ok(...)` and one `Err(Invalid { field: "ownership", ... })`.

3. **Use `?`.** Change the test so it returns a `Result`, and use `?`:

   ```rust
   #[test]
   fn try_to_cheat() -> newt_core::Result<()> {
       let share: Ownership = "0.5".parse()?;
       println!("{share}");
       let _broken: Ownership = "1.5".parse()?;
       Ok(())
   }
   ```

   The test fails at the second line, and the failure message shows the error that `?` passed up.

4. Delete `scratch.rs` when you're done.

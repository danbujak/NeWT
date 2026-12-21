# Lesson 6: Importing messy real-world data

Goes with: [spec 006](../specs/006-spreadsheet-import.md) (spreadsheet history import and golden test). Reading time: about 18 minutes. Next: lesson 7 (how the UI talks to Rust, spec 007).

## What you'll learn

- How the importer finds structure in a spreadsheet laid out for people, not programs.
- Why floating-point cells are turned into exact decimals, and how.
- Why the account mapping is a file you edit rather than a guess the code makes.
- How `serde` reads and writes that file, and how `clap` builds the `newt-cli` tool's subcommands.
- How the whole import is one transaction, and why running it twice changes nothing.
- How to test against a spreadsheet that can never be committed: a generated example workbook and a local-only golden test.

The code is in [`crates/newt-core/src/import/`](../../crates/newt-core/src/import/) and [`crates/newt-cli/src/main.rs`](../../crates/newt-cli/src/main.rs). The tests are [`tests/import.rs`](../../crates/newt-core/tests/import.rs) and [`tests/golden.rs`](../../crates/newt-core/tests/golden.rs).

## 1. The pipeline

[`import/mod.rs`](../../crates/newt-core/src/import/mod.rs) describes the four steps, each a public function:

| Step | Function | File | Touches the database? |
| --- | --- | --- | --- |
| 1. Read the spreadsheet | `read_workbook` | `workbook.rs` | No |
| 2. Draft the account map | `propose_map` | `map.rs` | No |
| (you check and edit the map) | | | |
| 3. Import | `import_workbook` | `apply.rs` | Yes, in one transaction |
| 4. Compare with the History tab | `compare_with_history` | `mod.rs` | Reads only |

`import` is a **folder module**: `mod.rs` is the module itself, and its `mod workbook;` lines pull in the files next to it. The submodules are private (`mod`, not `pub mod`), and `mod.rs` re-exports only what callers need with `pub use`. The details stay hidden.

The command-line tool, `newt-cli`, exposes the same steps (from the repository root, run each as `cargo run -p newt-cli -- import-map ...` and so on):

```
newt-cli import-map <workbook.xlsx> --out <map.toml>
newt-cli import <workbook.xlsx> --map <map.toml> [--db <file>] [--check]
newt-cli networth [--as-of YYYY-MM-DD] [--currency CAD] [--db <file>]
newt-cli history [--currency CAD] [--db <file>]
```

## 2. Reading a sheet laid out for people

The spreadsheet ([SPREADSHEET.md](../SPREADSHEET.md)) wasn't designed to be read by a program. Each year tab holds several snapshots stacked vertically. Each snapshot starts with a row like `Date: 2024-06-30 ... Conversion Rate 1.37`, then a header row (`Name`, `Type`, `Amount`, ...), then one row per account. Older snapshots use a different layout: no Currency column, and values already in CAD.

[`workbook.rs`](../../crates/newt-core/src/import/workbook.rs) reads it with the **`calamine`** crate, which opens xlsx files and hands back each sheet as rows of cells. A cell is an enum:

```rust
enum Data { Empty, String(String), Float(f64), Int(i64), Bool(bool), DateTime(...), ... }
```

(simplified; the real one has a few more variants). This is an enum carrying data, as in lesson 3, so the importer uses `match` to handle each kind of cell.

`read_snapshots` walks down the rows of each snapshot sheet (the Archive tab, and tabs whose name is four digits) and keeps a little state as it goes:

- `snapshot_start(row)` recognises a date row. The date can be text after `Date:`, in the next cell, or a real date cell. It also looks for a `Conversion Rate` cell and takes the first non-empty value after it.
- `Columns::from_header(row)` recognises a header row (first cell `Name`) and records **which column** holds each field. It accepts the different names used over the years (`Amount`, `Value` or `Value (CAD)`). This is how both layouts are read with one piece of code: positions are found by name, never hard-coded.
- Every row after that is an account row, until the next date row.

Anything odd is either an error with the sheet name and row number (`bad(sheet, i, ...)`), or a warning collected in `Workbook::warnings` to show the person importing. A header row with no date row above it is an error, for example. The importer never quietly guesses.

## 3. From float cells to exact decimals

An xlsx file stores every number as a binary floating-point value, the type lesson 1 warned about. So the importer can't avoid floats entirely. What it can do is never do arithmetic with them:

```rust
Some(Data::Float(x)) => parse_decimal("number", &x.to_string())
```

Rust's `to_string()` on a float produces the **shortest text that reads back as exactly the same float**. A cell typed as `1250.40` is stored as the nearest float, slightly off, but its shortest text is `"1250.4"` again. That text is then parsed into a `Decimal` with the strict `parse_decimal` from lesson 3. So each cell comes back as the number as it was typed, and from then on everything is exact.

There's one place floats still show through. The spreadsheet's own totals (the History tab) were added up with floats inside the spreadsheet, so they can be off in the last decimal places. That's why `HISTORY_TOLERANCE` in `mod.rs` lets NeWT's total differ from the History tab's by up to a cent and still count as a match.

(The float in that code line doesn't break the "no floats" check from lesson 3. `x` comes from calamine's type and never gets a type name written in NeWT's code.)

## 4. The map: a decision you make, written down

Account names drifted over twelve years: "12 Main" became "12 Main St.", and an account number appeared in brackets. Matching those up is a judgement call, and getting it wrong would quietly corrupt years of history. So the importer doesn't decide. It proposes, and you confirm, in a **map file**.

`propose_map` in [`map.rs`](../../crates/newt-core/src/import/map.rs) groups rows whose names look alike. `match_key` lowercases a name, drops punctuation and trailing street words ("St", "Road", ...) and joins the words, so `"12 Main St."` and `"12 Main"` get the same key. For each group it guesses the account type from the spreadsheet's Type and Sub type columns, and the currency and institution from the newest row. The result is written as TOML, which looks like this (made-up names):

```toml
[[account]]
name = "12 Main St."
type = "Property"
currency = "CAD"
rows = ["12 Main", "12 Main St."]
loan_name = "12 Main St. Mortgage"
loan_type = "Mortgage"

[[account]]
name = "Example Broker TFSA"
type = "Investment"
currency = "CAD"
tax_treatment = "TFSA"
rows = ["Example Broker TFSA"]
```

You open it, merge or split accounts by moving names between `rows` lists, fix types and tax treatments, and only then import. The file names real accounts, so **it lives outside the repository**, like the spreadsheet.

The map file can also hold **corrections** (drop or fix a row that is wrong in the spreadsheet itself) and **accepted differences** (a History total you've checked and accept doesn't match). Both are written down with a note, so the reason survives.

### `serde`: Rust structs to and from text

The file format is handled by **`serde`**, Rust's standard library for converting data to and from formats like JSON and TOML. You describe the shape with a struct, and derive macros write the conversion code:

```rust
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MappedAccount {
    pub name: String,
    #[serde(rename = "type")]
    pub type_name: String,
    pub currency: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub institution: Option<String>,
    pub rows: Vec<String>,
    ...
}
```

- `Deserialize` writes the code to read this struct from text, and `Serialize` writes the code to write it.
- `rename = "type"`: the file says `type`, but `type` is a keyword in Rust, so the field is `type_name`.
- `default` and `Option`: the key may be left out of the file.
- `skip_serializing_if = "Option::is_none"`: don't write empty optional keys, so the file stays short.
- `deny_unknown_fields`: a misspelled key such as `curency` is an error, not silently ignored. In a file that controls how your history is imported, a typo should stop you.

Reading the file is then one call, `toml::from_str(text)`, followed by `map.check()`, which checks the things a format can't: no spreadsheet name in two accounts, valid currencies, loan fields given together.

## 5. Applying it: one transaction, safe to repeat

`import_workbook` in [`apply.rs`](../../crates/newt-core/src/import/apply.rs) takes a `&mut Writer`, so it can only run inside `db.write(...)`:

```rust
let report = db.write(|w| import_workbook(w, &book, &map))?;
```

That makes the whole import, years of accounts, check-ins, entries, FX rates and notes, a single transaction (lesson 4). If anything fails, for example a spreadsheet name that isn't in the map, nothing at all is saved.

It turns spreadsheet rows into NeWT records the way spec 001's mapping table says. A Cash row and an Investment row with the same name become one entry with a cash part and an invested part. An Asset row's Amount becomes the entry's book value, its Appreciation row is added on top to give the market value, and its Balance column (the loan) becomes an entry in a separate loan account. Each snapshot becomes a check-in with its USD to CAD rate.

It is also **idempotent**: running it again with the same workbook and map changes nothing. It looks for what's already there: accounts by name, check-ins by date, entries by account and date, FX rates by date and pair. And the core's write path skips any update where nothing changed (lesson 4). So the report's `changes_written` is 0 on a second run. If you edit the map and import again, it moves entries to the renamed account and removes ones the map no longer produces. The test `importing_twice_changes_nothing` checks the first property, and `renaming_an_account_and_importing_again_moves_its_entries` the second.

## 6. The command line with `clap`

Lesson 2 showed `clap` parsing `--version`. Spec 006 adds subcommands in [`newt-cli/src/main.rs`](../../crates/newt-cli/src/main.rs), and they're described with an enum:

```rust
#[derive(Subcommand)]
enum Command {
    /// Import the spreadsheet's history into the database.
    Import {
        /// The spreadsheet (.xlsx).
        workbook: PathBuf,
        #[arg(short, long)]
        map: PathBuf,
        #[command(flatten)]
        db: DbArg,
        #[arg(long)]
        check: bool,
    },
    ...
}
```

Each variant is a subcommand (`Import` becomes `newt-cli import`), each field is an argument, and the `///` comments become the `--help` text. A plain field is a required positional argument, `#[arg(long)]` makes `--check`, and `#[arg(short, long)]` allows both `-m` and `--map`. `#[command(flatten)]` reuses the `--db` option, defined once in `DbArg`, in several subcommands.

`main` then `match`es on the command and calls one function per subcommand. Each returns `Result<(), String>`, and `main` turns an error into a message on standard error and a failing **exit code** (`ExitCode::FAILURE`), so scripts and CI can tell the command failed. As the comment at the top says, no rules live here: each function parses, calls the core and prints.

When `--db` isn't given, the CLI uses the same `newt.db` the app will use, in the data folder named by the app's identifier (lesson 2).

## 7. Testing without the real data

The spreadsheet holds personal financial data and is never committed. So how is the importer tested in CI?

**A generated example workbook.** [`tests/support/example_workbook.rs`](../../crates/newt-core/tests/support/example_workbook.rs) builds a small spreadsheet in the real layout with the `rust_xlsxwriter` crate, writes it into a temporary folder, and deletes it afterwards. It's made-up data covering every row type in spec 001's mapping table: cash plus invested in one account, two currencies, a property with a loan and appreciation, a credit card that's sometimes in credit, a renamed account, an account that closes, and both layouts. `tests/import.rs` uses it for every import test. (`tests/support/` is a folder of shared test helpers. Cargo doesn't treat files in a subfolder of `tests/` as separate tests; each test file pulls them in with `mod support;`.)

**A golden test, local only.** [`tests/golden.rs`](../../crates/newt-core/tests/golden.rs) imports the real spreadsheet and checks every History total. It finds the files through **environment variables**:

```rust
let (Some(workbook), Some(map)) = (input("NEWT_WORKBOOK"), input("NEWT_IMPORT_MAP")) else {
    eprintln!("golden test skipped: set NEWT_WORKBOOK and NEWT_IMPORT_MAP to run it");
    return;
};
```

In CI the variables aren't set, so the test prints that it was skipped and passes. On your Mac, with the variables pointing at your spreadsheet and map, it runs for real. The data never enters the repository, but the test that proves the import is right does. (That's also the let-else from lesson 5, matching two `Option`s at once.)

A "golden" test compares a whole output against a known-good answer, here the 51 totals the spreadsheet already worked out.

## Recap

- Four steps: read, propose a map, import, compare. Only the import writes, in one transaction.
- The reader finds date rows and header rows, and locates columns by name, so it handles both layouts. Oddities are errors or warnings, never guesses.
- Float cells become exact decimals through their shortest text, with no arithmetic before that. A one-cent tolerance absorbs the spreadsheet's own float totals.
- The account map is a TOML file you confirm, read and written with `serde`, kept outside the repository.
- Re-running the import changes nothing; editing the map and re-running applies the change.
- `clap` subcommands from an enum; errors become a failing exit code.
- CI tests a generated example workbook; the golden test on the real spreadsheet runs only on your machine.

## Exercise: import your own history into a scratch database

This uses your real spreadsheet, so keep every file it makes **outside the repository**. A scratch database in `/tmp` keeps the app's real data folder untouched.

1. Run the import tests first, to see them pass on the example workbook: `cargo test -p newt-core --test import`.

2. Draft a map from your spreadsheet. Use your spreadsheet's real path, and write the map somewhere outside the repository, for example your Documents folder:

   ```
   cargo run -p newt-cli -- import-map path/to/NetWorthTracker.xlsx --out ~/Documents/newt-import-map.toml
   ```

3. Open the map file in an editor. Find an account that was renamed over the years and check that all its old names are in one `rows` list. Look at the types and tax treatments it guessed. Fix anything wrong.

4. Import into a scratch database and compare against the History tab:

   ```
   cargo run -p newt-cli -- import path/to/NetWorthTracker.xlsx --map ~/Documents/newt-import-map.toml --db /tmp/newt-trial.db --check
   ```

   Read the table it prints. Any row marked `<-- differs` is a place where the map (or the spreadsheet) needs a look.

5. Run the same import command again and look at `changes written` in the summary. Predict the number first. (It should be 0, as section 5 explains.)

6. Try `cargo run -p newt-cli -- history --db /tmp/newt-trial.db` to see your growth metrics, the same numbers the dashboard will chart.

7. Delete the scratch database when you're done: `rm /tmp/newt-trial.db`. Keep the map file if you like. It's what the real import into the app will use.

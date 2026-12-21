# Learning plan

Last updated: 21 Dec 2026. NeWT is also a way for its owner to learn. This doc lists what to learn, how lessons work, and which spec each lesson goes with. Lessons are written alongside the phase 1 build.

## Learning goals

| Area | What "learned" looks like |
| --- | --- |
| Rust | Can read and change `newt-core` without help: ownership and borrowing, enums and `match`, traits, error handling with `Result`, modules and crates, tests |
| Application architecture | Can explain why NeWT is local-first, how the UI, Tauri shell, core and database talk to each other, and how sync will work |
| Web front end | Can build a Svelte screen that calls a Tauri command and shows the result |
| Databases | Can read and write the schema and migrations, and explain transactions |
| Agentic development | Can write a spec in `docs/specs/` that an agent can complete with no other context, and review the result |
| Publishing | Can build installers for macOS, Windows and Ubuntu, sign them, and ship updates; knows what open sourcing involves |

## Lesson guidelines

- Short: readable in 10 to 15 minutes.
- Tied to code that was just written in this repository, with links to the files.
- Plain explanations of web and desktop concepts, without embedded analogies.
- Ends with one small exercise, done in the real codebase where possible.

## Format

Lessons are markdown files in [docs/lessons/](lessons/), numbered `NN-short-name.md`, with the index below. They are versioned with the code they explain, readable on GitHub and in any editor, and easy for an agent to write from a merged PR.

Each lesson has:

- a header line with the spec or doc it goes with, the reading time, and the next lesson,
- "What you'll learn" (three or four bullets),
- short numbered sections that link to the real files,
- a recap,
- one exercise, in the real codebase where possible.

A small interactive page or diagram can be added to a lesson when a concept is easier to see than to read, but the markdown file stays the lesson.

## Running things in the exercises

NeWT has two programs. The desktop app, **NeWT**, runs from `app/` with `npm run tauri dev`. The command-line tool, **`newt-cli`**, runs from the repository root with `cargo run -p newt-cli -- <command>` (for example `cargo run -p newt-cli -- history`). Exercises that show `newt-cli ...` mean that `cargo run` form.

## When lessons are written

- A lesson goes with a spec. Each spec's **Lesson** section names it.
- The lesson is written once that spec's PR has merged, so it can link to real code. It goes in its own small PR, which keeps lesson work off the builder's files and lets lessons run in parallel with the build.
- Lesson 1 needs no code, so it was written before the build started.
- The agent that writes a lesson owns it: it opens the PR, waits for CI to pass and merges it without the owner's approval, then tells the owner the lesson is ready to read. The owner reads lessons to learn, not to review them, and their questions feed back into the lesson.

## Lessons

| # | Goes with | Topic | Status |
| --- | --- | --- | --- |
| 1 | [ARCHITECTURE.md](ARCHITECTURE.md) | [How NeWT fits together](lessons/01-how-newt-fits-together.md): local-first vs hosted, a desktop app with a web UI (webview, Tauri, commands), the four layers, one SQLite file. Exercise: install Rust, see why money isn't a float | Written |
| 2 | Spec 003, repository scaffold | [The scaffold, file by file](lessons/02-the-scaffold.md): every file and whether you edit it, Cargo packages, crates and the workspace, the first Rust code line by line, one Tauri command end to end, what CI checks. Exercise: build, break a test, read the failure | Written |
| 3 | Spec 004, core types and storage | [Rust through NeWT's types](lessons/03-rust-through-newts-types.md): modules, newtypes that can't be invalid, `Result`, `Option` and `?`, enums and `match`, traits, ownership and borrowing, macros, `thiserror`, `Decimal`. Exercise: try to build an invalid `Ownership` | Written |
| 4 | Spec 004, core types and storage | [SQLite, transactions and the change log](lessons/04-sqlite-and-the-change-log.md): inside `newt.db`, the schema, migrations, `Db::write` and rollback, closures and lifetimes, the sealed write path, the change log and its clock. Exercise: open a `newt.db` with `sqlite3` | Written |
| 5 | Spec 005, calculations | [Net worth math with traits, iterators and tests](lessons/05-net-worth-math.md): the `Queries` trait, collections, iterator chains and closures, `partition_point`, let-else, rounding after division, caching closures, unit vs integration tests. Exercise: write your own worked example | Written |
| 6 | Spec 006, spreadsheet import | [Importing messy real-world data](lessons/06-importing-messy-data.md): reading a sheet laid out for people with `calamine`, float cells to exact decimals, the map file with `serde`, one idempotent transaction, `clap` subcommands, the example workbook and the golden test. Exercise: import your own history into a scratch database | Written |
| 7 | Spec 007, app shell and accounts | [How the UI talks to Rust](lessons/07-how-the-ui-talks-to-rust.md): core, shell and UI roles, one Save end to end, JSON with `serde`, types generated by `tauri-specta` behind an optional feature, shared state with a `Mutex`, errors that name a field. Exercise: add a command and watch the TypeScript follow | Written |
| 8 | Spec 007, app shell and accounts | [Svelte screens](lessons/08-svelte-screens.md): HTML, CSS and JavaScript, `.svelte` components and props, SvelteKit routes and the layout, runes (`$state`, `$derived`, `$effect`), template blocks, binding and forms, testing with a fake core. Exercise: change a screen and watch the tests | Written |
| 9 | Spec 009, FX rates | [Calling a web API from Rust](lessons/09-calling-a-web-api.md): HTTP requests and responses, `ureq` with OS-native TLS, JSON into exact decimals, blocking vs async, a trait that hides the network so tests use a saved sample, designing for offline. Exercise: fetch a real rate | Written |
| 10 | Spec 010, update all | [Small saves, and a snapshot that's just a date](lessons/10-small-saves-and-snapshots.md): why the screen was redesigned, a migration that removes old data, a snapshot stored as only a date, checking and saving one row in a transaction, Undo as a new logged write, Balance unchanged as a copied entry, marking many in one write with an Undo that checks before deleting, "what if" on a cloned ledger, state kept per row in the page, answers that arrive out of order, a network call on a background thread. Exercise: watch a save and an undo in the change log, then break guards and find an untested one | Written |
| 11 | Spec 011, dashboard and charts | [Charts, and who decides what they show](lessons/11-charts.md): the core picks the dates and words every figure, `charts.ts` maps fields to an ECharts option, ECharts draws; values as exact strings and the one deliberate float (axis ticks); a `BTreeSet` of dates and leaving out a date with a missing rate; escaping tooltip HTML; colours from CSS variables; a library that owns a DOM element (create, update, resize, dispose); one file imports ECharts; testing with `vi.mock`. Exercise: check a chart point with `newt-cli networth`, then break stacking and the range start | Written |
| 12 | Spec 008, export and backup | [Backup, restore and export: files you can trust](lessons/12-backup-restore-export.md): backup vs export, writing a file safely (temporary name, flush, rename), the write-ahead log and `VACUUM INTO`, daily backups on a thread and pruning, restore with a safety copy and SQLite's online backup API, device-only settings, exact exports with a hand-written `Serialize`, CSV for spreadsheets, Tauri plugins and capabilities, round-trip and golden-file tests. Exercise: back up, change, restore and undo on a practice database, then break pruning | Written |
| 13 | Spec 013, editing the type and tax treatment lists; spec 014, the Snapshots screen | [Editing a list without breaking history](lessons/13-editing-lists-safely.md): renaming by ID and names as references outside the database, locking an edit that changes what stored data means, swap then renumber `1..n` in one transaction (struct update syntax), two guards on one rule, soft delete, deleting a row others point at (refuse, cascade or unlink, and why `ON DELETE` can't help with soft deletes), one Svelte component for two lists and lifting state up. Exercise: edit the lists in the app, then unlock the category and find the write path's second guard, then look at snapshots others point at and remove the unlink | Written |
| 14 | Spec 015, account names | [Knowing which account is which](lessons/14-account-identity-in-imports.md): identity without IDs (name + institution + last 4 digits as a composite key), matching in two passes with a `taken` list and refusing to guess, renames as `previous_names` instead of IDs, comparing by ID once matched, whole-word text rules. Exercise: rename an account in a scratch import with and without `previous_names`, then break each matching pass | Written |
| 15 | Spec 017, holdings and allocation data model | [Modelling what an account holds](lessons/15-modelling-holdings.md): adding tables without disturbing readers, a tree of categories with `parent_id`, holdings as statement values instead of quantity times price, parts kept as the balance record and written from holdings (a stored derived value and what makes it safe), classifying every dollar so allocation adds up exactly, dated target sets. Design lesson: the code comes with specs 018 to 024. Exercise: work the spec's examples by hand with changed numbers | Written |
| 16 | Any time after spec 003 | Agentic workflow: writing specs, when the owner steps in (open questions, milestone checks), reviewer agents, CI as the guardrail | Planned |
| 17 | Before sharing with friends | Publishing: installers for macOS and Windows, signing, updates, licences | Planned |
| 18 | Sync (later) | Local-first sync, change messages, encryption | Planned |

Lessons are numbered in the order they are expected to be written, following the build order in [PHASE_1_PLAN.md](PHASE_1_PLAN.md). The numbering may shift if specs are split.

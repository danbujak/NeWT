# Learning plan

Last updated: 19 Dec 2026. NeWT is also a way for its owner to learn. This doc lists what to learn, how lessons work, and which milestone each lesson goes with. The format is still open (see [NEXT_STEPS.md](NEXT_STEPS.md), step 4).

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

## Format options (undecided)

| Option | Pros | Cons |
| --- | --- | --- |
| Markdown files in `docs/lessons/`, one per milestone | Versioned with the code, easy for agents to write, readable on GitHub | Static |
| Walkthrough comments in a PR | Right next to the change | Hard to find later |
| A small interactive page per lesson | Can include quizzes and diagrams | More work to make and keep current |

Leaning: markdown in `docs/lessons/`, numbered (`01-rust-and-the-data-model.md`), with an index here.

## Planned lessons

| # | Milestone | Topic |
| --- | --- | --- |
| 1 | Data model | Rust basics through NeWT's types: structs, enums, `Decimal`, why not floats |
| 2 | Core storage | SQLite, migrations and transactions with `rusqlite`; the change log |
| 3 | Net worth math | Traits, iterators and tests; the spreadsheet golden test |
| 4 | Tauri shell | How a desktop app with a web UI works: webview, commands, generated types |
| 5 | Svelte UI | Components, state and calling the core; charts |
| 6 | Agentic workflow | Writing specs, reviewing agent PRs, CI |
| 7 | Publishing | Building and signing installers for three platforms, updates, licenses |
| 8 | Sync (later) | Local-first sync, change messages, encryption |

## Lessons written

None yet.

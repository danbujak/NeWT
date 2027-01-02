# Working in this repository

This file is for anyone, human or AI agent, picking up work on NeWT with no other context. Everything needed to do the work is in this repository. If something you need is missing, add it to the docs as part of your change.

## Read first

1. [README.md](README.md): what NeWT is and the phase plan.
2. [docs/CONTEXT.md](docs/CONTEXT.md): who it's for, goals, constraints, and how to explain things to the owner.
3. [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md): how the app is built.
4. [docs/DECISIONS.md](docs/DECISIONS.md): what has been decided and why. Don't reopen a decision without saying so.
5. The spec for your task in [docs/specs/](docs/specs/), if there is one.

Read as needed: [docs/REQUIREMENTS.md](docs/REQUIREMENTS.md), [docs/NEXT_STEPS.md](docs/NEXT_STEPS.md), [docs/OPEN_QUESTIONS.md](docs/OPEN_QUESTIONS.md), [docs/BACKLOG.md](docs/BACKLOG.md), [docs/SPREADSHEET.md](docs/SPREADSHEET.md), [docs/LEARNING.md](docs/LEARNING.md).

## Hard rules

- **Nothing from the owner's real data, ever. This repository is public.** No value taken from the owner's spreadsheet, database, statements or screenshots goes into code, comments, tests, docs, mockups, images, commit messages, branch names, or PR titles, descriptions and comments. That includes balances and targets (**rounded or as an "example" too**), account and institution names, account number digits, addresses, vehicles, employers, people's names and their figures, and home folder paths. Invent every example ("12 Main St.", "Example Bank", round numbers that match nothing real); never start from a real value and change it. Never commit statements, spreadsheets or database files (`.gitignore` blocks the usual types; don't work around it). Pushed commits and PR text stay readable even after they are changed, so check **before** pushing: read your diff and message, and where a private list of real terms exists, turn on the pre-push hook once per clone with `git config core.hooksPath .githooks` (the list is described at the top of [.githooks/pre-push](.githooks/pre-push)).
- **No secrets.** API keys live in the OS keychain or in an untracked `.env`. Never in code or docs.
- **Docs stand alone.** Write docs as normal project documentation. Never refer to chats, conversations, threads, sessions, or "as discussed". State the fact or decision itself.
- **Money is exact.** Use `rust_decimal::Decimal` with a currency (the `Money` type). Never `f32` or `f64` for money, including in tests and in TypeScript (pass amounts as strings).
- **All rules live in `newt-core`.** The Tauri shell, CLI and UI only call the core. No business logic in Svelte or in Tauri commands.
- **Every write is logged.** Each write to the database goes through the core's write path, which inserts the record and a `changes` row in the same transaction. IDs are UUIDv7.
- **Cross-platform.** Target macOS and Windows (Ubuntu may come back later, so keep code portable). Use `std::path` and Tauri's path APIs, never hard-coded paths or path separators.

## How work flows

NeWT uses spec-driven development. Each piece of work goes through these steps:

1. **Spec.** A feature or phase gets a spec in `docs/specs/` (copy [TEMPLATE.md](docs/specs/TEMPLATE.md)). Open questions that change what the user sees or how their data is stored or handled are answered by the owner before it is marked Ready. A spec with no open question of that kind is Ready as soon as it is written; smaller unclear points are decided by the agent and recorded in the spec (see "Working without waiting on the owner" below). **Every change in behaviour, even a small tweak, either gets a new spec or updates the existing spec it touches**, in the same PR as the code. Together the specs describe the whole app well enough to rebuild it from them alone. `docs/REQUIREMENTS.md` stays the high-level summary. Only a fix that brings the code back in line with what a spec already says needs no spec change.
2. **Plan, then build.** Before writing code, the agent works out how it will implement the spec: files to add or change, types and tables, tests, and anything the spec leaves unclear. The plan goes in the PR description. The owner approves it first only when the spec raises an open question.
3. **One spec, one branch, one PR.** Keep each PR small enough to review in one sitting. If a spec is too big for that, split it into smaller specs. Open the PR against `main`, link the spec, and describe what changed and how it was tested. Squash merge.
4. **Tests and CI are the guardrail.** The work is done when its acceptance criteria are met and tests prove it. Add tests with the code. CI runs formatting, lint and tests on every PR and must be green. Never skip or disable a test to get green. The one exception is automatic: a PR that changes only Markdown files (`docs/**/*.md` and top-level `*.md`) skips the Rust, UI and app-build jobs, because nothing reads those files. Its CI is then green within a minute or so, and the agent merges it at once without waiting on app tests. A PR that touches anything else, including images or mockups under `docs/`, runs the UI checks and the Rust checks on Ubuntu. A push to `main` runs only the Rust checks. The macOS Rust checks and app build run once a night and on demand, because macOS runners queue for many minutes. Windows checks are paused until NeWT is more stable (see the backlog), and a Windows installer is built only on request (`windows.yml`); keep code portable all the same. **When CI on `main` goes red, fixing it comes before any new work:** open a small fix PR straight away. That includes the nightly macOS run, so before starting work check the newest run on `main` started by the schedule or by hand (`gh api 'repos/danbujak/newt/actions/workflows/ci.yml/runs?branch=main&per_page=100' --jq '[.workflow_runs[]|select(.event=="schedule" or .event=="workflow_dispatch")][0]|[.conclusion,.html_url]'`); if it failed only because no macOS runner was assigned, start the workflow again on demand.
5. **Review.** A fresh reviewer agent reviews the PR first (for example with `/code-review`). The owner reviews at each milestone (see below).
6. **Docs and decisions stay current** in the same PR (see below).

**Working without waiting on the owner.** The owner's time is the scarcest resource, so agents stop for the owner only where the owner's judgment matters:

- **Specs approve themselves unless they raise a real question.** Most of a spec follows from decisions already made (the data model, the mockups, the phase plan). If a spec has no open question that changes what the user sees or how their data is stored or handled, it is marked Ready and built straight away.
- **Make calls within existing decisions.** When something is unclear but a choice fits the decisions already recorded, pick the option you would recommend, record it in `docs/DECISIONS.md` (or the spec) with the reason, and keep going.
- **Batch real questions.** Questions that truly need the owner are collected into one message, each with a recommended answer. Work that doesn't depend on them carries on.
- **Don't wait on CI; let GitHub merge.** Each check of a running PR re-reads the whole thread, which is where most tokens go. Once the reviewer's findings are fixed, turn on auto-merge (`gh api repos/danbujak/newt/pulls/<n>/ccr/auto_merge -X PUT -f merge_method=squash`), end the turn, and come back only if a check fails or a comment needs an answer. GitHub merges the PR when the required check `CI result` passes. Never loop on short waits.
- **Merge as you go.** The agent running the work squash merges a PR to `main` once CI is green and a fresh reviewer agent has reviewed it and its findings are fixed. The next spec builds on it. Anything the owner dislikes later is fixed in a follow-up PR; every change stays a reviewable PR and can be reverted.
- **The owner checks at milestones.** The owner tries the app at the end of each milestone in [PHASE_1_PLAN.md](docs/PHASE_1_PLAN.md), following the manual checks in its specs, rather than after every spec. Automated tests and the reviewer agent cover each PR.
- **Run independent work in parallel**, following the "Parallel work" rule below.
- **Report once.** When a run of work ends (a milestone is done, or everything left is blocked on the owner), send one summary: what merged, what was decided, and the questions that need an answer.

**Agent roles.** Separate agents by context, not by title:

- **Builder:** one agent per spec implements it end to end, writing the code and its tests together. Don't split test writing off to another agent.
- **Reviewer:** a separate, fresh agent that has not seen the builder's reasoning reviews each PR before it merges.
- **Planner (optional):** for a big spec, a read-only agent proposes the plan before building starts; the owner approves it only if the spec raises an open question.

Specialized subagents (defined in `.claude/agents/`, for example a migration reviewer or a spreadsheet import checker) are added only when the same need keeps coming up, not up front.

**Parallel work** is fine only when the pieces don't touch the same files, for example UI mockups alongside the data model. Otherwise, do them one after the other.

**Keep docs current in the same PR:**

- A choice that someone might later question: add a row to the top of `docs/DECISIONS.md` (it is append-only; supersede rather than edit).
- A change in what the app must do: update `docs/REQUIREMENTS.md`.
- A next step done or added: update `docs/NEXT_STEPS.md`.
- A project-wide question that can't be answered yet: add it to `docs/OPEN_QUESTIONS.md`; when it is answered, move the answer to `docs/DECISIONS.md` and remove the row. Questions about one spec stay in that spec.
- A new idea or work for later: add it to `docs/BACKLOG.md`.
- A change in structure or data flow: update `docs/ARCHITECTURE.md`.
- A spec's status changes: update it and the index in `docs/specs/README.md`.
- A spec with a **Lesson** section merges: write that lesson in `docs/lessons/` in a separate PR and update the index in `docs/LEARNING.md`. The agent merges a lesson PR itself once CI passes; lessons don't need the owner's approval (see `docs/LEARNING.md`).

**Ask, don't guess, on goal-changing choices.** If a spec leaves a real choice open (one that changes what the user sees or what data is stored), list it under the spec's open questions, with a recommendation, instead of picking silently, and keep working on whatever doesn't depend on it.

## Code conventions (once code exists)

- Rust: stable toolchain, `cargo fmt`, `cargo clippy -- -D warnings`, `cargo test` must pass. Errors with `thiserror` in libraries; no `unwrap()` outside tests.
- Tests go in `newt-core` first. The spreadsheet golden test runs locally only, because the spreadsheet is never committed; CI skips it when the file is absent.
- UI messages (notes, hints, banners, warnings, empty states): one short plain line that says what is so, such as "No asset class selected for account". Anything more that is still useful goes behind "Details..." (`app/src/lib/Details.svelte`); text that adds nothing is left out. What someone needs in order not to lose data (before a delete, restore or overwrite) stays visible without a click.
- Layout: things stay where they are. A view switch and the main buttons sit in the same place on every view of a page, and choosing an option never shifts the choices (so no bold on the selected one).
- Help: a change to what a screen does updates its topic in `app/src/lib/help.ts` in the same PR ([spec 046](docs/specs/046-help.md)).
- UI: SvelteKit + TypeScript, `svelte-check` must pass. Types for Tauri commands are generated by `tauri-specta`; don't hand-write them.
- Database: schema changes only through numbered migrations in `newt-core`. Never edit a migration that has shipped.

## Build and run

**Prerequisites:** Rust 1.95 or newer through [rustup](https://rustup.rs) (`rust-toolchain.toml` asks for current stable, but rustup doesn't fetch a newer stable on its own: run `rustup update stable` when a build says your Rust is too old), Node LTS (version in `app/.nvmrc`), and Tauri's platform tools: Xcode Command Line Tools on macOS, or the Microsoft C++ Build Tools and WebView2 on Windows. See [Tauri's prerequisites](https://v2.tauri.app/start/prerequisites/).

From the repository root:

| Command | What it does |
| --- | --- |
| `cargo test --workspace` | All Rust tests, including the check that `app/src/lib/bindings.ts` is current |
| `cargo clippy --workspace --all-targets -- -D warnings` | Rust lint |
| `cargo fmt --all` | Format Rust code |
| `cargo run -p newt-cli -- rename-accounts <file.toml> --db <path>` | Rename many accounts in one logged write (keep the file outside the repository). See [spec 016](docs/specs/016-rename-accounts.md) |
| `cargo run -p newt-cli -- allocation --as-of <date> --targets --db <path>` | Net worth split by asset class, compared with the targets in force. Also `asset-classes`, `securities`, `holdings --account <name>` and `targets`. See [spec 018](docs/specs/018-holdings-core.md) |
| `cargo run -p newt-cli -- merge-accounts --from <name> --into <name> --dry-run --db <path>` | Fold one account into another with its history (a safety backup is written first unless `--dry-run`). See [spec 018](docs/specs/018-holdings-core.md) |
| `cargo run -p newt-cli -- restate-usd --through <date> --dry-run --db <path>` | Turn old CAD figures of USD accounts into USD, keeping each number (a safety backup is written first unless `--dry-run`). See [spec 034](docs/specs/034-restate-usd.md) |
| `cargo run -p newt-cli -- import-goals <file.toml> --dry-run --db <path>` | Bring in goal targets and past actuals (keep the file outside the repository). Without `--dry-run` a safety backup is written first; `--create-buckets` also creates buckets that aren't there. See [spec 029](docs/specs/029-goals.md) |
| `cargo run -p newt-cli -- projection --db <path>` | Show the projection chart's fields; with `--target`, `--saving` and the rest it saves them. See [spec 030](docs/specs/030-projections.md) |
| `cargo run -p newt-cli -- retirement --db <path>` | Show the retirement levels, sources and what money pays a year. See [spec 031](docs/specs/031-retirement-levels.md) |
| `cargo run -p newt-cli -- simulate --retire-at <age> --must <amount> --db <path>` | How often the money lasts under a retirement plan; `--save-plan` and `--save-result` keep them. See [spec 048](docs/specs/048-retirement-simulation.md) |
| `cargo run -p newt-cli -- import-retirement <file.toml> --dry-run --db <path>` | Replace the retirement levels and sources with a file's (keep the file outside the repository). Without `--dry-run` a safety backup is written first |
| `cargo run -p newt-cli -- add-income-rows <file.toml> --dry-run --db <path>` | Set up blank income rows to fill in; no amount is written or changed (keep the file outside the repository). Without `--dry-run` a safety backup is written first. See [spec 036](docs/specs/036-income.md) |
| `cargo run -p newt-cli -- import-income <file.toml> --dry-run --db <path>` | Bring in typed yearly income figures and lines; the listed years are replaced (keep the file outside the repository). Without `--dry-run` a safety backup is written first. See [spec 036](docs/specs/036-income.md) |
| `cargo run -p newt-cli -- import-past-mix <file.toml> --dry-run --db <path>` | Replace the past asset mix with a file's (keep the file outside the repository). `--dry-run` prints each past snapshot date before and after; without it a safety backup is written first. See [spec 040](docs/specs/040-past-mix.md) |
| `cargo run -p newt-cli -- fx fill --dry-run --db <path>` | Fetch a USD to CAD rate for every date that has none (a safety backup is written first unless `--dry-run`). See [spec 009](docs/specs/009-fx-fetch.md) |
| `cargo run -p newt-cli -- --version` | Run the `newt-cli` command-line tool |
| `cargo run -p newt-cli -- import-map <workbook.xlsx> -o <map.toml>` | Draft the spreadsheet import map (keep it outside the repository); then `import <workbook.xlsx> -m <map.toml> --check`, `networth --as-of <date>`, `history`, `accounts` and `growth`. See [spec 006](docs/specs/006-spreadsheet-import.md) |
| `NEWT_WORKBOOK=<xlsx> NEWT_IMPORT_MAP=<toml> cargo test -p newt-core --test golden` | The golden test on the real spreadsheet (local only; skipped when the variables are unset) |
| `cargo test -p newt-app -- --ignored write_bindings` | Regenerate `app/src/lib/bindings.ts` after changing a Tauri command |

From `app/` (run `npm install` once first):

| Command | What it does |
| --- | --- |
| `npm run tauri dev` | Run the desktop app with live reload |
| `npm run tauri build` | Build the desktop app and its installer for this platform |
| `npm run check` | Type check the UI (`svelte-check`) |
| `npm run test` | UI component tests (Vitest) |
| `npm run test:e2e` | UI flow tests (Playwright; run `npx playwright install chromium` once first) |

The Rust tests need `app/build/` to exist, because the Tauri crate embeds the built UI. Run `npm run build` in `app/` once, or create an empty `app/build/index.html`.

**Trying a build without building it.** CI builds the macOS app in the nightly run and keeps each build for 30 days (ad-hoc signed). A Windows installer is built only on request (below). On GitHub, open the Actions tab and pick the latest green run on `main` that lists the file you want under Artifacts on its Summary page (you must be signed in to GitHub). That is a run started by the schedule or by hand; to get the newest code at once, choose "Run workflow" on the CI workflow. Download `NeWT-macOS` and unzip it.

- **macOS:** the build is for Apple Silicon Macs only. Open the `.dmg` and drag NeWT.app into Applications. The app is ad-hoc signed but not notarized, so the first time you open it macOS says it can't verify the app and offers only Done or Move to Trash. Choose Done, then open System Settings > Privacy & Security, scroll to Security, and click **Open Anyway** next to the message about NeWT (it shows for about an hour after the blocked launch). Confirm with your password, and the app opens. Later launches open normally. If macOS instead says "NeWT.app is damaged and can't be opened" (for example with a build made before ad-hoc signing), remove the quarantine flag in Terminal with `xattr -dr com.apple.quarantine /Applications/NeWT.app` (or `xattr -cr`, which clears every extended attribute), then open it again.
- **Windows:** on the Actions tab choose "Windows installer", then "Run workflow"; download `NeWT-Windows` from that run, unzip it and run the `-setup.exe`. SmartScreen may warn about an unknown publisher: choose "More info", then "Run anyway".

## Explaining things to the owner

The owner is an experienced embedded engineer who is new to web and desktop development and is using this project to learn Rust, application architecture, agentic development and publishing. When explaining:

- Explain web and desktop concepts plainly and directly. **Don't use embedded analogies** (no "it's like an interrupt handler").
- Lead with what was built and why, then how. Keep it short.
- Point to the code or doc that shows the idea, and note when a change is a good subject for a lesson (see [docs/LEARNING.md](docs/LEARNING.md)).

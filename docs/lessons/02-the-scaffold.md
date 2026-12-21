# Lesson 2: The scaffold, file by file

Goes with: [spec 003](../specs/003-repo-scaffold.md) (repository scaffold and CI). Reading time: about 20 minutes. Next: lesson 3 (Rust through NeWT's types, spec 004).

## What you'll learn

- What every file in the repository is for, and which ones you edit by hand.
- How Rust code is organised: packages, crates, the workspace, and `Cargo.toml`.
- How to read NeWT's first Rust code, line by line.
- How one call travels from the Svelte page to `newt-core` and back.
- What CI checks on every pull request.

The scaffold has no features yet. It shows a window with "NeWT" and a version number. That small path, though, goes through every layer of the app, so it is the best place to learn what each file does before the real code arrives.

## 1. The map

The repository holds three kinds of files: the **Rust** side (built by Cargo), the **web UI** side (built by npm and Vite), and the **project plumbing** (git, CI, docs). Here is every file that matters, with what it does and whether you'd normally edit it.

| File | What it does | Edit by hand? |
| --- | --- | --- |
| **Rust side** | | |
| [`Cargo.toml`](../../Cargo.toml) | The workspace: lists the three Rust packages and the versions of shared dependencies | Yes |
| `Cargo.lock` | The exact version of every dependency, down to the last sub-dependency, so every machine builds the same thing | No: Cargo writes it. It is committed. |
| [`rust-toolchain.toml`](../../rust-toolchain.toml) | Tells `rustup` to use the stable Rust compiler, with the formatter (`rustfmt`) and linter (`clippy`) | Rarely |
| [`crates/newt-core/`](../../crates/newt-core/) | The core library, where every rule will live. Today: one function, `version()` | Yes, most of all |
| [`crates/newt-cli/`](../../crates/newt-cli/) | The command-line tool, `newt-cli`. Today: `newt-cli --version` | Yes |
| [`app/src-tauri/`](../../app/src-tauri/) | The Tauri shell: the Rust program that opens the window and answers the UI's commands | Yes |
| `target/` | Everything Cargo compiles goes here | No: ignored by git, safe to delete |
| **Web UI side** (all in `app/`) | | |
| [`package.json`](../../app/package.json) | The UI's dependencies and its `npm run ...` scripts | Yes |
| `package-lock.json` | The exact version of every npm package, like `Cargo.lock` | No: npm writes it. It is committed. |
| `.nvmrc` | Which Node.js version to use (24) | Rarely |
| [`vite.config.ts`](../../app/vite.config.ts) | Settings for Vite (the tool that builds and serves the UI), SvelteKit and Vitest | Sometimes |
| `tsconfig.json` | TypeScript settings | Rarely |
| [`src/app.html`](../../app/src/app.html) | The HTML shell every page is inserted into | Rarely |
| [`src/routes/`](../../app/src/routes/) | The screens. Each folder is a route; `+page.svelte` is the page itself | Yes, most of all |
| [`src/lib/bindings.ts`](../../app/src/lib/bindings.ts) | TypeScript functions for every Tauri command, generated from the Rust code | No: generated |
| [`tests/`](../../app/tests/) and `playwright.config.ts` | Flow tests that click through the UI in a real browser | Yes |
| `node_modules/`, `build/`, `.svelte-kit/` | Downloaded packages and build output | No: ignored by git |
| **Plumbing** | | |
| [`.github/workflows/ci.yml`](../../.github/workflows/ci.yml) | CI: the checks GitHub runs on every pull request | Sometimes |
| `.gitignore` | Files git must never pick up (spreadsheets, databases, secrets, build output) | Rarely |
| `.gitattributes` | Stores text files with Unix line endings on every platform, so Windows checkouts don't show every line as changed | Rarely |

Two rules of thumb. Files ending in `.lock` or `-lock.json` are written by tools and committed so builds are repeatable. Folders like `target/`, `node_modules/` and `build/` are output: you can delete them and they come back on the next build.

## 2. How Rust code is organised

A few words that Rust uses precisely:

- A **crate** is one unit the compiler builds. A **library crate** is code for other code to call (it starts at `src/lib.rs`). A **binary crate** is a program you run (it starts at `src/main.rs`, at a function called `main`).
- A **package** is a folder with a `Cargo.toml`. It holds one or more crates. People often say "crate" for both.
- A **workspace** is a set of packages built together, sharing one `Cargo.lock` and one `target/` folder.
- **Cargo** is Rust's build tool and package manager. `cargo build` compiles, `cargo test` builds and runs the tests, `cargo run` builds and runs a binary. Dependencies come from [crates.io](https://crates.io), Rust's public package registry.

NeWT's workspace has three packages:

```
newt-core   library   the rules            (crates/newt-core)
newt-cli    binary    the `newt-cli` tool  (crates/newt-cli)    depends on newt-core
newt-app    both      the desktop app      (app/src-tauri)      depends on newt-core
```

So NeWT has two programs you can run. The **desktop app**, called NeWT, is the window with the screens: start it from `app/` with `npm run tauri dev`. The **command-line tool**, `newt-cli`, runs in Terminal and is used for the spreadsheet import and quick checks: from the repository root, `cargo run -p newt-cli -- <command>` builds and runs it (for example `cargo run -p newt-cli -- --help`). Both use the same core and, by default, the same database.

Nothing depends on `newt-cli` or `newt-app`. That arrow direction is what keeps the core testable on its own.

### The root `Cargo.toml`

```toml
[workspace]
resolver = "3"
members = ["crates/newt-core", "crates/newt-cli", "app/src-tauri"]
```

`members` lists the packages. `resolver = "3"` picks the newest rules Cargo uses to choose dependency versions.

```toml
[workspace.package]
version = "0.1.0"
edition = "2024"
rust-version = "1.95"
license = "UNLICENSED"
publish = false
```

Settings every package shares, written once. The **edition** is a set of language rules (Rust 2024 is the newest); editions let Rust change syntax without breaking older code. `rust-version` is the oldest compiler that can build NeWT. `publish = false` stops anyone accidentally uploading these crates to crates.io.

```toml
[workspace.dependencies]
newt-core = { path = "crates/newt-core" }
clap = { version = "4", features = ["derive"] }
...
specta = { version = "=2.0.0-rc.29" }
```

Every dependency version is listed once here. `"4"` means "any 4.x version", while `"=2.0.0-rc.29"` means exactly that version: the specta crates are release candidates, so they are pinned to avoid surprise changes. `features` turn on optional parts of a crate (here, clap's `derive` macro, which you'll see below).

### A member's `Cargo.toml`

[`crates/newt-cli/Cargo.toml`](../../crates/newt-cli/Cargo.toml):

```toml
[package]
name = "newt-cli"
version.workspace = true      # "use the workspace's value"
...

[[bin]]
name = "newt-cli"             # the program's name (here the same as the package)
path = "src/main.rs"

[dependencies]
newt-core.workspace = true    # "use the version listed in the workspace"
clap.workspace = true

[dev-dependencies]
assert_cmd.workspace = true   # only needed to build the tests
```

`[dependencies]` are needed to build the program; `[dev-dependencies]` only for its tests.

## 3. Reading `newt-core`

The whole core today is [`crates/newt-core/src/lib.rs`](../../crates/newt-core/src/lib.rs):

```rust
//! NeWT's core library.
//!
//! Every rule in NeWT lives in this crate. ...
```

`//!` is a doc comment for the whole crate, and `///` is a doc comment for the item below it. `cargo doc --open` turns them into a website. A plain `//` is an ordinary comment.

```rust
/// The version of NeWT, shared by every crate in the workspace.
pub fn version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}
```

- `pub` makes the function visible outside the crate. Without it, `newt-cli` and the app couldn't call it.
- `fn version()` takes no arguments. `->` gives the return type.
- `&'static str` is "a reference to some text that lives for the whole program". `str` is text, `&` means borrowed (the caller gets to read it but doesn't own it), and `'static` says it never goes away, because the text is baked into the compiled program. Lesson 3 covers references and ownership properly.
- `env!(...)` is a **macro**; the `!` marks it. Macros run while compiling and write code for you. This one reads `CARGO_PKG_VERSION`, which Cargo sets from the `version` in `Cargo.toml`, and pastes it in as text. So "0.1.0" is fixed at build time.
- There is no `return` and no semicolon on the last line: in Rust, the last expression in a block is its value.

```rust
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_is_the_workspace_version() {
        assert_eq!(version(), "0.1.0");
    }
}
```

- `#[...]` is an **attribute**: a note to the compiler about the item below. `#[cfg(test)]` means "only compile this when building tests", so test code never ends up in the app.
- `mod tests { ... }` creates a **module**, a named section of code. `use super::*;` brings in everything from the parent module, so the test can call `version()`.
- `#[test]` marks a function as a test. `cargo test` finds and runs every one.
- `assert_eq!(a, b)` fails the test, printing both values, if they differ.

This is a **unit test**: it lives next to the code and tests it directly. Rust convention puts them at the bottom of the same file.

## 4. Reading `newt-cli`

[`crates/newt-cli/src/main.rs`](../../crates/newt-cli/src/main.rs):

```rust
use clap::Parser;

/// NeWT, the net worth tracker.
#[derive(Parser)]
#[command(name = "newt", version = newt_core::version(), about)]
struct Cli {}

fn main() {
    Cli::parse();
}
```

- `use clap::Parser;` brings the `Parser` trait from the `clap` crate into scope. (A **trait** is a set of functions a type can provide; lesson 5 covers them.)
- `struct Cli {}` declares a struct, a type with named fields. It has none yet; later specs add subcommands like `import`.
- `#[derive(Parser)]` asks clap's macro to write the code that turns command-line arguments into a `Cli`. That generated code handles `--help` and `--version` for free. `#[command(...)]` configures it: the version comes from `newt_core::version()`, and `about` uses the `///` comment above as the description.
- `main` is where the program starts. `Cli::parse()` reads the arguments; for `--version` it prints `newt-cli 0.1.0` and exits.

`newt_core::version()` is how you call a function in another crate: crate name, `::`, function name. Cargo turns the `-` in `newt-core` into `_` because `-` isn't allowed in Rust names.

[`crates/newt-cli/tests/cli.rs`](../../crates/newt-cli/tests/cli.rs) is an **integration test**. Files in a package's `tests/` folder are built as separate programs that use the crate from the outside, the way a user would. This one runs the real `newt-cli` program:

```rust
let output = Command::cargo_bin("newt-cli")
    .expect("the newt-cli binary is built")
    .arg("--version")
    .output()
    .expect("newt-cli runs");
```

`.expect("...")` means "this should have worked; if it didn't, stop with this message". It is fine in tests. In app code NeWT handles errors properly instead (the "no `unwrap()` outside tests" rule in AGENTS.md; `unwrap` is `expect` without a message).

## 5. Reading the Tauri shell

`app/src-tauri` is a package called `newt-app`. It has four Rust files and two config files.

**[`Cargo.toml`](../../app/src-tauri/Cargo.toml).** Two things stand out. First, it builds a library as well as a binary:

```toml
[lib]
name = "newt_app_lib"
crate-type = ["staticlib", "cdylib", "rlib"]
```

`rlib` is the normal Rust library format, used by `main.rs` and the tests. `staticlib` and `cdylib` are formats that iOS and Android apps load, which Tauri needs for its later mobile targets. Second, `[build-dependencies]` lists `tauri-build`, which is used by `build.rs`.

**[`build.rs`](../../app/src-tauri/build.rs).** A **build script**. Cargo compiles and runs it *before* compiling the package. `tauri_build::build()` reads `tauri.conf.json` and the capabilities and prepares the generated code the app needs.

**[`src/main.rs`](../../app/src-tauri/src/main.rs).** Three lines that matter:

```rust
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    newt_app_lib::run();
}
```

`main` just calls `run()` in the library. The attribute (with `#!`, so it applies to the whole file) says: in release builds, mark this as a Windows GUI program, so no black console window opens next to the app. `debug_assertions` is on in debug builds (`cargo build`) and off in release builds (`cargo build --release`).

**[`src/lib.rs`](../../app/src-tauri/src/lib.rs).** The shell itself. The command:

```rust
#[tauri::command]
fn app_version() -> String {
    newt_core::version().to_string()
}
```

`#[tauri::command]` turns an ordinary function into something the UI can call by name. It only calls the core: that is the "thin shell" rule. It returns a `String` (owned text that can be sent across to the UI) rather than `&'static str`, so `.to_string()` makes a copy.

The list of commands:

```rust
fn specta_builder() -> Builder<tauri::Wry> {
    Builder::<tauri::Wry>::new().commands(collect_commands![app_version])
}
```

Every command the UI may call is listed in `collect_commands![...]`. **tauri-specta** uses the same list to write `bindings.ts`. (`Builder<tauri::Wry>` is a type with a parameter in angle brackets, a **generic**; `Wry` is the name of Tauri's window and webview layer. You can read past it for now.)

Starting the app:

```rust
pub fn run() {
    let builder = specta_builder();

    #[cfg(debug_assertions)]
    if let Err(error) = export_bindings(&bindings_path()) {
        eprintln!("Could not write TypeScript bindings: {error}");
    }

    let result = tauri::Builder::default()
        .invoke_handler(builder.invoke_handler())
        .run(tauri::generate_context!());
    if let Err(error) = result {
        eprintln!("NeWT stopped with an error: {error}");
        std::process::exit(1);
    }
}
```

- In debug builds, it rewrites `bindings.ts` each time the app starts, so the TypeScript stays in step while you develop.
- `export_bindings` returns a `Result`: either `Ok(())` (success, with nothing to return) or `Err(error)`. `if let Err(error) = ...` runs the block only on failure. This is Rust's normal way of handling errors, with no exceptions; lesson 3 covers it.
- `tauri::Builder::default()` sets up the app, `.invoke_handler(...)` connects the command list, and `.run(...)` opens the window and keeps running until it closes.
- `tauri::generate_context!()` is a macro that reads `tauri.conf.json` while compiling. Unless the app is started with `npm run tauri dev`, it also embeds the built UI files from `app/build/` into the program, which is why the Rust build needs that folder to exist (see "Build and run" in AGENTS.md).

The tests at the bottom include one worth knowing: `bindings_are_current` generates the bindings into a temporary file and fails if they differ from the committed `bindings.ts`. If someone changes a command and forgets to regenerate, CI goes red. The fix is the command in its message.

**[`tauri.conf.json`](../../app/src-tauri/tauri.conf.json).** The app's settings: its name, its **identifier** `io.github.danbujak.newt` (a unique reverse-domain name; it also names the app-data folder where `newt.db` will live), the window size, the icons, and how to build the UI:

```json
"beforeDevCommand": "npm run dev",
"devUrl": "http://localhost:1420",
"beforeBuildCommand": "npm run build",
"frontendDist": "../build"
```

In development, Tauri starts Vite's dev server and points the window at `localhost:1420`, so the page reloads as you edit. For a release build, it builds the UI into `app/build/` and bundles those files.

**[`capabilities/default.json`](../../app/src-tauri/capabilities/default.json).** What the page in the window is allowed to ask Tauri for. `core:default` is a safe basic set. Later, when the app needs to open a file picker, for example, the permission for it gets added here. This is a security boundary: the UI can't reach anything that isn't granted.

## 6. One call, end to end

Here is `app_version` from screen to core and back.

1. [`app/src/routes/+page.svelte`](../../app/src/routes/+page.svelte) runs `commands.appVersion()`.
2. That function is in the generated [`bindings.ts`](../../app/src/lib/bindings.ts): `__TAURI_INVOKE<string>("app_version", ...)`. It knows the answer is a `string` because the Rust function returns `String`.
3. `invoke` (from Tauri's JavaScript package `@tauri-apps/api`) sends the command name and arguments, as JSON, out of the webview to the Rust process.
4. Tauri's invoke handler finds `app_version` in the list from `collect_commands!` and calls it.
5. `app_version()` calls `newt_core::version()`, which returns `"0.1.0"`.
6. Tauri sends the `String` back as JSON. `invoke` returns a **Promise**, JavaScript's way of saying "a value that arrives later".
7. The page's `{#await version}` block shows "Loading…", then "Version 0.1.0" when the Promise resolves, or an error message if it fails.

Every feature in NeWT will follow this same path, with bigger arguments and answers.

## 7. The web side, briefly

Lesson 8 covers Svelte properly. For now, what each piece does:

- **npm** is Node.js's package manager, the npm counterpart of Cargo. `npm install` downloads what `package.json` lists into `node_modules/`. `npm run <name>` runs a script from its `"scripts"` section; for example, `npm run tauri dev` runs the Tauri command-line tool, which starts both Vite and the Rust app.
- **Vite** builds the UI and serves it during development. [`vite.config.ts`](../../app/vite.config.ts) sets the dev server to port 1420 (the one `tauri.conf.json` expects) and uses SvelteKit's **static adapter**, which turns the app into plain files in `build/` with `index.html` as the entry point.
- **SvelteKit** maps folders to screens: `src/routes/+page.svelte` is the screen at `/`. Later, `src/routes/accounts/+page.svelte` will be the screen at `/accounts`. [`+layout.ts`](../../app/src/routes/+layout.ts) sets `ssr = false`, which means "render pages in the window, never on a server", since there isn't one.
- A `.svelte` file has three parts: a `<script>` with TypeScript, the HTML (with Svelte's `{#await}`, `{#if}` and similar blocks), and a `<style>` that applies only to this component.
- **Tests without Tauri.** The UI tests run in Node or in an ordinary browser, where there is no Rust process to answer `invoke`. So they fake it. [`page.test.ts`](../../app/src/routes/page.test.ts) uses Tauri's `mockIPC` to answer `app_version` with `"9.9.9"` and checks the page shows it. [`tests/fakes.ts`](../../app/tests/fakes.ts) does the same for the Playwright tests, which click through the built UI in Chromium.

## 8. What CI does

[`.github/workflows/ci.yml`](../../.github/workflows/ci.yml) tells GitHub Actions to run three **jobs** on every pull request and every push to `main`. Each job runs on a fresh virtual machine.

| Job | Runs on | Steps |
| --- | --- | --- |
| Rust | macOS and Windows | Install Rust, `cargo fmt --check` (formatting), `cargo clippy -- -D warnings` (lint, with every warning treated as an error), `cargo test` |
| UI checks and tests | macOS | `npm ci` (install exactly what `package-lock.json` says), `svelte-check` (types), Vitest, a static build, Playwright |
| App build | macOS and Windows | Build the real installers (`.dmg`, `.msi`, `.exe`) and attach them to the run for 7 days |

`strategy.matrix` is how one job runs on several machines. A red job blocks the merge, and AGENTS.md forbids skipping a test to get green. Because the app build job keeps the installers, you can download and try any PR's app from its CI run page without building it yourself (macOS builds are ad-hoc signed but not notarized, so the first launch must be allowed with Open Anyway in System Settings; the steps are under "Trying a PR's build" in [AGENTS.md](../../AGENTS.md)).

## Recap

- Three packages in one Cargo workspace: `newt-core` (library), `newt-cli` and `newt-app` (programs), and only the core holds rules.
- `Cargo.toml` describes; `Cargo.lock` pins; `target/` is output. The same goes for `package.json`, `package-lock.json` and `node_modules/` on the UI side.
- New Rust you've seen: `pub fn`, `&'static str` vs `String`, macros (`env!`, `assert_eq!`), attributes (`#[test]`, `#[cfg(test)]`, `#[derive]`), modules, `Result` with `if let Err`.
- One call: Svelte page, generated binding, `invoke`, Tauri command, core function, and back as JSON.
- CI checks formatting, lint, tests and builds on macOS and Windows for every PR.

## Exercise: build it, break a test, read the failure

You need Rust from lesson 1. Run `rustup update stable` first if you installed it a while ago (NeWT needs Rust 1.95 or newer).

1. In your clone, `git pull`, then from the repository root create the placeholder UI build the Rust side needs: `mkdir -p app/build && echo '<!doctype html>' > app/build/index.html`.
2. Run the core's tests only: `cargo test -p newt-core`. The first build takes a while because it compiles dependencies; later runs are fast. You should see `test tests::version_is_the_workspace_version ... ok`.
3. Run the command-line tool: `cargo run -p newt-cli -- --version`. Everything after `--` goes to the program instead of to Cargo. Try `-- --help` too, and find where the description text comes from.
4. Now break it. In the root `Cargo.toml`, change `version = "0.1.0"` to `"0.2.0"` and run `cargo test --workspace`. Before you look, predict which tests fail and which pass. Read the `assertion left == right failed` message and find the line it points to.
5. Put the version back to `0.1.0` and run the tests again to see them pass. (`git status` may show `Cargo.lock` changed while the version was different, because it records each workspace package's version. It goes back when you revert.)

The answer to step 4: the core's unit test fails, because it compares against the hard-coded `"0.1.0"`. The CLI test and the shell's `app_version` test pass, because they compare against `newt_core::version()` itself, which also became `0.2.0`. The bindings test passes too, since no command changed.

Optional, if you want to see the window: install Node 24 ([nodejs.org](https://nodejs.org)), then in `app/` run `npm install` and `npm run tauri dev`. Edit the `<h1>` in `+page.svelte` while it runs and watch the window update.

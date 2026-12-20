# Lesson 1: How NeWT fits together

Goes with: [ARCHITECTURE.md](../ARCHITECTURE.md), before any code exists. Reading time: about 12 minutes. Next: lesson 2 (repository scaffold, spec 003).

## What you'll learn

- What "local-first" means and what it changes compared with a website.
- How a desktop app can have a web page as its screen, and what Tauri does.
- The four layers of NeWT, and why all the rules sit in one Rust library.
- Where your data lives, and why it is a single file.

## 1. Two ways to build an app like NeWT

Most apps you use in a browser, such as online banking, are **hosted**. The screens are web pages served from a company's computers (servers). When you press Save, the page sends a request over the internet, a program on the server checks it and writes it to a database the company runs, and the page shows the answer. Your data lives on their machines. You need an account, and the app stops working when the server or your connection is down.

A **local-first** app flips this. The whole program and the database run on your own computer. Pressing Save writes straight to a file on your disk. There is no account, no server to keep running, and it works on a plane. The cost is that syncing between your own devices has to be designed on purpose instead of coming for free, and each friend installs the app instead of visiting a URL.

NeWT is local-first because the data is a full picture of someone's finances. Keeping it on their own machine means there is nothing to host, secure or pay for in phase 1. The decision and its trade-offs are the last row of [DECISIONS.md](../DECISIONS.md). The design copies [Actual Budget](https://actualbudget.org), an open source budgeting app built the same way; [CONTEXT.md](../CONTEXT.md#reference-design-actual-budget) lists what NeWT borrows from it. The term itself comes from the 2019 essay ["Local-first software"](https://www.inkandswitch.com/local-first/) by Ink & Switch, worth a skim later.

## 2. A desktop app whose screen is a web page

Drawing buttons, tables and charts is hard to do well once per platform (macOS and Windows each have their own toolkit, and Ubuntu may be added later). Web pages already solve it: HTML describes what is on the screen, CSS describes how it looks, and JavaScript (here TypeScript, which is JavaScript with type checking) reacts to clicks and updates the page.

So many modern desktop apps show a web page inside a normal window. The piece that renders a page inside an app is called a **webview**. Every operating system ships one: WKWebView on macOS (the engine behind Safari), WebView2 on Windows (based on Edge), and WebKitGTK on Linux.

**Tauri** is the framework that glues this together. A Tauri app is a Rust program that:

1. opens a native window with the OS webview inside it,
2. loads NeWT's web page from files bundled in the app (not from the internet),
3. lets that page call Rust functions, called **commands**, and get answers back.

Electron, the better known alternative used by VS Code, Slack and Actual Budget, does the same thing but ships its own copy of the Chromium browser inside every app. That is why Electron apps are often 100 MB or more, while Tauri apps are a few MB. NeWT picked Tauri for that and because its back end is Rust (see the "Tauri rather than Electron" row in [DECISIONS.md](../DECISIONS.md)).

The page and the Rust side can't share variables directly; the webview keeps the page sealed off for safety. They talk by sending messages. The page calls `invoke("add_entries", { ... })`, Tauri turns the arguments into JSON text, hands them to the Rust function with that name, and sends the function's return value back as JSON. That boundary matters for NeWT in two ways:

- Money crosses it as **strings**, such as `"1250.00"`. JavaScript's only number type is a binary floating point number, which can't hold values like 0.10 exactly (the exercise below shows this). Keeping amounts as text until they reach Rust's `Decimal` type means no rounding ever happens in the UI.
- The TypeScript types for each command are **generated** from the Rust function signatures by a tool called `tauri-specta`. If a Rust command changes, the UI stops compiling instead of breaking at runtime.

One more term you'll see: the UI is built with **SvelteKit** as a **static** site. "Static" means the build turns the Svelte source into plain HTML, CSS and JavaScript files ahead of time, and Tauri bundles those files. No web server runs anywhere.

## 3. The four layers

Here is the whole app, from [ARCHITECTURE.md](../ARCHITECTURE.md#the-big-picture):

```
UI (Svelte, in the webview)      what you see; no rules
   │ invoke("add_entries", ...)
Tauri shell (Rust)               thin: turns commands into core calls, knows file paths
   │ plain Rust function calls
newt-core (Rust library)         every rule and all the money math
   │ SQL inside transactions
newt.db (one SQLite file)        the data
```

The important design choice is that **all the rules live in `newt-core`**, and the layers above it only call it. That is a hard rule in [AGENTS.md](../../AGENTS.md). Three reasons:

- **Testing.** `newt-core` is an ordinary Rust library. `cargo test` can check every calculation and every validation in seconds, with no window, no browser and no clicking. Most of NeWT's tests will live there.
- **Reuse.** The same core will sit behind more than one front end: the desktop app, a small command line tool (`newt-cli`) used for the spreadsheet import, and later a localhost web mode and the sync client. If a rule lived in a Svelte screen, each of those would need its own copy.
- **One place to look.** When a number looks wrong, there is only one place it could have been computed.

In Rust terms, a **crate** is one unit of compiled code: either a **library** (code other code calls, like `newt-core`) or a **binary** (a program you run, like the Tauri shell or `newt-cli`). A **workspace** is a folder that builds several crates together. Lesson 2 covers this in the real scaffold.

## 4. Where the data lives

Everything you enter goes into one file, `newt.db`, in the operating system's app-data folder (on a Mac, `~/Library/Application Support/io.github.danbujak.newt`, named after the app's identifier). It is a **SQLite** database.

Most databases you hear about (Postgres, MySQL) are separate server programs you install and connect to. SQLite is different: it is a library compiled into the app, and the whole database (every table, index and row) is a single ordinary file. NeWT bundles SQLite inside the app, so there is nothing for a friend to install. Backing up is copying a file. Lesson 4 looks inside that file.

SQLite still gives you the property that matters most for money: **transactions**. When you save an "update all" check-in, the core writes every new balance plus a log row for each change, and SQLite guarantees that either all of it lands on disk or none of it does, even if the laptop loses power halfway. ARCHITECTURE.md walks through that flow in ["How data flows"](../ARCHITECTURE.md#how-data-flows-an-update-all-check-in).

Two choices in the data model exist only so that sync can be added later without a rewrite:

- Every write also records a row in a `changes` table. Later, syncing two devices means sending each other these rows (encrypted).
- Record IDs are **UUIDv7**: 128-bit random IDs with a timestamp at the front. Two devices can create records offline at the same moment without ever picking the same ID, which a simple counter (1, 2, 3...) can't promise.

## Recap

- Local-first: app and data on your computer, no server; sync is a later, deliberate add-on.
- Tauri shows a web UI in the OS webview and lets it call Rust commands, with JSON messages in between.
- UI, shell, core, database. Only the core has rules, so it can be tested alone and reused.
- The data is one SQLite file with transactions, and IDs and a change log are chosen so sync can come later.

## Exercise: install Rust and see why money isn't a float

This also gets your Mac ready for the scaffold in spec 003.

1. Install the Rust toolchain with `rustup`, the official installer ([rust-lang.org/tools/install](https://www.rust-lang.org/tools/install)). On macOS, run `xcode-select --install` first if you've never installed the command line tools. Then check it worked: `rustc --version` and `cargo --version`.
2. Somewhere outside the NeWT repository, run `cargo new money-test` and open `money-test/src/main.rs`.
3. Replace its contents with:

   ```rust
   fn main() {
       let a: f64 = 0.10;
       let b: f64 = 0.20;
       println!("0.10 + 0.20 = {}", a + b);
       println!("equal to 0.30? {}", a + b == 0.30);
   }
   ```

4. Run it with `cargo run`. Before you do, guess the output.

You should see `0.30000000000000004` and `false`. A binary float stores 0.10 as the nearest fraction with a power-of-two denominator, which is slightly off, and the error shows up when you add. Over thousands of balances and currency conversions those errors can change a total by a cent. That is why NeWT stores money as `rust_decimal::Decimal`, which holds base-10 digits exactly. Lesson 3 replaces this program with the `Decimal` version.

Optional: open the browser's developer console (in Safari, enable the Develop menu in Settings > Advanced first) and type `0.1 + 0.2`. Same answer, which is why amounts travel to the UI as strings.

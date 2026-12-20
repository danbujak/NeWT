# Lesson 7: How the UI talks to Rust

Goes with: [spec 007](../specs/007-accounts-screens.md) (app shell and accounts screens), the Rust half. Reading time: about 18 minutes. Next: [lesson 8](08-svelte-screens.md) (Svelte screens, the other half of spec 007).

## What you'll learn

- How the code for one screen is split between the core, the Tauri shell and the UI.
- What happens, step by step, when you press Save on the account form.
- How `serde` turns Rust structs into JSON and back.
- How `tauri-specta` writes the TypeScript types, and how an optional Cargo feature keeps that out of the core.
- How the shell shares one open database between commands (managed state and a `Mutex`).
- How an error in the core ends up beside the right field on the form.

Lesson 2 followed the one-line `app_version` command. Spec 007 adds fifteen real commands, so this lesson looks at the same path again with real data going both ways.

## 1. Who does what

| Layer | Files | Its job |
| --- | --- | --- |
| Core: screens | [`crates/newt-core/src/screens/`](../../crates/newt-core/src/screens/) (`mod.rs`, `accounts.rs`, `entries.rs`, `groups.rs`) | Build exactly what each screen shows, and take each form's fields as typed text, check them and save them |
| Shell | [`app/src-tauri/src/lib.rs`](../../app/src-tauri/src/lib.rs) | One small `#[tauri::command]` per screen call, plus the open database |
| Generated | [`app/src/lib/bindings.ts`](../../app/src/lib/bindings.ts) | A typed TypeScript function for each command, and a type for each struct |
| UI | [`app/src/lib/*.svelte`](../../app/src/lib/) and [`app/src/routes/`](../../app/src/routes/) | Show what the core sent, send what the person typed (lesson 8) |

The new **screens** module is the interesting design choice. Rather than handing the UI raw `Account` and `Entry` records and letting it work out totals, groupings and formatting, the core returns structs shaped for one screen:

- **Reads** like `accounts_overview` return everything the accounts list shows, already grouped (by type then institution, for example), totalled, converted to the display currency and formatted.
- **Writes** like `save_account` take an `AccountInput`: the form's fields as the person typed them, all `String`s. The core parses them, checks them and saves through `Db::write`.

This keeps the rule from AGENTS.md, "no business logic in Svelte or in Tauri commands", without the UI having to know anything about money. Look at `Amount` in [`screens/mod.rs`](../../crates/newt-core/src/screens/mod.rs):

```rust
pub struct Amount {
    /// The exact amount, as a decimal string (`-1234.5`).
    pub amount: String,
    /// The ISO currency code.
    pub currency: String,
    /// Rounded to cents with thousands separators: `-1,234.50`.
    pub text: String,
}
```

The UI never does arithmetic on money. It shows `text` and `currency`, and the exact amount travels as a string (the "money is exact" rule, lesson 1). Even the rounding and thousands separators come from the core's `money_text`.

## 2. Pressing Save, step by step

Here's the whole trip when you save the account form.

1. **Svelte** ([`AccountForm.svelte`](../../app/src/lib/AccountForm.svelte)) calls the generated function with the form's current values:

   ```ts
   const saved = await commands.saveAccount($state.snapshot(input));
   ```

2. **`bindings.ts`** turns that into a Tauri `invoke`:

   ```ts
   saveAccount: (input: AccountInput, options?: InvokeOptions) =>
       __TAURI_INVOKE<string>("save_account", { input }, options),
   ```

3. **Tauri** serializes `{ input: {...} }` to JSON and sends it from the webview to the Rust process.

4. **The command** in [`lib.rs`](../../app/src-tauri/src/lib.rs) receives it, already turned back into a Rust `AccountInput` by `serde`:

   ```rust
   #[tauri::command]
   fn save_account(db: State<'_, Database>, input: AccountInput) -> Result<String, ScreenError> {
       db.with(|db| screens::save_account(db, &input))
   }
   ```

   One line: get the database, call the core. That's all a command ever does.

5. **The core**, in `screens::save_account`, parses each field (`parse_id`, `parse_currency`, `parse_percent` for "50" or "50%"), builds an `Account`, and saves it in one `db.write` transaction (lesson 4), where `store.rs` checks every rule from spec 001.

6. **The answer goes back.** On success, the new account's ID (`Ok(String)`) is sent back as JSON, and the `await` in Svelte gives the string. On failure, the `ScreenError` is sent back instead, and the `await` **throws** it, so the Svelte code's `catch` block runs.

So a Rust `Result<T, E>` becomes a JavaScript Promise that either resolves with `T` or rejects with `E`.

### Naming across the boundary

Rust names use `snake_case` and TypeScript uses `camelCase`. Tauri converts **command argument names** for you: the Svelte side passes `displayCurrency`, and the Rust parameter is `display_currency`. The **fields inside structs** are not converted: `AccountInput` has `type_id` on both sides. You can see both in `bindings.ts`.

## 3. `serde`: structs to JSON and back

Lesson 6 used `serde` for the TOML map file. Here it does the same job for JSON:

```rust
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct AccountInput {
    pub id: String,
    pub name: String,
    pub institution: String,
    pub type_id: String,
    ...
}
```

`Serialize` lets the struct be written as JSON (needed for anything sent to the UI), and `Deserialize` lets it be read from JSON (needed for anything the UI sends). Read-only structs such as `Amount` only derive `Serialize`.

A few common shapes:

- a struct becomes a JSON object with the same field names;
- `Option<T>` becomes the value or `null`;
- `Vec<T>` becomes a list;
- an enum of plain names, like `Grouping`, becomes a string. `#[serde(rename_all = "snake_case")]` makes `Grouping::TypeInstitution` travel as `"type_institution"`.

Why are all of `AccountInput`'s fields `String`, even the ownership and the dates? Because the form sends exactly what was typed, including mistakes like `"fifty"`. If the field were a `Decimal`, a bad value would fail inside Tauri's JSON conversion with a generic message. As a `String`, it reaches the core, which can say "enter a percentage, for example 100 or 50" beside the right field.

## 4. `tauri-specta` and an optional feature

The TypeScript in `bindings.ts` is written by `tauri-specta` from the Rust signatures (lesson 2). For that, every struct that crosses the boundary must implement the `specta::Type` trait, which describes its shape.

But those structs live in `newt-core`, and the core shouldn't depend on a desktop-app tool: the CLI doesn't need it. The solution is a **Cargo feature**, an optional part of a crate that other crates can switch on. In [`crates/newt-core/Cargo.toml`](../../crates/newt-core/Cargo.toml):

```toml
specta = { workspace = true, optional = true, features = ["derive"] }

[features]
specta = ["dep:specta"]
```

and the desktop app's [`Cargo.toml`](../../app/src-tauri/Cargo.toml) switches it on:

```toml
newt-core = { workspace = true, features = ["specta"] }
```

In the Rust code, `cfg_attr` adds the derive only when the feature is on:

```rust
#[cfg_attr(feature = "specta", derive(specta::Type))]
```

Read it as "if the `specta` feature is on, add `#[derive(specta::Type)]`". When the CLI builds the core, the feature is off, and `specta` isn't even compiled.

In `specta_builder`, `.disable_serde_phases()` makes each Rust struct one TypeScript type, instead of separate types for sending and receiving. The comment above it explains the details.

## 5. One database, shared by every command

The app opens `newt.db` once, when it starts, and every command uses that same connection. Tauri calls this **managed state**: a value the app owns, which any command can ask for.

```rust
struct Database(Mutex<Result<Db, String>>);
```

Reading from the inside out:

- **`Result<Db, String>`**: either the open database, or the reason it couldn't be opened. If opening fails (a file from a newer NeWT, for example), the app still starts, and every command reports that reason instead of the app crashing at launch.
- **`Mutex<...>`**: a lock. Tauri can run commands on different threads, and a database connection can't safely be used by two threads at once. A `Mutex` lets only one thread at a time get at what's inside. Calling `.lock()` waits for its turn and returns a **guard**; when the guard is dropped, the lock is released. (Rust won't even compile code that shares a non-thread-safe value across threads without something like this.)
- **`Database(...)`**: a tuple struct wrapping it all, so it has its own type for Tauri to look up.

It's created in `setup`, which runs once at startup:

```rust
.setup(|app| {
    let db = match app.path().app_data_dir() {
        Ok(dir) => open_database(&dir),
        Err(error) => Err(format!("can't find this computer's app-data folder: {error}")),
    };
    app.manage(Database(Mutex::new(db)));
    Ok(())
})
```

`app.path().app_data_dir()` is Tauri's path API (the cross-platform rule in AGENTS.md): it gives the right folder for macOS or Windows, named after the app's identifier, the same folder the CLI uses. `app.manage(...)` hands the value to Tauri.

A command asks for it by adding a parameter of type `State<'_, Database>`. Tauri sees the type and passes the managed value in. The UI never sends it: notice that `bindings.ts` has no `db` argument.

`Database::with` wraps the lock and the open-or-not check, so each command is one line:

```rust
fn with<T>(&self, f: impl FnOnce(&mut Db) -> ScreenResult<T>) -> ScreenResult<T> {
    let mut guard = self.0.lock().map_err(|_| {
        ScreenError::general("the database is unavailable after an error: restart NeWT")
    })?;
    match guard.as_mut() {
        Ok(db) => f(db),
        Err(message) => Err(ScreenError::general(message.clone())),
    }
}
```

It's the closure pattern from `Db::write` (lesson 4) again. `.lock()` can fail only if another thread panicked while holding the lock (Rust calls this a **poisoned** mutex), and then the message asks you to restart.

### Which thread runs a command?

A command declared with plain `fn`, like all of these, runs on the app's **main thread**, the one that also draws the window. That's fine here: each one is a quick read or write of a local SQLite file. A slow command, such as fetching an FX rate over the network (lesson 9), should be declared `async fn` instead. Tauri then runs it on a background thread, so the window keeps responding while it waits. The update-all screen (spec 010) is where that will first matter.

## 6. From a broken rule to a message beside the field

Errors cross the boundary as a `ScreenError`:

```rust
pub struct ScreenError {
    /// The form field the message belongs beside, for example `name` or
    /// `parts.1.amount`. `None` for an error about the whole form or screen.
    pub field: Option<String>,
    pub message: String,
}
```

Lesson 3's `Error::Invalid` already carries a `field`, so the conversion is short:

```rust
impl From<Error> for ScreenError {
    fn from(error: Error) -> Self {
        match error {
            Error::Invalid { field, message } => ScreenError::field(field, message),
            other => ScreenError::general(other.to_string()),
        }
    }
}
```

Because of this `From`, `?` in the screens code turns any core error into a `ScreenError` automatically.

On the UI side, `fieldErrors` in [`api.ts`](../../app/src/lib/api.ts) turns the caught error into a map from field name to message, and the form shows each message beside its input (lesson 8). So when you save an account with no name, `required_name` in `store.rs` returns `Invalid { field: "name", message: "must not be empty" }`, and "must not be empty" appears under the Name box. The rule lives in one place, and the screen only places the message.

## 7. Testing each side of the boundary

- **Core:** [`crates/newt-core/tests/screens.rs`](../../crates/newt-core/tests/screens.rs) calls the screen functions directly with a real in-memory database and checks what each screen gets, plus every error and the field it names.
- **Shell:** the tests at the bottom of `lib.rs` check that commands use the opened database, that a database that failed to open is reported as an error, and (`bindings_are_current`) that `bindings.ts` matches the commands.
- **UI:** the component tests fake the core with Tauri's `mockIPC` (the `fakeCore` helper in [`testing.ts`](../../app/src/lib/testing.ts)). It answers each command with made-up data **and records every call**, so a test can check both what the screen shows and exactly what it sent, for example that the accounts list asked for `{ displayCurrency: 'CAD', grouping: 'type_institution', showClosed: false }`.

The one thing none of these run is the real window with the real core behind it, which macOS doesn't allow to be automated. That's what the manual check at the end of each milestone is for (PHASE_1_PLAN.md).

## Recap

- The core's `screens` module returns screen-shaped data and takes forms as typed text; amounts arrive formatted, with the exact value as a string.
- A command is one line: get the managed database, call the core.
- `invoke` sends JSON; `serde` converts it; `Result` becomes a Promise that resolves or throws.
- `tauri-specta` writes the TypeScript; an optional `specta` feature keeps it out of the CLI's build.
- `Mutex<Result<Db, String>>` in managed state: one connection, one command at a time, and a failed open reported instead of a crash.
- Plain `fn` commands run on the main thread; slow ones should be `async`.
- `ScreenError { field, message }` puts every rule's message beside the right field.

## Exercise: add a command and watch the types follow

You need the repository built (lesson 2's exercise). This adds a command only to see the machinery; don't commit it.

1. In [`app/src-tauri/src/lib.rs`](../../app/src-tauri/src/lib.rs), below `app_version`, add:

   ```rust
   /// How many accounts are open today.
   #[tauri::command]
   fn open_account_count(db: State<'_, Database>) -> Result<u32, ScreenError> {
       db.with(|db| {
           let overview = screens::accounts_overview(
               db,
               screens::today(),
               "CAD",
               screens::Grouping::TypeInstitution,
               false,
           )?;
           Ok(overview.open_count)
       })
   }
   ```

   (This only reads what the core already worked out, so it breaks no rule.)

2. Add `open_account_count,` to the list in `collect_commands![...]`.

3. Run `cargo test -p newt-app`. Before you do, predict which test fails. (`bindings_are_current`: the command changed, but `bindings.ts` wasn't regenerated. Its message tells you the command to run.)

4. Regenerate the bindings with `cargo test -p newt-app -- --ignored write_bindings`, then open `app/src/lib/bindings.ts` and find `openAccountCount`. Notice its type: a Promise of `number`, with no `db` argument, and your `///` comment copied in.

5. Change the return type in Rust from `u32` to `String` (and `Ok(overview.open_count)` to `Ok(overview.open_count.to_string())`), regenerate again, and see the TypeScript type change with it. That's the "UI and core can't drift apart" guarantee.

6. Undo everything: `git checkout app/src-tauri/src/lib.rs app/src/lib/bindings.ts`.

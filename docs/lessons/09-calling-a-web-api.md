# Lesson 9: Calling a web API from Rust

Goes with: [spec 009](../specs/009-fx-fetch.md) (FX rates from the Bank of Canada). Reading time: about 15 minutes. Next: [lesson 7](07-how-the-ui-talks-to-rust.md) (how the UI talks to Rust, spec 007), then [lesson 10](10-small-saves-and-snapshots.md) (update all, spec 010).

Lessons are numbered in the order the plan expected them, and spec 009 merged before spec 007, so this one comes out of order. It doesn't depend on lessons 7 or 8.

## What you'll learn

- What an HTTP request and response are, and how to read a web API's answer.
- How NeWT makes an HTTPS request with the `ureq` crate, and why it uses the operating system's security.
- How JSON from the API becomes exact decimals.
- How a trait hides the network, so the tests never touch the internet.
- How to design for being offline: every failure has the same answer, and nothing half-saved.

The code is in [`crates/newt-core/src/fx.rs`](../../crates/newt-core/src/fx.rs), the tests in [`crates/newt-core/tests/fx.rs`](../../crates/newt-core/tests/fx.rs), and the `newt-cli fx` commands in [`crates/newt-cli/src/main.rs`](../../crates/newt-cli/src/main.rs).

## 1. HTTP in five minutes

Every web page and web API works the same way: a **client** sends a **request** to a **server**, and the server sends back a **response**.

A request has:

- a **method**: `GET` to read something, `POST` to send something, and a few others;
- a **URL**: where to send it, for example `https://www.bankofcanada.ca/valet/observations/FXUSDCAD/json?start_date=2026-12-14&end_date=2026-12-18`. The part after `?` is the **query string**: named parameters, separated by `&`;
- **headers**: extra information, such as `User-Agent`, which names the program asking.

A response has:

- a **status code**: `200` means OK. Codes in the 400s mean the request was wrong (`404 Not Found`), and codes in the 500s mean the server failed;
- headers, such as `Content-Type: application/json`;
- a **body**: the data itself, here JSON text.

**HTTPS** is HTTP sent through an encrypted connection (TLS). The client also checks the server's **certificate**, a signed document proving the server really is `www.bankofcanada.ca`, against a list of trusted authorities kept by the operating system.

A **web API** is a server that answers with data for programs instead of pages for people. The Bank of Canada's API is called **Valet**. It's free, needs no account or key, and publishes one USD to CAD rate per business day, in a series named `FXUSDCAD`.

## 2. What the Bank of Canada sends back

A trimmed Valet answer looks like this (the saved sample in [`tests/data/valet-fxusdcad.json`](../../crates/newt-core/tests/data/valet-fxusdcad.json) has made-up rates in the same format):

```json
{
  "observations": [
    { "d": "2026-12-17", "FXUSDCAD": { "v": "1.3700" } },
    { "d": "2026-12-18", "FXUSDCAD": { "v": "1.3750" } }
  ]
}
```

**JSON** is a text format for data: `{ }` is an object with named fields, `[ ]` is a list, and values are text in quotes, numbers, `true`/`false` or `null`. Each observation has a date `d` and, under the series name, a value `v`.

The Bank sends the rate as **text** (`"1.3750"`), not as a JSON number. That's good news for NeWT: the digits can go straight into a `Decimal` with no float anywhere. `parse_observations` in `fx.rs` reads the body with `serde_json` into a general `serde_json::Value` (a Rust enum with one variant per kind of JSON value), walks it, and parses each `v` with `text.trim().parse::<Decimal>()`.

It's deliberately strict, in the same spirit as the importer (lesson 6). Any date or number it can't read, or a rate of zero or less, rejects the whole answer as `Unreadable`. A test even checks that a rate sent as a JSON number (`"v": 1.3`) is rejected, since that would mean a float. Only an observation with no value at all is skipped quietly: that's how Valet marks a day with no rate.

## 3. Making the request with `ureq`

NeWT uses the [`ureq`](https://docs.rs/ureq) crate, a small HTTP client. The setup in `BankOfCanada::with_base_url` uses a **builder**: a chain of calls that each set one option, ending in `build()`.

```rust
let tls = ureq::tls::TlsConfig::builder()
    .provider(ureq::tls::TlsProvider::NativeTls)
    .root_certs(ureq::tls::RootCerts::PlatformVerifier)
    .build();
let agent = ureq::Agent::config_builder()
    .tls_config(tls)
    .timeout_global(Some(TIMEOUT))
    .http_status_as_error(false)
    .user_agent(concat!("NeWT/", env!("CARGO_PKG_VERSION")))
    .build()
    .new_agent();
```

Builders are common in Rust because the language has no optional or named function arguments. Each option has a sensible default, and you only call the ones you want to change.

- **`NativeTls` and `PlatformVerifier`**: encryption and certificate checks come from the operating system (Security.framework on macOS, SChannel on Windows), using the certificates the OS already trusts. No TLS library is compiled into NeWT, and when Apple or Microsoft update their trusted list, NeWT gets the update. The comment in [`Cargo.toml`](../../crates/newt-core/Cargo.toml) explains the `ureq` features chosen for this.
- **`timeout_global`**: a request that takes over 15 seconds counts as unreachable, so the app never hangs on a bad connection.
- **`http_status_as_error(false)`**: a `404` comes back as a normal response, so NeWT can read the error message the Bank puts in its body.
- **`user_agent`**: names the program politely, as `NeWT/0.1.0`. `concat!` joins text while compiling.

The request itself, in `observations`:

```rust
let url = format!("{}/observations/{series}/json", self.base_url);
let mut response = self
    .agent
    .get(&url)
    .query("start_date", start.to_string())
    .query("end_date", end.to_string())
    .call()
    .map_err(|e| FetchError::Unreachable(e.to_string()))?;
```

`.get(&url)` starts a `GET` request, `.query(...)` adds query-string parameters (so you never build `?a=1&b=2` by hand), and `.call()` sends it and waits for the answer. Any failure to connect becomes `FetchError::Unreachable`. Then it reads the status code and body, and turns a non-2xx status into `FetchError::Refused` with the Bank's own message.

### Waiting for the answer: blocking or async

`call()` **blocks**: the thread stops and waits until the response arrives. Rust also has **async** code (functions marked `async`, run by a runtime such as `tokio`), which lets one thread juggle thousands of network requests at once. That matters for a web server. NeWT makes one request when you ask for a rate, so blocking code is simpler and does the job. When the desktop app calls this, the command has to run off the window's main thread, so the window stays responsive while it waits. Lesson 7 covers how Tauri commands do that.

## 4. Business days and the lookback window

The Bank publishes on business days only. A rate for Saturday has to be Friday's, and Christmas week can have several days in a row with none. `bank_rate_for` handles it by asking for a window instead of one day:

```rust
let start = date
    .checked_sub_days(Days::new(LOOKBACK_DAYS))
    .unwrap_or(FIRST_PUBLISHED)
    .max(FIRST_PUBLISHED);
let body = source.observations(USD_CAD_SERIES, start, date)?;
parse_observations(&body, USD_CAD_SERIES)?
    .into_iter()
    .rfind(|(published, _)| *published <= date && *published >= start)
    .ok_or_else(|| FetchError::NotPublished { date }.into())
```

It asks for the 14 days up to the date and takes the latest observation in that window. `rfind` searches from the end of the list. The rate is then stored under the day it was **published**, not the day asked for, so a Saturday request saves Friday's rate dated Friday, which is the truth. The net worth math (lesson 5) already uses the latest rate on or before a date, so Saturday picks it up.

`FIRST_PUBLISHED` (3 January 2017) is when this series starts. For any earlier date, NeWT doesn't even send a request: it says the rate isn't published and asks you to type it. Your history from before 2017 has rates from the spreadsheet import anyway.

## 5. Hiding the network behind a trait

Tests that call the real Bank of Canada would be slow, would fail without internet, and would get different rates every day. So the network sits behind a trait:

```rust
pub trait RateSource {
    fn observations(&self, series: &str, start: NaiveDate, end: NaiveDate)
        -> Result<String, FetchError>;
}
```

`BankOfCanada` implements it with real HTTP. Everything above it takes `&impl RateSource` (lesson 5), so it works with any source:

```rust
pub fn fetch_usd_cad(db: &mut Db, source: &impl RateSource, date: NaiveDate) -> Result<Fetched>
```

The tests in [`tests/fx.rs`](../../crates/newt-core/tests/fx.rs) implement the trait with `Sample`, which serves the saved JSON file (loaded with `include_str!`, as migrations are in lesson 4) and records each window it was asked for. Tests can then check, for example, that a date before 2017 sends no request at all. Giving code its dependencies from outside like this, instead of letting it create them itself, is often called **dependency injection**.

One detail: `observations` takes `&self`, a shared borrow, but `Sample` wants to record each request, which is a change. Rust's answer is `RefCell`, which allows changing a value through a shared reference and checks the borrowing rules while the program runs instead of when compiling. You'll see it in test fakes like this one.

The real HTTP code is tested too, without the internet. `serve_once` starts a tiny web server on `127.0.0.1` (this computer only), on a port the OS picks, in a separate thread. The test points `BankOfCanada::with_base_url` at it and checks the exact request line it received, and that a `404` and "nothing listening" give the right errors.

## 6. Designing for offline

Every way a fetch can fail, `Unreachable`, `Refused`, `Unreadable` or `NotPublished`, ends its message the same way: **"type the rate instead"**. To the person using the app, the cause doesn't change what to do next, and the screen can offer one fallback: a box to type the rate. `newt-cli fx set --rate` is that fallback on the command line.

A failed fetch also **saves nothing**. `fetch_usd_cad` asks the Bank first, and only opens a `db.write` transaction once it has a good rate. The test `failed_fetches_save_nothing` checks it.

When it does save, it respects what's already there:

```rust
let (stored, outcome) = match existing {
    None => { w.save_fx_rate(&fetched)?; (fetched.clone(), FetchOutcome::Saved) }
    Some(old) if old.source != FxSource::BankOfCanada => (old, FetchOutcome::KeptExisting),
    Some(old) if old.rate == bank_rate => (old, FetchOutcome::Unchanged),
    Some(old) => { /* update it */ (new, FetchOutcome::Updated) }
};
```

The `if` after a pattern is a **match guard**: the arm only matches when the condition is also true. The arms are tried in order:

- nothing stored for that day: save it;
- a rate you typed or imported: **keep yours**, never overwrite it;
- the same Bank rate already stored: write nothing (fetching twice is harmless);
- a different Bank rate: the Bank revised it, so update the row and keep its ID.

Every stored rate carries its source, and `FxSource::label()` gives the tag the screens show next to a rate: "Bank of Canada, 2026-12-18" or "typed by hand, 2026-12-18".

Last, the errors join NeWT's own. `FetchError` has its own `thiserror` enum, and `Error` gets a `Fetch` variant with `#[error(transparent)]`, which means "show the inner error's message unchanged". A hand-written `impl From<FetchError> for Error` at the end of `fx.rs` lets `?` convert one into the other. That's the same job `#[from]` did in lesson 3, written out by hand.

## Recap

- A request is a method, a URL with a query string, and headers; a response is a status code, headers and a body.
- `ureq` with a builder: OS-native TLS and certificates, a 15-second timeout, error statuses read rather than thrown.
- Valet sends rates as text, so they go straight into `Decimal`; anything unexpected rejects the whole answer.
- A 14-day window finds the latest business day, and the rate is stored under the day it was published.
- `RateSource` hides the network: tests use a saved sample and a local server, never the internet.
- Every failure says "type the rate instead" and saves nothing. Your own rates are never overwritten.

## Exercise: fetch a real rate

This one needs the internet, and it uses a scratch database so your real one isn't touched.

1. See the raw API answer first, in Terminal (`curl` is a command-line HTTP client that comes with macOS). Use a recent week:

   ```
   curl "https://www.bankofcanada.ca/valet/observations/FXUSDCAD/json?start_date=2026-12-14&end_date=2026-12-18"
   ```

   Find the `observations` list, a date `d` and a value `v`. Notice the rates are in quotes.

2. Fetch a rate for a Saturday through NeWT. Before you run it, predict which date the saved rate will have:

   ```
   cargo run -p newt-cli -- fx fetch --date 2026-12-19 --db /tmp/newt-fx.db
   ```

   It prints the rate, `(Bank of Canada, 2026-12-18)` and `Saved.` Saturday's rate is Friday's, saved under Friday.

3. Run the same command again. It says `Already saved.` and writes nothing.

4. Override it with a rate of your own, then fetch again:

   ```
   cargo run -p newt-cli -- fx set --rate 1.5 --date 2026-12-18 --db /tmp/newt-fx.db
   cargo run -p newt-cli -- fx fetch --date 2026-12-19 --db /tmp/newt-fx.db
   cargo run -p newt-cli -- fx show --date 2026-12-19 --db /tmp/newt-fx.db
   ```

   The fetch says `Kept: the Bank of Canada's ... wasn't saved over it.`, and `show` reports your rate, tagged `typed by hand`.

5. Turn off Wi-Fi and fetch any date. Read the message: what went wrong, and what to do instead. Check the exit code with `echo $?` (1 means failure). Turn Wi-Fi back on.

6. Clean up: `rm /tmp/newt-fx.db`.

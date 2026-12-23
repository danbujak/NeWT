# 009: FX rates from the Bank of Canada

Status: Done
Phase: 1
Depends on: [004 core types and storage](004-core-storage.md), [005 calculations](005-calculations.md)
Last updated: 2026-12-20

## Goal

Get the USD to CAD rate for a date from the Bank of Canada instead of typing it, store it tagged with where it came from and which day it is for, let the owner override it by hand, and keep working without a connection by typing the rate. Spec 010's "update all" screen uses this for every check-in.

## Background

- The requirement and its reasons: [REQUIREMENTS.md](../REQUIREMENTS.md) (Currency) and the 2026-12-20 entry in [DECISIONS.md](../DECISIONS.md) that moved fetching to a Must.
- Stored rates: the `fx_rates` table in [spec 001](001-data-model.md) and [spec 004](004-core-storage.md). Its `source` column already allows `bank_of_canada`, and `Writer::save_fx_rate` edits the live rate for the same date and pair instead of adding a second one. No migration is needed.
- How a rate is used: net worth on date D uses the latest rate dated on or before D ([spec 005](005-calculations.md)). So a rate stored under the day it was published is found for any later date until a newer one is stored.
- The Bank of Canada publishes one indicative rate per business day, around 16:30 Eastern time, through its free Valet API ([how-to guide](https://www.bankofcanada.ca/valet-api/)). No key or sign-in is needed. The daily series used here, `FXUSDCAD`, starts on 3 January 2017. The older "noon rates" (2007 to April 2017) are a separate, discontinued group, `LEGACY_NOON_RATES`, whose US dollar series is `IEXE0101` ([historical noon and closing rates](https://www.bankofcanada.ca/rates/exchange/legacy-noon-and-closing-rates/)).

## Scope

In:
- `newt_core::fx`: fetching the USD to CAD rate for a date (the latest business day on or before it), parsing the Valet response, and storing the rate with source `bank_of_canada` under the day it was published.
- The rule that a fetch never replaces a rate typed by hand or imported for the same day.
- `Queries::fx_rate_in_force`: the stored rate a date would use, with its source and date, for the tag that screens show.
- Errors that tell a screen to fall back to typing the rate.
- `newt-cli fx fetch`, `newt-cli fx set` and `newt-cli fx show` in the CLI.

Out (and where it goes instead):
- The rate on the "update all" screen, with its tag, the Fetch button and the manual field: spec 010.
- Filling rates from the app: [BACKLOG.md](../BACKLOG.md) item 13.
- Fixing older USD values: [spec 034](034-restate-usd.md).
- Other currency pairs. Only USD and CAD are in use. The code takes the series name as a constant so another pair is a small change later.

## Design

### Fetching

`BankOfCanada` (in `crates/newt-core/src/fx.rs`) implements the `RateSource` trait:

```rust
pub trait RateSource {
    /// The raw JSON body of the Valet observations for `series` from `start` to `end`, inclusive.
    fn observations(&self, series: &str, start: NaiveDate, end: NaiveDate) -> Result<String, FetchError>;
}
```

The real source sends one HTTPS request:

```
GET https://www.bankofcanada.ca/valet/observations/FXUSDCAD/json?start_date=2026-12-06&end_date=2026-12-20
```

with a 15 second time limit, using the `ureq` crate (a small blocking HTTP client). TLS (the encryption for HTTPS) comes from the operating system, Security.framework on macOS and SChannel on Windows, with the system's trusted certificates, so no TLS library is compiled into NeWT and nothing extra is installed. Tests use a fake source that returns a saved sample, so no test needs the network. The base URL can be changed (`BankOfCanada::with_base_url`) so tests can also point the real client at a server on the test machine.

Asking for a window of 14 days that ends on the date covers weekends and the longest run of holidays, so the latest observation in it is the rate for that date. The core picks the observation with the latest date on or before the date asked for.

A response looks like this (shape checked against the live API in December 2026; numbers made up). An unknown series answers 404 with `{"message": "Series … not found.", "docs": "…"}`.

```json
{
  "terms": { "url": "https://www.bankofcanada.ca/terms/" },
  "seriesDetail": { "FXUSDCAD": { "label": "USD/CAD", "description": "Daily average exchange rate of the US dollar in Canadian dollars.", "dimension": { "key": "d", "name": "Date" }, "dateFormat": "daily", "metadata": { "unit": "Canadian dollars per US dollar", "frequency": "Business daily" } } },
  "observations": [
    { "d": "2026-12-17", "FXUSDCAD": { "v": "1.3700" } },
    { "d": "2026-12-18", "FXUSDCAD": { "v": "1.3750" } }
  ]
}
```

Each value is read from its text straight into a `Decimal` (never through a float). An observation without a value for the series is skipped. A date or number that can't be read, or a rate of 0 or less, makes the whole response unreadable rather than half used.

### Dates before 2017

A date before 3 January 2017 is fetched from the discontinued noon rate, series `IEXE0101`, which NeWT uses back to 1 May 2007.

### Many past dates

`newt-cli fx fill [--dry-run]` fetches a rate for every snapshot or entry date that has no USD to CAD rate from the 14 days up to it, writes a safety backup `newt-before-rates-<timestamp>.sqlite`, and saves them in one write. A rate already stored for a day is kept. If any date can't be fetched, nothing is saved.

### Errors

`FetchError` (returned inside `Error::Fetch`) says what went wrong in words a screen can show:

| Variant | When | Message (example) |
| --- | --- | --- |
| `Unreachable` | No connection, DNS failure, time-out | couldn't reach the Bank of Canada (…): type the rate instead |
| `Refused` | The API answered with an error status | the Bank of Canada answered 404 (Series not found): type the rate instead |
| `Unreadable` | The answer isn't the expected JSON | the Bank of Canada's answer couldn't be read (…): type the rate instead |
| `NotPublished` | No observation in the window, or the date is before 2017-01-03 | the Bank of Canada has no USD to CAD rate for the 14 days up to 2016-06-30 (its daily rates start on 2017-01-03): type the rate instead |

Every fetch error means the same thing to the user: type the rate. Nothing is saved when a fetch fails. NeWT never guesses or reuses an older rate silently.

### Storing

`fx::fetch_usd_cad(db, source, date) -> Result<Fetched>`:

1. Fetches as above. A date before 2017-01-03 fails with `NotPublished` without sending a request.
2. In one write (one transaction, logged in `changes` as usual), looks at the live USD to CAD rate stored for the observation's date:
   - none: saves the fetched rate with source `bank_of_canada` (outcome `Saved`);
   - one from the Bank of Canada with the same rate: writes nothing (`Unchanged`);
   - one from the Bank of Canada with a different rate (the Bank revised it): updates it, keeping its ID (`Updated`);
   - one typed by hand (`manual`) or imported (`import`): keeps it and writes nothing (`KeptExisting`).

`Fetched` holds the date asked for, the rate stored for the observation's date after the fetch (`stored`, an `FxRate` with its source and date: the kept rate when the outcome is `KeptExisting`), the Bank's rate whatever the outcome (`bank_rate`), the outcome, and the rate the date asked for actually uses (`in_force`, from `fx_rate_in_force`). `in_force` is usually `stored`, but a rate typed by hand or imported for a day after the publication day and on or before the date asked for wins, and screens must show that one.

The rate is stored under the **day it was published**, not the date asked for. A check-in on Sunday 2026-12-20 gets Friday 2026-12-18's rate, stored as 2026-12-18. The tag then reads "Bank of Canada, 2026-12-18", which is true, and spec 005 finds it for the Sunday as the latest rate on or before it.

### Manual override and offline

A rate typed by hand is saved with `Writer::save_fx_rate` and source `manual`, under the date it is for (normally the check-in date). That is the override and the offline fallback alike. Because it is the latest rate on or before that date, it wins over a fetched rate from an earlier day. If it is typed for the same day as a fetched rate, it replaces it (one rate per date and pair), and a later fetch keeps it (`KeptExisting`). To go back to the Bank's rate, delete the manual one and fetch again.

### The rate in force, for the tag

`Queries::fx_rate_in_force(date, from, to) -> Result<Option<FxRate>>` returns the latest live rate stored on or before `date` for exactly this pair, with its date and source. Screens show it as, for example, "USD→CAD 1.3750 · Bank of Canada, 2026-12-18" or "· typed by hand, 2026-12-20" or "· imported, 2026-10-01". It doesn't fall back to the opposite pair: NeWT stores and fetches USD→CAD, which is the pair the tag describes.

### CLI

```
newt-cli fx fetch [--date <YYYY-MM-DD>] [--db <file>]
newt-cli fx set --rate <rate> [--date <YYYY-MM-DD>] [--db <file>]
newt-cli fx show [--date <YYYY-MM-DD>] [--db <file>]
```

`--date` defaults to today. All three work on USD to CAD only, the pair NeWT fetches and tags; a CAD to USD rate typed elsewhere would be used by calculations (spec 005 takes the inverse of the opposite pair) without showing in the tag. Examples (made-up numbers):

```
$ newt-cli fx fetch --date 2026-12-20
USD to CAD for 2026-12-20: 1.3750 (Bank of Canada, 2026-12-18). Saved.

$ newt-cli fx fetch --date 2026-12-20      # with a rate typed by hand on 2026-12-18
USD to CAD for 2026-12-20: 1.38 (typed by hand, 2026-12-18). Kept: the Bank of Canada's 1.3750 wasn't saved over it.

$ newt-cli fx fetch --date 2026-12-20      # with a rate typed by hand on 2026-12-20
USD to CAD for 2026-12-20: 1.3750 (Bank of Canada, 2026-12-18). Saved.
2026-12-20 uses a later rate: 1.40 (typed by hand, 2026-12-20).

$ newt-cli fx fetch                        # offline
newt-cli: couldn't reach the Bank of Canada (…): type the rate instead, with `newt-cli fx set --rate <rate>`

$ newt-cli fx set --date 2026-12-20 --rate 1.38
Saved USD to CAD 1.38 for 2026-12-20 (typed by hand).

$ newt-cli fx show --date 2026-12-20
USD to CAD as of 2026-12-20: 1.38 (typed by hand, 2026-12-20)
```

A hidden `--valet-url` option on `fetch` points it at another server, for tests only.

### Where the code goes

| File | What |
| --- | --- |
| `crates/newt-core/src/fx.rs` | `RateSource`, `BankOfCanada`, `FetchError`, `parse_observations`, `bank_rate_for`, `fetch_usd_cad`, `store_bank_rate` (the storing half of `fetch_usd_cad`, so the app can fetch without holding the database, spec 010), `Fetched`, `FetchOutcome` |
| `crates/newt-core/src/store.rs` | `Queries::fx_rate_in_force` |
| `crates/newt-core/src/error.rs` | `Error::Fetch` |
| `crates/newt-core/tests/data/valet-fxusdcad.json` | Saved sample response (made-up rates) |
| `crates/newt-core/tests/fx.rs` | Integration tests, including one through a local HTTP server |
| `crates/newt-cli/src/main.rs`, `crates/newt-cli/tests/cli.rs` | `newt-cli fx` and its tests |

## Acceptance criteria

- [ ] The saved sample parses into dated `Decimal` rates; a missing value is skipped; a bad date, bad number or zero rate makes the response unreadable.
- [ ] A Saturday, a Sunday and a holiday each get the previous business day's rate, stored under that day with source `bank_of_canada`.
- [ ] A date before 2017-01-03 fails with `NotPublished` and sends no request; a window with no observations fails with `NotPublished`.
- [ ] An unreachable server, an error status and unreadable JSON each fail with their error, and nothing is saved.
- [ ] Fetching the same rate twice writes one `fx_rates` row and one `changes` row; a revised Bank rate updates the row and keeps its ID.
- [ ] A manual or imported rate on the observation's day is kept by a fetch (`KeptExisting`).
- [ ] When a later manual or imported rate wins for the date asked for, the fetch reports it as `in_force`, and `newt-cli fx fetch` says so.
- [ ] An observation dated after the date asked for is never used.
- [ ] A manual rate is stored with source `manual`, and `fx_rate_in_force` returns it with its date and source; net worth for that date uses it.
- [ ] The real HTTP client fetches from a local test server and reports a refused connection as `Unreachable`.
- [ ] `newt-cli fx fetch`, `set` and `show` work as shown above (tested against a local server and with no server).
- [ ] `cargo fmt`, `cargo clippy -- -D warnings` and `cargo test` pass
- [ ] Docs updated (DECISIONS, ARCHITECTURE, BACKLOG, NEXT_STEPS, specs index)

Manual check at the M2 milestone (accepted by the owner on 2026-12-20): on a computer with internet, run `newt-cli fx fetch` and compare the rate with the Bank of Canada's [daily exchange rates](https://www.bankofcanada.ca/rates/exchange/daily-exchange-rates/) page for the same day.

## Open questions

None. The choices made here (store under the publication day, never fetch over a rate typed by hand or imported, every fetch failure falls back to typing) follow from the requirement and are recorded in [DECISIONS.md](../DECISIONS.md).

## Lesson

Calling a web API from Rust: an HTTP request, reading JSON into exact decimals, hiding the network behind a trait so tests use a saved sample, and designing for being offline.

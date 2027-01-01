# 020: Paste holdings

Status: Done
Phase: 2
Depends on: [spec 017](017-holdings-model.md) (the model), [spec 018](018-holdings-core.md) (the core), [spec 019](019-holdings-screens.md) (the holdings screens this fills in), [spec 010](010-update-all.md) (Update all), [PHASE_2_PLAN.md](../PHASE_2_PLAN.md) (step 4)
Last updated: 2026-12-21

Build plan: [020-paste-holdings-plan.md](020-paste-holdings-plan.md).

## Goal

Make updating a brokerage account's holdings a copy and paste instead of typing. The owner pastes a statement into any LLM they already use, together with a short prompt NeWT supplies, and gets back a small block of JSON listing each holding. They paste that JSON into NeWT, which fills in the holding lines on the entry form or on Update all, creates any security it hasn't seen, and leaves the owner to review the lines and save. Buying or selling then means pasting the new statement; nothing is edited line by line.

## Background

- The holdings model, rules and worked examples: [spec 017](017-holdings-model.md). The screens that hold the lines being filled: [spec 019](019-holdings-screens.md) (entry form, the securities screen).
- **NeWT makes no LLM call.** The owner does the reading with their own LLM, outside NeWT, so no key, network access or cost is involved. The built-in LLM ([REQUIREMENTS.md](../REQUIREMENTS.md), phase 5) can later reuse this JSON format and remove the copy and paste; this spec doesn't touch it.
- Nothing from a paste is saved until the owner saves the entry, except securities created for new holdings (see "Creating securities").
- Statement text is the owner's data. It goes only to the LLM the owner chooses, by the owner's own copy and paste. The prompt this spec ships contains no personal data.

## Scope

In:
- A documented JSON format for a list of holdings (below).
- A prompt NeWT ships, with a **Copy the prompt** button, that tells an LLM to turn a pasted statement into that JSON.
- A **Paste holdings** panel on the entry form (spec 019), that reads the JSON, matches each line to a security by ticker (then by name), lets the owner choose a class for each security it hasn't seen, and fills the holding lines.
- The core reading, matching, checking and creating, in `newt_core::screens`, with the Tauri commands that call it.

Out (and where it goes instead):
- Calling an LLM from NeWT, reading a statement file, or uploading a PDF or CSV: phase 5 ([BACKLOG.md](../BACKLOG.md) #33).
- Pasting into a new account, or choosing which account a paste belongs to: a paste fills the account whose form is open.
- Pasting several accounts' holdings at once: one paste is one account's holdings. The chat drafts several accounts at once ([spec 039](039-ai-chat.md)).
- Putting the owner's existing securities into the prompt so the LLM reuses their tickers: not planned. Matching by ticker and name makes it unnecessary for a first version.
- Anything about prices or splitting a fund across classes (spec 017, backlog #29, #30, #32).

## Design

### The JSON format (version 1)

One JSON object. Everything the owner or an LLM writes is read as text, so a value is never turned into a floating-point number.

```json
{
  "newt_holdings": 1,
  "as_of": "2026-12-15",
  "statement_total": "19700.00",
  "holdings": [
    {
      "symbol": "EXA",
      "exchange": "TSX",
      "name": "Example Canadian Equity ETF",
      "kind": "invested",
      "currency": "CAD",
      "value": "5000.00",
      "units": "125.5",
      "class": "Canadian equity"
    },
    {
      "symbol": "EXMM",
      "name": "Example Money Market Fund",
      "kind": "cash_like",
      "currency": "CAD",
      "value": "1200.00"
    },
    {
      "kind": "cash",
      "currency": "USD",
      "value": "-150.00"
    }
  ]
}
```

| Field | Required | Meaning |
| --- | --- | --- |
| `newt_holdings` | Yes | The format version, the number `1`. A different number is refused with "This paste is from a newer version of NeWT's format (2). Update NeWT, or ask the LLM for version 1." |
| `as_of` | No | The statement date, `YYYY-MM-DD`. Compared with the date of the entry being filled (see "Checks") and never changes it |
| `statement_total` | No | The statement's total for the account, in the account's currency. Fills the entry form's **Statement total** field (spec 019, spec 026) |
| `holdings` | Yes | A non-empty list, one object per line of the statement |
| `kind` | Yes | `invested` (a fund, stock, crypto, anything with a price), `cash_like` (a money market fund or similar: held like a fund, counted as cash) or `cash` (plain cash in one currency). The same three kinds as spec 017 |
| `currency` | Yes | A 3-letter code, upper or lower case |
| `value` | Yes | The market value on the statement, in `currency`. A string such as `"1,234.50"` or `"1234.5"`, or a JSON number. Negative allowed (a margin cash balance). Thousands separators and a leading currency symbol are stripped, as everywhere else in NeWT |
| `symbol` | For `invested` and `cash_like`, when the statement shows one | The ticker as the statement shows it. Omitted for cash and for things with no ticker |
| `exchange` | No | Only when the statement says which exchange, for example `TSX` |
| `name` | Yes for `invested`; no for `cash`. A `cash_like` line with no `name` and no `symbol` is read as `cash` | The security's name as the statement shows it |
| `units` | No | Units held, a string or number. Ignored for `cash` (spec 017 rule 3) |
| `cost` | No | The total cost basis of the position (not per unit), zero or more, read like `value`. Ignored for `cash`. Added by [spec 047](047-cost-and-untaxed.md); the prompt asks for it |
| `class` | No | The LLM's guess at an asset class, as a plain name such as `US equity` or `Equities / US equity`. Only a suggestion, used to pre-select a class for a security NeWT hasn't seen; the owner always confirms it |

Unknown fields are ignored, so the format can grow. The reader is forgiving about how the JSON arrives, because LLMs wrap it in text:

- Anything before the first `{` and after the last `}` is ignored, which covers ` ```json ` fences and a sentence of chat. A pasted top-level list (`[ ... ]`) is read as the `holdings` list with no other fields.
- Smart quotes and a trailing comma are not repaired. Invalid JSON is refused with the parser's message and its line and column ("The paste isn't valid JSON: expected `,` or `}` at line 12, column 9. Ask the LLM to return only the JSON.").

### The prompt NeWT ships

The prompt is a plain-text file in the core, `crates/newt-core/src/screens/paste_holdings_prompt.txt`, included in the build with `include_str!` and returned by `holdings_paste_prompt()`. The **Copy the prompt** button puts exactly that text on the clipboard. The owner pastes it into their LLM, then pastes the statement under it. Its text is:

```
I'm going to paste a statement from a brokerage or investment account. Read
the list of holdings on it and reply with ONLY a JSON object, with no other
text and no explanation. If you can't read the statement, say so in one
sentence instead.

Use this shape:

{
  "newt_holdings": 1,
  "as_of": "YYYY-MM-DD",
  "statement_total": "total market value of the account, as on the statement",
  "holdings": [
    {
      "symbol": "ticker as printed, omit if there isn't one",
      "exchange": "only if the statement names one, such as TSX or NYSE",
      "name": "name of the fund or stock as printed",
      "kind": "invested, cash_like or cash",
      "currency": "CAD, USD or another 3-letter code",
      "value": "market value in that currency, as a string",
      "units": "units or shares held, as a string, omit if not shown",
      "cost": "total cost basis of the holding, as a string, omit if not shown",
      "class": "your best guess: Canadian equity, US equity, International equity, Fixed income, Real estate, Cash or Other"
    }
  ]
}

Rules:
- One entry per holding. "value" is the market value on the statement date.
  "cost" is the total cost basis (also called book cost or book value) of the
  whole position, never a price or average cost per unit. Copy the numbers as printed, and do not calculate anything
  except the sums described below.
- Write every value and every number of units as a string, with no currency
  symbols. Use a minus sign for negative amounts. Keep decimals as printed.
- kind: "cash" for cash balances (one entry per currency, with no symbol and
  no name); "cash_like" for money market funds and similar cash equivalents
  (use "cash" if the statement doesn't name the fund); "invested" for
  everything else.
- If the same security appears more than once, such as in several lots or
  once as Margin and once as Cash, list it once with the combined value,
  units and cost.
- Skip totals, subtotals, accrued interest lines and pending trades. But if
  the statement's total includes a pending or unsettled cash amount (often
  called "Pending activity"), add it to the "cash" entry for its currency,
  making one if there is none. Put only the statement's total market value in
  "statement_total".
- Leave out any field you can't read instead of guessing it.
- Do not include account numbers, names or addresses.
```

The prompt has the format version in it; changing the format means changing the prompt and the version number together, and a test checks that the prompt carries the version and the three kinds and that its template is reported line by line. The prompt never includes the owner's data.

### Where the panel is

On a new entry the panel is reached by choosing **JSON input**, before the form ([spec 027](027-holdings-only-balances.md#the-entry-form)). While the form is open, and when editing an entry, a **Paste holdings** button above the holdings table opens it in place. A liability's form never shows it.

The panel has two steps.

**Step 1, paste.** A large text box, the label "Paste the JSON your LLM gave you", a **Copy the prompt** button with, under Details, "Paste the prompt into your LLM, then your statement under it, then paste its answer here.", and **Convert**. Converting changes nothing.

**Step 2, review.** The core's reading of the paste, as a table, one row per holding, before anything is filled in:

| Column | Shows |
| --- | --- |
| Security | The matched security's label as on the entry form ("EXA · Example Canadian Equity ETF (CAD)"), or **New** and the name and ticker from the paste |
| Value | The value in its currency |
| Units | Units, or blank |
| Class | For a matched security, its class (text). For a new one, a choice of every live class labelled "Equities / US equity", **required**, pre-selected from `class` in the paste when it matches a class, otherwise empty; for a new `cash` or `cash_like` security it starts on Cash |
| Status | **Matched**, **New**, **Choose** (see below) or a problem message |

Under the table, one line each for what else the paste changes: "Not in the paste: Example Bond Fund (3,000.00 CAD) will be removed" (a holding in the current lines that the paste doesn't list), "The paste is dated 2026-11-30; this entry is dated 2026-12-15", and "Statement total 19,700.00 CAD will be filled in" (Update all only). There are two buttons, **Accept** and **Cancel**. Accept is disabled while any line has a problem or a new security has no class.

**Accept** creates the new securities (see below), replaces the form's holding lines with the pasted ones, closes the panel and leaves the form unsaved, exactly as if the owner had typed the lines. The owner then reviews the lines, the live total and (on Update all) the green changes against last time, and saves. On Update all the statement total is filled in too, so the existing check ("Matches the statement") says whether the paste read correctly.

A paste always **replaces** the lines: a statement lists everything held, so a security that is in the form but not in the paste has been sold or transferred and is removed, as a removed line is on Update all. The review says so before Accept, and nothing is lost until the owner saves.

### Matching a line to a security

The core matches each line, in this order, among live securities. The first rule that finds a security decides the line.

1. `kind` is `cash`, or `cash_like` with no `symbol` and no `name` (a money market balance the statement doesn't name): the plain-cash security for the currency. If there isn't one it is created (a currency security is created whenever a currency is first needed, spec 018), so a cash line is never "New" and never asks for a class.
2. A `symbol` is given: securities with that symbol, ignoring case and surrounding spaces.
   - If `exchange` is given: the security with the same symbol and the same exchange (ignoring case); failing that, the one security with that symbol and no exchange stored, if exactly one; otherwise the line is **New**, even when the same ticker exists on another exchange.
   - If no `exchange` is given: if exactly one live security has the symbol, it matches whatever its exchange; if several have it (two listings), the line is **Choose**, a choice of those securities labelled with their exchange, which the owner picks from.
3. No symbol (or none matched without an exchange given): a live security whose name equals the line's name ignoring case, surrounding spaces and runs of spaces, and whose kind is the line's kind.
4. Otherwise the line is **New**.

A matched security must agree with the line on currency and kind (spec 018 forbids a security's kind and currency changing while holdings use it). `invested` and `cash_like` count as agreeing when the match is by symbol, and the line takes the kind NeWT has saved: a statement can't say whether the owner counts a fund as cash. Among several listings, those of the same kind are preferred. If the line doesn't agree, it is a problem: "EXA is a CAD security in NeWT but the paste says USD. Fix the paste, or edit the security on Settings." The owner doesn't need the securities screen for ordinary pastes.

Two lines that match the same security are added into one: values, units and costs are summed (if either has no units, the sum has none, and the same for cost), the lines must have the same currency, and the review shows "Combined 2 lines" in the status. Lines that cannot be summed (different currencies for the same security) are a problem on the second line.

A line is a problem, with its own message and its position in the paste, when: `kind` isn't one of the three; `currency` isn't a 3-letter code; `value` is missing or doesn't read as an amount; `units` is present and doesn't read as a non-negative decimal; `symbol`, `name` are both missing for an `invested` line (nothing to name the security by); or a matched security disagrees as above. The reader reports all problems at once, not only the first.

### Creating securities

A line with the status **New** becomes a security when the owner presses **Accept**, using the line's `kind`, `symbol`, `exchange` (blank when omitted), `name` (the pasted name; for cash, "`CODE` cash") and `currency`, and the class the owner chose. It goes through the same core write as **New security…** (`save_security`, spec 019), so spec 017's rules apply, including the unique symbol and exchange. All new securities in one paste are created in a single logged write: either all are created or none, and an error (for example a duplicate symbol the reader didn't see because of a race with another window) is shown as a problem on that line and nothing is created.

The class is chosen once. From then on the security exists and later pastes match it by ticker and show its class as text.

New securities are created before the entry is saved. If the owner cancels the form afterwards, the securities remain: they are harmless, can be deleted on the securities screen while unused, and match the next paste. The review step says so: "New securities are added on Accept."

### Checks

- **Date.** If `as_of` is present and differs from the date of the entry or the Update all screen date, the review shows the warning above. It never blocks and never changes the date.
- **Total.** On the entry form the holdings total (spec 027) is shown as usual, and `statement_total` fills the form's Statement total field in the account's currency; a total in a different shape than an amount is ignored with a note ("Couldn't read the statement total.") and never blocks the fill.
- **Empty or all-problem pastes.** A paste with no readable holdings is refused in step 1 ("No holdings were found in the paste.").
- **Ownership, book value and notes** are not in the format and aren't touched.

### Core: `newt_core::screens::paste_holdings`

A new file, with every rule above. Structs derive `Serialize`/`Deserialize` and, with `specta`, `specta::Type`. Money crosses as `Amount`; quantities as strings.

- `holdings_paste_prompt() -> String`: the shipped prompt text.
- `read_pasted_holdings(db, account_id, text, current: &[HoldingInput]) -> PasteReview`:
  - `PasteReview { lines: Vec<PasteLine>, as_of: Option<String>, statement_total: Option<Amount>, statement_total_note: String, removed: Vec<RemovedHolding>, problems: Vec<String>, class_choices: Vec<ListChoice>, can_fill: bool }`. `problems` holds whole-paste errors (not JSON, wrong version, no holdings), in which case `lines` is empty.
  - `PasteLine { position, status, security_id: Option<String>, candidates: Vec<SecurityChoice>, kind, symbol, exchange, name, currency, value: Amount, units: Option<String>, class_id: Option<String>, class_label: String, message: String, combined: u32 }`, `status` one of `matched`, `new`, `choose`, `problem`.
  - `removed` lists, from `current`, the holdings whose security isn't among the matched lines, with their label and value.
  - `read_pasted_holdings` is read-only: it creates no security and writes nothing.
- `apply_pasted_holdings(db, account_id, input: &PasteApply) -> PasteApplied`:
  - `PasteApply { text, choices: Vec<LineChoice { position, security_id, class_id }> }`, where `security_id` resolves a **Choose** line and `class_id` names the class of a **New** line. The core reads the text again (it doesn't trust the screen's copy of the review), applies the choices, refuses anything still unresolved with the line's field error (`lines.3.class`), creates the new securities in one write, and returns `PasteApplied { holdings: Vec<HoldingInput>, security_choices: Vec<SecurityChoice>, statement_total: Option<String> }`: the lines to put in the form (value and units as strings, ordered as in the paste) and the refreshed list of choices.
- Value and units parsing uses the same functions as the entry form (`parse_amount`, the non-negative decimal reader), so a paste and a typed line mean the same thing.

### Tauri commands

`holdings_paste_prompt`, `read_pasted_holdings`, `apply_pasted_holdings`: each one call into `newt_core::screens`. The bindings are regenerated with `cargo test -p newt-app -- --ignored write_bindings`.

### UI

- `app/src/lib/PasteHoldings.svelte`: the two-step panel. It owns only the typed text, the choices the owner makes in the review and the open or closed state. It shows what the core returned and calls the commands; it matches, sums and parses nothing. Copying the prompt uses the web view's clipboard (`navigator.clipboard.writeText`), with a fallback that selects the text so the owner can copy it by hand when the clipboard is blocked.
- `HoldingsEditor.svelte` gains the button and an `onpaste` callback that receives `PasteApplied`; `EntryForm.svelte` replaces its rows from it and sets its Statement total.

### Worked example (made-up numbers)

NeWT has an account "Example Brokerage" whose last entry holds `EXA` (Example Canadian Equity ETF, CAD, class Canadian equity, 5,000.00), `EXB` (Example Bond Fund, CAD, Fixed income, 3,000.00) and CAD cash (1,000.00). The owner pastes the JSON above.

| Pasted line | Result |
| --- | --- |
| `EXA`, TSX, CAD, 5,000.00 | Matched by symbol and exchange (or by symbol alone when NeWT stores `EXA` with no exchange) |
| `EXMM`, `cash_like`, CAD, 1,200.00 | New. Class pre-selected as Cash (cash-like default). The owner presses Accept: `EXMM` is created |
| cash USD, -150.00 | Matched to the USD cash security, created now if it doesn't exist |

Not in the paste: `EXB` (3,000.00 CAD) and the CAD cash line, which are removed from the form. The form then shows three lines, and the live total reads "Balance: Invested 5,000.00 CAD, Cash 1,200.00 CAD, Cash -150.00 USD". With `statement_total` 19,700.00 the Update all row reports the difference from it.

## Acceptance criteria

- [x] The JSON format, the version check and the forgiving wrapper (text and fences around the object, a bare list) read as described, with a test per field and per problem message, using made-up data.
- [x] The prompt is a file in the core returned by `holdings_paste_prompt()`; a test checks that the prompt carries the format version and the three kinds, and that its template (prose in place of values) is reported line by line rather than read as holdings; `Copy the prompt` copies exactly that text.
- [x] Matching follows the order above: cash by currency; symbol with exchange; symbol alone when exactly one security has it, **Choose** when several; name and kind otherwise; **New** when nothing matches. Each rule has a test, including two listings of one ticker and a ticker on a different exchange than the paste names.
- [x] A matched security whose currency disagrees is a problem and stops Accept. A symbol match that differs only between `invested` and `cash_like` takes the saved kind.
- [x] Two lines for one security combine; different currencies for one security are a problem.
- [x] All problems in a paste are reported together; a paste with a problem can't be filled.
- [x] Reading a paste writes nothing. Filling creates only the new securities, in one logged write, each with the chosen class; a refusal creates none.
- [x] Accept replaces the form's lines; securities missing from the paste are listed as removed in the review and are absent from the lines; nothing is saved until the owner saves the entry.
- [x] On Update all, the paste fills the row's holdings and its Statement total, and the row's existing check shows changes and the match.
- [x] A liability's form has no Paste holdings control; an asset account in parts mode and Update all's **Enter holdings** switch to holdings mode before the panel (on the entry form with the existing confirmation; Update all has none, as for Enter holdings) opens.
- [x] `as_of` differing from the entry's date shows a warning and changes nothing.
- [x] Component tests for the panel (convert, review, class required for a new security, Accept disabled with a problem, Cancel changes nothing) and a Playwright flow that pastes a statement's JSON into an entry form, picks a class, fills, sees the live total and saves.
- [x] `cargo fmt`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`, `npm run check`, `npm run test` and `npm run test:e2e` pass.
- [x] Docs updated: this spec's status, [specs/README.md](README.md), [PHASE_2_PLAN.md](../PHASE_2_PLAN.md), [ARCHITECTURE.md](../ARCHITECTURE.md) if the screens' structure changed.

## Decisions made while building

- `read_pasted_holdings` also takes the date of the entry or screen, so the core can word the date warning.
- A number written as a JSON number is read from its written text (the JSON is held as raw text), never as a floating-point number, so every digit is kept.
- The reader finds a bare list only when the first `[` that opens a list of objects comes before any `{`; chat with brackets in it before or after the JSON is ignored, and so is anything after the JSON value.
- `units` on a `cash` line is ignored even when it can't be read.
- A `choose` line offers only the listings that agree with the line's currency and kind: if one agrees it simply matches, and if none agrees the line is a problem. Two lines resolved to the same security are added together on Accept.
- The review's "Not in the paste" list leaves out a security the owner may still choose on a `choose` line, and one that a problem line matched.
- The statement total line is shown only where the screen has a Statement total (Update all).
- Update all's **Paste holdings** on a plain row switches it to holdings (as **Enter holdings** does, with no confirmation, as on that screen) and opens the panel; Cancel without filling puts the row back as it was.
- A paste with no usable statement total clears a total an earlier paste filled in, and leaves one the owner typed. Changing the date, saving or undoing closes the panel.
- On Update all, an Accept that answers after the row was saved or its screen reloaded only refreshes the security list.

## Manual check (owner)

1. On an account with holdings, open Add entry, choose **Copy the prompt**, paste it into your LLM with a recent statement, and paste its answer into **Paste holdings**. Press **Convert** and check each line against the statement.
2. Give a security the LLM found that NeWT hasn't seen its class, then **Accept**. Check the live balance against the statement's total and save.
3. In Update all, do the same with the next statement. Check the statement total shows "Matches the statement", and that a position you sold is gone.

## Open questions

None. Decisions made in the spec, within spec 017's and 019's: a paste always replaces the lines; securities are created when Accept is pressed, not when the entry is saved; a problem in the paste blocks Accept rather than skipping the line (a silently skipped holding would make the account's total wrong); the date in the paste warns but never changes the entry's date; the prompt doesn't include the owner's existing securities.

## Lesson

None for now: lessons are paused. When resumed, a candidate is "parsing untrusted text safely": a forgiving reader that reports every problem, never trusts the screen's copy of its own review, and treats an LLM's output as data.

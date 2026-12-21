# 020: Paste holdings, build plan

Spec: [020-paste-holdings.md](020-paste-holdings.md). Written for a builder who has read the spec, [spec 017](017-holdings-model.md) and [spec 019](019-holdings-screens.md).

## How the work is split

Two PRs, one after the other, each green in CI and reviewed by a fresh reviewer before merging.

| Part | Steps | What you can do at the end |
| --- | --- | --- |
| A: core and entry form | 1 to 5 | Paste a statement's JSON into the entry form of a holdings account and fill its lines |
| B: Update all and docs | 6 to 8 | The same on Update all, filling the statement total, plus docs |

## Where the code is

- Core: a new `crates/newt-core/src/screens/paste_holdings.rs` and `paste_holdings_prompt.txt` next to it, declared in `screens/mod.rs`. It uses `entries.rs` (`HoldingInput`, `SecurityChoice`, `security_choices`, the amount and quantity parsers), `securities.rs` (`save_security`, `class_label`, class choices) and the store's currency-security helper.
- Tauri: `crates/newt-app/src/` where the other screen commands are registered (`lib.rs` or its commands module).
- UI: `app/src/lib/PasteHoldings.svelte` (new), `HoldingsEditor.svelte`, `EntryForm.svelte`, `UpdateAll.svelte`, `testing.ts` (`fakeCore`), `app/tests/fakes.ts` and a Playwright spec in `app/tests/`.

## Build environment notes

Same as [spec 019's plan](019-holdings-screens-plan.md#build-environment-notes): `app/build/` must exist for the Rust tests; install `libwebkit2gtk-4.1-dev libgtk-3-dev` on Linux to compile `newt-app`; use the preinstalled Chromium for Playwright; regenerate `bindings.ts` after changing a command or a struct a command uses; made-up data only ("Example Brokerage", "EXA", "EXB", "EXMM"); amounts and units are strings everywhere.

## Part A: core and entry form

### Step 1: the reader (core)

In `paste_holdings.rs`:

- A private `RawPaste` read with `serde_json` into `serde_json::Value`, so values can be taken as text: use `serde_json`'s `arbitrary_precision` feature if it is already enabled in the workspace, otherwise read numbers from the `Number`'s string form (`to_string()`), never `as_f64`. Check which of the two the crate already supports before adding a feature, and add a test that `"value": 1234.50` and `"value": 0.1` read exactly.
- `extract_json(text) -> Result<Value, String>`: trim, take from the first `{` (or `[`) to the matching last `}` (or `]`), parse. Message on failure with line and column from `serde_json::Error`. A top-level array becomes `{"holdings": [...]}` with the version assumed 1.
- `parse_lines(value) -> (Vec<ParsedLine>, Vec<LineProblem>)`: every field rule in the spec's table, collecting all problems with their position (1-based, as "line 3 of the paste").
- Tests (all made-up data): the spec's example JSON; a fenced paste with chat text around it; a bare list; version 2 refused; each problem message; numbers as JSON numbers; negative cash; case-insensitive currency; thousands separators; unknown fields ignored.

### Step 2: matching (core)

- `match_lines(db, parsed) -> Vec<PasteLine>` implementing the order in the spec: cash by currency (using the same lookup as `currency_security`, but never creating: creation happens in step 3), symbol with and without exchange, name and kind, New. Mark **Choose** with its candidates. Check currency and kind agreement. Combine duplicates of one security.
- A pure function over a loaded `Vec<Security>` plus `parsed` is easiest to test; load securities once through `Queries::securities()`.
- Tests, one per rule: cash line with and without an existing currency security; symbol + exchange match; symbol only matches when one exists; two listings give **Choose**; a ticker on another exchange is New; name match ignoring case and spaces; kind mismatch is not a name match; currency mismatch is a problem; two lines for one security combine (sum of values and of units, one without units gives none); different currencies for one security is a problem on the second line; a deleted (soft deleted) security is never matched.

### Step 3: review and apply (core)

- `holdings_paste_prompt()` (the file's text via `include_str!`).
- `read_pasted_holdings(db, account_id, text, current)`: steps 1 and 2 plus: class pre-selection (match `class` against class labels and names, ignoring case; a top-level name alone matches only a top-level class; ambiguity gives no pre-selection), the default Cash class for new cash-like kinds, `removed` from `current`, `as_of` and `statement_total` (parsed with `parse_amount`, with the note on failure), `can_fill`. Reads only. An account that is a liability is refused with the same error the entry form gives.
- `apply_pasted_holdings(db, account_id, &PasteApply)`: read again, apply the owner's choices (a **Choose** line must have a `security_id` among its candidates; a **New** line must have a live `class_id`), refuse anything unresolved with `lines.N.class` or `lines.N.security`, create all new securities in one write through the same writer calls `save_security` uses (a single transaction; if the writer API can't batch, add a small `Writer` helper that does, with a `changes` row for each security), then return the `HoldingInput`s in paste order, the refreshed `security_choices` and the statement total as a string.
- Tests: reading writes nothing (row counts and `changes` unchanged); applying creates exactly the new securities, each with the chosen class, and a `changes` row each; a refused apply (missing class, a duplicate symbol created between read and apply) creates none; the spec's worked example end to end through `holdings_preview` (balance reads "Invested 5,000.00 CAD, Cash 1,200.00 CAD, Cash -150.00 USD" with the made-up securities); the prompt's own example shape reads cleanly; the prompt text contains the format version and the three kinds.

### Step 4: Tauri commands and bindings

- Register `holdings_paste_prompt`, `read_pasted_holdings`, `apply_pasted_holdings`, each a single call into the core with the managed database. Regenerate `bindings.ts`.

### Step 5: panel and entry form (UI)

- `PasteHoldings.svelte`: step 1 (text box, Copy the prompt, Read it) and step 2 (the review table, class choices, **Choose** selects, notes for removed, date and total, Fill and Cancel). Props: the account ID, the current rows, callbacks for `onfilled(applied)` and `oncancel`. The clipboard copy uses `navigator.clipboard.writeText` with a visible fallback (select the prompt text in a read-only box).
- `HoldingsEditor.svelte`: the **Paste holdings** button (hidden when `disabled`), toggling the panel, passing the current rows and forwarding `onpaste`.
- `EntryForm.svelte`: handle `onpaste` by replacing `rows` and `choices` and refreshing the preview; add the link in parts mode for an asset account, which uses the existing mode-switch confirmation then opens the panel; nothing on a liability form.
- Tests: the panel's read and review (all four statuses, a New line needs a class before Fill is enabled, a problem disables Fill, Cancel leaves the rows untouched); the entry form replaces its rows and shows the preview; the parts-mode link confirms first; no button on a liability. Playwright: from an account screen, add an entry, paste the example JSON, choose a class for the new security, fill, see the balance line, save, and see the holdings on the account screen.
- Part A docs: tick the criteria met so far in the spec; spec status In progress.

## Part B: Update all and docs

### Step 6: Update all (core)

- `RowInput.statement_total` already exists (spec 019). Add nothing to the core types unless a gap shows: `apply_pasted_holdings` already returns the total as a string. Add a test that a pasted set of lines run through `check_update_row` gives the row's changed, added and removed markers (`HoldingCheck`) and a `matches` statement check when the pasted total equals the lines' sum.

### Step 7: Update all (UI)

- `UpdateAll.svelte`: on a holdings row, the editor's **Paste holdings** replaces the row's lines, marks each as changed or added as usual (the row check does it), and sets the Statement total field. On a row with **Enter holdings**, the paste switches the row into holdings mode first. Replaced lines are not saved until the row's Save, and Undo works as in spec 019.
- Tests: pasting into a holdings row fills the lines and total and the row check shows the match; a security missing from the paste is shown removed; **Enter holdings** then paste works; Save writes the entry with the pasted holdings. A Playwright flow for one row.

### Step 8: docs

- Spec 020 to Done once merged; [specs/README.md](README.md) row; [PHASE_2_PLAN.md](../PHASE_2_PLAN.md) step 4 marked built; [ARCHITECTURE.md](../ARCHITECTURE.md) a line for the new core file and component; [NEXT_STEPS.md](../NEXT_STEPS.md) updated; [BACKLOG.md](../BACKLOG.md) kept as is.

## Edge cases decided here

- The paste never changes ownership percentages, book value, notes or the entry's date.
- A pasted value of zero is a real holding (spec 018 allows it).
- If the account has no holdings yet, `removed` is empty and Fill simply creates its first lines.
- The format's `class` is only a suggestion; a New security always needs the owner's chosen class, even when the suggestion matches.
- Matching never looks at `units` or `value`.

# 019: Holdings screens

Status: Done
Phase: 2
Depends on: [spec 017](017-holdings-model.md) (the model), [spec 018](018-holdings-core.md) (the core this puts screens on), [spec 007](007-accounts-screens.md) (account screens and forms), [spec 010](010-update-all.md) (Update all), [spec 013](013-list-editing.md) (the Lists screen), [PHASE_2_PLAN.md](../PHASE_2_PLAN.md) (step 3)
Last updated: 2026-12-24

Build plan: [019-holdings-screens-plan.md](019-holdings-screens-plan.md).

## Goal

Let the user see and enter what each brokerage account holds, from the screens they already use. After this spec they can set up their asset classes and securities, enter an account's holdings as values from a statement, see them on the account's screen, give every account an asset class, and update an account's holdings in Update all, where the holdings are checked against the statement's total. Nothing is priced or fetched: each holding is the value on the statement, as in spec 017.

## Background

- The model, its rules and its worked examples: [spec 017](017-holdings-model.md). The core that stores and validates it, including `save_entry` with holdings, `delete_holding`, the asset class and security writes, and the rules each refusal comes from: [spec 018](018-holdings-core.md). This spec adds screen-shaped reads and form parsing on top, in `newt_core::screens`, as specs 007, 010 and 013 did. No rule lives in Svelte or in a Tauri command.
- Cash is a holding, one per currency, and money market funds count as cash (the owner's answers, recorded in spec 017).
- The screens this changes: the account screen, account form and entry form ([spec 007](007-accounts-screens.md)), Update all ([spec 010](010-update-all.md)) and the Lists screen ([spec 013](013-list-editing.md)).
- Folding the owner's separate cash account into its main account is a core merge already built in step 2. The owner runs it after he can see holdings, as a first test of these screens. It is not part of this spec.

## Scope

In:
- A **Securities and asset classes** screen under Settings: add, edit, move and delete asset classes; add, edit and delete securities.
- An **asset class** choice and a **split by holdings** switch on the account form, and a **default asset class** choice on each account type on the Lists screen.
- Holdings on the entry form: enter an entry as holdings instead of as parts, with a live total and the parts it will write; add a security without leaving the form; turn holdings off for one entry.
- Holdings on the account screen: each entry lists its holdings, and the account says how its value is classified.
- Holdings rows on Update all: each holding starts from its last value, can be changed, added or removed, and the row's total is checked against an optional statement total.
- Screen-shaped reads, form parsing and Tauri commands for all of the above.

Out (and where it goes instead):
- The allocation tab, with allocation at today and past snapshots: step 5 (spec 022). This spec only shows how each account's value will be classified.
- Setting and showing targets: step 6 (spec 023).
- Charts of holdings: step 7 (spec 024). A per-security value over time chart on the account screen is added to [BACKLOG.md](../BACKLOG.md) (#34).
- Prices, fetching them, and revaluing holdings: not planned (spec 017).
- Reading a statement file with the LLM to fill holdings in: phase 5 (pasting JSON the owner's own LLM made is [spec 020](020-paste-holdings.md)) ([BACKLOG.md](../BACKLOG.md) #33).
- Merging accounts from a screen: it stays a command-line action (spec 018). The owner's account merge is done by the agent on his computer when he asks.
- Editing a holding on its own, outside an entry: a holding belongs to an entry, so it is edited with that entry (entry form, or Update all for today's entry).
- Cost basis, a fund split across classes, targets per account: backlog #29, #30, #31 (spec 017).
- Importing holdings from a file: phase 5.

## Design

### Where things live

| Job | Where |
| --- | --- |
| Create and edit asset classes and securities | Settings, card **Securities and asset classes**, screen `/settings/securities` |
| Choose an account's asset class, switch off splitting by holdings | Account form (edit and add) |
| Choose a type's default asset class | Lists screen, Account types card |
| Enter or correct an entry's holdings, for any date | Entry form on the account screen |
| See an account's holdings by date and how it is classified | Account screen |
| Update an account's holdings when a statement arrives | Update all |

The securities screen is separate from the Lists screen because securities are a longer list (every fund and stock the user holds) with more fields than a type or a tax treatment. Asset classes sit on it too, since a security needs a class and the two are set up together.

### Securities and asset classes screen

`/settings/securities` shows a breadcrumb "Settings / Securities and asset classes", the title, and a Details that reads "Asset classes are the groups your net worth is split into. A security is something an account holds, such as a fund, a stock or cash in one currency, and each belongs to one class."

**Asset classes card.** A table of live classes as a tree: each top-level class in order, its children indented below it.

| Column | Shows |
| --- | --- |
| Name | The class name, children indented |
| Used by | A short count text such as "2 securities, 1 account" or "Nothing" (securities, accounts, account types and target lines all count; target lines show as "in your targets"; class figures of a net worth milestone as "in your milestones", and the past mix of [spec 040](040-past-mix.md) as "in the past mix"; each also stops a delete and says so) |
| Actions | Up, Down, Edit, Delete |

Under it, **Add a class**: Name, **Under** (a choice: "Top level", or one of the top-level classes), Add. A new class goes last among its siblings.

- **Edit** turns the row into a form with Name and Under; only one row on the whole screen is edited at a time. Under is offered as Top level only, with a note, when the class has children ("Has classes below it, so it stays top level."). Moving a class to another parent while a target set uses it is refused by the core (spec 017) and the message shows beside Under.
- **Up** and **Down** swap a class with its neighbour among its siblings and renumber that sibling list `1..n` in one write, writing only rows whose order changed, as in spec 013. Up is disabled on the first sibling and Down on the last.
- **Delete** asks in the row "Delete US equity?" with Delete and Cancel. The core refuses a class in use, or one with children, and the message names the count and the fix ("2 securities use this class: move them to another class first."). No browser pop-ups.

**Securities card.** A table of live securities, ordered by class, then symbol, then name.

| Column | Shows |
| --- | --- |
| Symbol | Ticker, with exchange after it when set ("EXA · TSX"); "none" for cash and for things with no ticker |
| Name | The name |
| Kind | Investment, Cash-like (counts as cash), or Cash (plain cash in one currency) |
| Currency | The currency it is valued in |
| Class | The class, shown as "Equities / US equity" for a second-level class |
| Holdings | How many live holdings use it, `0` shown as "None" |
| Actions | Edit, Delete |

Under it, **Add a security**:

| Field | Input | Rule |
| --- | --- | --- |
| Kind | choice: **Investment** (fund, stock, crypto, anything with a price), **Cash-like** (money market fund: held like a fund, counted as cash), **Cash** (plain cash in one currency) | Required. Investment by default |
| Symbol | text, hidden for Cash | Optional; unique with its exchange (core) |
| Exchange | text, hidden for Cash | Optional |
| Name | text | Required, except that Cash fills in "`CODE` cash" when left empty |
| Currency | text, suggestions CAD and USD | A 3-letter code. A plain Cash security is the only one in its currency (core) |
| Class | choice of every live class, labelled "Equities / US equity" | Required. Starts on Cash for Cash and Cash-like kinds, and unset for Investment |
| Notes | text | Optional |

**Edit** turns the row into the same form. While a live holding uses the security, Kind and Currency are shown as text with the note "Used by 4 holdings; kind and currency can't change." (spec 018). Name, symbol, exchange, class and notes can always change. **Delete** asks in the row, and the core refuses a security a live holding uses ("Used by 4 holdings: remove it from those entries first.").

Cash securities are normally created for the user by the core the first time a currency is needed (spec 018), so most users never add one here; the form exists for the rare case of wanting one before an entry needs it, and to rename or reclassify one.

Errors show beside the field they name (`name`, `parent`, `kind`, `symbol`, `currency`, `class`), or at the top of the card for a whole-row error (a refused delete or move). A change shows in the choice lists of the other screens the next time they load.

### Account form

Two additions, shown for asset accounts only (a liability's class always comes from its type):

- **Asset class**: a choice of "Use the type's default (*Equities*)", or any live class, labelled "Equities / US equity". The first option's text names the type's current default class, or "(none set)". Saved as the account's `asset_class_id`; "use the type's default" saves none. An account can't opt out of its type's default, since the model stores "none" and "use the default" the same way; to count it elsewhere, give it a class.
- **Split by holdings** (a checkbox, on by default): "Each holding counts in its own class." with Details "Turn this off to count the account in the class above, for an account kept as one pot. Cash still counts as Cash." Saved as `classify_by_holdings`.

Directly under the choice, a one-line hint from the core says what the choice does: "Entries without holdings count in Equities, except cash." or "Entries without holdings show as Unclassified, except cash." This is the "Classifying value" rule of spec 017 written out for this account (`classification_note` in the core).

### Lists screen: a type's default class

The Account types card on the Lists screen (spec 013) gains a **Default class** column and field: a choice of "None" or any live class, saved as the type's `default_asset_class_id`. It can change at any time, because it only decides how an account without its own class is counted. The Details under the card say: "An account with no class of its own counts in its type's default class, or as Unclassified if there is none."

### Entry form with holdings

The entry form is described in [spec 027, "The entry form"](027-holdings-only-balances.md#the-entry-form): when it offers Manual input and JSON input, switching between one balance and holdings, and the holdings total and Statement total. This section describes its holdings table. A liability's form has no holdings (rule 4 of spec 017).

- **Holdings fields.** A **Holdings** table, one short line per holding, under one row of column headings: Security, Units, Price per unit and Total value. There is one holding per line at every window width. A security's full label shows on hover, since a narrow window cuts it off. Errors show on their own line under the holding, and the New security fields open across the full width.

| Part of the row | Input |
| --- | --- |
| Security | a choice of live securities, labelled "EXA · Example US Equity ETF (USD)" or "CAD cash", sorted by class then name, with a last choice **New security…** that opens the Add a security fields in place (same rules as the securities screen; saving selects it) |
| Units | optional, not for Cash securities or general balances; saved with the holding |
| Price per unit | not for Cash securities or general balances; worked out from the other two and never stored |
| Total value | an amount in the security's currency, the currency shown beside it; may be negative (a margin cash balance, spec 017). This is what counts towards the balance |
| Remove (✕) | removes the row |

- **Any two give the third.** "Fill any two of units, price and total." stands above the headings. Typing in one box works out another, in the core: units move the total (or, with no price, the price); a price moves the total (or, with no units, the units); a total moves the price (or, with no units, the units). So with all three filled, units and price move the total and the total moves the price. The box being written is chosen once per visit to the box typed in. Leaving the units empty also empties a price that wasn't typed. A line with only a total saves as it is, and a pasted or prefilled total changes only when the units or price are typed. A total is rounded to cents, units and price to 8 places; units and price are never made negative.

  **+ Add holding** adds a row. The last row can't be removed ("Needs at least one holding."), and the form refuses to save two rows with the same security. **New security…** starts with the account's currency, and adding the security never saves the entry.
- **Incomplete rows.** The form notes how many rows have no security or readable value ("2 holdings are incomplete"); they are left out of the holdings total. Typing amounts with thousands separators works as everywhere else.
- **Turn holdings off.** On a saved entry that has holdings, **Stop tracking holdings for this entry** asks in place ("Removes this entry's holdings. The balance stays."), then replaces the holdings with the matching balances in one write. The form then shows those balances, so they can be edited.
- **Saving** sends the holdings and no balances. Errors from the core show beside the row and field they name (`holdings.2.value`, `holdings.1.security`, `holdings`), or at the top of the form. The existing rules stay (date not on or after the closing date, no second entry on the same date).

### Account screen

- **Entry rows.** An entry with holdings shows a **Holdings (4)** control that opens a table inside the row: Security, Class (as the core classifies it, for example "US equity"), Value in the security's currency, Units. The newest entry's holdings are open by default; older entries stay closed so a long history stays readable. Parts, totals, ownership and your share show as before, since parts are still the balance record. An entry with holdings can still be edited or deleted as before. **Delete** also deletes its holdings (spec 018).
- **How this account is counted.** The details block gains a line, **Asset class**, with the class's own name and nothing else ("Asset class: US equity"): the account's class, else its type's default. When the newest entry lists holdings counted in their own classes, a "Details..." control says they are used instead. With no class the line reads "No asset class selected for account", and "Details..." explains what it counts as and links to Edit account. A liability shows its type's class, or "Unclassified".
- **Add entry** and **Edit** open the entry form in the mode described above.

### Update all with holdings (replaced by spec 026)

**The Update all page was removed by [spec 026](026-inline-balance-update.md).** What survives of this section is on the entry form: an account with holdings is updated from its entry form, opened by its row's **Update** button (or the pencil), which starts from the latest entry's holdings with their last values (the form's other new-entry opens stay empty, spec 007), and the entry form's holdings mode has the optional **Statement total** field and the check below, converting with the USD to CAD rate in force on the entry's date. The per-line "Last:" and difference marks, the rate box and Balance unchanged beside the holdings are gone (Balance unchanged is the green check on an untouched row, spec 026). The rest of this section is the design as first built.

A row for an account whose latest entry on or before the screen date has holdings is a **holdings row**; every other row works as spec 010 describes.

- **Starting values.** Instead of one field per part, the row shows one line per holding in the latest entry: the security's name and symbol, a Value field starting at its last value, and a Units field starting at its last units when it had one. The amount fields are in each security's own currency, and the line shows "Last: 4,000.00" beside the field as parts do today. A changed value turns green with the difference beneath it, as parts do.
- **Add and remove.** **+ Add holding** adds a line with a security choice (including New security…, as on the entry form). **Remove** on any line leaves that security out of the new entry: a position that has gone from the statement is removed rather than kept at zero. The last line can't be removed. Saving the entry on a day that already has one matches holdings by security, so removed lines are deleted from that entry and the rest are updated (spec 018).
- **Total.** Under the lines the row shows the total the core works out: "Total 19,700.00 CAD" in the account's currency, converting holdings in the other of CAD or USD with the rate box, as a part would. When the row needs a rate and the box is empty, it shows the totals by currency instead ("14,000.00 USD + 5,000.00 CAD"). A currency that can't be converted (neither CAD nor USD, or neither the account's) is shown by itself in the same way. A row never needs a rate to be saved, as in spec 010.
- **Statement check.** An optional **Statement total** field sits under the lines: "Type the total from your statement to check the holdings add up." When it is filled, the row shows one of: "Matches the statement" (the difference is under 0.01), "Holdings are 200.00 CAD short of the statement" or "…200.00 CAD over the statement", or "Needs a USD to CAD rate to compare" (when the total needs a rate and the box has none). It is a check only: it never blocks Save, and the typed total is not stored, because the statement's total is the sum of the holdings the user just typed in. It is in the account's main currency.
- **Save, Balance unchanged, Undo.** Save writes the entry with the holdings and no parts, on the screen date, with no check-in, and the row turns green with "Saved" and Undo, as in spec 010. **Balance unchanged** (offered on stale rows with a latest entry) copies the latest entry's holdings, as spec 018 already does for a holdings entry. **Undo** deletes an entry the save created, or restores the same-day entry as it was, including its holdings: when the previous entry had no holdings, its holdings are deleted and its parts are restored from `previous`.
- **Starting to track holdings.** A row for an asset account with no holdings yet shows **Enter holdings**. It switches that row, for this visit, into a holdings row with no lines and a **+ Add holding** prompt. The first holding saved makes the account's latest entry a holdings entry, and from then on it opens as a holdings row. Switching back isn't offered here: it is done on the account screen (**Stop tracking holdings for this entry**).
- **Counting.** Nothing changes in how updated, stale and the summary count: a holdings entry is an entry on the screen date.
- **The row's Save button** is on when something changed (a value, a unit, an added or removed holding, ownership or book value) and the core reports no errors, as for parts.

### Core: `newt_core::screens`

New and changed items. All structs derive `Serialize`/`Deserialize` and, with the `specta` feature, `specta::Type`. Money crosses as `Amount` (exact string, currency, display text); quantities, shares and other decimals are strings; the UI does no arithmetic. IDs and dates are strings.

**New file `screens/securities.rs`** (the securities screen):

- `securities_screen(db) -> SecuritiesScreen { classes: Vec<ClassRow>, securities: Vec<SecurityRow>, kinds: Vec<ListChoice>, class_choices: Vec<ListChoice>, parent_choices: Vec<ListChoice> }`. `ClassRow { id, name, parent_id, depth, used_by: String, first, last, has_children }` (`first` and `last` among siblings). `SecurityRow { id, symbol, exchange, name, kind, kind_label, currency, class_id, class_label, notes, holding_count, locked }` (`locked` when a live holding uses it).
- `save_asset_class(db, &ClassInput { id, name, parent_id }) -> String`, `delete_asset_class(db, id)`, `move_asset_class(db, id, direction)`.
- `save_security(db, &SecurityInput { id, kind, symbol, exchange, name, currency, class_id, notes }) -> String`, `delete_security(db, id)`.
- An empty `id` adds. Parsing and the error fields as in the tables above. `class_label` is "Equities / US equity" for a second-level class and the name for a top-level one, produced by one core helper used by every screen.

**Changed `screens/accounts.rs`:**

- `AccountInput` gains `asset_class_id: String` (empty means use the type's default) and `classify_by_holdings: bool` (true by default for a new account); `form_choices` gains `classes` (labelled as above) and `type_default_class` per type; `save_account` writes them. `AccountInput` for a liability ignores both.
- `account_form` returns `classification_note` for the account as saved. `form_choices` gains the text for each type's default so the form's first choice can name it. The note for an unsaved choice is read by `classification_note(db, account_input)`, called when the class choice or the switch changes.
- `AccountDetail` gains `asset_class` and `holdings_classed`. `EntryRow` gains `holdings: Vec<HoldingRow>`, where `HoldingRow { security_id, symbol, name, class_label, kind_label, value: Amount, quantity: Option<String> }`, ordered by security name.

**Changed `screens/entries.rs`:**

- `EntryInput` gains `holdings: Vec<HoldingInput>`, `HoldingInput { security_id, value, quantity }` (all strings); with holdings, `balances` is empty. `save_entry` parses amounts and quantities the same way parts are parsed (separators stripped), refuses the screen-only errors (a row with no security: `holdings.N.security`; duplicate security: `holdings.N.security`; the last row removed), then calls the core `save_entry`. The core's message "This entry's balance comes from its holdings…" can't come from a screen save, since the screen sends no parts. Core refusals are mapped to rows by security.
- `entry_form` returns `holdings` (an existing entry's, or a new entry's starting rows from the latest entry's holdings with empty values), `mode` (`balance` or `holdings`), `can_use_holdings` (asset accounts), and `security_choices: Vec<SecurityChoice { id, label, currency, kind }>`.
- `holdings_preview(db, account_id, &[HoldingInput]) -> HoldingsPreview { balances: Vec<HoldingsBalancePreview { kind_label, amount: Amount }>, summary: String, note: String }`, the grouping of spec 017 applied to what is typed, without saving. Rows with an empty or unreadable value are left out of the sums and come back as errors on `holdings.N.value` only when the form is saved, not while typing; the preview just notes how many rows are incomplete ("2 holdings are incomplete"). `EntryForm` also carries `default_balances` (empty balances) for switching back from holdings.
- `clear_entry_holdings(db, entry_id)`: deletes every live holding of the entry in one write, leaving its parts as they are.

**Changed `screens/update_all.rs`:**

- `UpdateRow` gains `holdings_mode: bool`, `can_enter_holdings: bool` and `holdings: Vec<HoldingRow>` for the last entry (so the screen can show "Last: …"). `start` (the `RowInput`) gains `holdings: Vec<RowHolding>`, `RowHolding { security_id, value, quantity, added }`, with each last value and unit; for an account in holdings mode `start.parts` is empty.
- `RowInput` gains `holdings: Vec<RowHolding>`, `statement_total: String` and `use_holdings: bool` (true when the row is in holdings mode, including after Enter holdings). A holdings row has no parts in its input, and a plain row has no holdings.
- `check_update_row` returns, for a holdings row, `holdings: Vec<HoldingCheck { changed, difference }>` (as `parts` does), `total: RowTotal` (see below), `statement: StatementCheck { state, difference }` with `state` one of `none`, `matches`, `short`, `over`, `needs_rate`, and errors with fields relative to the row (`holdings`, `holdings.1.value`, `holdings.1.security`, `statement_total`). A statement total that doesn't read is reported on `statement_total` and the check is skipped, but it never makes the row unsavable, because the field is only a check. `changed` covers any value, unit, added or removed holding, the ownership and the book value.
- `RowTotal { in_account_currency: Option<Amount>, by_currency: Vec<Amount> }`: `in_account_currency` is set when every holding can be converted with the rates in hand (the account's own currency needs none; the rate box covers CAD and USD); otherwise only `by_currency` is set.
- `save_update_row` saves a holdings row's entry through the core with the holdings and no parts, and returns `RowSaved` as before. `RowUndo.previous` is an `EntryInput` that now carries `holdings`. `undo_update_row` on a same-day entry that gained holdings clears them with the core's `delete_holding` for each and then saves `previous` (parts) in the same write.
- `save_unchanged_row` and `mark_unchanged` already copy holdings through `unchanged_copy` (spec 018); this spec adds tests that the rows they return are holdings rows.

**Changed `screens/lists.rs`:** `TypeInput` and `TypeRow` gain `default_class_id` and its label; `ListsScreen` gains `class_choices`. Saving a type writes `default_asset_class_id`; a class must be live (core).

### Tauri commands

One per core function, each a single call into `newt_core::screens` with the managed database: `securities_screen`, `save_asset_class`, `delete_asset_class`, `move_asset_class`, `save_security`, `delete_security`, `holdings_preview`, `clear_entry_holdings`, and `classification_note`. Existing commands keep their names and gain the new fields. The `check_update_row`, `save_update_row` and `save_unchanged_row` signatures are unchanged except for the larger structs. Bindings are regenerated with `cargo test -p newt-app -- --ignored write_bindings`.

### UI

- `app/src/routes/settings/securities/+page.svelte` renders `app/src/lib/SecuritiesManager.svelte`. It reuses the row-edit, confirm-delete and move behaviour of `ListsManager` (extract what the two share into `ListCard.svelte` or a small helper rather than copying).
- `app/src/lib/Settings.svelte` gets the **Securities and asset classes** card with an "Edit securities and classes" link.
- `app/src/lib/AccountForm.svelte` gets the two fields and the note. `ListsManager.svelte` gets the Default class column and field.
- `app/src/lib/EntryForm.svelte` gets the holdings table (a `HoldingsEditor.svelte` component) and the mode switch. `AccountDetail.svelte` shows the holdings control and the Asset class line.
- `app/src/lib/UpdateAll.svelte` renders a holdings row with `HoldingsEditor.svelte`; the row's total and statement check come from `check_update_row` like the parts' differences, with the same stale-answer rule (the UI ignores an answer that arrives after a newer change was sent).
- `HoldingsEditor.svelte` takes the rows, the security choices, a way to create a security, and callbacks. It holds no logic beyond showing what the core returns and sending what was typed. Amounts stay strings end to end.
- `testing.ts` gains made-up securities, classes and holdings (Example Broker, "EXA", "EXC", "EXMM") for component tests.

### Part A notes

- `classification_note` is its own command, called by the account form on load and whenever the type, class or switch changes; `account_form` does not carry the note, so the form's data stays one struct of typed fields.
- The Lists screen's `ListCard` already served both lists, so the Default class column is one more field on it; the securities screen has its own component because its two tables have different columns.
- Classes are written with the core's own rules (spec 018); the screen adds only the readable messages (counts in "Can't delete US equity: 1 security uses this class…") and renumbers siblings on a move.

### Part B notes

- `holdings_preview` returns the parts, a ready-made `summary` line ("Balance: Invested 14,000.00 USD, Cash 1,000.00 CAD") and a `note` counting incomplete rows; it uses the same grouping function as `save_entry`, so the two always agree. Rows with no value yet are skipped, not reported as errors, while typing.
- `clear_entry_holdings` deletes each holding row directly rather than through the core's per-holding delete, which would rewrite the parts after every row.
- The account screen reloads after **Stop tracking holdings** so the entry's Holdings list disappears at once.

### Decisions made in this spec

Also recorded in [DECISIONS.md](../DECISIONS.md):

1. Asset classes and securities get their own Settings screen rather than more cards on the Lists screen, because securities are a longer, richer list that grows as accounts are filled in. Types' default class lives on the Lists screen with the type.
2. Holdings are edited with their entry (the entry form, opened by Update for today), never on their own: a holding is a line of a statement on a date, so changing it means changing that date's entry. This keeps the "parts match holdings" rule in one write.
3. Update all lets a holdings row **remove** a holding, unlike a part, which can only be set to 0. Parts are an account's balance kinds and carry its history; holdings are the lines of the latest statement, and a position sold between statements is simply not on the next one. Saving on a day that already has an entry matches by security (spec 018).
4. The statement check is a warning only and nothing is stored: a statement total isn't data the model keeps (the sum of the holdings is). It never blocks Save, because statements sometimes include items the owner doesn't track as holdings, and blocking would make Update all unusable on those days.
5. A new entry starts from the previous holdings: from Update with their last values (spec 026), from Add entry with empty values (spec 007), exactly as parts do.
6. The statement check converts only between CAD and USD, using the stored rate in force on the entry's date. Other currencies are compared in their own currency, or reported by currency, and are never guessed.
7. The core produces the plain-language sentence for how an account is classified, so the account form, the account screen and (next step) the allocation tab say the same thing in one place.

## Acceptance criteria

- [x] `/settings/securities` lists classes as a tree and securities in order with their use counts; classes and securities can be added, edited, and deleted when unused; classes can be moved among their siblings. Each write is one logged write (core tests check the `changes` rows).
- [x] Every rule of spec 017 reachable from these forms is refused with the message beside the right field and nothing saved (core tests): empty or duplicate class name, a third class level, a class moved under a parent while a target set uses it, deleting a class in use or with children, a duplicate symbol and exchange, a second plain Cash security in a currency, a security with no class, a bad currency, changing kind or currency of a security a holding uses, deleting a security a holding uses.
- [x] The account form saves the asset class and the split-by-holdings switch; "use the type's default" saves none; a liability ignores both; the classification hint reads correctly for each of spec 017's four classifying rules (core tests).
- [x] The Lists screen saves a type's default class and refuses a deleted class (core tests; component test).
- [x] The entry form saves an entry as holdings with the parts the core writes (spec 017's "brokerage account" and "money market" examples with their numbers); the preview shows those parts before saving; a new entry starts with the previous holdings and empty values; a plain entry can be switched to holdings and an entry's holdings can be turned off, keeping its parts (core tests and component tests).
- [x] The account screen shows each entry's holdings with their classes and units, the newest entry's open, and the Asset class line; deleting an entry deletes its holdings (core and component tests).
- [x] Update all shows a holdings row starting from the last values; a changed value is marked with its difference; a holding can be added and removed; the total follows the rate rules; the statement check shows matches, short, over and needs-rate with hand-worked numbers; Save writes an entry with holdings and no parts; Undo restores the same-day entry including when it had no holdings before; Balance unchanged and Mark the rest unchanged give holdings rows (core tests and component tests).
- [x] Enter holdings turns a plain row into a holdings row and, after Save, the account opens as a holdings row (core and component tests).
- [x] Playwright flows cover the securities screen and entering holdings from the account screen; Update all's holdings rows, statement check, Save and Undo are covered by core tests and component tests (the existing Update all flow also runs against the new row fields).
- [x] No business logic or money arithmetic in Svelte or Tauri commands; every amount, quantity and share crosses as a string; labels come from the core.
- [x] `cargo fmt`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`, `npm run check`, `npm run test` and `npm run test:e2e` pass; `bindings.ts` is regenerated and current.
- [x] Docs updated: ARCHITECTURE (new screens module and routes), REQUIREMENTS if a line changes, NEXT_STEPS, PHASE_2_PLAN, this spec's status, the specs index; BACKLOG #34.

## Manual check (owner, end of step 3)

Open the app on your database (or a copy):

1. Settings, **Securities and asset classes**: check the starting classes are there, add one security (for example one of your funds, with its class) and edit its name.
2. Edit one investment account: pick its **Asset class**, read the sentence under it, save.
3. On that account's screen, **Add entry**, choose **Use holdings instead** and **Manual input**, add two or three holdings from a recent statement (and a cash line), watch the holdings total, and save. Open the entry's **Holdings** list.
4. Open **Update all**: the account's row shows the same holdings starting at their values. Change one value, type the statement total, and check the message. Save, then Undo.
5. Try **Stop tracking holdings for this entry** on a test entry and check its balance stays.

Then the agent can fold the separate cash account into its main account on your Mac (spec 018's manual check), and you can look at the result on those two accounts.

## Open questions

None that need the owner. The one thing the owner will see that spec 017 didn't fix is where the screens sit and how holdings are typed; both follow the existing screens (the Lists screen, the entry form, Update all rows), and the smaller choices are under "Decisions made in this spec".

## Lesson

None for now: lessons are paused. When resumed, a lesson on this step would cover sharing one editor component between two screens, and showing a derived value (the entry's parts) as a live preview from the core.

## Part C notes

- Securities for the holdings editor on Update all come from a separate `security_choices` command, so the Update all screen shape stays unchanged. The screen reloads them after New security.
- The statement check is a warning only: an unreadable or differing statement total never stops a save. The core words every message (matches within 0.01, short, over, needs a USD to CAD rate).
- A row with holdings sends its lines and no parts; the core derives parts when it saves, and Undo of a same-day entry that gained holdings removes them again in one write.
- Balance unchanged and Mark the rest unchanged copy the latest entry including its holdings.

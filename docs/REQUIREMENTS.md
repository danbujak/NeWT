# Requirements

Last updated: 23 Dec 2026 (Targets and Charts). This is a living document. Change it as needs change, and record significant changes in [DECISIONS.md](DECISIONS.md).

Priorities:
- **Must:** phase 1, a better version of the spreadsheet.
- **Should:** soon after phase 1.
- **Could:** later.

Phase numbers refer to the plan in the [README](../README.md).

## Accounts

- **Must:** Create, edit and close accounts. Each account has a name, institution, category (asset or liability), type, tax treatment (for example TFSA, RRSP or unregistered), currency, ownership %, an optional account number or last 4 digits, and notes.
- **Must:** Each account has a stable ID, so renaming an account never breaks its history.
- **Must:** Closed accounts keep their full history and are hidden from current views by default.
- **Must:** The type and tax treatment lists can be edited. They start with the spreadsheet's lists.
- **Must:** Related accounts can be grouped, for example a property and its mortgage, so they show as one item.
- **Should:** Tags (for example emergency fund, house fund, joint) for grouping beyond type.
- **Should:** Optional beneficiaries on each account (name, relationship, percentage), and a PDF summary of every open account for estate planning ([spec 042](specs/042-estate-summary.md)).
- **Could:** Estate notes on each account.

## Balance entries

- **Must:** Add a dated entry to an account, with a balance and notes.
- **Must:** An entry's balance is one amount, or a list of holdings whose sum is the balance ([spec 027](specs/027-holdings-only-balances.md)). Older entries that split cash and invested keep both figures.
- **Must:** Liabilities are stored as positive amounts owed and shown as negative in net worth. The credit limit is an optional field on the account.
- **Must:** Past entries can be edited or deleted.
- **Must:** The Accounts page has one Update button that turns every account's balance into a text box (each with accept, cancel, or open the full entry form), and the Updated column is shaded green for accounts updated in the last 7 days, with dark green text for those updated today. Each balance is saved on its own. Accounts with several balances or holdings update through the entry form, which starts from their last values ([spec 026](specs/026-inline-balance-update.md)). Any account can still get an entry on any date.
- **Must:** Record a snapshot (a check-in) for a chosen date, separately from updating balances. It uses each account's latest balance on that date, and warns before recording when some accounts haven't been updated since the last snapshot. History and growth figures are measured at snapshots.
- **Should (phase 2):** A History page shows every balance entry of every account in one table (a column per account, a row per date with an entry, always all of history, with the net worth on each date first), so a day's entries can be deleted together, with a confirmation and an Undo, and each balance shows how much it moved since the account's previous entry. Closed accounts are hidden there until Show closed is ticked ([spec 028](specs/028-history-table.md)).
- **Should:** Assets such as property and vehicles keep both a cost basis and a market value, so appreciation is calculated instead of entered as its own row.
- **Should:** A property keeps its assessed value by date, apart from its value on the books and outside net worth, and compares the two against a typed target ([spec 038](specs/038-assessed-values.md)).
- **Should (phase 2):** Holdings level tracking for brokerage accounts: each holding's value as on the statement (units optional). Prices are not fetched, and holdings are not revalued between updates. Cash is a holding too, one per currency, so an account's holdings add up to its whole balance, and the account's balance is worked out from its holdings. See [spec 017](specs/017-holdings-model.md) and [PHASE_2_PLAN.md](PHASE_2_PLAN.md).
- **Should (phase 6):** Each holding can record its total cost, and the dashboard shows how much of net worth is untaxed: pre-tax accounts plus gains not yet sold ([spec 047](specs/047-cost-and-untaxed.md)).
- **Should (phase 2):** Paste holdings: paste JSON that the user's own LLM made from a statement, using a prompt NeWT supplies, into the entry form to fill an account's holding lines, creating unknown securities once the user picks a class. NeWT makes no LLM call. See [spec 020](specs/020-paste-holdings.md).
- **Should (phase 2):** Every account's value is placed in an asset class (a two-level list you can edit), so allocation covers the whole net worth, including real estate as equity, cash and other assets.
- **Should (phase 2):** An allocation tab with Set targets, which saves the targets as a dated set.
- **Should (phase 2):** An account can be merged into another with its history, so a brokerage's cash kept as its own account can be folded into the brokerage account.
- **Should:** A plan: steps to take on or after a date, things not to buy until a date, and notes, reachable from Allocation and the Dashboard ([spec 044](specs/044-plan.md)).
- **Should:** Help in the app: an overview and a topic per screen ([spec 046](specs/046-help.md)).

## Net worth and history

- **Must:** Net worth as of any date. Each account counts at its latest balance on or before that date, weighted by ownership %.
- **Must:** Totals by category, type, tax treatment, institution and currency, both now and for any past date.
- **Must:** Import the spreadsheet's history: account level snapshots back to 2012 (Archive and year tabs). The History tab's totals are used to check the import, not stored.
- **Should:** Methodology changes are recorded as dated notes that show on charts.
- **Should:** Show how much of each period's change came from contributions and how much from growth. Built as far as balances allow ([spec 041](specs/041-why-it-changed.md)): exchange rate, market prices where units are recorded, property, and money in or out.

## Currency

- **Must:** Each account has a main currency, and an entry can hold amounts in several currencies (for example USD and CAD cash in one brokerage account). CAD is the default display currency, with USD available as a toggle.
- **Must:** The FX rate used on each date is stored, so past totals don't change when today's rate changes.
- **Must:** FX rates are fetched automatically from the Bank of Canada for the date balances are updated or a snapshot is recorded (the latest business day on or before it) and can be overridden by hand. The rate's source and date are shown wherever it is used. Without a connection, the rate is typed by hand. The sidebar shows the rate in use, fetching a newer one by itself when it is not dated today (spec 032).
- **Should:** Historical FX rates for past dates are filled in automatically from the same source.

## Charts and insights

- **Must:** A chart of net worth over time, plus a stacked breakdown by category.
- **Must:** History charts for a single account and for a single type.
- **Must:** The spreadsheet's growth metrics: change since the last check-in, YoY change and %, and average monthly growth since the start, over 2 years and for the latest period.
- **Should (phase 2):** Current allocation vs target allocation, calculated from holdings.
- **Should (phase 2):** Each snapshot shows the asset allocation on its date against the targets in force on that date. It is computed from holdings and the date-versioned targets, not stored with the snapshot.
- **Should (phase 2):** Target allocations keep their history. Each set of targets has an effective date, and a new set doesn't overwrite the old one. A past date's allocation is compared with the targets in force on that date, and the history of target changes can be viewed.
- **Should (phase 2):** The spreadsheet's other Summary charts (year-over-year growth over time, assets with appreciation, breakdown by asset class), allocation charts, and choosing which charts the dashboard shows.
- **Should (phase 3):** Net worth milestones by date, split by the target allocation ([spec 037](specs/037-milestones-from-allocation.md)), projections with a coast curve (built, [spec 030](specs/030-projections.md)), retirement levels with typed rates of return (built, [spec 031](specs/031-retirement-levels.md)), and pensions and other income counted from their start age (built, [spec 043](specs/043-pensions.md)).
- **Should (phase 3):** Create any number of named series, typed as dated values (for example a benchmark or a friend's net worth) or worked out from a starting amount, yearly saving and growth (for example an old plan), and see them plotted beside net worth. They are only ever stored in your own database. Dated goals and series are kept together on **Targets**; the projection and other charts are on **Charts** (built, [spec 033](specs/033-series.md)).
- **Should (phase 3):** Past dates show a split by asset class estimated from the spreadsheet's half-yearly figures where holdings are unknown, marked as an estimate, without changing net worth ([spec 040](specs/040-past-mix.md)).
- **Could (phase 4):** Tracking of income, tax and savings rate: past years as typed, and new years worked out from lines typed in named sections (a year, a quarter or any period within a year), each startable from another's rows ([spec 036](specs/036-income.md)).
- **Could (phase 4):** A Sankey diagram for each year (how amounts flow from sources to uses), drawn from the same yearly totals.
- **Could (phase 5):** A chat pane on every screen with a built-in LLM that answers questions about trends, using read-only queries over the user's data, and shows what was sent. Each user connects with their own Claude plan (through Claude Code) or API key ([spec 039](specs/039-ai-chat.md)).

## Data in and out

- **Must:** Export everything to CSV or JSON at any time.
- **Must:** Export all data to a single backup file, and import that file to restore it, on the same device or a new one. Export then import gives back exactly the same data: every account, entry, part, FX rate, note, check-in and ID. The backup file is a copy of the database; restoring replaces all current data, after saving a safety copy of it.
- **Should:** Save a PDF of where things stand, with pages that fit a phone screen, to read away from the computer: made from any snapshot, as of its date ([spec 045](specs/045-snapshot-pdf.md)).
- **Should:** Treat databases as ordinary documents: open, close, make a new one, save under a new name, rename (each database stores its name, shown in the sidebar and window title), and pick from a recent list. **Load Sample** builds a database of made-up data at a file the user chooses; afterwards it is treated like any other database (no banner, no special rules). The last database is reopened at the next start. See [spec 025](specs/025-databases-as-documents.md).
- **Must:** A backup is written automatically once a day to a folder the user picks, and old daily backups are pruned.
- **Should (phase 5):** Paste or attach statements and CSVs in the chat, which an LLM reads into draft entries you confirm, including a brokerage account's holdings and their values. It never saves by itself ([spec 039](specs/039-ai-chat.md)).
- **Not planned:** Bank linking through an aggregator. Values come from manual entry or uploaded statements.

## Users, privacy and publishing

- **Must:** Data stays on the user's own device in a local file. No account or sign-in is needed to use the app. Sign-in only applies to the optional sync service.
- **Must:** Each user's data is a separate file. Every record has a globally unique ID and every change is logged, so sync can be added later without a rewrite.
- **Should:** Sync between a user's own devices through a server that only sees encrypted changes.
- **Could:** An app lock (password or Touch ID) and encryption of the data file at rest.
- **Should:** Encryption and an audit trail of edits to past entries. (Backups and restore are covered under Data in and out.)
- **Should:** Open source readiness: no secrets or personal data in the repository, a license, setup docs and easy self-hosting.
- **Could:** A read-only view to share with a partner, or a beneficiary access feature.

## Non-functional

- **Must:** Works well on desktop.
- **Should:** Usable on a phone for a quick check-in. This needs sync first.
- **Must:** Fast with decades of history.
- **Must:** Money is stored as exact decimals, never floating point, and every amount carries its currency.
- **Should:** The code is tested, version controlled, and deployable by Dan.

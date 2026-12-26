# 042: Beneficiaries and the estate summary

Status: Done
Phase: 5
Depends on: [spec 001](001-data-model.md), [spec 007](007-accounts-screens.md)
Last updated: 2026-12-26

## Goal

Record who each account goes to, and save a one-click PDF of every open account for an executor or estate planner.

## Scope

In:
- Optional beneficiaries on each account.
- An "Export estate summary" button on the Accounts list that saves a PDF.

Out (backlog #11):
- Primary and contingent designations, and free-text estate notes beyond the account's notes.

## Design

### Beneficiaries

- Table `beneficiaries` (migration 0018): `account_id`, `position`, `name`, `relationship`, `percent`, soft deleted like other rows and written through the logged write path.
- Any account can have them, debts too. They play no part in any calculation.
- The account form has a "Beneficiaries (optional)" section: rows of Name, Relationship, % and a remove button, and **+ Add beneficiary**. Relationship is free text, with Spouse, Partner, Child, Parent, Sibling, Estate and Charity suggested.
- A row left wholly empty is dropped. Otherwise name, relationship and percentage are all needed, each percentage is more than 0 and at most 100, and an account's percentages add up to at most 100 (less is allowed). A broken rule saves nothing and shows beside the section.
- The account screen lists them on one line.
- Deleting an account deletes them. A merge (spec 018) moves the source's to a target that has none, and otherwise drops them.
- The JSON and CSV exports include the table (format version 16). The chat assistant's lookups don't return them.

### The PDF

- The button sits at the right of the Accounts list's button row, when there is an open account. It asks where to save (suggesting `Account summary.pdf`) and then shows "Saved to <path>".
- Built by `newt_core::estate` with the `pdf-writer` crate and the standard Helvetica fonts, on Letter pages. Characters outside the Windows-1252 set print as `?`.
- Heading "Account summary", "For estate planning · Prepared <date>"; three boxes for assets, debts and net worth.
- Accounts open today, under their institution (no institution: "Other", listed last), with each institution's total.
- Columns: account name with the last 4 digits of its number, type with tax treatment, the share owned, beneficiaries, and your share of the value as of the latest entry, in whole units of the display currency. Debts are negative. An account with no entry shows a dash.
- Notes at the end say the values are rounded, that full account numbers and passwords are left out, and that it is not a legal document. Every page is numbered.
- With an exchange rate missing, nothing is saved and the message names the pair.

## Acceptance criteria

- [x] Beneficiaries can be added with +, changed and removed, and the rules above are enforced
- [x] The button saves a PDF laid out as above
- [x] Core and UI tests cover both

## Open questions

None.

## Lesson

None.

# 016: Rename accounts in bulk (CLI)

Status: Done
Phase: 1
Depends on: [015 account names](015-account-names.md), [012 CLI](012-cli-queries.md)
Last updated: 2026-12-21

## Goal

Fix many account names in the live database at once, without editing each account in the app and without re-running the spreadsheet import (which is a one-time history load, see [spec 006](006-spreadsheet-import.md)).

## Design

`newt-cli rename-accounts <file> [--db <path>]` reads a TOML file and renames accounts in one write: all of them or none.

```toml
[[rename]]
from = "Example Bank TFSA"        # the account's current name
to = "TFSA"                       # its new name
institution = "Example Bank"      # optional: only the account with this institution
number_hint = "1234"              # optional: only the account with these last 4 digits
```

- `newt_core::rename::rename_accounts` does the work through the normal write path (`update_account`), so each rename is one logged change and the account keeps its ID, entries, notes and group.
- Each rename must match exactly one live account by its current name, narrowed by `institution` and `number_hint` when given. No match is an error, unless an account matching the filters already has the new name (then it is counted as unchanged, so running the file twice is safe). More than one match is an error asking for the institution or last 4 digits.
- Nothing else about the account changes. The rename file names real accounts, so it is kept outside the repository like the import map.
- Back up first (`newt-cli backup <file>` or Settings) and close the app while the command runs.

## Acceptance criteria

- [x] A rename keeps the account ID and writes one logged change; running it again writes nothing (core test).
- [x] A failing entry writes nothing (core test).
- [x] Shared names need an institution or last 4 digits to pick one (core test).
- [x] The file is validated: `from` and `to` required, unknown keys refused (core test).
- [x] `cargo fmt`, `clippy -D warnings` and `cargo test` pass.

## Open questions

None.

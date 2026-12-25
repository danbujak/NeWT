# 029: Goals

Status: Superseded on screen by [037 net worth milestones](037-milestones-from-allocation.md)
Phase: 3
Depends on: [027 holdings as the only balance record](027-holdings-only-balances.md)
Last updated: 2026-12-25

Build plan (historical): [029-goals-plan.md](029-goals-plan.md).

## Goal

Goals once let the owner set targets for buckets by date. [Spec 037](037-milestones-from-allocation.md) replaced buckets with asset classes: the screens, sorting, income lines and the credit card rule are gone. This spec covers what remains: the stored figures and the import of past figures.

## Scope

In: the tables and their rules; `newt-cli import-goals`. Out: any screen (see spec 037).

## Design

### Buckets and items

A **bucket** is a named group with an optional group heading, description and income setting. A security or an account can be in one bucket (a currency security can't; cash goes with its account). No screen edits this any more. Merging accounts keeps the target account's bucket. Deleting a bucket is refused while any date has a figure for it.

### Data (every write logged)

| Table or column | Holds |
| --- | --- |
| `goal_buckets` | `name` (unique among live), `group_name`, `description`, `income` (`none`, `income`, `withdrawal`), `sort_order`, `deleted_at` |
| `securities.bucket_id`, `accounts.bucket_id` | The item's bucket, nullable |
| `goal_years` | One milestone date: `date` (unique among live), `net_worth_target`, `rent_target`, `rent_actual`, `notes` (all optional), `deleted_at` |
| `goal_amounts` | `date`, `bucket_id`, `target`, `actual` (optional; unique live per date and bucket), `deleted_at` |
| `settings` rows | `goals_income_rate`, `goals_withdrawal_rate`, `goals_rent_now` |

Money is exact decimal text, in CAD unless marked `USD` (spec 032). The tables are in the JSON and CSV exports. Sets were once yearly: migration 0007 dates each year's figures 31 December of that year. Old backups restore with no buckets.

### Past figures from the spreadsheet

`newt-cli import-goals <file.toml> --db <path> [--dry-run]`, run by an agent for the owner. The file is private and never committed.

```toml
[[bucket]]
name = "Bonds"
group = "Investments"
income = "withdrawal"

[[year]]
year = 2025
rent_target = "6000.00"
rent_actual = "6000.00"
net_worth_target = "900000.00"   # only for a year with no bucket targets

[year.buckets]
"Bonds" = { target = "70000.00", actual = "60000.00" }
```

A `[[year]]` entry is the goal set of 31 December of that year; `date = "2027-06-30"` in place of `year` names any other date. Buckets are matched by name, ignoring case; existing ones are left as they are. A bucket the file names that isn't there is reported, and the import is refused unless `--create-buckets` is given, so a different spelling can't make a second bucket. The figures of each set listed are replaced, in one write, after a safety backup: a figure the file leaves out of a listed set is removed, and a set left with none is deleted. The rent actual of a set not yet passed is kept, and so is a milestone's note. A listed set that has bucket targets keeps its typed net worth, which the file can't name beside them. An `actual` for a date from today on is refused. `--dry-run` lists the buckets matched, missing and not named, and every figure that would be added, replaced or removed. A file that changes nothing writes nothing.

## Acceptance criteria

- [x] `import-goals` brings in a made-up file; `--dry-run` writes nothing.
- [x] `cargo test --workspace` passes.

## Open questions

None.

## Lesson

None.

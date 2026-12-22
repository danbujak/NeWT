# 029 build plan: Goals

Spec: [029](029-goals.md). Build after the spec 027 entry form has merged (both change `bindings.ts`). Five PRs, in order, each useful on its own. All rules live in `newt-core`; the screen contract goes in a new `screens/goals.rs`. Each PR adds core tests and component tests and marks its part of the spec.

| PR | What the owner gets | Work |
| --- | --- | --- |
| A | A Goals screen: type buckets, put items in them by hand, see today's value in each | Migration for `goal_buckets`, `securities.bucket_id`, `accounts.bucket_id`; model, write path, export; bucket split in `calc.rs` (next to `place_line`); merge keeps the bucket; sidebar entry, Edit buckets (without income), "What is in each bucket", today's actuals, the unsorted banner; sample buckets |
| B | Sorting with their own AI chat | Prompt, answer reading (reuse `extract_json` from `paste_holdings.rs`), one-write save; the Sort holdings page; flow test |
| C | Targets and gaps for this year, next year and further out | Migration for `goal_years`, `goal_amounts` (with the actual and rent columns); delete rule; Edit targets; "This year and next" and "Further out"; sample targets |
| D | Yearly income | Income setting per bucket and the two rates in Edit buckets; the income table |
| E | Past years, with the spreadsheet's figures | Finished-year rule; "Past years" table; stored actuals in Edit targets; `newt-cli import-goals`; AGENTS.md command row |

The `income` column is part of PR A's migration, unused until PR D. After PR E, the agent drafts the owner's import file outside the repository from their spreadsheet, runs it with `--dry-run`, then for real with their go-ahead.

# Decision log

Newest first. Each entry records what was decided and why. To change a decision, add a new entry rather than editing an old one.

| Date | Decision | Why |
| --- | --- | --- |
| 2026-12-19 | Track progress in markdown docs (README, requirements, decisions, next steps) in this folder | Keeps the plan beside the code, and the docs can move into the GitHub repository later |
| 2026-12-19 | Friends are the first outside users, and the project may be open sourced later | So every record belongs to a user from day one, and the repository must never contain secrets or personal data |
| 2026-12-19 | No bank linking. Values come from manual entry or uploaded statement exports | Aggregators cost money and their Canadian coverage is patchy. Statement upload with LLM parsing covers the convenience. |
| 2026-12-19 | Keep all of the spreadsheet's planning features, in phases: 1 core net worth, 2 holdings, 3 planning, 4 income and import | Dan wants to keep everything the spreadsheet does. Holdings come before goals because goal buckets (bonds, SCHD, growth stocks) are groups of holdings, so goal numbers can be calculated instead of typed. |
| 2026-12-19 | Holdings tracking is the first feature after core net worth | Dan wants it soon. It changes how account value is calculated, so the data model allows it from day one. |
| 2026-12-19 | "Update all" is the usual flow but is never enforced | Dan updates everything at check-ins, but any account can get an entry on any date. Net worth carries each account's latest balance forward. |
| 2026-12-19 | Build one tool rather than separate apps | Planning features read the same accounts and history, so one shared data store avoids retyping numbers |
| 2026-12-19 | Build an LLM into the tool | Dan wants it to parse and check pasted entries, and to answer questions about trends |
| 2026-12-19 | Use Rust for at least part of the stack, most likely the backend | Dan wants to learn Rust, and it isn't a major hurdle for this kind of app |
| 2026-12-19 | Start from a new data model instead of copying the spreadsheet's structure | The spreadsheet's overloaded columns, multi-row accounts and name-based linking are what we're fixing. Its history will be imported. |

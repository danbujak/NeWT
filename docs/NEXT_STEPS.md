# Next steps and open items

Last updated: 19 Dec 2026.

## Next steps (in order)

1. [ ] **Tech stack.** Choose the backend (Rust), front end, database, hosting, sign-in and LLM provider.
2. [ ] **Data model.** Design users, accounts, entries with parts, FX rates and annotations, with holdings in mind.
3. [ ] **UI mockups.** Sketch the dashboard, the accounts list and the "update all" screen.
4. [ ] **Lessons plan.** Decide the format and topics of the lessons that accompany the build.
5. [x] **GitHub repository.** Created at [danbujak/NeWT](https://github.com/danbujak/NeWT) (private), with these docs in it.
6. [ ] **Build phase 1.** Core net worth tracking, including the history import from the spreadsheet.

## Open items

| Item | Notes |
| --- | --- |
| Tech stack | Inputs: Rust for at least the backend, a web app friends can use, separate data per user, holdings and an LLM later, possibly open source |
| Lessons | One short lesson per milestone, tied to the code just written. Possible topics: Rust basics and the data model, the web API, the database, the front end, deployment, agentic development. |
| LLM provider and privacy | Which provider to use, and what financial data is acceptable to send to it |
| Hosting for friends | Where it runs, and how their data is protected and backed up |
| License | Which license to use if it becomes open source |

## Ideas list

A running list of Dan's ideas, with a first take on each. When an idea is settled, it moves to [DECISIONS.md](DECISIONS.md) and, if it adds a requirement, to [REQUIREMENTS.md](REQUIREMENTS.md).

| # | Idea | Added | Status | First take |
| --- | --- | --- | --- | --- |
| 1 | Use Rust for at least part of it | 2026-12-19 | Decided | The backend is the natural fit (data model, net worth math, imports). Expect a slower start while learning. |
| 2 | Built-in LLM to parse and check pasted entries and answer trend questions | 2026-12-19 | Decided, phase 4 | Pasted text becomes suggested entries that you confirm before saving. For questions, it looks up real numbers rather than guessing. |
| 3 | One tool covering goals, retirement levels and holdings | 2026-12-19 | Decided | One app made of parts that share one data store, built in phases |
| 4 | Discuss the right tech stack | 2026-12-19 | Open | Next step 1 |
| 5 | Lessons so Dan understands what's being built | 2026-12-19 | Open | Next step 4 |

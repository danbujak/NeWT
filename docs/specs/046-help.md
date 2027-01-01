# 046: Help

Status: Done
Phase: 5
Depends on: the screens it describes
Last updated: 2027-01-01

## Goal

The owner, and anyone new to NeWT, can read in the app what each screen is for and how to fill it in.

## Scope

In:
- A **Help** screen at `/help` with an overview and one topic per sidebar screen.
- A **?** button at the bottom of the sidebar, beside Settings.

Out:
- Search, pictures inside help, and a menu in the system menu bar.
- Hints on the screens themselves, which belong to each screen's spec.

## Design

- The **?** button opens Help at the topic of the screen you are on. Account and group screens open Accounts, Why it changed opens Dashboard, the screens under Settings open Settings, and anything else opens the overview.
- Topics are listed on the left: Overview, then the sidebar screens in sidebar order. One topic shows at a time: its title, a one-line summary, short headed lists and a link to the screen.
- The text is data in `app/src/lib/help.ts`. It uses no real figures, names or institutions. A change to what a screen does updates its topic in the same PR.
- **?** is a link like the other sidebar items, so it leaves a half-filled form as they do.
- The screen reads nothing from the database and calls no command.

## Acceptance criteria

- [x] Every sidebar screen has a topic, checked by a test
- [x] **?** opens the topic of the current screen
- [x] UI tests and `svelte-check` pass
- [x] Docs updated (DECISIONS, REQUIREMENTS, AGENTS)

## Open questions

None.

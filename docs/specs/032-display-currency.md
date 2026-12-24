# 032: One display currency

Status: Done
Phase: 3
Depends on: [011 dashboard](011-dashboard.md) (the CAD / USD switch)
Last updated: 2026-12-23

## Goal

Choosing CAD or USD changes the currency of the whole app.

## Background

The dashboard's switch saves `dashboard_currency` in `local_settings` (device-only, [spec 011](011-dashboard.md)). The Allocation and Projection screens already follow it. The other screens showed CAD.

## Scope

In:

- Every converted amount (totals, "your share", net worth, planning figures) is shown in the chosen currency.
- Amounts in an account's or a holding's own currency stay as they are.

Out: currencies other than CAD and USD.

## Design

The one setting is `dashboard_currency`, read with `dashboard_currency` and changed by one small CAD / USD switch at the bottom of the sidebar, beside the Settings gear, while a database is open. Each screen reads it when it loads, and loads again on a switch.

While a milestone is being edited, a Retirement level or a series on Targets is being added or changed, or a typed Projection field or desired income has been refused, the switch is disabled (hover: "Finish editing first"), so the typed boxes and the figures around them stay in one currency.

| Screen | Follows the choice |
| --- | --- |
| Dashboard, Allocation, Charts | Yes (specs 011, 022, 030) |
| Accounts list and account screen ("your share", net worth) | Yes |
| Record snapshot panel, Snapshots, History net worth column and delete check | Yes |
| Targets and Sort holdings | Yes |
| Retirement | Yes |

## Typed planning figures

Projection's amounts, Goals' targets, actuals and rent, and Retirement's level incomes and desired income are typed in the currency on view, and **each keeps the currency it was typed in**:

- A figure typed in USD is that exact USD amount from then on. The CAD view converts it, to cents, at the latest rate on or before today; a past goal set's actuals use the rate on its date. The reverse holds for CAD figures.
- Switching currency writes nothing. A save writes only the figures whose value changed from what was shown, so saving a form leaves the others as they were typed.
- Stored as text: `1000000` is CAD, `USD 1000000` is USD, in `goal_years`, `goal_amounts`, `retirement_levels` and `settings`. No migration; figures already stored are CAD. JSON export carries the same text.
- `newt-cli import-goals`, `import-retirement` and `projection` read and write CAD; `newt-cli retirement` shows the dashboard's currency.
- Without a rate, the screen says so and shows no converted totals.

The USD to CAD rate box keeps reading "1 USD in CAD" in both views. A missing rate is named, as before.

Recording a snapshot needs the rates for CAD, whatever currency is on view. Switching currency refreshes an open Record snapshot panel. A Record snapshot amount that needs a missing rate is left out.

## Acceptance criteria

- [x] Accounts list, account screen, Record snapshot, Snapshots, History, Goals, Projection and Retirement use the chosen currency
- [x] Planning figures can be typed in the chosen currency and keep it
- [x] `cargo test` and UI tests pass
- [x] Docs updated

## Open questions

None.

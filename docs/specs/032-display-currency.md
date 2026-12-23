# 032: One display currency

Status: In progress
Phase: 3
Depends on: [011 dashboard](011-dashboard.md) (the CAD / USD switch)
Last updated: 2026-12-23

## Goal

Choosing CAD or USD on the dashboard changes the currency of the whole app.

## Background

The dashboard's switch saves `dashboard_currency` in `local_settings` (device-only, [spec 011](011-dashboard.md)). The Allocation and Projection screens already follow it. The other screens showed CAD.

## Scope

In:

- Every converted amount (totals, "your share", net worth, planning figures) is shown in the chosen currency.
- Amounts in an account's or a holding's own currency stay as they are.

Out: currencies other than CAD and USD.

## Design

The one setting is `dashboard_currency`, read with `dashboard_currency` and changed by the switch on Dashboard or Allocation. Each screen reads it when it loads.

| Screen | Follows the choice |
| --- | --- |
| Dashboard, Allocation, Projection | Yes (specs 011, 022, 030) |
| Accounts list and account screen ("your share", net worth) | Yes |
| Record snapshot panel, Snapshots, History delete check | Yes |
| Goals | Still CAD: to be built |

Typed planning figures (Projection fields, Goals targets and actuals) are still entered in CAD until the question below is answered.

The USD to CAD rate box keeps reading "1 USD in CAD" in both views. A missing rate is named, as before.

Recording a snapshot needs the rates for CAD, whatever currency is on view. Switching currency refreshes an open Record snapshot panel. A Record snapshot amount that needs a missing rate is left out.

## Acceptance criteria

- [x] Accounts list, account screen, Record snapshot, Snapshots and History use the chosen currency
- [ ] Goals shows the chosen currency
- [ ] Planning figures can be typed in the chosen currency
- [ ] `cargo test` and UI tests pass
- [ ] Docs updated

## Open questions

- Should a figure typed in USD stay that exact USD amount? Recommended: yes, each typed figure remembers its currency and the other view converts at the latest rate. The other choice is to convert to CAD when saved, which makes the USD view move with the exchange rate.

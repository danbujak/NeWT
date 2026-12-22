# 026 build plan: Update a balance from the Accounts page

Spec: [026](026-inline-balance-update.md). Build as two PRs, one at a time, since both touch `bindings.ts`. Wait for PR 81 (Updated date on one line) and spec 022's build (PR 82) to merge first; rebase onto them.

## PR A: inline update, Updated column, Record snapshot on the list

1. **Core.** In `crates/newt-core/src/screens/accounts.rs` add `inline_editable`, `updated_today`, `edit_amount` to `AccountRow` (read from the latest entry's parts; holdings and more than one part make `inline_editable` false). Add `save_inline_balance` and `undo_inline_balance` in a new `screens/inline_balance.rs`, calling the existing spec 010 functions in `screens/update_all.rs`. Tests: hand-worked entries for a single-part asset, a debt, an account with no entry (0 allowed), a same-day entry (ID and notes kept), unchanged on a stale account, unchanged on an up-to-date account (no write), a multi-part and a holdings account (refused), a closed account, a bad amount, and undo; `updated_today` on the boundary dates.
2. **Tauri.** Commands `save_inline_balance(account_id, amount)` and `undo_inline_balance(undo)`; regenerate `app/src/lib/bindings.ts` with `cargo test -p newt-app -- --ignored write_bindings`.
3. **UI.** In `AccountsList.svelte` add the Update column and an `InlineBalance.svelte` component (text box, three small buttons, Enter and Escape, message under the box, "Saved · Undo"), the green Updated cell, and a **Record snapshot** button that opens `RecordSnapshot.svelte` with `skip` from rows whose box is open and edited. The pencil navigates to the account's entry form for today with `?amount=` (accepted by the form in PR B; until then it opens the form with nothing carried).
4. **Tests.** `AccountsList.test.ts` for the box, buttons, keys, green cell, refusal and Undo; a Playwright flow in `app/tests/` (update, cancel, unchanged, pencil, record snapshot) against faked commands, replacing the Update all flow.
5. **Docs.** Spec 007 (list section and Update column), spec 026 status In progress, README index row, DECISIONS row.

## PR B: entry form carries Update's strengths; remove Update all

1. **Entry form.** `?from=update` (and `amount`) starts the form from the latest entry (parts, holdings, ownership, book value) dated today and carries a typed amount into a single part. **Add entry** is unchanged. Move the Statement total field and its core check (the spec 019 function that Update all used) onto the entry form's holdings mode; spec 020's `statement_total` fills it. Tests in `EntryForm.test.ts` and the core.
2. **Missing-rate note.** Move the rate box (`rate_view`, `fetch_update_rate`, `apply_update_rate` and the `RateBox` state) into the Accounts list's missing-rate note; rename the commands to drop `update` if they no longer match. Test with a fake rate source.
3. **Removals.** Delete `app/src/routes/update-all/`, `UpdateAll.svelte` and its test, the sidebar link, the list's Update all button, and the Tauri commands and core code only Update all used (`update_all_screen`, `check_update_row`, `RowCheck`, holdings-row code on Update all). Keep what `save_inline_balance` and Record snapshot still call. Update the Sidebar test and the flow tests.
4. **Docs.** Spec 010 (mark the Update all screen superseded by 026; keep Record snapshot, Balance unchanged and Mark the rest unchanged), spec 019 and 020 (Update all sections now describe the entry form), spec 014, 011, 015 wording that names the Update all page, PHASE_1_PLAN and ARCHITECTURE diagram text, REQUIREMENTS line on Paste holdings, backlog #38 reworded to the entry form's holdings editor, spec 026 status Done.

Review each PR with the Opus reviewer. No lesson.

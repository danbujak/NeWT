# 035: Freeze recorder

Status: Done
Phase: 3
Depends on: [003](003-repo-scaffold.md) (the app shell)
Last updated: 2026-12-28

## Goal

When the app seems frozen, leave enough behind to see afterwards which part stopped, without the user having to catch it live.

## Background

The app has been seen to stop responding for a few seconds shortly after a launch, and to recover on its own. The system log does not show which part of the app was at fault. The causes to tell apart are: the window's thread is busy (for example in a command), the page's script is busy, the page is not being drawn, or the page is not getting clicks and keys.

## Scope

In:
- A local log written while the app runs, in every build.

Out:
- Sending the log anywhere, and any screen for it. It is read from disk.
- Recovering from a freeze, other than the focus repair in [spec 003](003-repo-scaffold.md).

## Design

- `freeze.log` in the app's log folder (Tauri's `app_log_dir`; on macOS `~/Library/Logs/io.github.danbujak.newt/`). Times are local. At 2 MB it is renamed to `freeze.old.log`, replacing the last one, so up to about ten hours of running are kept.
- The page reports once a second, and at once when it is hidden or gains or loses focus (`freeze_beat`): the screen's route pattern (such as `/accounts/[id]`), whether it is visible and focused (`focused` is the page's answer; `window` on the same line is whether NeWT's window is the key window, as NeWT's own process sees it; on Windows it is expected to read 0 even when the page has focus), the gap since its last report, how long one frame took to be drawn (or none), and how many clicks, key presses and pointer movements there were. Each report is one line, with the last command run.
- A line starting `repair:` marks the focus repair of [spec 003](003-repo-scaffold.md), the one case where the app acts on what it sees.
- A thread of its own writes the log and pings the window's thread. Lines starting `STALL` mark: the window's thread not answering for 2 s (with the command running), a command holding it for 1 s or more, no report for 4 s from a page that was visible, and the recorder itself not running for over 5 s.
- **No data is written:** only route patterns, command names, counts and times. Never IDs, names, amounts or what was typed.

How to read a freeze: find its time. `STALL window thread` or `STALL command` means the app side. `STALL no word from the page` alone means the page's script or the web view's process (it can also appear if the window is covered and the page was not told). `frame=none` with `visible=1 focused=1` means the page is not being drawn. Healthy lines with `focused=0` while the user was at the app mean it never got input focus (`window=1` with `focused=0` points at the web view rather than the window). Healthy lines with no `inputs` or `moves` while the user was clicking mean input is not reaching the page. Healthy lines with inputs, while nothing changed on screen, point to what the screen shows being stale, or to a slow command that runs off the window's thread.

Not seen: how long commands that run off the window's thread take (such as the rate fetch), and Tauri's own and plugin commands (such as the file pickers), which are never named.

## Acceptance criteria

- [x] A running app writes `start` and then about one line a second.
- [x] Tests cover each `STALL` line, a hidden page, a sleeping computer and the file rotation.
- [x] `cargo fmt`, `cargo clippy -- -D warnings` and `cargo test` pass
- [x] Docs updated (DECISIONS, ARCHITECTURE)

## Open questions

None.

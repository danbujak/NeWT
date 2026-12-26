# 039 build plan: AI chat pane

[Spec 039](039-ai-chat.md) says what to build. This plan splits it into seven PRs. Each is one unit of work that can start from `main`, this file and the spec.

## Order

```
1 core lookups ──┐        ┌─> 3 Claude plan provider ─┐
                 ├────────┤                           ├─> 5 pane and chat ─> 6 drafts ─> 7 attachments
2 llm interface ─┘        └─> 4 API key provider ─────┘
```

Steps 1 and 2 can run at the same time. So can 3 and 4, which need only step 2 (both add to `Cargo.lock` and `newt-llm/src/lib.rs`, so the second to merge takes `main` first). Step 5 needs step 1 and at least one of 3 and 4: either provider can ship alone, and the other is added later with its choice in the pane and Settings. Build 3 first if only one is built. Steps 5, 6 and 7 run one after another.

Every step: invented data only, no test uses the network, an API key or a signed-in Claude Code, the commands in [AGENTS.md](../../AGENTS.md) pass, and a fresh reviewer agent reviews the PR.

## Facts about the API and SDK (step 4; checked 2026-12-26)

- The official Rust SDK is the [`anthropic`](https://crates.io/crates/anthropic) crate ([docs](https://platform.claude.com/docs/en/cli-sdks-libraries/sdks/rust)), in beta, async, on Tokio, needing Rust 1.94.1 or later. A minor release can break the interface, so pin it: `anthropic = { version = "=0.5.0", default-features = false, features = ["native-tls"] }`. Versions 0.0.x on crates.io are an unrelated crate. Leaving out the default `log` feature keeps request bodies out of logs.
- Build the client with `Client::new(key)`, which reads no environment variables. Don't use `from_env`: a stray `ANTHROPIC_BASE_URL` would send the user's data elsewhere.
- There is no tool runner: write the loop (`tool_use` stop, run every call, send all results in one user message). Run tools only when the stop reason is `tool_use`.
- Streaming: `create_stream(params).accumulate().await?`, then `try_next()` and `text_delta()`, then `final_message()`. Dropping the stream cancels the request.
- Fallbacks need the beta endpoint: `client.beta().messages()`, `.add_beta("server-side-fallback-2026-07-01")`, `.fallbacks(BetaFallbacksParam::Default)`. When a reply holds a `fallback` block, remove the thinking and tool calls before it before running tools or adding the reply to the history. Leave fallbacks off for Haiku.
- The history is append-only: add each reply unchanged (`add_message(reply)`), thinking blocks included, or the next request can be refused. To undo a failed or stopped turn, go back to the copy of the parameters taken before it.
- Forced `tool_choice` is rejected by these models. Don't send `temperature`, `top_p`, `top_k` or `budget_tokens`.
- Attachments: `DocumentBlockParam::from_pdf_bytes`, `ImageBlockParam::from_bytes`; CSV and text files go as a text block headed with the file name. A request is limited to 32 MB.
- Tests of the Claude provider: the crate's `test-util` feature (`anthropic::transport::mock::MockHttpClient`), as a dev-dependency.
- Keychain: `keyring-core` with `apple-native-keyring-store` (macOS) and `windows-native-keyring-store` (Windows), as target-specific dependencies; check their current versions and APIs before use.

## Facts about Claude Code (step 3; checked 2026-12-26 with version 2.1.358)

- [Non-interactive mode](https://code.claude.com/docs/en/headless), [flags](https://code.claude.com/docs/en/cli-reference), [terms](https://code.claude.com/docs/en/legal-and-compliance), [plan usage](https://support.claude.com/en/articles/15036540-use-the-claude-agent-sdk-with-your-claude-plan): signed in with a plan, `claude -p` draws on the plan's limits.
- Don't use `--bare`: it ignores the plan sign-in.
- One process serves a whole chat:

```
claude -p --input-format stream-json --output-format stream-json --verbose --include-partial-messages
  --tools "" --strict-mcp-config --mcp-config <json> --setting-sources "" --disable-slash-commands
  --no-chrome --allowedTools mcp__newt --permission-mode dontAsk --system-prompt <text>
  --no-session-persistence --model <id> --effort medium
```

- Each user message is one stdin line: `{"type":"user","message":{"role":"user","content":[...]}}`. Each turn ends with a `result` line; check its `is_error`, not only `subtype`. Text arrives in `stream_event` lines.
- The first `system`/`init` line lists `tools`, `mcp_servers` and `apiKeySource`. Tried with a test server: the flags above left exactly the server's tool, and `apiKeySource` was `none`. Stop the process if any tool doesn't start with `mcp__newt__`, the server isn't `connected`, or a key source is in use.
- `claude auth status --json` gives `loggedIn` and `authMethod`; it exits 1 when signed out. A plan sign-in is `claude.ai`.
- The MCP server is plain HTTP: `{"mcpServers":{"newt":{"type":"http","url":"http://127.0.0.1:<port>/mcp","headers":{"Authorization":"Bearer ${NEWT_MCP_TOKEN}"}}}}`, with the token in the child's environment, not on its command line. JSON responses with no event stream worked. Claude Code called `server/discover`, `initialize`, `notifications/initialized` (answer 202) and `tools/list`; answer methods you don't support with JSON-RPC error -32601, GET with 405.
- Start from an empty environment and add only what the spec lists, then `CLAUDE_CODE_DISABLE_CLAUDE_MDS=1`, `CLAUDE_CODE_DISABLE_AUTO_MEMORY=1`, `CLAUDE_CODE_DISABLE_ARTIFACT=1` and `CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC=1` ([variables](https://code.claude.com/docs/en/env-vars)). Check there for one that turns off claude.ai connectors.
- **Built and checked** (version 2.1.358, against a local stand-in for the API): the flags, the MCP server with its token, a lookup round, two turns in one process, and that `document` and `image` blocks on stdin reach the API unchanged.
  - A proxy setting also catches the lookup server, so `127.0.0.1` and `localhost` are added to `NO_PROXY`.
  - `@path` in a message makes Claude Code attach that file, even with no tools. `CLAUDE_CODE_DISABLE_ATTACHMENTS` and `CLAUDE_CODE_DISABLE_FILE_MENTIONS` each stop it; NeWT sets both and also puts a zero-width space after each `@` (and before a leading `/`, which would run a command).
  - `claude --setting-sources "" auth status --json` works.
  - Also set: `CLAUDE_CODE_DISABLE_ENVIRONMENT_INFO`, `CLAUDE_CODE_DISABLE_MODEL_ACCESS_FALLBACK`, `ENABLE_CLAUDEAI_MCP_SERVERS=false` (turns off claude.ai connectors), `ENABLE_TOOL_SEARCH=false`, `CLAUDE_CODE_MAX_MCP_DESCRIPTION_LENGTH`, `MAX_MCP_OUTPUT_TOKENS` and `CLAUDE_CODE_MAX_RETRIES=2`.
  - `CLAUDE_CODE_DISABLE_NONSTREAMING_FALLBACK` (a failed stream could otherwise end a half reply as if it were whole), `DISABLE_AUTO_COMPACT` (a long chat was silently summarised) and `CLAUDE_CODE_SKIP_MCP_DEBUG_LOG_FILES` (a failed lookup's answer was logged to disk).
  - A lookup answer over 500,000 characters is written to disk and not given to the model, so NeWT refuses one over 400,000.
  - After a stream that breaks, Claude Code asks the model to resume where it stopped. A model that a 404 sends to the non-streaming call prints its reply only as an `assistant` line.
  - Past the output limit Claude Code continues the reply a few times, then reports the error `max_output_tokens`. A failed request is an `assistant` line with an `error` code, then a `result` line with `api_error_status`.
- **Not verified** (needs Claude Code signed in with a plan): a real reply; that the plan's `authMethod` is `claude.ai`; that the sign-in is found with the short environment (the macOS Keychain); how a plan limit is reported (built for a `rate_limit_event` with status `rejected`); and which models a Pro plan offers. To check, run `cargo test -p newt-llm real_claude_code -- --ignored --nocapture`, which sends a few made-up words and two tiny files.
- Install places to search: `~/.local/bin/claude`, `/opt/homebrew/bin/claude`, `/usr/local/bin/claude`, `%USERPROFILE%\.local\bin\claude.exe`; then `$SHELL -lc 'command -v claude'`.

## 1. Core lookups (`newt-core::assistant`)

- `crates/newt-core/src/assistant/{mod.rs, tools.rs, instructions.txt}`.
- `tool_definitions() -> Vec<ToolDefinition { name, description, input_schema: serde_json::Value }>`.
- `instructions(today, currency) -> String`.
- `run_tool(db: &Db, name, input: &Value, today) -> ToolOutcome { content: String, summary: String, is_error: bool }`. `content` is the JSON to send; `summary` is the plain line the pane shows. Bad input, an unknown name or an unknown account is an outcome with `is_error`, not a Rust error.
- The nine lookups of the spec, built on `Ledger`, `calc` and the existing screen readers. A screen reader that needs `&mut Db` or fetches a rate is not used.
- Tests on the built-in sample: each lookup's totals equal the matching screen's; no result holds account digits or notes; the 500-row cut; missing rate; bad input.

## 2. LLM interface (`crates/newt-llm`)

No dependency on `newt-core`, no network code. The types and the rules every provider keeps are in `src/lib.rs` and its doc comments:

- `Provider::start(ChatSettings { model, instructions, tools }) -> Box<dyn Session>`.
- `Session::turn(message: Vec<Part>, tools: Arc<dyn ToolRunner>, events: UnboundedSender<Event>) -> TurnFuture`, resolving to `Result<TurnEnd, LlmError>`. A turn covers every lookup round, because Claude Code runs its own loop. Dropping the future stops it. The channel is Tokio's, re-exported by the crate.
- `Event`: `Text`, `Looking` (the lookup's name; the plain line and the text sent come from the caller's `ToolRunner`, which produced them), `Usage`.
- `TurnEnd::is_kept()` says whether the turn stays in the conversation (`Done` and `CutOff`). A provider that keeps a cut off reply leaves out any unfinished tool call in it.
- `LlmError` has one variant per failure line of the spec, and its message is that line. Its text behind "Details…" is a `Detail`, made with the secrets to remove, so it can't hold the key or a token. "Try again", the links to Settings and the reset time are the pane's to show.
- `fake.rs` (feature `fake`): `FakeProvider` plays scripted replies and records every request it received, for the tests of step 5.

## 3. Claude plan provider (`newt-llm::claude_code`)

- `check(path: Option<PathBuf>) -> Found { NotInstalled, NotSignedIn(path), Ready(path) }`, with a time limit of 10 seconds on each program it runs (the login shell too). Never on the UI thread. Test all three with stand-ins.
- Find the program, check the sign-in, start it, speak stream-json, serve the lookups over local MCP (a small HTTP server such as `tiny_http`), as in the facts above and the spec.
- At most 30 tool calls a turn; after that the server answers with an error and the turn ends as `TooManyLookups`.
- Stop or a failure kills the process. The next message starts a new one, with the earlier messages and replies as text at its start (and the earlier attachments again).
- Kill the process on New chat and when NeWT quits.
- Tests use a stand-in program that records its arguments and environment and replays captured lines; test the local server's token and methods directly.

## 4. API key provider (`newt-llm::claude_api`)

- The loop on the Messages API (at most 10 lookup rounds), the history, `check_key(key, model)` with `models().retrieve`, and `keys.rs`: `trait KeyStore { get, set, delete }` with the OS store and an in-memory one.
- Report usage as each request ends, also for a turn that then fails; with a fallback, one entry for each model.
- Tests with the crate's mock client. An `#[ignore]`d test talks to the real API when `ANTHROPIC_API_KEY` is set, for checking by hand.

## 5. Pane and chat

- `app/src-tauri/src/assistant.rs` (keep `lib.rs` from growing): state holds the session, the chosen provider and model, and which database the chat belongs to. Commands: `assistant_status`, `assistant_set_provider`, `assistant_save_key`, `assistant_remove_key`, `assistant_set_claude_path`, `assistant_set_model` (only those for the providers that are built), `assistant_send(text, on_event: Channel<ChatEvent>)`, `assistant_stop`, `assistant_new_chat`. `ChatEvent`: `Text`, `Looking { summary }`, `Sent { summary, content }`, `Cost { about_usd }`, `Done`, `Failed { kind, line, detail, resets }`. `Done` carries the line from `TurnEnd::line()`, if any, and `kind` says which `LlmError` it is, so the pane never matches on the text. Drain the turn's events after it ends. If `tauri-specta` can't type a channel, use its events instead.
- `assistant_send` is async. It locks the database only inside the `run_tool` closure, and stops the turn if the open database changed since the chat started. Opening, closing or switching databases ends the chat.
- Cost: `newt-core::assistant::cost` holds the price table and adds up token counts with `Decimal`; the pane shows the string it returns. Prices are on the [pricing page](https://platform.claude.com/docs/en/about-claude/pricing); check them again when building.
- Choices: core functions reading and writing the `local_settings` keys `assistant_provider`, `assistant_model` and `assistant_claude_path`, with the model list and prices in core.
- Run the Claude Code check in the background from `setup`, after the window is up, and again when the pane opens or **Check again** is pressed; `assistant_status` returns the latest result, or "checking".
- UI: `AssistantButton.svelte`, `AssistantPane.svelte`, `assistant.svelte.ts` (messages, typed text, open state), mounted in `routes/+layout.svelte` so it survives tab changes; a Chat section in `Settings.svelte`.
- Check that the button covers nothing clickable at the bottom of long screens, and that Escape in the pane doesn't reach the Quit question or the Accounts editors.
- Vitest for the pane's states; a Playwright flow with fake commands (extend `app/tests/fakes.ts` to drive a channel): open on two tabs, choose a connection, ask, see the reply and what was sent. A Rust test with the fake provider that what `ChatEvent::Sent` shows equals what the provider received.
- Screenshots of the pane (made-up data) in the PR.

## 6. Draft entries

- `newt-core::assistant::drafts`: the `propose_entries` definition and check; `DraftEntry`; `draft_rows(db, drafts)` for the card (current and drafted balance, change, holdings lines and removals, class choices, the entry it would replace, whether it can be ticked and why not); `save_drafts(db, ticked, class_choices) -> Vec<RowUndo>` with all entries in one `Db::write`; `undo_drafts`. Reuse the rules of `save_entry`, `apply_pasted_holdings` and `undo_update_row` rather than writing a second copy. Holdings drafts are checked with `read_pasted_holdings`.
- Commands `assistant_save_drafts`, `assistant_undo_drafts`; a `Drafts` chat event. No lookup and no chat text can reach the save command.
- `DraftCard.svelte`. **Edit** opens the entry form through `openEntryForm` with the figures filled in (`entry_form` for that date), with `PasteHoldings.svelte` at its review step for holdings.
- After a save or undo, call `dataChanged()` so the screen behind reloads.
- Tests: every "can't be ticked" reason, a replaced entry and its undo, a new security needing a class, a bad draft returned to the model, nothing written before OK.

## 7. Attachments

- `newt-core::assistant::attachments`: `read(paths) -> Vec<Attachment>` with the type and size limits and their messages.
- The **Attach** button (`dialog:allow-open` is already granted), chips, the visible line about whole files, and file names and sizes under the sent message. `assistant_send` takes the paths.
- Each built provider sends files; if Claude Code turned out not to accept them, hide **Attach** on the plan connection, say why in one line, and update the spec.
- Tests: limits, each type reaching the provider, removing a chip.
- Mark spec 039 Done; update [ARCHITECTURE.md](../ARCHITECTURE.md) and the README.

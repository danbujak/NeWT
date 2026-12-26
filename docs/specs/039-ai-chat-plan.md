# 039 build plan: AI chat pane

[Spec 039](039-ai-chat.md) says what to build. This plan splits it into five PRs. Each is one unit of work that can start from `main`, this file and the spec.

## Order

```
1 core lookups ─┐
                ├─> 3 pane and chat ─> 4 drafts ─> 5 attachments
2 newt-llm ─────┘
```

Steps 1 and 2 touch different files and can run at the same time (step 2 alone changes `Cargo.lock`). Steps 3, 4 and 5 share the pane, the Tauri commands and `bindings.ts`, so they run one after another.

Every step: invented data only, no test uses the network or an API key, the commands in [AGENTS.md](../../AGENTS.md) pass, and a fresh reviewer agent reviews the PR.

## Facts about the SDK and API (checked 2026-12-26)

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

## 1. Core lookups (`newt-core::assistant`)

- `crates/newt-core/src/assistant/{mod.rs, tools.rs, instructions.txt}`.
- `tool_definitions() -> Vec<ToolDefinition { name, description, input_schema: serde_json::Value }>`.
- `instructions(today, currency) -> String`.
- `run_tool(db: &Db, name, input: &Value, today) -> ToolOutcome { content: String, summary: String, is_error: bool }`. `content` is the JSON to send; `summary` is the plain line the pane shows. Bad input, an unknown name or an unknown account is an outcome with `is_error`, not a Rust error.
- The nine lookups of the spec, built on `Ledger`, `calc` and the existing screen readers. A screen reader that needs `&mut Db` or fetches a rate is not used.
- Tests on the built-in sample: each lookup's totals equal the matching screen's; no result holds account digits or notes; the 500-row cut; missing rate; bad input.

## 2. Provider, loop and key store (`crates/newt-llm`)

No dependency on `newt-core`.

```rust
pub struct Tool { name, description, input_schema }
pub struct ToolCall { id, name, input }
pub struct ToolAnswer { id, content, is_error }
pub enum UserPart { Text(String), File { name, media: Media, bytes } }   // Media: Pdf, Png, Jpeg, Text
pub enum Turn { User(Vec<UserPart>), ToolResults(Vec<ToolAnswer>) }
pub enum Stop { Done, ToolUse, MaxTokens, Refused }
pub struct Usage { model: String, input: u64, output: u64, cache_write: u64, cache_read: u64 }
pub struct Reply { text: String, tool_calls: Vec<ToolCall>, stop: Stop, usage: Vec<Usage> }

pub trait Provider { fn start(&self, settings: ChatSettings /* model, instructions, tools */) -> Box<dyn Session>; }
pub trait Session: Send {
    fn send<'a>(&'a mut self, turn: Turn, on_text: &'a mut (dyn FnMut(&str) + Send)) -> BoxFuture<'a, Result<Reply, LlmError>>;
    fn checkpoint(&mut self);   // remember the history here
    fn rollback(&mut self);     // drop everything since
}
pub async fn run_turn(session, parts, on_event, run_tool: impl FnMut(&ToolCall) -> ToolAnswer) -> Result<TurnEnd, LlmError>
```

- `run_turn` checkpoints, loops (at most 10 lookup rounds), and rolls back on error, refusal, too many rounds, or being dropped (Stop).
- Usage is reported as each request ends, also for a turn that then fails or is stopped. With a fallback, the reply's usage lists each model's part.
- `claude.rs`: the Claude provider. `check_key(key, model)` uses `models().retrieve`.
- `fake.rs`: a scripted provider that records what it received. Public, behind a `fake` feature, for the app's tests.
- `keys.rs`: `trait KeyStore { get, set, delete }`, the OS store and an in-memory one.
- `LlmError` has one variant per error line of the spec, each with the detail text; no variant can hold the key.
- An `#[ignore]`d test that talks to the real API when `ANTHROPIC_API_KEY` is set, for checking by hand.

## 3. Pane and chat

- `app/src-tauri/src/assistant.rs` (keep `lib.rs` from growing): state holds the session, the key store, the chosen model and which database the chat belongs to. Commands: `assistant_status`, `assistant_save_key`, `assistant_remove_key`, `assistant_set_model`, `assistant_send(text, on_event: Channel<ChatEvent>)`, `assistant_stop`, `assistant_new_chat`. `ChatEvent`: `Text`, `Looking { summary }`, `Sent { summary, content }`, `Cost { about_usd }`, `Done`, `Failed { line, detail }`. If `tauri-specta` can't type a channel, use its events instead.
- `assistant_send` is async. It locks the database only inside the `run_tool` closure, and stops the turn if the open database changed since the chat started. Opening, closing or switching databases ends the chat.
- Cost: `newt-core::assistant::cost` holds the price table and adds up token counts with `Decimal`; the pane shows the string it returns. Prices are on the [pricing page](https://platform.claude.com/docs/en/about-claude/pricing); check them again when building.
- Model choice: core functions reading and writing the `local_settings` key `assistant_model`, with the model list and prices in core.
- UI: `AssistantButton.svelte`, `AssistantPane.svelte`, `assistant.svelte.ts` (messages, typed text, open state), mounted in `routes/+layout.svelte` so it survives tab changes; a Chat section in `Settings.svelte`.
- Check that the button covers nothing clickable at the bottom of long screens, and that Escape in the pane doesn't reach the Quit question or the Accounts editors.
- Vitest for the pane's states; a Playwright flow with fake commands (extend `app/tests/fakes.ts` to drive a channel): open on two tabs, save a key, ask, see the reply and what was sent. A Rust test with the fake provider that what `ChatEvent::Sent` shows equals what the provider received.
- Screenshots of the pane (made-up data) in the PR.

## 4. Draft entries

- `newt-core::assistant::drafts`: the `propose_entries` definition and check; `DraftEntry`; `draft_rows(db, drafts)` for the card (current and drafted balance, change, holdings lines and removals, class choices, the entry it would replace, whether it can be ticked and why not); `save_drafts(db, ticked, class_choices) -> Vec<RowUndo>` with all entries in one `Db::write`; `undo_drafts`. Reuse the rules of `save_entry`, `apply_pasted_holdings` and `undo_update_row` rather than writing a second copy. Holdings drafts are checked with `read_pasted_holdings`.
- Commands `assistant_save_drafts`, `assistant_undo_drafts`; a `Drafts` chat event. No lookup and no chat text can reach the save command.
- `DraftCard.svelte`. **Edit** opens the entry form through `openEntryForm` with the figures filled in (`entry_form` for that date), with `PasteHoldings.svelte` at its review step for holdings.
- After a save or undo, call `dataChanged()` so the screen behind reloads.
- Tests: every "can't be ticked" reason, a replaced entry and its undo, a new security needing a class, a bad draft returned to the model, nothing written before OK.

## 5. Attachments

- `newt-core::assistant::attachments`: `read(paths) -> Vec<Attachment>` with the type and size limits and their messages.
- The **Attach** button (`dialog:allow-open` is already granted), chips, the visible line about whole files, and file names and sizes under the sent message. `assistant_send` takes the paths.
- Tests: limits, each type reaching the provider, removing a chip.
- Mark spec 039 Done; update [ARCHITECTURE.md](../ARCHITECTURE.md) and the README.

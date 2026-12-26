//! The chat's commands (spec 039): they join `newt-core`'s lookups and choices
//! to `newt-llm`'s providers. The database is locked only while a lookup or a
//! choice is read or written, never while waiting on the network.

use std::collections::BTreeSet;
use std::future::Future;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use newt_core::assistant as core;
use newt_core::screens::{
    self, DraftBasis, DraftEntry, DraftForm, DraftPick, DraftRow, DraftUndo, ListChoice,
    ScreenError, ScreenResult,
};
use newt_llm::claude_api::ClaudeApi;
use newt_llm::claude_code::{ClaudeCodeProvider, Found};
use newt_llm::keys::{self, KeyStore};
use newt_llm::{
    ChatSettings, Detail, Event, LlmError, Media, Part, Provider, Session, Tool, ToolAnswer,
    ToolCall, ToolRunner, TurnEnd, unbounded_channel,
};
use rust_decimal::Decimal;
use serde::Serialize;
use tauri::ipc::Channel;
use tauri::{AppHandle, Manager, State};
use tokio::sync::oneshot;

use super::Database;

/// Where a turn finds the database. The app has it in Tauri's state.
pub(crate) trait Data: Send + Sync + 'static {
    fn database(&self) -> &Database;
}

impl Data for AppHandle {
    fn database(&self) -> &Database {
        self.state::<Database>().inner()
    }
}

/// How Claude Code was found by the last check.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum ClaudeState {
    /// No check has answered yet.
    Checking,
    NotInstalled,
    /// Installed, but signed out or signed in without a plan.
    SignedOut,
    Ready,
}

#[derive(Clone, Debug, Serialize, specta::Type)]
pub struct ModelChoice {
    pub id: String,
    pub name: String,
    pub price: String,
}

/// What the pane and Settings show about the connection.
#[derive(Clone, Debug, Serialize, specta::Type)]
pub struct AssistantStatus {
    /// `plan` or `api_key`, or `None` before the user has chosen.
    pub provider: Option<String>,
    /// Whether an API key is saved. The key itself never leaves the core.
    pub api_key: bool,
    /// Why the saved key couldn't be read.
    pub key_problem: Option<String>,
    pub claude: ClaudeState,
    /// Where Claude Code was found.
    pub claude_path: Option<String>,
    /// The file the user picked, if any.
    pub chosen_claude_path: Option<String>,
    pub model: String,
    pub models: Vec<ModelChoice>,
    pub prices_date: String,
}

/// Where a draft card stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum CardState {
    /// Nothing is saved yet.
    Open,
    Saved,
    Undone,
}

/// The review card under a reply that drafted entries.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, specta::Type)]
pub struct DraftCard {
    pub id: u32,
    pub state: CardState,
    pub rows: Vec<DraftRow>,
    pub class_choices: Vec<ListChoice>,
    /// What the user should know after an OK or an undo.
    pub notes: Vec<String>,
}

/// A card with what saving and undoing it needs.
struct StoredCard {
    /// Which opening of which database the drafts were made from.
    database: u64,
    drafts: Drafts,
    /// Rows a newer card drafts again, which this one can no longer save.
    superseded: BTreeSet<usize>,
    undo: Vec<DraftUndo>,
    view: DraftCard,
}

/// Each draft with what its row was compared with.
type Drafts = Vec<(DraftEntry, DraftBasis)>;

/// Compares each draft with the database as it is now.
fn draft_rows(
    db: &newt_core::Db,
    drafts: Vec<DraftEntry>,
) -> ScreenResult<(Vec<DraftRow>, Drafts)> {
    let mut rows = Vec::new();
    let mut kept = Vec::new();
    for draft in drafts {
        let (row, basis) = screens::draft_row(db, &draft)?;
        rows.push(row);
        kept.push((draft, basis));
    }
    Ok((rows, kept))
}

const NEWER: &str = "A newer draft below covers this.";

fn mark_superseded(rows: &mut [DraftRow], superseded: &BTreeSet<usize>) {
    for i in superseded {
        if let Some(row) = rows.get_mut(*i) {
            row.blocked = Some(NEWER.to_string());
        }
    }
}

const OLD_CARD: &str = "This draft is from an earlier chat.";
const CHANGED: &str = "Something changed since this card was made. Check it and press OK again.";

/// What a turn reports to the pane.
#[derive(Clone, Debug, PartialEq, Serialize, specta::Type)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ChatEvent {
    /// The next piece of the reply.
    Text { text: String },
    /// A lookup is about to run; `line` names it.
    Looking { line: String },
    /// A lookup ran: what it was, and the exact text sent back.
    Sent { summary: String, content: String },
    /// What the chat has cost so far, when it is billed per use.
    Cost { about_usd: String },
    /// Entries the reply drafted, for the user to review. Nothing is saved.
    Drafts { card: DraftCard },
    /// The turn ended without failing. `kept` says whether it stays in the
    /// conversation; `line` is shown under it, if there is one.
    Done { line: Option<String>, kept: bool },
    /// The turn failed and isn't kept. `error` says which failure it is.
    Failed {
        error: String,
        line: String,
        detail: Option<String>,
        resets: Option<String>,
    },
    /// The user stopped the turn, or the chat ended under it. Not kept.
    Stopped,
}

fn failed(error: &LlmError) -> ChatEvent {
    let kind = match error {
        LlmError::Network(_) => "network",
        LlmError::KeyRefused(_) => "key_refused",
        LlmError::Busy(_) => "busy",
        LlmError::OutOfCredit(_) => "out_of_credit",
        LlmError::PlanLimit { .. } => "plan_limit",
        LlmError::ClaudeNotFound(_) => "claude_not_found",
        LlmError::ClaudeSignedOut(_) => "claude_signed_out",
        LlmError::ClaudeTooOld(_) => "claude_too_old",
        LlmError::ClaudeNotLimited(_) => "claude_not_limited",
        LlmError::TooLarge(_) => "too_large",
        LlmError::ModelUnavailable(_) => "model_unavailable",
        LlmError::Other(_) => "other",
    };
    let resets = match error {
        LlmError::PlanLimit { resets, .. } => resets.clone(),
        _ => None,
    };
    ChatEvent::Failed {
        error: kind.to_string(),
        line: error.to_string(),
        detail: error.detail().map(str::to_string),
        resets,
    }
}

/// One chat: the provider's session and what it has cost.
struct Chat {
    session: Box<dyn Session>,
    model: String,
    /// Which opening of which database the chat belongs to.
    database: u64,
    /// The display currency the instructions or a later note last gave.
    currency: String,
    cost: Decimal,
}

#[derive(Default)]
struct Inner {
    /// What the last check found, or `None` until one has answered.
    found: Option<Found>,
    /// Counts the checks started, so that a slow old one can't replace the
    /// answer of a newer one.
    checks: u64,
    answered: u64,
    /// The chat between turns. A running turn owns it.
    chat: Option<Chat>,
    /// Counts the chats ended, so that a turn running across New chat doesn't
    /// bring the old one back.
    ended: u64,
    /// Stops the running turn.
    stop: Option<oneshot::Sender<()>>,
    /// The turn that is running, as the value of `ended` when it started. A
    /// turn of an ended chat doesn't hold back the next one.
    running: Option<u64>,
    /// The draft cards of this chat.
    cards: Vec<StoredCard>,
    /// Numbers cards, never reused.
    last_card: u32,
}

pub(crate) struct Assistant {
    inner: Mutex<Inner>,
    keys: Box<dyn KeyStore>,
    /// The saved key, or why it couldn't be read, once asked, so that the
    /// keychain (and perhaps the user) isn't asked again and again.
    key: Mutex<Option<Result<Option<String>, keys::KeyError>>>,
    /// Stands in for every provider in tests.
    #[cfg(test)]
    provider: Option<Box<dyn Provider>>,
    /// Stands in for Anthropic's answer to a new key in tests.
    #[cfg(test)]
    key_answer: Result<(), LlmError>,
}

impl Default for Assistant {
    fn default() -> Self {
        Assistant {
            inner: Mutex::default(),
            #[cfg(not(test))]
            keys: keys::os_store(),
            // Tests never touch the computer's keychain.
            #[cfg(test)]
            keys: Box::new(keys::MemoryStore::default()),
            key: Mutex::default(),
            #[cfg(test)]
            provider: None,
            #[cfg(test)]
            key_answer: Ok(()),
        }
    }
}

/// Marks its turn as no longer running, however it ends.
struct Running<'a>(&'a Assistant, u64);

impl Drop for Running<'_> {
    fn drop(&mut self) {
        let mut inner = self.0.lock();
        if inner.running == Some(self.1) {
            inner.running = None;
            inner.stop = None;
        }
    }
}

/// Runs the lookups of one turn against the database the chat belongs to.
struct Lookups<D: Data> {
    data: D,
    database: u64,
    emit: Emit,
    /// Cleared when the turn ends: a lookup still running then reports nothing.
    live: Arc<AtomicBool>,
    /// What the turn has drafted.
    drafts: Arc<Mutex<Vec<DraftEntry>>>,
}

type Emit = Arc<dyn Fn(ChatEvent) + Send + Sync>;

impl<D: Data> ToolRunner for Lookups<D> {
    fn run(&self, call: &ToolCall) -> ToolAnswer {
        let outcome = self.data.database().for_chat(self.database, |db| {
            core::run_tool(db, &call.name, &call.input, screens::today())
        });
        if let Some(outcome) = &outcome {
            let mut drafts = self.drafts.lock().unwrap_or_else(PoisonError::into_inner);
            for draft in &outcome.drafts {
                core::add_draft(&mut drafts, draft.clone());
            }
        }
        let (answer, summary) = match outcome {
            Some(outcome) => (
                ToolAnswer {
                    content: outcome.content,
                    is_error: outcome.is_error,
                },
                outcome.summary,
            ),
            None => (
                ToolAnswer {
                    content: r#"{"error":"The database is no longer open."}"#.to_string(),
                    is_error: true,
                },
                "A lookup failed".to_string(),
            ),
        };
        let (answer, summary) = if answer.content.len() > ANSWER_LIMIT {
            (
                ToolAnswer {
                    content: r#"{"error":"This answer is too large. Ask for less at once."}"#
                        .to_string(),
                    is_error: true,
                },
                summary,
            )
        } else {
            (answer, summary)
        };
        if self.live.load(Ordering::SeqCst) {
            (self.emit)(ChatEvent::Sent {
                summary,
                content: answer.content.clone(),
            });
        }
        answer
    }
}

/// The folder the chat's choices are kept in.
fn app_data(database: &Database) -> ScreenResult<&Path> {
    database
        .dir
        .as_deref()
        .ok_or_else(|| ScreenError::general("can't find this computer's app-data folder"))
}

fn chosen_connection(database: &Database) -> Option<core::Connection> {
    database.dir.as_deref().and_then(core::connection)
}

fn save_choice(result: newt_core::Result<()>) -> ScreenResult<()> {
    result.map_err(|e| ScreenError::general(e.to_string()))
}

/// The longest lookup answer that is sent (spec 039): Claude Code would write
/// a longer one to disk.
const ANSWER_LIMIT: usize = 400_000;

impl Assistant {
    /// Forgets what the last check found, as when the file to use changes.
    fn forget_found(&self) {
        let mut inner = self.lock();
        inner.found = None;
        // An older check still running is out of date too.
        inner.answered = inner.checks;
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The saved API key, if any.
    fn saved_key(&self) -> Result<Option<String>, keys::KeyError> {
        let mut key = self.key.lock().unwrap_or_else(PoisonError::into_inner);
        key.get_or_insert_with(|| self.keys.get()).clone()
    }

    /// Reads the key before a message is sent, asking the keychain again if it
    /// refused before. Blocks while the keychain asks the user.
    pub(crate) fn load_key(&self, database: &Database) {
        if chosen_connection(database) != Some(core::Connection::ApiKey) {
            return;
        }
        {
            let mut key = self.key.lock().unwrap_or_else(PoisonError::into_inner);
            if matches!(*key, Some(Err(_))) {
                *key = None;
            }
        }
        let _ = self.saved_key();
    }

    fn remember_key(&self, key: Option<String>) {
        *self.key.lock().unwrap_or_else(PoisonError::into_inner) = Some(Ok(key));
    }

    /// Checks `key` with Anthropic, with a request that carries no user data.
    pub(crate) async fn accept_key(&self, database: &Database, key: &str) -> ScreenResult<()> {
        let key = key.trim();
        if key.is_empty() {
            return Err(ScreenError::general("Type the API key first."));
        }
        let model = core::model(app_data(database)?);
        self.check_key(key, model.id)
            .await
            .map_err(|error| match error {
                LlmError::Network(_) => {
                    ScreenError::general("Couldn't reach Anthropic. The key wasn't saved.")
                }
                other => ScreenError::general(other.to_string()),
            })
    }

    /// Saves an accepted key, which starts a new chat. Blocks while the
    /// keychain asks the user.
    pub(crate) fn store_key(&self, key: &str) -> ScreenResult<()> {
        let key = key.trim();
        self.keys
            .set(key)
            .map_err(|e| ScreenError::general(e.to_string()))?;
        self.remember_key(Some(key.to_string()));
        self.end_chat();
        Ok(())
    }

    async fn check_key(&self, key: &str, model: &str) -> Result<(), LlmError> {
        #[cfg(test)]
        {
            let _ = (key, model);
            self.key_answer.clone()
        }
        #[cfg(not(test))]
        newt_llm::claude_api::check_key(key, model).await
    }

    pub(crate) fn remove_key(&self) -> ScreenResult<()> {
        self.keys
            .delete()
            .map_err(|e| ScreenError::general(e.to_string()))?;
        self.remember_key(None);
        self.end_chat();
        Ok(())
    }

    /// Asks Claude Code whether it is there and signed in. Blocks while it
    /// runs, so call it off the UI thread.
    pub(crate) fn check(&self, database: &Database) {
        let path = database
            .dir
            .as_deref()
            .and_then(core::claude_path)
            .map(PathBuf::from);
        let number = {
            let mut inner = self.lock();
            inner.checks += 1;
            inner.checks
        };
        #[cfg(test)]
        let found = {
            let _ = &path;
            self.test_found()
        };
        #[cfg(not(test))]
        let found = newt_llm::claude_code::check(path);
        let mut inner = self.lock();
        if number > inner.answered {
            inner.answered = number;
            inner.found = Some(found);
        }
    }

    pub(crate) fn status(&self, database: &Database) -> ScreenResult<AssistantStatus> {
        let dir = app_data(database)?;
        let (provider, model, chosen) = (
            core::connection(dir),
            core::model(dir),
            core::claude_path(dir),
        );
        let (claude, path) = match &self.lock().found {
            None => (ClaudeState::Checking, None),
            Some(Found::NotInstalled) => (ClaudeState::NotInstalled, None),
            Some(Found::NotSignedIn(path)) => (ClaudeState::SignedOut, Some(path.clone())),
            Some(Found::Ready(path)) => (ClaudeState::Ready, Some(path.clone())),
        };
        let (api_key, key_problem) = match self.saved_key() {
            Ok(key) => (key.is_some(), None),
            Err(error) => (false, Some(error.to_string())),
        };
        Ok(AssistantStatus {
            provider: provider.map(|p| p.key().to_string()),
            api_key,
            key_problem,
            claude,
            claude_path: path.map(|p| p.display().to_string()),
            chosen_claude_path: chosen,
            model: model.id.to_string(),
            models: core::MODELS
                .iter()
                .map(|m| ModelChoice {
                    id: m.id.to_string(),
                    name: m.name.to_string(),
                    price: m.price.to_string(),
                })
                .collect(),
            prices_date: core::PRICES_DATE.to_string(),
        })
    }

    /// Drops the chat and stops a running turn. Claude Code is killed with it.
    pub(crate) fn end_chat(&self) {
        let (chat, stop) = {
            let mut inner = self.lock();
            inner.ended += 1;
            inner.cards.clear();
            (inner.chat.take(), inner.stop.take())
        };
        if let Some(stop) = stop {
            let _ = stop.send(());
        }
        drop(chat);
    }

    pub(crate) fn stop(&self) {
        if let Some(stop) = self.lock().stop.take() {
            let _ = stop.send(());
        }
    }

    /// Ends the chat and waits a moment for a running turn to let go of its
    /// session, so that Claude Code doesn't outlive NeWT.
    pub(crate) fn shut_down(&self) {
        self.end_chat();
        for _ in 0..50 {
            if self.lock().running.is_none() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
    }

    fn provider_session(
        &self,
        connection: core::Connection,
        found: Option<&Found>,
        settings: ChatSettings,
    ) -> Result<Box<dyn Session>, LlmError> {
        #[cfg(test)]
        if let Some(provider) = &self.provider {
            return Ok(provider.start(settings));
        }
        match connection {
            core::Connection::ApiKey => match self.saved_key() {
                Ok(Some(key)) => Ok(ClaudeApi::new(&key)?.start(settings)),
                Ok(None) => Err(LlmError::KeyRefused(Detail::new(
                    "No API key is saved.",
                    &[],
                ))),
                Err(error) => Err(LlmError::Other(error.0)),
            },
            core::Connection::Plan => match found {
                Some(Found::Ready(path)) => {
                    Ok(ClaudeCodeProvider::new(path.clone()).start(settings))
                }
                Some(Found::NotSignedIn(_)) => Err(LlmError::ClaudeSignedOut(Detail::default())),
                _ => Err(LlmError::ClaudeNotFound(Detail::default())),
            },
        }
    }

    /// Sends one message and reports the turn through `emit`. The last event
    /// is `Done`, `Failed` or `Stopped`. `files` reads what goes with the
    /// message; it runs once the turn is taken, so that Stop and New chat
    /// work while it does.
    pub(crate) async fn send<D: Data + Clone>(
        &self,
        data: D,
        text: String,
        files: impl Future<Output = ScreenResult<Vec<core::Attachment>>>,
        emit: Emit,
    ) -> ScreenResult<()> {
        let database = data.database();
        let dir = app_data(database)?;
        let (connection, model) = (core::connection(dir), core::model(dir));
        let (currency, opening) =
            database.with(|db| Ok((screens::dashboard_currency(db)?, database.opening())))?;
        let Some(connection) = connection else {
            return Err(ScreenError::general("Choose how to connect first."));
        };

        let (ended, mut stopped) = {
            let mut inner = self.lock();
            if inner.running == Some(inner.ended) {
                return Err(ScreenError::general("A reply is still on its way."));
            }
            inner.running = Some(inner.ended);
            let (stop, stopped) = oneshot::channel();
            inner.stop = Some(stop);
            (inner.ended, stopped)
        };
        let running = Running(self, ended);

        let files = tokio::select! {
            biased;
            _ = &mut stopped => None,
            files = files => Some(files?),
        };
        let taken = {
            let mut inner = self.lock();
            // A chat ended meanwhile must not get this message.
            files.filter(|_| inner.ended == ended).map(|files| {
                let chat = inner.chat.take().filter(|c| c.database == opening);
                (files, chat, inner.found.clone())
            })
        };
        let Some((files, chat, found)) = taken else {
            drop(running);
            emit(ChatEvent::Stopped);
            return Ok(());
        };
        if text.trim().is_empty() && files.is_empty() {
            return Err(ScreenError::general("Type a message first."));
        }

        let mut message = Vec::new();
        let mut chat = match chat {
            Some(chat) => chat,
            None => {
                let display = if currency == "USD" {
                    newt_core::Currency::USD
                } else {
                    newt_core::Currency::CAD
                };
                let settings = ChatSettings {
                    model: model.id.to_string(),
                    instructions: core::instructions(screens::today(), display),
                    tools: core::tool_definitions()
                        .into_iter()
                        .map(|t| Tool {
                            name: t.name.to_string(),
                            description: t.description.to_string(),
                            input_schema: t.input_schema,
                        })
                        .collect(),
                };
                match self.provider_session(connection, found.as_ref(), settings) {
                    Ok(session) => Chat {
                        session,
                        model: model.id.to_string(),
                        database: opening,
                        currency: currency.clone(),
                        cost: Decimal::ZERO,
                    },
                    Err(error) => {
                        // Before the last event, so the next send is taken.
                        drop(running);
                        emit(failed(&error));
                        return Ok(());
                    }
                }
            }
        };
        // The instructions were written when the chat started.
        if chat.currency != currency {
            message.push(Part::Text(format!(
                "(The display currency is now {currency}.)"
            )));
        }
        message.extend(files.into_iter().map(part));
        // A file may be sent with no words, and an empty block is refused.
        if !text.trim().is_empty() {
            message.push(Part::Text(text));
        }

        let live = Arc::new(AtomicBool::new(true));
        let drafted = Arc::new(Mutex::default());
        let tools = Arc::new(Lookups {
            data: data.clone(),
            database: opening,
            emit: emit.clone(),
            live: live.clone(),
            drafts: Arc::clone(&drafted),
        });
        let (sender, mut events) = unbounded_channel();
        let chosen = chat.model.clone();
        let mut cost = chat.cost;
        let mut report = |event: Event| match event {
            Event::Text(text) => emit(ChatEvent::Text { text }),
            Event::Looking(name) => emit(ChatEvent::Looking {
                line: core::looking_line(&name).to_string(),
            }),
            Event::Usage(usage) => {
                cost += core::request_cost(
                    &chosen,
                    &usage.model,
                    core::Tokens {
                        input: usage.input,
                        output: usage.output,
                        cache_write: usage.cache_write,
                        cache_read: usage.cache_read,
                    },
                );
                emit(ChatEvent::Cost {
                    about_usd: core::about_usd(cost),
                });
            }
        };

        let end: Option<Result<TurnEnd, LlmError>> = {
            let turn = chat.session.turn(message, tools, sender);
            tokio::pin!(turn);
            tokio::pin!(stopped);
            loop {
                tokio::select! {
                    biased;
                    _ = &mut stopped => break None,
                    Some(event) = events.recv() => report(event),
                    end = &mut turn => break Some(end),
                }
            }
            // The turn is dropped here, which stops it if it hadn't ended.
        };
        live.store(false, Ordering::SeqCst);
        while let Ok(event) = events.try_recv() {
            report(event);
        }

        let last = match &end {
            None => ChatEvent::Stopped,
            Some(Err(error)) => failed(error),
            Some(Ok(turn)) => {
                if turn.is_kept() {
                    chat.currency = currency;
                }
                ChatEvent::Done {
                    line: turn.line().map(str::to_string),
                    kept: turn.is_kept(),
                }
            }
        };
        chat.cost = cost;
        // Only a turn that stays in the conversation gets a card.
        if matches!(last, ChatEvent::Done { kept: true, .. }) {
            let drafts =
                std::mem::take(&mut *drafted.lock().unwrap_or_else(PoisonError::into_inner));
            if !drafts.is_empty() {
                match self.add_card(data.database(), opening, ended, drafts) {
                    // The new card, and any older one it took rows from.
                    Ok(cards) => cards
                        .into_iter()
                        .for_each(|card| emit(ChatEvent::Drafts { card })),
                    Err(error) => emit(ChatEvent::Text {
                        text: format!("\n\nThe drafts couldn't be shown: {}", error.message),
                    }),
                }
            }
        }
        {
            let mut inner = self.lock();
            if inner.ended == ended {
                inner.chat = Some(chat);
            }
        }
        drop(running);
        emit(last);
        Ok(())
    }

    /// Keeps the card for `drafts`, unless the chat or database is gone.
    fn add_card(
        &self,
        database: &Database,
        opening: u64,
        ended: u64,
        drafts: Vec<DraftEntry>,
    ) -> ScreenResult<Vec<DraftCard>> {
        database
            .for_chat(opening, |db| {
                let (rows, drafts) = draft_rows(db, drafts)?;
                let class_choices = screens::draft_class_choices(db)?;
                let mut inner = self.lock();
                if inner.ended != ended {
                    return Ok(Vec::new());
                }
                inner.last_card += 1;
                let view = DraftCard {
                    id: inner.last_card,
                    state: CardState::Open,
                    rows,
                    class_choices,
                    notes: Vec::new(),
                };
                let mut changed = Vec::new();
                for old in inner.cards.iter_mut() {
                    if old.view.state != CardState::Open {
                        continue;
                    }
                    let again: Vec<usize> = old
                        .drafts
                        .iter()
                        .enumerate()
                        .filter(|(_, (o, _))| {
                            drafts
                                .iter()
                                .any(|(n, _)| (n.account_id, n.date) == (o.account_id, o.date))
                        })
                        .map(|(i, _)| i)
                        .collect();
                    if again.is_empty() {
                        continue;
                    }
                    old.superseded.extend(again);
                    mark_superseded(&mut old.view.rows, &old.superseded);
                    changed.push(old.view.clone());
                }
                inner.cards.push(StoredCard {
                    database: opening,
                    drafts,
                    superseded: BTreeSet::new(),
                    undo: Vec::new(),
                    view: view.clone(),
                });
                changed.insert(0, view);
                Ok(changed)
            })
            .unwrap_or(Ok(Vec::new()))
    }

    /// Runs `f` on a card with its database. The database stays locked until
    /// the card is back, so that one OK can't save twice.
    fn with_card<T>(
        &self,
        database: &Database,
        id: u32,
        f: impl FnOnce(&mut newt_core::Db, &mut StoredCard) -> ScreenResult<T>,
    ) -> ScreenResult<T> {
        let gone = || ScreenError::general(OLD_CARD);
        let opening = self
            .lock()
            .cards
            .iter()
            .find(|c| c.view.id == id)
            .map(|c| c.database)
            .ok_or_else(gone)?;
        database
            .for_chat_mut(opening, |db| {
                let (mut card, ended) = {
                    let mut inner = self.lock();
                    let at = inner.cards.iter().position(|c| c.view.id == id);
                    let card = at.map(|at| inner.cards.remove(at)).ok_or_else(gone)?;
                    (card, inner.ended)
                };
                let result = f(db, &mut card);
                let mut inner = self.lock();
                if inner.ended == ended {
                    inner.cards.push(card);
                }
                result
            })
            .ok_or_else(gone)?
    }

    /// The user's OK: saves the ticked rows. Only the card's button calls
    /// this; no lookup or chat text can.
    pub(crate) fn save_drafts(
        &self,
        database: &Database,
        id: u32,
        picks: &[DraftPick],
    ) -> ScreenResult<DraftCard> {
        self.with_card(database, id, |db, card| {
            if card.view.state != CardState::Open {
                return Err(ScreenError::general("These drafts were already saved."));
            }
            if picks
                .iter()
                .any(|p| card.superseded.contains(&(p.row as usize)))
            {
                return Err(ScreenError::general(NEWER));
            }
            if screens::drafts_changed(db, &card.drafts, &card.view.rows, picks)? {
                // A row that can't be worked out again, as for an account that
                // is gone, stays as it was and can't be ticked.
                for (i, (draft, basis)) in card.drafts.iter_mut().enumerate() {
                    match screens::draft_row(db, draft) {
                        Ok((row, now)) => {
                            card.view.rows[i] = row;
                            *basis = now;
                        }
                        Err(e) => card.view.rows[i].blocked = Some(e.message),
                    }
                }
                mark_superseded(&mut card.view.rows, &card.superseded);
                card.view.notes = vec![CHANGED.to_string()];
                return Ok(card.view.clone());
            }
            card.undo = screens::save_drafts(db, &card.drafts, picks)?;
            card.view.state = CardState::Saved;
            card.view.notes = Vec::new();
            Ok(card.view.clone())
        })
    }

    pub(crate) fn undo_drafts(&self, database: &Database, id: u32) -> ScreenResult<DraftCard> {
        self.with_card(database, id, |db, card| {
            if card.view.state != CardState::Saved {
                return Err(ScreenError::general("There is nothing to undo."));
            }
            card.view.notes = screens::undo_drafts(db, &card.undo)?;
            card.view.state = CardState::Undone;
            Ok(card.view.clone())
        })
    }

    pub(crate) fn draft_form(
        &self,
        database: &Database,
        id: u32,
        row: u32,
    ) -> ScreenResult<DraftForm> {
        self.with_card(database, id, |db, card| {
            let (draft, _) = card
                .drafts
                .get(row as usize)
                .ok_or_else(|| ScreenError::general("That row isn't on the card."))?;
            screens::draft_form(db, draft, screens::today())
        })
    }

    #[cfg(test)]
    fn test_found(&self) -> Found {
        Found::Ready(PathBuf::from("/opt/example/claude"))
    }
}

/// Checks Claude Code off the caller's thread.
async fn check_now(app: AppHandle) {
    let _ = tauri::async_runtime::spawn_blocking(move || {
        app.state::<Assistant>().check(app.database());
    })
    .await;
}

/// Runs what may wait on the keychain off the window's thread and the async
/// workers.
async fn off_thread<T: Send + 'static>(
    f: impl FnOnce() -> ScreenResult<T> + Send + 'static,
) -> ScreenResult<T> {
    tauri::async_runtime::spawn_blocking(f)
        .await
        .map_err(|_| ScreenError::general("Something went wrong with the chat."))?
}

async fn status_of(app: AppHandle) -> Result<AssistantStatus, ScreenError> {
    off_thread(move || app.state::<Assistant>().status(app.database())).await
}

/// The connection, the model and what the last check of Claude Code found.
#[tauri::command]
pub(crate) async fn assistant_status(app: AppHandle) -> Result<AssistantStatus, ScreenError> {
    status_of(app).await
}

/// Checks Claude Code again and returns the new status.
#[tauri::command]
pub(crate) async fn assistant_check(app: AppHandle) -> Result<AssistantStatus, ScreenError> {
    check_now(app.clone()).await;
    status_of(app).await
}

/// Chooses how to connect. A change starts a new chat.
#[tauri::command]
pub(crate) async fn assistant_set_provider(
    app: AppHandle,
    provider: String,
) -> Result<AssistantStatus, ScreenError> {
    let connection = core::Connection::from_key(&provider)
        .ok_or_else(|| ScreenError::general("This connection isn't offered."))?;
    save_choice(core::set_connection(app_data(app.database())?, connection))?;
    app.state::<Assistant>().end_chat();
    status_of(app).await
}

/// Checks an API key with Anthropic and saves it in the keychain.
#[tauri::command]
pub(crate) async fn assistant_save_key(
    app: AppHandle,
    key: String,
) -> Result<AssistantStatus, ScreenError> {
    app.state::<Assistant>()
        .accept_key(app.database(), &key)
        .await?;
    let saver = app.clone();
    off_thread(move || saver.state::<Assistant>().store_key(&key)).await?;
    status_of(app).await
}

/// Removes the saved API key.
#[tauri::command]
pub(crate) async fn assistant_remove_key(app: AppHandle) -> Result<AssistantStatus, ScreenError> {
    let remover = app.clone();
    off_thread(move || remover.state::<Assistant>().remove_key()).await?;
    status_of(app).await
}

/// Chooses the model. A change starts a new chat.
#[tauri::command]
pub(crate) async fn assistant_set_model(
    app: AppHandle,
    model: String,
) -> Result<AssistantStatus, ScreenError> {
    save_choice(core::set_model(app_data(app.database())?, &model))?;
    app.state::<Assistant>().end_chat();
    status_of(app).await
}

/// Uses the Claude Code file the user picked, or searches again with `None`.
#[tauri::command]
pub(crate) async fn assistant_set_claude_path(
    app: AppHandle,
    path: Option<String>,
) -> Result<AssistantStatus, ScreenError> {
    if let Some(path) = &path
        && !Path::new(path).is_file()
    {
        return Err(ScreenError::general("That file isn't there."));
    }
    save_choice(core::set_claude_path(
        app_data(app.database())?,
        path.as_deref(),
    ))?;
    // Nothing is sent with the old file while the new one is checked.
    app.state::<Assistant>().forget_found();
    app.state::<Assistant>().end_chat();
    check_now(app.clone()).await;
    status_of(app).await
}

fn part(file: core::Attachment) -> Part {
    Part::File {
        name: file.name,
        media: match file.kind {
            core::FileKind::Pdf => Media::Pdf,
            core::FileKind::Png => Media::Png,
            core::FileKind::Jpeg => Media::Jpeg,
            core::FileKind::Text => Media::Text,
        },
        bytes: file.bytes,
    }
}

/// A file waiting to be sent, as the pane lists it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, specta::Type)]
pub struct AttachedFile {
    pub path: String,
    pub name: String,
    /// The size in words.
    pub size: String,
}

fn attached(paths: Vec<String>) -> ScreenResult<Vec<AttachedFile>> {
    let infos = core::file_infos(&paths).map_err(|e| ScreenError::general(e.to_string()))?;
    Ok(paths
        .into_iter()
        .zip(infos)
        .map(|(path, info)| AttachedFile {
            path,
            name: info.name,
            size: info.size,
        })
        .collect())
}

/// Checks the files of the next message against the limits. They are read only
/// when it is sent.
#[tauri::command]
pub(crate) async fn assistant_attach(paths: Vec<String>) -> Result<Vec<AttachedFile>, ScreenError> {
    off_thread(move || attached(paths)).await
}

/// Sends a message with the files at `files`; the reply arrives on `on_event`.
#[tauri::command]
pub(crate) async fn assistant_send(
    app: AppHandle,
    text: String,
    files: Vec<String>,
    on_event: Channel<ChatEvent>,
) -> Result<(), ScreenError> {
    let emit: Emit = Arc::new(move |event| {
        // A pane that has gone can't be told anything.
        let _ = on_event.send(event);
    });
    let reader = app.clone();
    let files = off_thread(move || {
        let files = core::read_files(&files).map_err(|e| ScreenError::general(e.to_string()))?;
        reader.state::<Assistant>().load_key(reader.database());
        Ok(files)
    });
    app.state::<Assistant>()
        .send(app.clone(), text, files, emit)
        .await
}

#[tauri::command]
pub(crate) fn assistant_stop(assistant: State<'_, Assistant>) {
    assistant.stop();
}

#[tauri::command]
pub(crate) fn assistant_new_chat(assistant: State<'_, Assistant>) {
    assistant.end_chat();
}

/// Saves the rows the user ticked on a draft card.
#[tauri::command(async)]
pub(crate) fn assistant_save_drafts(
    app: AppHandle,
    card: u32,
    rows: Vec<DraftPick>,
) -> Result<DraftCard, ScreenError> {
    app.state::<Assistant>()
        .save_drafts(app.database(), card, &rows)
}

/// Takes back what a draft card saved.
#[tauri::command(async)]
pub(crate) fn assistant_undo_drafts(app: AppHandle, card: u32) -> Result<DraftCard, ScreenError> {
    app.state::<Assistant>().undo_drafts(app.database(), card)
}

/// The entry form for one row of a draft card, for Edit.
#[tauri::command(async)]
pub(crate) fn assistant_draft_form(
    app: AppHandle,
    card: u32,
    row: u32,
) -> Result<DraftForm, ScreenError> {
    app.state::<Assistant>()
        .draft_form(app.database(), card, row)
}

#[cfg(test)]
#[path = "assistant_tests.rs"]
mod tests;

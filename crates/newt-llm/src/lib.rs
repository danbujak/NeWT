//! The interface between the chat and a language model (spec 039).
//!
//! A [`Provider`] starts a [`Session`], which holds one chat. Each
//! [`Session::turn`] takes the user's message and runs until the reply is
//! complete, including every lookup round, because Claude Code runs that loop
//! itself. The model gets data only through the [`ToolRunner`] the caller
//! passes in.
//!
//! This crate holds no rules about money or accounts: the instructions, the
//! lookup definitions and the lookups themselves come from the caller.

use std::fmt;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use serde_json::Value;
pub use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};

pub mod claude_api;
pub mod claude_code;
mod error;
#[cfg(any(test, feature = "fake"))]
pub mod fake;
pub mod keys;

pub use error::{Detail, LlmError};

/// The most lookup rounds one turn may take with a provider that runs the
/// lookup loop itself. Claude Code runs its own, so its provider limits the
/// number of calls instead (plan step 3).
pub const MAX_LOOKUP_ROUNDS: usize = 10;

/// A lookup the model may ask for.
#[derive(Debug, Clone, PartialEq)]
pub struct Tool {
    pub name: String,
    pub description: String,
    /// JSON Schema of the input.
    pub input_schema: Value,
}

/// The model asking for a lookup.
#[derive(Clone, PartialEq)]
pub struct ToolCall {
    pub name: String,
    pub input: Value,
}

/// What goes back to the model for one [`ToolCall`], exactly as sent.
#[derive(Clone, PartialEq)]
pub struct ToolAnswer {
    pub content: String,
    pub is_error: bool,
}

// The input of a call and the content of an answer hold the user's figures, so
// `{:?}` shows only their sizes.
impl fmt::Debug for ToolCall {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let bytes = self.input.to_string().len();
        write!(f, "ToolCall({}, {bytes} bytes)", self.name)
    }
}

impl fmt::Debug for ToolAnswer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let kind = if self.is_error { "error, " } else { "" };
        write!(f, "ToolAnswer({kind}{} bytes)", self.content.len())
    }
}

/// The kind of an attached file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Media {
    Pdf,
    Png,
    Jpeg,
    /// CSV and plain text.
    Text,
}

/// One piece of the user's message.
#[derive(Clone, PartialEq)]
pub enum Part {
    Text(String),
    File {
        name: String,
        media: Media,
        bytes: Vec<u8>,
    },
}

/// Leaves out what the user typed and what a file holds, so that neither can
/// reach a log by way of `{:?}`.
impl fmt::Debug for Part {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Part::Text(text) => write!(f, "Text({} bytes)", text.len()),
            Part::File { media, bytes, .. } => {
                write!(f, "File({media:?}, {} bytes)", bytes.len())
            }
        }
    }
}

/// The tokens one model used for one request, for the cost estimate. A request
/// answered by two models, after a fallback, reports one for each.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Usage {
    /// The model that answered, which differs from the chosen one after a
    /// fallback.
    pub model: String,
    /// Input tokens not counting the cached ones, as the API reports them. The
    /// whole prompt is `input + cache_write + cache_read`.
    pub input: u64,
    pub output: u64,
    pub cache_write: u64,
    pub cache_read: u64,
}

/// What a turn reports while it runs.
#[derive(Clone, PartialEq, Eq)]
pub enum Event {
    /// The next piece of the reply.
    Text(String),
    /// The name of the lookup about to run.
    Looking(String),
    /// Reported as each request ends, also in a turn that then fails. Only a
    /// provider billed per use reports it.
    Usage(Usage),
}

impl fmt::Debug for Event {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Event::Text(text) => write!(f, "Text({} bytes)", text.len()),
            Event::Looking(name) => write!(f, "Looking({name})"),
            Event::Usage(usage) => fmt::Debug::fmt(usage, f),
        }
    }
}

/// How a turn that did not fail ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TurnEnd {
    Done,
    /// The reply reached its length limit. The text so far is the reply.
    CutOff,
    /// The model declined to answer.
    Refused,
    /// The model asked for more lookups than the provider allows, such as
    /// [`MAX_LOOKUP_ROUNDS`].
    TooManyLookups,
}

impl TurnEnd {
    /// Whether the turn stays in the conversation that is sent next. A turn
    /// that fails or is stopped never does.
    pub fn is_kept(self) -> bool {
        matches!(self, TurnEnd::Done | TurnEnd::CutOff)
    }

    /// The line the pane shows under the turn, if it needs one.
    pub fn line(self) -> Option<&'static str> {
        match self {
            TurnEnd::Done => None,
            TurnEnd::CutOff => Some("The reply was cut off."),
            TurnEnd::Refused => Some("Claude declined to answer that."),
            TurnEnd::TooManyLookups => Some("Stopped after too many lookups."),
        }
    }
}

/// What stays the same for a whole chat.
#[derive(Debug, Clone, PartialEq)]
pub struct ChatSettings {
    /// A model ID, such as `claude-opus-5-6`.
    pub model: String,
    /// The system prompt.
    pub instructions: String,
    /// The only tools the model is offered.
    pub tools: Vec<Tool>,
}

/// Runs the lookups the model asks for. A lookup that can't be answered is an
/// answer with `is_error`, so the model can correct itself.
///
/// `run` may block (it reads the database), so an async provider calls it off
/// the runtime's workers, such as with `spawn_blocking`. It may be called from
/// any thread, and more than once at a time. A call already running when the
/// turn is dropped finishes anyway, so the caller ignores what it reports.
pub trait ToolRunner: Send + Sync {
    fn run(&self, call: &ToolCall) -> ToolAnswer;
}

/// What a provider keeps as the reply when it was cut off before any text,
/// because an empty reply can make the next request fail.
pub const CUT_OFF_PLACEHOLDER: &str = "(cut off)";

/// The future of one turn. Dropping it stops the turn.
pub type TurnFuture<'a> = Pin<Box<dyn Future<Output = Result<TurnEnd, LlmError>> + Send + 'a>>;

/// A way of reaching a model.
pub trait Provider: Send + Sync {
    /// Starts an empty chat. Nothing is sent until the first turn.
    fn start(&self, settings: ChatSettings) -> Box<dyn Session>;
}

/// One chat. Dropping it ends the chat.
pub trait Session: Send {
    /// Sends the user's message and runs until the reply is complete.
    ///
    /// Every implementation keeps to these:
    /// - A turn that fails, is dropped, or ends in a way for which
    ///   [`TurnEnd::is_kept`] is false leaves nothing in the conversation.
    /// - Lookups go to `tools` and nowhere else, and the model gets back each
    ///   answer unchanged.
    /// - A kept cut off reply leaves out any unfinished tool call. If no text
    ///   is left, [`CUT_OFF_PLACEHOLDER`] stands in for it.
    /// - [`Event::Looking`] is sent before a lookup runs. A closed event
    ///   channel does not fail the turn.
    /// - Every event is sent before the future resolves, and no clone of
    ///   `events` outlives the turn, a dropped one included, apart from a
    ///   lookup still running. The caller drains the channel after the turn.
    fn turn<'a>(
        &'a mut self,
        message: Vec<Part>,
        tools: Arc<dyn ToolRunner>,
        events: UnboundedSender<Event>,
    ) -> TurnFuture<'a>;
}

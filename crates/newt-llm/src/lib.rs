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

mod error;
#[cfg(any(test, feature = "fake"))]
pub mod fake;

pub use error::{Detail, LlmError};

/// The most lookup rounds one turn may take. A turn that asks for more ends as
/// [`TurnEnd::TooManyLookups`].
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
#[derive(Debug, Clone, PartialEq)]
pub struct ToolCall {
    pub name: String,
    pub input: Value,
}

/// What goes back to the model for one [`ToolCall`], exactly as sent.
#[derive(Debug, Clone, PartialEq)]
pub struct ToolAnswer {
    pub content: String,
    pub is_error: bool,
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

/// The tokens one request used, for the cost estimate.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Usage {
    /// The model that answered, which differs from the chosen one after a
    /// fallback.
    pub model: String,
    pub input: u64,
    pub output: u64,
    pub cache_write: u64,
    pub cache_read: u64,
}

/// What a turn reports while it runs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    /// The next piece of the reply.
    Text(String),
    /// The name of the lookup about to run.
    Looking(String),
    /// Reported as each request ends, also in a turn that then fails. Only a
    /// provider billed per use reports it.
    Usage(Usage),
}

/// How a turn that did not fail ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TurnEnd {
    Done,
    /// The reply reached its length limit. The text so far is the reply.
    CutOff,
    /// The model declined to answer.
    Refused,
    /// The model asked for more than [`MAX_LOOKUP_ROUNDS`].
    TooManyLookups,
}

impl TurnEnd {
    /// Whether the turn stays in the conversation that is sent next. A turn
    /// that fails or is stopped never does.
    pub fn is_kept(self) -> bool {
        matches!(self, TurnEnd::Done | TurnEnd::CutOff)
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
pub trait ToolRunner: Send + Sync {
    fn run(&self, call: &ToolCall) -> ToolAnswer;
}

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
    /// - [`Event::Looking`] is sent before a lookup runs. A closed event
    ///   channel does not fail the turn.
    fn turn<'a>(
        &'a mut self,
        message: Vec<Part>,
        tools: Arc<dyn ToolRunner>,
        events: UnboundedSender<Event>,
    ) -> TurnFuture<'a>;
}

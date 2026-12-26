//! The provider that uses the user's own API key, through Anthropic's official
//! SDK (spec 039).
//!
//! The SDK has no tool runner, so the lookup loop is here. The conversation is
//! append-only: a reply goes back as it came, and a turn joins the
//! conversation only once it has ended well.
//!
//! The client is built from the key alone and reads no environment variables,
//! so a stray `ANTHROPIC_BASE_URL` can't send the user's data elsewhere.

use std::sync::Arc;

use anthropic::types::beta::messages::{
    BetaBase64ImageSourceMediaType, BetaCacheControl, BetaContentBlock, BetaContentBlockParam,
    BetaEffortLevel, BetaFallbacksParam, BetaImageBlockParam, BetaIterationsUsageItem, BetaMessage,
    BetaMessageParam, BetaOutputConfig, BetaRequestDocumentBlock, BetaStopReason,
    BetaTextBlockParam, BetaTool, BetaToolInputSchema, BetaToolResultBlockParam,
    MessageCreateParams,
};
use anthropic::{Client, Error, error::ApiErrorKind};

use crate::{
    CUT_OFF_PLACEHOLDER, ChatSettings, Detail, Event, LlmError, MAX_LOOKUP_ROUNDS, Media, Part,
    Provider, Session, ToolAnswer, ToolCall, ToolRunner, TurnEnd, TurnFuture, UnboundedSender,
    Usage,
};

/// The longest reply one request may give.
const MAX_OUTPUT_TOKENS: i64 = 16_000;
/// Lets the API answer with another model when the chosen one declines.
const FALLBACK_BETA: &str = "server-side-fallback-2026-07-01";
/// What stands for a finished reply with nothing in it, which the API would
/// refuse to take back.
const EMPTY_REPLY: &str = "(no reply)";

/// The Claude API with one key. It has no `Debug`, so the key can't be printed.
pub struct ClaudeApi {
    client: Client,
    key: String,
}

impl ClaudeApi {
    /// Sends nothing. An empty key is refused here.
    pub fn new(key: &str) -> Result<Self, LlmError> {
        let key = key.trim();
        if key.is_empty() {
            let detail = Detail::new("No API key was given.", &[]);
            return Err(LlmError::KeyRefused(detail));
        }
        // It fails only for a key that can't be a header, such as one pasted
        // with a line break inside.
        let client = Client::new(key)
            .map_err(|e| LlmError::KeyRefused(Detail::new(&e.to_string(), &[key])))?;
        Ok(ClaudeApi {
            client,
            key: key.to_string(),
        })
    }

    /// Checks the key with one request that carries no user data: it reads the
    /// model's details.
    pub async fn check_key(&self, model: &str) -> Result<(), LlmError> {
        match self.client.models().retrieve(model).await {
            Ok(_) => Ok(()),
            Err(error) => Err(failure(error.into(), &self.key)),
        }
    }
}

/// [`ClaudeApi::check_key`] for a key that isn't saved yet.
pub async fn check_key(key: &str, model: &str) -> Result<(), LlmError> {
    ClaudeApi::new(key)?.check_key(model).await
}

impl Provider for ClaudeApi {
    fn start(&self, settings: ChatSettings) -> Box<dyn Session> {
        Box::new(ApiSession {
            client: self.client.clone(),
            key: self.key.clone(),
            settings,
            history: Vec::new(),
        })
    }
}

struct ApiSession {
    client: Client,
    key: String,
    settings: ChatSettings,
    /// The turns that ended well.
    history: Vec<BetaMessageParam>,
}

impl ApiSession {
    fn params(&self, messages: Vec<BetaMessageParam>) -> MessageCreateParams {
        let model = self.settings.model.as_str();
        let mut params = MessageCreateParams::new(model, messages, MAX_OUTPUT_TOKENS)
            .output_config(BetaOutputConfig::new().effort(BetaEffortLevel::Medium))
            .cache_control(BetaCacheControl::ephemeral());
        if !self.settings.instructions.is_empty() {
            params = params.system(self.settings.instructions.clone());
        }
        for tool in &self.settings.tools {
            let schema = BetaToolInputSchema::from_raw(tool.input_schema.clone());
            params = params
                .add_tool(BetaTool::new(&tool.name, schema).description(tool.description.clone()));
        }
        // Haiku has no server-side fallback.
        if !model.contains("haiku") {
            params = params
                .add_beta(FALLBACK_BETA)
                .fallbacks(BetaFallbacksParam::Default);
        }
        params
    }

    /// One streamed request. `spoken` is whether this turn has shown text
    /// already, so that the text of two requests doesn't run together.
    async fn request(
        &self,
        params: MessageCreateParams,
        events: &UnboundedSender<Event>,
        spoken: &mut bool,
    ) -> Result<BetaMessage, LlmError> {
        // Reports the usage when it goes out of scope: at the end of the
        // request, and also when it fails or the turn is dropped.
        let mut meter = Meter {
            events,
            usage: Vec::new(),
        };
        let fail = |error: Error| failure(error, &self.key);
        let mut stream = self
            .client
            .beta()
            .messages()
            .create_stream(params)
            .accumulate()
            .await
            .map_err(|e| fail(e.into()))?;
        let mut first_text = true;
        while let Some(event) = stream.try_next().await.map_err(|e| fail(e.into()))? {
            if let Some(message) = stream.message_so_far() {
                meter.usage = usages(message, &self.settings.model);
            }
            if let Some(text) = event.text_delta().filter(|t| !t.is_empty()) {
                if first_text && *spoken {
                    let _ = events.send(Event::Text("\n\n".to_string()));
                }
                first_text = false;
                *spoken = true;
                let _ = events.send(Event::Text(text.to_string()));
            }
        }
        let message = stream.final_message().await.map_err(|e| fail(e.into()))?;
        meter.usage = usages(&message, &self.settings.model);
        Ok(message)
    }

    async fn play(
        &mut self,
        message: Vec<Part>,
        tools: Arc<dyn ToolRunner>,
        events: UnboundedSender<Event>,
    ) -> Result<TurnEnd, LlmError> {
        // The conversation as it would be if this turn ends well.
        let mut messages = self.history.clone();
        messages.push(BetaMessageParam::user(blocks(message)));
        let mut rounds = 0;
        let mut spoken = false;
        loop {
            let params = self.params(messages.clone());
            let mut reply = self.request(params, &events, &mut spoken).await?;
            drop_before_fallback(&mut reply.content);
            let end = match &reply.stop_reason {
                Some(BetaStopReason::ToolUse) => {
                    rounds += 1;
                    if rounds > MAX_LOOKUP_ROUNDS {
                        return Ok(TurnEnd::TooManyLookups);
                    }
                    let results = look_up(&reply.content, &tools, &events, &self.key).await?;
                    reply.content.retain(|block| !is_blank_text(block));
                    messages.push(reply.into());
                    messages.push(BetaMessageParam::user(results));
                    continue;
                }
                Some(BetaStopReason::EndTurn | BetaStopReason::StopSequence) => TurnEnd::Done,
                Some(BetaStopReason::MaxTokens | BetaStopReason::ModelContextWindowExceeded) => {
                    TurnEnd::CutOff
                }
                Some(BetaStopReason::Refusal) => return Ok(TurnEnd::Refused),
                other => {
                    let text = format!("The reply stopped for an unexpected reason: {other:?}");
                    return Err(LlmError::Other(Detail::new(&text, &[&self.key])));
                }
            };

            reply
                .content
                .retain(|block| !is_blank_text(block) && !is_tool_use(block));
            if end == TurnEnd::CutOff {
                // Thinking the limit interrupted has no signature, and the API
                // would refuse it in every later request.
                while reply.content.pop_if(|block| is_thinking(block)).is_some() {}
            }
            let has_text = reply
                .content
                .iter()
                .any(|b| matches!(b, BetaContentBlock::Text(_)));
            // A reply that is only unfinished thinking or an unfinished call
            // can't be sent back, so a stand-in takes its place.
            let message = if has_text {
                reply.into()
            } else {
                let stand_in = if end == TurnEnd::CutOff {
                    CUT_OFF_PLACEHOLDER
                } else {
                    EMPTY_REPLY
                };
                BetaMessageParam::assistant(stand_in)
            };
            messages.push(message);
            self.history = messages;
            return Ok(end);
        }
    }
}

impl Session for ApiSession {
    fn turn<'a>(
        &'a mut self,
        message: Vec<Part>,
        tools: Arc<dyn ToolRunner>,
        events: UnboundedSender<Event>,
    ) -> TurnFuture<'a> {
        Box::pin(self.play(message, tools, events))
    }
}

/// Runs every lookup of a reply at once, and returns the results in one list,
/// which goes back as one message.
async fn look_up(
    content: &[BetaContentBlock],
    tools: &Arc<dyn ToolRunner>,
    events: &UnboundedSender<Event>,
    key: &str,
) -> Result<Vec<BetaContentBlockParam>, LlmError> {
    let other = |text: &str| LlmError::Other(Detail::new(text, &[key]));
    let mut running = Vec::new();
    for block in content {
        let BetaContentBlock::ToolUse(used) = block else {
            continue;
        };
        let input = serde_json::to_value(&used.input).map_err(|e| other(&e.to_string()))?;
        let call = ToolCall {
            name: used.name.clone(),
            input,
        };
        let _ = events.send(Event::Looking(call.name.clone()));
        let tools = tools.clone();
        // Lookups read the database, so they run off the runtime's workers.
        let task = tokio::task::spawn_blocking(move || tools.run(&call));
        running.push((used.id.clone(), task));
    }
    if running.is_empty() {
        return Err(other("The reply asked for lookups but named none."));
    }
    let mut results = Vec::with_capacity(running.len());
    for (id, task) in running {
        let ToolAnswer { content, is_error } =
            task.await.map_err(|_| other("A lookup stopped early."))?;
        let mut result = BetaToolResultBlockParam::new(id).content(content);
        if is_error {
            result = result.is_error(true);
        }
        results.push(result.into());
    }
    Ok(results)
}

/// The user's message as the API's content blocks.
fn blocks(message: Vec<Part>) -> Vec<BetaContentBlockParam> {
    let text = |text: String| BetaContentBlockParam::from(BetaTextBlockParam::new(text));
    message
        .into_iter()
        .flat_map(|part| match part {
            Part::Text(words) if words.trim().is_empty() => Vec::new(),
            Part::Text(words) => vec![text(words)],
            Part::File { name, media, bytes } => match media {
                Media::Pdf => vec![
                    BetaRequestDocumentBlock::from_pdf_bytes(bytes)
                        .title(name)
                        .into(),
                ],
                // An image block has no title, so the name goes before it.
                Media::Png => vec![
                    text(format!("Attached file {name}:")),
                    image(bytes, BetaBase64ImageSourceMediaType::Png),
                ],
                Media::Jpeg => vec![
                    text(format!("Attached file {name}:")),
                    image(bytes, BetaBase64ImageSourceMediaType::Jpeg),
                ],
                Media::Text => vec![text(format!(
                    "{name}\n\n{}",
                    String::from_utf8_lossy(&bytes)
                ))],
            },
        })
        .collect()
}

fn image(bytes: Vec<u8>, media: BetaBase64ImageSourceMediaType) -> BetaContentBlockParam {
    BetaImageBlockParam::from_bytes(bytes, media).into()
}

/// The API refuses a text block with nothing but white space in it.
fn is_blank_text(block: &BetaContentBlock) -> bool {
    matches!(block, BetaContentBlock::Text(text) if text.text.trim().is_empty())
}

fn is_thinking(block: &BetaContentBlock) -> bool {
    matches!(
        block,
        BetaContentBlock::Thinking(_) | BetaContentBlock::RedactedThinking(_)
    )
}

fn is_tool_use(block: &BetaContentBlock) -> bool {
    matches!(block, BetaContentBlock::ToolUse(_))
}

/// After a fallback, the thinking and tool calls before the last `fallback`
/// block belong to the model that declined. They are neither run nor sent back.
/// The block itself stays where it is.
fn drop_before_fallback(content: &mut Vec<BetaContentBlock>) {
    let Some(last) = content
        .iter()
        .rposition(|b| matches!(b, BetaContentBlock::Fallback(_)))
    else {
        return;
    };
    let mut at = 0;
    content.retain(|block| {
        let declined = at < last;
        at += 1;
        !(declined
            && matches!(
                block,
                BetaContentBlock::Thinking(_)
                    | BetaContentBlock::RedactedThinking(_)
                    | BetaContentBlock::ToolUse(_)
            ))
    });
}

/// The tokens of one request: one entry, or with a fallback one for each model
/// that ran.
fn usages(message: &BetaMessage, chosen: &str) -> Vec<Usage> {
    let count = |n: i64| u64::try_from(n).unwrap_or(0);
    let usage = &message.usage;
    let iterations = usage.iterations.as_deref().unwrap_or_default();
    let fell_back = iterations
        .iter()
        .any(|i| matches!(i, BetaIterationsUsageItem::FallbackMessage(_)));
    if !fell_back {
        return vec![Usage {
            model: message.model.as_str().to_string(),
            input: count(usage.input_tokens),
            output: count(usage.output_tokens),
            cache_write: count(usage.cache_creation_input_tokens.unwrap_or(0)),
            cache_read: count(usage.cache_read_input_tokens.unwrap_or(0)),
        }];
    }
    iterations
        .iter()
        .filter_map(|item| match item {
            BetaIterationsUsageItem::Message(i) => Some(Usage {
                model: i.model.as_ref().map_or(chosen, |m| m.as_str()).to_string(),
                input: count(i.input_tokens),
                output: count(i.output_tokens),
                cache_write: count(i.cache_creation_input_tokens),
                cache_read: count(i.cache_read_input_tokens),
            }),
            BetaIterationsUsageItem::FallbackMessage(i) => Some(Usage {
                model: i.model.as_str().to_string(),
                input: count(i.input_tokens),
                output: count(i.output_tokens),
                cache_write: count(i.cache_creation_input_tokens),
                cache_read: count(i.cache_read_input_tokens),
            }),
            _ => None,
        })
        .collect()
}

/// Holds a request's usage and reports it when dropped.
struct Meter<'a> {
    events: &'a UnboundedSender<Event>,
    usage: Vec<Usage>,
}

impl Drop for Meter<'_> {
    fn drop(&mut self) {
        for usage in self.usage.drain(..) {
            let _ = self.events.send(Event::Usage(usage));
        }
    }
}

/// The line of spec 039 that fits an SDK error.
fn failure(error: Error, key: &str) -> LlmError {
    let detail = Detail::new(&error.to_string(), &[key]);
    let (kind, message, code) = match &error {
        Error::Api(e) => (e.kind(), e.message(), e.error_code().map(|c| c.as_str())),
        Error::Event(e) => (e.kind(), e.message(), e.error_code().map(|c| c.as_str())),
        Error::Connection(_) | Error::Timeout(_) => return LlmError::Network(detail),
        _ => return LlmError::Other(detail),
    };
    let message = message.unwrap_or_default().to_lowercase();
    let spent = code.is_some_and(|c| c.ends_with("spend_limit_reached"))
        || message.contains("credit balance")
        || message.contains("usage limits");
    if spent {
        return LlmError::OutOfCredit(detail);
    }
    match kind {
        ApiErrorKind::Authentication | ApiErrorKind::PermissionDenied => {
            LlmError::KeyRefused(detail)
        }
        ApiErrorKind::PaymentRequired => LlmError::OutOfCredit(detail),
        ApiErrorKind::NotFound => LlmError::ModelUnavailable(detail),
        ApiErrorKind::ContentTooLarge => LlmError::TooLarge(detail),
        ApiErrorKind::BadRequest if message.contains("prompt is too long") => {
            LlmError::TooLarge(detail)
        }
        // Each of these has passed the SDK's retries and may work later.
        ApiErrorKind::RateLimit
        | ApiErrorKind::Overloaded
        | ApiErrorKind::ServiceUnavailable
        | ApiErrorKind::GatewayTimeout
        | ApiErrorKind::RequestTimeout => LlmError::Busy(detail),
        _ => LlmError::Other(detail),
    }
}

#[cfg(test)]
#[path = "claude_api_tests.rs"]
mod tests;

//! The Claude plan provider: the user's own, unmodified Claude Code, run in its
//! non-interactive mode with nothing but NeWT's lookups (spec 039).
//!
//! Claude Code signs in and talks to Anthropic itself. NeWT never reads or
//! passes on its sign-in. One process serves a whole chat. After a turn that
//! isn't kept, the next one starts a new process and gives it the earlier
//! messages and replies as text.

use std::io::{self, BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Stdio};
use std::sync::{Arc, Mutex, PoisonError, mpsc};
use std::thread;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use serde_json::{Value, json};
use tempfile::TempDir;
use tokio::sync::mpsc::{UnboundedReceiver, unbounded_channel};
use tokio::sync::oneshot;

use crate::{
    CUT_OFF_PLACEHOLDER, ChatSettings, Detail, Event, LlmError, Media, Part, Provider, Session,
    ToolRunner, TurnEnd, TurnFuture, UnboundedSender,
};

#[cfg(test)]
mod by_hand;
mod find;
mod server;
mod stream;
#[cfg(all(test, unix))]
mod testing;
#[cfg(all(test, unix))]
mod tests;

use find::SignIn;
pub use find::{Found, check};
use server::LookupServer;
use stream::Step;

/// How much of what Claude Code prints to its error output is kept.
const ERRORS_KEPT: usize = 2000;

/// Reaches Claude through the Claude Code at `program`, as found by [`check`].
pub struct ClaudeCodeProvider {
    program: PathBuf,
}

impl ClaudeCodeProvider {
    pub fn new(program: PathBuf) -> Self {
        ClaudeCodeProvider { program }
    }
}

impl Provider for ClaudeCodeProvider {
    fn start(&self, settings: ChatSettings) -> Box<dyn Session> {
        Box::new(ClaudeCodeSession {
            program: self.program.clone(),
            settings,
            history: Vec::new(),
            process: None,
        })
    }
}

/// A kept turn: what the user sent and what came back.
struct Exchange {
    message: Vec<Part>,
    reply: String,
}

struct ClaudeCodeSession {
    program: PathBuf,
    settings: ChatSettings,
    history: Vec<Exchange>,
    /// Holds exactly the kept turns, or nothing.
    process: Option<Process>,
}

impl Session for ClaudeCodeSession {
    fn turn<'a>(
        &'a mut self,
        message: Vec<Part>,
        tools: Arc<dyn ToolRunner>,
        events: UnboundedSender<Event>,
    ) -> TurnFuture<'a> {
        Box::pin(self.run(message, tools, events))
    }
}

impl ClaudeCodeSession {
    /// The process is owned by this future while a turn runs, so that dropping
    /// the future or failing kills it. It goes back only after a kept turn.
    async fn run(
        &mut self,
        message: Vec<Part>,
        tools: Arc<dyn ToolRunner>,
        events: UnboundedSender<Event>,
    ) -> Result<TurnEnd, LlmError> {
        let running = self.process.take().and_then(Process::still_running);
        let (mut process, earlier) = match running {
            Some(process) => (process, &[][..]),
            None => {
                let process = start(self.program.clone(), self.settings.clone()).await?;
                (process, self.history.as_slice())
            }
        };

        let too_many = process.output_sender.clone();
        process.server.begin_turn(
            tools,
            events.clone(),
            Box::new(move || {
                let _ = too_many.send(Output::TooMany);
            }),
        );
        // A failed write shows up as the end of the output.
        let _ = process.input.send(user_line(earlier, &message));

        let mut turn = stream::Turn::default();
        let end = loop {
            let step = match process.output.recv().await {
                Some(Output::Line(line)) => turn.read(&line, process.server.token()),
                Some(Output::TooMany) => Step::End(Ok(TurnEnd::TooManyLookups)),
                Some(Output::End) | None => Step::End(Err(process.why_it_ended())),
            };
            match step {
                Step::None => {}
                Step::Limited => process.server.set_limited(),
                Step::Text(text) => {
                    let _ = events.send(Event::Text(text));
                }
                Step::End(end) => break end,
            }
        };
        process.server.end_turn();

        let end = end?;
        if end.is_kept() {
            let mut reply = turn.text;
            if reply.is_empty() && end == TurnEnd::CutOff {
                reply = CUT_OFF_PLACEHOLDER.to_string();
            }
            self.history.push(Exchange { message, reply });
            // After a cut off reply Claude Code holds its own error text, so
            // the next turn starts afresh.
            if end == TurnEnd::Done {
                self.process = Some(process);
            }
        }
        Ok(end)
    }
}

/// What the running process, or the lookup server, reports.
enum Output {
    Line(String),
    /// Claude Code closed its output.
    End,
    TooMany,
}

/// A running Claude Code. Dropping it kills it.
struct Process {
    child: Child,
    /// Lines for its input, written by a thread so that a large one can't
    /// block.
    input: mpsc::Sender<String>,
    output: UnboundedReceiver<Output>,
    output_sender: tokio::sync::mpsc::UnboundedSender<Output>,
    errors: Arc<Mutex<String>>,
    errors_read: Option<thread::JoinHandle<()>>,
    server: LookupServer,
    /// Its empty working folder, removed after it is killed.
    _folder: TempDir,
}

impl Drop for Process {
    fn drop(&mut self) {
        find::kill(&mut self.child);
    }
}

impl Process {
    /// The process, if it can take another turn.
    fn still_running(mut self) -> Option<Process> {
        if !matches!(self.child.try_wait(), Ok(None)) {
            return None;
        }
        // Drops anything printed after the last turn's result.
        while let Ok(output) = self.output.try_recv() {
            if matches!(output, Output::End) {
                return None;
            }
        }
        Some(self)
    }

    fn why_it_ended(&mut self) -> LlmError {
        find::kill(&mut self.child);
        if let Some(reader) = self.errors_read.take() {
            // Something it started could hold the pipe open, so don't wait
            // long.
            for _ in 0..50 {
                if reader.is_finished() {
                    break;
                }
                thread::sleep(std::time::Duration::from_millis(10));
            }
        }
        let errors = self.errors.lock().unwrap_or_else(PoisonError::into_inner);
        let detail = Detail::new(&errors, &[self.server.token()]);
        if errors.contains("unknown option") {
            LlmError::ClaudeTooOld(detail)
        } else {
            LlmError::Other(detail)
        }
    }
}

/// Checks the sign-in and starts Claude Code, off the caller's thread. If the
/// turn is dropped meanwhile, the new process is dropped too.
async fn start(program: PathBuf, settings: ChatSettings) -> Result<Process, LlmError> {
    let (send, receive) = oneshot::channel();
    thread::spawn(move || {
        let _ = send.send(start_blocking(&program, settings));
    });
    receive
        .await
        .unwrap_or_else(|_| Err(LlmError::Other(Detail::default())))
}

fn start_blocking(program: &Path, settings: ChatSettings) -> Result<Process, LlmError> {
    if !program.is_file() {
        let why = format!("no file at {}", program.display());
        return Err(LlmError::ClaudeNotFound(Detail::new(&why, &[])));
    }
    // Asked again before anything is sent, so that a sign-in that changed to a
    // key never turns into API billing.
    match find::sign_in(program) {
        SignIn::Plan => {}
        SignIn::NoPlan => return Err(LlmError::ClaudeSignedOut(Detail::default())),
        SignIn::NotUnderstood => return Err(LlmError::ClaudeTooOld(Detail::default())),
        SignIn::NoAnswer => {
            let why = "Claude Code didn't answer when asked about its sign-in";
            return Err(LlmError::Other(Detail::new(why, &[])));
        }
    }
    spawn(program, settings).map_err(|e| LlmError::Other(Detail::new(&e.to_string(), &[])))
}

fn spawn(program: &Path, settings: ChatSettings) -> io::Result<Process> {
    let server = LookupServer::start(settings.tools)?;
    let folder = tempfile::Builder::new().prefix("newt-chat-").tempdir()?;
    // The token is read from the environment, so it isn't on the command line.
    let mcp = json!({ "mcpServers": { "newt": {
        "type": "http",
        "url": server.url,
        "headers": { "Authorization": "Bearer ${NEWT_MCP_TOKEN}" },
    } } });

    let mut command = find::command(program);
    command
        .args(["-p", "--input-format", "stream-json"])
        .args(["--output-format", "stream-json", "--verbose"])
        .arg("--include-partial-messages")
        .args(["--tools", ""])
        .arg("--strict-mcp-config")
        .args(["--mcp-config", &mcp.to_string()])
        .args(["--setting-sources", ""])
        .args(["--disable-slash-commands", "--no-chrome"])
        .args(["--allowedTools", "mcp__newt"])
        .args(["--permission-mode", "dontAsk"])
        .args(["--system-prompt", &settings.instructions])
        .arg("--no-session-persistence")
        .args(["--model", &settings.model])
        .args(["--effort", "medium"])
        .env("NEWT_MCP_TOKEN", server.token())
        .current_dir(folder.path())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = find::spawn(&mut command)?;
    let pipes = (child.stdin.take(), child.stdout.take(), child.stderr.take());
    let (Some(mut stdin), Some(stdout), Some(mut stderr)) = pipes else {
        let _ = child.kill();
        return Err(io::Error::other("no pipe to Claude Code"));
    };

    let (input, lines) = mpsc::channel::<String>();
    thread::spawn(move || {
        for line in lines {
            if writeln!(stdin, "{line}")
                .and_then(|()| stdin.flush())
                .is_err()
            {
                break;
            }
        }
    });
    let (output_sender, output) = unbounded_channel();
    let reader = output_sender.clone();
    thread::spawn(move || {
        for line in BufReader::new(stdout).lines() {
            let Ok(line) = line else { break };
            if reader.send(Output::Line(line)).is_err() {
                return;
            }
        }
        let _ = reader.send(Output::End);
    });
    let errors = Arc::new(Mutex::new(String::new()));
    let kept = errors.clone();
    let errors_read = thread::spawn(move || {
        let mut chunk = [0u8; 1024];
        while let Ok(read @ 1..) = stderr.read(&mut chunk) {
            let mut kept = kept.lock().unwrap_or_else(PoisonError::into_inner);
            kept.push_str(&String::from_utf8_lossy(&chunk[..read]));
            let extra = kept.len().saturating_sub(ERRORS_KEPT);
            if extra > 0 {
                let cut = (extra..kept.len()).find(|&i| kept.is_char_boundary(i));
                let cut = cut.unwrap_or(kept.len());
                kept.drain(..cut);
            }
        }
    });

    Ok(Process {
        child,
        input,
        output,
        output_sender,
        errors,
        errors_read: Some(errors_read),
        server,
        _folder: folder,
    })
}

/// Stops Claude Code treating anything in a message as a command: "/name" at
/// the start runs one of its own, and "@path" attaches a file of the computer.
/// A zero-width space, which the model reads past, prevents both.
fn defuse(text: &str) -> String {
    let text = text.replace('@', "@\u{200B}");
    if text.trim_start().starts_with('/') {
        format!("\u{200B}{text}")
    } else {
        text
    }
}

fn text_block(text: &str) -> Value {
    json!({ "type": "text", "text": defuse(text) })
}

fn blocks(part: &Part, content: &mut Vec<Value>) {
    match part {
        Part::Text(text) => content.push(text_block(text)),
        Part::File { name, media, bytes } => {
            let (kind, media_type) = match media {
                Media::Pdf => ("document", "application/pdf"),
                Media::Png => ("image", "image/png"),
                Media::Jpeg => ("image", "image/jpeg"),
                Media::Text => {
                    let text = String::from_utf8_lossy(bytes);
                    content.push(text_block(&format!("Attached file {name}:\n{text}")));
                    return;
                }
            };
            content.push(text_block(&format!("Attached file {name}:")));
            content.push(json!({ "type": kind, "source": {
                "type": "base64",
                "media_type": media_type,
                "data": STANDARD.encode(bytes),
            } }));
        }
    }
}

/// One line of input. `earlier` is the chat so far, for a process that hasn't
/// seen it.
fn user_line(earlier: &[Exchange], message: &[Part]) -> String {
    let mut content = Vec::new();
    if !earlier.is_empty() {
        content.push(text_block(
            "The chat so far, for context. Don't answer these messages again.",
        ));
        for exchange in earlier {
            content.push(text_block("Earlier, the user wrote:"));
            for part in &exchange.message {
                blocks(part, &mut content);
            }
            content.push(text_block(&format!("You replied:\n{}", exchange.reply)));
        }
        content.push(text_block("The user's new message:"));
    }
    for part in message {
        blocks(part, &mut content);
    }
    json!({ "type": "user", "message": { "role": "user", "content": content } }).to_string()
}

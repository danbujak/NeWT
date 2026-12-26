//! The lookups, offered to Claude Code as an MCP server on 127.0.0.1. Only a
//! request with the token made for this chat is answered.

use std::io::{self, Read};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::Duration;

use serde_json::{Value, json};
use tiny_http::{Header, Method, Request, Response, Server};

use crate::{Event, Tool, ToolCall, ToolRunner, UnboundedSender};

/// The most lookups one turn may make.
pub(super) const MAX_CALLS: usize = 30;
/// The longest answer passed on. Claude Code writes a longer one to a file
/// instead of giving it to the model.
const ANSWER_LIMIT: usize = 400_000;
/// The largest request read.
const BODY_LIMIT: u64 = 8 * 1024 * 1024;
/// How long a lookup waits for the check of Claude Code's first line.
const CHECK_WAIT: Duration = Duration::from_secs(30);

struct Turn {
    tools: Arc<dyn ToolRunner>,
    events: UnboundedSender<Event>,
    calls: usize,
    too_many: Box<dyn Fn() + Send>,
}

struct State {
    /// Whether Claude Code has shown that it is limited to NeWT's lookups.
    limited: bool,
    turn: Option<Turn>,
}

struct Shared {
    token: String,
    tools: Vec<Tool>,
    state: Mutex<State>,
    changed: Condvar,
}

impl Shared {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

pub(super) struct LookupServer {
    server: Arc<Server>,
    shared: Arc<Shared>,
    pub(super) url: String,
}

impl LookupServer {
    pub(super) fn start(tools: Vec<Tool>) -> io::Result<LookupServer> {
        let server = Server::http("127.0.0.1:0").map_err(io::Error::other)?;
        let server = Arc::new(server);
        let port = server
            .server_addr()
            .to_ip()
            .ok_or_else(|| io::Error::other("no port"))?
            .port();
        let mut bytes = [0u8; 32];
        getrandom::fill(&mut bytes).map_err(|e| io::Error::other(e.to_string()))?;
        let shared = Arc::new(Shared {
            token: bytes.iter().map(|b| format!("{b:02x}")).collect(),
            tools,
            state: Mutex::new(State {
                limited: false,
                turn: None,
            }),
            changed: Condvar::new(),
        });
        let (accepting, handling) = (server.clone(), shared.clone());
        thread::spawn(move || {
            for request in accepting.incoming_requests() {
                let shared = handling.clone();
                thread::spawn(move || handle(&shared, request));
            }
        });
        Ok(LookupServer {
            server,
            shared,
            url: format!("http://127.0.0.1:{port}/mcp"),
        })
    }

    pub(super) fn token(&self) -> &str {
        &self.shared.token
    }

    /// Lookups go to `tools` until [`end_turn`](Self::end_turn). `too_many` is
    /// called when the model asks for more than [`MAX_CALLS`].
    pub(super) fn begin_turn(
        &self,
        tools: Arc<dyn ToolRunner>,
        events: UnboundedSender<Event>,
        too_many: Box<dyn Fn() + Send>,
    ) {
        self.shared.state().turn = Some(Turn {
            tools,
            events,
            calls: 0,
            too_many,
        });
    }

    /// Lets lookups run.
    pub(super) fn set_limited(&self) {
        self.shared.state().limited = true;
        self.shared.changed.notify_all();
    }

    /// Drops the turn's tools and event sender.
    pub(super) fn end_turn(&self) {
        self.shared.state().turn = None;
        self.shared.changed.notify_all();
    }
}

impl Drop for LookupServer {
    fn drop(&mut self) {
        self.end_turn();
        self.server.unblock();
    }
}

fn header<'a>(request: &'a Request, name: &'static str) -> Option<&'a str> {
    request
        .headers()
        .iter()
        .find(|h| h.field.equiv(name))
        .map(|h| h.value.as_str())
}

fn handle(shared: &Shared, mut request: Request) {
    let allowed = header(&request, "Authorization")
        .and_then(|value| value.strip_prefix("Bearer "))
        .is_some_and(|token| token == shared.token);
    // A web page open in a browser sends an Origin; Claude Code doesn't.
    if !allowed || header(&request, "Origin").is_some() {
        let _ = request.respond(Response::empty(401));
        return;
    }
    if *request.method() != Method::Post {
        let _ = request.respond(Response::empty(405));
        return;
    }
    let mut body = Vec::new();
    let read = request.as_reader().take(BODY_LIMIT).read_to_end(&mut body);
    let message = read
        .ok()
        .and_then(|_| serde_json::from_slice::<Value>(&body).ok());
    let Some(message) = message else {
        let _ = request.respond(Response::empty(400));
        return;
    };
    // A notification has no id and gets no reply.
    let Some(id) = message.get("id") else {
        let _ = request.respond(Response::empty(202));
        return;
    };
    let mut reply = match answer(shared, &message) {
        Ok(result) => json!({ "result": result }),
        Err((code, text)) => json!({ "error": { "code": code, "message": text } }),
    };
    reply["jsonrpc"] = json!("2.0");
    reply["id"] = id.clone();
    let mut response = Response::from_string(reply.to_string());
    if let Ok(json_type) = Header::from_bytes("Content-Type", "application/json") {
        response.add_header(json_type);
    }
    let _ = request.respond(response);
}

fn answer(shared: &Shared, message: &Value) -> Result<Value, (i64, &'static str)> {
    let params = &message["params"];
    match message["method"].as_str() {
        Some("initialize") => Ok(json!({
            "protocolVersion": params["protocolVersion"],
            "capabilities": { "tools": {} },
            "serverInfo": { "name": "newt", "version": env!("CARGO_PKG_VERSION") },
        })),
        Some("ping") => Ok(json!({})),
        Some("tools/list") => {
            let tools: Vec<Value> = shared
                .tools
                .iter()
                .map(|tool| {
                    json!({
                        "name": tool.name,
                        "description": tool.description,
                        "inputSchema": tool.input_schema,
                        // Keeps a long answer in the conversation instead of
                        // in a file the model couldn't open.
                        "_meta": { "anthropic/maxResultSizeChars": 500_000 },
                    })
                })
                .collect();
            Ok(json!({ "tools": tools }))
        }
        Some("tools/call") => {
            let name = params["name"].as_str().ok_or((-32602, "no tool name"))?;
            Ok(call(shared, name, params["arguments"].clone()))
        }
        _ => Err((-32601, "method not found")),
    }
}

/// Takes out the zero-width spaces put into messages (see `defuse`), which the
/// model may copy into a name it gives back.
fn without_marks(input: Value) -> Value {
    match input {
        Value::String(text) => Value::String(text.replace('\u{200B}', "")),
        Value::Array(list) => list.into_iter().map(without_marks).collect(),
        Value::Object(map) => Value::Object(
            map.into_iter()
                .map(|(name, value)| (name, without_marks(value)))
                .collect(),
        ),
        other => other,
    }
}

fn result(content: &str, is_error: bool) -> Value {
    json!({ "content": [{ "type": "text", "text": content }], "isError": is_error })
}

fn call(shared: &Shared, name: &str, input: Value) -> Value {
    let tools = {
        let state = shared.state();
        let (mut state, _) = shared
            .changed
            .wait_timeout_while(state, CHECK_WAIT, |state| {
                !state.limited && state.turn.is_some()
            })
            .unwrap_or_else(PoisonError::into_inner);
        let limited = state.limited;
        let Some(turn) = state.turn.as_mut().filter(|_| limited) else {
            return result("No lookups are available now.", true);
        };
        turn.calls += 1;
        if turn.calls > MAX_CALLS {
            (turn.too_many)();
            return result("Too many lookups.", true);
        }
        let _ = turn.events.send(Event::Looking(name.to_string()));
        turn.tools.clone()
    };
    let answer = tools.run(&ToolCall {
        name: name.to_string(),
        input: without_marks(input),
    });
    if answer.content.len() > ANSWER_LIMIT {
        return result("This answer is too large. Ask for less at once.", true);
    }
    result(&answer.content, answer.is_error)
}

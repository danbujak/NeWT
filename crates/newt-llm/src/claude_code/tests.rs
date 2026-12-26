//! Whole turns against a stand-in for Claude Code: a script that records how it
//! was started and what it was sent, calls the lookup server with `curl`, and
//! prints lines shaped like Claude Code's.

use std::fs;
use std::path::Path;
use std::time::Duration;

use serde_json::{Value, json};

use super::testing::script;
use super::*;
use crate::{Tool, ToolAnswer, ToolCall, UnboundedReceiver};

const PLAN: &str = r#"{"loggedIn":true,"authMethod":"claude.ai","apiProvider":"firstParty"}"#;

/// The stand-in. What it does on a message depends on a word in it: `LOOK`
/// makes one lookup, `LOTS` more than are allowed, `HANG` never ends, `DIE`
/// exits, `CUT` hits the length limit and `OTHER` offers another tool.
const CLAUDE: &str = r#"
here=$(dirname "$0")
case "$*" in
*"auth status"*) cat "$here/status"; exit 0;;
esac
echo "$$" >> "$here/started"
env > "$here/env"
pwd > "$here/cwd"
: > "$here/args"
for a in "$@"; do printf '%s\n' "$a" >> "$here/args"; done
while [ $# -gt 1 ]; do
    if [ "$1" = --mcp-config ]; then url=$(printf '%s' "$2" | sed 's/.*"url":"\([^"]*\)".*/\1/'); fi
    shift
done
printf '%s' "$url" > "$here/url"
rpc() {
    curl -s --noproxy '*' -H "Authorization: Bearer $NEWT_MCP_TOKEN" -d "$1" "$url" >> "$here/answers"
    echo >> "$here/answers"
}
say() {
    printf '%s\n' '{"type":"stream_event","event":{"type":"content_block_start","content_block":{"type":"text"}}}'
    printf '%s\n' "{\"type\":\"stream_event\",\"event\":{\"type\":\"content_block_delta\",\"delta\":{\"type\":\"text_delta\",\"text\":\"$1\"}}}"
}
# The end of one message and the start of the next, as around a lookup.
between() {
    printf '%s\n' '{"type":"stream_event","event":{"type":"message_delta","delta":{"stop_reason":"tool_use"}}}' '{"type":"stream_event","event":{"type":"message_stop"}}' '{"type":"stream_event","event":{"type":"message_start","message":{"id":"m2"}}}'
}
look() {
    rpc '{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"net_worth","arguments":{"date":"2026-01-31"}}}'
}
done_line() {
    printf '%s\n' '{"type":"result","subtype":"success","is_error":false,"stop_reason":"end_turn"}'
}
while IFS= read -r line; do
    printf '%s\n' "$line" >> "$here/input"
    tools='["mcp__newt__net_worth"]'
    case "$line" in *OTHER*) tools='["Bash"]';; esac
    printf '%s\n' "{\"type\":\"system\",\"subtype\":\"init\",\"tools\":$tools,\"mcp_servers\":[{\"name\":\"newt\",\"status\":\"connected\"}],\"apiKeySource\":\"none\"}"
    last=${line##*The user\'s new message:}
    case "$last" in
    *HANG*) say partial; exec sleep 60;;
    *DIE*) echo "boom $NEWT_MCP_TOKEN" >&2; exit 2;;
    *LOTS*) i=0; while [ $i -le 30 ]; do look; i=$((i+1)); done; exec sleep 60;;
    *LOOK*) say "Looking."; look; between; say "Found."; printf '%s\n' '{"type":"stream_event","event":{"type":"message_stop"}}'; done_line;;
    *CUT*) say "Half"; printf '%s\n' '{"type":"assistant","error":"max_output_tokens"}' '{"type":"result","is_error":true}';;
    *) say "Hello."; done_line;;
    esac
done
"#;

struct Lookups;

impl ToolRunner for Lookups {
    fn run(&self, call: &ToolCall) -> ToolAnswer {
        ToolAnswer {
            content: format!("{} on {}", call.name, call.input["date"]),
            is_error: false,
        }
    }
}

struct StandIn {
    dir: TempDir,
}

impl StandIn {
    fn new() -> StandIn {
        let dir = tempfile::tempdir().unwrap();
        script(dir.path(), "claude", CLAUDE);
        fs::write(dir.path().join("status"), PLAN).unwrap();
        StandIn { dir }
    }

    fn path(&self) -> &Path {
        self.dir.path()
    }

    fn read(&self, name: &str) -> String {
        fs::read_to_string(self.path().join(name)).unwrap_or_default()
    }

    fn session(&self) -> Box<dyn Session> {
        ClaudeCodeProvider::new(self.path().join("claude")).start(ChatSettings {
            model: "claude-opus-5-6".into(),
            instructions: "Answer from lookups.".into(),
            tools: vec![Tool {
                name: "net_worth".into(),
                description: "Net worth on a date".into(),
                input_schema: json!({"type": "object"}),
            }],
        })
    }

    /// The text of each message the stand-in was sent.
    fn sent(&self) -> Vec<String> {
        self.read("input")
            .lines()
            .map(|line| {
                let line: Value = serde_json::from_str(line).unwrap();
                let blocks = line["message"]["content"].as_array().unwrap().clone();
                let texts: Vec<&str> = blocks.iter().filter_map(|b| b["text"].as_str()).collect();
                texts.join("\n")
            })
            .collect()
    }

    fn times_started(&self) -> usize {
        self.read("started").lines().count()
    }
}

async fn turn(
    session: &mut dyn Session,
    text: &str,
) -> (Result<TurnEnd, LlmError>, String, Vec<String>) {
    let (send, mut receive) = crate::unbounded_channel();
    let message = vec![Part::Text(text.into())];
    let end = tokio::time::timeout(
        Duration::from_secs(20),
        session.turn(message, Arc::new(Lookups), send),
    )
    .await
    .expect("the turn hung");
    let (reply, looked) = drain(&mut receive);
    (end, reply, looked)
}

fn drain(events: &mut UnboundedReceiver<Event>) -> (String, Vec<String>) {
    let (mut reply, mut looked) = (String::new(), Vec::new());
    while let Ok(event) = events.try_recv() {
        match event {
            Event::Text(text) => reply.push_str(&text),
            Event::Looking(name) => looked.push(name),
            Event::Usage(_) => panic!("a plan reports no usage"),
        }
    }
    assert!(events.is_closed(), "a sender outlived the turn");
    (reply, looked)
}

#[tokio::test]
async fn a_chat_is_one_limited_process() {
    let claude = StandIn::new();
    let mut session = claude.session();
    let (end, reply, _) = turn(session.as_mut(), "Hi").await;
    assert_eq!((end, reply.as_str()), (Ok(TurnEnd::Done), "Hello."));
    let (end, reply, looked) = turn(session.as_mut(), "LOOK").await;
    assert_eq!(end, Ok(TurnEnd::Done));
    assert_eq!(reply, "Looking.\n\nFound.");
    assert_eq!(looked, ["net_worth"]);
    assert_eq!(claude.times_started(), 1);
    assert_eq!(claude.sent(), ["Hi", "LOOK"]);
    assert!(
        claude
            .read("answers")
            .contains(r#"net_worth on \"2026-01-31\""#)
    );

    let args = claude.read("args");
    let args: Vec<&str> = args.lines().collect();
    let after = |flag: &str| args[args.iter().position(|a| *a == flag).unwrap() + 1];
    assert_eq!(after("--tools"), "");
    assert_eq!(after("--setting-sources"), "");
    assert_eq!(after("--allowedTools"), "mcp__newt");
    assert_eq!(after("--permission-mode"), "dontAsk");
    assert_eq!(after("--system-prompt"), "Answer from lookups.");
    assert_eq!(after("--model"), "claude-opus-5-6");
    for flag in [
        "--strict-mcp-config",
        "--disable-slash-commands",
        "--no-chrome",
        "--no-session-persistence",
    ] {
        assert!(args.contains(&flag), "{flag}");
    }
    let env = claude.read("env");
    let token = env
        .lines()
        .find_map(|l| l.strip_prefix("NEWT_MCP_TOKEN="))
        .unwrap();
    assert_eq!(token.len(), 64);
    assert!(!args.iter().any(|a| a.contains(token)));
    // Cargo gives tests variables of its own: none of them is passed on.
    assert!(!env.contains("CARGO_"));
    let cwd = claude.read("cwd");
    assert_eq!(fs::read_dir(cwd.trim()).unwrap().count(), 0);

    // New chat kills the process and removes its folder.
    drop(session);
    assert!(!Path::new(cwd.trim()).exists());
}

#[tokio::test]
async fn a_new_process_is_given_the_kept_turns() {
    let claude = StandIn::new();
    let mut session = claude.session();
    turn(session.as_mut(), "First").await.0.unwrap();
    let error = turn(session.as_mut(), "DIE").await.0.unwrap_err();
    assert_eq!(error.to_string(), "Something went wrong with the chat.");
    assert_eq!(error.detail(), Some("boom [removed]\n"));
    let (end, _, _) = turn(session.as_mut(), "Second").await;
    assert_eq!(end, Ok(TurnEnd::Done));
    assert_eq!(claude.times_started(), 2);
    let last = claude.sent().pop().unwrap();
    assert!(last.contains("Earlier, the user wrote:\nFirst\nYou replied:\nHello."));
    assert!(last.ends_with("The user's new message:\nSecond"));
    assert!(!last.contains("DIE"));
}

#[tokio::test]
async fn a_cut_off_reply_is_kept() {
    let claude = StandIn::new();
    let mut session = claude.session();
    let (end, reply, _) = turn(session.as_mut(), "CUT").await;
    assert_eq!((end, reply.as_str()), (Ok(TurnEnd::CutOff), "Half"));
    turn(session.as_mut(), "Next").await.0.unwrap();
    assert_eq!(claude.times_started(), 2);
    assert!(claude.sent().pop().unwrap().contains("You replied:\nHalf"));
}

#[tokio::test]
async fn too_many_lookups_end_the_turn() {
    let claude = StandIn::new();
    let mut session = claude.session();
    let (end, _, looked) = turn(session.as_mut(), "LOTS").await;
    assert_eq!(end, Ok(TurnEnd::TooManyLookups));
    assert_eq!(looked.len(), 30);
    turn(session.as_mut(), "Next").await.0.unwrap();
    assert!(!claude.sent().pop().unwrap().contains("LOTS"));
}

#[tokio::test]
async fn another_tool_stops_claude_code() {
    let claude = StandIn::new();
    let mut session = claude.session();
    let error = turn(session.as_mut(), "OTHER").await.0.unwrap_err();
    assert!(matches!(error, LlmError::ClaudeNotLimited(_)));
    turn(session.as_mut(), "Next").await.0.unwrap();
    assert_eq!(claude.times_started(), 2);
}

#[tokio::test]
async fn nothing_is_sent_without_a_plan_sign_in() {
    let claude = StandIn::new();
    fs::write(
        claude.path().join("status"),
        r#"{"loggedIn":true,"authMethod":"api_key"}"#,
    )
    .unwrap();
    let error = turn(claude.session().as_mut(), "Hi").await.0.unwrap_err();
    assert!(matches!(error, LlmError::ClaudeSignedOut(_)));
    assert_eq!(claude.times_started(), 0);

    let gone = ClaudeCodeProvider::new(claude.path().join("gone"));
    let settings = ChatSettings {
        model: String::new(),
        instructions: String::new(),
        tools: Vec::new(),
    };
    let error = turn(gone.start(settings).as_mut(), "Hi")
        .await
        .0
        .unwrap_err();
    assert!(matches!(error, LlmError::ClaudeNotFound(_)));
}

#[tokio::test]
async fn stop_kills_the_process_and_forgets_the_turn() {
    let claude = StandIn::new();
    let mut session = claude.session();
    let (send, mut receive) = crate::unbounded_channel();
    let message = vec![Part::Text("HANG".into())];
    {
        let turn = session.turn(message, Arc::new(Lookups), send);
        let first = async {
            assert_eq!(receive.recv().await, Some(Event::Text("partial".into())));
        };
        tokio::select! {
            _ = turn => panic!("the turn ended"),
            () = first => {}
        }
    }
    assert!(receive.try_recv().is_err() && receive.is_closed());
    let pid = claude.read("started");
    let alive = std::process::Command::new("kill")
        .args(["-0", pid.trim()])
        .stderr(Stdio::null())
        .status()
        .unwrap();
    assert!(!alive.success(), "Claude Code is still running");
    turn(session.as_mut(), "Next").await.0.unwrap();
    assert!(!claude.sent().pop().unwrap().contains("HANG"));
}

#[tokio::test]
async fn files_and_text_that_looks_like_a_command_are_sent_safely() {
    let line = user_line(
        &[],
        &[
            Part::Text("/help see @/etc/hosts".into()),
            Part::File {
                name: "made-up.pdf".into(),
                media: Media::Pdf,
                bytes: b"%PDF".to_vec(),
            },
            Part::File {
                name: "made-up.csv".into(),
                media: Media::Text,
                bytes: b"@~/secret,1".to_vec(),
            },
        ],
    );
    let line: Value = serde_json::from_str(&line).unwrap();
    let content = line["message"]["content"].as_array().unwrap();
    assert_eq!(content[0]["text"], "\u{200B}/help see @\u{200B}/etc/hosts");
    assert_eq!(content[2]["type"], "document");
    assert_eq!(content[2]["source"]["data"], "JVBERg==");
    assert_eq!(
        content[3]["text"],
        "Attached file made-up.csv:\n@\u{200B}~/secret,1"
    );
}

/// The HTTP status and body of one request to the lookup server.
fn post(url: &str, headers: &[String], method: &str, body: &str) -> (u16, String) {
    let mut command = std::process::Command::new("curl");
    command.args(["-s", "--noproxy", "*", "-X", method, "-w", "\n%{http_code}"]);
    for header in headers {
        command.args(["-H", header]);
    }
    let out = command.args(["-d", body, url]).output().unwrap();
    let out = String::from_utf8(out.stdout).unwrap();
    let (body, status) = out.rsplit_once('\n').unwrap();
    (status.parse().unwrap(), body.to_string())
}

#[test]
fn the_lookup_server_answers_only_the_token() {
    let tool = Tool {
        name: "net_worth".into(),
        description: "Net worth".into(),
        input_schema: json!({"type": "object"}),
    };
    let server = LookupServer::start(vec![tool]).unwrap();
    let auth = vec![format!("Authorization: Bearer {}", server.token())];
    let list = r#"{"jsonrpc":"2.0","id":7,"method":"tools/list"}"#;
    assert_eq!(post(&server.url, &[], "POST", list).0, 401);
    let wrong = vec!["Authorization: Bearer nope".to_string()];
    assert_eq!(post(&server.url, &wrong, "POST", list).0, 401);
    let mut from_a_page = auth.clone();
    from_a_page.push("Origin: http://example.invalid".into());
    assert_eq!(post(&server.url, &from_a_page, "POST", list).0, 401);
    assert_eq!(post(&server.url, &auth, "GET", "").0, 405);

    let (status, body) = post(&server.url, &auth, "POST", list);
    let body: Value = serde_json::from_str(&body).unwrap();
    assert_eq!((status, &body["id"]), (200, &json!(7)));
    assert_eq!(body["result"]["tools"][0]["name"], "net_worth");

    let other = r#"{"jsonrpc":"2.0","id":"a","method":"server/discover"}"#;
    let (_, body) = post(&server.url, &auth, "POST", other);
    let body: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(body["error"]["code"], -32601);
    let note = r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#;
    assert_eq!(post(&server.url, &auth, "POST", note).0, 202);

    // Outside a turn there is nothing to look up.
    let call = r#"{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"net_worth"}}"#;
    let (_, body) = post(&server.url, &auth, "POST", call);
    let body: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(body["result"]["isError"], true);
}

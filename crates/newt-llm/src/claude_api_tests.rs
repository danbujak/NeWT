//! The API key provider against the SDK's mock HTTP client. Nothing here uses
//! the network or a real key.

use std::sync::Mutex;

use anthropic::transport::mock::MockHttpClient;
use anthropic::transport::{Body, TransportError};
use serde_json::{Value, json};

use super::*;
use crate::{Tool, UnboundedReceiver, unbounded_channel};

const KEY: &str = "sk-ant-test-invented";
const OPUS: &str = "claude-opus-5-6";
const HAIKU: &str = "claude-haiku-5-5";

type Events = Vec<(&'static str, Value)>;

fn api(mock: &MockHttpClient) -> ClaudeApi {
    let client = Client::builder()
        .api_key(KEY)
        .http_client(mock.clone())
        .max_retries(0)
        .build()
        .unwrap();
    ClaudeApi {
        client,
        key: KEY.to_string(),
    }
}

fn settings(model: &str) -> ChatSettings {
    ChatSettings {
        model: model.to_string(),
        instructions: "Answer briefly.".to_string(),
        tools: vec![Tool {
            name: "net_worth".to_string(),
            description: "Net worth on a date.".to_string(),
            input_schema: json!({"type": "object", "properties": {"date": {"type": "string"}}}),
        }],
    }
}

fn text(words: &str) -> Value {
    json!({"type": "text", "text": words})
}

fn tool_use(id: &str, date: &str) -> Value {
    json!({"type": "tool_use", "id": id, "name": "net_worth", "input": {"date": date}})
}

fn thinking() -> Value {
    json!({"type": "thinking", "thinking": "", "signature": "sig"})
}

/// The stream of one reply: each block starts whole, apart from text and tool
/// inputs, which arrive as deltas as the API sends them.
fn stream(model: &str, blocks: &[Value], stop: &str, iterations: Option<Value>) -> Events {
    let mut events = vec![(
        "message_start",
        json!({"type": "message_start", "message": {
            "id": "msg_1", "type": "message", "role": "assistant", "model": model,
            "content": [], "stop_reason": null, "stop_sequence": null,
            "usage": {"input_tokens": 100, "output_tokens": 1,
                      "cache_creation_input_tokens": 20, "cache_read_input_tokens": 30},
        }}),
    )];
    for (index, block) in blocks.iter().enumerate() {
        let mut start = block.clone();
        let delta = match block["type"].as_str().unwrap() {
            "text" => {
                start["text"] = json!("");
                Some(json!({"type": "text_delta", "text": block["text"]}))
            }
            "tool_use" => {
                start["input"] = json!({});
                Some(json!({"type": "input_json_delta",
                            "partial_json": block["input"].to_string()}))
            }
            _ => None,
        };
        events.push((
            "content_block_start",
            json!({"type": "content_block_start", "index": index, "content_block": start}),
        ));
        if let Some(delta) = delta {
            events.push((
                "content_block_delta",
                json!({"type": "content_block_delta", "index": index, "delta": delta}),
            ));
        }
        events.push((
            "content_block_stop",
            json!({"type": "content_block_stop", "index": index}),
        ));
    }
    let mut usage = json!({"output_tokens": 7});
    if let Some(iterations) = iterations {
        usage["iterations"] = iterations;
    }
    events.push((
        "message_delta",
        json!({"type": "message_delta",
               "delta": {"stop_reason": stop, "stop_sequence": null},
               "usage": usage}),
    ));
    events.push(("message_stop", json!({"type": "message_stop"})));
    events
}

fn reply(mock: &MockHttpClient, blocks: &[Value], stop: &str) {
    mock.push_events(stream(OPUS, blocks, stop, None));
}

fn usage(model: &str) -> Usage {
    Usage {
        model: model.to_string(),
        input: 100,
        output: 7,
        cache_write: 20,
        cache_read: 30,
    }
}

/// Records the calls and answers with the date asked for.
#[derive(Default)]
struct Lookups(Mutex<Vec<ToolCall>>);

impl ToolRunner for Lookups {
    fn run(&self, call: &ToolCall) -> ToolAnswer {
        self.0.lock().unwrap().push(call.clone());
        let date = call.input["date"].as_str().unwrap_or_default();
        ToolAnswer {
            content: format!("net worth on {date}"),
            is_error: date.is_empty(),
        }
    }
}

fn drain(receiver: &mut UnboundedReceiver<Event>) -> Vec<Event> {
    std::iter::from_fn(|| receiver.try_recv().ok()).collect()
}

async fn turn(
    session: &mut dyn Session,
    words: &str,
) -> (Result<TurnEnd, LlmError>, Vec<Event>, Vec<ToolCall>) {
    let lookups = Arc::new(Lookups::default());
    let (sender, mut receiver) = unbounded_channel();
    let message = vec![Part::Text(words.to_string())];
    let end = session.turn(message, lookups.clone(), sender).await;
    let calls = lookups.0.lock().unwrap().clone();
    (end, drain(&mut receiver), calls)
}

fn said(events: &[Event]) -> String {
    events
        .iter()
        .filter_map(|e| match e {
            Event::Text(text) => Some(text.as_str()),
            _ => None,
        })
        .collect()
}

/// The roles and block types of each message of a request.
fn shape(body: &Value) -> Vec<String> {
    body["messages"]
        .as_array()
        .unwrap()
        .iter()
        .map(|message| {
            let role = message["role"].as_str().unwrap();
            let blocks = match message["content"].as_array() {
                Some(blocks) => blocks
                    .iter()
                    .map(|b| b["type"].as_str().unwrap())
                    .collect::<Vec<_>>()
                    .join("+"),
                None => "string".to_string(),
            };
            format!("{role}:{blocks}")
        })
        .collect()
}

#[tokio::test]
async fn a_request_asks_for_what_the_spec_says() {
    let mock = MockHttpClient::new();
    reply(&mock, &[text("Fine.")], "end_turn");
    let mut session = api(&mock).start(settings(OPUS));
    assert!(mock.requests().is_empty(), "starting a chat sends nothing");

    let (end, events, _) = turn(session.as_mut(), "How am I doing?").await;
    assert_eq!(end, Ok(TurnEnd::Done));
    assert_eq!(said(&events), "Fine.");
    assert_eq!(events.last(), Some(&Event::Usage(usage(OPUS))));

    let request = mock.last_request();
    let auth = format!("Bearer {KEY}");
    assert_eq!(request.header("authorization"), Some(auth.as_str()));
    assert_eq!(request.header("anthropic-beta"), Some(FALLBACK_BETA));
    assert_eq!(request.uri.host(), Some("api.anthropic.com"));
    let body = request.json();
    assert_eq!(body["model"], OPUS);
    assert_eq!(body["max_tokens"], 16_000);
    assert_eq!(body["stream"], true);
    assert_eq!(body["output_config"], json!({"effort": "medium"}));
    assert_eq!(body["cache_control"], json!({"type": "ephemeral"}));
    assert_eq!(body["fallbacks"], "default");
    assert_eq!(body["system"], "Answer briefly.");
    assert_eq!(body["tools"][0]["name"], "net_worth");
    assert_eq!(body["tools"][0]["input_schema"]["type"], "object");
    for absent in ["thinking", "temperature", "top_p", "top_k", "tool_choice"] {
        assert!(body.get(absent).is_none(), "{absent} was sent");
    }
}

#[tokio::test]
async fn haiku_gets_no_fallback() {
    let mock = MockHttpClient::new();
    reply(&mock, &[text("Fine.")], "end_turn");
    let mut session = api(&mock).start(settings(HAIKU));
    turn(session.as_mut(), "Hi").await.0.unwrap();
    let request = mock.last_request();
    assert_eq!(request.header("anthropic-beta"), None);
    assert!(request.json().get("fallbacks").is_none());
}

#[tokio::test]
async fn lookups_run_together_and_go_back_in_one_message() {
    let mock = MockHttpClient::new();
    let first = [
        thinking(),
        text("Let me look."),
        tool_use("a", "2026-01-31"),
        tool_use("b", ""),
    ];
    reply(&mock, &first, "tool_use");
    reply(&mock, &[text("Up.")], "end_turn");
    reply(&mock, &[text("Yes.")], "end_turn");
    let mut session = api(&mock).start(settings(OPUS));

    let (end, events, calls) = turn(session.as_mut(), "How am I doing?").await;
    assert_eq!(end, Ok(TurnEnd::Done));
    assert_eq!(calls.len(), 2);
    assert_eq!(said(&events), "Let me look.\n\nUp.");
    let looking = Event::Looking("net_worth".to_string());
    assert_eq!(events.iter().filter(|e| **e == looking).count(), 2);
    let reports = events.iter().filter(|e| matches!(e, Event::Usage(_)));
    assert_eq!(reports.count(), 2, "one for each request");

    let body = mock.requests()[1].json();
    let results = &body["messages"][2]["content"];
    assert_eq!(results[0]["tool_use_id"], "a");
    assert_eq!(results[0]["content"], "net worth on 2026-01-31");
    assert!(results[0].get("is_error").is_none());
    assert_eq!(results[1]["tool_use_id"], "b");
    assert_eq!(results[1]["is_error"], true);

    // The next turn carries the whole conversation, thinking included.
    turn(session.as_mut(), "Really?").await.0.unwrap();
    assert_eq!(
        shape(&mock.last_request().json()),
        [
            "user:text",
            "assistant:thinking+text+tool_use+tool_use",
            "user:tool_result+tool_result",
            "assistant:text",
            "user:text",
        ]
    );
}

#[tokio::test]
async fn an_eleventh_round_of_lookups_ends_the_turn_and_is_forgotten() {
    let mock = MockHttpClient::new();
    for _ in 0..=MAX_LOOKUP_ROUNDS {
        reply(&mock, &[tool_use("a", "2026-01-31")], "tool_use");
    }
    reply(&mock, &[text("ok")], "end_turn");
    let mut session = api(&mock).start(settings(OPUS));

    let (end, _, calls) = turn(session.as_mut(), "Loop").await;
    assert_eq!(end, Ok(TurnEnd::TooManyLookups));
    assert_eq!(calls.len(), MAX_LOOKUP_ROUNDS);
    turn(session.as_mut(), "Again").await.0.unwrap();
    assert_eq!(shape(&mock.last_request().json()), ["user:text"]);
}

#[tokio::test]
async fn after_a_fallback_the_declined_calls_are_not_run_or_sent_back() {
    let fallback = json!({"type": "fallback", "from": {"model": OPUS},
                          "to": {"model": "claude-opus-4-8"},
                          "trigger": {"type": "refusal", "category": null}});
    let blocks = [
        thinking(),
        text("Partly."),
        tool_use("declined", "2025-01-01"),
        fallback,
        tool_use("kept", "2026-01-31"),
    ];
    let count = |input: i64, output: i64| json!({"input_tokens": input, "output_tokens": output});
    let mut declined = count(50, 2);
    declined["type"] = json!("message");
    declined["model"] = json!(OPUS);
    let mut served = count(60, 7);
    served["type"] = json!("fallback_message");
    served["model"] = json!("claude-opus-4-8");
    let mock = MockHttpClient::new();
    mock.push_events(stream(
        "claude-opus-4-8",
        &blocks,
        "tool_use",
        Some(json!([declined, served])),
    ));
    reply(&mock, &[text("Done.")], "end_turn");
    let mut session = api(&mock).start(settings(OPUS));

    let (end, events, calls) = turn(session.as_mut(), "How?").await;
    assert_eq!(end, Ok(TurnEnd::Done));
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].input["date"], "2026-01-31");
    let used: Vec<_> = events
        .iter()
        .filter_map(|e| match e {
            Event::Usage(u) => Some((u.model.as_str(), u.input, u.output)),
            _ => None,
        })
        .collect();
    assert_eq!(
        used,
        [(OPUS, 50, 2), ("claude-opus-4-8", 60, 7), (OPUS, 100, 7)]
    );
    assert_eq!(
        shape(&mock.last_request().json()),
        [
            "user:text",
            "assistant:text+fallback+tool_use",
            "user:tool_result",
        ]
    );
}

#[tokio::test]
async fn a_cut_off_reply_is_kept_without_its_unfinished_call() {
    let mock = MockHttpClient::new();
    reply(
        &mock,
        &[text("So far"), tool_use("a", "2026-01-31")],
        "max_tokens",
    );
    reply(&mock, &[thinking()], "max_tokens");
    reply(&mock, &[text("ok")], "end_turn");
    let mut session = api(&mock).start(settings(OPUS));

    let (end, _, calls) = turn(session.as_mut(), "one").await;
    assert_eq!(end, Ok(TurnEnd::CutOff));
    assert!(calls.is_empty());
    let (end, ..) = turn(session.as_mut(), "two").await;
    assert_eq!(end, Ok(TurnEnd::CutOff));
    turn(session.as_mut(), "three").await.0.unwrap();

    let body = mock.last_request().json();
    assert_eq!(
        shape(&body),
        [
            "user:text",
            "assistant:text",
            "user:text",
            "assistant:string",
            "user:text",
        ]
    );
    assert_eq!(body["messages"][3]["content"], CUT_OFF_PLACEHOLDER);
}

#[tokio::test]
async fn what_the_api_would_refuse_is_not_sent_back() {
    let unfinished = json!({"type": "thinking", "thinking": "", "signature": ""});
    let mock = MockHttpClient::new();
    reply(
        &mock,
        &[text("\n\n"), tool_use("a", "2026-01-31")],
        "tool_use",
    );
    reply(
        &mock,
        &[thinking(), text("So far"), unfinished],
        "model_context_window_exceeded",
    );
    reply(&mock, &[text("ok")], "end_turn");
    let mut session = api(&mock).start(settings(OPUS));

    let (end, ..) = turn(session.as_mut(), "one").await;
    assert_eq!(end, Ok(TurnEnd::CutOff));
    turn(session.as_mut(), "two").await.0.unwrap();
    assert_eq!(
        shape(&mock.last_request().json()),
        [
            "user:text",
            "assistant:tool_use",
            "user:tool_result",
            "assistant:thinking+text",
            "user:text",
        ]
    );
}

#[tokio::test]
async fn an_unknown_stop_reason_is_an_error() {
    let mock = MockHttpClient::new();
    reply(&mock, &[text("Hm")], "something_new");
    let mut session = api(&mock).start(settings(OPUS));
    let (end, ..) = turn(session.as_mut(), "Hi").await;
    assert!(matches!(end, Err(LlmError::Other(_))), "{end:?}");
}

#[tokio::test]
async fn a_reached_spend_limit_is_not_reported_as_busy() {
    let mock = MockHttpClient::new();
    let body = json!({"type": "error", "error": {
        "type": "rate_limit_error",
        "message": "limit",
        "details": {"error_code": "enforced_spend_limit_reached"},
    }});
    mock.push_json(429, body.to_string());
    let mut session = api(&mock).start(settings(OPUS));
    let (end, ..) = turn(session.as_mut(), "Hi").await;
    assert!(matches!(end, Err(LlmError::OutOfCredit(_))), "{end:?}");
}

#[tokio::test]
async fn a_declined_turn_is_forgotten_and_its_usage_still_counts() {
    let mock = MockHttpClient::new();
    reply(&mock, &[], "refusal");
    reply(&mock, &[text("ok")], "end_turn");
    let mut session = api(&mock).start(settings(OPUS));
    let (end, events, _) = turn(session.as_mut(), "no").await;
    assert_eq!(end, Ok(TurnEnd::Refused));
    assert_eq!(events, [Event::Usage(usage(OPUS))]);
    turn(session.as_mut(), "yes").await.0.unwrap();
    assert_eq!(shape(&mock.last_request().json()), ["user:text"]);
}

/// The first events of a reply, up to some text.
fn started() -> Events {
    let mut events = stream(OPUS, &[text("Let me")], "end_turn", None);
    events.truncate(3);
    events
}

/// The usage as it stands before the final counts arrive.
fn early_usage() -> Usage {
    Usage {
        output: 1,
        ..usage(OPUS)
    }
}

#[tokio::test]
async fn a_turn_that_fails_midway_reports_its_usage_and_is_forgotten() {
    let mock = MockHttpClient::new();
    let mut events = started();
    events.push((
        "error",
        json!({"type": "error",
               "error": {"type": "overloaded_error", "message": "Overloaded"}}),
    ));
    mock.push_events(events);
    mock.push_events_then_error(
        started(),
        TransportError::io(std::io::Error::other("connection reset")),
    );
    reply(&mock, &[text("ok")], "end_turn");
    let mut session = api(&mock).start(settings(OPUS));

    let (end, events, _) = turn(session.as_mut(), "one").await;
    assert!(matches!(end, Err(LlmError::Busy(_))), "{end:?}");
    assert_eq!(said(&events), "Let me");
    assert_eq!(events.last(), Some(&Event::Usage(early_usage())));
    let (end, ..) = turn(session.as_mut(), "two").await;
    assert!(matches!(end, Err(LlmError::Network(_))), "{end:?}");

    turn(session.as_mut(), "three").await.0.unwrap();
    assert_eq!(shape(&mock.last_request().json()), ["user:text"]);
}

#[tokio::test]
async fn stopping_a_turn_reports_its_usage_and_forgets_it() {
    let mock = MockHttpClient::new();
    let sent: String = started()
        .iter()
        .map(|(name, data)| format!("event: {name}\ndata: {data}\n\n"))
        .collect();
    let body = futures_util::StreamExt::chain(
        futures_util::stream::iter([Ok::<_, TransportError>(sent)]),
        futures_util::stream::pending(),
    );
    let response = anthropic_response(Body::from_stream(body));
    mock.push_response(response);
    reply(&mock, &[text("ok")], "end_turn");
    let mut session = api(&mock).start(settings(OPUS));

    let (sender, mut receiver) = unbounded_channel();
    let message = vec![Part::Text("one".to_string())];
    let mut stopped = session.turn(message, Arc::new(Lookups::default()), sender);
    let first = tokio::select! {
        _ = &mut stopped => panic!("the turn ended"),
        event = receiver.recv() => event,
    };
    assert_eq!(first, Some(Event::Text("Let me".to_string())));
    drop(stopped);
    assert_eq!(drain(&mut receiver), [Event::Usage(early_usage())]);

    turn(session.as_mut(), "two").await.0.unwrap();
    assert_eq!(shape(&mock.last_request().json()), ["user:text"]);
}

fn anthropic_response(body: Body) -> http::Response<Body> {
    http::Response::builder()
        .header("content-type", "text/event-stream")
        .body(body)
        .unwrap()
}

/// A status, the API's error type and message, and the line expected.
type Case = (u16, &'static str, &'static str, fn(&LlmError) -> bool);

#[tokio::test]
async fn each_api_error_gets_its_line() {
    let cases: [Case; 10] = [
        (401, "authentication_error", "invalid x-api-key", |e| {
            matches!(e, LlmError::KeyRefused(_))
        }),
        (403, "permission_error", "not allowed", |e| {
            matches!(e, LlmError::KeyRefused(_))
        }),
        (
            400,
            "invalid_request_error",
            "Your credit balance is too low",
            |e| matches!(e, LlmError::OutOfCredit(_)),
        ),
        (402, "billing_error", "payment needed", |e| {
            matches!(e, LlmError::OutOfCredit(_))
        }),
        (429, "rate_limit_error", "slow down", |e| {
            matches!(e, LlmError::Busy(_))
        }),
        (529, "overloaded_error", "Overloaded", |e| {
            matches!(e, LlmError::Busy(_))
        }),
        (404, "not_found_error", "model: nothing", |e| {
            matches!(e, LlmError::ModelUnavailable(_))
        }),
        (413, "request_too_large", "too big", |e| {
            matches!(e, LlmError::TooLarge(_))
        }),
        (400, "invalid_request_error", "prompt is too long", |e| {
            matches!(e, LlmError::TooLarge(_))
        }),
        (500, "api_error", "it broke", |e| {
            matches!(e, LlmError::Other(_))
        }),
    ];
    for (status, kind, message, expected) in cases {
        let mock = MockHttpClient::new();
        // The API's own words could repeat the key.
        let words = format!("{message} {KEY}");
        let body = json!({"type": "error", "error": {"type": kind, "message": words}});
        mock.push_json(status, body.to_string());
        let mut session = api(&mock).start(settings(OPUS));
        let (end, events, _) = turn(session.as_mut(), "Hi").await;
        let error = end.unwrap_err();
        assert!(expected(&error), "{status} {message}: {error:?}");
        let detail = error.detail().unwrap();
        assert!(detail.contains(message), "{detail}");
        assert!(!detail.contains(KEY), "{detail}");
        assert!(events.is_empty());
    }

    let mock = MockHttpClient::new();
    mock.push_error(TransportError::io(std::io::Error::other("no route")));
    let mut session = api(&mock).start(settings(OPUS));
    let (end, ..) = turn(session.as_mut(), "Hi").await;
    assert!(matches!(end, Err(LlmError::Network(_))), "{end:?}");
}

#[tokio::test]
async fn checking_a_key_reads_the_model_and_sends_nothing_else() {
    let mock = MockHttpClient::new();
    mock.push_json(
        200,
        json!({"type": "model", "id": OPUS, "display_name": "Claude Opus 5.6",
               "created_at": "2026-01-01T00:00:00Z"})
        .to_string(),
    );
    mock.push_json(
        401,
        r#"{"type":"error","error":{"type":"authentication_error","message":"no"}}"#,
    );
    let api = api(&mock);
    assert_eq!(api.check_key(OPUS).await, Ok(()));
    let request = mock.last_request();
    assert_eq!(request.method, http::Method::GET);
    assert_eq!(request.uri.path(), format!("/v1/models/{OPUS}"));
    assert!(request.body.is_empty());
    assert!(matches!(
        api.check_key(OPUS).await,
        Err(LlmError::KeyRefused(_))
    ));
    mock.push_error(TransportError::io(std::io::Error::other("no route")));
    assert!(matches!(
        api.check_key(OPUS).await,
        Err(LlmError::Network(_))
    ));
}

#[test]
fn a_key_that_cannot_be_sent_is_refused_without_a_request() {
    for key in ["  ", "sk-ant-two\nlines"] {
        assert!(matches!(ClaudeApi::new(key), Err(LlmError::KeyRefused(_))));
    }
}

#[test]
fn files_become_the_blocks_the_api_takes() {
    let file = |name: &str, media, bytes: &[u8]| Part::File {
        name: name.to_string(),
        media,
        bytes: bytes.to_vec(),
    };
    let message = vec![
        Part::Text("Here.".to_string()),
        Part::Text(String::new()),
        file("statement.pdf", Media::Pdf, b"%PDF"),
        file("shot.png", Media::Png, b"png"),
        file("photo.jpg", Media::Jpeg, b"jpg"),
        file("rows.csv", Media::Text, b"a,b"),
    ];
    let sent = serde_json::to_value(blocks(message)).unwrap();
    assert_eq!(sent.as_array().unwrap().len(), 7);
    assert_eq!(sent[1]["type"], "document");
    assert_eq!(sent[1]["title"], "statement.pdf");
    assert_eq!(sent[1]["source"]["media_type"], "application/pdf");
    assert_eq!(sent[1]["source"]["data"], "JVBERg==");
    assert_eq!(sent[2]["text"], "Attached file shot.png:");
    assert_eq!(sent[3]["source"]["media_type"], "image/png");
    assert_eq!(sent[4]["text"], "Attached file photo.jpg:");
    assert_eq!(sent[5]["source"]["media_type"], "image/jpeg");
    assert_eq!(sent[6], json!({"type": "text", "text": "rows.csv\n\na,b"}));
}

/// Talks to the real API, to check by hand:
/// `ANTHROPIC_API_KEY=... cargo test -p newt-llm real_api -- --ignored --nocapture`.
/// It costs a few cents and sends only invented data.
#[tokio::test]
#[ignore = "needs a real API key and the network"]
async fn real_api() {
    let Ok(key) = std::env::var("ANTHROPIC_API_KEY") else {
        return;
    };
    for model in [OPUS, "claude-sonnet-5-6", HAIKU] {
        check_key(&key, model).await.unwrap();
        let mut session = ClaudeApi::new(&key).unwrap().start(settings(model));
        for words in [
            "Use the lookup for 2026-01-31 and tell me what it returned.",
            "What date was that?",
        ] {
            let (end, events, calls) = turn(session.as_mut(), words).await;
            println!("{model}: {end:?}, {} calls, {}", calls.len(), said(&events));
            for event in events {
                if let Event::Usage(usage) = event {
                    println!("{usage:?}");
                }
            }
            assert_eq!(end, Ok(TurnEnd::Done));
        }
    }
}

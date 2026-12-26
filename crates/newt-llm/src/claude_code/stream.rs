//! Reading the lines Claude Code prints during one turn (`stream-json`).

use chrono::{DateTime, Local, TimeZone};
use serde_json::Value;

use crate::{Detail, LlmError, TurnEnd};

/// What a line means for the turn.
#[derive(Debug, PartialEq)]
pub(super) enum Step {
    /// Nothing to do.
    None,
    /// Claude Code showed that it is limited to NeWT's lookups.
    Limited,
    /// The next piece of the reply.
    Text(String),
    /// The turn is over.
    End(Result<TurnEnd, LlmError>),
}

/// What has been seen of the turn so far.
#[derive(Default)]
pub(super) struct Turn {
    limited: bool,
    /// The reply so far.
    pub(super) text: String,
    /// Why the latest message stopped, once it says.
    stop_reason: Option<String>,
    /// The same for the message before it.
    before: Option<String>,
    error: Option<String>,
    /// The messages that arrived as a stream.
    streamed: Vec<String>,
    /// Whether a streamed message has started and not finished.
    open: bool,
    /// Set when the plan's limit refused a request, with when it resets.
    limit: Option<Option<i64>>,
}

impl Turn {
    pub(super) fn read(&mut self, line: &str, token: &str) -> Step {
        // Anything that isn't JSON is noise, such as a warning.
        let Ok(line) = serde_json::from_str::<Value>(line) else {
            return Step::None;
        };
        if !line["parent_tool_use_id"].is_null() {
            return Step::None;
        }
        match line["type"].as_str() {
            Some("system") if line["subtype"] == "init" => self.init(&line, token),
            Some("system") if line["subtype"] == "api_retry" && self.open => broken(),
            // A version that doesn't say what it offers is not trusted.
            Some("stream_event" | "assistant") if !self.limited => Step::End(Err(
                LlmError::ClaudeNotLimited(Detail::new("no list of tools was reported", &[])),
            )),
            Some("stream_event") => self.event(&line["event"]),
            Some("assistant") => self.assistant(&line),
            Some("rate_limit_event") => {
                let info = &line["rate_limit_info"];
                if info["status"] == "rejected" {
                    self.limit = Some(info["resetsAt"].as_i64());
                }
                Step::None
            }
            Some("result") => Step::End(self.result(&line, token)),
            _ => Step::None,
        }
    }

    fn init(&mut self, line: &Value, token: &str) -> Step {
        let not_limited =
            |why: String| Step::End(Err(LlmError::ClaudeNotLimited(Detail::new(&why, &[token]))));
        let Some(tools) = line["tools"].as_array() else {
            return not_limited("no list of tools was reported".into());
        };
        let other = tools
            .iter()
            .find(|t| !t.as_str().is_some_and(|t| t.starts_with("mcp__newt__")));
        if let Some(other) = other {
            return not_limited(format!("it offered the tool {other}"));
        }
        let servers = line["mcp_servers"].as_array().map(Vec::as_slice);
        let server = match servers {
            Some([server]) if server["name"] == "newt" => server,
            _ => return not_limited(format!("MCP servers: {}", line["mcp_servers"])),
        };
        if line["apiKeySource"] != "none" {
            return not_limited(format!("API key in use: {}", line["apiKeySource"]));
        }
        if server["status"] != "connected" {
            let why = format!("NeWT's lookup server: {}", server["status"]);
            return Step::End(Err(LlmError::Other(Detail::new(&why, &[token]))));
        }
        self.limited = true;
        Step::Limited
    }

    /// A whole message, printed beside its stream, or alone when Claude Code
    /// didn't get it as one.
    fn assistant(&mut self, line: &Value) -> Step {
        if let Some(error) = line["error"].as_str() {
            self.error = Some(error.to_string());
            return Step::None;
        }
        let message = &line["message"];
        let streamed = message["id"]
            .as_str()
            .is_some_and(|id| self.streamed.iter().any(|s| s == id));
        if streamed || message["model"] == "<synthetic>" {
            return Step::None;
        }
        let texts: Vec<&str> = message["content"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|block| block["text"].as_str())
            .collect();
        if texts.is_empty() {
            return Step::None;
        }
        let apart = if self.text.is_empty() { "" } else { "\n\n" };
        self.say(&format!("{apart}{}", texts.join("\n\n")))
    }

    fn event(&mut self, event: &Value) -> Step {
        match event["type"].as_str() {
            // The last message never finished: what it said can't be taken
            // back from the reply, so the turn fails.
            Some("message_start") if self.open => broken(),
            Some("message_start") => {
                self.open = true;
                self.before = self.stop_reason.take();
                if let Some(id) = event["message"]["id"].as_str() {
                    self.streamed.push(id.to_string());
                }
                Step::None
            }
            Some("message_stop") => {
                self.open = false;
                Step::None
            }
            Some("content_block_start") if event["content_block"]["type"] == "text" => {
                // Sets apart what was said before and after a lookup. A reply
                // Claude Code resumes, past its length limit or a broken
                // stream, is one text.
                let resumed = matches!(self.before.as_deref(), None | Some("max_tokens"));
                if self.text.is_empty() || resumed {
                    return Step::None;
                }
                self.say("\n\n")
            }
            Some("content_block_delta") if event["delta"]["type"] == "text_delta" => {
                match event["delta"]["text"].as_str() {
                    // Without the zero-width spaces of `defuse`.
                    Some(text) => self.say(&text.replace('\u{200B}', "")),
                    None => Step::None,
                }
            }
            Some("message_delta") => {
                if let Some(reason) = event["delta"]["stop_reason"].as_str() {
                    self.stop_reason = Some(reason.to_string());
                }
                Step::None
            }
            _ => Step::None,
        }
    }

    fn say(&mut self, text: &str) -> Step {
        self.text.push_str(text);
        Step::Text(text.to_string())
    }

    fn result(&mut self, line: &Value, token: &str) -> Result<TurnEnd, LlmError> {
        let stopped = |reason: &str| {
            line["stop_reason"] == reason || self.stop_reason.as_deref() == Some(reason)
        };
        if stopped("refusal") {
            return Ok(TurnEnd::Refused);
        }
        let failed = line["is_error"] != false;
        if !failed {
            if self.open {
                return Err(unfinished());
            }
            if self.text.is_empty() && !stopped("max_tokens") {
                let why = Detail::new("the reply was empty", &[]);
                return Err(LlmError::Other(why));
            }
            return Ok(if stopped("max_tokens") {
                TurnEnd::CutOff
            } else {
                TurnEnd::Done
            });
        }
        let error = self.error.as_deref().or(line["api_error"].as_str());
        if error == Some("max_output_tokens") {
            return Ok(TurnEnd::CutOff);
        }
        let words = line["result"]
            .as_str()
            .map(str::to_string)
            .unwrap_or_else(|| format!("{} {}", line["subtype"], line["errors"]));
        let detail = Detail::new(&words, &[token]);
        if let Some(resets) = self.limit {
            return Err(LlmError::PlanLimit {
                resets: resets.and_then(|at| reset_time(at, Local::now())),
                detail,
            });
        }
        Err(failure(
            error,
            line["api_error_status"].as_u64(),
            &words.to_lowercase(),
            detail,
        ))
    }
}

fn unfinished() -> LlmError {
    LlmError::Other(Detail::new("the reply broke off partway", &[]))
}

fn broken() -> Step {
    Step::End(Err(unfinished()))
}

/// Which line a failed request gets.
fn failure(error: Option<&str>, status: Option<u64>, words: &str, detail: Detail) -> LlmError {
    let says = |any: &[&str]| any.iter().any(|w| words.contains(w));
    match (error, status) {
        (Some("authentication_failed" | "oauth_org_not_allowed"), _) | (_, Some(401)) => {
            LlmError::ClaudeSignedOut(detail)
        }
        (Some("model_not_found"), _) => LlmError::ModelUnavailable(detail),
        (_, Some(413)) | (Some("request_too_large"), _) => LlmError::TooLarge(detail),
        _ if says(&["prompt is too long", "request too large"]) => LlmError::TooLarge(detail),
        _ if says(&["usage limit", "hit your limit", "limit reached"]) => LlmError::PlanLimit {
            resets: None,
            detail,
        },
        (Some("rate_limit" | "overloaded"), _) | (_, Some(429 | 529)) => LlmError::Busy(detail),
        (_, None)
            if says(&[
                "unable to connect",
                "connection error",
                "timed out",
                "enotfound",
                "econnrefused",
                "econnreset",
            ]) =>
        {
            LlmError::Network(detail)
        }
        _ => LlmError::Other(detail),
    }
}

/// When a plan limit resets, in local time: the time alone for today, with the
/// date otherwise.
fn reset_time<Tz: TimeZone>(epoch_seconds: i64, now: DateTime<Tz>) -> Option<String>
where
    Tz::Offset: std::fmt::Display,
{
    let at = DateTime::from_timestamp(epoch_seconds, 0)?.with_timezone(&now.timezone());
    let format = if at.date_naive() == now.date_naive() {
        "%-I:%M %p"
    } else {
        "%a %-d %b, %-I:%M %p"
    };
    Some(at.format(format).to_string())
}

#[cfg(test)]
mod tests {
    use chrono::Utc;
    use serde_json::json;

    use super::*;

    fn init(tools: Value, servers: Value, key: &str) -> String {
        json!({"type": "system", "subtype": "init", "tools": tools,
               "mcp_servers": servers, "apiKeySource": key})
        .to_string()
    }

    fn good_init() -> String {
        init(
            json!(["mcp__newt__net_worth"]),
            json!([{"name": "newt", "status": "connected"}]),
            "none",
        )
    }

    fn started() -> Turn {
        let mut turn = Turn::default();
        assert_eq!(turn.read(&good_init(), ""), Step::Limited);
        turn
    }

    #[test]
    fn anything_beyond_newts_lookups_is_refused() {
        let newt = json!([{"name": "newt", "status": "connected"}]);
        let ours = json!(["mcp__newt__net_worth"]);
        for line in [
            init(
                json!(["mcp__newt__net_worth", "Bash"]),
                newt.clone(),
                "none",
            ),
            init(json!(["mcp__other__x"]), newt.clone(), "none"),
            init(ours.clone(), json!([]), "none"),
            init(
                ours.clone(),
                json!([{"name": "newt", "status": "connected"}, {"name": "x"}]),
                "none",
            ),
            init(ours.clone(), newt, "ANTHROPIC_API_KEY"),
            json!({"type": "stream_event", "event": {}}).to_string(),
        ] {
            let step = Turn::default().read(&line, "");
            assert!(
                matches!(step, Step::End(Err(LlmError::ClaudeNotLimited(_)))),
                "{line}: {step:?}"
            );
        }
        let failed = init(ours, json!([{"name": "newt", "status": "failed"}]), "none");
        let step = Turn::default().read(&failed, "");
        assert!(matches!(step, Step::End(Err(LlmError::Other(_)))));
    }

    fn end(turn: &mut Turn, result: Value) -> Result<TurnEnd, LlmError> {
        match turn.read(&result.to_string(), "") {
            Step::End(end) => end,
            step => panic!("not an end: {step:?}"),
        }
    }

    fn failed(error: &str, status: Option<u64>, words: &str) -> Result<TurnEnd, LlmError> {
        let mut turn = started();
        turn.read(
            &json!({"type": "assistant", "error": error}).to_string(),
            "",
        );
        end(
            &mut turn,
            json!({"type": "result", "is_error": true, "api_error_status": status,
                   "result": words}),
        )
    }

    // The shapes below are the ones version 2.1.358 printed against a local
    // stand-in for the API.
    #[test]
    fn failures_get_their_line() {
        let line = |end: Result<TurnEnd, LlmError>| end.unwrap_err().to_string();
        assert_eq!(
            line(failed("authentication_failed", None, "Not logged in")),
            "Claude Code isn't signed in with a Claude plan."
        );
        assert_eq!(
            line(failed("model_not_found", Some(404), "no such model")),
            "This model isn't available. Choose another in Settings."
        );
        assert_eq!(
            line(failed("invalid_request", Some(413), "Request too large")),
            "This chat is too large to send. Start a new chat."
        );
        assert_eq!(
            line(failed("rate_limit", Some(429), "Request rejected (429)")),
            "Claude is busy. Try again in a minute."
        );
        assert_eq!(
            line(failed("server_error", Some(529), "API Error: 529")),
            "Claude is busy. Try again in a minute."
        );
        assert_eq!(
            line(failed(
                "unknown",
                None,
                "API Error: Unable to connect to API"
            )),
            "Couldn't reach Anthropic."
        );
        assert_eq!(
            line(failed("unknown", Some(400), "something new")),
            "Something went wrong with the chat."
        );
        assert_eq!(
            failed("max_output_tokens", None, "exceeded"),
            Ok(TurnEnd::CutOff)
        );
    }

    #[test]
    fn a_rejected_plan_limit_is_reported_with_its_reset() {
        let mut turn = started();
        let rejected = json!({"type": "rate_limit_event",
            "rate_limit_info": {"status": "rejected", "resetsAt": 1_800_000_000}});
        turn.read(&rejected.to_string(), "");
        let error = end(
            &mut turn,
            json!({"type": "result", "is_error": true, "api_error_status": 429}),
        )
        .unwrap_err();
        assert!(matches!(
            error,
            LlmError::PlanLimit {
                resets: Some(_),
                ..
            }
        ));
    }

    #[test]
    fn a_warned_plan_limit_is_not_a_failure() {
        let mut turn = started();
        let warning = json!({"type": "rate_limit_event",
            "rate_limit_info": {"status": "allowed_warning"}});
        turn.read(&warning.to_string(), "");
        turn.say("Hello.");
        let ok = json!({"type": "result", "is_error": false, "stop_reason": "end_turn"});
        assert_eq!(end(&mut turn, ok), Ok(TurnEnd::Done));
    }

    #[test]
    fn a_refusal_is_not_an_error() {
        let mut turn = started();
        let delta = json!({"type": "stream_event",
            "event": {"type": "message_delta", "delta": {"stop_reason": "refusal"}}});
        turn.read(&delta.to_string(), "");
        let result = json!({"type": "result", "is_error": true, "result": "flagged"});
        assert_eq!(end(&mut turn, result), Ok(TurnEnd::Refused));
    }

    fn event(event: Value) -> String {
        json!({"type": "stream_event", "event": event}).to_string()
    }

    #[test]
    fn a_broken_off_reply_is_never_done() {
        let start = event(json!({"type": "message_start", "message": {"id": "m1"}}));
        let retry = json!({"type": "system", "subtype": "api_retry"}).to_string();
        for second in [&start, &retry] {
            let mut turn = started();
            turn.read(&start, "");
            let step = turn.read(second, "");
            assert!(matches!(step, Step::End(Err(LlmError::Other(_)))));
        }
        let mut turn = started();
        let empty = json!({"type": "result", "is_error": false});
        assert!(end(&mut turn, empty).is_err());
    }

    #[test]
    fn a_message_that_was_not_streamed_is_still_the_reply() {
        let mut turn = started();
        turn.read(
            &event(json!({"type": "message_start", "message": {"id": "m1"}})),
            "",
        );
        let same = json!({"type": "assistant",
            "message": {"id": "m1", "content": [{"type": "text", "text": "A"}]}});
        assert_eq!(turn.read(&same.to_string(), ""), Step::None);
        turn.read(&event(json!({"type": "message_stop"})), "");
        let alone = json!({"type": "assistant",
            "message": {"id": "m2", "content": [{"type": "text", "text": "B"}]}});
        assert_eq!(turn.read(&alone.to_string(), ""), Step::Text("B".into()));
    }

    #[test]
    fn a_reset_today_shows_only_the_time() {
        let now = Utc.with_ymd_and_hms(2026, 1, 5, 9, 0, 0).unwrap();
        let later = Utc.with_ymd_and_hms(2026, 1, 5, 14, 30, 0).unwrap();
        let next = Utc.with_ymd_and_hms(2026, 1, 8, 14, 30, 0).unwrap();
        assert_eq!(
            reset_time(later.timestamp(), now).as_deref(),
            Some("2:30 PM")
        );
        assert_eq!(
            reset_time(next.timestamp(), now).as_deref(),
            Some("Thu 8 Jan, 2:30 PM")
        );
    }
}

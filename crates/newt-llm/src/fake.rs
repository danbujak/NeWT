//! A scripted provider for tests. It sends nothing anywhere: it plays the
//! replies it was given, in order, and records what it received.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use crate::{
    CUT_OFF_PLACEHOLDER, ChatSettings, Detail, Event, LlmError, MAX_LOOKUP_ROUNDS, Part, Provider,
    Session, ToolAnswer, ToolCall, ToolRunner, TurnEnd, TurnFuture, UnboundedSender, Usage,
};

/// One thing the fake model does during a turn.
#[derive(Debug, Clone)]
pub enum Step {
    /// A piece of the reply.
    Say(String),
    /// One lookup round: every call runs, then the answers go back together.
    Look(Vec<ToolCall>),
    /// The usage of a request.
    Report(Usage),
    /// Never finishes, for testing Stop.
    Hang,
}

/// The script of one turn.
#[derive(Debug, Clone)]
pub struct Reply {
    pub steps: Vec<Step>,
    pub end: Result<TurnEnd, LlmError>,
}

impl Reply {
    /// A plain answer that ends well.
    pub fn text(text: &str) -> Self {
        Reply {
            steps: vec![Step::Say(text.to_string())],
            end: Ok(TurnEnd::Done),
        }
    }
}

/// One entry of a conversation as the model received it.
#[derive(Debug, Clone, PartialEq)]
pub enum Item {
    User(Vec<Part>),
    Reply(String),
    Calls(Vec<ToolCall>),
    Answers(Vec<ToolAnswer>),
}

/// Everything one request carried.
#[derive(Debug, Clone, PartialEq)]
pub struct Request {
    pub settings: ChatSettings,
    pub conversation: Vec<Item>,
}

#[derive(Default)]
struct Shared {
    script: VecDeque<Reply>,
    requests: Vec<Request>,
}

fn lock(shared: &Mutex<Shared>) -> MutexGuard<'_, Shared> {
    shared.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Clones share the script and the record, so a test can keep one and hand the
/// other to the code under test.
#[derive(Clone, Default)]
pub struct FakeProvider {
    shared: Arc<Mutex<Shared>>,
}

impl FakeProvider {
    pub fn new(replies: impl IntoIterator<Item = Reply>) -> Self {
        let provider = FakeProvider::default();
        lock(&provider.shared).script.extend(replies);
        provider
    }

    /// Every request so far, over all chats: one when a turn starts and one
    /// after each lookup round.
    pub fn requests(&self) -> Vec<Request> {
        lock(&self.shared).requests.clone()
    }
}

impl Provider for FakeProvider {
    fn start(&self, settings: ChatSettings) -> Box<dyn Session> {
        Box::new(FakeSession {
            shared: self.shared.clone(),
            settings,
            conversation: Vec::new(),
        })
    }
}

struct FakeSession {
    shared: Arc<Mutex<Shared>>,
    settings: ChatSettings,
    conversation: Vec<Item>,
}

impl FakeSession {
    fn record(&self, turn: &[Item]) {
        lock(&self.shared).requests.push(Request {
            settings: self.settings.clone(),
            conversation: [self.conversation.as_slice(), turn].concat(),
        });
    }

    async fn play(
        &mut self,
        message: Vec<Part>,
        tools: Arc<dyn ToolRunner>,
        events: UnboundedSender<Event>,
    ) -> Result<TurnEnd, LlmError> {
        // Kept apart until the turn has ended well, so that a failed or
        // dropped turn leaves nothing behind.
        let mut turn = vec![Item::User(message)];
        self.record(&turn);
        let reply = lock(&self.shared).script.pop_front();
        let Some(reply) = reply else {
            let detail = Detail::new("the fake's script has no more replies", &[]);
            return Err(LlmError::Other(detail));
        };

        let mut text = String::new();
        let mut rounds = 0;
        for step in reply.steps {
            match step {
                Step::Say(piece) => {
                    text.push_str(&piece);
                    let _ = events.send(Event::Text(piece));
                }
                Step::Look(calls) => {
                    rounds += 1;
                    if rounds > MAX_LOOKUP_ROUNDS {
                        return Ok(TurnEnd::TooManyLookups);
                    }
                    let answers = calls
                        .iter()
                        .map(|call| {
                            let _ = events.send(Event::Looking(call.name.clone()));
                            tools.run(call)
                        })
                        .collect();
                    if !text.is_empty() {
                        turn.push(Item::Reply(std::mem::take(&mut text)));
                    }
                    turn.push(Item::Calls(calls));
                    turn.push(Item::Answers(answers));
                    self.record(&turn);
                }
                Step::Report(usage) => {
                    let _ = events.send(Event::Usage(usage));
                }
                Step::Hang => std::future::pending::<()>().await,
            }
        }

        let end = reply.end?;
        if end.is_kept() {
            if end == TurnEnd::CutOff && text.is_empty() {
                text = CUT_OFF_PLACEHOLDER.to_string();
            }
            turn.push(Item::Reply(text));
            self.conversation.extend(turn);
        }
        Ok(end)
    }
}

impl Session for FakeSession {
    fn turn<'a>(
        &'a mut self,
        message: Vec<Part>,
        tools: Arc<dyn ToolRunner>,
        events: UnboundedSender<Event>,
    ) -> TurnFuture<'a> {
        Box::pin(self.play(message, tools, events))
    }
}

#[cfg(test)]
mod tests {
    use std::future::Future;
    use std::task::{Context, Poll, Waker};

    use serde_json::json;

    use super::*;
    use crate::{Media, UnboundedReceiver, unbounded_channel};

    /// Answers every lookup with its own name.
    struct Echo;

    impl ToolRunner for Echo {
        fn run(&self, call: &ToolCall) -> ToolAnswer {
            ToolAnswer {
                content: format!("result of {}", call.name),
                is_error: false,
            }
        }
    }

    fn settings() -> ChatSettings {
        ChatSettings {
            model: "test-model".to_string(),
            instructions: "Answer briefly.".to_string(),
            tools: Vec::new(),
        }
    }

    fn ask(text: &str) -> Vec<Part> {
        vec![Part::Text(text.to_string())]
    }

    fn call(name: &str) -> ToolCall {
        ToolCall {
            name: name.to_string(),
            input: json!({}),
        }
    }

    /// Polls once: the fake only ever waits at `Step::Hang`.
    fn poll_once<F: Future + Unpin>(future: &mut F) -> Poll<F::Output> {
        std::pin::Pin::new(future).poll(&mut Context::from_waker(Waker::noop()))
    }

    fn turn(session: &mut dyn Session, text: &str) -> (Result<TurnEnd, LlmError>, Vec<Event>) {
        let (sender, mut receiver): (_, UnboundedReceiver<Event>) = unbounded_channel();
        let mut future = session.turn(ask(text), Arc::new(Echo), sender);
        let Poll::Ready(end) = poll_once(&mut future) else {
            panic!("the turn did not finish");
        };
        let events = std::iter::from_fn(|| receiver.try_recv().ok()).collect();
        (end, events)
    }

    #[test]
    fn a_turn_runs_lookups_and_records_what_was_received() {
        let usage = Usage {
            model: "test-model".to_string(),
            input: 10,
            output: 5,
            cache_write: 0,
            cache_read: 0,
        };
        let fake = FakeProvider::new([
            Reply {
                steps: vec![
                    Step::Look(vec![call("net_worth"), call("holdings")]),
                    Step::Say("Up.".to_string()),
                    Step::Report(usage.clone()),
                ],
                end: Ok(TurnEnd::Done),
            },
            Reply::text("Yes."),
        ]);
        let mut session = fake.start(settings());

        let (end, events) = turn(session.as_mut(), "How am I doing?");
        assert_eq!(end, Ok(TurnEnd::Done));
        assert_eq!(
            events,
            [
                Event::Looking("net_worth".to_string()),
                Event::Looking("holdings".to_string()),
                Event::Text("Up.".to_string()),
                Event::Usage(usage),
            ]
        );
        turn(session.as_mut(), "Really?").0.unwrap();

        let requests = fake.requests();
        assert_eq!(requests.len(), 3);
        assert_eq!(requests[0].settings, settings());
        let answer = |name: &str| ToolAnswer {
            content: format!("result of {name}"),
            is_error: false,
        };
        assert_eq!(
            requests[2].conversation,
            [
                Item::User(ask("How am I doing?")),
                Item::Calls(vec![call("net_worth"), call("holdings")]),
                Item::Answers(vec![answer("net_worth"), answer("holdings")]),
                Item::Reply("Up.".to_string()),
                Item::User(ask("Really?")),
            ]
        );
    }

    #[test]
    fn only_done_and_cut_off_turns_stay_in_the_conversation() {
        let ends = [
            Ok(TurnEnd::Refused),
            Ok(TurnEnd::TooManyLookups),
            Err(LlmError::Busy(Detail::default())),
            Ok(TurnEnd::CutOff),
        ];
        let replies = ends.iter().map(|end| Reply {
            steps: vec![Step::Say("part".to_string())],
            end: end.clone(),
        });
        let fake = FakeProvider::new(replies.chain([Reply::text("ok")]));
        let mut session = fake.start(settings());
        for (number, end) in ends.iter().enumerate() {
            assert_eq!(turn(session.as_mut(), &number.to_string()).0, *end);
        }
        turn(session.as_mut(), "last").0.unwrap();

        assert_eq!(
            fake.requests().last().unwrap().conversation,
            [
                Item::User(ask("3")),
                Item::Reply("part".to_string()),
                Item::User(ask("last")),
            ]
        );
    }

    #[test]
    fn a_reply_cut_off_before_any_text_is_not_kept_empty() {
        let fake = FakeProvider::new([
            Reply {
                steps: Vec::new(),
                end: Ok(TurnEnd::CutOff),
            },
            Reply::text("ok"),
        ]);
        let mut session = fake.start(settings());
        turn(session.as_mut(), "first").0.unwrap();
        turn(session.as_mut(), "second").0.unwrap();
        assert_eq!(
            fake.requests()[1].conversation[1],
            Item::Reply(CUT_OFF_PLACEHOLDER.to_string())
        );
    }

    #[test]
    fn a_stopped_turn_leaves_nothing_in_the_conversation() {
        let fake = FakeProvider::new([
            Reply {
                steps: vec![Step::Say("Let me".to_string()), Step::Hang],
                end: Ok(TurnEnd::Done),
            },
            Reply::text("ok"),
        ]);
        let mut session = fake.start(settings());
        let (sender, _receiver) = unbounded_channel();
        let mut stopped = session.turn(ask("first"), Arc::new(Echo), sender);
        assert!(poll_once(&mut stopped).is_pending());
        drop(stopped);

        turn(session.as_mut(), "second").0.unwrap();
        assert_eq!(
            fake.requests().last().unwrap().conversation,
            [Item::User(ask("second"))]
        );
    }

    #[test]
    fn an_eleventh_lookup_round_ends_the_turn() {
        let round = Step::Look(vec![call("targets")]);
        let fake = FakeProvider::new([Reply {
            steps: vec![round; MAX_LOOKUP_ROUNDS + 1],
            end: Ok(TurnEnd::Done),
        }]);
        let mut session = fake.start(settings());

        let (end, events) = turn(session.as_mut(), "Loop");
        assert_eq!(end, Ok(TurnEnd::TooManyLookups));
        assert_eq!(events.len(), MAX_LOOKUP_ROUNDS);
    }

    #[test]
    fn a_closed_event_channel_does_not_fail_the_turn() {
        let fake = FakeProvider::new([Reply::text("ok")]);
        let mut session = fake.start(settings());
        let (sender, receiver) = unbounded_channel();
        drop(receiver);
        let mut future = session.turn(ask("hi"), Arc::new(Echo), sender);
        assert_eq!(poll_once(&mut future), Poll::Ready(Ok(TurnEnd::Done)));
    }

    #[test]
    fn debug_output_leaves_out_what_the_user_sent() {
        let parts = [
            Part::Text("hidden words".to_string()),
            Part::File {
                name: "hidden-name.txt".to_string(),
                media: Media::Text,
                bytes: b"hidden bytes".to_vec(),
            },
        ];
        assert_eq!(
            format!("{parts:?}"),
            "[Text(12 bytes), File(Text, 12 bytes)]"
        );

        let call = ToolCall {
            name: "holdings".to_string(),
            input: json!({"a": 1}),
        };
        let answer = ToolAnswer {
            content: "hidden".to_string(),
            is_error: true,
        };
        assert_eq!(format!("{call:?}"), "ToolCall(holdings, 7 bytes)");
        assert_eq!(format!("{answer:?}"), "ToolAnswer(error, 6 bytes)");
        let event = Event::Text("hidden".to_string());
        assert_eq!(format!("{event:?}"), "Text(6 bytes)");
    }
}

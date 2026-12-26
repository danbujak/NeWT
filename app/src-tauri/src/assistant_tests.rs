//! The chat's join of core and provider, with a scripted model and made-up
//! data. Nothing is sent anywhere.

use std::time::Duration;

use newt_core::model::Account;
use newt_core::{Currency, Queries};
use newt_llm::Usage;
use newt_llm::fake::{FakeProvider, Item, Reply, Step};
use serde_json::json;

use super::*;

impl Data for Arc<Database> {
    fn database(&self) -> &Database {
        self
    }
}

fn no_files() -> std::future::Ready<ScreenResult<Vec<core::Attachment>>> {
    std::future::ready(Ok(Vec::new()))
}

struct Setup {
    dir: tempfile::TempDir,
    database: Arc<Database>,
    assistant: Arc<Assistant>,
    fake: FakeProvider,
    events: Arc<Mutex<Vec<ChatEvent>>>,
}

fn path(setup_dir: &tempfile::TempDir, name: &str) -> String {
    setup_dir.path().join(name).to_str().unwrap().to_string()
}

/// The sample database open, the Claude plan chosen, and a scripted model.
fn setup(replies: impl IntoIterator<Item = Reply>) -> Setup {
    let dir = tempfile::tempdir().unwrap();
    let database = Arc::new(Database::new(Some(dir.path().to_path_buf())));
    database.load_sample(&path(&dir, "Sample.db")).unwrap();
    core::set_connection(dir.path(), core::Connection::Plan).unwrap();
    let fake = FakeProvider::new(replies);
    let assistant = Arc::new(Assistant {
        provider: Some(Box::new(fake.clone())),
        ..Assistant::default()
    });
    Setup {
        dir,
        database,
        assistant,
        fake,
        events: Arc::default(),
    }
}

impl Setup {
    fn emit(&self) -> Emit {
        let events = self.events.clone();
        Arc::new(move |event| events.lock().unwrap().push(event))
    }

    async fn send(&self, text: &str) -> Vec<ChatEvent> {
        self.assistant
            .send(
                self.database.clone(),
                text.to_string(),
                no_files(),
                self.emit(),
            )
            .await
            .unwrap();
        std::mem::take(&mut *self.events.lock().unwrap())
    }

    /// The user's words in the last request, one string for each message.
    fn words(&self) -> Vec<String> {
        let request = self.fake.requests().pop().unwrap();
        request
            .conversation
            .iter()
            .filter_map(|item| match item {
                Item::User(parts) => Some(
                    parts
                        .iter()
                        .filter_map(|part| match part {
                            Part::Text(text) => Some(text.as_str()),
                            Part::File { .. } => None,
                        })
                        .collect::<Vec<_>>()
                        .join(" | "),
                ),
                _ => None,
            })
            .collect()
    }
}

fn look(name: &str) -> Step {
    Step::Look(vec![ToolCall {
        name: name.to_string(),
        input: json!({}),
    }])
}

fn reply(steps: Vec<Step>, end: Result<TurnEnd, LlmError>) -> Reply {
    Reply { steps, end }
}

fn done() -> ChatEvent {
    ChatEvent::Done {
        line: None,
        kept: true,
    }
}

#[tokio::test]
async fn with_no_connection_chosen_nothing_is_sent() {
    let dir = tempfile::tempdir().unwrap();
    let database = Arc::new(Database::new(Some(dir.path().to_path_buf())));
    database.new_file(&path(&dir, "Own.db")).unwrap();
    let fake = FakeProvider::new([Reply::text("never")]);
    let assistant = Assistant {
        provider: Some(Box::new(fake.clone())),
        ..Assistant::default()
    };
    let error = assistant
        .send(database, "Hello".to_string(), no_files(), Arc::new(|_| {}))
        .await
        .unwrap_err();
    assert_eq!(error.message, "Choose how to connect first.");
    assert!(fake.requests().is_empty());
}

#[tokio::test]
async fn what_is_shown_as_sent_is_what_the_model_received() {
    let setup = setup([reply(
        vec![look("net_worth"), Step::Say("Up.".to_string())],
        Ok(TurnEnd::Done),
    )]);
    let events = setup.send("How am I doing?").await;

    let request = setup.fake.requests().pop().unwrap();
    let Some(Item::Answers(answers)) = request.conversation.last() else {
        panic!("no answers in the last request");
    };
    assert!(!answers[0].is_error);
    assert!(answers[0].content.contains("net_worth"));
    assert_eq!(request.settings.tools.len(), core::tool_definitions().len());
    assert_eq!(request.settings.model, "claude-opus-5-6");

    assert_eq!(events.len(), 4);
    assert!(events.contains(&ChatEvent::Looking {
        line: "net worth".to_string()
    }));
    let sent = events.iter().find_map(|event| match event {
        ChatEvent::Sent { summary, content } => Some((summary, content)),
        _ => None,
    });
    let (summary, content) = sent.unwrap();
    assert_eq!(content, &answers[0].content);
    assert!(summary.starts_with("Net worth by type"), "{summary}");
    assert_eq!(events.last(), Some(&done()));
}

#[tokio::test]
async fn the_cost_adds_up_over_the_chat_and_new_chat_resets_it() {
    let usage = Step::Report(Usage {
        model: "claude-opus-5-6".to_string(),
        input: 2_000,
        output: 500,
        cache_write: 0,
        cache_read: 0,
    });
    // Each request is US$0.018.
    let setup = setup(std::iter::repeat_n(
        reply(vec![usage], Ok(TurnEnd::Done)),
        3,
    ));
    let cost = |about: &str| ChatEvent::Cost {
        about_usd: about.to_string(),
    };
    assert_eq!(setup.send("one").await, [cost("About US$0.02"), done()]);
    assert_eq!(setup.send("two").await, [cost("About US$0.04"), done()]);
    setup.assistant.end_chat();
    assert_eq!(setup.send("three").await, [cost("About US$0.02"), done()]);
    assert_eq!(setup.words(), ["three"]);
}

#[tokio::test]
async fn a_failed_or_declined_turn_is_left_out_of_the_next_request() {
    let setup = setup([
        Reply::text("First."),
        reply(Vec::new(), Err(LlmError::Busy(Detail::new("529", &[])))),
        reply(Vec::new(), Ok(TurnEnd::Refused)),
        reply(Vec::new(), Ok(TurnEnd::CutOff)),
        Reply::text("Last."),
    ]);
    setup.send("one").await;
    assert_eq!(
        setup.send("two").await,
        [ChatEvent::Failed {
            error: "busy".to_string(),
            line: "Claude is busy. Try again in a minute.".to_string(),
            detail: Some("529".to_string()),
            resets: None,
        }]
    );
    assert_eq!(
        setup.send("three").await,
        [ChatEvent::Done {
            line: Some("Claude declined to answer that.".to_string()),
            kept: false,
        }]
    );
    assert_eq!(
        setup.send("four").await,
        [ChatEvent::Done {
            line: Some("The reply was cut off.".to_string()),
            kept: true,
        }]
    );
    setup.send("five").await;
    assert_eq!(setup.words(), ["one", "four", "five"]);
}

#[test]
fn every_failure_keeps_its_line_and_its_name() {
    let detail = Detail::default;
    let errors = [
        (LlmError::Network(detail()), "network"),
        (LlmError::KeyRefused(detail()), "key_refused"),
        (LlmError::Busy(detail()), "busy"),
        (LlmError::OutOfCredit(detail()), "out_of_credit"),
        (
            LlmError::PlanLimit {
                resets: Some("3:00 PM".to_string()),
                detail: detail(),
            },
            "plan_limit",
        ),
        (LlmError::ClaudeNotFound(detail()), "claude_not_found"),
        (LlmError::ClaudeSignedOut(detail()), "claude_signed_out"),
        (LlmError::ClaudeTooOld(detail()), "claude_too_old"),
        (LlmError::ClaudeNotLimited(detail()), "claude_not_limited"),
        (LlmError::TooLarge(detail()), "too_large"),
        (LlmError::ModelUnavailable(detail()), "model_unavailable"),
        (LlmError::Other(detail()), "other"),
    ];
    for (error, name) in errors {
        let ChatEvent::Failed {
            error: kind,
            line,
            resets,
            ..
        } = failed(&error)
        else {
            panic!("not a failure");
        };
        assert_eq!(kind, name);
        assert_eq!(line, error.to_string());
        assert_eq!(resets.is_some(), name == "plan_limit");
    }
}

/// Lets the running turn reach `Step::Hang`.
async fn until_said(setup: &Setup) {
    for _ in 0..500 {
        if !setup.events.lock().unwrap().is_empty() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("the turn said nothing");
}

fn hanging() -> Reply {
    reply(
        vec![Step::Say("Let me".to_string()), Step::Hang],
        Ok(TurnEnd::Done),
    )
}

/// Starts a turn that never finishes by itself, and returns its events after
/// `end` has ended it.
async fn interrupted(setup: &Setup, end: impl FnOnce(&Setup)) -> Vec<ChatEvent> {
    let (assistant, database, emit) = (
        setup.assistant.clone(),
        setup.database.clone(),
        setup.emit(),
    );
    let turn = tokio::spawn(async move {
        assistant
            .send(database, "slow".to_string(), no_files(), emit)
            .await
            .unwrap();
    });
    until_said(setup).await;
    end(setup);
    turn.await.unwrap();
    std::mem::take(&mut *setup.events.lock().unwrap())
}

#[tokio::test]
async fn stop_ends_the_turn_and_keeps_the_chat() {
    let setup = setup([Reply::text("First."), hanging(), Reply::text("Next.")]);
    setup.send("one").await;
    let events = interrupted(&setup, |setup| setup.assistant.stop()).await;
    assert_eq!(events.last(), Some(&ChatEvent::Stopped));
    setup.send("two").await;
    assert_eq!(setup.words(), ["one", "two"]);
}

#[tokio::test]
async fn new_chat_during_a_turn_drops_the_old_one() {
    let setup = setup([Reply::text("First."), hanging(), Reply::text("Next.")]);
    setup.send("one").await;
    let events = interrupted(&setup, |setup| setup.assistant.end_chat()).await;
    assert_eq!(events.last(), Some(&ChatEvent::Stopped));
    setup.send("two").await;
    assert_eq!(setup.words(), ["two"]);
}

#[tokio::test]
async fn a_second_message_waits_for_the_first_reply() {
    let setup = setup([hanging()]);
    let events = interrupted(&setup, |setup| {
        let mut second = Box::pin(setup.assistant.send(
            setup.database.clone(),
            "second".to_string(),
            no_files(),
            setup.emit(),
        ));
        let mut context = std::task::Context::from_waker(std::task::Waker::noop());
        let std::task::Poll::Ready(result) =
            std::future::Future::poll(second.as_mut(), &mut context)
        else {
            panic!("the second send waited");
        };
        assert_eq!(result.unwrap_err().message, "A reply is still on its way.");
        setup.assistant.stop();
    })
    .await;
    assert_eq!(events.last(), Some(&ChatEvent::Stopped));
}

#[tokio::test]
async fn another_database_starts_another_chat() {
    let setup = setup([Reply::text("Sample."), Reply::text("Other.")]);
    setup.send("about the sample").await;
    let other = path(&setup.dir, "Other.db");
    setup.database.new_file(&other).unwrap();
    setup.send("about the other").await;
    assert_eq!(setup.words(), ["about the other"]);
}

#[test]
fn a_lookup_after_the_database_changed_reads_nothing() {
    let setup = setup([]);
    let events = setup.events.clone();
    let lookups = Lookups {
        data: setup.database.clone(),
        database: setup.database.opening(),
        emit: setup.emit(),
        live: Arc::new(AtomicBool::new(true)),
        drafts: Arc::default(),
    };
    setup
        .database
        .new_file(&path(&setup.dir, "Other.db"))
        .unwrap();
    let answer = lookups.run(&ToolCall {
        name: "list_accounts".to_string(),
        input: json!({}),
    });
    assert!(answer.is_error);
    assert!(answer.content.contains("no longer open"));
    assert_eq!(events.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn a_switch_of_display_currency_is_said_with_the_next_message() {
    let setup = setup([Reply::text("a"), Reply::text("b"), Reply::text("c")]);
    setup.send("one").await;
    setup
        .database
        .with(|db| screens::set_dashboard_currency(db, "USD"))
        .unwrap();
    setup.send("two").await;
    setup.send("three").await;
    assert_eq!(
        setup.words(),
        ["one", "(The display currency is now USD.) | two", "three"]
    );
    let settings = setup.fake.requests().pop().unwrap().settings;
    assert!(settings.instructions.contains("display currency is CAD"));
}

#[test]
fn the_status_shows_the_choices_and_what_the_check_found() {
    let setup = setup([]);
    let status = setup.assistant.status(&setup.database).unwrap();
    assert_eq!(status.provider.as_deref(), Some("plan"));
    assert_eq!(status.claude, ClaudeState::Checking);
    assert_eq!(status.model, "claude-opus-5-6");
    assert_eq!(status.models.len(), 3);

    setup.assistant.check(&setup.database);
    let status = setup.assistant.status(&setup.database).unwrap();
    assert_eq!(status.claude, ClaudeState::Ready);
    assert_eq!(status.claude_path.as_deref(), Some("/opt/example/claude"));
}

#[tokio::test]
async fn a_key_is_saved_only_when_anthropic_accepts_it() {
    let dir = tempfile::tempdir().unwrap();
    let database = Database::new(Some(dir.path().to_path_buf()));
    database.new_file(&path(&dir, "Own.db")).unwrap();
    let refused = Assistant {
        key_answer: Err(LlmError::KeyRefused(Detail::default())),
        ..Assistant::default()
    };
    let error = refused.try_key(&database, "made-up-key").await.unwrap_err();
    assert_eq!(error.message, "Anthropic refused the API key.");
    assert!(!refused.status(&database).unwrap().api_key);

    let offline = Assistant {
        key_answer: Err(LlmError::Network(Detail::default())),
        ..Assistant::default()
    };
    let error = offline.try_key(&database, "made-up-key").await.unwrap_err();
    assert_eq!(
        error.message,
        "Couldn't reach Anthropic. The key wasn't saved."
    );
    assert_eq!(offline.saved_key(), Ok(None));
}

#[tokio::test]
async fn the_key_is_kept_out_of_the_status_and_can_be_removed() {
    let dir = tempfile::tempdir().unwrap();
    let database = Database::new(Some(dir.path().to_path_buf()));
    database.new_file(&path(&dir, "Own.db")).unwrap();
    let assistant = Assistant::default();
    assistant
        .try_key(&database, "  made-up-key  ")
        .await
        .unwrap();
    assert_eq!(assistant.saved_key(), Ok(Some("made-up-key".to_string())));
    let status = assistant.status(&database).unwrap();
    assert!(status.api_key);
    // Saving a key doesn't switch the connection by itself.
    assert_eq!(status.provider, None);
    let shown = serde_json::to_string(&status).unwrap();
    assert!(!shown.contains("made-up-key"));
    // Nor is it in the database file.
    let bytes = std::fs::read(dir.path().join("Own.db")).unwrap();
    assert!(!bytes.windows(11).any(|w| w == b"made-up-key"));

    assistant.remove_key().unwrap();
    assert!(!assistant.status(&database).unwrap().api_key);
}

#[tokio::test]
async fn with_no_key_saved_the_api_connection_sends_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let database = Arc::new(Database::new(Some(dir.path().to_path_buf())));
    database.new_file(&path(&dir, "Own.db")).unwrap();
    core::set_connection(dir.path(), core::Connection::ApiKey).unwrap();
    let events: Arc<Mutex<Vec<ChatEvent>>> = Arc::default();
    let kept = events.clone();
    Assistant::default()
        .send(
            database,
            "Hello".to_string(),
            no_files(),
            Arc::new(move |event| kept.lock().unwrap().push(event)),
        )
        .await
        .unwrap();
    let events = events.lock().unwrap();
    let [ChatEvent::Failed { error, .. }] = events.as_slice() else {
        panic!("{events:?}");
    };
    assert_eq!(error, "key_refused");
}

/// Checks and saves a key, as the command does.
trait TryKey {
    async fn try_key(&self, database: &Database, key: &str) -> ScreenResult<()>;
}

impl TryKey for Assistant {
    async fn try_key(&self, database: &Database, key: &str) -> ScreenResult<()> {
        self.accept_key(database, key).await?;
        self.store_key(key)
    }
}

/// A turn that drafts a made-up balance for a new account.
fn drafting(end: Result<TurnEnd, LlmError>) -> (Setup, Reply) {
    let setup = setup([]);
    let id = setup
        .database
        .with(|db| {
            let account_type = db.account_types()?[0].id;
            let account = Account::new("Drafted Example", account_type, Currency::CAD);
            db.write(|w| w.create_account(&account))?;
            Ok(account.id.to_string())
        })
        .unwrap();
    let draft = Step::Look(vec![ToolCall {
        name: "propose_entries".to_string(),
        input: json!({ "drafts": [
            { "account_id": id, "balance": { "amount": "250", "currency": "CAD" } }
        ] }),
    }]);
    (setup, reply(vec![draft], end))
}

fn with_reply(mut setup: Setup, reply: Reply) -> Setup {
    setup.fake = FakeProvider::new([reply]);
    setup.assistant = Arc::new(Assistant {
        provider: Some(Box::new(setup.fake.clone())),
        ..Assistant::default()
    });
    setup
}

fn card_of(events: &[ChatEvent]) -> Option<&DraftCard> {
    events.iter().find_map(|e| match e {
        ChatEvent::Drafts { card } => Some(card),
        _ => None,
    })
}

#[tokio::test]
async fn a_draft_is_saved_only_by_ok_and_only_once() {
    let (setup, reply) = drafting(Ok(TurnEnd::Done));
    let setup = with_reply(setup, reply);
    // How many entries the drafted account has.
    let count = |setup: &Setup| {
        setup
            .database
            .with(|db| {
                let accounts = db.accounts()?;
                let account = accounts.iter().find(|a| a.name == "Drafted Example");
                Ok(db.entries_for_account(account.unwrap().id)?.len())
            })
            .unwrap()
    };
    let before = count(&setup);
    let events = setup.send("Drafted Example has 250").await;
    let card = card_of(&events).expect("a card").clone();
    assert_eq!(card.state, CardState::Open);
    assert_eq!(card.rows[0].account_name, "Drafted Example");
    assert_eq!(events.last(), Some(&done()));
    assert_eq!(count(&setup), before);

    let picks = [DraftPick {
        row: 0,
        lines: Vec::new(),
    }];
    let saved = setup
        .assistant
        .save_drafts(&setup.database, card.id, &picks)
        .unwrap();
    assert_eq!(saved.state, CardState::Saved);
    assert_eq!(count(&setup), before + 1);
    assert!(
        setup
            .assistant
            .save_drafts(&setup.database, card.id, &picks)
            .is_err()
    );

    let undone = setup
        .assistant
        .undo_drafts(&setup.database, card.id)
        .unwrap();
    assert_eq!(undone.state, CardState::Undone);
    assert_eq!(count(&setup), before);

    setup.assistant.end_chat();
    let error = setup
        .assistant
        .undo_drafts(&setup.database, card.id)
        .unwrap_err();
    assert_eq!(error.message, OLD_CARD);
}

#[tokio::test]
async fn a_failed_turn_leaves_no_card() {
    let (setup, reply) = drafting(Err(LlmError::Network(Detail::default())));
    let setup = with_reply(setup, reply);
    let events = setup.send("Drafted Example has 250").await;
    assert!(card_of(&events).is_none());
    assert!(setup.assistant.lock().cards.is_empty());
}

#[tokio::test]
async fn a_newer_draft_takes_the_row_from_the_older_card() {
    let (setup, reply) = drafting(Ok(TurnEnd::Done));
    let mut setup = with_reply(setup, reply.clone());
    setup.fake = FakeProvider::new([reply.clone(), reply]);
    setup.assistant = Arc::new(Assistant {
        provider: Some(Box::new(setup.fake.clone())),
        ..Assistant::default()
    });
    let first = card_of(&setup.send("250").await).unwrap().clone();
    let events = setup.send("still 250").await;
    let older = events.iter().find_map(|e| match e {
        ChatEvent::Drafts { card } if card.id == first.id => Some(card.clone()),
        _ => None,
    });
    assert_eq!(older.unwrap().rows[0].blocked.as_deref(), Some(NEWER));
    let picks = [DraftPick {
        row: 0,
        lines: Vec::new(),
    }];
    let error = setup
        .assistant
        .save_drafts(&setup.database, first.id, &picks)
        .unwrap_err();
    assert_eq!(error.message, NEWER);
}

#[tokio::test]
async fn attached_files_reach_the_model_whole_and_stay_in_the_chat() {
    let setup = setup([Reply::text("Read."), Reply::text("Still here.")]);
    let statement = path(&setup.dir, "made-up.pdf");
    std::fs::write(&statement, b"%PDF made up").unwrap();
    let rows = path(&setup.dir, "made-up.csv");
    std::fs::write(&rows, b"name,amount\nExample,100.00").unwrap();
    let infos = attached(vec![statement.clone(), rows.clone()]).unwrap();
    assert_eq!(infos[0].name, "made-up.pdf");
    assert_eq!(infos[0].size, "12 bytes");
    assert_eq!(infos[1].path, rows);

    // A message may be files alone.
    let files = core::read_files(&[statement, rows]).unwrap();
    setup
        .assistant
        .send(
            setup.database.clone(),
            String::new(),
            std::future::ready(Ok(files)),
            setup.emit(),
        )
        .await
        .unwrap();
    setup.send("And now?").await;

    let request = setup.fake.requests().pop().unwrap();
    let Item::User(parts) = &request.conversation[0] else {
        panic!("no first message");
    };
    assert_eq!(
        parts,
        &[
            Part::File {
                name: "made-up.pdf".to_string(),
                media: Media::Pdf,
                bytes: b"%PDF made up".to_vec(),
            },
            Part::File {
                name: "made-up.csv".to_string(),
                media: Media::Text,
                bytes: b"name,amount\nExample,100.00".to_vec(),
            },
        ]
    );
}

#[test]
fn a_file_that_cannot_be_attached_is_refused_with_its_line() {
    let error = attached(vec!["/nowhere/made-up.xlsx".to_string()]).unwrap_err();
    assert_eq!(
        error.message,
        "made-up.xlsx isn't a PDF, CSV, text, PNG or JPEG file."
    );
}

#[tokio::test]
async fn stop_or_new_chat_while_the_files_are_read_sends_nothing() {
    for end in [Assistant::stop, Assistant::end_chat] {
        let setup = setup([Reply::text("Hello.")]);
        {
            let mut sending = Box::pin(setup.assistant.send(
                setup.database.clone(),
                "Read this".to_string(),
                std::future::pending(),
                setup.emit(),
            ));
            let mut context = std::task::Context::from_waker(std::task::Waker::noop());
            assert!(sending.as_mut().poll(&mut context).is_pending());
            end(&setup.assistant);
            sending.await.unwrap();
        }
        let events = std::mem::take(&mut *setup.events.lock().unwrap());
        assert_eq!(events, [ChatEvent::Stopped]);
        assert!(setup.fake.requests().is_empty());
        // The next message is taken.
        setup.send("again").await;
        assert_eq!(setup.words(), ["again"]);
    }
}

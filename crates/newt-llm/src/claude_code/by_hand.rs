//! A check against the real Claude Code, run by hand on a computer where it is
//! signed in with a plan. It sends a few made-up words to Anthropic and counts
//! toward the plan's limits.
//!
//! ```sh
//! cargo test -p newt-llm real_claude_code -- --ignored --nocapture
//! ```
//!
//! `NEWT_CLAUDE` picks the program and `NEWT_MODEL` the model.

use std::env;
use std::path::PathBuf;
use std::sync::Arc;

use serde_json::json;

use super::*;
use crate::{Tool, ToolAnswer, ToolCall};

struct MadeUp;

impl ToolRunner for MadeUp {
    fn run(&self, call: &ToolCall) -> ToolAnswer {
        println!("  lookup: {} {}", call.name, call.input);
        ToolAnswer {
            content: r#"{"net_worth":"1000.00","currency":"CAD"}"#.into(),
            is_error: false,
        }
    }
}

/// A one-page PDF and a 1x1 PNG, to see whether files are accepted.
const PDF: &[u8] = b"%PDF-1.4\n1 0 obj<</Type/Catalog/Pages 2 0 R>>endobj\n\
2 0 obj<</Type/Pages/Kids[3 0 R]/Count 1>>endobj\n\
3 0 obj<</Type/Page/Parent 2 0 R/MediaBox[0 0 200 200]/Contents 4 0 R/Resources<</Font<</F1 5 0 R>>>>>>endobj\n\
4 0 obj<</Length 44>>stream\nBT /F1 18 Tf 20 100 Td (Code word: maple) Tj ET\nendstream endobj\n\
5 0 obj<</Type/Font/Subtype/Type1/BaseFont/Helvetica>>endobj\n\
trailer<</Root 1 0 R>>\n%%EOF\n";
const PNG: &str = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8DwHwAFBQIAX8jx0gAAAABJRU5ErkJggg==";

#[tokio::test]
#[ignore = "talks to Anthropic through the real Claude Code"]
async fn real_claude_code() {
    let found = check(env::var_os("NEWT_CLAUDE").map(PathBuf::from));
    println!("check: {found:?}");
    let Found::Ready(program) = found else {
        panic!("Claude Code isn't ready");
    };
    let mut session = ClaudeCodeProvider::new(program).start(ChatSettings {
        model: env::var("NEWT_MODEL").unwrap_or_else(|_| "claude-opus-5-6".into()),
        instructions: "Answer only from lookup results, in one short sentence.".into(),
        tools: vec![Tool {
            name: "net_worth".into(),
            description: "The user's net worth today".into(),
            input_schema: json!({"type": "object", "properties": {}}),
        }],
    });
    let file = |name: &str, media, bytes| Part::File {
        name: name.into(),
        media,
        bytes,
    };
    let messages = [
        vec![Part::Text("What is my net worth?".into())],
        vec![Part::Text("And what did I just ask?".into())],
        vec![
            Part::Text("What is the code word in this file?".into()),
            file("made-up.pdf", Media::Pdf, PDF.to_vec()),
        ],
        vec![
            Part::Text("What colour is this one-pixel picture?".into()),
            file("made-up.png", Media::Png, STANDARD.decode(PNG).unwrap()),
        ],
    ];
    for message in messages {
        println!("> {message:?}");
        let (send, mut receive) = crate::unbounded_channel();
        let end = session.turn(message, Arc::new(MadeUp), send).await;
        while let Ok(event) = receive.try_recv() {
            if let Event::Text(text) = event {
                print!("{text}");
            }
        }
        match end {
            Ok(end) => println!("\n  {end:?}"),
            Err(error) => println!("\n  {error} ({:?})", error.detail()),
        }
    }
}

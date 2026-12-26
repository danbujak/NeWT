//! How the chat is connected and which model it uses (spec 039). The choices
//! belong to this computer, so they are kept in the app-data folder, in
//! `assistant.json`, and never in a database: one from someone else must not
//! be able to say which program NeWT runs. All functions take that folder.

use std::fs;
use std::io;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};

/// The file name inside the app-data folder.
pub const FILE: &str = "assistant.json";

#[derive(Default, Serialize, Deserialize)]
struct Stored {
    #[serde(default)]
    provider: Option<String>,
    #[serde(default)]
    model: Option<String>,
    #[serde(default)]
    claude_path: Option<String>,
}

fn io_error(path: &Path) -> impl FnOnce(io::Error) -> Error + '_ {
    move |source| Error::Io {
        path: path.display().to_string(),
        source,
    }
}

/// A missing or unreadable file means nothing is chosen.
fn load(dir: &Path) -> Stored {
    fs::read_to_string(dir.join(FILE))
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

fn change(dir: &Path, change: impl FnOnce(&mut Stored)) -> Result<()> {
    let mut stored = load(dir);
    change(&mut stored);
    fs::create_dir_all(dir).map_err(io_error(dir))?;
    let file = dir.join(FILE);
    let partial = dir.join(format!("{FILE}.partial"));
    let text = serde_json::to_string_pretty(&stored)
        .map_err(|e| Error::invalid("assistant", e.to_string()))?;
    fs::write(&partial, text).map_err(io_error(&partial))?;
    fs::rename(&partial, &file).map_err(io_error(&file))
}

/// The day the model prices were taken.
pub const PRICES_DATE: &str = "2026-12-26";

/// A model the user can choose.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Model {
    pub id: &'static str,
    pub name: &'static str,
    /// Its price in words, per million tokens.
    pub price: &'static str,
}

/// The models offered; the first is the default.
pub const MODELS: [Model; 3] = [
    Model {
        id: "claude-opus-5-6",
        name: "Claude Opus 5.6",
        price: "US$4 in, US$20 out",
    },
    Model {
        id: "claude-sonnet-5-6",
        name: "Claude Sonnet 5.6",
        price: "US$2 in, US$10 out",
    },
    Model {
        id: "claude-haiku-5-5",
        name: "Claude Haiku 5.5",
        price: "US$0.10 in, US$0.50 out (prompts up to 100K tokens)",
    },
];

/// How the chat reaches Claude.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Connection {
    /// The user's Claude plan, through their own Claude Code.
    Plan,
    /// The user's own API key.
    ApiKey,
}

impl Connection {
    pub fn key(self) -> &'static str {
        match self {
            Connection::Plan => "plan",
            Connection::ApiKey => "api_key",
        }
    }

    pub fn from_key(key: &str) -> Option<Connection> {
        match key {
            "plan" => Some(Connection::Plan),
            "api_key" => Some(Connection::ApiKey),
            _ => None,
        }
    }
}

/// The chosen connection, or `None` before the user has chosen.
pub fn connection(dir: &Path) -> Option<Connection> {
    load(dir)
        .provider
        .and_then(|key| Connection::from_key(&key))
}

pub fn set_connection(dir: &Path, connection: Connection) -> Result<()> {
    change(dir, |s| s.provider = Some(connection.key().to_string()))
}

/// The chosen model; the default until one is chosen, or when the saved one is
/// no longer offered.
pub fn model(dir: &Path) -> Model {
    let saved = load(dir).model;
    MODELS
        .into_iter()
        .find(|m| Some(m.id) == saved.as_deref())
        .unwrap_or(MODELS[0])
}

pub fn set_model(dir: &Path, id: &str) -> Result<()> {
    if !MODELS.iter().any(|m| m.id == id) {
        return Err(Error::invalid("model", "this model isn't offered"));
    }
    change(dir, |s| s.model = Some(id.to_string()))
}

/// The Claude Code file the user picked, if any.
pub fn claude_path(dir: &Path) -> Option<String> {
    load(dir).claude_path
}

pub fn set_claude_path(dir: &Path, path: Option<&str>) -> Result<()> {
    change(dir, |s| s.claude_path = path.map(str::to_string))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn choices_start_unset_and_are_remembered() {
        let dir = tempfile::tempdir().unwrap();
        let dir = dir.path();
        assert_eq!(connection(dir), None);
        assert_eq!(model(dir).id, "claude-opus-5-6");
        assert_eq!(claude_path(dir), None);

        set_connection(dir, Connection::Plan).unwrap();
        set_model(dir, "claude-haiku-5-5").unwrap();
        set_claude_path(dir, Some("/opt/example/claude")).unwrap();
        assert_eq!(connection(dir), Some(Connection::Plan));
        set_connection(dir, Connection::ApiKey).unwrap();
        assert_eq!(connection(dir), Some(Connection::ApiKey));
        assert_eq!(model(dir).id, "claude-haiku-5-5");
        assert_eq!(claude_path(dir).as_deref(), Some("/opt/example/claude"));

        assert!(set_model(dir, "claude-other").is_err());
        set_claude_path(dir, None).unwrap();
        assert_eq!(claude_path(dir), None);
    }
}

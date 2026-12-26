//! How the chat is connected and which model it uses (spec 039). The choices
//! belong to this computer, so they are kept in `local_settings`.

use crate::db::Db;
use crate::error::{Error, Result};
use crate::store::Queries;

const PROVIDER_KEY: &str = "assistant_provider";
const MODEL_KEY: &str = "assistant_model";
const CLAUDE_PATH_KEY: &str = "assistant_claude_path";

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
pub fn connection(db: &Db) -> Result<Option<Connection>> {
    Ok(db
        .local_setting(PROVIDER_KEY)?
        .and_then(|key| Connection::from_key(&key)))
}

pub fn set_connection(db: &mut Db, connection: Connection) -> Result<()> {
    db.write(|w| w.set_local_setting(PROVIDER_KEY, connection.key()))
}

/// The chosen model; the default until one is chosen, or when the saved one is
/// no longer offered.
pub fn model(db: &Db) -> Result<Model> {
    let saved = db.local_setting(MODEL_KEY)?;
    Ok(MODELS
        .into_iter()
        .find(|m| Some(m.id) == saved.as_deref())
        .unwrap_or(MODELS[0]))
}

pub fn set_model(db: &mut Db, id: &str) -> Result<()> {
    if !MODELS.iter().any(|m| m.id == id) {
        return Err(Error::invalid("model", "this model isn't offered"));
    }
    db.write(|w| w.set_local_setting(MODEL_KEY, id))
}

/// The Claude Code file the user picked, if any.
pub fn claude_path(db: &Db) -> Result<Option<String>> {
    db.local_setting(CLAUDE_PATH_KEY)
}

pub fn set_claude_path(db: &mut Db, path: Option<&str>) -> Result<()> {
    match path {
        Some(path) => db.write(|w| w.set_local_setting(CLAUDE_PATH_KEY, path)),
        None => db.write(|w| w.delete_local_setting(CLAUDE_PATH_KEY)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn choices_start_unset_and_are_remembered() {
        let mut db = Db::open_in_memory().unwrap();
        assert_eq!(connection(&db).unwrap(), None);
        assert_eq!(model(&db).unwrap().id, "claude-opus-5-6");
        assert_eq!(claude_path(&db).unwrap(), None);

        set_connection(&mut db, Connection::Plan).unwrap();
        set_model(&mut db, "claude-haiku-5-5").unwrap();
        set_claude_path(&mut db, Some("/opt/example/claude")).unwrap();
        assert_eq!(connection(&db).unwrap(), Some(Connection::Plan));
        set_connection(&mut db, Connection::ApiKey).unwrap();
        assert_eq!(connection(&db).unwrap(), Some(Connection::ApiKey));
        assert_eq!(model(&db).unwrap().id, "claude-haiku-5-5");
        assert_eq!(
            claude_path(&db).unwrap().as_deref(),
            Some("/opt/example/claude")
        );

        assert!(set_model(&mut db, "claude-other").is_err());
        set_claude_path(&mut db, None).unwrap();
        assert_eq!(claude_path(&db).unwrap(), None);
    }
}

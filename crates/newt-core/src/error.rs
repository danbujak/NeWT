//! The errors `newt-core` returns.

use crate::money::Currency;

/// Everything that can go wrong in the core.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// A value broke one of the rules in spec 001 ("Rules the core enforces").
    /// `field` names what was wrong, so a screen can show the message beside it.
    #[error("{field}: {message}")]
    Invalid {
        field: &'static str,
        message: String,
    },

    /// Two amounts in different currencies were added together.
    #[error("cannot combine {left} and {right} amounts without converting one of them")]
    CurrencyMismatch { left: Currency, right: Currency },

    /// Amounts couldn't be converted because no FX rate is stored on or
    /// before `date` for these pairs (in either direction). NeWT never guesses
    /// a rate.
    #[error("no FX rate on or before {date} for {}", format_pairs(.pairs))]
    MissingFxRates {
        date: chrono::NaiveDate,
        /// `(from, to)` pairs, sorted, without duplicates.
        pairs: Vec<(Currency, Currency)>,
    },

    /// The record asked for doesn't exist, or has been deleted.
    #[error("no live {table} with id {id}")]
    NotFound { table: &'static str, id: String },

    /// The spreadsheet or the import map couldn't be read or doesn't fit.
    #[error("import: {0}")]
    Import(String),

    /// An FX rate couldn't be fetched from the Bank of Canada (spec 009). The
    /// rate has to be typed instead; nothing was saved.
    #[error(transparent)]
    Fetch(crate::fx::FetchError),

    /// Converting an older database to holdings would have changed a figure
    /// (spec 027), so nothing was saved.
    #[error(
        "NeWT couldn't update this database and left your data as it was: {0}. The previous version of NeWT still opens it."
    )]
    Conversion(String),

    /// The database file was written by a newer version of NeWT.
    #[error(
        "this database is at schema version {found}, but this version of NeWT only knows up to {known}: update NeWT"
    )]
    SchemaTooNew { found: i64, known: i64 },

    /// The file picked to restore from isn't a SQLite file, or isn't a NeWT
    /// database (spec 008).
    #[error("This file isn't a NeWT backup")]
    NotABackup,

    /// The file picked to restore from is a NeWT database, but SQLite found it
    /// damaged.
    #[error("This backup is damaged")]
    BackupDamaged,

    /// The backup was made by a newer version of NeWT.
    #[error("This backup was made by a newer version of NeWT. Update NeWT, then restore it.")]
    BackupTooNew { found: i64, known: i64 },

    /// A file or folder could not be read or written.
    #[error("{path}: {source}")]
    Io {
        path: String,
        source: std::io::Error,
    },

    /// A stored value could not be read back (the file was changed outside NeWT).
    #[error("stored data is corrupt: {0}")]
    Corrupt(String),

    #[error("database error: {0}")]
    Sqlite(#[from] rusqlite::Error),

    #[error("could not encode the change log: {0}")]
    Json(#[from] serde_json::Error),
}

fn format_pairs(pairs: &[(Currency, Currency)]) -> String {
    pairs
        .iter()
        .map(|(from, to)| format!("{from} to {to}"))
        .collect::<Vec<_>>()
        .join(", ")
}

impl Error {
    pub(crate) fn invalid(field: &'static str, message: impl Into<String>) -> Self {
        Error::Invalid {
            field,
            message: message.into(),
        }
    }

    pub(crate) fn not_found(table: &'static str, id: impl ToString) -> Self {
        Error::NotFound {
            table,
            id: id.to_string(),
        }
    }
}

pub type Result<T, E = Error> = std::result::Result<T, E>;

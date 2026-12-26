//! Why a turn failed. Each variant's message is the line the pane shows.

use std::fmt;

/// The most characters a [`Detail`] keeps.
const DETAIL_LIMIT: usize = 2000;

/// The API's or Claude Code's own words about an error, shown behind
/// "Details…". It can only be made through [`Detail::new`], which removes
/// secrets, so an error can't carry the API key or a token.
#[derive(Clone, PartialEq, Eq, Default)]
pub struct Detail(String);

impl Detail {
    /// `secrets` are the values in use that must not show, such as the API key
    /// or the lookup server's token. Anything shaped like an Anthropic key is
    /// removed too.
    pub fn new(text: &str, secrets: &[&str]) -> Self {
        let mut clean = text.to_string();
        for secret in secrets.iter().filter(|s| !s.is_empty()) {
            clean = clean.replace(secret, "[removed]");
        }
        clean = remove_keys(&clean);
        Detail(clean.chars().take(DETAIL_LIMIT).collect())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

fn remove_keys(text: &str) -> String {
    const PREFIX: &str = "sk-ant-";
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find(PREFIX) {
        out.push_str(&rest[..at]);
        out.push_str("[removed]");
        rest = rest[at + PREFIX.len()..]
            .trim_start_matches(|c: char| c.is_ascii_alphanumeric() || c == '-' || c == '_');
    }
    out.push_str(rest);
    out
}

impl fmt::Debug for Detail {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(&self.0, f)
    }
}

/// The error lines of spec 039. A declined, cut off or too long turn is not an
/// error but a [`TurnEnd`](crate::TurnEnd).
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum LlmError {
    #[error("Couldn't reach Anthropic.")]
    Network(Detail),
    #[error("Anthropic refused the API key.")]
    KeyRefused(Detail),
    #[error("Claude is busy. Try again in a minute.")]
    Busy(Detail),
    #[error("Your Anthropic account is out of credit or at its limit.")]
    OutOfCredit(Detail),
    /// `resets` is the time the limit resets, as it should be shown.
    #[error("Your Claude plan's limit is reached.")]
    PlanLimit {
        resets: Option<String>,
        detail: Detail,
    },
    #[error("Claude Code isn't installed.")]
    ClaudeNotFound(Detail),
    #[error("Claude Code isn't signed in with a Claude plan.")]
    ClaudeSignedOut(Detail),
    #[error("Update Claude Code, then try again.")]
    ClaudeTooOld(Detail),
    #[error("Claude Code couldn't be limited to NeWT's lookups.")]
    ClaudeNotLimited(Detail),
    #[error("This chat is too large to send. Start a new chat.")]
    TooLarge(Detail),
    #[error("This model isn't available. Choose another in Settings.")]
    ModelUnavailable(Detail),
    /// Anything no other line fits.
    #[error("Something went wrong with the chat.")]
    Other(Detail),
}

impl LlmError {
    /// The text behind "Details…", if there is any.
    pub fn detail(&self) -> Option<&str> {
        let detail = match self {
            LlmError::Network(d)
            | LlmError::KeyRefused(d)
            | LlmError::Busy(d)
            | LlmError::OutOfCredit(d)
            | LlmError::PlanLimit { detail: d, .. }
            | LlmError::ClaudeNotFound(d)
            | LlmError::ClaudeSignedOut(d)
            | LlmError::ClaudeTooOld(d)
            | LlmError::ClaudeNotLimited(d)
            | LlmError::TooLarge(d)
            | LlmError::ModelUnavailable(d)
            | LlmError::Other(d) => d,
        };
        Some(detail.as_str()).filter(|s| !s.is_empty())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detail_never_holds_a_secret() {
        let detail = Detail::new(
            "bad key sk-ant-api03-AbC_123-x, token tok-42; again sk-ant-zzz.",
            &["tok-42", ""],
        );
        assert_eq!(
            detail.as_str(),
            "bad key [removed], token [removed]; again [removed]."
        );
    }

    #[test]
    fn detail_is_cut_to_its_limit_after_secrets_are_removed() {
        let long = format!("{}secret-value", "é".repeat(DETAIL_LIMIT - 3));
        let detail = Detail::new(&long, &["secret-value"]);
        assert_eq!(detail.as_str().chars().count(), DETAIL_LIMIT);
        assert!(!detail.as_str().contains("sec"));
    }

    #[test]
    fn an_empty_detail_is_none() {
        assert_eq!(LlmError::Busy(Detail::default()).detail(), None);
        let error = LlmError::Other(Detail::new("status 418", &[]));
        assert_eq!(error.detail(), Some("status 418"));
    }
}

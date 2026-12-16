//! DLP tokenization and bounded-buffer error codes.

use std::fmt;

/// Errors carry no input, key, token, session identity or parser detail.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TokenError {
    Unavailable,
    ContextUnavailable,
    CapacityExceeded,
    TokenCollision,
    LiteralCollision,
    RedactionFailed,
}

impl TokenError {
    pub fn code(self) -> &'static str {
        match self {
            Self::Unavailable => "dlp_unavailable",
            Self::ContextUnavailable => "dlp_context_unavailable",
            Self::CapacityExceeded => "dlp_capacity_exceeded",
            Self::TokenCollision => "dlp_token_collision",
            Self::LiteralCollision => "dlp_literal_collision",
            Self::RedactionFailed => "dlp_redaction_failed",
        }
    }
}

impl fmt::Display for TokenError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.code())
    }
}

impl std::error::Error for TokenError {}

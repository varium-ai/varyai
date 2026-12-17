use std::fmt;

use serde::{Deserialize, Serialize};

/// Error returned when an unrecognized Agent identifier is parsed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnknownAgentIdError {
    raw: String,
}

impl UnknownAgentIdError {
    pub fn new(raw: impl Into<String>) -> Self {
        let mut sanitized = raw.into();
        if sanitized.len() > 64 {
            let mut boundary = 64;
            while boundary > 0 && !sanitized.is_char_boundary(boundary) {
                boundary -= 1;
            }
            sanitized.truncate(boundary);
        }
        Self { raw: sanitized }
    }

    pub fn raw(&self) -> &str {
        &self.raw
    }
}

impl fmt::Display for UnknownAgentIdError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "unknown agent id: '{}'", self.raw)
    }
}

impl std::error::Error for UnknownAgentIdError {}

/// Sanitized, structured error categories returned by Agent plugin adapters.
///
/// Plugins must never embed credentials, matched sensitive plaintext, private
/// local paths, or raw tool inputs in client-facing errors.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PluginErrorKind {
    Conflict,
    PermissionDenied,
    InvalidConfig,
    NoModelsAvailable,
    ConsentRequired,
    BridgePending,
    BridgeUnavailable,
    ActiveSessionLocked,
    StaleReference,
    Unsupported,
    Internal,
}

impl PluginErrorKind {
    /// Canonical i18n message key for frontend display.
    pub const fn i18n_key(self) -> &'static str {
        match self {
            Self::Conflict => "agentConnections.conflict",
            Self::PermissionDenied => "agentConnections.permissionDenied",
            Self::InvalidConfig => "agentConnections.invalidConfig",
            Self::NoModelsAvailable => "agentConnections.noModels",
            Self::ConsentRequired => "agentConnections.modelControlConsent",
            Self::BridgePending => "agentConnections.bridgePending",
            Self::BridgeUnavailable => "agentConnections.failed",
            Self::ActiveSessionLocked => "sessionHistory.activeSession",
            Self::StaleReference => "sessionHistory.changed",
            Self::Unsupported => "agentConnections.unsupported",
            Self::Internal => "agentConnections.failed",
        }
    }

    /// Whether the operation may safely be retried after transient conditions clear.
    pub const fn is_retryable(self) -> bool {
        matches!(
            self,
            Self::BridgePending | Self::BridgeUnavailable | Self::ActiveSessionLocked
        )
    }
}

/// Sanitized plugin error carrying only a structured category and safe reason code.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginError {
    pub kind: PluginErrorKind,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason_code: Option<&'static str>,
}

impl PluginError {
    pub const fn new(kind: PluginErrorKind) -> Self {
        Self {
            kind,
            reason_code: None,
        }
    }

    pub const fn with_reason(kind: PluginErrorKind, reason_code: &'static str) -> Self {
        Self {
            kind,
            reason_code: Some(reason_code),
        }
    }

    pub const fn i18n_key(&self) -> &'static str {
        self.kind.i18n_key()
    }
}

impl fmt::Display for PluginError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.reason_code {
            Some(code) => write!(f, "{} ({code})", self.kind.i18n_key()),
            None => f.write_str(self.kind.i18n_key()),
        }
    }
}

impl std::error::Error for PluginError {}

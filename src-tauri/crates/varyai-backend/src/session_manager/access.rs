//! Canonical Agent identity enum shared across the backend and session-history crates.
use serde::{Deserialize, Serialize};

#[derive(Debug, Copy, Clone, Hash, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Agent {
    Codex,
    Claude,
    Opencode,
    Grok,
    Pi,
    Omp,
    #[serde(rename = "claude-desktop")]
    ClaudeDesktop,
    Gemini,
    Hermes,
    Openclaw,
    Qoder,
    Workbuddy,
    #[serde(rename = "workbuddy-ai")]
    WorkbuddyAi,
    Trae,
    #[serde(rename = "trae-intl")]
    TraeIntl,
    #[serde(rename = "deepseek-harness")]
    DeepseekHarness,
    DoubaoWork,
    Kimi,
    Qwen,
    Zcode,
    T3code,
    Bosagent,
}

impl Agent {
    pub const ALL: [Self; 22] = [
        Self::Codex,
        Self::Claude,
        Self::Opencode,
        Self::Grok,
        Self::Pi,
        Self::Omp,
        Self::ClaudeDesktop,
        Self::Gemini,
        Self::Hermes,
        Self::Openclaw,
        Self::Qoder,
        Self::Workbuddy,
        Self::WorkbuddyAi,
        Self::Trae,
        Self::TraeIntl,
        Self::DeepseekHarness,
        Self::DoubaoWork,
        Self::Kimi,
        Self::Qwen,
        Self::Zcode,
        Self::T3code,
        Self::Bosagent,
    ];

    pub fn gateway_id(self) -> &'static str {
        match self {
            Self::Codex => "codex",
            Self::Claude => "claude",
            Self::Opencode => "opencode",
            Self::Grok => "grokbuild",
            Self::Pi => "pi",
            Self::Omp => "omp",
            Self::ClaudeDesktop => "claude-desktop",
            Self::Gemini => "gemini",
            Self::Hermes => "hermes",
            Self::Openclaw => "openclaw",
            Self::Qoder => "qoder",
            Self::Workbuddy => "workbuddy",
            Self::WorkbuddyAi => "workbuddy-ai",
            Self::Trae => "trae",
            Self::TraeIntl => "trae-intl",
            Self::DeepseekHarness => "deepseek-harness",
            Self::DoubaoWork => "doubaowork",
            Self::Kimi => "kimi",
            Self::Qwen => "qwen",
            Self::Zcode => "zcode",
            Self::T3code => "t3code",
            Self::Bosagent => "bosagent",
        }
    }
}

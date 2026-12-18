use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::error::UnknownAgentIdError;
use crate::{spec_by_id, AgentSpec};

/// Lifecycle state of an Agent identity in Vary AI.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum AgentLifecycle {
    /// Actively managed in the Agent connections workspace.
    Active,
    /// Exposed in conversation history only (e.g., external `omp`).
    HistoryOnly,
    /// Retained for historical DB/usage/proxy records, outside Agent management (e.g., `glm`).
    LegacyReadOnly,
}

/// Canonical identifier for every Agent known to Vary AI.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum AgentId {
    Claude,
    ClaudeDesktop,
    Codex,
    Gemini,
    GrokBuild,
    OpenCode,
    OpenClaw,
    Hermes,
    Pi,
    Omp,
    WorkBuddy,
    WorkBuddyAi,
    Qoder,
    DoubaoWork,
    Trae,
    TraeIntl,
    Kimi,
    Qwen,
    ZCode,
    DeepSeekHarness,
    Glm,
    T3Code,
    BosAgent,
}

impl AgentId {
    /// Complete ordered list of every known Agent identity.
    pub const ALL: [Self; 23] = [
        Self::Claude,
        Self::ClaudeDesktop,
        Self::Codex,
        Self::Gemini,
        Self::GrokBuild,
        Self::OpenCode,
        Self::OpenClaw,
        Self::Hermes,
        Self::Pi,
        Self::Omp,
        Self::WorkBuddy,
        Self::WorkBuddyAi,
        Self::Qoder,
        Self::DoubaoWork,
        Self::Trae,
        Self::TraeIntl,
        Self::Kimi,
        Self::Qwen,
        Self::ZCode,
        Self::DeepSeekHarness,
        Self::Glm,
        Self::T3Code,
        Self::BosAgent,
    ];

    /// Canonical wire/storage string for this Agent.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Claude => "claude",
            Self::ClaudeDesktop => "claude-desktop",
            Self::Codex => "codex",
            Self::Gemini => "gemini",
            Self::GrokBuild => "grokbuild",
            Self::OpenCode => "opencode",
            Self::OpenClaw => "openclaw",
            Self::Hermes => "hermes",
            Self::Pi => "pi",
            Self::Omp => "omp",
            Self::WorkBuddy => "workbuddy",
            Self::WorkBuddyAi => "workbuddy-ai",
            Self::Qoder => "qoder",
            Self::DoubaoWork => "doubaowork",
            Self::Trae => "trae",
            Self::TraeIntl => "trae-intl",
            Self::Kimi => "kimi",
            Self::Qwen => "qwen",
            Self::ZCode => "zcode",
            Self::DeepSeekHarness => "deepseek-harness",
            Self::Glm => "glm",
            Self::T3Code => "t3code",
            Self::BosAgent => "bosagent",
        }
    }

    /// Parse a canonical identifier or any supported legacy alias.
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "claude" => Some(Self::Claude),
            "claude-desktop" | "claude_desktop" | "claudedesktop" => Some(Self::ClaudeDesktop),
            "codex" => Some(Self::Codex),
            "gemini" => Some(Self::Gemini),
            "grokbuild" | "grok-build" | "grok_build" | "grok" => Some(Self::GrokBuild),
            "opencode" => Some(Self::OpenCode),
            "openclaw" => Some(Self::OpenClaw),
            "hermes" => Some(Self::Hermes),
            "pi" => Some(Self::Pi),
            "omp" => Some(Self::Omp),
            "workbuddy" => Some(Self::WorkBuddy),
            "workbuddy-ai" | "workbuddy_ai" => Some(Self::WorkBuddyAi),
            "qoder" | "qoder-cn" => Some(Self::Qoder),
            "doubaowork" => Some(Self::DoubaoWork),
            "trae" => Some(Self::Trae),
            "trae-intl" | "trae_intl" => Some(Self::TraeIntl),
            "kimi" => Some(Self::Kimi),
            "qwen" => Some(Self::Qwen),
            "zcode" => Some(Self::ZCode),
            "deepseek-harness" | "deepseek_harness" => Some(Self::DeepSeekHarness),
            "glm" => Some(Self::Glm),
            "t3code" | "t3-code" => Some(Self::T3Code),
            "bosagent" => Some(Self::BosAgent),
            _ => None,
        }
    }

    /// Return the static specification entry for this Agent.
    pub fn spec(self) -> &'static AgentSpec {
        spec_by_id(self)
    }

    /// Return the lifecycle state for this Agent.
    pub fn lifecycle(self) -> AgentLifecycle {
        self.spec().lifecycle
    }
}

impl fmt::Display for AgentId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for AgentId {
    type Err = UnknownAgentIdError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Self::parse(s).ok_or_else(|| UnknownAgentIdError::new(s))
    }
}

impl Serialize for AgentId {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for AgentId {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let raw = String::deserialize(deserializer)?;
        Self::parse(&raw).ok_or_else(|| serde::de::Error::custom(UnknownAgentIdError::new(raw)))
    }
}

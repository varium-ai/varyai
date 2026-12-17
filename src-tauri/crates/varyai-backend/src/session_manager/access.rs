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

    /// Convert to the unified canonical [`varyai_agent_spec::AgentId`].
    pub const fn agent_id(self) -> varyai_agent_spec::AgentId {
        match self {
            Self::Codex => varyai_agent_spec::AgentId::Codex,
            Self::Claude => varyai_agent_spec::AgentId::Claude,
            Self::Opencode => varyai_agent_spec::AgentId::OpenCode,
            Self::Grok => varyai_agent_spec::AgentId::GrokBuild,
            Self::Pi => varyai_agent_spec::AgentId::Pi,
            Self::Omp => varyai_agent_spec::AgentId::Omp,
            Self::ClaudeDesktop => varyai_agent_spec::AgentId::ClaudeDesktop,
            Self::Gemini => varyai_agent_spec::AgentId::Gemini,
            Self::Hermes => varyai_agent_spec::AgentId::Hermes,
            Self::Openclaw => varyai_agent_spec::AgentId::OpenClaw,
            Self::Qoder => varyai_agent_spec::AgentId::Qoder,
            Self::Workbuddy => varyai_agent_spec::AgentId::WorkBuddy,
            Self::WorkbuddyAi => varyai_agent_spec::AgentId::WorkBuddyAi,
            Self::Trae => varyai_agent_spec::AgentId::Trae,
            Self::TraeIntl => varyai_agent_spec::AgentId::TraeIntl,
            Self::DeepseekHarness => varyai_agent_spec::AgentId::DeepSeekHarness,
            Self::DoubaoWork => varyai_agent_spec::AgentId::DoubaoWork,
            Self::Kimi => varyai_agent_spec::AgentId::Kimi,
            Self::Qwen => varyai_agent_spec::AgentId::Qwen,
            Self::Zcode => varyai_agent_spec::AgentId::ZCode,
            Self::T3code => varyai_agent_spec::AgentId::T3Code,
            Self::Bosagent => varyai_agent_spec::AgentId::BosAgent,
        }
    }
}

impl From<Agent> for varyai_agent_spec::AgentId {
    fn from(agent: Agent) -> Self {
        agent.agent_id()
    }
}

impl TryFrom<varyai_agent_spec::AgentId> for Agent {
    type Error = varyai_agent_spec::PluginError;

    fn try_from(id: varyai_agent_spec::AgentId) -> Result<Self, Self::Error> {
        match id {
            varyai_agent_spec::AgentId::Codex => Ok(Self::Codex),
            varyai_agent_spec::AgentId::Claude => Ok(Self::Claude),
            varyai_agent_spec::AgentId::OpenCode => Ok(Self::Opencode),
            varyai_agent_spec::AgentId::GrokBuild => Ok(Self::Grok),
            varyai_agent_spec::AgentId::Pi => Ok(Self::Pi),
            varyai_agent_spec::AgentId::Omp => Ok(Self::Omp),
            varyai_agent_spec::AgentId::ClaudeDesktop => Ok(Self::ClaudeDesktop),
            varyai_agent_spec::AgentId::Gemini => Ok(Self::Gemini),
            varyai_agent_spec::AgentId::Hermes => Ok(Self::Hermes),
            varyai_agent_spec::AgentId::OpenClaw => Ok(Self::Openclaw),
            varyai_agent_spec::AgentId::Qoder => Ok(Self::Qoder),
            varyai_agent_spec::AgentId::WorkBuddy => Ok(Self::Workbuddy),
            varyai_agent_spec::AgentId::WorkBuddyAi => Ok(Self::WorkbuddyAi),
            varyai_agent_spec::AgentId::Trae => Ok(Self::Trae),
            varyai_agent_spec::AgentId::TraeIntl => Ok(Self::TraeIntl),
            varyai_agent_spec::AgentId::DeepSeekHarness => Ok(Self::DeepseekHarness),
            varyai_agent_spec::AgentId::DoubaoWork => Ok(Self::DoubaoWork),
            varyai_agent_spec::AgentId::Kimi => Ok(Self::Kimi),
            varyai_agent_spec::AgentId::Qwen => Ok(Self::Qwen),
            varyai_agent_spec::AgentId::ZCode => Ok(Self::Zcode),
            varyai_agent_spec::AgentId::T3Code => Ok(Self::T3code),
            varyai_agent_spec::AgentId::BosAgent => Ok(Self::Bosagent),
            varyai_agent_spec::AgentId::Glm => Err(varyai_agent_spec::PluginError::with_reason(
                varyai_agent_spec::PluginErrorKind::Unsupported,
                "legacy_agent_not_in_history",
            )),
        }
    }
}

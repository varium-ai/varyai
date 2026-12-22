//! Static, lock-free security audit and built-in tool schema specifications.

use crate::AgentId;

/// Parameter inspection strategy for a built-in native tool schema entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolFieldRule {
    /// Fixed required string parameter name (e.g. `"command"`, `"cmd"`, `"file_path"`).
    Static(&'static str),
    /// Gemini `web_fetch` selects `"prompt"` when declared required, otherwise `"url"`.
    GeminiWebFetch,
}

/// Semantic risk-analysis category for a trusted built-in native tool.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolSemanticKind {
    Shell(&'static str),
    Read(&'static str),
    Write(&'static str),
    GeminiReplace,
    Delete(&'static str),
    Network(&'static str),
    GeminiFetch,
    Patch,
}

/// Outbound request tool-catalog parsing style for an Agent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolCatalogStyle {
    /// Standard OpenAI / Anthropic / Gemini tool declarations.
    Standard,
    /// Codex declarations: `function.name` fallback, trimmed duplicate counting, `parameters`-only schema.
    CodexParametersOnly,
}

/// Client-specific runtime notice envelope appended after authored user turns.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RuntimeNoticePolicy {
    /// No client-appended user-role runtime notices.
    None,
    /// `<system-reminder>...</system-reminder>` blocks only (e.g. Kimi).
    SystemReminder,
    /// DeepSeek Harness runtime context snapshots plus `<system-reminder>` blocks.
    DeepSeekHarness,
    /// OpenClaw `OpenClaw runtime context:\n...\nEnd OpenClaw runtime context.` blocks.
    OpenClawContext,
}

/// Native client-report tool schema descriptor (non-proxy execution reports).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReportToolSchema {
    pub schema_id: &'static str,
    pub tool_name: &'static str,
    pub semantic: ToolSemanticKind,
}

/// Static mapping from a native client tool name to its outbound validation rule and risk semantics.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ToolRiskSchemaEntry {
    pub tool_name: &'static str,
    /// Outbound proxy tool-catalog validation rule (`None` for native-hook or custom-call-only tools).
    pub field: Option<ToolFieldRule>,
    /// Semantic risk-analysis category (`None` preserves Unknown evaluation).
    pub semantic: Option<ToolSemanticKind>,
}

const CLAUDE_TOOL_SCHEMAS: &[ToolRiskSchemaEntry] = &[
    ToolRiskSchemaEntry {
        tool_name: "Bash",
        field: Some(ToolFieldRule::Static("command")),
        semantic: Some(ToolSemanticKind::Shell("command")),
    },
    ToolRiskSchemaEntry {
        tool_name: "PowerShell",
        field: Some(ToolFieldRule::Static("command")),
        semantic: Some(ToolSemanticKind::Shell("command")),
    },
    ToolRiskSchemaEntry {
        tool_name: "Read",
        field: Some(ToolFieldRule::Static("file_path")),
        semantic: Some(ToolSemanticKind::Read("file_path")),
    },
    ToolRiskSchemaEntry {
        tool_name: "Write",
        field: Some(ToolFieldRule::Static("file_path")),
        semantic: Some(ToolSemanticKind::Write("file_path")),
    },
    ToolRiskSchemaEntry {
        tool_name: "Edit",
        field: Some(ToolFieldRule::Static("file_path")),
        semantic: Some(ToolSemanticKind::Write("file_path")),
    },
    ToolRiskSchemaEntry {
        tool_name: "WebFetch",
        field: Some(ToolFieldRule::Static("url")),
        semantic: Some(ToolSemanticKind::Network("url")),
    },
];

const CODEX_TOOL_SCHEMAS: &[ToolRiskSchemaEntry] = &[
    ToolRiskSchemaEntry {
        tool_name: "exec_command",
        field: Some(ToolFieldRule::Static("cmd")),
        semantic: Some(ToolSemanticKind::Shell("cmd")),
    },
    ToolRiskSchemaEntry {
        tool_name: "shell_command",
        field: Some(ToolFieldRule::Static("command")),
        semantic: Some(ToolSemanticKind::Shell("command")),
    },
    ToolRiskSchemaEntry {
        tool_name: "shell",
        field: Some(ToolFieldRule::Static("command")),
        semantic: Some(ToolSemanticKind::Shell("command")),
    },
    ToolRiskSchemaEntry {
        tool_name: "read_file",
        field: Some(ToolFieldRule::Static("path")),
        semantic: None,
    },
    ToolRiskSchemaEntry {
        tool_name: "write_file",
        field: Some(ToolFieldRule::Static("path")),
        semantic: None,
    },
    ToolRiskSchemaEntry {
        tool_name: "apply_patch",
        field: None,
        semantic: Some(ToolSemanticKind::Patch),
    },
];

const GEMINI_TOOL_SCHEMAS: &[ToolRiskSchemaEntry] = &[
    ToolRiskSchemaEntry {
        tool_name: "run_shell_command",
        field: Some(ToolFieldRule::Static("command")),
        semantic: Some(ToolSemanticKind::Shell("command")),
    },
    ToolRiskSchemaEntry {
        tool_name: "read_file",
        field: Some(ToolFieldRule::Static("file_path")),
        semantic: Some(ToolSemanticKind::Read("file_path")),
    },
    ToolRiskSchemaEntry {
        tool_name: "write_file",
        field: Some(ToolFieldRule::Static("file_path")),
        semantic: Some(ToolSemanticKind::Write("file_path")),
    },
    ToolRiskSchemaEntry {
        tool_name: "replace",
        field: Some(ToolFieldRule::Static("file_path")),
        semantic: Some(ToolSemanticKind::GeminiReplace),
    },
    ToolRiskSchemaEntry {
        tool_name: "web_fetch",
        field: Some(ToolFieldRule::GeminiWebFetch),
        semantic: Some(ToolSemanticKind::GeminiFetch),
    },
];

const PI_TOOL_SCHEMAS: &[ToolRiskSchemaEntry] = &[
    ToolRiskSchemaEntry {
        tool_name: "bash",
        field: Some(ToolFieldRule::Static("command")),
        semantic: Some(ToolSemanticKind::Shell("command")),
    },
    ToolRiskSchemaEntry {
        tool_name: "read",
        field: Some(ToolFieldRule::Static("path")),
        semantic: Some(ToolSemanticKind::Read("path")),
    },
    ToolRiskSchemaEntry {
        tool_name: "write",
        field: Some(ToolFieldRule::Static("path")),
        semantic: Some(ToolSemanticKind::Write("path")),
    },
    ToolRiskSchemaEntry {
        tool_name: "edit",
        field: Some(ToolFieldRule::Static("path")),
        semantic: Some(ToolSemanticKind::Write("path")),
    },
];

const GROKBUILD_TOOL_SCHEMAS: &[ToolRiskSchemaEntry] = &[
    ToolRiskSchemaEntry {
        tool_name: "run_terminal_command",
        field: Some(ToolFieldRule::Static("command")),
        semantic: Some(ToolSemanticKind::Shell("command")),
    },
    ToolRiskSchemaEntry {
        tool_name: "run_terminal_cmd",
        field: Some(ToolFieldRule::Static("command")),
        semantic: Some(ToolSemanticKind::Shell("command")),
    },
    ToolRiskSchemaEntry {
        tool_name: "Shell",
        field: Some(ToolFieldRule::Static("command")),
        semantic: Some(ToolSemanticKind::Shell("command")),
    },
];

const OPENCODE_TOOL_SCHEMAS: &[ToolRiskSchemaEntry] = &[
    ToolRiskSchemaEntry {
        tool_name: "bash",
        field: Some(ToolFieldRule::Static("command")),
        semantic: Some(ToolSemanticKind::Shell("command")),
    },
    ToolRiskSchemaEntry {
        tool_name: "shell",
        field: Some(ToolFieldRule::Static("command")),
        semantic: Some(ToolSemanticKind::Shell("command")),
    },
];

const OPENCLAW_TOOL_SCHEMAS: &[ToolRiskSchemaEntry] = &[ToolRiskSchemaEntry {
    tool_name: "exec",
    field: Some(ToolFieldRule::Static("command")),
    semantic: Some(ToolSemanticKind::Shell("command")),
}];

const HERMES_TOOL_SCHEMAS: &[ToolRiskSchemaEntry] = &[ToolRiskSchemaEntry {
    tool_name: "terminal",
    field: Some(ToolFieldRule::Static("command")),
    semantic: Some(ToolSemanticKind::Shell("command")),
}];

const BASH_COMMAND_SCHEMAS: &[ToolRiskSchemaEntry] = &[ToolRiskSchemaEntry {
    tool_name: "Bash",
    field: Some(ToolFieldRule::Static("command")),
    semantic: Some(ToolSemanticKind::Shell("command")),
}];

const QODER_TOOL_SCHEMAS: &[ToolRiskSchemaEntry] = &[
    ToolRiskSchemaEntry {
        tool_name: "Bash",
        field: Some(ToolFieldRule::Static("command")),
        semantic: Some(ToolSemanticKind::Shell("command")),
    },
    ToolRiskSchemaEntry {
        tool_name: "PowerShell",
        field: Some(ToolFieldRule::Static("command")),
        semantic: Some(ToolSemanticKind::Shell("command")),
    },
];

const KIMI_TOOL_SCHEMAS: &[ToolRiskSchemaEntry] = &[
    ToolRiskSchemaEntry {
        tool_name: "Shell",
        field: Some(ToolFieldRule::Static("command")),
        semantic: Some(ToolSemanticKind::Shell("command")),
    },
    ToolRiskSchemaEntry {
        tool_name: "Bash",
        field: Some(ToolFieldRule::Static("command")),
        semantic: Some(ToolSemanticKind::Shell("command")),
    },
];

const QWEN_TOOL_SCHEMAS: &[ToolRiskSchemaEntry] = &[
    ToolRiskSchemaEntry {
        tool_name: "run_shell_command",
        field: Some(ToolFieldRule::Static("command")),
        semantic: Some(ToolSemanticKind::Shell("command")),
    },
    ToolRiskSchemaEntry {
        tool_name: "Bash",
        field: Some(ToolFieldRule::Static("command")),
        semantic: Some(ToolSemanticKind::Shell("command")),
    },
    ToolRiskSchemaEntry {
        tool_name: "PowerShell",
        field: Some(ToolFieldRule::Static("command")),
        semantic: Some(ToolSemanticKind::Shell("command")),
    },
];

const HARNESS_TOOL_SCHEMAS: &[ToolRiskSchemaEntry] = &[
    ToolRiskSchemaEntry {
        tool_name: "bash",
        field: Some(ToolFieldRule::Static("command")),
        semantic: Some(ToolSemanticKind::Shell("command")),
    },
    ToolRiskSchemaEntry {
        tool_name: "pwsh",
        field: Some(ToolFieldRule::Static("command")),
        semantic: Some(ToolSemanticKind::Shell("command")),
    },
];

const T3_TOOL_SCHEMAS: &[ToolRiskSchemaEntry] = &[
    ToolRiskSchemaEntry {
        tool_name: "exec_command",
        field: Some(ToolFieldRule::Static("cmd")),
        semantic: Some(ToolSemanticKind::Shell("cmd")),
    },
    ToolRiskSchemaEntry {
        tool_name: "shell_command",
        field: Some(ToolFieldRule::Static("command")),
        semantic: Some(ToolSemanticKind::Shell("command")),
    },
];

const BOSAGENT_TOOL_SCHEMAS: &[ToolRiskSchemaEntry] = &[
    ToolRiskSchemaEntry {
        tool_name: "bash",
        field: Some(ToolFieldRule::Static("command")),
        semantic: Some(ToolSemanticKind::Shell("command")),
    },
    ToolRiskSchemaEntry {
        tool_name: "run_scoped_command",
        field: Some(ToolFieldRule::Static("command")),
        semantic: Some(ToolSemanticKind::Shell("command")),
    },
    ToolRiskSchemaEntry {
        tool_name: "read",
        field: Some(ToolFieldRule::Static("path")),
        semantic: Some(ToolSemanticKind::Read("path")),
    },
    ToolRiskSchemaEntry {
        tool_name: "write",
        field: Some(ToolFieldRule::Static("path")),
        semantic: Some(ToolSemanticKind::Write("path")),
    },
];

const TRAE_HOOK_TOOL_SCHEMAS: &[ToolRiskSchemaEntry] = &[ToolRiskSchemaEntry {
    tool_name: "RunCommand",
    field: None,
    semantic: Some(ToolSemanticKind::Shell("command")),
}];

const DOUBAO_HOOK_TOOL_SCHEMAS: &[ToolRiskSchemaEntry] = &[ToolRiskSchemaEntry {
    tool_name: "Bash",
    field: None,
    semantic: Some(ToolSemanticKind::Shell("command")),
}];

const DOUBAO_REPORT_TOOL_SCHEMA: ReportToolSchema = ReportToolSchema {
    schema_id: "builtin:doubaowork:tool-reports:v1",
    tool_name: "shell",
    semantic: ToolSemanticKind::Shell("command"),
};

const HERMES_PRIVATE_HEADERS: &[&str] = &["x-vary-hermes-session-id"];
const PI_PRIVATE_HEADERS: &[&str] = &["x-vary-pi-session-id"];

/// Capability 5: Static, lock-free security audit metadata.
///
/// Hot-path consumers read immutable values from this spec without acquiring
/// locks or allocating during request forwarding.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SecurityAuditSpec {
    pub session_label_prefix: Option<&'static str>,
    pub audit_session_prefix: Option<&'static str>,
    pub headerless_skew_ms: i64,
    pub private_headers_to_strip: &'static [&'static str],
    pub tool_schema_id: Option<&'static str>,
    pub tool_schemas: &'static [ToolRiskSchemaEntry],
    pub report_tool_schema: Option<ReportToolSchema>,
    pub tool_catalog_style: ToolCatalogStyle,
    pub native_proxy_observation: bool,
    pub runtime_notice_policy: RuntimeNoticePolicy,
}

impl SecurityAuditSpec {
    pub const DEFAULT_HEADERLESS_SKEW_MS: i64 = 3_000;
    pub const OPENCLAW_HEADERLESS_SKEW_MS: i64 = 10_000;

    pub fn default_for(id: AgentId) -> Self {
        let audit_session_prefix = match id {
            AgentId::WorkBuddy => Some("workbuddy_"),
            AgentId::WorkBuddyAi => Some("workbuddy-ai_"),
            AgentId::Kimi => Some("kimi_"),
            AgentId::Qwen => Some("qwen_"),
            AgentId::ZCode => Some("zcode_"),
            AgentId::DeepSeekHarness => Some("deepseek-harness_"),
            AgentId::Glm => Some("glm_"),
            AgentId::OpenCode => Some("opencode_"),
            AgentId::Hermes => Some("hermes_"),
            AgentId::DoubaoWork => Some("doubaowork_"),
            _ => None,
        };
        let headerless_skew_ms = match id {
            AgentId::OpenClaw => Self::OPENCLAW_HEADERLESS_SKEW_MS,
            _ => Self::DEFAULT_HEADERLESS_SKEW_MS,
        };
        let private_headers_to_strip = match id {
            AgentId::Hermes => HERMES_PRIVATE_HEADERS,
            AgentId::Pi => PI_PRIVATE_HEADERS,
            _ => &[],
        };
        let tool_schema_id = match id {
            AgentId::Claude => Some("builtin:claude:tools:v1"),
            AgentId::ClaudeDesktop => Some("builtin:claude-desktop:tools:v1"),
            AgentId::Codex => Some("builtin:codex:tools:v1"),
            AgentId::Gemini => Some("builtin:gemini:tools:v1"),
            AgentId::GrokBuild => Some("builtin:grokbuild:tools:v1"),
            AgentId::OpenCode => Some("builtin:opencode:tools:v1"),
            AgentId::OpenClaw => Some("builtin:openclaw:tools:v1"),
            AgentId::Hermes => Some("builtin:hermes:tools:v1"),
            AgentId::Pi => Some("builtin:pi:tools:v1"),
            AgentId::WorkBuddy => Some("builtin:workbuddy:tools:v1"),
            AgentId::WorkBuddyAi => Some("builtin:workbuddy-ai:tools:v1"),
            AgentId::Qoder => Some("builtin:qoder:tools:v1"),
            AgentId::DoubaoWork => Some("builtin:doubaowork:tools:v1"),
            AgentId::Trae => Some("builtin:trae:tools:v1"),
            AgentId::TraeIntl => Some("builtin:trae-intl:tools:v1"),
            AgentId::Kimi => Some("builtin:kimi:tools:v1"),
            AgentId::Qwen => Some("builtin:qwen:tools:v1"),
            AgentId::ZCode => Some("builtin:zcode:tools:v1"),
            AgentId::DeepSeekHarness => Some("builtin:deepseek-harness:tools:v1"),
            AgentId::T3Code => Some("builtin:t3code:tools:v1"),
            AgentId::BosAgent => Some("builtin:bosagent:tools:v1"),
            AgentId::Glm | AgentId::Omp => None,
        };
        let tool_schemas = match id {
            AgentId::Claude | AgentId::ClaudeDesktop => CLAUDE_TOOL_SCHEMAS,
            AgentId::Codex => CODEX_TOOL_SCHEMAS,
            AgentId::Gemini => GEMINI_TOOL_SCHEMAS,
            AgentId::GrokBuild => GROKBUILD_TOOL_SCHEMAS,
            AgentId::OpenCode => OPENCODE_TOOL_SCHEMAS,
            AgentId::OpenClaw => OPENCLAW_TOOL_SCHEMAS,
            AgentId::Hermes => HERMES_TOOL_SCHEMAS,
            AgentId::Pi => PI_TOOL_SCHEMAS,
            AgentId::WorkBuddy | AgentId::WorkBuddyAi | AgentId::ZCode => BASH_COMMAND_SCHEMAS,
            AgentId::Qoder => QODER_TOOL_SCHEMAS,
            AgentId::Kimi => KIMI_TOOL_SCHEMAS,
            AgentId::Qwen => QWEN_TOOL_SCHEMAS,
            AgentId::DeepSeekHarness => HARNESS_TOOL_SCHEMAS,
            AgentId::T3Code => T3_TOOL_SCHEMAS,
            AgentId::BosAgent => BOSAGENT_TOOL_SCHEMAS,
            AgentId::Trae | AgentId::TraeIntl => TRAE_HOOK_TOOL_SCHEMAS,
            AgentId::DoubaoWork => DOUBAO_HOOK_TOOL_SCHEMAS,
            AgentId::Glm | AgentId::Omp => &[],
        };
        let report_tool_schema = match id {
            AgentId::DoubaoWork => Some(DOUBAO_REPORT_TOOL_SCHEMA),
            _ => None,
        };
        let tool_catalog_style = match id {
            AgentId::Codex => ToolCatalogStyle::CodexParametersOnly,
            _ => ToolCatalogStyle::Standard,
        };
        let native_proxy_observation = matches!(
            id,
            AgentId::Kimi
                | AgentId::Qwen
                | AgentId::ZCode
                | AgentId::DeepSeekHarness
                | AgentId::Qoder
                | AgentId::Hermes
        );
        let runtime_notice_policy = match id {
            AgentId::Kimi => RuntimeNoticePolicy::SystemReminder,
            AgentId::DeepSeekHarness => RuntimeNoticePolicy::DeepSeekHarness,
            AgentId::OpenClaw => RuntimeNoticePolicy::OpenClawContext,
            _ => RuntimeNoticePolicy::None,
        };
        Self {
            session_label_prefix: id.spec().gateway.session_label_prefix,
            audit_session_prefix,
            headerless_skew_ms,
            private_headers_to_strip,
            tool_schema_id,
            tool_schemas,
            report_tool_schema,
            tool_catalog_style,
            native_proxy_observation,
            runtime_notice_policy,
        }
    }

    /// Whether this Agent declares any outbound proxy tool schemas for request-time collection.
    pub fn has_proxy_tool_schemas(&self) -> bool {
        self.tool_schemas.iter().any(|entry| entry.field.is_some())
    }

    /// Look up the required parameter rule for a native tool name during proxy collection.
    pub fn find_tool_field(&self, tool_name: &str) -> Option<ToolFieldRule> {
        self.tool_schemas
            .iter()
            .find(|entry| entry.tool_name == tool_name)
            .and_then(|entry| entry.field)
    }

    /// Look up the semantic risk-analysis adapter kind for a trusted built-in tool name.
    pub fn find_tool_semantic(&self, tool_name: &str) -> Option<ToolSemanticKind> {
        self.tool_schemas
            .iter()
            .find(|entry| entry.tool_name == tool_name)
            .and_then(|entry| entry.semantic)
    }
}

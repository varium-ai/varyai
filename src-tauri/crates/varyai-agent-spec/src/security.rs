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

/// Static mapping from a native client tool name to its primary risk-inspection field.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ToolRiskSchemaEntry {
    pub tool_name: &'static str,
    pub field: ToolFieldRule,
}

const CLAUDE_TOOL_SCHEMAS: &[ToolRiskSchemaEntry] = &[
    ToolRiskSchemaEntry {
        tool_name: "Bash",
        field: ToolFieldRule::Static("command"),
    },
    ToolRiskSchemaEntry {
        tool_name: "PowerShell",
        field: ToolFieldRule::Static("command"),
    },
    ToolRiskSchemaEntry {
        tool_name: "Read",
        field: ToolFieldRule::Static("file_path"),
    },
    ToolRiskSchemaEntry {
        tool_name: "Write",
        field: ToolFieldRule::Static("file_path"),
    },
    ToolRiskSchemaEntry {
        tool_name: "Edit",
        field: ToolFieldRule::Static("file_path"),
    },
    ToolRiskSchemaEntry {
        tool_name: "WebFetch",
        field: ToolFieldRule::Static("url"),
    },
];

const CODEX_TOOL_SCHEMAS: &[ToolRiskSchemaEntry] = &[
    ToolRiskSchemaEntry {
        tool_name: "exec_command",
        field: ToolFieldRule::Static("cmd"),
    },
    ToolRiskSchemaEntry {
        tool_name: "shell_command",
        field: ToolFieldRule::Static("command"),
    },
    ToolRiskSchemaEntry {
        tool_name: "shell",
        field: ToolFieldRule::Static("command"),
    },
    ToolRiskSchemaEntry {
        tool_name: "read_file",
        field: ToolFieldRule::Static("path"),
    },
    ToolRiskSchemaEntry {
        tool_name: "write_file",
        field: ToolFieldRule::Static("path"),
    },
];

const GEMINI_TOOL_SCHEMAS: &[ToolRiskSchemaEntry] = &[
    ToolRiskSchemaEntry {
        tool_name: "run_shell_command",
        field: ToolFieldRule::Static("command"),
    },
    ToolRiskSchemaEntry {
        tool_name: "read_file",
        field: ToolFieldRule::Static("file_path"),
    },
    ToolRiskSchemaEntry {
        tool_name: "write_file",
        field: ToolFieldRule::Static("file_path"),
    },
    ToolRiskSchemaEntry {
        tool_name: "replace",
        field: ToolFieldRule::Static("file_path"),
    },
    ToolRiskSchemaEntry {
        tool_name: "web_fetch",
        field: ToolFieldRule::GeminiWebFetch,
    },
];

const PI_TOOL_SCHEMAS: &[ToolRiskSchemaEntry] = &[
    ToolRiskSchemaEntry {
        tool_name: "bash",
        field: ToolFieldRule::Static("command"),
    },
    ToolRiskSchemaEntry {
        tool_name: "read",
        field: ToolFieldRule::Static("path"),
    },
    ToolRiskSchemaEntry {
        tool_name: "write",
        field: ToolFieldRule::Static("path"),
    },
    ToolRiskSchemaEntry {
        tool_name: "edit",
        field: ToolFieldRule::Static("path"),
    },
];

const GROKBUILD_TOOL_SCHEMAS: &[ToolRiskSchemaEntry] = &[
    ToolRiskSchemaEntry {
        tool_name: "run_terminal_command",
        field: ToolFieldRule::Static("command"),
    },
    ToolRiskSchemaEntry {
        tool_name: "run_terminal_cmd",
        field: ToolFieldRule::Static("command"),
    },
    ToolRiskSchemaEntry {
        tool_name: "Shell",
        field: ToolFieldRule::Static("command"),
    },
];

const OPENCODE_TOOL_SCHEMAS: &[ToolRiskSchemaEntry] = &[
    ToolRiskSchemaEntry {
        tool_name: "bash",
        field: ToolFieldRule::Static("command"),
    },
    ToolRiskSchemaEntry {
        tool_name: "shell",
        field: ToolFieldRule::Static("command"),
    },
];

const OPENCLAW_TOOL_SCHEMAS: &[ToolRiskSchemaEntry] = &[ToolRiskSchemaEntry {
    tool_name: "exec",
    field: ToolFieldRule::Static("command"),
}];

const HERMES_TOOL_SCHEMAS: &[ToolRiskSchemaEntry] = &[ToolRiskSchemaEntry {
    tool_name: "terminal",
    field: ToolFieldRule::Static("command"),
}];

const BASH_COMMAND_SCHEMAS: &[ToolRiskSchemaEntry] = &[ToolRiskSchemaEntry {
    tool_name: "Bash",
    field: ToolFieldRule::Static("command"),
}];

const QODER_TOOL_SCHEMAS: &[ToolRiskSchemaEntry] = &[
    ToolRiskSchemaEntry {
        tool_name: "Bash",
        field: ToolFieldRule::Static("command"),
    },
    ToolRiskSchemaEntry {
        tool_name: "PowerShell",
        field: ToolFieldRule::Static("command"),
    },
];

const KIMI_TOOL_SCHEMAS: &[ToolRiskSchemaEntry] = &[
    ToolRiskSchemaEntry {
        tool_name: "Shell",
        field: ToolFieldRule::Static("command"),
    },
    ToolRiskSchemaEntry {
        tool_name: "Bash",
        field: ToolFieldRule::Static("command"),
    },
];

const QWEN_TOOL_SCHEMAS: &[ToolRiskSchemaEntry] = &[
    ToolRiskSchemaEntry {
        tool_name: "run_shell_command",
        field: ToolFieldRule::Static("command"),
    },
    ToolRiskSchemaEntry {
        tool_name: "Bash",
        field: ToolFieldRule::Static("command"),
    },
    ToolRiskSchemaEntry {
        tool_name: "PowerShell",
        field: ToolFieldRule::Static("command"),
    },
];

const HARNESS_TOOL_SCHEMAS: &[ToolRiskSchemaEntry] = &[
    ToolRiskSchemaEntry {
        tool_name: "bash",
        field: ToolFieldRule::Static("command"),
    },
    ToolRiskSchemaEntry {
        tool_name: "pwsh",
        field: ToolFieldRule::Static("command"),
    },
];

const T3_TOOL_SCHEMAS: &[ToolRiskSchemaEntry] = &[
    ToolRiskSchemaEntry {
        tool_name: "exec_command",
        field: ToolFieldRule::Static("cmd"),
    },
    ToolRiskSchemaEntry {
        tool_name: "shell_command",
        field: ToolFieldRule::Static("command"),
    },
];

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
            AgentId::Glm | AgentId::BosAgent | AgentId::Omp => None,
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
            AgentId::DoubaoWork
            | AgentId::Trae
            | AgentId::TraeIntl
            | AgentId::Glm
            | AgentId::BosAgent
            | AgentId::Omp => &[],
        };
        Self {
            session_label_prefix: id.spec().gateway.session_label_prefix,
            audit_session_prefix,
            headerless_skew_ms,
            private_headers_to_strip,
            tool_schema_id,
            tool_schemas,
        }
    }

    /// Look up the required parameter rule for a native tool name.
    pub fn find_tool_field(&self, tool_name: &str) -> Option<ToolFieldRule> {
        self.tool_schemas
            .iter()
            .find(|entry| entry.tool_name == tool_name)
            .map(|entry| entry.field)
    }
}

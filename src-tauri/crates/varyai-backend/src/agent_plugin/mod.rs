//! Agent plugin contracts and Strangler Fig registry.
//!
//! Core engines in `varyai-backend` depend only on these capability traits and
//! static specs from `varyai-agent-spec`, never on concrete Agent plugin
//! implementations (which live in `varyai-agents`).

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::{Arc, OnceLock};

use varyai_agent_spec::{AgentId, AgentSpec, IntegrationKind, ModelControlMode};

use crate::proxy::intent::Menu;
use crate::services::agent_connections::{Manager, Model, ModelVisibility, Receipt, Status};

/// Mutable context supplied to [`ClientIntegrationAdapter::project`].
pub struct ProjectionContext<'a> {
    pub catalog: &'a [Model],
    pub menu: &'a Menu,
    pub base_url: &'a str,
    pub token: &'a str,
    pub selected: &'a str,
    pub visibility: &'a ModelVisibility,
    pub receipt: &'a mut Receipt,
    pub previous: Option<&'a Receipt>,
}

/// Capability 1: Client-side configuration projection or managed integration.
pub trait ClientIntegrationAdapter: Send + Sync {
    fn kind(&self) -> IntegrationKind;

    /// Validate cross-edition or pre-build invariants before constructing a receipt.
    fn validate_before_build(&self, _manager: &Manager) -> Result<(), String> {
        Ok(())
    }

    /// Populate `ctx.receipt` with field-owned configuration edits for this Agent.
    fn project(&self, ctx: &mut ProjectionContext<'_>) -> Result<(), String>;

    /// Observe live connection status through the Agent's backing mechanism
    /// (receipt files for projection clients, outbox bridge for managed bridges).
    fn status(&self, manager: &Manager, app: &str) -> Result<Status, String> {
        manager.status(app)
    }

    /// Whether catalog delivery is handled asynchronously by a managed bridge worker.
    fn uses_async_bridge_delivery(&self) -> bool {
        self.kind() == IntegrationKind::ManagedBridge
    }
}

/// Metadata for desktop clients whose default model requires a consented loopback helper.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DesktopHelperSpec {
    pub adapter_revision: u32,
    pub profile_root: Option<PathBuf>,
}

/// Capability 2: New-session default model observation and native selection paths.
pub trait DefaultModelAdapter: Send + Sync {
    fn mode(&self) -> ModelControlMode;

    /// Native configuration field paths representing user-selected default models.
    fn selection_paths(&self) -> &'static [&'static [&'static str]];

    /// Strictly read-only observation of the client's current starting model.
    fn observe_native_model(&self) -> Result<Option<String>, String>;

    /// Desktop helper configuration for [`ModelControlMode::DesktopHelper`] Agents.
    fn desktop_helper(&self) -> Option<DesktopHelperSpec> {
        None
    }
}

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
        let tool_schema_id = crate::services::tool_risk::adapters::schema_for_client(id.as_str());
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

/// Vertical per-Agent plugin combining static metadata with optional capability facets.
pub trait AgentPlugin: Send + Sync {
    fn id(&self) -> AgentId;

    fn spec(&self) -> &'static AgentSpec {
        self.id().spec()
    }

    fn integration(&self) -> Option<&dyn ClientIntegrationAdapter> {
        None
    }

    fn default_model(&self) -> Option<&dyn DefaultModelAdapter> {
        None
    }

    fn security_audit(&self) -> SecurityAuditSpec {
        SecurityAuditSpec::default_for(self.id())
    }
}

/// Process-local registry of vertically sliced [`AgentPlugin`] implementations.
#[derive(Default)]
pub struct AgentRegistry {
    plugins: BTreeMap<AgentId, Arc<dyn AgentPlugin>>,
}

impl AgentRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    /// Register a plugin, rejecting duplicate Agent IDs or mismatched specs.
    pub fn register(&mut self, plugin: Arc<dyn AgentPlugin>) -> Result<(), String> {
        let id = plugin.id();
        if plugin.spec().id != id {
            return Err(format!(
                "agent plugin spec mismatch: plugin id '{}' != spec id '{}'",
                id,
                plugin.spec().id
            ));
        }
        if self.plugins.contains_key(&id) {
            return Err(format!("duplicate agent plugin registration for '{id}'"));
        }
        self.plugins.insert(id, plugin);
        Ok(())
    }

    pub fn get(&self, id: AgentId) -> Option<&dyn AgentPlugin> {
        self.plugins.get(&id).map(Arc::as_ref)
    }

    pub fn get_by_str(&self, raw: &str) -> Option<&dyn AgentPlugin> {
        AgentId::parse(raw).and_then(|id| self.get(id))
    }

    pub fn all(&self) -> impl Iterator<Item = &dyn AgentPlugin> {
        self.plugins.values().map(Arc::as_ref)
    }

    pub fn len(&self) -> usize {
        self.plugins.len()
    }

    pub fn is_empty(&self) -> bool {
        self.plugins.is_empty()
    }
}

static GLOBAL_REGISTRY: OnceLock<AgentRegistry> = OnceLock::new();

/// Install the process-wide [`AgentRegistry`] once at startup (or in tests).
///
/// Subsequent calls are no-ops and return the already-installed registry.
pub fn install_global_registry(registry: AgentRegistry) -> &'static AgentRegistry {
    GLOBAL_REGISTRY.get_or_init(|| registry)
}

/// Read the process-wide [`AgentRegistry`] if installed (lock-free).
pub fn global_registry() -> Option<&'static AgentRegistry> {
    GLOBAL_REGISTRY.get()
}

/// Resolve the lock-free [`SecurityAuditSpec`] for an Agent via the installed
/// plugin registry, falling back to [`SecurityAuditSpec::default_for`] when
/// running without `varyai_agents::ensure_installed()`.
pub fn security_audit_for(id: AgentId) -> SecurityAuditSpec {
    global_registry()
        .and_then(|registry| registry.get(id))
        .map(|plugin| plugin.security_audit())
        .unwrap_or_else(|| SecurityAuditSpec::default_for(id))
}

/// Strip client-private headers declared in the Agent's [`SecurityAuditSpec`].
///
/// Lock-free and zero-panic for proxy hot-path usage.
pub fn strip_private_headers(id: AgentId, headers: &mut http::HeaderMap) {
    for &name in security_audit_for(id).private_headers_to_strip {
        headers.remove(name);
    }
}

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

pub use varyai_agent_spec::{
    ReportToolSchema, RuntimeNoticePolicy, SecurityAuditSpec, ToolCatalogStyle, ToolFieldRule,
    ToolRiskSchemaEntry, ToolSemanticKind,
};

/// Capability 7a: Native MCP server configuration sync & import.
pub trait McpConfigAdapter: Send + Sync {
    fn sync_single(
        &self,
        id: &str,
        server: &serde_json::Value,
    ) -> Result<(), crate::error::AppError>;

    fn remove_server(&self, id: &str) -> Result<(), crate::error::AppError>;

    fn import_into(
        &self,
        config: &mut crate::app_config::MultiAppConfig,
    ) -> Result<usize, crate::error::AppError>;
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

    /// Managed configuration directory for this Agent.
    fn config_dir(&self) -> Result<PathBuf, String> {
        Err(format!("{} has no managed configuration file", self.id()))
    }

    /// Snapshot of whether this Agent's native configuration currently exists on disk.
    fn config_status(&self) -> Result<crate::config::ConfigStatus, String> {
        let dir = self.config_dir()?;
        Ok(crate::config::ConfigStatus {
            exists: dir.exists(),
            path: dir.to_string_lossy().into_owned(),
        })
    }

    /// Optional MCP server configuration sync & import adapter.
    fn mcp(&self) -> Option<&dyn McpConfigAdapter> {
        None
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

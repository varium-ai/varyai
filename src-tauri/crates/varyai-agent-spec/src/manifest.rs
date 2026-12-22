use serde::{Deserialize, Serialize};

use crate::{AgentId, AgentLifecycle};

/// How Vary AI integrates with an Agent's client configuration or runtime.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum IntegrationKind {
    /// Complete local proxy switch + failover data plane.
    LocalProxySwitch,
    /// Shared catalog projection into client config files with field-level receipts.
    ConfigProjection,
    /// Managed bridge or app-server delivery with launch preparation / reload tracking.
    ManagedBridge,
    /// Audit-only local attachment without model catalog projection.
    AuditOnly,
    /// No connection integration (history-only or legacy read-only identity).
    None,
}

/// How provider configuration files are updated for an Agent.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ConfigWriteMode {
    /// Only the active provider is written to live configuration.
    Switch,
    /// Providers coexist in native configuration and can be enabled independently.
    Additive,
    /// No provider configuration writer.
    None,
}

/// How new-session default model selection is delivered to an Agent.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ModelControlMode {
    /// Read/write native config model fields directly.
    ConfigField,
    /// Device-consented loopback desktop helper attach/launch.
    DesktopHelper,
    /// Delivered asynchronously via managed bridge or app-server.
    BridgeCatalog,
    /// Agent does not expose Vary-managed default model selection.
    Unsupported,
}

/// Default recycle-bin / dual-delete strategy for an Agent's sessions.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum TrashEffectKind {
    NativeRecycle,
    NativeArchive,
    DeferredBridge,
    VaryOnly,
    Unsupported,
}

/// Declarative capability flags for an Agent.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentCapabilities {
    pub integration: IntegrationKind,
    pub config_write_mode: ConfigWriteMode,
    pub default_model: ModelControlMode,
    pub trash_default: TrashEffectKind,
    pub local_proxy: bool,
    pub takeover: bool,
    pub routing_switch: bool,
    pub shared_catalog: bool,
    pub mcp: bool,
    pub skills: bool,
    pub history_read: bool,
    pub desktop_restart: bool,
    pub managed_agent_app: bool,
    pub default_visible: bool,
}

/// Cross-platform desktop process and launch metadata.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DesktopIdentitySpec {
    pub macos_bundle_ids: &'static [&'static str],
    pub windows_layouts: &'static [(&'static str, &'static str)],
    pub windows_process_names: &'static [&'static str],
    pub launch_arguments: &'static [&'static str],
}

/// Gateway ingress and attribution metadata.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GatewayProfileSpec {
    pub gateway_id: &'static str,
    pub supports_shared_route: bool,
    pub dedicated_proxy: bool,
    pub session_label_prefix: Option<&'static str>,
    pub security_display_prefix: Option<&'static str>,
}

/// Environment variable naming rule used to detect conflicting shell/system overrides.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EnvConflictKeyword {
    Exact(&'static str),
    Prefix(&'static str),
}

/// How a desktop default-model helper locates this Agent's user profile root directory.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DesktopProfileRoot {
    /// Shared WorkBuddy configuration directory (respects test overrides).
    WorkBuddyDir,
    /// Relative subpath under the user's home directory.
    HomeSubpath(&'static str),
}

/// Legacy configuration file format migration performed when loading receipts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LegacyJsonUpgrade {
    JsonToJsonc,
    Json5ToJsonc,
}

/// Declarative client-connection storage and migration metadata.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ConnectionSpec {
    /// Override list of connection profile files relative to `agent-connections/`.
    /// Empty means the default single `<app>.json` receipt file.
    pub profile_files: &'static [&'static str],
    /// Optional model-visibility policy filename relative to `agent-connections/`.
    pub visibility_file: Option<&'static str>,
    /// Required adapter revision for desktop default-model helpers.
    pub desktop_helper_revision: Option<u32>,
    /// Profile root lookup rule passed to desktop default-model helpers.
    pub desktop_profile_root: Option<DesktopProfileRoot>,
    /// Legacy receipt format migration applied when loading existing receipts.
    pub legacy_json_upgrade: Option<LegacyJsonUpgrade>,
}

impl ConnectionSpec {
    pub const DEFAULT: Self = Self {
        profile_files: &[],
        visibility_file: None,
        desktop_helper_revision: None,
        desktop_profile_root: None,
        legacy_json_upgrade: None,
    };
}

/// Static specification for a single Agent identity.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AgentSpec {
    pub id: AgentId,
    pub aliases: &'static [&'static str],
    pub lifecycle: AgentLifecycle,
    pub family: Option<&'static str>,
    pub capabilities: AgentCapabilities,
    pub desktop: Option<DesktopIdentitySpec>,
    pub gateway: GatewayProfileSpec,
    pub connection: ConnectionSpec,
    pub prompt_filename: Option<&'static str>,
    pub env_conflict_keywords: &'static [EnvConflictKeyword],
    pub extensions: &'static [&'static str],
}

impl AgentSpec {
    /// Native system-prompt filename inside this Agent's configuration directory, if supported.
    pub const fn prompt_filename(&self) -> Option<&'static str> {
        self.prompt_filename
    }

    /// Environment variable names/prefixes that can conflict with Vary AI configuration.
    pub const fn env_conflict_keywords(&self) -> &'static [EnvConflictKeyword] {
        self.env_conflict_keywords
    }

    /// Declarative client-connection storage and migration metadata.
    pub const fn connection(&self) -> &ConnectionSpec {
        &self.connection
    }
}

/// Serializable manifest pushed to the renderer via `get_agent_manifests`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentManifest {
    pub id: AgentId,
    pub aliases: Vec<String>,
    pub lifecycle: AgentLifecycle,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub family: Option<String>,
    pub capabilities: AgentCapabilities,
    pub supports_desktop_restart: bool,
    pub uses_loopback_launch_args: bool,
    pub gateway: AgentManifestGateway,
    #[serde(skip_serializing_if = "Vec::is_empty", default)]
    pub extensions: Vec<String>,
}

/// Owned gateway metadata inside [`AgentManifest`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentManifestGateway {
    pub gateway_id: String,
    pub supports_shared_route: bool,
    pub dedicated_proxy: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub session_label_prefix: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub security_display_prefix: Option<String>,
}

impl From<&AgentSpec> for AgentManifest {
    fn from(spec: &AgentSpec) -> Self {
        Self {
            id: spec.id,
            aliases: spec.aliases.iter().map(|s| (*s).to_owned()).collect(),
            lifecycle: spec.lifecycle,
            family: spec.family.map(str::to_owned),
            capabilities: spec.capabilities,
            supports_desktop_restart: spec.capabilities.desktop_restart,
            uses_loopback_launch_args: spec
                .desktop
                .is_some_and(|desktop| !desktop.launch_arguments.is_empty()),
            gateway: AgentManifestGateway {
                gateway_id: spec.gateway.gateway_id.to_owned(),
                supports_shared_route: spec.gateway.supports_shared_route,
                dedicated_proxy: spec.gateway.dedicated_proxy,
                session_label_prefix: spec.gateway.session_label_prefix.map(str::to_owned),
                security_display_prefix: spec.gateway.security_display_prefix.map(str::to_owned),
            },
            extensions: spec.extensions.iter().map(|s| (*s).to_owned()).collect(),
        }
    }
}

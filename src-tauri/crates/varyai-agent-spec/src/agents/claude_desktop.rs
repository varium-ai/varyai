use crate::{
    AgentCapabilities, AgentId, AgentLifecycle, AgentSpec, ClientSessionPolicy, ConfigWriteMode,
    ConnectionSpec, DesktopIdentitySpec, GatewayProfileSpec, IntegrationKind, ModelControlMode,
    RuntimeNoticePolicy, SecurityAuditSpec, SessionIdentitySpec, ToolCatalogStyle, ToolRiskSupport,
    TrashEffectKind,
};

use super::shared;
pub(super) const SPEC: AgentSpec = AgentSpec {
    id: AgentId::ClaudeDesktop,
    aliases: &["claude_desktop", "claudedesktop"],
    lifecycle: AgentLifecycle::Active,
    family: Some("claude"),
    capabilities: AgentCapabilities {
        integration: IntegrationKind::ConfigProjection,
        config_write_mode: ConfigWriteMode::Switch,
        default_model: ModelControlMode::ConfigField,
        trash_default: TrashEffectKind::VaryOnly,
        local_proxy: false,
        takeover: true,
        routing_switch: true,
        shared_catalog: true,
        mcp: false,
        skills: false,
        history_read: true,
        desktop_restart: true,
        managed_agent_app: false,
        default_visible: true,
    },
    desktop: Some(DesktopIdentitySpec {
        macos_bundle_ids: &["com.anthropic.claudefordesktop"],
        windows_layouts: &[("Claude", "Claude.exe")],
        windows_process_names: &["claude.exe"],
        launch_arguments: &[],
    }),
    gateway: GatewayProfileSpec {
        gateway_id: "claude-desktop",
        supports_shared_route: true,
        dedicated_proxy: false,
        session_label_prefix: None,
        security_display_prefix: None,
    },
    connection: ConnectionSpec {
        visibility_file: Some("claude-desktop-model-visibility.json"),
        ..ConnectionSpec::DEFAULT
    },
    prompt_filename: None,
    env_conflict_keywords: &[],
    extensions: &[],
};

pub(super) const SECURITY: SecurityAuditSpec = SecurityAuditSpec::new(
    &SPEC,
    None,
    SecurityAuditSpec::DEFAULT_HEADERLESS_SKEW_MS,
    &[],
    ToolRiskSupport::ProxySchemas {
        schema_id: "builtin:claude-desktop:tools:v1",
        schemas: shared::CLAUDE_TOOL_SCHEMAS,
    },
    ToolCatalogStyle::Standard,
    false,
    RuntimeNoticePolicy::None,
    SessionIdentitySpec {
        client_policy: ClientSessionPolicy::MetadataOnly,
        client_headers: &[],
        client_prefix: None,
        client_body_session_fallback: false,
        accounting_headers: &["x-claude-code-session-id", "thread-id", "thread_id"],
        accounting_preferred_header: None,
        accounting_body_pointers: &[],
        accounting_claude_user_id: true,
        title_headers: &[],
        title_body_pointers: &[],
        title_strip_prefix: None,
        title_strip_prefix_required: false,
    },
);

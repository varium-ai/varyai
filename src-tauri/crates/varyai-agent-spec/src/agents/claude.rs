use crate::{
    AgentCapabilities, AgentId, AgentLifecycle, AgentSpec, ClientSessionPolicy, ConfigWriteMode,
    EnvConflictKeyword, GatewayProfileSpec, IntegrationKind, ModelControlMode, RuntimeNoticePolicy,
    SecurityAuditSpec, SessionIdentitySpec, ToolCatalogStyle, ToolRiskSupport, TrashEffectKind,
};

use super::shared;
pub(super) const SPEC: AgentSpec = AgentSpec {
    id: AgentId::Claude,
    aliases: &[],
    lifecycle: AgentLifecycle::Active,
    family: Some("claude"),
    capabilities: AgentCapabilities {
        integration: IntegrationKind::LocalProxySwitch,
        config_write_mode: ConfigWriteMode::Switch,
        default_model: ModelControlMode::ConfigField,
        trash_default: TrashEffectKind::NativeRecycle,
        local_proxy: true,
        takeover: true,
        routing_switch: true,
        shared_catalog: true,
        mcp: true,
        skills: true,
        history_read: true,
        desktop_restart: false,
        managed_agent_app: false,
        default_visible: true,
    },
    desktop: None,
    gateway: GatewayProfileSpec {
        gateway_id: "claude",
        supports_shared_route: true,
        dedicated_proxy: false,
        session_label_prefix: None,
        security_display_prefix: None,
    },
    prompt_filename: Some("CLAUDE.md"),
    env_conflict_keywords: &[EnvConflictKeyword::Prefix("ANTHROPIC")],
    extensions: &[],
};

pub(super) const SECURITY: SecurityAuditSpec = SecurityAuditSpec::new(
    &SPEC,
    None,
    SecurityAuditSpec::DEFAULT_HEADERLESS_SKEW_MS,
    &[],
    ToolRiskSupport::ProxySchemas {
        schema_id: "builtin:claude:tools:v1",
        schemas: shared::CLAUDE_TOOL_SCHEMAS,
    },
    ToolCatalogStyle::Standard,
    false,
    RuntimeNoticePolicy::None,
    SessionIdentitySpec {
        client_policy: ClientSessionPolicy::FirstPresentRaw,
        client_headers: &["x-claude-code-session-id", "claude-code-session-id"],
        client_prefix: None,
        client_body_session_fallback: false,
        accounting_headers: &["x-claude-code-session-id", "claude-code-session-id"],
        accounting_preferred_header: None,
        accounting_body_pointers: &[],
        accounting_claude_user_id: true,
        title_headers: &[],
        title_body_pointers: &[],
        title_strip_prefix: None,
        title_strip_prefix_required: false,
    },
);

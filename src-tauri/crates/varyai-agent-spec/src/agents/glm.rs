use crate::{
    AgentCapabilities, AgentId, AgentLifecycle, AgentSpec, ConfigWriteMode, ConnectionSpec,
    GatewayProfileSpec, IntegrationKind, ModelControlMode, RuntimeNoticePolicy, SecurityAuditSpec,
    SessionIdentitySpec, ToolCatalogStyle, ToolRiskSupport, TrashEffectKind,
};

pub(super) const SPEC: AgentSpec = AgentSpec {
    id: AgentId::Glm,
    aliases: &[],
    lifecycle: AgentLifecycle::LegacyReadOnly,
    family: None,
    capabilities: AgentCapabilities {
        integration: IntegrationKind::None,
        config_write_mode: ConfigWriteMode::Additive,
        default_model: ModelControlMode::Unsupported,
        trash_default: TrashEffectKind::Unsupported,
        local_proxy: false,
        takeover: false,
        routing_switch: false,
        shared_catalog: false,
        mcp: false,
        skills: false,
        history_read: false,
        desktop_restart: false,
        managed_agent_app: false,
        default_visible: false,
    },
    desktop: None,
    gateway: GatewayProfileSpec {
        gateway_id: "glm",
        supports_shared_route: false,
        dedicated_proxy: true,
        session_label_prefix: None,
        security_display_prefix: None,
    },
    connection: ConnectionSpec::DEFAULT,
    prompt_filename: None,
    env_conflict_keywords: &[],
    extensions: &[],
};

pub(super) const SECURITY: SecurityAuditSpec = SecurityAuditSpec::new(
    &SPEC,
    Some("glm_"),
    SecurityAuditSpec::DEFAULT_HEADERLESS_SKEW_MS,
    &[],
    ToolRiskSupport::Unsupported("Legacy read-only Agent retained for historical records only."),
    ToolCatalogStyle::Standard,
    false,
    RuntimeNoticePolicy::None,
    SessionIdentitySpec::EMPTY,
);

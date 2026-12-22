use crate::{
    AgentCapabilities, AgentId, AgentLifecycle, AgentSpec, ConfigWriteMode, ConnectionSpec,
    GatewayProfileSpec, IntegrationKind, ModelControlMode, RuntimeNoticePolicy, SecurityAuditSpec,
    SessionIdentitySpec, ToolCatalogStyle, ToolRiskSupport, TrashEffectKind,
};

pub(super) const SPEC: AgentSpec = AgentSpec {
    id: AgentId::Omp,
    aliases: &[],
    lifecycle: AgentLifecycle::HistoryOnly,
    family: Some("pi"),
    capabilities: AgentCapabilities {
        integration: IntegrationKind::None,
        config_write_mode: ConfigWriteMode::None,
        default_model: ModelControlMode::Unsupported,
        trash_default: TrashEffectKind::NativeRecycle,
        local_proxy: false,
        takeover: false,
        routing_switch: false,
        shared_catalog: false,
        mcp: false,
        skills: false,
        history_read: true,
        desktop_restart: false,
        managed_agent_app: false,
        default_visible: false,
    },
    desktop: None,
    gateway: GatewayProfileSpec {
        gateway_id: "omp",
        supports_shared_route: false,
        dedicated_proxy: false,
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
    None,
    SecurityAuditSpec::DEFAULT_HEADERLESS_SKEW_MS,
    &[],
    ToolRiskSupport::Unsupported("History-only external Agent; no proxy or hook execution path."),
    ToolCatalogStyle::Standard,
    false,
    RuntimeNoticePolicy::None,
    SessionIdentitySpec::EMPTY,
);

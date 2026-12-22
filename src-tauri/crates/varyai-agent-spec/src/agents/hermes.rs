use crate::{
    AgentCapabilities, AgentId, AgentLifecycle, AgentSpec, ClientSessionPolicy, ConfigWriteMode,
    ConnectionSpec, DesktopIdentitySpec, GatewayProfileSpec, IntegrationKind, ModelControlMode,
    RuntimeNoticePolicy, SecurityAuditSpec, SessionIdentitySpec, ToolCatalogStyle, ToolFieldRule,
    ToolRiskSchemaEntry, ToolRiskSupport, ToolSemanticKind, TrashEffectKind,
};

const TOOL_SCHEMAS: &[ToolRiskSchemaEntry] = &[ToolRiskSchemaEntry {
    tool_name: "terminal",
    field: Some(ToolFieldRule::Static("command")),
    semantic: Some(ToolSemanticKind::Shell("command")),
}];

pub(super) const SPEC: AgentSpec = AgentSpec {
    id: AgentId::Hermes,
    aliases: &[],
    lifecycle: AgentLifecycle::Active,
    family: None,
    capabilities: AgentCapabilities {
        integration: IntegrationKind::ConfigProjection,
        config_write_mode: ConfigWriteMode::Additive,
        default_model: ModelControlMode::ConfigField,
        trash_default: TrashEffectKind::VaryOnly,
        local_proxy: false,
        takeover: false,
        routing_switch: false,
        shared_catalog: true,
        mcp: true,
        skills: true,
        history_read: true,
        desktop_restart: true,
        managed_agent_app: false,
        default_visible: false,
    },
    desktop: Some(DesktopIdentitySpec {
        macos_bundle_ids: &["com.nousresearch.hermes-bundled", "com.nousresearch.hermes"],
        windows_layouts: &[
            ("Hermes Agent", "Hermes Agent.exe"),
            ("Hermes", "Hermes.exe"),
            ("hermes-desktop", "Hermes.exe"),
        ],
        windows_process_names: &["Hermes.exe", "Hermes Agent.exe"],
        launch_arguments: &[],
    }),
    gateway: GatewayProfileSpec {
        gateway_id: "hermes",
        supports_shared_route: true,
        dedicated_proxy: false,
        session_label_prefix: Some("hermes_"),
        security_display_prefix: Some("hermes_"),
    },
    connection: ConnectionSpec::DEFAULT,
    prompt_filename: Some("SOUL.md"),
    env_conflict_keywords: &[],
    extensions: &["hermes-memory"],
};

pub(super) const SECURITY: SecurityAuditSpec = SecurityAuditSpec::new(
    &SPEC,
    Some("hermes_"),
    SecurityAuditSpec::DEFAULT_HEADERLESS_SKEW_MS,
    &["x-vary-hermes-session-id"],
    ToolRiskSupport::ProxySchemas {
        schema_id: "builtin:hermes:tools:v1",
        schemas: TOOL_SCHEMAS,
    },
    ToolCatalogStyle::Standard,
    true,
    RuntimeNoticePolicy::None,
    SessionIdentitySpec {
        client_policy: ClientSessionPolicy::StrictFirst,
        client_headers: &[
            "x-hermes-session-id",
            "session_id",
            "x-vary-hermes-session-id",
        ],
        client_prefix: None,
        client_body_session_fallback: false,
        accounting_headers: &["x-hermes-session-id", "x-vary-hermes-session-id"],
        accounting_preferred_header: None,
        accounting_body_pointers: &[],
        accounting_claude_user_id: false,
        title_headers: &[],
        title_body_pointers: &[],
        title_strip_prefix: None,
        title_strip_prefix_required: false,
    },
);

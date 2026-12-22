use crate::{
    AgentCapabilities, AgentId, AgentLifecycle, AgentSpec, ClientSessionPolicy, ConfigWriteMode,
    ConnectionSpec, GatewayProfileSpec, IntegrationKind, ModelControlMode, RuntimeNoticePolicy,
    SecurityAuditSpec, SessionIdentitySpec, ToolCatalogStyle, ToolFieldRule, ToolRiskSchemaEntry,
    ToolRiskSupport, ToolSemanticKind, TrashEffectKind,
};

const TOOL_SCHEMAS: &[ToolRiskSchemaEntry] = &[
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

pub(super) const SPEC: AgentSpec = AgentSpec {
    id: AgentId::Pi,
    aliases: &[],
    lifecycle: AgentLifecycle::Active,
    family: Some("pi"),
    capabilities: AgentCapabilities {
        integration: IntegrationKind::ConfigProjection,
        config_write_mode: ConfigWriteMode::Additive,
        default_model: ModelControlMode::ConfigField,
        trash_default: TrashEffectKind::NativeRecycle,
        local_proxy: false,
        takeover: false,
        routing_switch: true,
        shared_catalog: true,
        mcp: false,
        skills: true,
        history_read: true,
        desktop_restart: false,
        managed_agent_app: false,
        default_visible: true,
    },
    desktop: None,
    gateway: GatewayProfileSpec {
        gateway_id: "pi",
        supports_shared_route: true,
        dedicated_proxy: true,
        session_label_prefix: None,
        security_display_prefix: Some("pi_"),
    },
    connection: ConnectionSpec::DEFAULT,
    prompt_filename: Some("AGENTS.md"),
    env_conflict_keywords: &[],
    extensions: &["pi-session-helper"],
};

pub(super) const SECURITY: SecurityAuditSpec = SecurityAuditSpec::new(
    &SPEC,
    None,
    SecurityAuditSpec::DEFAULT_HEADERLESS_SKEW_MS,
    &["x-vary-pi-session-id"],
    ToolRiskSupport::ProxySchemas {
        schema_id: "builtin:pi:tools:v1",
        schemas: TOOL_SCHEMAS,
    },
    ToolCatalogStyle::Standard,
    false,
    RuntimeNoticePolicy::None,
    SessionIdentitySpec {
        client_policy: ClientSessionPolicy::FirstUnique,
        client_headers: &[
            "x-vary-pi-session-id",
            "x-session-id",
            "session_id",
            "session-id",
            "x-session-affinity",
        ],
        client_prefix: None,
        client_body_session_fallback: false,
        accounting_headers: &["x-vary-pi-session-id"],
        accounting_preferred_header: None,
        accounting_body_pointers: &[],
        accounting_claude_user_id: false,
        title_headers: &[],
        title_body_pointers: &[],
        title_strip_prefix: None,
        title_strip_prefix_required: false,
    },
);

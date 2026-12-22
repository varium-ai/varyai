use crate::{
    AgentCapabilities, AgentId, AgentLifecycle, AgentSpec, ClientSessionPolicy, ConfigWriteMode,
    ConnectionSpec, EnvConflictKeyword, GatewayProfileSpec, IntegrationKind, ModelControlMode,
    RuntimeNoticePolicy, SecurityAuditSpec, SessionIdentitySpec, ToolCatalogStyle, ToolFieldRule,
    ToolRiskSchemaEntry, ToolRiskSupport, ToolSemanticKind, TrashEffectKind,
};

const TOOL_SCHEMAS: &[ToolRiskSchemaEntry] = &[
    ToolRiskSchemaEntry {
        tool_name: "run_terminal_command",
        field: Some(ToolFieldRule::Static("command")),
        semantic: Some(ToolSemanticKind::Shell("command")),
    },
    ToolRiskSchemaEntry {
        tool_name: "run_terminal_cmd",
        field: Some(ToolFieldRule::Static("command")),
        semantic: Some(ToolSemanticKind::Shell("command")),
    },
    ToolRiskSchemaEntry {
        tool_name: "Shell",
        field: Some(ToolFieldRule::Static("command")),
        semantic: Some(ToolSemanticKind::Shell("command")),
    },
];

pub(super) const SPEC: AgentSpec = AgentSpec {
    id: AgentId::GrokBuild,
    aliases: &["grok-build", "grok_build", "grok"],
    lifecycle: AgentLifecycle::Active,
    family: None,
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
        gateway_id: "grokbuild",
        supports_shared_route: true,
        dedicated_proxy: false,
        session_label_prefix: None,
        security_display_prefix: None,
    },
    connection: ConnectionSpec::DEFAULT,
    prompt_filename: Some("AGENTS.md"),
    env_conflict_keywords: &[
        EnvConflictKeyword::Exact("XAI_API_KEY"),
        EnvConflictKeyword::Exact("GROK_DEFAULT_MODEL"),
    ],
    extensions: &["xai-oauth"],
};

pub(super) const SECURITY: SecurityAuditSpec = SecurityAuditSpec::new(
    &SPEC,
    None,
    SecurityAuditSpec::DEFAULT_HEADERLESS_SKEW_MS,
    &[],
    ToolRiskSupport::ProxySchemas {
        schema_id: "builtin:grokbuild:tools:v1",
        schemas: TOOL_SCHEMAS,
    },
    ToolCatalogStyle::Standard,
    false,
    RuntimeNoticePolicy::None,
    SessionIdentitySpec {
        client_policy: ClientSessionPolicy::Responses,
        client_headers: &["x-grok-conv-id", "x-grok-session-id"],
        client_prefix: Some("grokbuild"),
        client_body_session_fallback: false,
        accounting_headers: &["x-grok-session-id"],
        accounting_preferred_header: Some("x-grok-conv-id"),
        accounting_body_pointers: &[],
        accounting_claude_user_id: false,
        title_headers: &[],
        title_body_pointers: &[],
        title_strip_prefix: Some("grokbuild_"),
        title_strip_prefix_required: true,
    },
);

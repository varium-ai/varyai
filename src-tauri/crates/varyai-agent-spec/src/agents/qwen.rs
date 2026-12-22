use crate::{
    AgentCapabilities, AgentId, AgentLifecycle, AgentSpec, ConfigWriteMode, ConnectionSpec,
    GatewayProfileSpec, IntegrationKind, LegacyJsonUpgrade, ModelControlMode, RuntimeNoticePolicy,
    SecurityAuditSpec, SessionIdentitySpec, ToolCatalogStyle, ToolFieldRule, ToolRiskSchemaEntry,
    ToolRiskSupport, ToolSemanticKind, TrashEffectKind,
};

const TOOL_SCHEMAS: &[ToolRiskSchemaEntry] = &[
    ToolRiskSchemaEntry {
        tool_name: "run_shell_command",
        field: Some(ToolFieldRule::Static("command")),
        semantic: Some(ToolSemanticKind::Shell("command")),
    },
    ToolRiskSchemaEntry {
        tool_name: "Bash",
        field: Some(ToolFieldRule::Static("command")),
        semantic: Some(ToolSemanticKind::Shell("command")),
    },
    ToolRiskSchemaEntry {
        tool_name: "PowerShell",
        field: Some(ToolFieldRule::Static("command")),
        semantic: Some(ToolSemanticKind::Shell("command")),
    },
];

pub(super) const SPEC: AgentSpec = AgentSpec {
    id: AgentId::Qwen,
    aliases: &[],
    lifecycle: AgentLifecycle::Active,
    family: None,
    capabilities: AgentCapabilities {
        integration: IntegrationKind::ConfigProjection,
        config_write_mode: ConfigWriteMode::Additive,
        default_model: ModelControlMode::ConfigField,
        trash_default: TrashEffectKind::NativeRecycle,
        local_proxy: false,
        takeover: true,
        routing_switch: true,
        shared_catalog: true,
        mcp: false,
        skills: false,
        history_read: true,
        desktop_restart: false,
        managed_agent_app: true,
        default_visible: false,
    },
    desktop: None,
    gateway: GatewayProfileSpec {
        gateway_id: "qwen",
        supports_shared_route: true,
        dedicated_proxy: true,
        session_label_prefix: None,
        security_display_prefix: None,
    },
    connection: ConnectionSpec {
        legacy_json_upgrade: Some(LegacyJsonUpgrade::JsonToJsonc),
        ..ConnectionSpec::DEFAULT
    },
    prompt_filename: None,
    env_conflict_keywords: &[],
    extensions: &[],
};

pub(super) const SECURITY: SecurityAuditSpec = SecurityAuditSpec::new(
    &SPEC,
    Some("qwen_"),
    SecurityAuditSpec::DEFAULT_HEADERLESS_SKEW_MS,
    &[],
    ToolRiskSupport::ProxySchemas {
        schema_id: "builtin:qwen:tools:v1",
        schemas: TOOL_SCHEMAS,
    },
    ToolCatalogStyle::Standard,
    true,
    RuntimeNoticePolicy::None,
    SessionIdentitySpec::EMPTY,
);

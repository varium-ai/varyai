use crate::{
    AgentCapabilities, AgentId, AgentLifecycle, AgentSpec, ConfigWriteMode, GatewayProfileSpec,
    IntegrationKind, ModelControlMode, RuntimeNoticePolicy, SecurityAuditSpec, ToolCatalogStyle,
    ToolFieldRule, ToolRiskSchemaEntry, ToolRiskSupport, ToolSemanticKind, TrashEffectKind,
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
    },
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
);

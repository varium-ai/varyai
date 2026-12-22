use crate::{
    AgentCapabilities, AgentId, AgentLifecycle, AgentSpec, ConfigWriteMode, DesktopIdentitySpec,
    GatewayProfileSpec, IntegrationKind, ModelControlMode, RuntimeNoticePolicy, SecurityAuditSpec,
    ToolCatalogStyle, ToolFieldRule, ToolRiskSchemaEntry, ToolRiskSupport, ToolSemanticKind,
    TrashEffectKind,
};

const TOOL_SCHEMAS: &[ToolRiskSchemaEntry] = &[
    ToolRiskSchemaEntry {
        tool_name: "exec_command",
        field: Some(ToolFieldRule::Static("cmd")),
        semantic: Some(ToolSemanticKind::Shell("cmd")),
    },
    ToolRiskSchemaEntry {
        tool_name: "shell_command",
        field: Some(ToolFieldRule::Static("command")),
        semantic: Some(ToolSemanticKind::Shell("command")),
    },
    ToolRiskSchemaEntry {
        tool_name: "shell",
        field: Some(ToolFieldRule::Static("command")),
        semantic: Some(ToolSemanticKind::Shell("command")),
    },
    ToolRiskSchemaEntry {
        tool_name: "read_file",
        field: Some(ToolFieldRule::Static("path")),
        semantic: None,
    },
    ToolRiskSchemaEntry {
        tool_name: "write_file",
        field: Some(ToolFieldRule::Static("path")),
        semantic: None,
    },
    ToolRiskSchemaEntry {
        tool_name: "apply_patch",
        field: None,
        semantic: Some(ToolSemanticKind::Patch),
    },
];

pub(super) const SPEC: AgentSpec = AgentSpec {
    id: AgentId::Codex,
    aliases: &[],
    lifecycle: AgentLifecycle::Active,
    family: Some("codex"),
    capabilities: AgentCapabilities {
        integration: IntegrationKind::ManagedBridge,
        config_write_mode: ConfigWriteMode::Switch,
        default_model: ModelControlMode::BridgeCatalog,
        trash_default: TrashEffectKind::NativeRecycle,
        local_proxy: true,
        takeover: true,
        routing_switch: true,
        shared_catalog: true,
        mcp: true,
        skills: true,
        history_read: true,
        desktop_restart: true,
        managed_agent_app: false,
        default_visible: true,
    },
    desktop: Some(DesktopIdentitySpec {
        macos_bundle_ids: &["com.openai.codex"],
        windows_layouts: &[("Codex", "Codex.exe")],
        launch_arguments: &[],
    }),
    gateway: GatewayProfileSpec {
        gateway_id: "codex",
        supports_shared_route: true,
        dedicated_proxy: false,
        session_label_prefix: Some("codex_"),
    },
    extensions: &["codex-proxy-diagnostic", "codex-oauth"],
};

pub(super) const SECURITY: SecurityAuditSpec = SecurityAuditSpec::new(
    &SPEC,
    None,
    SecurityAuditSpec::DEFAULT_HEADERLESS_SKEW_MS,
    &[],
    ToolRiskSupport::ProxySchemas {
        schema_id: "builtin:codex:tools:v1",
        schemas: TOOL_SCHEMAS,
    },
    ToolCatalogStyle::CodexParametersOnly,
    false,
    RuntimeNoticePolicy::None,
);

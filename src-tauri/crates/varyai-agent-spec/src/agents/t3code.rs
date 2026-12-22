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
];

pub(super) const SPEC: AgentSpec = AgentSpec {
    id: AgentId::T3Code,
    aliases: &["t3-code"],
    lifecycle: AgentLifecycle::Active,
    family: None,
    capabilities: AgentCapabilities {
        integration: IntegrationKind::ConfigProjection,
        config_write_mode: ConfigWriteMode::Switch,
        default_model: ModelControlMode::ConfigField,
        trash_default: TrashEffectKind::VaryOnly,
        local_proxy: false,
        takeover: false,
        routing_switch: false,
        shared_catalog: true,
        mcp: false,
        skills: false,
        history_read: true,
        desktop_restart: true,
        managed_agent_app: false,
        default_visible: false,
    },
    desktop: Some(DesktopIdentitySpec {
        macos_bundle_ids: &["com.t3tools.t3code"],
        windows_layouts: &[
            ("T3 Code", "T3 Code.exe"),
            ("T3 Code (Alpha)", "T3 Code (Alpha).exe"),
            ("T3 Code (Beta)", "T3 Code (Beta).exe"),
            ("T3 Code (Nightly)", "T3 Code (Nightly).exe"),
            ("t3code", "T3 Code.exe"),
            ("t3code", "T3 Code (Alpha).exe"),
            ("t3code", "T3 Code (Beta).exe"),
            ("t3code", "T3 Code (Nightly).exe"),
        ],
        launch_arguments: &[],
    }),
    gateway: GatewayProfileSpec {
        gateway_id: "t3code",
        supports_shared_route: true,
        dedicated_proxy: false,
        session_label_prefix: Some("t3code_"),
    },
    extensions: &[],
};

pub(super) const SECURITY: SecurityAuditSpec = SecurityAuditSpec::new(
    &SPEC,
    None,
    SecurityAuditSpec::DEFAULT_HEADERLESS_SKEW_MS,
    &[],
    ToolRiskSupport::ProxySchemas {
        schema_id: "builtin:t3code:tools:v1",
        schemas: TOOL_SCHEMAS,
    },
    ToolCatalogStyle::Standard,
    false,
    RuntimeNoticePolicy::None,
);

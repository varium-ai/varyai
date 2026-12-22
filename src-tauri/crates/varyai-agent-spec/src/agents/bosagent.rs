use crate::{
    AgentCapabilities, AgentId, AgentLifecycle, AgentSpec, ConfigWriteMode, DesktopIdentitySpec,
    GatewayProfileSpec, IntegrationKind, ModelControlMode, RuntimeNoticePolicy, SecurityAuditSpec,
    ToolCatalogStyle, ToolFieldRule, ToolRiskSchemaEntry, ToolRiskSupport, ToolSemanticKind,
    TrashEffectKind,
};

const TOOL_SCHEMAS: &[ToolRiskSchemaEntry] = &[
    ToolRiskSchemaEntry {
        tool_name: "bash",
        field: Some(ToolFieldRule::Static("command")),
        semantic: Some(ToolSemanticKind::Shell("command")),
    },
    ToolRiskSchemaEntry {
        tool_name: "run_scoped_command",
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
];

pub(super) const SPEC: AgentSpec = AgentSpec {
    id: AgentId::BosAgent,
    aliases: &[],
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
        macos_bundle_ids: &[
            "dev.bosagent.app.cn",
            "dev.bosagent.app.global",
            "dev.bosagent.app",
        ],
        windows_layouts: &[
            ("bosagent-cn", "BosAgentCN.exe"),
            ("BosAgent-AI智能助手", "BosAgentCN.exe"),
            ("bosagent-global", "BosAgentGlobal.exe"),
            ("BosAgent", "BosAgentGlobal.exe"),
            ("BosAgent", "BosAgent.exe"),
        ],
        launch_arguments: &[],
    }),
    gateway: GatewayProfileSpec {
        gateway_id: "bosagent",
        supports_shared_route: true,
        dedicated_proxy: false,
        session_label_prefix: None,
    },
    extensions: &[],
};

pub(super) const SECURITY: SecurityAuditSpec = SecurityAuditSpec::new(
    &SPEC,
    None,
    SecurityAuditSpec::DEFAULT_HEADERLESS_SKEW_MS,
    &[],
    ToolRiskSupport::ProxySchemas {
        schema_id: "builtin:bosagent:tools:v1",
        schemas: TOOL_SCHEMAS,
    },
    ToolCatalogStyle::Standard,
    false,
    RuntimeNoticePolicy::None,
);

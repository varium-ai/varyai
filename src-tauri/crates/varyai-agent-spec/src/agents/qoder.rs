use crate::{
    AgentCapabilities, AgentId, AgentLifecycle, AgentSpec, ConfigWriteMode, DesktopIdentitySpec,
    GatewayProfileSpec, IntegrationKind, ModelControlMode, RuntimeNoticePolicy, SecurityAuditSpec,
    ToolCatalogStyle, ToolFieldRule, ToolRiskSchemaEntry, ToolRiskSupport, ToolSemanticKind,
    TrashEffectKind,
};

use super::shared;
const TOOL_SCHEMAS: &[ToolRiskSchemaEntry] = &[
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
    id: AgentId::Qoder,
    aliases: &["qoder-cn"],
    lifecycle: AgentLifecycle::Active,
    family: None,
    capabilities: AgentCapabilities {
        integration: IntegrationKind::ConfigProjection,
        config_write_mode: ConfigWriteMode::Additive,
        default_model: ModelControlMode::DesktopHelper,
        trash_default: TrashEffectKind::VaryOnly,
        local_proxy: false,
        takeover: true,
        routing_switch: true,
        shared_catalog: true,
        mcp: false,
        skills: false,
        history_read: true,
        desktop_restart: true,
        managed_agent_app: false,
        default_visible: false,
    },
    desktop: Some(DesktopIdentitySpec {
        macos_bundle_ids: &["com.qodercn.app"],
        windows_layouts: &[
            ("Qoder CN", "Qoder CN.exe"),
            ("QoderCN", "QoderCN.exe"),
            ("Qoder-CN", "Qoder CN.exe"),
            ("Qoder-CN", "QoderCN.exe"),
            ("Qoder CN", "QoderCN.exe"),
            ("QoderCN", "Qoder CN.exe"),
        ],
        launch_arguments: shared::LOOPBACK_DEBUG_ARGS,
    }),
    gateway: GatewayProfileSpec {
        gateway_id: "qoder",
        supports_shared_route: true,
        dedicated_proxy: true,
        session_label_prefix: None,
    },
    extensions: &["qoder-certificate", "agent-rewards"],
};

pub(super) const SECURITY: SecurityAuditSpec = SecurityAuditSpec::new(
    &SPEC,
    None,
    SecurityAuditSpec::DEFAULT_HEADERLESS_SKEW_MS,
    &[],
    ToolRiskSupport::ProxySchemas {
        schema_id: "builtin:qoder:tools:v1",
        schemas: TOOL_SCHEMAS,
    },
    ToolCatalogStyle::Standard,
    true,
    RuntimeNoticePolicy::None,
);

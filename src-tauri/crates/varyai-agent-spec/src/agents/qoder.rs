use crate::{
    AgentCapabilities, AgentId, AgentLifecycle, AgentSpec, ClientSessionPolicy, ConfigWriteMode,
    ConnectionSpec, DesktopIdentitySpec, GatewayProfileSpec, IntegrationKind, ModelControlMode,
    RuntimeNoticePolicy, SecurityAuditSpec, SessionIdentitySpec, ToolCatalogStyle, ToolFieldRule,
    ToolRiskSchemaEntry, ToolRiskSupport, ToolSemanticKind, TrashEffectKind,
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
        windows_process_names: &["Qoder CN.exe", "QoderCN.exe"],
        launch_arguments: shared::LOOPBACK_DEBUG_ARGS,
    }),
    gateway: GatewayProfileSpec {
        gateway_id: "qoder",
        supports_shared_route: true,
        dedicated_proxy: true,
        session_label_prefix: None,
        security_display_prefix: None,
    },
    connection: ConnectionSpec {
        desktop_helper_revision: Some(2),
        ..ConnectionSpec::DEFAULT
    },
    prompt_filename: None,
    env_conflict_keywords: &[],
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
    SessionIdentitySpec {
        client_policy: ClientSessionPolicy::FirstPresent,
        client_headers: &["x-qoder-session-id", "x-session-id", "session-id"],
        client_prefix: Some("qoder_"),
        client_body_session_fallback: true,
        accounting_headers: &["x-qoder-session-id"],
        accounting_preferred_header: None,
        accounting_body_pointers: &[],
        accounting_claude_user_id: false,
        title_headers: &[],
        title_body_pointers: &[],
        title_strip_prefix: None,
        title_strip_prefix_required: false,
    },
);

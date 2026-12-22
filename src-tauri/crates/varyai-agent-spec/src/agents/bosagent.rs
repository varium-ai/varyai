use crate::{
    AgentCapabilities, AgentId, AgentLifecycle, AgentSpec, ClientSessionPolicy, ConfigWriteMode,
    ConnectionSpec, DesktopIdentitySpec, GatewayProfileSpec, IntegrationKind, ModelControlMode,
    RuntimeNoticePolicy, SecurityAuditSpec, SessionIdentitySpec, ToolCatalogStyle, ToolFieldRule,
    ToolRiskSchemaEntry, ToolRiskSupport, ToolSemanticKind, TrashEffectKind,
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
        windows_process_names: &["BosAgentCN.exe", "BosAgentGlobal.exe", "BosAgent.exe"],
        launch_arguments: &[],
    }),
    gateway: GatewayProfileSpec {
        gateway_id: "bosagent",
        supports_shared_route: true,
        dedicated_proxy: false,
        session_label_prefix: None,
        security_display_prefix: None,
    },
    connection: ConnectionSpec::DEFAULT,
    prompt_filename: None,
    env_conflict_keywords: &[],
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
    SessionIdentitySpec {
        client_policy: ClientSessionPolicy::FirstUnique,
        client_headers: &[
            "x-session-id",
            "session_id",
            "session-id",
            "x-session-affinity",
        ],
        client_prefix: None,
        client_body_session_fallback: false,
        accounting_headers: &[],
        accounting_preferred_header: None,
        accounting_body_pointers: &[],
        accounting_claude_user_id: false,
        title_headers: &[],
        title_body_pointers: &[],
        title_strip_prefix: None,
        title_strip_prefix_required: false,
    },
);

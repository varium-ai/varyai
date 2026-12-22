use crate::{
    AgentCapabilities, AgentId, AgentLifecycle, AgentSpec, ClientSessionPolicy, ConfigWriteMode,
    ConnectionSpec, DesktopIdentitySpec, GatewayProfileSpec, IntegrationKind, ModelControlMode,
    ReportToolSchema, RuntimeNoticePolicy, SecurityAuditSpec, SessionIdentitySpec,
    ToolCatalogStyle, ToolRiskSchemaEntry, ToolRiskSupport, ToolSemanticKind, TrashEffectKind,
};

use super::shared;
const TOOL_SCHEMAS: &[ToolRiskSchemaEntry] = &[ToolRiskSchemaEntry {
    tool_name: "Bash",
    field: None,
    semantic: Some(ToolSemanticKind::Shell("command")),
}];

pub(super) const SPEC: AgentSpec = AgentSpec {
    id: AgentId::DoubaoWork,
    aliases: &[],
    lifecycle: AgentLifecycle::Active,
    family: None,
    capabilities: AgentCapabilities {
        integration: IntegrationKind::AuditOnly,
        config_write_mode: ConfigWriteMode::Switch,
        default_model: ModelControlMode::Unsupported,
        trash_default: TrashEffectKind::VaryOnly,
        local_proxy: false,
        takeover: true,
        routing_switch: true,
        shared_catalog: false,
        mcp: false,
        skills: false,
        history_read: true,
        desktop_restart: true,
        managed_agent_app: false,
        default_visible: false,
    },
    desktop: Some(DesktopIdentitySpec {
        macos_bundle_ids: &["com.work.pc.doubao"],
        windows_layouts: &[
            ("DoubaoWork\\Application", "DoubaoWork.exe"),
            ("DoubaoWork", "DoubaoWork.exe"),
        ],
        windows_process_names: &["DoubaoWork.exe"],
        launch_arguments: shared::LOOPBACK_DEBUG_ARGS,
    }),
    gateway: GatewayProfileSpec {
        gateway_id: "doubaowork",
        supports_shared_route: false,
        dedicated_proxy: true,
        session_label_prefix: Some("doubaowork_"),
        security_display_prefix: None,
    },
    connection: ConnectionSpec::DEFAULT,
    prompt_filename: None,
    env_conflict_keywords: &[],
    extensions: &["doubao-checkin"],
};

pub(super) const SECURITY: SecurityAuditSpec = SecurityAuditSpec::new(
    &SPEC,
    Some("doubaowork_"),
    SecurityAuditSpec::DEFAULT_HEADERLESS_SKEW_MS,
    &[],
    ToolRiskSupport::NativeHook {
        schema_id: "builtin:doubaowork:tools:v1",
        schemas: TOOL_SCHEMAS,
        report: Some(ReportToolSchema {
            schema_id: "builtin:doubaowork:tool-reports:v1",
            tool_name: "shell",
            semantic: ToolSemanticKind::Shell("command"),
        }),
    },
    ToolCatalogStyle::Standard,
    false,
    RuntimeNoticePolicy::None,
    SessionIdentitySpec {
        client_policy: ClientSessionPolicy::FirstUnique,
        client_headers: &[
            "x-session-id",
            "session-id",
            "session_id",
            "x-conversation-id",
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

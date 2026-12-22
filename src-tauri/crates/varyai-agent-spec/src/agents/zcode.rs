use crate::{
    AgentCapabilities, AgentId, AgentLifecycle, AgentSpec, ClientSessionPolicy, ConfigWriteMode,
    DesktopIdentitySpec, GatewayProfileSpec, IntegrationKind, ModelControlMode,
    RuntimeNoticePolicy, SecurityAuditSpec, SessionIdentitySpec, ToolCatalogStyle, ToolRiskSupport,
    TrashEffectKind,
};

use super::shared;
pub(super) const SPEC: AgentSpec = AgentSpec {
    id: AgentId::ZCode,
    aliases: &[],
    lifecycle: AgentLifecycle::Active,
    family: None,
    capabilities: AgentCapabilities {
        integration: IntegrationKind::ConfigProjection,
        config_write_mode: ConfigWriteMode::Additive,
        default_model: ModelControlMode::ConfigField,
        trash_default: TrashEffectKind::VaryOnly,
        local_proxy: false,
        takeover: true,
        routing_switch: true,
        shared_catalog: true,
        mcp: false,
        skills: false,
        history_read: true,
        desktop_restart: true,
        managed_agent_app: true,
        default_visible: false,
    },
    desktop: Some(DesktopIdentitySpec {
        macos_bundle_ids: &["dev.zcode.app"],
        windows_layouts: &[
            ("ZCode", "ZCode.exe"),
            ("Z-Code", "ZCode.exe"),
            ("Z-Code", "Z-Code.exe"),
            ("ZCode", "Z-Code.exe"),
        ],
        windows_process_names: &["ZCode.exe", "Z-Code.exe"],
        launch_arguments: &[],
    }),
    gateway: GatewayProfileSpec {
        gateway_id: "zcode",
        supports_shared_route: true,
        dedicated_proxy: true,
        session_label_prefix: None,
        security_display_prefix: None,
    },
    prompt_filename: None,
    env_conflict_keywords: &[],
    extensions: &["agent-rewards", "default-model-unsupported"],
};

pub(super) const SECURITY: SecurityAuditSpec = SecurityAuditSpec::new(
    &SPEC,
    Some("zcode_"),
    SecurityAuditSpec::DEFAULT_HEADERLESS_SKEW_MS,
    &[],
    ToolRiskSupport::ProxySchemas {
        schema_id: "builtin:zcode:tools:v1",
        schemas: shared::BASH_COMMAND_SCHEMAS,
    },
    ToolCatalogStyle::Standard,
    true,
    RuntimeNoticePolicy::None,
    SessionIdentitySpec {
        client_policy: ClientSessionPolicy::FirstPresent,
        client_headers: &["x-session-id"],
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

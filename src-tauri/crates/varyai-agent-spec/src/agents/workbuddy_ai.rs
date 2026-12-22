use crate::{
    AgentCapabilities, AgentId, AgentLifecycle, AgentSpec, ClientSessionPolicy, ConfigWriteMode,
    ConnectionSpec, DesktopIdentitySpec, DesktopProfileRoot, GatewayProfileSpec, IntegrationKind,
    ModelControlMode, RuntimeNoticePolicy, SecurityAuditSpec, SessionIdentitySpec,
    ToolCatalogStyle, ToolRiskSupport, TrashEffectKind,
};

use super::shared;
pub(super) const SPEC: AgentSpec = AgentSpec {
    id: AgentId::WorkBuddyAi,
    aliases: &["workbuddy_ai"],
    lifecycle: AgentLifecycle::Active,
    family: Some("workbuddy"),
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
        macos_bundle_ids: &["com.workbuddy.workbuddy-ai"],
        windows_layouts: &[
            ("WorkBuddyAI", "WorkBuddyAI.exe"),
            ("WorkBuddy AI", "WorkBuddyAI.exe"),
            ("WorkBuddy-AI", "WorkBuddyAI.exe"),
            ("WorkBuddy AI", "WorkBuddy.exe"),
            ("WorkBuddy-AI", "WorkBuddy.exe"),
            ("WorkBuddyAI", "WorkBuddy.exe"),
        ],
        windows_process_names: &["WorkBuddyAI.exe", "WorkBuddyAI-app.exe", "WorkBuddy.exe"],
        launch_arguments: shared::LOOPBACK_DEBUG_ARGS,
    }),
    gateway: GatewayProfileSpec {
        gateway_id: "workbuddy-ai",
        supports_shared_route: true,
        dedicated_proxy: true,
        session_label_prefix: None,
        security_display_prefix: None,
    },
    connection: ConnectionSpec {
        desktop_helper_revision: Some(3),
        desktop_profile_root: Some(DesktopProfileRoot::HomeSubpath(".workbuddy-ai")),
        ..ConnectionSpec::DEFAULT
    },
    prompt_filename: None,
    env_conflict_keywords: &[],
    extensions: &["workbuddy-native-subscription"],
};

pub(super) const SECURITY: SecurityAuditSpec = SecurityAuditSpec::new(
    &SPEC,
    Some("workbuddy-ai_"),
    SecurityAuditSpec::DEFAULT_HEADERLESS_SKEW_MS,
    &[],
    ToolRiskSupport::ProxySchemas {
        schema_id: "builtin:workbuddy-ai:tools:v1",
        schemas: shared::BASH_COMMAND_SCHEMAS,
    },
    ToolCatalogStyle::Standard,
    false,
    RuntimeNoticePolicy::None,
    SessionIdentitySpec {
        client_policy: ClientSessionPolicy::FirstPresent,
        client_headers: &["x-conversation-id"],
        client_prefix: None,
        client_body_session_fallback: false,
        accounting_headers: &[],
        accounting_preferred_header: None,
        accounting_body_pointers: &[],
        accounting_claude_user_id: false,
        title_headers: &["x-conversation-id"],
        title_body_pointers: &["/metadata/session_id"],
        title_strip_prefix: None,
        title_strip_prefix_required: false,
    },
);

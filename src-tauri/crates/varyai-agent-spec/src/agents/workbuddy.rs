use crate::{
    AgentCapabilities, AgentId, AgentLifecycle, AgentSpec, ConfigWriteMode, DesktopIdentitySpec,
    GatewayProfileSpec, IntegrationKind, ModelControlMode, RuntimeNoticePolicy, SecurityAuditSpec,
    ToolCatalogStyle, ToolRiskSupport, TrashEffectKind,
};

use super::shared;
pub(super) const SPEC: AgentSpec = AgentSpec {
    id: AgentId::WorkBuddy,
    aliases: &[],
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
        macos_bundle_ids: &["com.tencent.workbuddy.mac"],
        windows_layouts: &[("WorkBuddy", "WorkBuddy.exe")],
        launch_arguments: shared::LOOPBACK_DEBUG_ARGS,
    }),
    gateway: GatewayProfileSpec {
        gateway_id: "workbuddy",
        supports_shared_route: true,
        dedicated_proxy: true,
        session_label_prefix: None,
    },
    extensions: &["workbuddy-checkin", "workbuddy-native-subscription"],
};

pub(super) const SECURITY: SecurityAuditSpec = SecurityAuditSpec::new(
    &SPEC,
    Some("workbuddy_"),
    SecurityAuditSpec::DEFAULT_HEADERLESS_SKEW_MS,
    &[],
    ToolRiskSupport::ProxySchemas {
        schema_id: "builtin:workbuddy:tools:v1",
        schemas: shared::BASH_COMMAND_SCHEMAS,
    },
    ToolCatalogStyle::Standard,
    false,
    RuntimeNoticePolicy::None,
);

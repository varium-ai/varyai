use crate::{
    AgentCapabilities, AgentId, AgentLifecycle, AgentSpec, ConfigWriteMode, DesktopIdentitySpec,
    GatewayProfileSpec, IntegrationKind, ModelControlMode, RuntimeNoticePolicy, SecurityAuditSpec,
    ToolCatalogStyle, ToolRiskSupport, TrashEffectKind,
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
        launch_arguments: &[],
    }),
    gateway: GatewayProfileSpec {
        gateway_id: "zcode",
        supports_shared_route: true,
        dedicated_proxy: true,
        session_label_prefix: None,
    },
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
);

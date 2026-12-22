use crate::{
    AgentCapabilities, AgentId, AgentLifecycle, AgentSpec, ConfigWriteMode, DesktopIdentitySpec,
    GatewayProfileSpec, IntegrationKind, ModelControlMode, RuntimeNoticePolicy, SecurityAuditSpec,
    ToolCatalogStyle, ToolRiskSupport, TrashEffectKind,
};

use super::shared;
pub(super) const SPEC: AgentSpec = AgentSpec {
    id: AgentId::TraeIntl,
    aliases: &["trae_intl"],
    lifecycle: AgentLifecycle::Active,
    family: Some("trae"),
    capabilities: AgentCapabilities {
        integration: IntegrationKind::ManagedBridge,
        config_write_mode: ConfigWriteMode::Additive,
        default_model: ModelControlMode::BridgeCatalog,
        trash_default: TrashEffectKind::VaryOnly,
        local_proxy: false,
        takeover: true,
        routing_switch: true,
        shared_catalog: false,
        mcp: false,
        skills: false,
        history_read: true,
        desktop_restart: true,
        managed_agent_app: true,
        default_visible: false,
    },
    desktop: Some(DesktopIdentitySpec {
        macos_bundle_ids: &["com.trae.app"],
        windows_layouts: &[("Trae", "Trae.exe")],
        launch_arguments: &[],
    }),
    gateway: GatewayProfileSpec {
        gateway_id: "trae-intl",
        supports_shared_route: true,
        dedicated_proxy: true,
        session_label_prefix: Some("trae_"),
    },
    extensions: &[],
};

pub(super) const SECURITY: SecurityAuditSpec = SecurityAuditSpec::new(
    &SPEC,
    None,
    SecurityAuditSpec::DEFAULT_HEADERLESS_SKEW_MS,
    &[],
    ToolRiskSupport::NativeHook {
        schema_id: "builtin:trae-intl:tools:v1",
        schemas: shared::TRAE_HOOK_TOOL_SCHEMAS,
        report: None,
    },
    ToolCatalogStyle::Standard,
    false,
    RuntimeNoticePolicy::None,
);

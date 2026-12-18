use crate::{
    AgentCapabilities, AgentId, AgentLifecycle, AgentSpec, ConfigWriteMode, DesktopIdentitySpec,
    GatewayProfileSpec, IntegrationKind, ModelControlMode, TrashEffectKind,
};

const LOOPBACK_DEBUG_ARGS: &[&str] = &[
    "--remote-debugging-port=0",
    "--remote-debugging-address=127.0.0.1",
];

/// Complete authoritative catalog of every Agent known to Vary AI.
///
/// The order matches [`AgentId::ALL`].
pub const SPECS: &[AgentSpec] = &[
    AgentSpec {
        id: AgentId::Claude,
        aliases: &[],
        lifecycle: AgentLifecycle::Active,
        family: Some("claude"),
        capabilities: AgentCapabilities {
            integration: IntegrationKind::LocalProxySwitch,
            config_write_mode: ConfigWriteMode::Switch,
            default_model: ModelControlMode::ConfigField,
            trash_default: TrashEffectKind::NativeRecycle,
            local_proxy: true,
            takeover: true,
            routing_switch: true,
            shared_catalog: true,
            mcp: true,
            skills: true,
            history_read: true,
            desktop_restart: false,
            managed_agent_app: false,
            default_visible: true,
        },
        desktop: None,
        gateway: GatewayProfileSpec {
            gateway_id: "claude",
            supports_shared_route: true,
            dedicated_proxy: false,
            session_label_prefix: None,
        },
        extensions: &[],
    },
    AgentSpec {
        id: AgentId::ClaudeDesktop,
        aliases: &["claude_desktop", "claudedesktop"],
        lifecycle: AgentLifecycle::Active,
        family: Some("claude"),
        capabilities: AgentCapabilities {
            integration: IntegrationKind::ConfigProjection,
            config_write_mode: ConfigWriteMode::Switch,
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
            managed_agent_app: false,
            default_visible: true,
        },
        desktop: Some(DesktopIdentitySpec {
            macos_bundle_ids: &["com.anthropic.claudefordesktop"],
            windows_layouts: &[("Claude", "Claude.exe")],
            launch_arguments: &[],
        }),
        gateway: GatewayProfileSpec {
            gateway_id: "claude-desktop",
            supports_shared_route: true,
            dedicated_proxy: false,
            session_label_prefix: None,
        },
        extensions: &[],
    },
    AgentSpec {
        id: AgentId::Codex,
        aliases: &[],
        lifecycle: AgentLifecycle::Active,
        family: Some("codex"),
        capabilities: AgentCapabilities {
            integration: IntegrationKind::ManagedBridge,
            config_write_mode: ConfigWriteMode::Switch,
            default_model: ModelControlMode::BridgeCatalog,
            trash_default: TrashEffectKind::NativeRecycle,
            local_proxy: true,
            takeover: true,
            routing_switch: true,
            shared_catalog: true,
            mcp: true,
            skills: true,
            history_read: true,
            desktop_restart: true,
            managed_agent_app: false,
            default_visible: true,
        },
        desktop: Some(DesktopIdentitySpec {
            macos_bundle_ids: &["com.openai.codex"],
            windows_layouts: &[("Codex", "Codex.exe")],
            launch_arguments: &[],
        }),
        gateway: GatewayProfileSpec {
            gateway_id: "codex",
            supports_shared_route: true,
            dedicated_proxy: false,
            session_label_prefix: Some("codex_"),
        },
        extensions: &["codex-proxy-diagnostic", "codex-oauth"],
    },
    AgentSpec {
        id: AgentId::Gemini,
        aliases: &[],
        lifecycle: AgentLifecycle::Active,
        family: None,
        capabilities: AgentCapabilities {
            integration: IntegrationKind::LocalProxySwitch,
            config_write_mode: ConfigWriteMode::Switch,
            default_model: ModelControlMode::ConfigField,
            trash_default: TrashEffectKind::NativeRecycle,
            local_proxy: true,
            takeover: true,
            routing_switch: true,
            shared_catalog: true,
            mcp: true,
            skills: true,
            history_read: true,
            desktop_restart: false,
            managed_agent_app: false,
            default_visible: true,
        },
        desktop: None,
        gateway: GatewayProfileSpec {
            gateway_id: "gemini",
            supports_shared_route: true,
            dedicated_proxy: false,
            session_label_prefix: None,
        },
        extensions: &[],
    },
    AgentSpec {
        id: AgentId::GrokBuild,
        aliases: &["grok-build", "grok_build", "grok"],
        lifecycle: AgentLifecycle::Active,
        family: None,
        capabilities: AgentCapabilities {
            integration: IntegrationKind::LocalProxySwitch,
            config_write_mode: ConfigWriteMode::Switch,
            default_model: ModelControlMode::ConfigField,
            trash_default: TrashEffectKind::NativeRecycle,
            local_proxy: true,
            takeover: true,
            routing_switch: true,
            shared_catalog: true,
            mcp: true,
            skills: true,
            history_read: true,
            desktop_restart: false,
            managed_agent_app: false,
            default_visible: true,
        },
        desktop: None,
        gateway: GatewayProfileSpec {
            gateway_id: "grokbuild",
            supports_shared_route: true,
            dedicated_proxy: false,
            session_label_prefix: None,
        },
        extensions: &["xai-oauth"],
    },
    AgentSpec {
        id: AgentId::OpenCode,
        aliases: &[],
        lifecycle: AgentLifecycle::Active,
        family: None,
        capabilities: AgentCapabilities {
            integration: IntegrationKind::ConfigProjection,
            config_write_mode: ConfigWriteMode::Additive,
            default_model: ModelControlMode::ConfigField,
            trash_default: TrashEffectKind::VaryOnly,
            local_proxy: false,
            takeover: false,
            routing_switch: false,
            shared_catalog: true,
            mcp: true,
            skills: true,
            history_read: true,
            desktop_restart: false,
            managed_agent_app: false,
            default_visible: true,
        },
        desktop: None,
        gateway: GatewayProfileSpec {
            gateway_id: "opencode",
            supports_shared_route: true,
            dedicated_proxy: false,
            session_label_prefix: Some("opencode_"),
        },
        extensions: &[],
    },
    AgentSpec {
        id: AgentId::OpenClaw,
        aliases: &[],
        lifecycle: AgentLifecycle::Active,
        family: None,
        capabilities: AgentCapabilities {
            integration: IntegrationKind::ConfigProjection,
            config_write_mode: ConfigWriteMode::Additive,
            default_model: ModelControlMode::ConfigField,
            trash_default: TrashEffectKind::VaryOnly,
            local_proxy: false,
            takeover: false,
            routing_switch: false,
            shared_catalog: true,
            mcp: false,
            skills: false,
            history_read: true,
            desktop_restart: false,
            managed_agent_app: false,
            default_visible: true,
        },
        desktop: None,
        gateway: GatewayProfileSpec {
            gateway_id: "openclaw",
            supports_shared_route: true,
            dedicated_proxy: false,
            session_label_prefix: None,
        },
        extensions: &[],
    },
    AgentSpec {
        id: AgentId::Hermes,
        aliases: &[],
        lifecycle: AgentLifecycle::Active,
        family: None,
        capabilities: AgentCapabilities {
            integration: IntegrationKind::ConfigProjection,
            config_write_mode: ConfigWriteMode::Additive,
            default_model: ModelControlMode::ConfigField,
            trash_default: TrashEffectKind::VaryOnly,
            local_proxy: false,
            takeover: false,
            routing_switch: false,
            shared_catalog: true,
            mcp: true,
            skills: true,
            history_read: true,
            desktop_restart: true,
            managed_agent_app: false,
            default_visible: false,
        },
        desktop: Some(DesktopIdentitySpec {
            macos_bundle_ids: &["com.nousresearch.hermes-bundled", "com.nousresearch.hermes"],
            windows_layouts: &[
                ("Hermes Agent", "Hermes Agent.exe"),
                ("Hermes", "Hermes.exe"),
                ("hermes-desktop", "Hermes.exe"),
            ],
            launch_arguments: &[],
        }),
        gateway: GatewayProfileSpec {
            gateway_id: "hermes",
            supports_shared_route: true,
            dedicated_proxy: false,
            session_label_prefix: Some("hermes_"),
        },
        extensions: &["hermes-memory"],
    },
    AgentSpec {
        id: AgentId::Pi,
        aliases: &[],
        lifecycle: AgentLifecycle::Active,
        family: Some("pi"),
        capabilities: AgentCapabilities {
            integration: IntegrationKind::ConfigProjection,
            config_write_mode: ConfigWriteMode::Additive,
            default_model: ModelControlMode::ConfigField,
            trash_default: TrashEffectKind::NativeRecycle,
            local_proxy: false,
            takeover: false,
            routing_switch: true,
            shared_catalog: true,
            mcp: false,
            skills: true,
            history_read: true,
            desktop_restart: false,
            managed_agent_app: false,
            default_visible: true,
        },
        desktop: None,
        gateway: GatewayProfileSpec {
            gateway_id: "pi",
            supports_shared_route: true,
            dedicated_proxy: true,
            session_label_prefix: None,
        },
        extensions: &["pi-session-helper"],
    },
    AgentSpec {
        id: AgentId::Omp,
        aliases: &[],
        lifecycle: AgentLifecycle::HistoryOnly,
        family: Some("pi"),
        capabilities: AgentCapabilities {
            integration: IntegrationKind::None,
            config_write_mode: ConfigWriteMode::None,
            default_model: ModelControlMode::Unsupported,
            trash_default: TrashEffectKind::NativeRecycle,
            local_proxy: false,
            takeover: false,
            routing_switch: false,
            shared_catalog: false,
            mcp: false,
            skills: false,
            history_read: true,
            desktop_restart: false,
            managed_agent_app: false,
            default_visible: false,
        },
        desktop: None,
        gateway: GatewayProfileSpec {
            gateway_id: "omp",
            supports_shared_route: false,
            dedicated_proxy: false,
            session_label_prefix: None,
        },
        extensions: &[],
    },
    AgentSpec {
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
            launch_arguments: LOOPBACK_DEBUG_ARGS,
        }),
        gateway: GatewayProfileSpec {
            gateway_id: "workbuddy",
            supports_shared_route: true,
            dedicated_proxy: true,
            session_label_prefix: None,
        },
        extensions: &["workbuddy-checkin", "workbuddy-native-subscription"],
    },
    AgentSpec {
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
            launch_arguments: LOOPBACK_DEBUG_ARGS,
        }),
        gateway: GatewayProfileSpec {
            gateway_id: "workbuddy-ai",
            supports_shared_route: true,
            dedicated_proxy: true,
            session_label_prefix: None,
        },
        extensions: &["workbuddy-native-subscription"],
    },
    AgentSpec {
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
            launch_arguments: LOOPBACK_DEBUG_ARGS,
        }),
        gateway: GatewayProfileSpec {
            gateway_id: "qoder",
            supports_shared_route: true,
            dedicated_proxy: true,
            session_label_prefix: None,
        },
        extensions: &["qoder-certificate", "agent-rewards"],
    },
    AgentSpec {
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
            launch_arguments: LOOPBACK_DEBUG_ARGS,
        }),
        gateway: GatewayProfileSpec {
            gateway_id: "doubaowork",
            supports_shared_route: false,
            dedicated_proxy: true,
            session_label_prefix: Some("doubaowork_"),
        },
        extensions: &["doubao-checkin"],
    },
    AgentSpec {
        id: AgentId::Trae,
        aliases: &[],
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
            macos_bundle_ids: &["cn.trae.app"],
            windows_layouts: &[("Trae CN", "Trae CN.exe")],
            launch_arguments: &[],
        }),
        gateway: GatewayProfileSpec {
            gateway_id: "trae",
            supports_shared_route: true,
            dedicated_proxy: true,
            session_label_prefix: Some("trae_cn_"),
        },
        extensions: &["agent-rewards"],
    },
    AgentSpec {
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
    },
    AgentSpec {
        id: AgentId::Kimi,
        aliases: &[],
        lifecycle: AgentLifecycle::Active,
        family: None,
        capabilities: AgentCapabilities {
            integration: IntegrationKind::ConfigProjection,
            config_write_mode: ConfigWriteMode::Additive,
            default_model: ModelControlMode::ConfigField,
            trash_default: TrashEffectKind::NativeArchive,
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
            macos_bundle_ids: &["com.kimi.code.desktop"],
            windows_layouts: &[
                ("Kimi Code", "Kimi Code.exe"),
                ("KimiCode", "KimiCode.exe"),
                ("Kimi-Code", "Kimi Code.exe"),
                ("Kimi-Code", "KimiCode.exe"),
                ("Kimi Code", "KimiCode.exe"),
                ("KimiCode", "Kimi Code.exe"),
            ],
            launch_arguments: &[],
        }),
        gateway: GatewayProfileSpec {
            gateway_id: "kimi",
            supports_shared_route: true,
            dedicated_proxy: true,
            session_label_prefix: None,
        },
        extensions: &[],
    },
    AgentSpec {
        id: AgentId::Qwen,
        aliases: &[],
        lifecycle: AgentLifecycle::Active,
        family: None,
        capabilities: AgentCapabilities {
            integration: IntegrationKind::ConfigProjection,
            config_write_mode: ConfigWriteMode::Additive,
            default_model: ModelControlMode::ConfigField,
            trash_default: TrashEffectKind::NativeRecycle,
            local_proxy: false,
            takeover: true,
            routing_switch: true,
            shared_catalog: true,
            mcp: false,
            skills: false,
            history_read: true,
            desktop_restart: false,
            managed_agent_app: true,
            default_visible: false,
        },
        desktop: None,
        gateway: GatewayProfileSpec {
            gateway_id: "qwen",
            supports_shared_route: true,
            dedicated_proxy: true,
            session_label_prefix: None,
        },
        extensions: &[],
    },
    AgentSpec {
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
    },
    AgentSpec {
        id: AgentId::DeepSeekHarness,
        aliases: &["deepseek_harness"],
        lifecycle: AgentLifecycle::Active,
        family: None,
        capabilities: AgentCapabilities {
            integration: IntegrationKind::ConfigProjection,
            config_write_mode: ConfigWriteMode::Additive,
            default_model: ModelControlMode::ConfigField,
            trash_default: TrashEffectKind::NativeRecycle,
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
            macos_bundle_ids: &["com.deepseek.dsh"],
            windows_layouts: &[("DeepSeek Harness", "DeepSeek Harness.exe")],
            launch_arguments: &[],
        }),
        gateway: GatewayProfileSpec {
            gateway_id: "deepseek-harness",
            supports_shared_route: true,
            dedicated_proxy: true,
            session_label_prefix: None,
        },
        extensions: &[],
    },
    AgentSpec {
        id: AgentId::Glm,
        aliases: &[],
        lifecycle: AgentLifecycle::LegacyReadOnly,
        family: None,
        capabilities: AgentCapabilities {
            integration: IntegrationKind::None,
            config_write_mode: ConfigWriteMode::Additive,
            default_model: ModelControlMode::Unsupported,
            trash_default: TrashEffectKind::Unsupported,
            local_proxy: false,
            takeover: false,
            routing_switch: false,
            shared_catalog: false,
            mcp: false,
            skills: false,
            history_read: false,
            desktop_restart: false,
            managed_agent_app: false,
            default_visible: false,
        },
        desktop: None,
        gateway: GatewayProfileSpec {
            gateway_id: "glm",
            supports_shared_route: false,
            dedicated_proxy: true,
            session_label_prefix: None,
        },
        extensions: &[],
    },
    AgentSpec {
        id: AgentId::T3Code,
        aliases: &["t3-code"],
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
            macos_bundle_ids: &["com.t3tools.t3code"],
            windows_layouts: &[
                ("T3 Code", "T3 Code.exe"),
                ("T3 Code (Alpha)", "T3 Code (Alpha).exe"),
                ("T3 Code (Beta)", "T3 Code (Beta).exe"),
                ("T3 Code (Nightly)", "T3 Code (Nightly).exe"),
                ("t3code", "T3 Code.exe"),
                ("t3code", "T3 Code (Alpha).exe"),
                ("t3code", "T3 Code (Beta).exe"),
                ("t3code", "T3 Code (Nightly).exe"),
            ],
            launch_arguments: &[],
        }),
        gateway: GatewayProfileSpec {
            gateway_id: "t3code",
            supports_shared_route: true,
            dedicated_proxy: false,
            session_label_prefix: Some("t3code_"),
        },
        extensions: &[],
    },
    AgentSpec {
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
    },
];

/// Return all registered static Agent specifications.
pub fn all_specs() -> &'static [AgentSpec] {
    SPECS
}

/// Look up the static specification for an [`AgentId`].
pub fn spec_by_id(id: AgentId) -> &'static AgentSpec {
    let idx = id as usize;
    debug_assert_eq!(SPECS[idx].id, id);
    &SPECS[idx]
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;
    use std::str::FromStr;

    use crate::{
        all_specs, spec_by_id, AgentFlags, AgentId, AgentLifecycle, AgentManifest, AgentMap,
        ModelControlMode, PluginError, PluginErrorKind,
    };

    #[test]
    fn specs_cover_every_agent_id_in_exact_order_and_without_duplicates() {
        assert_eq!(all_specs().len(), AgentId::ALL.len());
        let mut seen_ids = HashSet::new();
        let mut seen_names = HashSet::new();
        for (idx, &id) in AgentId::ALL.iter().enumerate() {
            let spec = &all_specs()[idx];
            assert_eq!(spec.id, id);
            assert_eq!(spec_by_id(id).id, id);
            assert!(seen_ids.insert(id));
            assert!(seen_names.insert(id.as_str()));
            assert_eq!(AgentId::parse(id.as_str()), Some(id));
            assert_eq!(AgentId::from_str(id.as_str()).unwrap(), id);
            for &alias in spec.aliases {
                assert_eq!(AgentId::parse(alias), Some(id));
            }
        }
    }

    #[test]
    fn desktop_restart_agents_define_both_macos_and_windows_identities() {
        for spec in all_specs() {
            if spec.capabilities.desktop_restart {
                let desktop = spec
                    .desktop
                    .expect("desktop_restart requires DesktopIdentitySpec");
                assert!(
                    !desktop.macos_bundle_ids.is_empty(),
                    "{} missing macOS bundle IDs",
                    spec.id
                );
                assert!(
                    !desktop.windows_layouts.is_empty(),
                    "{} missing Windows layouts",
                    spec.id
                );
            }
            if spec.capabilities.default_model == ModelControlMode::DesktopHelper {
                let desktop = spec
                    .desktop
                    .expect("DesktopHelper requires DesktopIdentitySpec");
                assert!(
                    !desktop.launch_arguments.is_empty(),
                    "{} DesktopHelper missing loopback launch arguments",
                    spec.id
                );
            }
        }
    }

    #[test]
    fn lifecycle_partitions_are_explicit() {
        assert_eq!(AgentId::Omp.lifecycle(), AgentLifecycle::HistoryOnly);
        assert_eq!(AgentId::Glm.lifecycle(), AgentLifecycle::LegacyReadOnly);
        assert!(!AgentId::Glm.spec().capabilities.history_read);
        assert!(AgentId::Omp.spec().capabilities.history_read);
        assert_eq!(
            all_specs()
                .iter()
                .filter(|spec| spec.lifecycle == AgentLifecycle::Active)
                .count(),
            21
        );
    }

    #[test]
    fn removed_cursor_identifiers_are_rejected() {
        for removed in ["cursor", "cursor-cli", "cursor-agent", "", "unknown"] {
            assert_eq!(AgentId::parse(removed), None);
            assert!(AgentId::from_str(removed).is_err());
        }
    }

    #[test]
    fn agent_flags_round_trip_flat_json_and_accept_legacy_aliases() {
        let legacy = serde_json::json!({
            "claude": true,
            "claudeDesktop": true,
            "grok": true,
            "trae-intl": false,
            "qoder-cn": true,
            "unknown_future_field": true,
            "non_bool_ignored": "text"
        });
        let flags: AgentFlags = serde_json::from_value(legacy).expect("parse legacy flags");
        assert!(flags.get(AgentId::Claude));
        assert!(flags.get(AgentId::ClaudeDesktop));
        assert!(flags.get(AgentId::GrokBuild));
        assert!(!flags.get(AgentId::TraeIntl));
        assert!(flags.get(AgentId::Qoder));
        assert!(flags.any_enabled());

        let serialized = serde_json::to_value(&flags).expect("serialize flags");
        assert_eq!(serialized["claude"], true);
        assert_eq!(serialized["claude-desktop"], true);
        assert_eq!(serialized["grokbuild"], true);
        assert_eq!(serialized["trae-intl"], false);
        assert_eq!(serialized["qoder"], true);
        assert!(serialized.get("unknown_future_field").is_none());
    }

    #[test]
    fn agent_map_preserves_canonical_keys_and_skips_unknown_entries() {
        let input = serde_json::json!({
            "claude_desktop": "model-a",
            "deepseek_harness": "model-b",
            "retired-agent": "ignored"
        });
        let map: AgentMap<String> = serde_json::from_value(input).expect("parse map");
        assert_eq!(map.len(), 2);
        assert_eq!(
            map.get(AgentId::ClaudeDesktop).map(String::as_str),
            Some("model-a")
        );
        assert_eq!(
            map.get(AgentId::DeepSeekHarness).map(String::as_str),
            Some("model-b")
        );
        let output = serde_json::to_value(&map).expect("serialize map");
        assert_eq!(output["claude-desktop"], "model-a");
        assert_eq!(output["deepseek-harness"], "model-b");
    }

    #[test]
    fn manifests_serialize_cleanly_for_all_agents() {
        let manifests: Vec<AgentManifest> = all_specs().iter().map(AgentManifest::from).collect();
        assert_eq!(manifests.len(), AgentId::ALL.len());
        let json = serde_json::to_value(&manifests).expect("serialize manifests");
        assert!(json.is_array());
    }

    #[test]
    fn plugin_errors_expose_only_sanitized_keys() {
        let err = PluginError::with_reason(PluginErrorKind::Conflict, "owned_field_modified");
        assert_eq!(err.i18n_key(), "agentConnections.conflict");
        assert!(!err.kind.is_retryable());
        assert!(PluginErrorKind::BridgePending.is_retryable());
    }

    #[test]
    fn trash_default_partitions_native_and_vary_only_agents() {
        use crate::TrashEffectKind;

        let native_recycle = [
            AgentId::Claude,
            AgentId::Codex,
            AgentId::Gemini,
            AgentId::GrokBuild,
            AgentId::Pi,
            AgentId::Omp,
            AgentId::Qwen,
            AgentId::DeepSeekHarness,
        ];
        let native_archive = [AgentId::Kimi];
        let vary_only = [
            AgentId::ClaudeDesktop,
            AgentId::OpenCode,
            AgentId::OpenClaw,
            AgentId::Hermes,
            AgentId::WorkBuddy,
            AgentId::WorkBuddyAi,
            AgentId::Qoder,
            AgentId::DoubaoWork,
            AgentId::Trae,
            AgentId::TraeIntl,
            AgentId::ZCode,
            AgentId::T3Code,
            AgentId::BosAgent,
        ];

        for id in native_recycle {
            assert_eq!(
                spec_by_id(id).capabilities.trash_default,
                TrashEffectKind::NativeRecycle,
                "{id} should default to NativeRecycle"
            );
        }
        for id in native_archive {
            assert_eq!(
                spec_by_id(id).capabilities.trash_default,
                TrashEffectKind::NativeArchive,
                "{id} should default to NativeArchive"
            );
        }
        for id in vary_only {
            assert_eq!(
                spec_by_id(id).capabilities.trash_default,
                TrashEffectKind::VaryOnly,
                "{id} should default to VaryOnly"
            );
        }
        assert_eq!(
            spec_by_id(AgentId::Glm).capabilities.trash_default,
            TrashEffectKind::Unsupported
        );
    }
}

//! Vertical per-Agent plugins and global [`AgentRegistry`] assembly.
//!
//! Each Agent lives in its own isolated submodule implementing only the
//! capability traits it supports from `varyai-backend::agent_plugin`.

mod bosagent;
mod deepseek_harness;
mod gemini;
mod grokbuild;
mod hermes;
mod kimi;
mod openclaw;
mod opencode;
mod pi;
mod qwen;
mod shared;
mod t3code;
mod trae;
mod workbuddy;
mod zcode;

use std::sync::Arc;

use varyai_backend::agent_plugin::{install_global_registry, AgentPlugin, AgentRegistry};
use varyai_backend::services::trae_bridge::shared::Edition as TraeEdition;

/// Build the registry containing all migrated Agent plugins.
///
/// Unmigrated Agents fall back seamlessly to legacy handlers via the Strangler
/// Fig dispatcher in `varyai-backend`.
pub fn build_registry() -> AgentRegistry {
    let mut registry = AgentRegistry::new();
    let plugins: [Arc<dyn AgentPlugin>; 16] = [
        // Pilot A: standard CLI / file-projection plugins
        Arc::new(bosagent::BosAgentPlugin),
        Arc::new(kimi::KimiPlugin),
        // Pilot B: dual-edition family + DesktopHelper default-model plugins
        Arc::new(workbuddy::WorkBuddyFamilyPlugin::new(
            workbuddy::WorkBuddyEdition::China,
        )),
        Arc::new(workbuddy::WorkBuddyFamilyPlugin::new(
            workbuddy::WorkBuddyEdition::Ai,
        )),
        // Pilot C: dual-edition managed bridge plugins
        Arc::new(trae::TraeFamilyPlugin::new(TraeEdition::China)),
        Arc::new(trae::TraeFamilyPlugin::new(TraeEdition::International)),
        // Wave 3A: standard CLI / file-projection plugins
        Arc::new(opencode::OpenCodePlugin),
        Arc::new(openclaw::OpenClawPlugin),
        Arc::new(hermes::HermesPlugin),
        Arc::new(pi::PiPlugin),
        Arc::new(gemini::GeminiPlugin),
        Arc::new(grokbuild::GrokBuildPlugin),
        Arc::new(qwen::QwenPlugin),
        Arc::new(zcode::ZCodePlugin),
        Arc::new(deepseek_harness::DeepSeekHarnessPlugin),
        Arc::new(t3code::T3CodePlugin),
    ];
    for plugin in plugins {
        // Static built-in registrations are verified by unit and conformance tests.
        let _ = registry.register(plugin);
    }
    registry
}

/// Install the process-wide [`AgentRegistry`] once at startup (or in tests).
pub fn ensure_installed() -> &'static AgentRegistry {
    install_global_registry(build_registry())
}

#[cfg(test)]
mod tests {
    use varyai_agent_spec::{AgentId, IntegrationKind, ModelControlMode};

    use super::build_registry;

    #[test]
    fn registry_contains_m2_pilots_and_wave_3a_plugins_without_conflicts() {
        let registry = build_registry();
        assert_eq!(registry.len(), 16);

        for (id, expected_kind, expected_model_mode) in [
            (
                AgentId::BosAgent,
                IntegrationKind::ConfigProjection,
                ModelControlMode::ConfigField,
            ),
            (
                AgentId::Kimi,
                IntegrationKind::ConfigProjection,
                ModelControlMode::ConfigField,
            ),
            (
                AgentId::WorkBuddy,
                IntegrationKind::ConfigProjection,
                ModelControlMode::DesktopHelper,
            ),
            (
                AgentId::WorkBuddyAi,
                IntegrationKind::ConfigProjection,
                ModelControlMode::DesktopHelper,
            ),
            (
                AgentId::Trae,
                IntegrationKind::ManagedBridge,
                ModelControlMode::BridgeCatalog,
            ),
            (
                AgentId::TraeIntl,
                IntegrationKind::ManagedBridge,
                ModelControlMode::BridgeCatalog,
            ),
            (
                AgentId::OpenCode,
                IntegrationKind::ConfigProjection,
                ModelControlMode::ConfigField,
            ),
            (
                AgentId::OpenClaw,
                IntegrationKind::ConfigProjection,
                ModelControlMode::ConfigField,
            ),
            (
                AgentId::Hermes,
                IntegrationKind::ConfigProjection,
                ModelControlMode::ConfigField,
            ),
            (
                AgentId::Pi,
                IntegrationKind::ConfigProjection,
                ModelControlMode::ConfigField,
            ),
            (
                AgentId::Gemini,
                IntegrationKind::LocalProxySwitch,
                ModelControlMode::ConfigField,
            ),
            (
                AgentId::GrokBuild,
                IntegrationKind::LocalProxySwitch,
                ModelControlMode::ConfigField,
            ),
            (
                AgentId::Qwen,
                IntegrationKind::ConfigProjection,
                ModelControlMode::ConfigField,
            ),
            (
                AgentId::ZCode,
                IntegrationKind::ConfigProjection,
                ModelControlMode::ConfigField,
            ),
            (
                AgentId::DeepSeekHarness,
                IntegrationKind::ConfigProjection,
                ModelControlMode::ConfigField,
            ),
            (
                AgentId::T3Code,
                IntegrationKind::ConfigProjection,
                ModelControlMode::ConfigField,
            ),
        ] {
            let plugin = registry.get(id).unwrap_or_else(|| panic!("missing {id}"));
            assert_eq!(
                plugin.integration().expect("integration").kind(),
                expected_kind
            );
            assert_eq!(
                plugin.default_model().expect("default_model").mode(),
                expected_model_mode
            );
        }

        // Verify OpenClaw's extended headerless skew tolerance and Hermes/Pi private headers.
        assert_eq!(
            registry
                .get(AgentId::OpenClaw)
                .unwrap()
                .security_audit()
                .headerless_skew_ms,
            10_000
        );
        assert_eq!(
            registry
                .get(AgentId::Hermes)
                .unwrap()
                .security_audit()
                .private_headers_to_strip,
            &["x-vary-hermes-session-id"]
        );
        assert_eq!(
            registry
                .get(AgentId::Pi)
                .unwrap()
                .security_audit()
                .private_headers_to_strip,
            &["x-vary-pi-session-id"]
        );
    }
}

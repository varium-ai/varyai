//! Vertical per-Agent plugins and global [`AgentRegistry`] assembly.
//!
//! Every [`varyai_agent_spec::AgentId`] is registered here in its own isolated
//! submodule (or parameterized family module), implementing only the capability
//! traits it supports from `varyai-backend::agent_plugin`.

mod bosagent;
mod claude;
mod claude_desktop;
pub mod codex;
mod deepseek_harness;
mod doubaowork;
mod gemini;
mod glm;
mod grokbuild;
mod hermes;
pub mod history;
mod kimi;
mod omp;
mod openclaw;
mod opencode;
mod pi;
mod qoder;
mod qwen;
pub mod shared;
mod t3code;
mod trae;
mod workbuddy;
mod zcode;

use std::sync::Arc;

use varyai_backend::agent_plugin::{install_global_registry, AgentPlugin, AgentRegistry};
use varyai_backend::services::trae_bridge::shared::Edition as TraeEdition;

/// Build the complete registry covering all 23 canonical Agent identities.
pub fn build_registry() -> AgentRegistry {
    let mut registry = AgentRegistry::new();
    let plugins: [Arc<dyn AgentPlugin>; 23] = [
        // Wave 3C: core local-proxy / managed-bridge clients
        Arc::new(claude::ClaudePlugin),
        Arc::new(codex::CodexPlugin),
        // Wave 3B: desktop, helper, and audit-only clients
        Arc::new(claude_desktop::ClaudeDesktopPlugin),
        Arc::new(qoder::QoderPlugin),
        Arc::new(doubaowork::DoubaoWorkPlugin),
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
        // Non-active identities retained explicitly for history and legacy accounting
        Arc::new(omp::OmpPlugin),
        Arc::new(glm::GlmPlugin),
    ];
    for plugin in plugins {
        // Static built-in registrations are verified by unit and conformance tests.
        let _ = registry.register(plugin);
    }
    registry
}

pub use history::{build_history_registry, ensure_history_installed};

/// Install the process-wide [`AgentRegistry`], [`HistoryPluginRegistry`], and config host once at startup.
pub fn ensure_installed() -> &'static AgentRegistry {
    varyai_backend::settings::ensure_config_host();
    #[cfg(any(target_os = "macos", windows))]
    varyai_backend::services::codex_app_server::register_worker_starter(
        codex::app_server::start_boxed,
    );
    let _ = ensure_history_installed();
    install_global_registry(build_registry())
}

#[cfg(test)]
mod tests {
    use varyai_agent_spec::{AgentId, AgentLifecycle, IntegrationKind, ModelControlMode};

    use super::build_registry;

    #[test]
    fn registry_covers_all_23_canonical_agent_ids_without_conflicts() {
        let registry = build_registry();
        assert_eq!(registry.len(), AgentId::ALL.len());

        for &id in &AgentId::ALL {
            let plugin = registry
                .get(id)
                .unwrap_or_else(|| panic!("missing plugin registration for {id}"));
            let spec = id.spec();
            assert_eq!(plugin.id(), id);
            assert_eq!(plugin.spec().id, id);

            match spec.capabilities.integration {
                IntegrationKind::None => assert!(plugin.integration().is_none(), "{id}"),
                kind => assert_eq!(plugin.integration().expect("integration").kind(), kind),
            }

            match spec.capabilities.default_model {
                ModelControlMode::Unsupported => {
                    assert!(plugin.default_model().is_none(), "{id}")
                }
                mode => assert_eq!(plugin.default_model().expect("default_model").mode(), mode),
            }
        }

        assert_eq!(
            registry.get(AgentId::Omp).unwrap().spec().lifecycle,
            AgentLifecycle::HistoryOnly
        );
        assert_eq!(
            registry.get(AgentId::Glm).unwrap().spec().lifecycle,
            AgentLifecycle::LegacyReadOnly
        );
        assert_eq!(
            registry
                .get(AgentId::DoubaoWork)
                .unwrap()
                .security_audit()
                .session_label_prefix,
            Some("doubaowork_")
        );
        assert_eq!(
            registry
                .get(AgentId::Codex)
                .unwrap()
                .security_audit()
                .session_label_prefix,
            Some("codex_")
        );
    }
}

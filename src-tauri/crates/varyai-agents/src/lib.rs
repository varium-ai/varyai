//! Vertical per-Agent plugins and global [`AgentRegistry`] assembly.
//!
//! Each Agent lives in its own isolated submodule implementing only the
//! capability traits it supports from `varyai-backend::agent_plugin`.

mod bosagent;
mod kimi;
mod shared;
mod trae;
mod workbuddy;

use std::sync::Arc;

use varyai_backend::agent_plugin::{install_global_registry, AgentPlugin, AgentRegistry};
use varyai_backend::services::trae_bridge::shared::Edition as TraeEdition;

/// Build the registry containing all migrated Agent plugins.
///
/// Unmigrated Agents fall back seamlessly to legacy handlers via the Strangler
/// Fig dispatcher in `varyai-backend`.
pub fn build_registry() -> AgentRegistry {
    let mut registry = AgentRegistry::new();
    let plugins: [Arc<dyn AgentPlugin>; 6] = [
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
    fn registry_contains_all_m2_pilot_plugins_without_conflicts() {
        let registry = build_registry();
        assert_eq!(registry.len(), 6);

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

        // Verify edition-isolated desktop helper roots for WorkBuddy family.
        let wb_cn = registry
            .get(AgentId::WorkBuddy)
            .unwrap()
            .default_model()
            .unwrap()
            .desktop_helper()
            .expect("workbuddy helper");
        let wb_ai = registry
            .get(AgentId::WorkBuddyAi)
            .unwrap()
            .default_model()
            .unwrap()
            .desktop_helper()
            .expect("workbuddy-ai helper");
        assert_ne!(wb_cn.profile_root, wb_ai.profile_root);

        // Verify edition-bound session prefixes for TRAE family.
        assert_eq!(
            registry
                .get(AgentId::Trae)
                .unwrap()
                .security_audit()
                .session_label_prefix,
            Some("trae_cn_")
        );
        assert_eq!(
            registry
                .get(AgentId::TraeIntl)
                .unwrap()
                .security_audit()
                .session_label_prefix,
            Some("trae_")
        );
    }
}

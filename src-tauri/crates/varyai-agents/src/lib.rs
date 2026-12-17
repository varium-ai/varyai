//! Vertical per-Agent plugins and global [`AgentRegistry`] assembly.
//!
//! Each Agent lives in its own isolated submodule implementing only the
//! capability traits it supports from `varyai-backend::agent_plugin`.

mod bosagent;
mod kimi;
mod shared;

use std::sync::Arc;

use varyai_backend::agent_plugin::{install_global_registry, AgentRegistry};

/// Build the registry containing all migrated Agent plugins.
///
/// Unmigrated Agents fall back seamlessly to legacy handlers via the Strangler
/// Fig dispatcher in `varyai-backend`.
pub fn build_registry() -> AgentRegistry {
    let mut registry = AgentRegistry::new();
    for plugin in [
        Arc::new(bosagent::BosAgentPlugin) as Arc<dyn varyai_backend::agent_plugin::AgentPlugin>,
        Arc::new(kimi::KimiPlugin),
    ] {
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
    fn registry_contains_pilot_a_plugins_without_conflicts() {
        let registry = build_registry();
        assert_eq!(registry.len(), 2);

        let bosagent = registry
            .get(AgentId::BosAgent)
            .expect("bosagent plugin registered");
        assert_eq!(
            bosagent.integration().expect("bosagent integration").kind(),
            IntegrationKind::ConfigProjection
        );
        assert_eq!(
            bosagent
                .default_model()
                .expect("bosagent default_model")
                .mode(),
            ModelControlMode::ConfigField
        );

        let kimi = registry.get(AgentId::Kimi).expect("kimi plugin registered");
        assert_eq!(
            kimi.integration().expect("kimi integration").kind(),
            IntegrationKind::ConfigProjection
        );
        assert_eq!(
            kimi.default_model().expect("kimi default_model").mode(),
            ModelControlMode::ConfigField
        );
    }
}

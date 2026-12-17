//! Grok Build vertical plugin (Wave 3A).

use varyai_agent_spec::{AgentId, IntegrationKind, ModelControlMode};
use varyai_backend::agent_plugin::{
    AgentPlugin, ClientIntegrationAdapter, DefaultModelAdapter, ProjectionContext,
};
use varyai_backend::grok_config;
use varyai_backend::services::agent_connections::document::Format;
use varyai_backend::services::agent_connections::native::model_string;
use varyai_backend::services::agent_connections::projections;

use crate::shared::{object_field, read_config_object};

const SELECTION_PATHS: &[&[&str]] = &[&["models", "default"]];

pub struct GrokBuildPlugin;

impl AgentPlugin for GrokBuildPlugin {
    fn id(&self) -> AgentId {
        AgentId::GrokBuild
    }

    fn integration(&self) -> Option<&dyn ClientIntegrationAdapter> {
        Some(self)
    }

    fn default_model(&self) -> Option<&dyn DefaultModelAdapter> {
        Some(self)
    }
}

impl ClientIntegrationAdapter for GrokBuildPlugin {
    fn kind(&self) -> IntegrationKind {
        IntegrationKind::LocalProxySwitch
    }

    fn project(&self, ctx: &mut ProjectionContext<'_>) -> Result<(), String> {
        projections::build(
            "grokbuild",
            ctx.catalog,
            ctx.base_url,
            ctx.token,
            ctx.selected,
            ctx.receipt,
            ctx.previous,
        )
    }
}

impl DefaultModelAdapter for GrokBuildPlugin {
    fn mode(&self) -> ModelControlMode {
        ModelControlMode::ConfigField
    }

    fn selection_paths(&self) -> &'static [&'static [&'static str]] {
        SELECTION_PATHS
    }

    fn observe_native_model(&self) -> Result<Option<String>, String> {
        let path = grok_config::get_grok_config_path();
        let value = read_config_object(&path, Format::Toml)?;
        let profile = model_string(object_field(&value, &["models", "default"])?)?;
        match profile {
            Some(profile) => model_string(object_field(&value, &["model", &profile, "model"])?)?
                .map_or(Ok(Some(profile)), |model| Ok(Some(model))),
            None => Ok(None),
        }
    }
}

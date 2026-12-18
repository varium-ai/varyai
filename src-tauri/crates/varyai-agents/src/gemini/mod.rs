//! Gemini CLI vertical plugin (Wave 3A).

pub mod trash;

use varyai_agent_spec::{AgentId, IntegrationKind, ModelControlMode};
use varyai_backend::agent_plugin::{
    AgentPlugin, ClientIntegrationAdapter, DefaultModelAdapter, ProjectionContext,
};
use varyai_backend::gemini_config;
use varyai_backend::services::agent_connections::document::Format;
use varyai_backend::services::agent_connections::native::model_string;
use crate::shared::projections;
use varyai_backend::services::agent_connections::{ read};

use crate::shared::{object_field, read_config_object};

const SELECTION_PATHS: &[&[&str]] = &[&["GEMINI_MODEL"], &["model", "name"]];

pub struct GeminiPlugin;

impl AgentPlugin for GeminiPlugin {
    fn id(&self) -> AgentId {
        AgentId::Gemini
    }

    fn integration(&self) -> Option<&dyn ClientIntegrationAdapter> {
        Some(self)
    }

    fn default_model(&self) -> Option<&dyn DefaultModelAdapter> {
        Some(self)
    }
}

impl ClientIntegrationAdapter for GeminiPlugin {
    fn kind(&self) -> IntegrationKind {
        IntegrationKind::LocalProxySwitch
    }

    fn project(&self, ctx: &mut ProjectionContext<'_>) -> Result<(), String> {
        projections::build(
            "gemini",
            ctx.catalog,
            ctx.base_url,
            ctx.token,
            ctx.selected,
            ctx.receipt,
            ctx.previous,
        )
    }
}

impl DefaultModelAdapter for GeminiPlugin {
    fn mode(&self) -> ModelControlMode {
        ModelControlMode::ConfigField
    }

    fn selection_paths(&self) -> &'static [&'static [&'static str]] {
        SELECTION_PATHS
    }

    fn observe_native_model(&self) -> Result<Option<String>, String> {
        let env = Format::Env.parse(read(&gemini_config::get_gemini_env_path())?.as_deref())?;
        if let Some(model) = model_string(env.get("GEMINI_MODEL"))? {
            return Ok(Some(model));
        }
        let path = gemini_config::get_gemini_settings_path();
        let value = read_config_object(&path, Format::Json)?;
        model_string(object_field(&value, &["model", "name"])?)
    }
}

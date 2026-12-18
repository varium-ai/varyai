//! Kimi Code vertical plugin (Pilot A).

pub mod trash;

use std::path::PathBuf;

use varyai_agent_spec::{AgentId, IntegrationKind, ModelControlMode};
use varyai_backend::agent_plugin::{
    AgentPlugin, ClientIntegrationAdapter, DefaultModelAdapter, ProjectionContext,
};
use varyai_backend::config::ConfigStatus;
use varyai_backend::services::agent_clients;
use varyai_backend::services::agent_connections::document::Format;
use varyai_backend::services::agent_connections::native::model_string;
use varyai_backend::services::agent_connections::{projections, FileEdit, FAILED};

use crate::shared::{
    agent_client_config_dir, agent_client_config_status, read_config_object, reasoning,
};

const SELECTION_PATHS: &[&[&str]] = &[&["default_model"]];

pub struct KimiPlugin;

impl AgentPlugin for KimiPlugin {
    fn id(&self) -> AgentId {
        AgentId::Kimi
    }

    fn integration(&self) -> Option<&dyn ClientIntegrationAdapter> {
        Some(self)
    }

    fn default_model(&self) -> Option<&dyn DefaultModelAdapter> {
        Some(self)
    }

    fn config_dir(&self) -> Result<PathBuf, String> {
        agent_client_config_dir("kimi")
    }

    fn config_status(&self) -> Result<ConfigStatus, String> {
        agent_client_config_status("kimi")
    }
}

impl ClientIntegrationAdapter for KimiPlugin {
    fn kind(&self) -> IntegrationKind {
        IntegrationKind::ConfigProjection
    }

    fn project(&self, ctx: &mut ProjectionContext<'_>) -> Result<(), String> {
        let path = agent_clients::config_path("kimi").map_err(|_| FAILED)?;
        let (projected, chosen) =
            projections::named_catalog(ctx.catalog, ctx.selected, &mut ctx.receipt.model_map);
        ctx.receipt.visible_models = Some(projected.iter().map(|model| model.id.clone()).collect());

        let file = FileEdit::prepare_format(path, Format::Toml, |value| {
            let source = toml::to_string(value).map_err(|_| FAILED)?;
            let mut doc = agent_clients::Document::parse("kimi", &source).map_err(|_| FAILED)?;
            let config = projections::client_config(&projected, ctx.base_url, ctx.token, &chosen);
            doc.apply("kimi", "shared-catalog", "Vary AI", &config)
                .map_err(|_| FAILED)?;
            *value = doc.value;
            for model in &projected {
                reasoning::kimi(&mut value["models"][model.id.clone()], model);
            }
            Ok(())
        })?;
        ctx.receipt.files.push(file);
        Ok(())
    }
}

impl DefaultModelAdapter for KimiPlugin {
    fn mode(&self) -> ModelControlMode {
        ModelControlMode::ConfigField
    }

    fn selection_paths(&self) -> &'static [&'static [&'static str]] {
        SELECTION_PATHS
    }

    fn observe_native_model(&self) -> Result<Option<String>, String> {
        let path = agent_clients::config_path("kimi").map_err(|_| FAILED)?;
        let value = read_config_object(&path, Format::Toml)?;
        model_string(value.get("default_model"))
    }
}

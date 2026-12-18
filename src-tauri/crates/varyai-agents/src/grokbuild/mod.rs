//! Grok Build vertical plugin (Wave 3A).

pub mod trash;

use std::path::PathBuf;

use serde_json::Value;
use varyai_agent_spec::{AgentId, IntegrationKind, ModelControlMode};
use varyai_backend::agent_plugin::{
    AgentPlugin, ClientIntegrationAdapter, DefaultModelAdapter, McpConfigAdapter,
    ProjectionContext,
};
use varyai_backend::app_config::MultiAppConfig;
use varyai_backend::config::ConfigStatus;
use varyai_backend::error::AppError;
use varyai_backend::grok_config;
use varyai_backend::mcp;
use varyai_backend::services::agent_connections::document::Format;
use varyai_backend::services::agent_connections::native::model_string;

use crate::shared::{config_status_for_file, object_field, projections, read_config_object};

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

    fn config_dir(&self) -> Result<PathBuf, String> {
        Ok(grok_config::get_grok_config_dir())
    }

    fn config_status(&self) -> Result<ConfigStatus, String> {
        Ok(config_status_for_file(
            &grok_config::get_grok_config_path(),
            &grok_config::get_grok_config_dir(),
        ))
    }

    fn mcp(&self) -> Option<&dyn McpConfigAdapter> {
        Some(self)
    }
}

impl McpConfigAdapter for GrokBuildPlugin {
    fn sync_single(&self, id: &str, server: &Value) -> Result<(), AppError> {
        mcp::sync_single_server_to_grokbuild(&MultiAppConfig::default(), id, server)
    }

    fn remove_server(&self, id: &str) -> Result<(), AppError> {
        mcp::remove_server_from_grokbuild(id)
    }

    fn import_into(&self, config: &mut MultiAppConfig) -> Result<usize, AppError> {
        mcp::import_from_grokbuild(config)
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

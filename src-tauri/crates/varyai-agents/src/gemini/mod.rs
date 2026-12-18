//! Gemini CLI vertical plugin (Wave 3A).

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
use varyai_backend::gemini_config;
use varyai_backend::mcp;
use varyai_backend::services::agent_connections::document::Format;
use varyai_backend::services::agent_connections::native::model_string;
use varyai_backend::services::agent_connections::read;

use crate::shared::{config_status_for_file, object_field, projections, read_config_object};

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

    fn config_dir(&self) -> Result<PathBuf, String> {
        Ok(gemini_config::get_gemini_dir())
    }

    fn config_status(&self) -> Result<ConfigStatus, String> {
        Ok(config_status_for_file(
            &gemini_config::get_gemini_env_path(),
            &gemini_config::get_gemini_dir(),
        ))
    }

    fn mcp(&self) -> Option<&dyn McpConfigAdapter> {
        Some(self)
    }
}

impl McpConfigAdapter for GeminiPlugin {
    fn sync_single(&self, id: &str, server: &Value) -> Result<(), AppError> {
        mcp::sync_single_server_to_gemini(&MultiAppConfig::default(), id, server)
    }

    fn remove_server(&self, id: &str) -> Result<(), AppError> {
        mcp::remove_server_from_gemini(id)
    }

    fn import_into(&self, config: &mut MultiAppConfig) -> Result<usize, AppError> {
        mcp::import_from_gemini(config)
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

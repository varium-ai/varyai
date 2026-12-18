//! OpenCode vertical plugin (Wave 3A).

use std::path::PathBuf;

use serde_json::{json, Value};
use varyai_agent_spec::{AgentId, IntegrationKind, ModelControlMode};
use varyai_backend::agent_plugin::{
    AgentPlugin, ClientIntegrationAdapter, DefaultModelAdapter, McpConfigAdapter, ProjectionContext,
};
use varyai_backend::app_config::MultiAppConfig;
use varyai_backend::config::ConfigStatus;
use varyai_backend::error::AppError;
use varyai_backend::mcp;
use varyai_backend::opencode_config;
use varyai_backend::services::agent_connections::document::Format;
use varyai_backend::services::agent_connections::native::model_string;
use varyai_backend::services::agent_connections::{opencode_model, projections, put, FileEdit};

use crate::shared::{config_status_for_file, read_config_object};

const SELECTION_PATHS: &[&[&str]] = &[&["model"]];

pub struct OpenCodePlugin;

impl AgentPlugin for OpenCodePlugin {
    fn id(&self) -> AgentId {
        AgentId::OpenCode
    }

    fn integration(&self) -> Option<&dyn ClientIntegrationAdapter> {
        Some(self)
    }

    fn default_model(&self) -> Option<&dyn DefaultModelAdapter> {
        Some(self)
    }

    fn config_dir(&self) -> Result<PathBuf, String> {
        Ok(opencode_config::get_opencode_dir())
    }

    fn config_status(&self) -> Result<ConfigStatus, String> {
        Ok(config_status_for_file(
            &opencode_config::get_opencode_config_path(),
            &opencode_config::get_opencode_dir(),
        ))
    }

    fn mcp(&self) -> Option<&dyn McpConfigAdapter> {
        Some(self)
    }
}

impl McpConfigAdapter for OpenCodePlugin {
    fn sync_single(&self, id: &str, server: &Value) -> Result<(), AppError> {
        mcp::sync_single_server_to_opencode(&MultiAppConfig::default(), id, server)
    }

    fn remove_server(&self, id: &str) -> Result<(), AppError> {
        mcp::remove_server_from_opencode(id)
    }

    fn import_into(&self, config: &mut MultiAppConfig) -> Result<usize, AppError> {
        mcp::import_from_opencode(config)
    }
}

impl ClientIntegrationAdapter for OpenCodePlugin {
    fn kind(&self) -> IntegrationKind {
        IntegrationKind::ConfigProjection
    }

    fn project(&self, ctx: &mut ProjectionContext<'_>) -> Result<(), String> {
        let (catalog, selected) =
            projections::named_catalog(ctx.catalog, ctx.selected, &mut ctx.receipt.model_map);
        let base = ctx.base_url.to_owned();
        let token = ctx.token.to_owned();
        ctx.receipt.files.push(FileEdit::prepare_format(
            opencode_config::get_opencode_projection_path(),
            Format::Jsonc,
            |value| {
                let models = catalog
                    .iter()
                    .map(|m| (m.id.clone(), opencode_model(m)))
                    .collect::<serde_json::Map<_, _>>();
                put(
                    value,
                    &["provider".into(), "varyai".into()],
                    Some(json!({
                        "npm": "@ai-sdk/openai-compatible",
                        "name": "Vary AI",
                        "options": {"baseURL": format!("{base}/v1"), "apiKey": token},
                        "models": models,
                    })),
                )?;
                put(
                    value,
                    &["model".into()],
                    Some(json!(format!("varyai/{selected}"))),
                )
            },
        )?);
        Ok(())
    }
}

impl DefaultModelAdapter for OpenCodePlugin {
    fn mode(&self) -> ModelControlMode {
        ModelControlMode::ConfigField
    }

    fn selection_paths(&self) -> &'static [&'static [&'static str]] {
        SELECTION_PATHS
    }

    fn observe_native_model(&self) -> Result<Option<String>, String> {
        let path = opencode_config::get_opencode_projection_path();
        let value = read_config_object(&path, Format::Jsonc)?;
        model_string(value.get("model"))
    }
}

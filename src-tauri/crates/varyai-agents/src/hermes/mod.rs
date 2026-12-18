//! Hermes vertical plugin (Wave 3A).

use std::path::PathBuf;

use serde_json::Value;
use varyai_agent_spec::{AgentId, IntegrationKind, ModelControlMode};
use varyai_backend::agent_plugin::{
    AgentPlugin, ClientIntegrationAdapter, DefaultModelAdapter, McpConfigAdapter,
    ProjectionContext, SecurityAuditSpec,
};
use varyai_backend::app_config::MultiAppConfig;
use varyai_backend::config::ConfigStatus;
use varyai_backend::error::AppError;
use varyai_backend::hermes_config;
use varyai_backend::mcp;
use varyai_backend::services::agent_connections::document::Format;
use varyai_backend::services::agent_connections::hermes;
use varyai_backend::services::agent_connections::native::model_string;

use crate::shared::{config_status_for_file, projections, read_config_object};

const SELECTION_PATHS: &[&[&str]] = &[&["model", "provider"], &["model", "default"]];
const PRIVATE_HEADERS: &[&str] = &["x-vary-hermes-session-id"];

pub struct HermesPlugin;

impl AgentPlugin for HermesPlugin {
    fn id(&self) -> AgentId {
        AgentId::Hermes
    }

    fn integration(&self) -> Option<&dyn ClientIntegrationAdapter> {
        Some(self)
    }

    fn default_model(&self) -> Option<&dyn DefaultModelAdapter> {
        Some(self)
    }

    fn security_audit(&self) -> SecurityAuditSpec {
        SecurityAuditSpec {
            session_label_prefix: Some("hermes_"),
            audit_session_prefix: Some("hermes_"),
            headerless_skew_ms: SecurityAuditSpec::DEFAULT_HEADERLESS_SKEW_MS,
            private_headers_to_strip: PRIVATE_HEADERS,
            ..SecurityAuditSpec::default_for(self.id())
        }
    }

    fn config_dir(&self) -> Result<PathBuf, String> {
        Ok(hermes_config::get_hermes_dir())
    }

    fn config_status(&self) -> Result<ConfigStatus, String> {
        Ok(config_status_for_file(
            &hermes_config::get_hermes_config_path(),
            &hermes_config::get_hermes_dir(),
        ))
    }

    fn mcp(&self) -> Option<&dyn McpConfigAdapter> {
        Some(self)
    }
}

impl McpConfigAdapter for HermesPlugin {
    fn sync_single(&self, id: &str, server: &Value) -> Result<(), AppError> {
        mcp::sync_single_server_to_hermes(&MultiAppConfig::default(), id, server)
    }

    fn remove_server(&self, id: &str) -> Result<(), AppError> {
        mcp::remove_server_from_hermes(id)
    }

    fn import_into(&self, config: &mut MultiAppConfig) -> Result<usize, AppError> {
        mcp::import_from_hermes(config)
    }
}

impl ClientIntegrationAdapter for HermesPlugin {
    fn kind(&self) -> IntegrationKind {
        IntegrationKind::ConfigProjection
    }

    fn project(&self, ctx: &mut ProjectionContext<'_>) -> Result<(), String> {
        projections::build(
            "hermes",
            ctx.catalog,
            ctx.base_url,
            ctx.token,
            ctx.selected,
            ctx.receipt,
            ctx.previous,
        )
    }
}

impl DefaultModelAdapter for HermesPlugin {
    fn mode(&self) -> ModelControlMode {
        ModelControlMode::ConfigField
    }

    fn selection_paths(&self) -> &'static [&'static [&'static str]] {
        SELECTION_PATHS
    }

    fn observe_native_model(&self) -> Result<Option<String>, String> {
        let path = hermes::selected_config()?;
        let value = read_config_object(&path, Format::Yaml)?;
        let model = value.get("model");
        model_string(if model.is_some_and(Value::is_object) {
            model.and_then(|m| m.get("default"))
        } else {
            model
        })
    }
}

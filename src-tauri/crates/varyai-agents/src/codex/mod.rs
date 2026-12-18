//! Codex (CLI + Desktop) vertical plugin (Wave 3C).

#[cfg(any(target_os = "macos", windows, test))]
pub mod app_server;
pub mod history_migration;
pub mod proxy_diagnostic;
pub mod trash;

use std::path::PathBuf;

use serde_json::Value;
use varyai_agent_spec::{AgentId, IntegrationKind, ModelControlMode};
use varyai_backend::agent_plugin::{
    AgentPlugin, ClientIntegrationAdapter, DefaultModelAdapter, McpConfigAdapter,
    ProjectionContext, SecurityAuditSpec,
};
use varyai_backend::app_config::MultiAppConfig;
use varyai_backend::codex_config;
use varyai_backend::config::ConfigStatus;
use varyai_backend::error::AppError;
use varyai_backend::mcp;
use varyai_backend::services::agent_connections::document::Format;
use varyai_backend::services::agent_connections::native::model_string;
use varyai_backend::services::agent_connections::FAILED;

use crate::shared::{object_field, read_config_object};

pub struct CodexPlugin;

impl AgentPlugin for CodexPlugin {
    fn id(&self) -> AgentId {
        AgentId::Codex
    }

    fn integration(&self) -> Option<&dyn ClientIntegrationAdapter> {
        Some(self)
    }

    fn default_model(&self) -> Option<&dyn DefaultModelAdapter> {
        Some(self)
    }

    fn security_audit(&self) -> SecurityAuditSpec {
        SecurityAuditSpec {
            session_label_prefix: Some("codex_"),
            headerless_skew_ms: SecurityAuditSpec::DEFAULT_HEADERLESS_SKEW_MS,
            private_headers_to_strip: &[],
            ..SecurityAuditSpec::default_for(self.id())
        }
    }

    fn config_dir(&self) -> Result<PathBuf, String> {
        Ok(codex_config::get_codex_config_dir())
    }

    fn config_status(&self) -> Result<ConfigStatus, String> {
        let auth_path = codex_config::get_codex_auth_path();
        let config_text = codex_config::read_codex_config_text().unwrap_or_default();
        let exists = auth_path.exists() || !config_text.trim().is_empty();
        let path = codex_config::get_codex_config_dir()
            .to_string_lossy()
            .into_owned();
        Ok(ConfigStatus { exists, path })
    }

    fn mcp(&self) -> Option<&dyn McpConfigAdapter> {
        Some(self)
    }
}

impl McpConfigAdapter for CodexPlugin {
    fn sync_single(&self, id: &str, server: &Value) -> Result<(), AppError> {
        mcp::sync_single_server_to_codex(&MultiAppConfig::default(), id, server)
    }

    fn remove_server(&self, id: &str) -> Result<(), AppError> {
        mcp::remove_server_from_codex(id)
    }

    fn import_into(&self, config: &mut MultiAppConfig) -> Result<usize, AppError> {
        mcp::import_from_codex(config)
    }
}

impl ClientIntegrationAdapter for CodexPlugin {
    fn kind(&self) -> IntegrationKind {
        IntegrationKind::ManagedBridge
    }

    fn project(&self, _ctx: &mut ProjectionContext<'_>) -> Result<(), String> {
        // Codex manages its native config & catalog via `intent_routing::client` and app-server.
        Err(FAILED.into())
    }
}

impl DefaultModelAdapter for CodexPlugin {
    fn mode(&self) -> ModelControlMode {
        ModelControlMode::BridgeCatalog
    }

    fn selection_paths(&self) -> &'static [&'static [&'static str]] {
        &[]
    }

    fn observe_native_model(&self) -> Result<Option<String>, String> {
        let path = codex_config::get_codex_config_path();
        let value = read_config_object(&path, Format::Toml)?;
        let name = model_string(value.get("profile"))?;
        let profile = name
            .as_deref()
            .map(|name| object_field(&value, &["profiles", name]))
            .transpose()?
            .flatten();
        model_string(profile.and_then(|profile| profile.get("model")))?
            .map_or_else(|| model_string(value.get("model")), |model| Ok(Some(model)))
    }
}

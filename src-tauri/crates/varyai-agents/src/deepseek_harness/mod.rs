//! DeepSeek Harness vertical plugin (Wave 3A).

pub mod trash;

use std::path::PathBuf;

use varyai_agent_spec::{AgentId, IntegrationKind, ModelControlMode};
use varyai_backend::agent_plugin::{
    AgentPlugin, ClientIntegrationAdapter, DefaultModelAdapter, ProjectionContext,
};
use varyai_backend::config::ConfigStatus;
use varyai_backend::services::agent_connections::document::Format;
use varyai_backend::services::agent_connections::native::model_string;
use varyai_backend::services::agent_connections::FAILED;
use varyai_backend::services::{agent_clients, deepseek_harness};

use crate::shared::{
    agent_client_config_dir, agent_client_config_status, projections, read_config_object,
};

const SELECTION_PATHS: &[&[&str]] = &[&["selection"]];

pub struct DeepSeekHarnessPlugin;

impl AgentPlugin for DeepSeekHarnessPlugin {
    fn id(&self) -> AgentId {
        AgentId::DeepSeekHarness
    }

    fn integration(&self) -> Option<&dyn ClientIntegrationAdapter> {
        Some(self)
    }

    fn default_model(&self) -> Option<&dyn DefaultModelAdapter> {
        Some(self)
    }

    fn config_dir(&self) -> Result<PathBuf, String> {
        agent_client_config_dir("deepseek-harness")
    }

    fn config_status(&self) -> Result<ConfigStatus, String> {
        agent_client_config_status("deepseek-harness")
    }
}

impl ClientIntegrationAdapter for DeepSeekHarnessPlugin {
    fn kind(&self) -> IntegrationKind {
        IntegrationKind::ConfigProjection
    }

    fn project(&self, ctx: &mut ProjectionContext<'_>) -> Result<(), String> {
        projections::build(
            "deepseek-harness",
            ctx.catalog,
            ctx.base_url,
            ctx.token,
            ctx.selected,
            ctx.receipt,
            ctx.previous,
        )
    }
}

impl DefaultModelAdapter for DeepSeekHarnessPlugin {
    fn mode(&self) -> ModelControlMode {
        ModelControlMode::ConfigField
    }

    fn selection_paths(&self) -> &'static [&'static [&'static str]] {
        SELECTION_PATHS
    }

    fn observe_native_model(&self) -> Result<Option<String>, String> {
        let path = agent_clients::config_path("deepseek-harness").map_err(|_| FAILED)?;
        let value = read_config_object(&path, Format::Cordis)?;
        model_string(deepseek_harness::selection(&value).get("model"))
    }
}

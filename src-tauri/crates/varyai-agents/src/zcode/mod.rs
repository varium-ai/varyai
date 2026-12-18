//! ZCode vertical plugin (Wave 3A).

use std::path::PathBuf;

use varyai_agent_spec::{AgentId, IntegrationKind, ModelControlMode};
use varyai_backend::agent_plugin::{
    AgentPlugin, ClientIntegrationAdapter, DefaultModelAdapter, ProjectionContext,
};
use varyai_backend::config::ConfigStatus;
use varyai_backend::services::agent_clients;
use varyai_backend::services::agent_connections::document::Format;
use varyai_backend::services::agent_connections::native::model_string;
use varyai_backend::services::agent_connections::FAILED;

use crate::shared::{
    agent_client_config_dir, agent_client_config_status, object_field, projections,
    read_config_object,
};

const SELECTION_PATHS: &[&[&str]] = &[&["config", "defaultModelSelection"]];

pub struct ZCodePlugin;

impl AgentPlugin for ZCodePlugin {
    fn id(&self) -> AgentId {
        AgentId::ZCode
    }

    fn integration(&self) -> Option<&dyn ClientIntegrationAdapter> {
        Some(self)
    }

    fn default_model(&self) -> Option<&dyn DefaultModelAdapter> {
        Some(self)
    }

    fn config_dir(&self) -> Result<PathBuf, String> {
        agent_client_config_dir("zcode")
    }

    fn config_status(&self) -> Result<ConfigStatus, String> {
        agent_client_config_status("zcode")
    }
}

impl ClientIntegrationAdapter for ZCodePlugin {
    fn kind(&self) -> IntegrationKind {
        IntegrationKind::ConfigProjection
    }

    fn project(&self, ctx: &mut ProjectionContext<'_>) -> Result<(), String> {
        projections::build(
            "zcode",
            ctx.catalog,
            ctx.base_url,
            ctx.token,
            ctx.selected,
            ctx.receipt,
            ctx.previous,
        )
    }
}

impl DefaultModelAdapter for ZCodePlugin {
    fn mode(&self) -> ModelControlMode {
        ModelControlMode::ConfigField
    }

    fn selection_paths(&self) -> &'static [&'static [&'static str]] {
        SELECTION_PATHS
    }

    fn observe_native_model(&self) -> Result<Option<String>, String> {
        let path = agent_clients::config_path("zcode").map_err(|_| FAILED)?;
        let value = read_config_object(&path, Format::Json)?;
        model_string(object_field(
            &value,
            &["config", "defaultModelSelection", "modelId"],
        )?)
    }
}

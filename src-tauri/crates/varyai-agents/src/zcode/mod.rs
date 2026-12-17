//! ZCode vertical plugin (Wave 3A).

use varyai_agent_spec::{AgentId, IntegrationKind, ModelControlMode};
use varyai_backend::agent_plugin::{
    AgentPlugin, ClientIntegrationAdapter, DefaultModelAdapter, ProjectionContext,
};
use varyai_backend::services::agent_clients;
use varyai_backend::services::agent_connections::document::Format;
use varyai_backend::services::agent_connections::native::model_string;
use crate::shared::projections;
use varyai_backend::services::agent_connections::{ FAILED};

use crate::shared::{object_field, read_config_object};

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

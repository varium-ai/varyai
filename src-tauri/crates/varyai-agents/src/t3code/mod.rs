//! T3 Code vertical plugin (Wave 3A).

use varyai_agent_spec::{AgentId, IntegrationKind, ModelControlMode};
use varyai_backend::agent_plugin::{
    AgentPlugin, ClientIntegrationAdapter, DefaultModelAdapter, ProjectionContext,
};
use varyai_backend::services::agent_connections::document::Format;
use varyai_backend::services::agent_connections::native::model_string;
use varyai_backend::services::agent_connections::t3code;
use varyai_backend::services::intent_routing::client::menu_catalog;

use crate::shared::read_config_object;

const SELECTION_PATHS: &[&[&str]] = &[
    &["model"],
    &["defaultModelSelection", "instanceId"],
    &["defaultModelSelection", "model"],
];

pub struct T3CodePlugin;

impl AgentPlugin for T3CodePlugin {
    fn id(&self) -> AgentId {
        AgentId::T3Code
    }

    fn integration(&self) -> Option<&dyn ClientIntegrationAdapter> {
        Some(self)
    }

    fn default_model(&self) -> Option<&dyn DefaultModelAdapter> {
        Some(self)
    }
}

impl ClientIntegrationAdapter for T3CodePlugin {
    fn kind(&self) -> IntegrationKind {
        IntegrationKind::ConfigProjection
    }

    fn project(&self, ctx: &mut ProjectionContext<'_>) -> Result<(), String> {
        let catalog = menu_catalog(ctx.menu, "")?;
        t3code::project(&t3code::settings_path(), &catalog, ctx.base_url, ctx.receipt)
    }
}

impl DefaultModelAdapter for T3CodePlugin {
    fn mode(&self) -> ModelControlMode {
        ModelControlMode::ConfigField
    }

    fn selection_paths(&self) -> &'static [&'static [&'static str]] {
        SELECTION_PATHS
    }

    fn observe_native_model(&self) -> Result<Option<String>, String> {
        let path = t3code::settings_path();
        let value = read_config_object(&path, Format::Json)?;
        model_string(value.pointer("/defaultModelSelection/model"))
    }
}

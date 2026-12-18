//! BosAgent vertical plugin (Pilot A).

pub mod projection;

use std::path::PathBuf;

use varyai_agent_spec::{AgentId, IntegrationKind, ModelControlMode};
use varyai_backend::agent_plugin::{
    AgentPlugin, ClientIntegrationAdapter, DefaultModelAdapter, ProjectionContext,
};
use varyai_backend::config::ConfigStatus;
use varyai_backend::services::agent_connections::bosagent;
use varyai_backend::services::agent_connections::document::Format;
use varyai_backend::services::agent_connections::native::model_string;

use crate::shared::read_config_object;

pub struct BosAgentPlugin;

impl AgentPlugin for BosAgentPlugin {
    fn id(&self) -> AgentId {
        AgentId::BosAgent
    }

    fn integration(&self) -> Option<&dyn ClientIntegrationAdapter> {
        Some(self)
    }

    fn default_model(&self) -> Option<&dyn DefaultModelAdapter> {
        Some(self)
    }

    fn config_dir(&self) -> Result<PathBuf, String> {
        bosagent::root()
    }

    fn config_status(&self) -> Result<ConfigStatus, String> {
        let path = bosagent::root()?;
        Ok(ConfigStatus {
            exists: path.join("host/desktop.json").is_file(),
            path: path.to_string_lossy().into_owned(),
        })
    }
}

impl ClientIntegrationAdapter for BosAgentPlugin {
    fn kind(&self) -> IntegrationKind {
        IntegrationKind::ConfigProjection
    }

    fn project(&self, ctx: &mut ProjectionContext<'_>) -> Result<(), String> {
        let root = bosagent::root()?;
        projection::project(&root, ctx.catalog, ctx.base_url, ctx.receipt, ctx.previous)
    }
}

impl DefaultModelAdapter for BosAgentPlugin {
    fn mode(&self) -> ModelControlMode {
        ModelControlMode::ConfigField
    }

    fn selection_paths(&self) -> &'static [&'static [&'static str]] {
        &[]
    }

    fn observe_native_model(&self) -> Result<Option<String>, String> {
        let path = bosagent::desktop_path(&bosagent::root()?);
        let value = read_config_object(&path, Format::BosAgentDesktop)?;
        model_string(bosagent::starting_model(&value))
    }
}

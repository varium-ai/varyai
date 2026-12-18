//! Qoder CN vertical plugin (Wave 3B: ConfigProjection + DesktopHelper).

pub mod trash;

use std::path::PathBuf;

use varyai_agent_spec::{AgentId, IntegrationKind, ModelControlMode};
use varyai_backend::agent_plugin::{
    AgentPlugin, ClientIntegrationAdapter, DefaultModelAdapter, DesktopHelperSpec,
    ProjectionContext,
};
use varyai_backend::config::ConfigStatus;
use varyai_backend::qoder_config;
use varyai_backend::services::agent_connections::FAILED;

use crate::shared::{config_status_for_file, projections};

const QODER_MODEL_CONTROL_REVISION: u32 = 2;
const SELECTION_PATHS: &[&[&str]] = &[&["providers", "varyai", "model"]];

pub struct QoderPlugin;

impl AgentPlugin for QoderPlugin {
    fn id(&self) -> AgentId {
        AgentId::Qoder
    }

    fn integration(&self) -> Option<&dyn ClientIntegrationAdapter> {
        Some(self)
    }

    fn default_model(&self) -> Option<&dyn DefaultModelAdapter> {
        Some(self)
    }

    fn config_dir(&self) -> Result<PathBuf, String> {
        Ok(qoder_config::directory())
    }

    fn config_status(&self) -> Result<ConfigStatus, String> {
        Ok(config_status_for_file(
            &qoder_config::path(),
            &qoder_config::directory(),
        ))
    }
}

impl ClientIntegrationAdapter for QoderPlugin {
    fn kind(&self) -> IntegrationKind {
        IntegrationKind::ConfigProjection
    }

    fn project(&self, ctx: &mut ProjectionContext<'_>) -> Result<(), String> {
        projections::build(
            "qoder",
            ctx.catalog,
            ctx.base_url,
            ctx.token,
            ctx.selected,
            ctx.receipt,
            ctx.previous,
        )
    }
}

impl DefaultModelAdapter for QoderPlugin {
    fn mode(&self) -> ModelControlMode {
        ModelControlMode::DesktopHelper
    }

    fn selection_paths(&self) -> &'static [&'static [&'static str]] {
        SELECTION_PATHS
    }

    fn observe_native_model(&self) -> Result<Option<String>, String> {
        Err(FAILED.into())
    }

    fn desktop_helper(&self) -> Option<DesktopHelperSpec> {
        Some(DesktopHelperSpec {
            adapter_revision: QODER_MODEL_CONTROL_REVISION,
            profile_root: None,
        })
    }
}

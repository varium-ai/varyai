//! Legacy read-only `glm` plugin identity retained for historical DB/usage compatibility.

use std::path::PathBuf;

use varyai_agent_spec::AgentId;
use varyai_backend::agent_plugin::AgentPlugin;
use varyai_backend::config::ConfigStatus;

use crate::shared::{agent_client_config_dir, agent_client_config_status};

pub struct GlmPlugin;

impl AgentPlugin for GlmPlugin {
    fn id(&self) -> AgentId {
        AgentId::Glm
    }

    fn config_dir(&self) -> Result<PathBuf, String> {
        agent_client_config_dir("glm")
    }

    fn config_status(&self) -> Result<ConfigStatus, String> {
        agent_client_config_status("glm")
    }
}

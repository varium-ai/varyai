//! Legacy read-only `glm` plugin identity retained for historical DB/usage compatibility.

use varyai_agent_spec::AgentId;
use varyai_backend::agent_plugin::AgentPlugin;

pub struct GlmPlugin;

impl AgentPlugin for GlmPlugin {
    fn id(&self) -> AgentId {
        AgentId::Glm
    }
}

//! External oh-my-pi (`omp`) history-only plugin identity.

pub mod trash;

use varyai_agent_spec::AgentId;
use varyai_backend::agent_plugin::AgentPlugin;

pub struct OmpPlugin;

impl AgentPlugin for OmpPlugin {
    fn id(&self) -> AgentId {
        AgentId::Omp
    }
}

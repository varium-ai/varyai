//! Doubao Work vertical plugin (Wave 3B: AuditOnly integration).

use std::path::PathBuf;

use varyai_agent_spec::{AgentId, IntegrationKind};
use varyai_backend::agent_plugin::{
    AgentPlugin, ClientIntegrationAdapter, ProjectionContext, SecurityAuditSpec,
};
use varyai_backend::config::ConfigStatus;
use varyai_backend::services::agent_connections::FAILED;

use crate::shared::home_subpath_status;

pub struct DoubaoWorkPlugin;

impl AgentPlugin for DoubaoWorkPlugin {
    fn id(&self) -> AgentId {
        AgentId::DoubaoWork
    }

    fn integration(&self) -> Option<&dyn ClientIntegrationAdapter> {
        Some(self)
    }

    fn security_audit(&self) -> SecurityAuditSpec {
        SecurityAuditSpec {
            session_label_prefix: Some("doubaowork_"),
            audit_session_prefix: Some("doubaowork_"),
            headerless_skew_ms: SecurityAuditSpec::DEFAULT_HEADERLESS_SKEW_MS,
            private_headers_to_strip: &[],
            ..SecurityAuditSpec::default_for(self.id())
        }
    }

    fn config_dir(&self) -> Result<PathBuf, String> {
        Err("Doubao Work has no managed configuration file".into())
    }

    fn config_status(&self) -> Result<ConfigStatus, String> {
        Ok(home_subpath_status(
            "Library/Application Support/DoubaoWork",
        ))
    }
}

impl ClientIntegrationAdapter for DoubaoWorkPlugin {
    fn kind(&self) -> IntegrationKind {
        IntegrationKind::AuditOnly
    }

    fn project(&self, _ctx: &mut ProjectionContext<'_>) -> Result<(), String> {
        // Doubao Work is audit-only and does not project a model catalog.
        Err(FAILED.into())
    }
}

//! TRAE Family plugin (Pilot C: China & International managed bridge editions).

use std::path::PathBuf;

use varyai_agent_spec::{AgentId, IntegrationKind, ModelControlMode};
use varyai_backend::agent_plugin::{
    AgentPlugin, ClientIntegrationAdapter, DefaultModelAdapter, ProjectionContext,
    SecurityAuditSpec,
};
use varyai_backend::config::{self, ConfigStatus};
use varyai_backend::services::agent_connections::{Manager, Status, FAILED};
use varyai_backend::services::trae_bridge::shared::Edition;

use crate::shared::home_subpath_status;

/// Parameterized family plugin shared by `trae` (CN) and `trae-intl` (International).
pub struct TraeFamilyPlugin {
    edition: Edition,
}

impl TraeFamilyPlugin {
    pub const fn new(edition: Edition) -> Self {
        Self { edition }
    }
}

impl AgentPlugin for TraeFamilyPlugin {
    fn id(&self) -> AgentId {
        match self.edition {
            Edition::China => AgentId::Trae,
            Edition::International => AgentId::TraeIntl,
        }
    }

    fn integration(&self) -> Option<&dyn ClientIntegrationAdapter> {
        Some(self)
    }

    fn default_model(&self) -> Option<&dyn DefaultModelAdapter> {
        Some(self)
    }

    fn security_audit(&self) -> SecurityAuditSpec {
        SecurityAuditSpec {
            session_label_prefix: Some(match self.edition {
                Edition::China => "trae_cn_",
                Edition::International => "trae_",
            }),
            headerless_skew_ms: SecurityAuditSpec::DEFAULT_HEADERLESS_SKEW_MS,
            private_headers_to_strip: &[],
            ..SecurityAuditSpec::default_for(self.id())
        }
    }

    fn config_dir(&self) -> Result<PathBuf, String> {
        Ok(config::get_home_dir().join(match self.edition {
            Edition::China => ".trae-cn",
            Edition::International => ".trae",
        }))
    }

    fn config_status(&self) -> Result<ConfigStatus, String> {
        Ok(match self.edition {
            Edition::China => home_subpath_status(".trae-cn"),
            Edition::International => home_subpath_status(".trae"),
        })
    }
}

impl ClientIntegrationAdapter for TraeFamilyPlugin {
    fn kind(&self) -> IntegrationKind {
        IntegrationKind::ManagedBridge
    }

    fn project(&self, _ctx: &mut ProjectionContext<'_>) -> Result<(), String> {
        // TRAE uses its durable outbox bridge rather than receipt file projection.
        Err(FAILED.into())
    }

    fn status(&self, manager: &Manager, _app: &str) -> Result<Status, String> {
        manager.bridge_for(self.edition).bridge_status()
    }
}

impl DefaultModelAdapter for TraeFamilyPlugin {
    fn mode(&self) -> ModelControlMode {
        ModelControlMode::BridgeCatalog
    }

    fn selection_paths(&self) -> &'static [&'static [&'static str]] {
        &[]
    }

    fn observe_native_model(&self) -> Result<Option<String>, String> {
        Err(FAILED.into())
    }
}

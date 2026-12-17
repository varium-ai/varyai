//! Hermes vertical plugin (Wave 3A).

use serde_json::Value;
use varyai_agent_spec::{AgentId, IntegrationKind, ModelControlMode};
use varyai_backend::agent_plugin::{
    AgentPlugin, ClientIntegrationAdapter, DefaultModelAdapter, ProjectionContext,
    SecurityAuditSpec,
};
use varyai_backend::services::agent_connections::document::Format;
use varyai_backend::services::agent_connections::native::model_string;
use varyai_backend::services::agent_connections::hermes;
use crate::shared::projections;

use crate::shared::read_config_object;

const SELECTION_PATHS: &[&[&str]] = &[&["model", "provider"], &["model", "default"]];
const PRIVATE_HEADERS: &[&str] = &["x-vary-hermes-session-id"];

pub struct HermesPlugin;

impl AgentPlugin for HermesPlugin {
    fn id(&self) -> AgentId {
        AgentId::Hermes
    }

    fn integration(&self) -> Option<&dyn ClientIntegrationAdapter> {
        Some(self)
    }

    fn default_model(&self) -> Option<&dyn DefaultModelAdapter> {
        Some(self)
    }

    fn security_audit(&self) -> SecurityAuditSpec {
        SecurityAuditSpec {
            session_label_prefix: Some("hermes_"),
            audit_session_prefix: Some("hermes_"),
            headerless_skew_ms: SecurityAuditSpec::DEFAULT_HEADERLESS_SKEW_MS,
            private_headers_to_strip: PRIVATE_HEADERS,
            ..SecurityAuditSpec::default_for(self.id())
        }
    }
}

impl ClientIntegrationAdapter for HermesPlugin {
    fn kind(&self) -> IntegrationKind {
        IntegrationKind::ConfigProjection
    }

    fn project(&self, ctx: &mut ProjectionContext<'_>) -> Result<(), String> {
        projections::build(
            "hermes",
            ctx.catalog,
            ctx.base_url,
            ctx.token,
            ctx.selected,
            ctx.receipt,
            ctx.previous,
        )
    }
}

impl DefaultModelAdapter for HermesPlugin {
    fn mode(&self) -> ModelControlMode {
        ModelControlMode::ConfigField
    }

    fn selection_paths(&self) -> &'static [&'static [&'static str]] {
        SELECTION_PATHS
    }

    fn observe_native_model(&self) -> Result<Option<String>, String> {
        let path = hermes::selected_config()?;
        let value = read_config_object(&path, Format::Yaml)?;
        let model = value.get("model");
        model_string(if model.is_some_and(Value::is_object) {
            model.and_then(|m| m.get("default"))
        } else {
            model
        })
    }
}

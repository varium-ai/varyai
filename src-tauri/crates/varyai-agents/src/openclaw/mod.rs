//! OpenClaw vertical plugin (Wave 3A).

use serde_json::Value;
use varyai_agent_spec::{AgentId, IntegrationKind, ModelControlMode};
use varyai_backend::agent_plugin::{
    AgentPlugin, ClientIntegrationAdapter, DefaultModelAdapter, ProjectionContext,
    SecurityAuditSpec,
};
use varyai_backend::openclaw_config;
use varyai_backend::services::agent_connections::document::Format;
use varyai_backend::services::agent_connections::native::model_string;
use varyai_backend::services::agent_connections::projections;

use crate::shared::{object_field, read_config_object};

const SELECTION_PATHS: &[&[&str]] = &[
    &["agents", "defaults", "model"],
    &["agents", "defaults", "model", "primary"],
];

// OpenClaw can persist a user turn several seconds before sending the request.
const OPENCLAW_REQUEST_DELAY_MS: i64 = 10_000;

pub struct OpenClawPlugin;

impl AgentPlugin for OpenClawPlugin {
    fn id(&self) -> AgentId {
        AgentId::OpenClaw
    }

    fn integration(&self) -> Option<&dyn ClientIntegrationAdapter> {
        Some(self)
    }

    fn default_model(&self) -> Option<&dyn DefaultModelAdapter> {
        Some(self)
    }

    fn security_audit(&self) -> SecurityAuditSpec {
        SecurityAuditSpec {
            session_label_prefix: None,
            audit_session_prefix: None,
            headerless_skew_ms: OPENCLAW_REQUEST_DELAY_MS,
            private_headers_to_strip: &[],
            ..SecurityAuditSpec::default_for(self.id())
        }
    }
}

impl ClientIntegrationAdapter for OpenClawPlugin {
    fn kind(&self) -> IntegrationKind {
        IntegrationKind::ConfigProjection
    }

    fn project(&self, ctx: &mut ProjectionContext<'_>) -> Result<(), String> {
        projections::build(
            "openclaw",
            ctx.catalog,
            ctx.base_url,
            ctx.token,
            ctx.selected,
            ctx.receipt,
            ctx.previous,
        )
    }
}

impl DefaultModelAdapter for OpenClawPlugin {
    fn mode(&self) -> ModelControlMode {
        ModelControlMode::ConfigField
    }

    fn selection_paths(&self) -> &'static [&'static [&'static str]] {
        SELECTION_PATHS
    }

    fn observe_native_model(&self) -> Result<Option<String>, String> {
        let path = openclaw_config::get_openclaw_config_path();
        let value = read_config_object(&path, Format::Json5)?;
        let model = object_field(&value, &["agents", "defaults", "model"])?;
        model_string(if model.is_some_and(Value::is_object) {
            model.and_then(|m| m.get("primary"))
        } else {
            model
        })
    }
}

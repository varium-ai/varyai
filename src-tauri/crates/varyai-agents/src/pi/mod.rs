//! Pi vertical plugin (Wave 3A).

pub mod trash;

use std::path::PathBuf;

use serde_json::{json, Value};
use varyai_agent_spec::{AgentId, IntegrationKind, ModelControlMode};
use varyai_backend::agent_plugin::{
    AgentPlugin, ClientIntegrationAdapter, DefaultModelAdapter, ProjectionContext,
    SecurityAuditSpec,
};
use varyai_backend::config::ConfigStatus;
use varyai_backend::pi_config;
use varyai_backend::services::agent_connections::document::Format;
use varyai_backend::services::agent_connections::native::model_string;
use varyai_backend::services::agent_connections::{
    model_wire, pi_model, projections, put, FileEdit, FAILED,
};

use crate::shared::{config_status_for_file, read_config_object};

const SELECTION_PATHS: &[&[&str]] = &[&["defaultProvider"], &["defaultModel"]];
const PRIVATE_HEADERS: &[&str] = &["x-vary-pi-session-id"];

pub struct PiPlugin;

impl AgentPlugin for PiPlugin {
    fn id(&self) -> AgentId {
        AgentId::Pi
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
            headerless_skew_ms: SecurityAuditSpec::DEFAULT_HEADERLESS_SKEW_MS,
            private_headers_to_strip: PRIVATE_HEADERS,
            ..SecurityAuditSpec::default_for(self.id())
        }
    }

    fn config_dir(&self) -> Result<PathBuf, String> {
        pi_config::get_pi_agent_dir().map_err(|e| e.to_string())
    }

    fn config_status(&self) -> Result<ConfigStatus, String> {
        let config_path = pi_config::get_pi_models_path().map_err(|e| e.to_string())?;
        let dir = pi_config::get_pi_agent_dir().map_err(|e| e.to_string())?;
        Ok(config_status_for_file(&config_path, &dir))
    }
}

impl ClientIntegrationAdapter for PiPlugin {
    fn kind(&self) -> IntegrationKind {
        IntegrationKind::ConfigProjection
    }

    fn project(&self, ctx: &mut ProjectionContext<'_>) -> Result<(), String> {
        let (catalog, selected) =
            projections::pi_catalog(ctx.catalog, ctx.selected, &mut ctx.receipt.model_map);
        ctx.receipt.visible_models = Some(catalog.iter().map(|model| model.id.clone()).collect());
        let base = ctx.base_url.to_owned();
        let token = ctx.token.to_owned();

        ctx.receipt.files.push(FileEdit::prepare(
            pi_config::get_pi_models_path().map_err(|_| FAILED)?,
            |value| {
                let models = catalog
                    .iter()
                    .map(|model| {
                        let mut row = pi_model(model);
                        if model.api == "anthropic-messages" {
                            row["baseUrl"] = json!(base);
                        }
                        row
                    })
                    .collect::<Vec<_>>();
                put(
                    value,
                    &["providers".into(), "varyai".into()],
                    Some(json!({
                        "baseUrl": format!("{base}/v1"),
                        "apiKey": token,
                        "api": "openai-completions",
                        "models": models,
                    })),
                )
            },
        )?);

        ctx.receipt.files.push(FileEdit::prepare(
            pi_config::get_pi_settings_path().map_err(|_| FAILED)?,
            |value| {
                put(value, &["defaultProvider".into()], Some(json!("varyai")))?;
                put(value, &["defaultModel".into()], Some(json!(selected)))?;
                if let Some(scope) = value.get_mut("enabledModels").and_then(Value::as_array_mut) {
                    for entry in scope.iter_mut() {
                        if let Some(alias) =
                            entry.as_str().and_then(|id| id.strip_prefix("varyai/"))
                        {
                            let internal = ctx
                                .receipt
                                .model_map
                                .get(alias)
                                .map_or(alias, String::as_str);
                            let name = model_wire(
                                &ctx.receipt.model_map,
                                ctx.receipt.visible_models.as_deref(),
                                internal,
                            );
                            if name != alias {
                                *entry = json!(format!("varyai/{name}"));
                            }
                        }
                    }
                    if !scope.is_empty() {
                        let reference = json!(format!("varyai/{selected}"));
                        if !scope.contains(&reference) {
                            scope.push(reference);
                        }
                    }
                }
                Ok(())
            },
        )?);
        Ok(())
    }
}

impl DefaultModelAdapter for PiPlugin {
    fn mode(&self) -> ModelControlMode {
        ModelControlMode::ConfigField
    }

    fn selection_paths(&self) -> &'static [&'static [&'static str]] {
        SELECTION_PATHS
    }

    fn observe_native_model(&self) -> Result<Option<String>, String> {
        let path = pi_config::get_pi_settings_path().map_err(|_| FAILED)?;
        let value = read_config_object(&path, Format::Json5)?;
        model_string(value.get("defaultModel"))
    }
}

//! Claude Code (CLI) vertical plugin (Wave 3C).

use serde_json::{json, Value};
use varyai_agent_spec::{AgentId, IntegrationKind, ModelControlMode};
use varyai_backend::agent_plugin::{
    AgentPlugin, ClientIntegrationAdapter, DefaultModelAdapter, ProjectionContext,
};
use varyai_backend::config;
use varyai_backend::services::agent_connections::document::Format;
use varyai_backend::services::agent_connections::native::model_string;
use varyai_backend::services::agent_connections::{
    claude_policy, project_claude_window, projections, put, reasoning, working_window, FileEdit,
    EMPTY, FAILED,
};

use crate::shared::{object_field, read_config_object};

const SELECTION_PATHS: &[&[&str]] = &[&["env", "ANTHROPIC_MODEL"], &["model"]];

pub struct ClaudePlugin;

impl AgentPlugin for ClaudePlugin {
    fn id(&self) -> AgentId {
        AgentId::Claude
    }

    fn integration(&self) -> Option<&dyn ClientIntegrationAdapter> {
        Some(self)
    }

    fn default_model(&self) -> Option<&dyn DefaultModelAdapter> {
        Some(self)
    }
}

impl ClientIntegrationAdapter for ClaudePlugin {
    fn kind(&self) -> IntegrationKind {
        IntegrationKind::LocalProxySwitch
    }

    fn project(&self, ctx: &mut ProjectionContext<'_>) -> Result<(), String> {
        claude_policy::check()?;
        let (catalog, selected) =
            projections::named_catalog(ctx.catalog, ctx.selected, &mut ctx.receipt.model_map);
        let selected_label = catalog
            .iter()
            .find(|model| model.id == selected)
            .map(|model| model.name.as_str())
            .ok_or(EMPTY)?;
        let path = config::get_claude_settings_path();
        let previous_settings = ctx
            .previous
            .filter(|old| !old.suspended)
            .and_then(|old| old.files.iter().find(|file| file.path() == path.as_path()));
        let base = ctx.base_url;
        let token = ctx.token;
        let previous = ctx.previous;

        ctx.receipt.files.push(FileEdit::prepare(path, |value| {
            for key in [
                "ANTHROPIC_BASE_URL",
                "ANTHROPIC_AUTH_TOKEN",
                "ANTHROPIC_DEFAULT_SONNET_MODEL",
                "ANTHROPIC_DEFAULT_OPUS_MODEL",
                "ANTHROPIC_DEFAULT_HAIKU_MODEL",
            ] {
                let next = if key == "ANTHROPIC_BASE_URL" {
                    base
                } else if key == "ANTHROPIC_AUTH_TOKEN" {
                    token
                } else {
                    &selected
                };
                put(value, &["env".into(), key.into()], Some(json!(next)))?;
            }
            for role in ["SONNET", "OPUS", "HAIKU"] {
                put(
                    value,
                    &["env".into(), format!("ANTHROPIC_DEFAULT_{role}_MODEL_NAME")],
                    Some(json!(selected_label)),
                )?;
            }
            for &key in claude_policy::CLOUD_SWITCHES {
                put(value, &["env".into(), key.into()], Some(json!("0")))?;
            }
            put(value, &["env".into(), "ANTHROPIC_MODEL".into()], None)?;
            put(value, &["model".into()], Some(json!(selected)))?;
            let mut options = value
                .pointer("/modelPicker/options")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            options.retain(|row| {
                !row["model"].as_str().is_some_and(|id| {
                    id.starts_with("vary-provider/")
                        || id.starts_with("vary-auto/")
                        || previous.is_some_and(|old| old.model_map.contains_key(id))
                })
            });
            options.extend(catalog.iter().map(|model| {
                json!({"model": model.id, "label": model.name, "description": "via VaryAI"})
            }));
            put(
                value,
                &["modelPicker".into(), "options".into()],
                Some(json!(options)),
            )?;
            put(
                value,
                &["modelPicker".into(), "replaceBuiltInOptions".into()],
                Some(json!(true)),
            )?;
            if let Some(available) = value.get_mut("availableModels") {
                let available = available.as_array_mut().ok_or(FAILED)?;
                available.retain(|id| {
                    !id.as_str()
                        .is_some_and(|id| previous.is_some_and(|old| old.model_map.contains_key(id)))
                });
                for model in &catalog {
                    let id = json!(model.id);
                    if !available.contains(&id) {
                        available.push(id);
                    }
                }
            }
            let context = catalog
                .iter()
                .find(|m| m.id == selected)
                .and_then(working_window);
            project_claude_window(value, context, previous_settings)?;
            let capabilities = reasoning::claude_capabilities(&catalog);
            put(
                value,
                &["env".into(), "CLAUDE_CODE_MODEL_CAPABILITIES".into()],
                (!capabilities.is_empty()).then(|| json!(capabilities)),
            )?;
            put(value, &["env".into(), "ANTHROPIC_API_KEY".into()], None)
        })?);
        Ok(())
    }
}

impl DefaultModelAdapter for ClaudePlugin {
    fn mode(&self) -> ModelControlMode {
        ModelControlMode::ConfigField
    }

    fn selection_paths(&self) -> &'static [&'static [&'static str]] {
        SELECTION_PATHS
    }

    fn observe_native_model(&self) -> Result<Option<String>, String> {
        let path = config::get_claude_settings_path();
        let value = read_config_object(&path, Format::Json)?;
        model_string(object_field(&value, &["env", "ANTHROPIC_MODEL"])?)?
            .map_or_else(|| model_string(value.get("model")), |model| Ok(Some(model)))
    }
}

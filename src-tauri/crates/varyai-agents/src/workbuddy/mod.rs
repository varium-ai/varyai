//! WorkBuddy Family plugin (Pilot B: China & AI editions + DesktopHelper).

use std::path::PathBuf;

use serde_json::{json, Value};
use varyai_agent_spec::{AgentId, IntegrationKind, ModelControlMode};
use varyai_backend::agent_plugin::{
    AgentPlugin, ClientIntegrationAdapter, DefaultModelAdapter, DesktopHelperSpec,
    ProjectionContext,
};
use varyai_backend::services::agent_connections::{
    projections, same_native_path, FileEdit, Manager, CONFLICT, FAILED,
};
use varyai_backend::{config, config::ConfigStatus, workbuddy_config};

use crate::shared::{config_status_for_file, reasoning};

const WORKBUDDY_MODEL_CONTROL_REVISION: u32 = 3;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WorkBuddyEdition {
    China,
    Ai,
}

impl WorkBuddyEdition {
    pub const fn agent_id(self) -> AgentId {
        match self {
            Self::China => AgentId::WorkBuddy,
            Self::Ai => AgentId::WorkBuddyAi,
        }
    }

    pub const fn sibling_str(self) -> &'static str {
        match self {
            Self::China => "workbuddy-ai",
            Self::Ai => "workbuddy",
        }
    }

    fn config_path(self) -> Result<PathBuf, String> {
        let domestic = workbuddy_config::get_workbuddy_config_path();
        let international = workbuddy_config::get_workbuddy_ai_config_path();
        if same_native_path(&domestic, &international) {
            return Err(CONFLICT.into());
        }
        Ok(match self {
            Self::China => domestic,
            Self::Ai => international,
        })
    }

    fn profile_root(self) -> PathBuf {
        match self {
            Self::China => workbuddy_config::get_workbuddy_dir(),
            Self::Ai => config::get_home_dir().join(".workbuddy-ai"),
        }
    }
}

/// Parameterized family plugin shared by `workbuddy` (China) and `workbuddy-ai` (International).
pub struct WorkBuddyFamilyPlugin {
    edition: WorkBuddyEdition,
}

impl WorkBuddyFamilyPlugin {
    pub const fn new(edition: WorkBuddyEdition) -> Self {
        Self { edition }
    }
}

impl AgentPlugin for WorkBuddyFamilyPlugin {
    fn id(&self) -> AgentId {
        self.edition.agent_id()
    }

    fn integration(&self) -> Option<&dyn ClientIntegrationAdapter> {
        Some(self)
    }

    fn default_model(&self) -> Option<&dyn DefaultModelAdapter> {
        Some(self)
    }

    fn config_dir(&self) -> Result<PathBuf, String> {
        Ok(self.edition.profile_root())
    }

    fn config_status(&self) -> Result<ConfigStatus, String> {
        let config_path = match self.edition {
            WorkBuddyEdition::China => workbuddy_config::get_workbuddy_config_path(),
            WorkBuddyEdition::Ai => workbuddy_config::get_workbuddy_ai_config_path(),
        };
        Ok(config_status_for_file(
            &config_path,
            &self.edition.profile_root(),
        ))
    }
}

impl ClientIntegrationAdapter for WorkBuddyFamilyPlugin {
    fn kind(&self) -> IntegrationKind {
        IntegrationKind::ConfigProjection
    }

    fn validate_before_build(&self, manager: &Manager) -> Result<(), String> {
        let path = self.edition.config_path()?;
        if manager
            .load(self.edition.sibling_str())?
            .is_some_and(|receipt| {
                receipt
                    .files
                    .iter()
                    .any(|file| same_native_path(file.path(), &path))
            })
        {
            return Err(CONFLICT.into());
        }
        Ok(())
    }

    fn project(&self, ctx: &mut ProjectionContext<'_>) -> Result<(), String> {
        let path = self.edition.config_path()?;
        // WorkBuddy can show request IDs alongside names. Publish current
        // labels as IDs while retaining old aliases for existing chats.
        let (named, _) =
            projections::current_catalog(ctx.catalog, ctx.selected, &mut ctx.receipt.model_map);
        ctx.receipt.visible_models = Some(named.iter().map(|model| model.id.clone()).collect());
        let named_models = named
            .iter()
            .map(|model| (model.id.clone(), model))
            .collect::<Vec<_>>();
        let token = ctx.token.to_owned();
        let base = ctx.base_url.to_owned();

        ctx.receipt
            .files
            .push(FileEdit::prepare_document(path, true, |value| {
                let array = value.is_array();
                if array {
                    *value = json!({"models": value.take()});
                }
                if value.get("models").is_some_and(|rows| !rows.is_array()) {
                    return Err(FAILED.into());
                }
                let mut rows = value
                    .get("models")
                    .and_then(Value::as_array)
                    .cloned()
                    .unwrap_or_default();
                let previous = rows
                    .iter()
                    .filter(|row| row["apiKey"].as_str() == Some(token.as_str()))
                    .filter_map(|row| row["id"].as_str().map(str::to_owned))
                    .collect::<Vec<_>>();
                rows.retain(|row| {
                    row["apiKey"].as_str() != Some(token.as_str())
                        && !named_models.iter().any(|(name, _)| row["id"] == *name)
                });
                for (name, model) in &named_models {
                    // The current source label must not be replaced by a retained
                    // historical request ID, even when the client also shows it.
                    let mut row = json!({
                        "id": name,
                        "name": model.name,
                        "vendor": "Vary AI",
                        "apiKey": token,
                        "url": format!("{base}/v1/chat/completions"),
                        "supportsToolCall": true,
                    });
                    reasoning::workbuddy(&mut row, model);
                    if let Some(context) = model.context_window {
                        row["maxInputTokens"] = json!(context);
                        if context > 200_000 {
                            row["contextWindow"] = json!({
                                "supportedLengths": [200_000, context],
                                "defaultLength": context,
                            });
                        }
                    }
                    rows.push(row);
                }
                value["models"] = json!(rows);
                if let Some(available) = value.get_mut("availableModels") {
                    let available = available.as_array_mut().ok_or(FAILED)?;
                    available.retain(|id| {
                        !id.as_str()
                            .is_some_and(|id| previous.iter().any(|old| old == id))
                    });
                    for (name, _) in &named_models {
                        let id = json!(name);
                        if !available.contains(&id) {
                            available.push(id);
                        }
                    }
                }
                if array {
                    *value = value["models"].take();
                }
                Ok(())
            })?);
        Ok(())
    }
}

impl DefaultModelAdapter for WorkBuddyFamilyPlugin {
    fn mode(&self) -> ModelControlMode {
        ModelControlMode::DesktopHelper
    }

    fn selection_paths(&self) -> &'static [&'static [&'static str]] {
        &[]
    }

    fn observe_native_model(&self) -> Result<Option<String>, String> {
        Err(FAILED.into())
    }

    fn desktop_helper(&self) -> Option<DesktopHelperSpec> {
        Some(DesktopHelperSpec {
            adapter_revision: WORKBUDDY_MODEL_CONTROL_REVISION,
            profile_root: Some(self.edition.profile_root()),
        })
    }
}

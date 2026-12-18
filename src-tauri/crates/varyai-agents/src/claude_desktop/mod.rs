//! Claude Desktop vertical plugin (Wave 3B).

use std::path::{Path, PathBuf};

use varyai_agent_spec::{AgentId, IntegrationKind, ModelControlMode};
use varyai_backend::agent_plugin::{
    AgentPlugin, ClientIntegrationAdapter, DefaultModelAdapter, ProjectionContext,
};
use varyai_backend::claude_desktop_config;
use varyai_backend::services::agent_connections::document::Format;
use varyai_backend::services::agent_connections::native::model_string;
use varyai_backend::services::agent_connections::{desktop_config, read, FAILED};

use crate::shared::read_config_object;

pub fn desktop_selection(library: &Path) -> Result<Option<String>, String> {
    let meta = Format::Json.parse(read(&library.join("_meta.json"))?.as_deref())?;
    let Some(id) = meta.get("appliedId").filter(|value| !value.is_null()) else {
        return Ok(None);
    };
    let id = id.as_str().ok_or(FAILED)?;
    if id.is_empty()
        || id.len() > 128
        || !id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))
    {
        return Err(FAILED.into());
    }
    let value = read_config_object(&library.join(format!("{id}.json")), Format::Json)?;
    model_string(value.pointer("/inferenceModels/0/name"))
}

pub struct ClaudeDesktopPlugin;

impl AgentPlugin for ClaudeDesktopPlugin {
    fn id(&self) -> AgentId {
        AgentId::ClaudeDesktop
    }

    fn integration(&self) -> Option<&dyn ClientIntegrationAdapter> {
        Some(self)
    }

    fn default_model(&self) -> Option<&dyn DefaultModelAdapter> {
        Some(self)
    }

    fn config_dir(&self) -> Result<PathBuf, String> {
        claude_desktop_config::get_config_library_path().map_err(|e| e.to_string())
    }
}

impl ClientIntegrationAdapter for ClaudeDesktopPlugin {
    fn kind(&self) -> IntegrationKind {
        IntegrationKind::ConfigProjection
    }

    fn project(&self, ctx: &mut ProjectionContext<'_>) -> Result<(), String> {
        let visible = ctx.visibility.desktop_models(ctx.catalog, ctx.selected);
        if let Some(default) = visible.first() {
            ctx.receipt.model = default.id.clone();
        }
        let (mut files, _) = claude_desktop_config::shared_catalog_edits(
            ctx.base_url,
            ctx.token,
            ctx.previous
                .filter(|old| !old.suspended)
                .map(|old| old.token.as_str()),
            &visible,
        )?;
        desktop_config::seed_tool_search(&mut files, ctx.previous);
        desktop_config::preserve_carried(&mut files, ctx.previous)?;
        ctx.receipt.files = files;
        ctx.receipt.visible_models = Some(visible.iter().map(|m| m.id.clone()).collect());
        // Keep hidden models addressable by existing Desktop conversations.
        ctx.receipt.model_map = ctx
            .catalog
            .iter()
            .map(|m| (claude_desktop_config::shared_model_wire(m), m.id.clone()))
            .collect();
        Ok(())
    }
}

impl DefaultModelAdapter for ClaudeDesktopPlugin {
    fn mode(&self) -> ModelControlMode {
        ModelControlMode::ConfigField
    }

    fn selection_paths(&self) -> &'static [&'static [&'static str]] {
        &[]
    }

    fn observe_native_model(&self) -> Result<Option<String>, String> {
        let library = claude_desktop_config::get_config_library_path().map_err(|_| FAILED)?;
        desktop_selection(&library)
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use varyai_backend::services::agent_connections::FAILED;

    use super::desktop_selection;

    #[test]
    fn desktop_observation_uses_only_the_active_profile_and_rejects_path_escape(
    ) -> Result<(), String> {
        let dir = tempfile::tempdir().map_err(|_| FAILED)?;
        fs::write(
            dir.path().join("_meta.json"),
            r#"{"appliedId":"native-profile"}"#,
        )
        .map_err(|_| FAILED)?;
        fs::write(
            dir.path().join("native-profile.json"),
            r#"{"inferenceModels":[{"name":"native-default"}]}"#,
        )
        .map_err(|_| FAILED)?;
        assert_eq!(
            desktop_selection(dir.path())?,
            Some("native-default".into())
        );
        fs::write(
            dir.path().join("_meta.json"),
            r#"{"appliedId":"../outside"}"#,
        )
        .map_err(|_| FAILED)?;
        assert!(desktop_selection(dir.path()).is_err());
        Ok(())
    }
}

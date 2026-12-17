//! Claude Desktop vertical plugin (Wave 3B).

use varyai_agent_spec::{AgentId, IntegrationKind, ModelControlMode};
use varyai_backend::agent_plugin::{
    AgentPlugin, ClientIntegrationAdapter, DefaultModelAdapter, ProjectionContext,
};
use varyai_backend::claude_desktop_config;
use varyai_backend::services::agent_connections::native::desktop_selection;
use varyai_backend::services::agent_connections::{desktop_config, FAILED};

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

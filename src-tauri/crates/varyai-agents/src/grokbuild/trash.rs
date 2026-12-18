//! Grok Build session dual-delete adapter.

use std::path::Path;

use varyai_session_history::plugin::{
    SessionTrashAdapter, TrashArtifactPlan, TrashEffect, TrashPlanContext, TrashResult,
};

pub struct GrokBuildTrashAdapter;

impl SessionTrashAdapter for GrokBuildTrashAdapter {
    fn is_vary_only(&self) -> bool {
        false
    }

    fn is_native_eligible(&self, _rel_path: &Path) -> bool {
        true
    }

    fn classify_effect(&self, _root: &Path, _rel_path: &Path) -> TrashEffect {
        TrashEffect::NativeRecycle
    }

    fn plan_artifacts(&self, ctx: &TrashPlanContext<'_>) -> TrashResult<TrashArtifactPlan> {
        ctx.validate_session_id()?;
        let family = ctx.plan_subagent_family()?;
        let paths = family.iter().map(|(_, path)| path.clone()).collect();
        let mut ids: Vec<String> = family.into_iter().map(|(id, _)| id).collect();
        ids.sort();
        ids.dedup();
        let catalogs = ctx.capture_catalogs(&ids)?;
        Ok(TrashArtifactPlan {
            paths,
            archive: None,
            catalogs,
        })
    }

    fn downgrade_on_move_io_error(&self) -> bool {
        true
    }
}

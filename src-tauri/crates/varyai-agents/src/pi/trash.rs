//! Pi CLI session dual-delete adapter.

use std::path::Path;

use varyai_session_history::plugin::{
    helpers, SessionTrashAdapter, TrashArtifactPlan, TrashEffect, TrashPlanContext, TrashResult,
};

pub struct PiTrashAdapter;

impl SessionTrashAdapter for PiTrashAdapter {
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
        helpers::plan_single_transcript(ctx, true, false, Vec::new())
    }
}

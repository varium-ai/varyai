//! Claude Code session dual-delete adapter.

use std::path::Path;

use varyai_session_history::plugin::{
    helpers, SessionTrashAdapter, TrashArtifactPlan, TrashEffect, TrashPlanContext, TrashResult,
};

pub struct ClaudeTrashAdapter;

impl SessionTrashAdapter for ClaudeTrashAdapter {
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
        let id = ctx.session_id();
        let mut extra = vec![
            Path::new("file-history").join(id),
            Path::new("session-env").join(id),
        ];
        if ctx.exists(Path::new("todos"))? {
            let prefix = format!("{id}-");
            for (name, _) in ctx.list_dir_entries(Path::new("todos"), usize::MAX)? {
                if name.starts_with(&prefix) && name.ends_with(".json") {
                    extra.push(Path::new("todos").join(name));
                }
            }
        }
        helpers::plan_single_transcript(ctx, true, true, extra)
    }

    fn check_jsonl_variant_conflicts_on_restore(&self) -> bool {
        true
    }
}

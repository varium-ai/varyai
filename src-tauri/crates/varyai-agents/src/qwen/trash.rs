//! Qwen Code CLI session dual-delete adapter.

use std::path::Path;

use varyai_session_history::plugin::{
    helpers, SessionTrashAdapter, TrashArtifactPlan, TrashEffect, TrashListContext,
    TrashPlanContext, TrashResult, DEFAULT_TITLE_SCAN_BUDGET, ERR_NATIVE_ACTIVE,
};

pub struct QwenTrashAdapter;

impl SessionTrashAdapter for QwenTrashAdapter {
    fn is_vary_only(&self) -> bool {
        false
    }

    fn is_native_eligible(&self, _rel_path: &Path) -> bool {
        true
    }

    fn classify_effect(&self, _root: &Path, _rel_path: &Path) -> TrashEffect {
        TrashEffect::NativeRecycle
    }

    fn title_budget(&self) -> usize {
        DEFAULT_TITLE_SCAN_BUDGET
    }

    fn resolve_legacy_title(&self, ctx: &TrashListContext<'_>) -> Option<String> {
        ctx.staged_journal_title()
    }

    fn plan_artifacts(&self, ctx: &TrashPlanContext<'_>) -> TrashResult<TrashArtifactPlan> {
        let id = ctx.session_id();
        let parent = ctx.parent_rel_path()?;
        for suffix in ["lock", "maintenance"] {
            let guard = parent.join(format!("{id}.jsonl.{suffix}"));
            if ctx.exists(&guard)? {
                return Err(ERR_NATIVE_ACTIVE);
            }
        }
        let extra = ["title.json", "worktree.json", "pr.json", "ledger.jsonl"]
            .into_iter()
            .map(|suffix| parent.join(format!("{id}.{suffix}")))
            .collect();
        helpers::plan_single_transcript(ctx, true, true, extra)
    }
}

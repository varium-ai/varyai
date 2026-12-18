//! Kimi Code CLI / Desktop session dual-delete adapter.

use std::path::Path;

use serde_json::json;
use varyai_session_history::plugin::{
    helpers, HistoryAgent, SessionTrashAdapter, TrashArtifactPlan, TrashEffect, TrashHookContext,
    TrashListContext, TrashPlanContext, TrashResult, DEFAULT_TITLE_SCAN_BUDGET,
};

pub struct KimiTrashAdapter;

fn mark_dirty(ctx: &TrashHookContext<'_>) {
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let marker = format!("{}.{stamp}", ctx.session_id());
    ctx.create_empty_marker(Path::new("sessions"), ".index-dirty", &marker);
}

impl SessionTrashAdapter for KimiTrashAdapter {
    fn is_vary_only(&self) -> bool {
        false
    }

    fn is_native_eligible(&self, rel_path: &Path) -> bool {
        helpers::readonly_recycle_eligible(HistoryAgent::Kimi, rel_path)
    }

    fn classify_effect(&self, _root: &Path, rel_path: &Path) -> TrashEffect {
        if !self.is_native_eligible(rel_path) {
            return TrashEffect::VaryOnly;
        }
        if !helpers::is_packed_path(rel_path) {
            TrashEffect::NativeArchive
        } else {
            TrashEffect::NativeRecycle
        }
    }

    fn default_native_effect(&self) -> TrashEffect {
        TrashEffect::NativeArchive
    }

    fn refines_legacy_effect_from_live_file(&self) -> bool {
        true
    }

    fn title_budget(&self) -> usize {
        DEFAULT_TITLE_SCAN_BUDGET
    }

    fn resolve_legacy_title(&self, ctx: &TrashListContext<'_>) -> Option<String> {
        ctx.kimi_legacy_title()
    }

    fn plan_artifacts(&self, ctx: &TrashPlanContext<'_>) -> TrashResult<TrashArtifactPlan> {
        let (paths, archive) = ctx.plan_kimi_archive()?;
        Ok(TrashArtifactPlan {
            paths,
            archive,
            catalogs: Vec::new(),
        })
    }

    fn after_archive_toggle(&self, ctx: &TrashHookContext<'_>) {
        // Notify Kimi Code Desktop's session-index projector to reconcile `state.json`.
        mark_dirty(ctx);
    }

    fn after_purge(&self, ctx: &TrashHookContext<'_>) {
        // Notify Kimi Code Desktop's query-store projector and append a native deletion
        // tombstone to `session_index.jsonl` when present.
        mark_dirty(ctx);
        ctx.append_jsonl_line_if_regular_file(
            Path::new("session_index.jsonl"),
            &json!({
                "sessionId": ctx.session_id(),
                "deleted": true,
            }),
        );
    }
}

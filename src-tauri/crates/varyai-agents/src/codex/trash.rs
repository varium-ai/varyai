//! Codex CLI / Desktop session dual-delete adapter.

use std::path::Path;

use varyai_session_history::plugin::{
    SessionTrashAdapter, TrashArtifactPlan, TrashEffect, TrashListContext, TrashPlanContext,
    TrashPurgeContext, TrashResult, TrashTitleContext,
};

pub struct CodexTrashAdapter;

impl SessionTrashAdapter for CodexTrashAdapter {
    fn is_vary_only(&self) -> bool {
        false
    }

    fn is_native_eligible(&self, _rel_path: &Path) -> bool {
        true
    }

    fn classify_effect(&self, _root: &Path, _rel_path: &Path) -> TrashEffect {
        TrashEffect::NativeRecycle
    }

    fn enrich_titles(&self, ctx: &mut TrashTitleContext<'_>) {
        ctx.enrich_codex_titles();
    }

    fn resolve_legacy_title(&self, ctx: &TrashListContext<'_>) -> Option<String> {
        ctx.codex_legacy_title()
    }

    fn plan_artifacts(&self, ctx: &TrashPlanContext<'_>) -> TrashResult<TrashArtifactPlan> {
        ctx.validate_session_id()?;
        let family = ctx.plan_codex_family()?;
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

    fn defer_purging_phase_to_hook(&self) -> bool {
        true
    }

    fn before_remove_staged(&self, ctx: &mut TrashPurgeContext<'_>) -> TrashResult<()> {
        ctx.codex_purge()
    }

    fn supports_purging_recovery(&self) -> bool {
        true
    }

    fn verify_purging_recovery(&self, ctx: &TrashPurgeContext<'_>) -> TrashResult<()> {
        ctx.codex_recoverable()
    }

    fn check_jsonl_variant_conflicts_on_restore(&self) -> bool {
        true
    }
}

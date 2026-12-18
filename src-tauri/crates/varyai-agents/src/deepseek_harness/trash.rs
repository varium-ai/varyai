//! DeepSeek Harness CLI / Desktop session dual-delete adapter.

use std::path::Path;

use varyai_session_history::plugin::{
    helpers, HistoryAgent, SessionTrashAdapter, TrashArtifactPlan, TrashEffect, TrashPlanContext,
    TrashPurgeContext, TrashResult,
};

pub struct DeepSeekHarnessTrashAdapter;

impl SessionTrashAdapter for DeepSeekHarnessTrashAdapter {
    fn is_vary_only(&self) -> bool {
        false
    }

    fn is_native_eligible(&self, rel_path: &Path) -> bool {
        helpers::readonly_recycle_eligible(HistoryAgent::DeepseekHarness, rel_path)
    }

    fn classify_effect(&self, _root: &Path, rel_path: &Path) -> TrashEffect {
        if self.is_native_eligible(rel_path) {
            TrashEffect::NativeRecycle
        } else {
            TrashEffect::VaryOnly
        }
    }

    fn refines_legacy_effect_from_live_file(&self) -> bool {
        true
    }

    fn plan_artifacts(&self, ctx: &TrashPlanContext<'_>) -> TrashResult<TrashArtifactPlan> {
        ctx.validate_session_id()?;
        let family = ctx.plan_subagent_family()?;
        let mut paths = Vec::with_capacity(family.len());
        let mut optional = Vec::with_capacity(family.len());
        for (member, path) in &family {
            paths.push(path.clone());
            optional.push(
                Path::new("storages/session_projcache/sessions").join(format!("{member}.json")),
            );
        }
        let paths = ctx.collect_existing(paths, optional)?;
        Ok(TrashArtifactPlan {
            paths,
            archive: None,
            catalogs: Vec::new(),
        })
    }

    fn before_remove_staged(&self, ctx: &mut TrashPurgeContext<'_>) -> TrashResult<()> {
        ctx.purge_recreated_projection_cache()
    }
}

//! DeepSeek Harness CLI / Desktop session dual-delete adapter.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use varyai_session_history::plugin::{
    helpers, HistoryAgent, SessionTrashAdapter, TrashArtifactPlan, TrashEffect, TrashPlanContext,
    TrashPurgeContext, TrashResult, ERR_DUPLICATE, ERR_LIMIT, ERR_STALE,
};

const FAMILY_SCAN_BUDGET_BYTES: usize = 64 << 20;
const FIRST_LINE_MAX_BYTES: usize = 2 << 20;

fn is_projection_cache_path(rel_path: &Path) -> bool {
    rel_path.parent() == Some(Path::new("storages/session_projcache/sessions"))
        && rel_path.extension().is_some_and(|ext| ext == "json")
}

/// Discover all DeepSeek Harness subagent session folders explicitly owned by the selected session.
fn plan_owned_family(ctx: &TrashPlanContext<'_>) -> TrashResult<Vec<(String, PathBuf)>> {
    let paths = ctx.list_walk_paths()?;
    let mut children: HashMap<String, Vec<(String, PathBuf)>> = HashMap::new();
    let mut ids: HashMap<String, usize> = HashMap::new();
    let mut budget = FAMILY_SCAN_BUDGET_BYTES;
    let mut selected_seen = false;

    for path in paths {
        let folder = path.parent().ok_or(ERR_STALE)?;
        let (header, len) = ctx.read_first_line_json(&path, FIRST_LINE_MAX_BYTES)?;
        budget = budget.checked_sub(len).ok_or(ERR_LIMIT)?;

        let id = header["id"].as_str().ok_or(ERR_STALE)?;
        if header["type"] != "session" || folder.file_name().and_then(|n| n.to_str()) != Some(id) {
            return Err(ERR_STALE);
        }
        let parent = (header["delegationDepth"].as_u64().unwrap_or(0) > 0)
            .then(|| header["parentSession"].as_str())
            .flatten();

        selected_seen |= id == ctx.session_id() && path == ctx.rel_path();
        *ids.entry(id.to_owned()).or_default() += 1;
        if let Some(parent) = parent {
            children
                .entry(parent.to_owned())
                .or_default()
                .push((id.to_owned(), folder.to_path_buf()));
        }
    }

    if !selected_seen {
        return Err(ERR_STALE);
    }

    let selected_folder = ctx.rel_path().parent().ok_or(ERR_STALE)?.to_path_buf();
    let mut result = vec![(ctx.session_id().to_owned(), selected_folder)];
    let mut seen = HashSet::from([ctx.session_id().to_owned()]);
    let mut idx = 0;
    while idx < result.len() {
        if ids.get(&result[idx].0) != Some(&1) {
            return Err(ERR_DUPLICATE);
        }
        for item in children.remove(&result[idx].0).unwrap_or_default() {
            if !seen.insert(item.0.clone()) {
                return Err(ERR_STALE);
            }
            result.push(item);
        }
        idx += 1;
    }
    Ok(result)
}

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
        let family = plan_owned_family(ctx)?;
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
        ctx.purge_recreated_identical_paths(is_projection_cache_path)
    }

    fn allow_recreated_identical_file_on_restore(&self, rel_path: &Path) -> bool {
        is_projection_cache_path(rel_path)
    }
}

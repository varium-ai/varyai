//! Grok Build session dual-delete adapter.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use varyai_session_history::plugin::{
    SessionTrashAdapter, TrashArtifactPlan, TrashEffect, TrashPlanContext, TrashResult,
    ERR_DUPLICATE, ERR_LIMIT, ERR_STALE,
};

const FAMILY_SCAN_BUDGET_BYTES: usize = 64 << 20;
const SUMMARY_MAX_BYTES: usize = 1 << 20;

/// Discover all Grok Build subagent session folders explicitly owned by the selected session.
fn plan_owned_family(ctx: &TrashPlanContext<'_>) -> TrashResult<Vec<(String, PathBuf)>> {
    let paths = ctx.list_grok_summary_paths()?;
    let mut children: HashMap<String, Vec<(String, PathBuf)>> = HashMap::new();
    let mut markers: HashMap<String, Vec<String>> = HashMap::new();
    let mut ids: HashMap<String, usize> = HashMap::new();
    let mut unassigned = Vec::new();
    let mut budget = FAMILY_SCAN_BUDGET_BYTES;
    let mut selected_seen = false;

    for path in paths {
        let folder = path.parent().ok_or(ERR_STALE)?;
        let (header, len) = ctx.read_prefix_json(&path, SUMMARY_MAX_BYTES)?;
        budget = budget.checked_sub(len).ok_or(ERR_LIMIT)?;

        let id = header["info"]["id"]
            .as_str()
            .filter(|s| ctx.is_canonical_id(s))
            .ok_or(ERR_STALE)?;
        if folder.file_name().and_then(|s| s.to_str()) != Some(id) {
            return Err(ERR_STALE);
        }

        if let Some(entries) = ctx.list_sibling_subdir_entries(&path, "subagents")? {
            for name in entries {
                budget = budget.checked_sub(1).ok_or(ERR_LIMIT)?;
                if let Some(child) = Some(name.strip_suffix(".json").unwrap_or(&name))
                    .filter(|s| ctx.is_canonical_id(s))
                {
                    markers
                        .entry(child.to_owned())
                        .or_default()
                        .push(id.to_owned());
                }
            }
        }

        let subagent = header["session_kind"]
            .as_str()
            .is_some_and(|s| s.starts_with("subagent"));
        let parent = subagent
            .then(|| header["parent_session_id"].as_str())
            .flatten();
        if subagent && parent.is_none() {
            unassigned.push((id.to_owned(), folder.to_path_buf()));
        }

        selected_seen |= id == ctx.session_id() && ctx.rel_path().parent() == Some(folder);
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

    for (id, path) in unassigned {
        if let Some(owners) = markers.get(&id) {
            if owners.len() != 1 {
                return Err(ERR_STALE);
            }
            children
                .entry(owners[0].clone())
                .or_default()
                .push((id, path));
        }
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
        let family = plan_owned_family(ctx)?;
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

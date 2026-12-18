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
        let [session] = ctx.plan_paths() else {
            return None;
        };
        let id = ctx.session_id();
        let state = session.join("state.json");
        if session.file_name().and_then(|name| name.to_str()) != Some(id)
            || !self.is_native_eligible(&state)
        {
            return None;
        }
        let (in_home, rel) = if ctx.home_exists(session).ok()? {
            (true, state)
        } else {
            (false, Path::new("item-0").join("state.json"))
        };
        let path = ctx.find_compressed(in_home, &rel).ok()??;
        let metadata = ctx.read_archive_json(in_home, &path).ok()?;
        if !["id", "sessionId"]
            .iter()
            .filter_map(|key| metadata.get(*key))
            .all(|value| value.as_str() == Some(id))
            || (metadata.get("id").is_none() && metadata.get("sessionId").is_none())
        {
            return None;
        }
        if let Some(expected_created_at) = ctx.kimi_archive_created_at() {
            if metadata["createdAt"].as_u64() != expected_created_at {
                return None;
            }
        }
        ["title", "customTitle", "aiTitle"]
            .iter()
            .find_map(|key| {
                metadata[*key]
                    .as_str()
                    .and_then(|value| ctx.sanitize_title(value))
            })
            .or_else(|| ctx.readonly_prompt_title(in_home, &path, DEFAULT_TITLE_SCAN_BUDGET))
            .and_then(|value| ctx.sanitize_title(&value))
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

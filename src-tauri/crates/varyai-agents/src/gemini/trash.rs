//! Gemini CLI session dual-delete adapter.

use std::path::{Path, PathBuf};

use varyai_session_history::plugin::{
    helpers, SessionTrashAdapter, TrashArtifactPlan, TrashEffect, TrashPlanContext, TrashResult,
    ERR_STALE,
};

pub struct GeminiTrashAdapter;

impl SessionTrashAdapter for GeminiTrashAdapter {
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
        let parent = ctx.parent_rel_path()?;
        let project = parent.parent().ok_or(ERR_STALE)?;
        let mut extra = vec![
            project.join("logs").join(format!("session-{id}.jsonl")),
            project.join("tool-outputs").join(format!("session-{id}")),
        ];
        if ctx.is_canonical_id(id) {
            let subdir = parent.join(id);
            if ctx.exists(&subdir)? {
                for (name, is_file) in ctx.list_dir_entries(&subdir, 100_001)? {
                    let filename = PathBuf::from(&name);
                    if is_file
                        && matches!(
                            filename.extension().and_then(|ext| ext.to_str()),
                            Some("json" | "jsonl")
                        )
                    {
                        if let Some(child) = filename
                            .file_stem()
                            .and_then(|stem| stem.to_str())
                            .filter(|stem| ctx.is_canonical_id(stem))
                        {
                            extra.push(project.join("logs").join(format!("session-{child}.jsonl")));
                            extra.push(
                                project
                                    .join("tool-outputs")
                                    .join(format!("session-{child}")),
                            );
                            extra.push(project.join(child));
                        }
                    }
                }
                extra.push(subdir);
            }
            extra.push(project.join(id));
        }
        helpers::plan_single_transcript(ctx, true, false, extra)
    }
}

//! Qoder session trash adapter (VaryAI-only with legacy staged-journal title fallback).

use std::path::Path;

use varyai_session_history::plugin::{
    SessionTrashAdapter, TrashEffect, TrashListContext, DEFAULT_TITLE_SCAN_BUDGET,
};

pub struct QoderTrashAdapter;

impl SessionTrashAdapter for QoderTrashAdapter {
    fn is_vary_only(&self) -> bool {
        true
    }

    fn is_native_eligible(&self, _rel_path: &Path) -> bool {
        false
    }

    fn classify_effect(&self, _root: &Path, _rel_path: &Path) -> TrashEffect {
        TrashEffect::VaryOnly
    }

    fn title_budget(&self) -> usize {
        DEFAULT_TITLE_SCAN_BUDGET
    }

    fn resolve_legacy_title(&self, ctx: &TrashListContext<'_>) -> Option<String> {
        ctx.staged_journal_title()
    }
}

//! Generic plugin-engine unit tests for `history::trash`.
//!
//! These tests verify that the shared transaction engine dispatches policy,
//! artifact planning, and lifecycle hooks through [`SessionTrashAdapter`]
//! without embedding any per-Agent logic.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use varyai_agent_spec::AgentId;

use super::*;
use crate::plugin::{
    helpers, install_global_history_registry, HistoryAgent, HistoryAgentPlugin,
    HistoryPluginRegistry, HistoryReadAdapter, SessionTrashAdapter, TrashArtifactPlan, TrashEffect,
    TrashHookContext, TrashPlanContext, TrashPurgeContext, TrashResult,
};

struct SyntheticTrashPlugin {
    home: PathBuf,
    before_remove_calls: Arc<AtomicUsize>,
    after_purge_calls: Arc<AtomicUsize>,
}

impl HistoryAgentPlugin for SyntheticTrashPlugin {
    fn id(&self) -> AgentId {
        AgentId::Pi
    }

    fn history_read(&self) -> &dyn HistoryReadAdapter {
        self
    }

    fn session_trash(&self) -> &dyn SessionTrashAdapter {
        self
    }
}

impl HistoryReadAdapter for SyntheticTrashPlugin {
    fn resolve_home(&self) -> Option<PathBuf> {
        Some(self.home.clone())
    }
}

impl SessionTrashAdapter for SyntheticTrashPlugin {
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
        helpers::plan_single_transcript(ctx, false, false, Vec::new())
    }

    fn before_remove_staged(&self, _ctx: &mut TrashPurgeContext<'_>) -> TrashResult<()> {
        self.before_remove_calls.fetch_add(1, Ordering::SeqCst);
        Ok(())
    }

    fn after_purge(&self, ctx: &TrashHookContext<'_>) {
        self.after_purge_calls.fetch_add(1, Ordering::SeqCst);
        let marker = format!("{}.purged", ctx.session_id());
        ctx.create_empty_marker(Path::new("markers"), ".dirty", &marker);
    }
}

#[test]
fn unregistered_agents_default_to_vary_only_and_registered_plugin_drives_lifecycle() {
    const FIXTURE: &str = "VARY_TRASH_ENGINE_SYNTHETIC_FIXTURE";
    let Some(root_env) = std::env::var_os(FIXTURE) else {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        let status = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "history::trash::engine_tests::unregistered_agents_default_to_vary_only_and_registered_plugin_drives_lifecycle",
            ])
            .env(FIXTURE, &root)
            .env("CC_SWITCH_TEST_HOME", &root)
            .env("HOME", &root)
            .env("USERPROFILE", &root)
            .status()
            .unwrap();
        assert!(status.success());
        return;
    };
    let root = PathBuf::from(root_env);
    assert!(root.starts_with(std::env::temp_dir().canonicalize().unwrap()));

    let pi_home = root.join("pi-sessions");
    let session_dir = pi_home.join("--project--");
    fs::create_dir_all(&session_dir).unwrap();
    fs::create_dir_all(pi_home.join("markers")).unwrap();
    let id = Uuid::new_v4().to_string();
    let session_file = session_dir.join(format!("2026-12-18T00-00-00_{id}.jsonl"));
    let body = format!(
        "{}\n{}\n",
        serde_json::json!({"type":"session","id":id,"cwd":"/fixture"}),
        serde_json::json!({"type":"message","message":{"role":"user","content":"Synthetic engine prompt"}})
    );
    fs::write(&session_file, &body).unwrap();
    super::super::trash_tests::idle(&session_file);

    // Before installing any plugin, every Agent safely falls back to VaryOnly.
    assert!(adapter(HistoryAgent::Claude).is_vary_only());
    assert!(adapter(HistoryAgent::Pi).is_vary_only());

    // Install a synthetic plugin for Pi only; unregistered Agents remain VaryOnly.
    let before_remove_calls = Arc::new(AtomicUsize::new(0));
    let after_purge_calls = Arc::new(AtomicUsize::new(0));
    let mut registry = HistoryPluginRegistry::new();
    registry
        .register(Arc::new(SyntheticTrashPlugin {
            home: pi_home.clone(),
            before_remove_calls: before_remove_calls.clone(),
            after_purge_calls: after_purge_calls.clone(),
        }))
        .unwrap();
    install_global_history_registry(registry);

    assert!(!adapter(HistoryAgent::Pi).is_vary_only());
    assert!(adapter(HistoryAgent::Claude).is_vary_only());

    let scope = digest(pi_home.canonicalize().unwrap().to_str().unwrap().as_bytes());
    crate::access::update(HistoryAgent::Pi, Some(&scope)).unwrap();
    let row = super::super::list(HistoryAgent::Pi, 0, None)
        .unwrap()
        .rows
        .pop()
        .unwrap();
    assert_eq!(row.cleanup_effect, Effect::NativeRecycle);

    move_sessions(HistoryAgent::Pi, vec![row.reference.clone()]).unwrap();
    assert!(!session_file.exists());
    let entry = list(HistoryAgent::Pi, str::to_owned)
        .unwrap()
        .entries
        .pop()
        .unwrap();
    assert_eq!(entry.cleanup_effect, Effect::NativeRecycle);

    restore(entry.reference).unwrap();
    assert_eq!(fs::read_to_string(&session_file).unwrap(), body);

    super::super::trash_tests::idle(&session_file);
    move_sessions(HistoryAgent::Pi, vec![row.reference]).unwrap();
    let entry = list(HistoryAgent::Pi, str::to_owned)
        .unwrap()
        .entries
        .pop()
        .unwrap();
    purge(entry.reference).unwrap();

    assert!(!session_file.exists());
    assert_eq!(before_remove_calls.load(Ordering::SeqCst), 1);
    assert_eq!(after_purge_calls.load(Ordering::SeqCst), 1);
    assert!(pi_home
        .join("markers/.dirty")
        .join(format!("{id}.purged"))
        .is_file());
}

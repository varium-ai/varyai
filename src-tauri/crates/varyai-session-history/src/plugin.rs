//! History-read and session dual-delete (trash) plugin contracts with a
//! Strangler Fig global registry.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

use varyai_agent_spec::AgentId;

pub use crate::access::Agent as HistoryAgent;
pub use crate::history::trash::Effect as TrashEffect;

/// Candidate discovery strategy used by offline redaction correlation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HistoryScanStrategy {
    /// Walk authorized native transcript roots directly.
    WalkNativeRoots,
    /// Query recent indexed entries from the readonly source adapter.
    ReadonlyRecentEntries,
}

/// Capability 3: Session history root resolution, handoff eligibility, and scan strategy.
pub trait HistoryReadAdapter: Send + Sync {
    /// Resolve the local filesystem home/root for this Agent's native history.
    fn resolve_home(&self) -> Option<PathBuf>;

    /// Whether this Agent supports native session continuation / handoff.
    fn supports_handoff(&self) -> bool {
        false
    }

    /// How offline redaction correlation discovers recent candidate transcripts.
    fn redaction_scan_strategy(&self) -> HistoryScanStrategy {
        HistoryScanStrategy::ReadonlyRecentEntries
    }
}

/// Capability 4: Session dual-delete (recycle bin & native purge) policy backend.
pub trait SessionTrashAdapter: Send + Sync {
    /// Whether a specific relative session path is eligible for native deletion.
    fn is_native_eligible(&self, rel_path: &Path) -> bool;

    /// Classify the effective cleanup semantics for a concrete session entry.
    fn classify_effect(&self, root: &Path, rel_path: &Path) -> TrashEffect;

    /// Whether the recycle-bin index file is keyed by a digest of `grant.root`
    /// rather than `grant.scope` (required by ZCode across transcript permission upgrades).
    fn uses_root_digest_index_scope(&self) -> bool {
        false
    }
}

/// Combined history & dual-delete plugin for a single history-capable Agent.
pub trait HistoryAgentPlugin: Send + Sync {
    fn id(&self) -> AgentId;
    fn history_read(&self) -> &dyn HistoryReadAdapter;
    fn session_trash(&self) -> &dyn SessionTrashAdapter;
}

/// Process-local registry of [`HistoryAgentPlugin`] implementations.
#[derive(Default)]
pub struct HistoryPluginRegistry {
    plugins: BTreeMap<AgentId, Arc<dyn HistoryAgentPlugin>>,
}

impl HistoryPluginRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn register(&mut self, plugin: Arc<dyn HistoryAgentPlugin>) -> Result<(), String> {
        let id = plugin.id();
        if !id.spec().capabilities.history_read {
            return Err(format!(
                "agent '{id}' does not declare history_read capability"
            ));
        }
        if self.plugins.contains_key(&id) {
            return Err(format!("duplicate history plugin registration for '{id}'"));
        }
        self.plugins.insert(id, plugin);
        Ok(())
    }

    pub fn get(&self, id: AgentId) -> Option<&dyn HistoryAgentPlugin> {
        self.plugins.get(&id).map(Arc::as_ref)
    }

    pub fn get_for_agent(&self, agent: HistoryAgent) -> Option<&dyn HistoryAgentPlugin> {
        self.get(agent.agent_id())
    }

    pub fn all(&self) -> impl Iterator<Item = &dyn HistoryAgentPlugin> {
        self.plugins.values().map(Arc::as_ref)
    }

    pub fn len(&self) -> usize {
        self.plugins.len()
    }

    pub fn is_empty(&self) -> bool {
        self.plugins.is_empty()
    }
}

static GLOBAL_HISTORY_REGISTRY: OnceLock<HistoryPluginRegistry> = OnceLock::new();

/// Install the process-wide [`HistoryPluginRegistry`] once at startup (or in tests).
pub fn install_global_history_registry(
    registry: HistoryPluginRegistry,
) -> &'static HistoryPluginRegistry {
    GLOBAL_HISTORY_REGISTRY.get_or_init(|| registry)
}

/// Read the process-wide [`HistoryPluginRegistry`] if installed (lock-free).
pub fn global_history_registry() -> Option<&'static HistoryPluginRegistry> {
    GLOBAL_HISTORY_REGISTRY.get()
}

/// Shared engine primitives exposed to `varyai-agents` history/trash plugins.
pub mod helpers {
    use std::path::{Path, PathBuf};

    use super::{HistoryAgent, TrashEffect};

    /// Resolve a history home using the engine's existing handoff/readonly path resolver.
    pub fn resolve_default_home(agent: HistoryAgent) -> Option<PathBuf> {
        match agent {
            HistoryAgent::Codex => Some(resolve_override_or_env(
                varyai_backend::settings::get_codex_override_dir(),
                "CODEX_HOME",
                ".codex",
            )),
            HistoryAgent::Claude => Some(resolve_override_or_env(
                varyai_backend::settings::get_claude_override_dir(),
                "CLAUDE_CONFIG_DIR",
                ".claude",
            )),
            other => crate::history::source_home(other),
        }
    }

    fn resolve_override_or_env(
        override_dir: Option<PathBuf>,
        env_var: &str,
        default_sub: &str,
    ) -> PathBuf {
        override_dir
            .or_else(|| {
                std::env::var_os(env_var)
                    .filter(|p| !p.is_empty())
                    .map(PathBuf::from)
            })
            .unwrap_or_else(|| varyai_backend::config::get_home_dir().join(default_sub))
    }

    /// Check whether a readonly-source relative path is eligible for native recycling.
    pub fn readonly_recycle_eligible(agent: HistoryAgent, rel_path: &Path) -> bool {
        crate::history::sources_recycle_eligible(agent, rel_path)
    }

    /// Check whether a relative path refers to a compressed/packed transcript file.
    pub fn is_packed_path(rel_path: &Path) -> bool {
        crate::history::is_packed_path(rel_path)
    }

    /// Classify Claude Desktop's dynamic archive-vs-recycle trash effect.
    pub fn classify_claude_desktop_effect(root: &Path, rel_path: &Path) -> TrashEffect {
        crate::history::trash::classify_claude_desktop_path(root, rel_path)
    }
}

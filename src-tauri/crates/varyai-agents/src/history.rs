//! History-read and session dual-delete (trash) plugins for all 22 history-capable Agents.

use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use varyai_agent_spec::AgentId;
use varyai_session_history::plugin::helpers;
use varyai_session_history::plugin::{
    install_global_history_registry, HistoryAgent, HistoryAgentPlugin, HistoryPluginRegistry,
    HistoryReadAdapter, HistoryScanStrategy, SessionTrashAdapter, TrashEffect,
};

#[derive(Clone, Copy)]
enum TrashPolicy {
    NativeRecycleAlways,
    ReadonlyRecycleOrVaryOnly,
    NativeArchiveAlways,
    KimiArchiveOrRecycle,
    WorkbuddyDeferred,
    ClaudeDesktopDynamic,
    OpenCodeDynamic,
    HermesDynamic,
    VaryOnly,
}

struct DeclarativeHistoryPlugin {
    id: AgentId,
    agent: HistoryAgent,
    handoff: bool,
    scan: HistoryScanStrategy,
    trash: TrashPolicy,
    root_digest_index_scope: bool,
}

impl HistoryAgentPlugin for DeclarativeHistoryPlugin {
    fn id(&self) -> AgentId {
        self.id
    }

    fn history_read(&self) -> &dyn HistoryReadAdapter {
        self
    }

    fn session_trash(&self) -> &dyn SessionTrashAdapter {
        self
    }
}

impl HistoryReadAdapter for DeclarativeHistoryPlugin {
    fn resolve_home(&self) -> Option<PathBuf> {
        helpers::resolve_default_home(self.agent)
    }

    fn supports_handoff(&self) -> bool {
        self.handoff
    }

    fn redaction_scan_strategy(&self) -> HistoryScanStrategy {
        self.scan
    }
}

impl SessionTrashAdapter for DeclarativeHistoryPlugin {
    fn is_native_eligible(&self, rel_path: &Path) -> bool {
        match self.trash {
            TrashPolicy::NativeRecycleAlways
            | TrashPolicy::NativeArchiveAlways
            | TrashPolicy::OpenCodeDynamic
            | TrashPolicy::HermesDynamic
            | TrashPolicy::VaryOnly => true,
            TrashPolicy::ReadonlyRecycleOrVaryOnly
            | TrashPolicy::KimiArchiveOrRecycle
            | TrashPolicy::WorkbuddyDeferred
            | TrashPolicy::ClaudeDesktopDynamic => {
                helpers::readonly_recycle_eligible(self.agent, rel_path)
            }
        }
    }

    fn classify_effect(&self, root: &Path, rel_path: &Path) -> TrashEffect {
        if !self.is_native_eligible(rel_path) {
            return TrashEffect::VaryOnly;
        }
        match self.trash {
            TrashPolicy::NativeRecycleAlways | TrashPolicy::ReadonlyRecycleOrVaryOnly => {
                TrashEffect::NativeRecycle
            }
            TrashPolicy::NativeArchiveAlways => TrashEffect::NativeArchive,
            TrashPolicy::KimiArchiveOrRecycle => {
                if !helpers::is_packed_path(rel_path) {
                    TrashEffect::NativeArchive
                } else {
                    TrashEffect::NativeRecycle
                }
            }
            TrashPolicy::WorkbuddyDeferred => TrashEffect::WorkbuddyDeferred,
            TrashPolicy::ClaudeDesktopDynamic => {
                helpers::classify_claude_desktop_effect(root, rel_path)
            }
            TrashPolicy::OpenCodeDynamic => {
                if rel_path.starts_with("storage/session") {
                    TrashEffect::NativeRecycle
                } else {
                    TrashEffect::VaryOnly
                }
            }
            TrashPolicy::HermesDynamic => {
                if rel_path.starts_with("sessions")
                    && matches!(
                        root.join("state.db").symlink_metadata(),
                        Err(err) if err.kind() == ErrorKind::NotFound
                    )
                {
                    TrashEffect::NativeRecycle
                } else {
                    TrashEffect::VaryOnly
                }
            }
            TrashPolicy::VaryOnly => TrashEffect::VaryOnly,
        }
    }

    fn uses_root_digest_index_scope(&self) -> bool {
        self.root_digest_index_scope
    }
}

/// Build the complete history & dual-delete registry covering all 22 [`HistoryAgent::ALL`] identities.
pub fn build_history_registry() -> HistoryPluginRegistry {
    use HistoryScanStrategy::{ReadonlyRecentEntries as Readonly, WalkNativeRoots as Walk};
    use TrashPolicy::*;

    let specs = [
        (AgentId::Codex, HistoryAgent::Codex, true, Walk, NativeRecycleAlways, false),
        (AgentId::Claude, HistoryAgent::Claude, true, Walk, NativeRecycleAlways, false),
        (AgentId::OpenCode, HistoryAgent::Opencode, true, Walk, OpenCodeDynamic, false),
        (AgentId::GrokBuild, HistoryAgent::Grok, true, Walk, NativeRecycleAlways, false),
        (AgentId::Pi, HistoryAgent::Pi, true, Walk, NativeRecycleAlways, false),
        (AgentId::Omp, HistoryAgent::Omp, true, Walk, NativeRecycleAlways, false),
        (AgentId::ClaudeDesktop, HistoryAgent::ClaudeDesktop, false, Readonly, ClaudeDesktopDynamic, false),
        (AgentId::Gemini, HistoryAgent::Gemini, false, Readonly, NativeRecycleAlways, false),
        (AgentId::Hermes, HistoryAgent::Hermes, false, Readonly, HermesDynamic, false),
        (AgentId::OpenClaw, HistoryAgent::Openclaw, false, Readonly, VaryOnly, false),
        (AgentId::Qoder, HistoryAgent::Qoder, false, Readonly, ReadonlyRecycleOrVaryOnly, false),
        (AgentId::WorkBuddy, HistoryAgent::Workbuddy, false, Readonly, WorkbuddyDeferred, false),
        (AgentId::WorkBuddyAi, HistoryAgent::WorkbuddyAi, false, Readonly, WorkbuddyDeferred, false),
        (AgentId::Trae, HistoryAgent::Trae, false, Readonly, VaryOnly, false),
        (AgentId::TraeIntl, HistoryAgent::TraeIntl, false, Readonly, VaryOnly, false),
        (AgentId::DeepSeekHarness, HistoryAgent::DeepseekHarness, false, Readonly, ReadonlyRecycleOrVaryOnly, false),
        (AgentId::DoubaoWork, HistoryAgent::DoubaoWork, false, Readonly, ReadonlyRecycleOrVaryOnly, false),
        (AgentId::Kimi, HistoryAgent::Kimi, false, Readonly, KimiArchiveOrRecycle, false),
        (AgentId::Qwen, HistoryAgent::Qwen, false, Readonly, NativeRecycleAlways, false),
        (AgentId::ZCode, HistoryAgent::Zcode, false, Readonly, NativeArchiveAlways, true),
        (AgentId::T3Code, HistoryAgent::T3code, false, Readonly, ReadonlyRecycleOrVaryOnly, false),
        (AgentId::BosAgent, HistoryAgent::Bosagent, false, Walk, ReadonlyRecycleOrVaryOnly, false),
    ];

    let mut registry = HistoryPluginRegistry::new();
    for (id, agent, handoff, scan, trash, root_digest_index_scope) in specs {
        let _ = registry.register(Arc::new(DeclarativeHistoryPlugin {
            id,
            agent,
            handoff,
            scan,
            trash,
            root_digest_index_scope,
        }));
    }
    registry
}

/// Install the process-wide [`HistoryPluginRegistry`] once at startup (or in tests).
pub fn ensure_history_installed() -> &'static HistoryPluginRegistry {
    install_global_history_registry(build_history_registry())
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use varyai_agent_spec::AgentId;
    use varyai_session_history::plugin::{HistoryAgent, HistoryScanStrategy, TrashEffect};

    use super::build_history_registry;

    #[test]
    fn history_registry_covers_all_22_history_agents_and_dynamic_trash_policies() {
        let registry = build_history_registry();
        assert_eq!(registry.len(), HistoryAgent::ALL.len());

        for agent in HistoryAgent::ALL {
            let plugin = registry
                .get_for_agent(agent)
                .unwrap_or_else(|| panic!("missing history plugin for {:?}", agent));
            assert_eq!(plugin.id(), agent.agent_id());
        }
        assert!(registry.get(AgentId::Glm).is_none());

        let temp = tempfile::tempdir().expect("tempdir");

        // OpenCode: legacy storage/session recycles, SQLite rows stay VaryOnly.
        let opencode = registry.get(AgentId::OpenCode).unwrap().session_trash();
        assert_eq!(
            opencode.classify_effect(temp.path(), Path::new("storage/session/a.json")),
            TrashEffect::NativeRecycle
        );
        assert_eq!(
            opencode.classify_effect(temp.path(), Path::new("opencode.db/123")),
            TrashEffect::VaryOnly
        );

        // Hermes: sessions/ recycles when state.db absent, VaryOnly when state.db exists.
        let hermes = registry.get(AgentId::Hermes).unwrap().session_trash();
        assert_eq!(
            hermes.classify_effect(temp.path(), Path::new("sessions/s1.jsonl")),
            TrashEffect::NativeRecycle
        );
        std::fs::write(temp.path().join("state.db"), b"").expect("write state.db");
        assert_eq!(
            hermes.classify_effect(temp.path(), Path::new("sessions/s1.jsonl")),
            TrashEffect::VaryOnly
        );

        // ZCode uses root-digest index scope across transcript permission upgrades.
        assert!(
            registry
                .get(AgentId::ZCode)
                .unwrap()
                .session_trash()
                .uses_root_digest_index_scope()
        );
        assert!(
            !registry
                .get(AgentId::Claude)
                .unwrap()
                .session_trash()
                .uses_root_digest_index_scope()
        );

        // WalkNativeRoots vs ReadonlyRecentEntries scan strategy parity.
        assert_eq!(
            registry
                .get(AgentId::BosAgent)
                .unwrap()
                .history_read()
                .redaction_scan_strategy(),
            HistoryScanStrategy::WalkNativeRoots
        );
        assert_eq!(
            registry
                .get(AgentId::OpenClaw)
                .unwrap()
                .history_read()
                .redaction_scan_strategy(),
            HistoryScanStrategy::ReadonlyRecentEntries
        );
    }
}

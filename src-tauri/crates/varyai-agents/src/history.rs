//! History-read and session dual-delete (trash) plugins for all 22 history-capable Agents.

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
    KimiArchiveOrRecycle,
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
            TrashPolicy::NativeRecycleAlways => true,
            TrashPolicy::VaryOnly => false,
            TrashPolicy::ReadonlyRecycleOrVaryOnly | TrashPolicy::KimiArchiveOrRecycle => {
                helpers::readonly_recycle_eligible(self.agent, rel_path)
            }
        }
    }

    fn classify_effect(&self, _root: &Path, rel_path: &Path) -> TrashEffect {
        if !self.is_native_eligible(rel_path) {
            return TrashEffect::VaryOnly;
        }
        match self.trash {
            TrashPolicy::NativeRecycleAlways | TrashPolicy::ReadonlyRecycleOrVaryOnly => {
                TrashEffect::NativeRecycle
            }
            TrashPolicy::KimiArchiveOrRecycle => {
                if !helpers::is_packed_path(rel_path) {
                    TrashEffect::NativeArchive
                } else {
                    TrashEffect::NativeRecycle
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
        (AgentId::OpenCode, HistoryAgent::Opencode, true, Walk, VaryOnly, false),
        (AgentId::GrokBuild, HistoryAgent::Grok, true, Walk, NativeRecycleAlways, false),
        (AgentId::Pi, HistoryAgent::Pi, true, Walk, NativeRecycleAlways, false),
        (AgentId::Omp, HistoryAgent::Omp, true, Walk, NativeRecycleAlways, false),
        (AgentId::ClaudeDesktop, HistoryAgent::ClaudeDesktop, false, Readonly, VaryOnly, false),
        (AgentId::Gemini, HistoryAgent::Gemini, false, Readonly, NativeRecycleAlways, false),
        (AgentId::Hermes, HistoryAgent::Hermes, false, Readonly, VaryOnly, false),
        (AgentId::OpenClaw, HistoryAgent::Openclaw, false, Readonly, VaryOnly, false),
        (AgentId::Qoder, HistoryAgent::Qoder, false, Readonly, VaryOnly, false),
        (AgentId::WorkBuddy, HistoryAgent::Workbuddy, false, Readonly, VaryOnly, false),
        (AgentId::WorkBuddyAi, HistoryAgent::WorkbuddyAi, false, Readonly, VaryOnly, false),
        (AgentId::Trae, HistoryAgent::Trae, false, Readonly, VaryOnly, false),
        (AgentId::TraeIntl, HistoryAgent::TraeIntl, false, Readonly, VaryOnly, false),
        (AgentId::DeepSeekHarness, HistoryAgent::DeepseekHarness, false, Readonly, ReadonlyRecycleOrVaryOnly, false),
        (AgentId::DoubaoWork, HistoryAgent::DoubaoWork, false, Readonly, VaryOnly, false),
        (AgentId::Kimi, HistoryAgent::Kimi, false, Readonly, KimiArchiveOrRecycle, false),
        (AgentId::Qwen, HistoryAgent::Qwen, false, Readonly, NativeRecycleAlways, false),
        (AgentId::ZCode, HistoryAgent::Zcode, false, Readonly, VaryOnly, true),
        (AgentId::T3Code, HistoryAgent::T3code, false, Readonly, VaryOnly, false),
        (AgentId::BosAgent, HistoryAgent::Bosagent, false, Walk, VaryOnly, false),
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
    fn history_registry_covers_all_22_history_agents_and_trash_policies() {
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

        // All partial/conditional/format-dependent agents stay VaryOnly across every path.
        for (id, sample_paths) in [
            (
                AgentId::OpenCode,
                &["storage/session/a.json", "opencode.db/123"][..],
            ),
            (AgentId::Hermes, &["sessions/s1.jsonl", "state.db"][..]),
            (
                AgentId::ClaudeDesktop,
                &[
                    "claude-code-sessions/a/b/local_1.json",
                    "local-agent-mode-sessions/a/b/local_1.json",
                ][..],
            ),
            (AgentId::WorkBuddy, &["projects/demo/s1.jsonl"][..]),
            (AgentId::WorkBuddyAi, &["projects/demo/s1.jsonl"][..]),
            (AgentId::Qoder, &["projects/demo/transcript/s1.jsonl"][..]),
            (AgentId::ZCode, &["tasks-index.sqlite"][..]),
            (AgentId::OpenClaw, &["sessions/s1.jsonl"][..]),
            (AgentId::DoubaoWork, &["threads/s1.json"][..]),
            (AgentId::Trae, &["sessions/s1.json"][..]),
            (AgentId::TraeIntl, &["sessions/s1.json"][..]),
            (AgentId::T3Code, &["sessions/s1.json"][..]),
            (AgentId::BosAgent, &["sessions/s1.jsonl"][..]),
        ] {
            let trash = registry.get(id).unwrap().session_trash();
            for path in sample_paths {
                assert_eq!(
                    trash.classify_effect(temp.path(), Path::new(path)),
                    TrashEffect::VaryOnly,
                    "expected VaryOnly for {id:?} path={path}"
                );
            }
        }

        // Native-supported agents preserve native recycle/archive semantics.
        for id in [
            AgentId::Claude,
            AgentId::Codex,
            AgentId::Gemini,
            AgentId::GrokBuild,
            AgentId::Pi,
            AgentId::Omp,
            AgentId::Qwen,
        ] {
            assert_eq!(
                registry
                    .get(id)
                    .unwrap()
                    .session_trash()
                    .classify_effect(temp.path(), Path::new("sessions/s1.jsonl")),
                TrashEffect::NativeRecycle,
                "expected NativeRecycle for {id:?}"
            );
        }

        // ZCode uses root-digest index scope across transcript permission upgrades.
        assert!(registry
            .get(AgentId::ZCode)
            .unwrap()
            .session_trash()
            .uses_root_digest_index_scope());
        assert!(!registry
            .get(AgentId::Claude)
            .unwrap()
            .session_trash()
            .uses_root_digest_index_scope());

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

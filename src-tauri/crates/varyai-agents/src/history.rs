//! History-read and session dual-delete (trash) plugins for all 22 history-capable Agents.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use varyai_agent_spec::AgentId;
use varyai_session_history::plugin::helpers;
use varyai_session_history::plugin::{
    install_global_history_registry, HistoryAgent, HistoryAgentPlugin, HistoryPluginRegistry,
    HistoryReadAdapter, HistoryScanStrategy, SessionTrashAdapter, TrashEffect,
};

use crate::{claude, codex, deepseek_harness, gemini, grokbuild, kimi, omp, pi, qoder, qwen};

/// Shared VaryAI-only trash adapter for Agents that never delete native session files.
struct VaryOnlyTrashAdapter {
    root_digest_index_scope: bool,
}

impl SessionTrashAdapter for VaryOnlyTrashAdapter {
    fn is_vary_only(&self) -> bool {
        true
    }

    fn is_native_eligible(&self, _rel_path: &Path) -> bool {
        false
    }

    fn classify_effect(&self, _root: &Path, _rel_path: &Path) -> TrashEffect {
        TrashEffect::VaryOnly
    }

    fn uses_root_digest_index_scope(&self) -> bool {
        self.root_digest_index_scope
    }
}

struct AgentHistoryPlugin {
    id: AgentId,
    agent: HistoryAgent,
    handoff: bool,
    scan: HistoryScanStrategy,
    trash: Box<dyn SessionTrashAdapter>,
}

impl HistoryAgentPlugin for AgentHistoryPlugin {
    fn id(&self) -> AgentId {
        self.id
    }

    fn history_read(&self) -> &dyn HistoryReadAdapter {
        self
    }

    fn session_trash(&self) -> &dyn SessionTrashAdapter {
        self.trash.as_ref()
    }
}

impl HistoryReadAdapter for AgentHistoryPlugin {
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

fn vary_only(root_digest_index_scope: bool) -> Box<dyn SessionTrashAdapter> {
    Box::new(VaryOnlyTrashAdapter {
        root_digest_index_scope,
    })
}

type HistoryPluginSpec = (
    AgentId,
    HistoryAgent,
    bool,
    HistoryScanStrategy,
    Box<dyn SessionTrashAdapter>,
);

/// Build the complete history & dual-delete registry covering all 22 [`HistoryAgent::ALL`] identities.
pub fn build_history_registry() -> HistoryPluginRegistry {
    use HistoryScanStrategy::{ReadonlyRecentEntries as Readonly, WalkNativeRoots as Walk};

    let specs: [HistoryPluginSpec; 22] = [
        (
            AgentId::Codex,
            HistoryAgent::Codex,
            true,
            Walk,
            Box::new(codex::trash::CodexTrashAdapter),
        ),
        (
            AgentId::Claude,
            HistoryAgent::Claude,
            true,
            Walk,
            Box::new(claude::trash::ClaudeTrashAdapter),
        ),
        (
            AgentId::OpenCode,
            HistoryAgent::Opencode,
            true,
            Walk,
            vary_only(false),
        ),
        (
            AgentId::GrokBuild,
            HistoryAgent::Grok,
            true,
            Walk,
            Box::new(grokbuild::trash::GrokBuildTrashAdapter),
        ),
        (
            AgentId::Pi,
            HistoryAgent::Pi,
            true,
            Walk,
            Box::new(pi::trash::PiTrashAdapter),
        ),
        (
            AgentId::Omp,
            HistoryAgent::Omp,
            true,
            Walk,
            Box::new(omp::trash::OmpTrashAdapter),
        ),
        (
            AgentId::ClaudeDesktop,
            HistoryAgent::ClaudeDesktop,
            false,
            Readonly,
            vary_only(false),
        ),
        (
            AgentId::Gemini,
            HistoryAgent::Gemini,
            false,
            Readonly,
            Box::new(gemini::trash::GeminiTrashAdapter),
        ),
        (
            AgentId::Hermes,
            HistoryAgent::Hermes,
            false,
            Readonly,
            vary_only(false),
        ),
        (
            AgentId::OpenClaw,
            HistoryAgent::Openclaw,
            false,
            Readonly,
            vary_only(false),
        ),
        (
            AgentId::Qoder,
            HistoryAgent::Qoder,
            false,
            Readonly,
            Box::new(qoder::trash::QoderTrashAdapter),
        ),
        (
            AgentId::WorkBuddy,
            HistoryAgent::Workbuddy,
            false,
            Readonly,
            vary_only(false),
        ),
        (
            AgentId::WorkBuddyAi,
            HistoryAgent::WorkbuddyAi,
            false,
            Readonly,
            vary_only(false),
        ),
        (
            AgentId::Trae,
            HistoryAgent::Trae,
            false,
            Readonly,
            vary_only(false),
        ),
        (
            AgentId::TraeIntl,
            HistoryAgent::TraeIntl,
            false,
            Readonly,
            vary_only(false),
        ),
        (
            AgentId::DeepSeekHarness,
            HistoryAgent::DeepseekHarness,
            false,
            Readonly,
            Box::new(deepseek_harness::trash::DeepSeekHarnessTrashAdapter),
        ),
        (
            AgentId::DoubaoWork,
            HistoryAgent::DoubaoWork,
            false,
            Readonly,
            vary_only(false),
        ),
        (
            AgentId::Kimi,
            HistoryAgent::Kimi,
            false,
            Readonly,
            Box::new(kimi::trash::KimiTrashAdapter),
        ),
        (
            AgentId::Qwen,
            HistoryAgent::Qwen,
            false,
            Readonly,
            Box::new(qwen::trash::QwenTrashAdapter),
        ),
        (
            AgentId::ZCode,
            HistoryAgent::Zcode,
            false,
            Readonly,
            vary_only(true),
        ),
        (
            AgentId::T3Code,
            HistoryAgent::T3code,
            false,
            Readonly,
            vary_only(false),
        ),
        (
            AgentId::BosAgent,
            HistoryAgent::Bosagent,
            false,
            Walk,
            vary_only(false),
        ),
    ];

    let mut registry = HistoryPluginRegistry::new();
    for (id, agent, handoff, scan, trash) in specs {
        let _ = registry.register(Arc::new(AgentHistoryPlugin {
            id,
            agent,
            handoff,
            scan,
            trash,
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
        assert!(registry.get(AgentId::Glm).is_none());

        for agent in HistoryAgent::ALL {
            let plugin = registry
                .get_for_agent(agent)
                .unwrap_or_else(|| panic!("missing history plugin for {:?}", agent));
            assert_eq!(plugin.id(), agent.agent_id());
        }

        let temp = tempfile::tempdir().expect("tempdir");

        assert!(registry
            .get(AgentId::Codex)
            .unwrap()
            .history_read()
            .supports_handoff());
        assert_eq!(
            registry
                .get(AgentId::Codex)
                .unwrap()
                .history_read()
                .redaction_scan_strategy(),
            HistoryScanStrategy::WalkNativeRoots
        );
        assert!(registry
            .get(AgentId::ZCode)
            .unwrap()
            .session_trash()
            .uses_root_digest_index_scope());
        assert!(!registry
            .get(AgentId::Codex)
            .unwrap()
            .session_trash()
            .uses_root_digest_index_scope());

        // Native-supported agents preserve their per-Agent trash adapters.
        for id in [
            AgentId::Claude,
            AgentId::Codex,
            AgentId::Gemini,
            AgentId::GrokBuild,
            AgentId::Pi,
            AgentId::Omp,
            AgentId::Qwen,
        ] {
            let trash = registry.get(id).unwrap().session_trash();
            assert!(!trash.is_vary_only(), "{id} should not be VaryOnly");
            assert_eq!(
                trash.classify_effect(temp.path(), Path::new("session.jsonl")),
                TrashEffect::NativeRecycle,
                "{id} should classify as NativeRecycle"
            );
        }
        assert_eq!(
            registry
                .get(AgentId::Kimi)
                .unwrap()
                .session_trash()
                .classify_effect(temp.path(), Path::new("sessions/work/s1/state.json")),
            TrashEffect::NativeArchive
        );
        assert_eq!(
            registry
                .get(AgentId::Kimi)
                .unwrap()
                .session_trash()
                .classify_effect(temp.path(), Path::new("sessions/work/s1/state.json.zst")),
            TrashEffect::NativeRecycle
        );
        assert_eq!(
            registry
                .get(AgentId::DeepSeekHarness)
                .unwrap()
                .session_trash()
                .classify_effect(
                    temp.path(),
                    Path::new("sessions/p/session-1/session.jsonl")
                ),
            TrashEffect::NativeRecycle
        );

        // Partial/conditional and unsupported agents all classify as VaryOnly across every path format.
        for (id, sample) in [
            (AgentId::OpenCode, "storage/session/project/ses_demo.json"),
            (AgentId::OpenCode, "opencode.db/session/ses_demo"),
            (AgentId::Hermes, "sessions/session_demo.json"),
            (AgentId::Hermes, "state.db"),
            (
                AgentId::ClaudeDesktop,
                "claude-code-sessions/acct/org/local_demo.json",
            ),
            (AgentId::WorkBuddy, "workbuddy.db"),
            (AgentId::WorkBuddy, "projects/p/id.jsonl"),
            (AgentId::WorkBuddyAi, "workbuddy.db"),
            (AgentId::Qoder, "projects/p/transcript/id.jsonl"),
            (AgentId::ZCode, "tasks-index.sqlite"),
            (AgentId::OpenClaw, "agents/main/sessions/demo.jsonl"),
            (AgentId::DoubaoWork, "trajectory.jsonl"),
            (AgentId::Trae, "logs/demo.log"),
            (AgentId::TraeIntl, "logs/demo.log"),
            (AgentId::T3Code, "state.sqlite"),
            (AgentId::BosAgent, "runtime/sessions/demo.jsonl"),
        ] {
            let trash = registry.get(id).unwrap().session_trash();
            assert!(trash.is_vary_only(), "{id} should be VaryOnly");
            assert!(!trash.is_native_eligible(Path::new(sample)), "{id}");
            assert_eq!(
                trash.classify_effect(temp.path(), Path::new(sample)),
                TrashEffect::VaryOnly,
                "{id} ({sample}) must classify as VaryOnly"
            );
        }
    }
}

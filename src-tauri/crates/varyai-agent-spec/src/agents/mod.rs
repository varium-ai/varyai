//! Single-file-per-Agent static specifications and security metadata.
//!
//! Adding a variant to [`AgentId`] requires adding a matching module here and
//! an exhaustive arm in [`security_by_id`], ensuring catalog metadata and
//! security/tool-risk declarations cannot drift apart silently.

use crate::{AgentId, AgentSpec, SecurityAuditSpec};

mod bosagent;
mod claude;
mod claude_desktop;
mod codex;
mod deepseek_harness;
mod doubaowork;
mod gemini;
mod glm;
mod grokbuild;
mod hermes;
mod kimi;
mod omp;
mod openclaw;
mod opencode;
mod pi;
mod qoder;
mod qwen;
mod shared;
mod t3code;
mod trae;
mod trae_intl;
mod workbuddy;
mod workbuddy_ai;
mod zcode;

/// Complete authoritative catalog of every Agent known to Vary AI.
///
/// The order matches [`AgentId::ALL`].
pub const SPECS: &[AgentSpec] = &[
    claude::SPEC,
    claude_desktop::SPEC,
    codex::SPEC,
    gemini::SPEC,
    grokbuild::SPEC,
    opencode::SPEC,
    openclaw::SPEC,
    hermes::SPEC,
    pi::SPEC,
    omp::SPEC,
    workbuddy::SPEC,
    workbuddy_ai::SPEC,
    qoder::SPEC,
    doubaowork::SPEC,
    trae::SPEC,
    trae_intl::SPEC,
    kimi::SPEC,
    qwen::SPEC,
    zcode::SPEC,
    deepseek_harness::SPEC,
    glm::SPEC,
    t3code::SPEC,
    bosagent::SPEC,
];

/// Return all registered static Agent specifications.
pub fn all_specs() -> &'static [AgentSpec] {
    SPECS
}

/// Look up the static specification for an [`AgentId`].
pub fn spec_by_id(id: AgentId) -> &'static AgentSpec {
    let idx = id as usize;
    debug_assert_eq!(SPECS[idx].id, id);
    &SPECS[idx]
}

/// Exhaustive compile-time lookup for an Agent's static [`SecurityAuditSpec`].
pub const fn security_by_id(id: AgentId) -> SecurityAuditSpec {
    match id {
        AgentId::Claude => claude::SECURITY,
        AgentId::ClaudeDesktop => claude_desktop::SECURITY,
        AgentId::Codex => codex::SECURITY,
        AgentId::Gemini => gemini::SECURITY,
        AgentId::GrokBuild => grokbuild::SECURITY,
        AgentId::OpenCode => opencode::SECURITY,
        AgentId::OpenClaw => openclaw::SECURITY,
        AgentId::Hermes => hermes::SECURITY,
        AgentId::Pi => pi::SECURITY,
        AgentId::Omp => omp::SECURITY,
        AgentId::WorkBuddy => workbuddy::SECURITY,
        AgentId::WorkBuddyAi => workbuddy_ai::SECURITY,
        AgentId::Qoder => qoder::SECURITY,
        AgentId::DoubaoWork => doubaowork::SECURITY,
        AgentId::Trae => trae::SECURITY,
        AgentId::TraeIntl => trae_intl::SECURITY,
        AgentId::Kimi => kimi::SECURITY,
        AgentId::Qwen => qwen::SECURITY,
        AgentId::ZCode => zcode::SECURITY,
        AgentId::DeepSeekHarness => deepseek_harness::SECURITY,
        AgentId::Glm => glm::SECURITY,
        AgentId::T3Code => t3code::SECURITY,
        AgentId::BosAgent => bosagent::SECURITY,
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;
    use std::str::FromStr;

    use crate::{
        all_specs, spec_by_id, AgentFlags, AgentId, AgentLifecycle, AgentManifest, AgentMap,
        ModelControlMode, PluginError, PluginErrorKind,
    };

    #[test]
    fn specs_cover_every_agent_id_in_exact_order_and_without_duplicates() {
        assert_eq!(all_specs().len(), AgentId::ALL.len());
        let mut seen_ids = HashSet::new();
        let mut seen_names = HashSet::new();
        for (idx, &id) in AgentId::ALL.iter().enumerate() {
            let spec = &all_specs()[idx];
            assert_eq!(spec.id, id);
            assert_eq!(spec_by_id(id).id, id);
            assert!(seen_ids.insert(id));
            assert!(seen_names.insert(id.as_str()));
            assert_eq!(AgentId::parse(id.as_str()), Some(id));
            assert_eq!(AgentId::from_str(id.as_str()).unwrap(), id);
            for &alias in spec.aliases {
                assert_eq!(AgentId::parse(alias), Some(id));
            }
        }
    }

    #[test]
    fn desktop_restart_agents_define_both_macos_and_windows_identities() {
        for spec in all_specs() {
            if spec.capabilities.desktop_restart {
                let desktop = spec
                    .desktop
                    .expect("desktop_restart requires DesktopIdentitySpec");
                assert!(
                    !desktop.macos_bundle_ids.is_empty(),
                    "{} missing macOS bundle IDs",
                    spec.id
                );
                assert!(
                    !desktop.windows_layouts.is_empty(),
                    "{} missing Windows layouts",
                    spec.id
                );
                assert!(
                    !desktop.windows_process_names.is_empty(),
                    "{} missing Windows process names",
                    spec.id
                );
                for &(_, exe) in desktop.windows_layouts {
                    assert!(
                        desktop
                            .windows_process_names
                            .iter()
                            .any(|name| name.eq_ignore_ascii_case(exe)),
                        "{} windows_process_names missing layout executable {exe}",
                        spec.id
                    );
                }
            }
            if spec.capabilities.default_model == ModelControlMode::DesktopHelper {
                let desktop = spec
                    .desktop
                    .expect("DesktopHelper requires DesktopIdentitySpec");
                assert!(
                    !desktop.launch_arguments.is_empty(),
                    "{} DesktopHelper missing loopback launch arguments",
                    spec.id
                );
            }
        }
    }

    #[test]
    fn lifecycle_partitions_are_explicit() {
        assert_eq!(AgentId::Omp.lifecycle(), AgentLifecycle::HistoryOnly);
        assert_eq!(AgentId::Glm.lifecycle(), AgentLifecycle::LegacyReadOnly);
        assert!(!AgentId::Glm.spec().capabilities.history_read);
        assert!(AgentId::Omp.spec().capabilities.history_read);
        assert_eq!(
            all_specs()
                .iter()
                .filter(|spec| spec.lifecycle == AgentLifecycle::Active)
                .count(),
            21
        );
    }

    #[test]
    fn removed_cursor_identifiers_are_rejected() {
        for removed in ["cursor", "cursor-cli", "cursor-agent", "", "unknown"] {
            assert_eq!(AgentId::parse(removed), None);
            assert!(AgentId::from_str(removed).is_err());
        }
    }

    #[test]
    fn agent_flags_round_trip_flat_json_and_accept_legacy_aliases() {
        let legacy = serde_json::json!({
            "claude": true,
            "claudeDesktop": true,
            "grok": true,
            "trae-intl": false,
            "qoder-cn": true,
            "unknown_future_field": true,
            "non_bool_ignored": "text"
        });
        let flags: AgentFlags = serde_json::from_value(legacy).expect("parse legacy flags");
        assert!(flags.get(AgentId::Claude));
        assert!(flags.get(AgentId::ClaudeDesktop));
        assert!(flags.get(AgentId::GrokBuild));
        assert!(!flags.get(AgentId::TraeIntl));
        assert!(flags.get(AgentId::Qoder));
        assert!(flags.any_enabled());

        let serialized = serde_json::to_value(&flags).expect("serialize flags");
        assert_eq!(serialized["claude"], true);
        assert_eq!(serialized["claude-desktop"], true);
        assert_eq!(serialized["grokbuild"], true);
        assert_eq!(serialized["trae-intl"], false);
        assert_eq!(serialized["qoder"], true);
        assert!(serialized.get("unknown_future_field").is_none());
    }

    #[test]
    fn agent_map_preserves_canonical_keys_and_skips_unknown_entries() {
        let input = serde_json::json!({
            "claude_desktop": "model-a",
            "deepseek_harness": "model-b",
            "retired-agent": "ignored"
        });
        let map: AgentMap<String> = serde_json::from_value(input).expect("parse map");
        assert_eq!(map.len(), 2);
        assert_eq!(
            map.get(AgentId::ClaudeDesktop).map(String::as_str),
            Some("model-a")
        );
        assert_eq!(
            map.get(AgentId::DeepSeekHarness).map(String::as_str),
            Some("model-b")
        );
        let output = serde_json::to_value(&map).expect("serialize map");
        assert_eq!(output["claude-desktop"], "model-a");
        assert_eq!(output["deepseek-harness"], "model-b");
    }

    #[test]
    fn manifests_serialize_cleanly_for_all_agents() {
        let manifests: Vec<AgentManifest> = all_specs().iter().map(AgentManifest::from).collect();
        assert_eq!(manifests.len(), AgentId::ALL.len());
        let json = serde_json::to_value(&manifests).expect("serialize manifests");
        assert!(json.is_array());
    }

    #[test]
    fn plugin_errors_expose_only_sanitized_keys() {
        let err = PluginError::with_reason(PluginErrorKind::Conflict, "owned_field_modified");
        assert_eq!(err.i18n_key(), "agentConnections.conflict");
        assert!(!err.kind.is_retryable());
        assert!(PluginErrorKind::BridgePending.is_retryable());
    }

    #[test]
    fn trash_default_partitions_native_and_vary_only_agents() {
        use crate::TrashEffectKind;

        let native_recycle = [
            AgentId::Claude,
            AgentId::Codex,
            AgentId::Gemini,
            AgentId::GrokBuild,
            AgentId::Pi,
            AgentId::Omp,
            AgentId::Qwen,
            AgentId::DeepSeekHarness,
        ];
        let native_archive = [AgentId::Kimi];
        let vary_only = [
            AgentId::ClaudeDesktop,
            AgentId::OpenCode,
            AgentId::OpenClaw,
            AgentId::Hermes,
            AgentId::WorkBuddy,
            AgentId::WorkBuddyAi,
            AgentId::Qoder,
            AgentId::DoubaoWork,
            AgentId::Trae,
            AgentId::TraeIntl,
            AgentId::ZCode,
            AgentId::T3Code,
            AgentId::BosAgent,
        ];

        for id in native_recycle {
            assert_eq!(
                spec_by_id(id).capabilities.trash_default,
                TrashEffectKind::NativeRecycle,
                "{id} should default to NativeRecycle"
            );
        }
        for id in native_archive {
            assert_eq!(
                spec_by_id(id).capabilities.trash_default,
                TrashEffectKind::NativeArchive,
                "{id} should default to NativeArchive"
            );
        }
        for id in vary_only {
            assert_eq!(
                spec_by_id(id).capabilities.trash_default,
                TrashEffectKind::VaryOnly,
                "{id} should default to VaryOnly"
            );
        }
        assert_eq!(
            spec_by_id(AgentId::Glm).capabilities.trash_default,
            TrashEffectKind::Unsupported
        );
    }
}

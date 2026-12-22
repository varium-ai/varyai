use std::collections::HashMap;
use std::sync::Arc;
use std::time::Instant;

use serde_json::json;
use serial_test::serial;
use varyai_agent_spec::{IntegrationKind, ModelControlMode};
use varyai_backend::agent_plugin::{global_registry, AgentRegistry};
use varyai_backend::proxy::intent::{Menu, MenuModel, Session, Target};
use varyai_backend::services::agent_connections::{native, Manager};
use varyai_backend::services::intent_routing::RoutingGroup as Group;

struct EnvGuard(Vec<(&'static str, Option<std::ffi::OsString>)>);

impl EnvGuard {
    fn set(vars: &[(&'static str, &std::path::Path)]) -> Self {
        let saved = vars
            .iter()
            .map(|(key, _)| (*key, std::env::var_os(key)))
            .collect();
        for (key, path) in vars {
            std::env::set_var(key, path);
        }
        Self(saved)
    }
}

impl Drop for EnvGuard {
    fn drop(&mut self) {
        for (key, value) in self.0.drain(..) {
            match value {
                Some(value) => std::env::set_var(key, value),
                None => std::env::remove_var(key),
            }
        }
        let _ = varyai_backend::settings::reload_settings();
    }
}

fn synthetic_menu() -> Menu {
    let group: Group = serde_json::from_value(json!({
        "id": "vary-auto/fixture",
        "modelAlias": "vary-auto/fixture",
        "name": "Fixture",
        "revision": 0,
        "enabled": true,
        "members": [],
        "defaultMemberId": "a",
        "fallbackMemberIds": [],
        "intentRecognitionEnabled": false,
        "classifierTarget": null,
        "classificationBudgetMs": 2000,
        "rules": []
    }))
    .expect("synthetic group");
    let alias = group.alias();
    let target = Target {
        provider_id: "fixture".into(),
        model: "exact".into(),
        upstream: None,
        effort: Default::default(),
        url: "http://127.0.0.1:1/responses".parse().expect("fixture url"),
        headers: Default::default(),
        official: false,
        credentials: None,
        scheduling: Arc::default(),
        fixed_effort: None,
    };
    Menu {
        token: String::new(),
        models: HashMap::from([(
            alias.clone(),
            MenuModel {
                alias: alias.clone(),
                label: "Fixture".into(),
                description: "VaryAI routing group",
                order: 0,
            },
        )]),
        default_model: Some(alias.clone()),
        omitted_entries: 0,
        context_settings: Default::default(),
        groups: HashMap::from([(
            alias,
            Arc::new(Session {
                group,
                targets: vec![target],
                classifier: None,
                client: reqwest::Client::new(),
                created: Instant::now(),
                bindings: Arc::default(),
            }),
        )]),
    }
}

#[test]
fn registered_plugins_satisfy_manifest_and_cross_platform_conformance() {
    super::support::ensure_test_home();
    let registry = varyai_agents::build_registry();
    assert_eq!(
        registry.len(),
        varyai_agent_spec::AgentId::ALL.len(),
        "every canonical AgentId must have a registered plugin"
    );

    for plugin in registry.all() {
        let spec = plugin.spec();
        assert_eq!(spec.id, plugin.id());

        match spec.capabilities.integration {
            IntegrationKind::None => {
                assert!(
                    plugin.integration().is_none(),
                    "{} declares IntegrationKind::None but returned Some(integration)",
                    spec.id
                );
            }
            expected_kind => {
                let adapter = plugin.integration().unwrap_or_else(|| {
                    panic!(
                        "{} declares {:?} but returned None for integration()",
                        spec.id, expected_kind
                    )
                });
                assert_eq!(
                    adapter.kind(),
                    expected_kind,
                    "integration kind mismatch for {}",
                    spec.id
                );
            }
        }

        match spec.capabilities.default_model {
            ModelControlMode::Unsupported => {
                assert!(
                    plugin.default_model().is_none(),
                    "{} declares Unsupported default_model but returned Some",
                    spec.id
                );
            }
            expected_mode => {
                let adapter = plugin.default_model().unwrap_or_else(|| {
                    panic!(
                        "{} declares {:?} but returned None for default_model()",
                        spec.id, expected_mode
                    )
                });
                assert_eq!(
                    adapter.mode(),
                    expected_mode,
                    "default_model mode mismatch for {}",
                    spec.id
                );
                if expected_mode == ModelControlMode::DesktopHelper {
                    let helper = adapter.desktop_helper().unwrap_or_else(|| {
                        panic!("{} DesktopHelper must return Some(desktop_helper)", spec.id)
                    });
                    let expected_revision = match spec.id {
                        varyai_agent_spec::AgentId::Qoder => 2,
                        _ => 3,
                    };
                    assert_eq!(
                        helper.adapter_revision, expected_revision,
                        "desktop_helper adapter_revision mismatch for {}",
                        spec.id
                    );
                }
            }
        }

        if spec.capabilities.desktop_restart {
            let desktop = spec
                .desktop
                .expect("desktop_restart plugin must declare DesktopIdentitySpec");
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
        }

        assert_eq!(
            plugin.security_audit().session_label_prefix,
            spec.gateway.session_label_prefix,
            "security audit prefix mismatch for {}",
            spec.id
        );

        assert_eq!(
            plugin.mcp().is_some(),
            spec.capabilities.mcp,
            "MCP adapter presence must match spec.capabilities.mcp for {}",
            spec.id
        );

        let unsupported_desktop = spec.id == varyai_agent_spec::AgentId::ClaudeDesktop
            && !cfg!(any(target_os = "macos", windows));
        match spec.id {
            _ if unsupported_desktop => {
                assert!(plugin.config_dir().is_err());
                assert!(plugin.config_status().is_err());
            }
            varyai_agent_spec::AgentId::DoubaoWork | varyai_agent_spec::AgentId::Omp => {
                assert!(
                    plugin.config_dir().is_err(),
                    "{} must report no managed config dir",
                    spec.id
                );
            }
            _ => {
                let dir = plugin
                    .config_dir()
                    .unwrap_or_else(|err| panic!("{} config_dir() failed: {err}", spec.id));
                assert!(
                    !dir.as_os_str().is_empty(),
                    "{} config_dir() returned empty path",
                    spec.id
                );
            }
        }

        if spec.id != varyai_agent_spec::AgentId::Omp && !unsupported_desktop {
            assert!(
                plugin.config_status().is_ok(),
                "{} config_status() should succeed",
                spec.id
            );
        }

        let expected_prompt = match spec.id {
            varyai_agent_spec::AgentId::Claude => Some("CLAUDE.md"),
            varyai_agent_spec::AgentId::Codex
            | varyai_agent_spec::AgentId::GrokBuild
            | varyai_agent_spec::AgentId::OpenCode
            | varyai_agent_spec::AgentId::OpenClaw
            | varyai_agent_spec::AgentId::Pi => Some("AGENTS.md"),
            varyai_agent_spec::AgentId::Gemini => Some("GEMINI.md"),
            varyai_agent_spec::AgentId::Hermes => Some("SOUL.md"),
            _ => None,
        };
        assert_eq!(
            spec.prompt_filename(),
            expected_prompt,
            "prompt_filename mismatch for {}",
            spec.id
        );

        let expects_env_keywords = matches!(
            spec.id,
            varyai_agent_spec::AgentId::Claude
                | varyai_agent_spec::AgentId::Codex
                | varyai_agent_spec::AgentId::Gemini
                | varyai_agent_spec::AgentId::GrokBuild
        );
        assert_eq!(
            !spec.env_conflict_keywords().is_empty(),
            expects_env_keywords,
            "env_conflict_keywords mismatch for {}",
            spec.id
        );
    }

    assert!(varyai_agent_spec::AgentId::Codex
        .spec()
        .extensions
        .contains(&"codex-proxy-diagnostic"));
    assert!(varyai_agent_spec::AgentId::WorkBuddy
        .spec()
        .extensions
        .contains(&"workbuddy-checkin"));
    assert!(!varyai_agent_spec::AgentId::WorkBuddyAi
        .spec()
        .extensions
        .contains(&"workbuddy-checkin"));
    assert!(varyai_agent_spec::AgentId::ZCode
        .spec()
        .extensions
        .contains(&"default-model-unsupported"));
}

#[test]
fn registry_rejects_duplicate_plugin_registrations() {
    struct StubPlugin(varyai_agent_spec::AgentId);

    impl varyai_backend::agent_plugin::AgentPlugin for StubPlugin {
        fn id(&self) -> varyai_agent_spec::AgentId {
            self.0
        }
    }

    let mut registry = AgentRegistry::new();
    assert!(registry.is_empty());
    registry
        .register(Arc::new(StubPlugin(varyai_agent_spec::AgentId::Kimi)))
        .expect("first registration succeeds");
    assert_eq!(registry.len(), 1);
    assert!(registry.get_by_str("kimi").is_some());
    assert!(
        registry
            .register(Arc::new(StubPlugin(varyai_agent_spec::AgentId::Kimi)))
            .is_err(),
        "duplicate AgentId registration must fail"
    );
}

#[test]
#[serial]
fn pilot_kimi_strangler_fig_round_trip_preserves_user_config() {
    let _lock = super::support::test_mutex()
        .lock()
        .unwrap_or_else(|err| err.into_inner());
    super::support::ensure_test_home();

    let installed = varyai_agents::ensure_installed();
    assert!(global_registry().is_some());
    assert!(installed.get_by_str("kimi").is_some());

    let dir = tempfile::tempdir().expect("tempdir");
    let kimi_home = dir.path().join("kimi-home");
    std::fs::create_dir_all(&kimi_home).expect("create kimi home");
    let _env = EnvGuard::set(&[("KIMI_CODE_HOME", &kimi_home)]);
    varyai_backend::settings::reload_settings().expect("reload settings");

    let config_path = kimi_home.join("config.toml");
    let original = "# keep user comment\ntheme = \"light\"\ndefault_model = \"native-kimi\"\n";
    std::fs::write(&config_path, original).expect("write baseline kimi config");

    // Read-only native model observation dispatches through KimiPlugin.
    assert_eq!(
        native::starting_model("kimi").expect("observe native kimi model"),
        Some("native-kimi".to_owned())
    );

    let manager = Manager {
        root: dir.path().join("receipts"),
    };
    let menu = synthetic_menu();
    let alias = menu.default_model.clone().expect("default model");
    let origin = "http://127.0.0.1:9";

    let receipt = manager
        .build("kimi", &menu, origin, &alias)
        .expect("build kimi receipt via plugin");
    let token = receipt.token.clone();
    manager.install(receipt).expect("install kimi receipt");

    let status = manager.status("kimi").expect("kimi status");
    assert!(status.enabled);
    assert!(status.configured);
    assert_eq!(status.model.as_deref(), Some(alias.as_str()));

    let live_after_install =
        std::fs::read_to_string(&config_path).expect("read installed kimi config");
    assert!(live_after_install.contains("theme = \"light\""));
    assert!(live_after_install.contains(&token));

    // Idempotent refresh preserves selection via KimiPlugin::selection_paths.
    let refreshed = manager
        .refresh("kimi", &menu, origin)
        .expect("refresh kimi")
        .expect("refreshed receipt");
    assert_eq!(refreshed.model, alias);

    // Disconnect restores user's baseline config with zero leaked local tokens.
    manager.disconnect("kimi").expect("disconnect kimi");
    let restored = std::fs::read_to_string(&config_path).expect("read restored kimi config");
    assert_eq!(restored, original);
    assert!(!restored.contains(&token));
}

#[test]
#[serial]
fn pilot_workbuddy_dual_edition_round_trip_stays_isolated() {
    let _lock = super::support::test_mutex()
        .lock()
        .unwrap_or_else(|err| err.into_inner());
    super::support::reset_test_fs();

    let installed = varyai_agents::ensure_installed();
    assert!(installed.get_by_str("workbuddy").is_some());
    assert!(installed.get_by_str("workbuddy-ai").is_some());

    let cn_path = varyai_backend::workbuddy_config::get_workbuddy_config_path();
    let ai_path = varyai_backend::workbuddy_config::get_workbuddy_ai_config_path();
    std::fs::create_dir_all(cn_path.parent().expect("cn parent")).expect("create cn dir");
    std::fs::create_dir_all(ai_path.parent().expect("ai parent")).expect("create ai dir");

    let cn_original = r#"{"models":[{"id":"user-cn","name":"User CN"}]}"#;
    let ai_original = r#"{"models":[{"id":"user-ai","name":"User AI"}]}"#;
    std::fs::write(&cn_path, cn_original).expect("write cn baseline");
    std::fs::write(&ai_path, ai_original).expect("write ai baseline");

    let dir = tempfile::tempdir().expect("tempdir");
    let manager = Manager {
        root: dir.path().join("receipts"),
    };
    let menu = synthetic_menu();
    let alias = menu.default_model.clone().expect("default model");
    let origin = "http://127.0.0.1:9";

    let cn_receipt = manager
        .build("workbuddy", &menu, origin, &alias)
        .expect("build workbuddy via plugin");
    let cn_token = cn_receipt.token.clone();
    manager.install(cn_receipt).expect("install workbuddy");

    // Sibling edition remains untouched until explicitly connected.
    assert_eq!(
        std::fs::read_to_string(&ai_path).expect("read ai untouched"),
        ai_original
    );

    let ai_receipt = manager
        .build("workbuddy-ai", &menu, origin, &alias)
        .expect("build workbuddy-ai via plugin");
    let ai_token = ai_receipt.token.clone();
    manager.install(ai_receipt).expect("install workbuddy-ai");

    assert!(manager.status("workbuddy").expect("cn status").configured);
    assert!(
        manager
            .status("workbuddy-ai")
            .expect("ai status")
            .configured
    );

    let cn_live = std::fs::read_to_string(&cn_path).expect("read cn live");
    let ai_live = std::fs::read_to_string(&ai_path).expect("read ai live");
    assert!(cn_live.contains("user-cn") && cn_live.contains(&cn_token));
    assert!(!cn_live.contains(&ai_token));
    assert!(ai_live.contains("user-ai") && ai_live.contains(&ai_token));
    assert!(!ai_live.contains(&cn_token));

    // Disconnecting China edition restores CN baseline without disturbing International edition.
    manager.disconnect("workbuddy").expect("disconnect cn");
    assert_eq!(
        std::fs::read_to_string(&cn_path).expect("read cn restored"),
        cn_original
    );
    assert!(
        manager
            .status("workbuddy-ai")
            .expect("ai still configured")
            .configured
    );

    manager.disconnect("workbuddy-ai").expect("disconnect ai");
    assert_eq!(
        std::fs::read_to_string(&ai_path).expect("read ai restored"),
        ai_original
    );
}

#[test]
#[serial]
fn pilot_trae_dual_edition_bridge_status_stays_isolated() {
    let _lock = super::support::test_mutex()
        .lock()
        .unwrap_or_else(|err| err.into_inner());
    super::support::ensure_test_home();

    let registry = varyai_agents::ensure_installed();
    let dir = tempfile::tempdir().expect("tempdir");
    let manager = Manager {
        root: dir.path().join("receipts"),
    };

    for (app, expected_prefix) in [("trae", "trae_cn_"), ("trae-intl", "trae_")] {
        let plugin = registry
            .get_by_str(app)
            .unwrap_or_else(|| panic!("missing plugin for {app}"));
        let adapter = plugin.integration().expect("trae integration");
        assert!(adapter.uses_async_bridge_delivery());
        assert_eq!(
            plugin.security_audit().session_label_prefix,
            Some(expected_prefix)
        );
        let status = adapter.status(&manager, app).expect("trae bridge status");
        assert_eq!(status.app, app);
        assert!(!status.enabled);
        assert!(!status.configured);
    }
}

#[test]
#[serial]
fn wave_3a_standard_cli_plugins_round_trip_and_restore_cleanly() {
    let _lock = super::support::test_mutex()
        .lock()
        .unwrap_or_else(|err| err.into_inner());
    super::support::reset_test_fs();

    let registry = varyai_agents::ensure_installed();
    let dir = tempfile::tempdir().expect("tempdir");
    let hermes_home = dir.path().join("hermes-home");
    let pi_home = dir.path().join("pi-home");
    let qwen_home = dir.path().join("qwen-home");
    let t3code_home = dir.path().join("t3code-home");
    for path in [&hermes_home, &pi_home, &qwen_home, &t3code_home] {
        std::fs::create_dir_all(path).expect("create isolated agent home");
    }
    let _env = EnvGuard::set(&[
        ("HERMES_HOME", &hermes_home),
        ("PI_CODING_AGENT_DIR", &pi_home),
        ("QWEN_HOME", &qwen_home),
        ("T3CODE_HOME", &t3code_home),
    ]);
    varyai_backend::settings::reload_settings().expect("reload settings");

    let manager = Manager {
        root: dir.path().join("receipts"),
    };
    let menu = synthetic_menu();
    let alias = menu.default_model.clone().expect("default model");
    let origin = "http://127.0.0.1:9";

    for app in [
        "opencode",
        "openclaw",
        "hermes",
        "pi",
        "gemini",
        "grokbuild",
        "qwen",
        "zcode",
        "deepseek-harness",
        "t3code",
    ] {
        assert!(
            registry.get_by_str(app).is_some(),
            "wave 3A plugin '{app}' must be registered"
        );
        let receipt = manager
            .build(app, &menu, origin, &alias)
            .unwrap_or_else(|err| panic!("build {app} via plugin failed: {err}"));
        let expected_model = receipt.model.clone();
        manager
            .install(receipt)
            .unwrap_or_else(|err| panic!("install {app} failed: {err}"));

        let status = manager
            .status(app)
            .unwrap_or_else(|err| panic!("status {app} failed: {err}"));
        assert!(status.enabled, "{app} should be enabled");
        assert!(status.configured, "{app} should be configured");
        assert_eq!(
            status.model.as_deref(),
            Some(expected_model.as_str()),
            "{app} status model"
        );

        // Read-only native model observation dispatches through DefaultModelAdapter without error.
        let observed = native::starting_model(app)
            .unwrap_or_else(|err| panic!("observe native model for {app} failed: {err}"));
        assert!(
            observed.is_some(),
            "{app} should expose an observable starting model after install"
        );

        let refreshed = manager
            .refresh(app, &menu, origin)
            .unwrap_or_else(|err| panic!("refresh {app} failed: {err}"))
            .unwrap_or_else(|| panic!("refresh {app} returned None"));
        assert_eq!(refreshed.model, expected_model, "{app} refreshed model");

        manager
            .disconnect(app)
            .unwrap_or_else(|err| panic!("disconnect {app} failed: {err}"));
        let disconnected = manager
            .status(app)
            .unwrap_or_else(|err| panic!("disconnected status {app} failed: {err}"));
        assert!(!disconnected.enabled, "{app} should be disabled");
        assert!(!disconnected.configured, "{app} should be unconfigured");
    }
}

#[test]
#[serial]
fn wave_3b_and_3c_plugins_round_trip_and_observe_native_models() {
    let _lock = super::support::test_mutex()
        .lock()
        .unwrap_or_else(|err| err.into_inner());
    super::support::reset_test_fs();

    let registry = varyai_agents::ensure_installed();
    let dir = tempfile::tempdir().expect("tempdir");
    let manager = Manager {
        root: dir.path().join("receipts"),
    };
    let menu = synthetic_menu();
    let alias = menu.default_model.clone().expect("default model");
    let origin = "http://127.0.0.1:9";

    // Claude Code: observe native model -> install via ClaudePlugin -> refresh -> restore.
    let claude_path = varyai_backend::config::get_claude_settings_path();
    std::fs::create_dir_all(claude_path.parent().expect("claude dir")).expect("create claude dir");
    let claude_baseline = r#"{"model":"claude-sonnet-4-5","theme":"dark"}"#;
    std::fs::write(&claude_path, claude_baseline).expect("write claude baseline");
    assert_eq!(
        native::starting_model("claude").expect("observe claude native model"),
        Some("claude-sonnet-4-5".to_owned())
    );
    let claude_receipt = manager
        .build("claude", &menu, origin, &alias)
        .expect("build claude via ClaudePlugin");
    let claude_token = claude_receipt.token.clone();
    manager.install(claude_receipt).expect("install claude");
    let claude_status = manager.status("claude").expect("claude status");
    assert!(claude_status.enabled && claude_status.configured);
    assert_eq!(claude_status.model.as_deref(), Some(alias.as_str()));
    manager.disconnect("claude").expect("disconnect claude");
    let claude_restored = std::fs::read_to_string(&claude_path).expect("read restored claude");
    assert!(!claude_restored.contains(&claude_token));
    assert_eq!(
        native::starting_model("claude").expect("observe restored claude model"),
        Some("claude-sonnet-4-5".to_owned())
    );

    // Qoder CN: install via QoderPlugin -> verify status -> restore.
    let qoder_receipt = manager
        .build("qoder", &menu, origin, &alias)
        .expect("build qoder via QoderPlugin");
    manager.install(qoder_receipt).expect("install qoder");
    let qoder_status = manager.status("qoder").expect("qoder status");
    assert!(qoder_status.enabled && qoder_status.configured);
    manager.disconnect("qoder").expect("disconnect qoder");
    assert!(!manager.status("qoder").expect("qoder disconnected").enabled);

    // Codex: profile-aware TOML native starting-model observation via CodexPlugin.
    let codex_path = varyai_backend::codex_config::get_codex_config_path();
    std::fs::create_dir_all(codex_path.parent().expect("codex dir")).expect("create codex dir");
    std::fs::write(
        &codex_path,
        "profile = \"work\"\nmodel = \"top-level\"\n[profiles.work]\nmodel = \"profile-codex\"\n",
    )
    .expect("write codex config");
    assert_eq!(
        native::starting_model("codex").expect("observe codex profile model"),
        Some("profile-codex".to_owned())
    );

    // Doubao Work (AuditOnly), OMP (HistoryOnly), GLM (LegacyReadOnly).
    let doubao = registry.get_by_str("doubaowork").expect("doubaowork");
    assert_eq!(
        doubao.integration().expect("doubao integration").kind(),
        IntegrationKind::AuditOnly
    );
    assert!(doubao.default_model().is_none());

    let omp = registry.get_by_str("omp").expect("omp");
    assert!(omp.integration().is_none() && omp.default_model().is_none());

    let glm = registry.get_by_str("glm").expect("glm");
    assert!(glm.integration().is_none() && glm.default_model().is_none());
}

#[test]
fn history_registry_installed_with_22_agent_parity_and_dual_delete_contracts() {
    varyai_agents::ensure_installed();
    let history = varyai_session_history::plugin::global_history_registry()
        .expect("ensure_installed must also install global HistoryPluginRegistry");

    assert_eq!(
        history.len(),
        varyai_session_history::access::Agent::ALL.len(),
        "every history-capable Agent must have a registered HistoryAgentPlugin"
    );

    let temp = tempfile::tempdir().expect("tempdir");
    for agent in varyai_session_history::access::Agent::ALL {
        let plugin = history
            .get_for_agent(agent)
            .unwrap_or_else(|| panic!("missing HistoryAgentPlugin for {:?}", agent));
        let spec_id = agent.agent_id();
        assert_eq!(plugin.id(), spec_id);
        assert!(spec_id.spec().capabilities.history_read);

        if spec_id.spec().capabilities.trash_default == varyai_agent_spec::TrashEffectKind::VaryOnly
        {
            assert_eq!(
                plugin
                    .session_trash()
                    .classify_effect(temp.path(), std::path::Path::new("session.jsonl")),
                varyai_session_history::plugin::TrashEffect::VaryOnly,
                "{} declares VaryOnly trash_default but did not classify generic path as VaryOnly",
                spec_id
            );
        }
    }

    for (id, sample_path) in [
        (
            varyai_agent_spec::AgentId::OpenCode,
            "storage/session/item.json",
        ),
        (
            varyai_agent_spec::AgentId::Hermes,
            "sessions/session_demo.json",
        ),
        (
            varyai_agent_spec::AgentId::ClaudeDesktop,
            "claude-code-sessions/acct/org/local_demo.json",
        ),
        (varyai_agent_spec::AgentId::WorkBuddy, "workbuddy.db"),
        (varyai_agent_spec::AgentId::WorkBuddy, "projects/p/id.jsonl"),
        (varyai_agent_spec::AgentId::WorkBuddyAi, "workbuddy.db"),
        (
            varyai_agent_spec::AgentId::Qoder,
            "projects/p/transcript/id.jsonl",
        ),
        (varyai_agent_spec::AgentId::ZCode, "tasks-index.sqlite"),
    ] {
        let trash = history
            .get(id)
            .unwrap_or_else(|| panic!("missing history plugin for {id}"))
            .session_trash();
        assert!(!trash.is_native_eligible(std::path::Path::new(sample_path)));
        assert_eq!(
            trash.classify_effect(temp.path(), std::path::Path::new(sample_path)),
            varyai_session_history::plugin::TrashEffect::VaryOnly,
            "{id} ({sample_path}) must classify as VaryOnly"
        );
    }
    assert!(history
        .get(varyai_agent_spec::AgentId::ZCode)
        .expect("zcode")
        .session_trash()
        .uses_root_digest_index_scope());

    assert!(
        history.get(varyai_agent_spec::AgentId::Glm).is_none(),
        "LegacyReadOnly Glm must not be registered in HistoryPluginRegistry"
    );
}

#[test]
fn security_audit_spec_matches_tool_risk_catalog_and_hot_path_policies() {
    let registry = varyai_agents::ensure_installed();

    // 1. Every Agent's SecurityAuditSpec.tool_schema_id matches varyai-tool-risk-core.
    for id in varyai_agent_spec::AgentId::ALL {
        let plugin = registry
            .get(id)
            .unwrap_or_else(|| panic!("missing plugin for {id}"));
        let audit = plugin.security_audit();
        let expected_schema =
            varyai_backend::services::tool_risk::adapters::schema_for_client(id.as_str());
        assert_eq!(
            audit.tool_schema_id, expected_schema,
            "tool_schema_id mismatch for {id}"
        );
        assert_eq!(
            varyai_backend::agent_plugin::security_audit_for(id),
            audit,
            "security_audit_for({id}) must reflect installed plugin"
        );
    }

    // 2. Inverted exhaustive coverage check over AgentId::ALL:
    //    - Active routed/proxy/takeover Agents must declare explicit tool-risk support
    //      (never silently fall into ToolRiskSupport::Unsupported).
    //    - ProxySchemas / NativeHook / Unsupported variants must agree with derived fields
    //      and client_category mapping in tool_risk::worker.
    for id in varyai_agent_spec::AgentId::ALL {
        let spec = id.spec();
        let audit = varyai_agent_spec::SecurityAuditSpec::default_for(id);
        let plugin = registry
            .get(id)
            .unwrap_or_else(|| panic!("missing plugin for {id}"));
        assert_eq!(
            plugin.security_audit(),
            audit,
            "plugin.security_audit() must not drift from varyai-agent-spec for {id}"
        );
        match audit.tool_risk {
            varyai_agent_spec::ToolRiskSupport::ProxySchemas { schema_id, schemas } => {
                assert_eq!(audit.tool_schema_id, Some(schema_id), "{id}");
                assert_eq!(audit.tool_schemas, schemas, "{id}");
                assert!(audit.report_tool_schema.is_none(), "{id}");
                assert!(
                    audit.has_proxy_tool_schemas(),
                    "ProxySchemas Agent '{id}' must declare at least one outbound tool field"
                );
                assert!(
                    varyai_backend::services::tool_risk::types::is_known_client(id.as_str()),
                    "ProxySchemas Agent '{id}' must be recognized by is_known_client"
                );
            }
            varyai_agent_spec::ToolRiskSupport::NativeHook {
                schema_id,
                schemas,
                report,
            } => {
                assert_eq!(audit.tool_schema_id, Some(schema_id), "{id}");
                assert_eq!(audit.tool_schemas, schemas, "{id}");
                assert_eq!(audit.report_tool_schema, report, "{id}");
                assert!(!schemas.is_empty(), "{id}");
                assert!(
                    !audit.has_proxy_tool_schemas(),
                    "NativeHook Agent '{id}' must not declare proxy tool catalog fields"
                );
                assert!(
                    varyai_backend::services::tool_risk::types::is_known_client(id.as_str()),
                    "NativeHook Agent '{id}' must be recognized by is_known_client"
                );
            }
            varyai_agent_spec::ToolRiskSupport::Unsupported(reason) => {
                assert!(!reason.trim().is_empty(), "{id} needs an explicit reason");
                assert!(audit.tool_schema_id.is_none(), "{id}");
                assert!(audit.tool_schemas.is_empty(), "{id}");
                assert!(audit.report_tool_schema.is_none(), "{id}");
                assert!(
                    !(spec.lifecycle == varyai_agent_spec::AgentLifecycle::Active
                        && (spec.gateway.supports_shared_route
                            || spec.capabilities.local_proxy
                            || spec.capabilities.takeover)),
                    "Active routed/proxy/takeover Agent '{id}' cannot be ToolRiskSupport::Unsupported"
                );
            }
        }
    }
    assert!(varyai_backend::services::tool_risk::types::is_known_client(
        "claude_code"
    ));
    assert!(varyai_backend::services::tool_risk::types::is_known_client(
        "openai"
    ));

    // 3. OpenClaw headerless skew window is 10s; default is 3s.
    assert_eq!(
        varyai_backend::agent_plugin::security_audit_for(varyai_agent_spec::AgentId::OpenClaw)
            .headerless_skew_ms,
        10_000
    );
    assert_eq!(
        varyai_backend::agent_plugin::security_audit_for(varyai_agent_spec::AgentId::Claude)
            .headerless_skew_ms,
        3_000
    );

    // 4. Private header stripping removes only client-declared private headers.
    let mut hermes_headers = reqwest::header::HeaderMap::new();
    hermes_headers.insert(
        "x-vary-hermes-session-id",
        "synthetic-session".parse().expect("header"),
    );
    hermes_headers.insert("x-request-id", "keep-me".parse().expect("header"));
    varyai_backend::agent_plugin::strip_private_headers(
        varyai_agent_spec::AgentId::Hermes,
        &mut hermes_headers,
    );
    assert!(!hermes_headers.contains_key("x-vary-hermes-session-id"));
    assert_eq!(
        hermes_headers
            .get("x-request-id")
            .and_then(|v| v.to_str().ok()),
        Some("keep-me")
    );

    let mut pi_headers = reqwest::header::HeaderMap::new();
    pi_headers.insert(
        "x-vary-pi-session-id",
        "synthetic-pi".parse().expect("header"),
    );
    pi_headers.insert("x-request-id", "keep-pi".parse().expect("header"));
    varyai_backend::agent_plugin::strip_private_headers(
        varyai_agent_spec::AgentId::Pi,
        &mut pi_headers,
    );
    assert!(!pi_headers.contains_key("x-vary-pi-session-id"));
    assert_eq!(
        pi_headers.get("x-request-id").and_then(|v| v.to_str().ok()),
        Some("keep-pi")
    );

    // 5. audit_session_id applies plugin-declared audit_session_prefix.
    let mut h = reqwest::header::HeaderMap::new();
    h.insert(
        "x-vary-hermes-session-id",
        "sess-123".parse().expect("header"),
    );
    assert_eq!(
        varyai_backend::proxy::security::audit_session_id(
            &varyai_backend::app_config::AppType::Hermes,
            &h,
            &json!({})
        )
        .as_deref(),
        Some("hermes_sess-123")
    );

    // 6. collect_tool_schemas resolves built-in schemas through SecurityAuditSpec
    //    and enforces the 1,024-tool catalog ceiling.
    let body = json!({
        "tools": [{
            "type": "function",
            "function": {
                "name": "terminal",
                "parameters": {
                    "type": "object",
                    "properties": { "command": { "type": "string" } },
                    "required": ["command"]
                }
            }
        }]
    });
    let schemas =
        varyai_backend::proxy::tool_observation::mount::collect_tool_schemas(&body, "hermes");
    assert_eq!(schemas.len(), 1);
    assert_eq!(schemas[0].name, "terminal");
    assert_eq!(
        schemas[0].schema,
        varyai_backend::services::tool_risk::adapters::HERMES_TOOLS_SCHEMA
    );
    // Non-agent "openai" client has no built-in client-side schemas.
    assert!(
        varyai_backend::proxy::tool_observation::mount::collect_tool_schemas(&body, "openai")
            .is_empty()
    );

    // 7. Native-hook-only Agents (TRAE / Doubao Work) expose semantic tool adapters
    //    without enabling generic proxy tools[] collection.
    for (id, tool_name) in [
        (varyai_agent_spec::AgentId::Trae, "RunCommand"),
        (varyai_agent_spec::AgentId::TraeIntl, "RunCommand"),
        (varyai_agent_spec::AgentId::DoubaoWork, "Bash"),
    ] {
        let audit = varyai_backend::agent_plugin::security_audit_for(id);
        assert!(
            !audit.has_proxy_tool_schemas(),
            "{id} must not accept generic proxy tools[] collection"
        );
        assert!(
            audit.find_tool_semantic(tool_name).is_some(),
            "{id} must declare semantic mapping for native hook tool {tool_name}"
        );
        let hook_body = json!({
            "tools": [{
                "type": "function",
                "function": {
                    "name": tool_name,
                    "parameters": {
                        "type": "object",
                        "properties": { "command": { "type": "string" } },
                        "required": ["command"]
                    }
                }
            }]
        });
        assert!(
            varyai_backend::proxy::tool_observation::mount::collect_tool_schemas(
                &hook_body,
                id.as_str()
            )
            .is_empty(),
            "{id} must not collect proxy tool schemas from outbound tools[]"
        );
    }
    assert!(varyai_backend::agent_plugin::security_audit_for(
        varyai_agent_spec::AgentId::DoubaoWork
    )
    .report_tool_schema
    .is_some());
    assert_eq!(
        varyai_backend::agent_plugin::security_audit_for(varyai_agent_spec::AgentId::Codex)
            .find_tool_semantic("apply_patch"),
        Some(varyai_agent_spec::ToolSemanticKind::Patch)
    );
    assert_eq!(
        varyai_backend::agent_plugin::security_audit_for(varyai_agent_spec::AgentId::Codex)
            .find_tool_field("apply_patch"),
        None
    );
    assert_eq!(
        varyai_backend::agent_plugin::security_audit_for(varyai_agent_spec::AgentId::OpenClaw)
            .runtime_notice_policy,
        varyai_agent_spec::RuntimeNoticePolicy::OpenClawContext
    );
    assert_eq!(
        varyai_backend::agent_plugin::security_audit_for(
            varyai_agent_spec::AgentId::DeepSeekHarness
        )
        .runtime_notice_policy,
        varyai_agent_spec::RuntimeNoticePolicy::DeepSeekHarness
    );
    assert_eq!(
        varyai_backend::agent_plugin::security_audit_for(varyai_agent_spec::AgentId::Kimi)
            .runtime_notice_policy,
        varyai_agent_spec::RuntimeNoticePolicy::SystemReminder
    );
}

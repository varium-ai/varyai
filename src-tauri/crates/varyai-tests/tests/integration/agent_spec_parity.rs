use std::collections::BTreeSet;
use std::str::FromStr;

use cc_switch_lib::AppType;
use varyai_agent_spec::{
    all_specs, AgentFlags, AgentId, AgentLifecycle, ConfigWriteMode, ModelControlMode,
};
use varyai_backend::proxy::types::ProxyTakeoverStatus;
use varyai_backend::services::agent_connections;
use varyai_backend::session_manager::access::Agent as HistoryAgent;
use varyai_backend::settings::VisibleApps;

#[test]
fn app_type_matches_agent_spec_identities_and_capabilities() {
    let app_types: Vec<AppType> = AppType::all().collect();
    let expected_non_history_only: Vec<AgentId> = all_specs()
        .iter()
        .filter(|spec| spec.lifecycle != AgentLifecycle::HistoryOnly)
        .map(|spec| spec.id)
        .collect();
    assert_eq!(app_types.len(), expected_non_history_only.len());

    for app in &app_types {
        let id = app.agent_id();
        assert_eq!(AgentId::from(app.clone()), id);
        assert_eq!(AgentId::from(app), id);
        assert_eq!(AppType::try_from(id).expect("round-trip AppType"), *app);
        assert_eq!(app.as_str(), id.as_str());

        let spec = id.spec();
        assert_eq!(
            app.is_additive_mode(),
            spec.capabilities.config_write_mode == ConfigWriteMode::Additive,
            "additive mode mismatch for {}",
            id
        );
        assert_eq!(
            app.supports_local_proxy(),
            spec.capabilities.local_proxy,
            "local proxy mismatch for {}",
            id
        );
        assert_eq!(
            AppType::from_str(id.as_str()).expect("AppType::from_str canonical"),
            *app
        );
    }

    assert!(
        AppType::try_from(AgentId::Omp).is_err(),
        "history-only omp must not convert to AppType"
    );
}

#[test]
fn history_agent_enum_matches_agent_spec_identities_and_gateway_ids() {
    let expected_history: BTreeSet<AgentId> = all_specs()
        .iter()
        .filter(|spec| spec.capabilities.history_read)
        .map(|spec| spec.id)
        .collect();
    let actual_history: BTreeSet<AgentId> = HistoryAgent::ALL
        .iter()
        .map(|agent| agent.agent_id())
        .collect();
    assert_eq!(actual_history, expected_history);

    for agent in HistoryAgent::ALL {
        let id = agent.agent_id();
        assert_eq!(AgentId::from(agent), id);
        assert_eq!(
            HistoryAgent::try_from(id).expect("round-trip HistoryAgent"),
            agent
        );
        assert_eq!(
            agent.gateway_id(),
            id.spec().gateway.gateway_id,
            "gateway_id mismatch for {}",
            id
        );
    }

    assert!(
        HistoryAgent::try_from(AgentId::Glm).is_err(),
        "legacy glm must not convert to HistoryAgent"
    );
}

#[test]
fn agent_connections_registries_match_agent_spec() {
    let actual_shared: BTreeSet<&str> = agent_connections::APPS.iter().copied().collect();
    let expected_shared: BTreeSet<&str> = all_specs()
        .iter()
        .filter(|spec| spec.capabilities.shared_catalog)
        .map(|spec| spec.id.as_str())
        .collect();
    assert_eq!(actual_shared, expected_shared);

    for &id in &AgentId::ALL {
        let spec = id.spec();
        assert_eq!(
            agent_connections::desktop::supports_restart(id.as_str()),
            spec.capabilities.desktop_restart,
            "desktop::supports_restart mismatch for {}",
            id
        );
        let expected_args = spec
            .desktop
            .map(|desktop| desktop.launch_arguments)
            .unwrap_or(&[]);
        assert_eq!(
            agent_connections::desktop::launch_arguments(id.as_str()),
            expected_args,
            "desktop::launch_arguments mismatch for {}",
            id
        );
        assert_eq!(
            agent_connections::model_control::supports(id.as_str()),
            spec.capabilities.default_model == ModelControlMode::DesktopHelper,
            "model_control::supports mismatch for {}",
            id
        );
        if spec.capabilities.default_model == ModelControlMode::DesktopHelper {
            assert!(
                spec.connection.desktop_helper_revision.is_some(),
                "DesktopHelper agent {} must declare connection.desktop_helper_revision",
                id
            );
        } else {
            assert!(
                spec.connection.desktop_helper_revision.is_none()
                    && spec.connection.desktop_profile_root.is_none(),
                "non-DesktopHelper agent {} must not declare desktop helper connection metadata",
                id
            );
        }
    }
}

#[test]
fn golden_visible_apps_and_takeover_status_compat_with_agent_flags() {
    let visible = VisibleApps::default();
    for app in AppType::all() {
        let id = app.agent_id();
        assert_eq!(
            visible.is_visible(&app),
            id.spec().capabilities.default_visible,
            "VisibleApps::default mismatch for {}",
            id
        );
    }

    let visible_json = serde_json::to_value(&visible).expect("serialize VisibleApps");
    let visible_flags: AgentFlags =
        serde_json::from_value(visible_json).expect("decode VisibleApps as AgentFlags");
    for app in AppType::all() {
        let id = app.agent_id();
        assert_eq!(visible_flags.get(id), visible.is_visible(&app));
    }

    let mut takeover = ProxyTakeoverStatus::default();
    takeover.set(AgentId::Claude, true);
    takeover.set(AgentId::ClaudeDesktop, true);
    takeover.set(AgentId::TraeIntl, true);
    takeover.set(AgentId::WorkBuddyAi, true);
    takeover.set(AgentId::DeepSeekHarness, true);
    let takeover_json = serde_json::to_value(&takeover).expect("serialize ProxyTakeoverStatus");
    assert_eq!(takeover_json["hermes"], serde_json::Value::Bool(false));
    let takeover_flags: AgentFlags =
        serde_json::from_value(takeover_json).expect("decode ProxyTakeoverStatus as AgentFlags");
    assert!(takeover_flags.get(AgentId::Claude));
    assert!(takeover_flags.get(AgentId::ClaudeDesktop));
    assert!(takeover_flags.get(AgentId::TraeIntl));
    assert!(takeover_flags.get(AgentId::WorkBuddyAi));
    assert!(takeover_flags.get(AgentId::DeepSeekHarness));
    assert!(!takeover_flags.get(AgentId::Codex));
    assert!(takeover_flags.any_enabled());
}

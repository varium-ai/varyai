//! Startup proxy restoration helpers shared between the Tauri shell and backend tests.

use crate::{app_config, claude_desktop_config, commands, database, services, settings, store};

pub const PROXY_STARTUP_APP_TYPES: [&str; 4] = ["claude", "codex", "gemini", "grokbuild"];

pub fn startup_agent_eligible(app: &str, visible: &settings::VisibleApps, installed: bool) -> bool {
    installed
        && app
            .parse::<app_config::AppType>()
            .is_ok_and(|app| visible.is_visible(&app))
}

pub async fn enabled_proxy_apps_on_startup(db: &database::Database) -> Vec<&'static str> {
    let mut apps = Vec::new();
    if db
        .get_bool_flag(claude_desktop_config::ROUTING_ENABLED_KEY)
        .unwrap_or(false)
    {
        apps.push("claude-desktop");
    }
    for app_type in PROXY_STARTUP_APP_TYPES {
        if db
            .get_proxy_config_for_app(app_type)
            .await
            .is_ok_and(|config| config.enabled)
        {
            apps.push(app_type);
        }
    }
    if db
        .get_bool_flag(services::workbuddy_proxy::ENABLED_KEY)
        .unwrap_or(false)
    {
        apps.push("workbuddy");
    }
    if db
        .get_bool_flag(services::qoder_proxy::ENABLED_KEY)
        .unwrap_or(false)
    {
        apps.push("qoder");
    }
    if db
        .get_bool_flag(services::doubao_work::ENABLED_KEY)
        .unwrap_or(false)
    {
        apps.push("doubaowork");
    }
    if db
        .get_bool_flag(services::trae_bridge::ENABLED_KEY)
        .unwrap_or(false)
    {
        apps.push("trae");
    }
    for app in services::agent_clients::APPS {
        if db
            .get_bool_flag(&services::agent_clients::enabled_key(app))
            .unwrap_or(false)
        {
            apps.push(*app);
        }
    }
    apps
}

pub fn shared_connections_need_resume(manager: &services::agent_connections::Manager) -> bool {
    manager.bridge_enabled()
        || manager
            .bridge_for(services::trae_bridge::shared::Edition::International)
            .bridge_enabled()
        || services::agent_connections::APPS
            .iter()
            .filter(|app| **app != "codex")
            .any(|app| manager.load(app).is_ok_and(|receipt| receipt.is_some()))
}

pub async fn restore_proxy_state_on_startup(state: &store::AppState) {
    if !claude_desktop_config::routing_enabled(&state.db).unwrap_or(false) {
        if let Err(error) = claude_desktop_config::suspend_routing(&state.db) {
            log::warn!("Claude Desktop routing recovery failed: {error}");
        }
    }
    let manager = state.proxy_service.agent_connections.clone();
    let shared = tokio::task::spawn_blocking(move || shared_connections_need_resume(&manager))
        .await
        .unwrap_or(false);
    let trae_responses = services::trae_bridge::shared::Edition::ALL
        .into_iter()
        .any(|edition| {
            state
                .db
                .get_bool_flag(edition.consent_key())
                .unwrap_or(false)
                && services::trae_bridge::selection::has_managed_responses(&state.db, edition)
                    .unwrap_or(false)
        });
    if shared || trae_responses {
        if state.proxy_service.start().await.is_ok() {
            if shared {
                state.proxy_service.sync_shared_agent_catalogs().await;
            }
        } else {
            log::warn!("Shared Agent connections could not resume");
        }
    }
    let manager = state.proxy_service.agent_connections.clone();
    if let Ok(Ok(Some(selected))) =
        tokio::task::spawn_blocking(move || manager.codex_intent()).await
    {
        if state.proxy_service.start().await.is_err()
            || state
                .proxy_service
                .connect_codex_agent(true, false, selected)
                .await
                .is_err()
        {
            log::warn!("Codex shared connection could not resume; reconnect is required");
        }
    }
    // 收集需要恢复接管的应用列表（从 proxy_config.enabled 读取）
    let apps_to_restore = enabled_proxy_apps_on_startup(&state.db).await;

    if apps_to_restore.is_empty() {
        log::debug!("启动时无需恢复代理状态");
        return;
    }

    log::info!("检测到上次代理状态需要恢复，应用列表: {apps_to_restore:?}");

    // 逐个恢复接管状态
    let visible = settings::get_settings().visible_apps.unwrap_or_default();
    for app_type in apps_to_restore {
        if state.proxy_service.agent_connections.owns(app_type) {
            continue;
        }
        if !startup_agent_eligible(app_type, &visible, commands::is_agent_installed(app_type)) {
            log::debug!("跳过未加入或未安装的 Agent: {app_type}");
            continue;
        }
        match state
            .proxy_service
            .set_takeover_for_app(app_type, true)
            .await
        {
            Ok(()) => {
                log::info!("✓ 已恢复 {app_type} 的代理接管状态");
            }
            Err(e) => {
                log::error!("✗ 恢复 {app_type} 的代理接管状态失败: {e}");
                if app_type == "trae" {
                    // Keep the user's intent while waiting for the local connection helper to reconnect.
                    continue;
                }
                // 失败时清除该应用的状态，避免下次启动再次尝试
                if let Err(clear_err) = state
                    .proxy_service
                    .set_takeover_for_app(app_type, false)
                    .await
                {
                    log::error!("清除 {app_type} 代理状态失败: {clear_err}");
                }
            }
        }
    }
}

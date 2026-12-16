//! Shared OAuth state wrappers and switch-locked account helpers accessed by
//! both backend services/proxy and top-level Tauri commands.

use std::sync::Arc;
use tokio::sync::RwLock;

use crate::app_config::AppType;
use crate::proxy::providers::codex_oauth_auth::CodexOAuthManager;
use crate::proxy::providers::copilot_auth::CopilotAuthManager;
use crate::proxy::providers::xai_oauth_auth::XaiOAuthManager;
use crate::store::AppState;

/// Managed Tauri state for Codex OAuth.
pub struct CodexOAuthState(pub Arc<CodexOAuthManager>);

/// Managed Tauri state for GitHub Copilot OAuth.
pub struct CopilotAuthState(pub Arc<RwLock<CopilotAuthManager>>);

/// Managed Tauri state for xAI OAuth.
pub struct XaiOAuthState(pub Arc<RwLock<XaiOAuthManager>>);

pub async fn remove_codex_oauth_account_with_switch_lock(
    app_state: &AppState,
    account_id: &str,
) -> Result<(), String> {
    // Serialize Auth Center credential deletion with managed provider
    // add/update/switch/hot-switch. Otherwise a switch that already preflighted
    // a bundle could recreate auth.json after removal.
    let _switch_guard = app_state
        .proxy_service
        .lock_switch_for_app(AppType::Codex.as_str())
        .await;
    app_state
        .codex_oauth_manager
        .remove_account(account_id)
        .await
        .map_err(|error| error.to_string())
}

pub async fn logout_codex_oauth_with_switch_lock(app_state: &AppState) -> Result<(), String> {
    let _switch_guard = app_state
        .proxy_service
        .lock_switch_for_app(AppType::Codex.as_str())
        .await;
    app_state
        .codex_oauth_manager
        .clear_auth()
        .await
        .map_err(|error| error.to_string())
}

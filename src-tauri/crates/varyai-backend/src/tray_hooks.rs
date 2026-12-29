//! The Tauri shell registers a menu refresh callback for backend failover.

use std::sync::OnceLock;
use tauri::AppHandle;

use crate::store::AppState;

type RefreshMenuHook = fn(&AppHandle, &AppState);

static REFRESH_MENU_HOOK: OnceLock<RefreshMenuHook> = OnceLock::new();

pub fn register_menu_refresh(refresh_menu: RefreshMenuHook) {
    let _ = REFRESH_MENU_HOOK.set(refresh_menu);
}

pub fn refresh_tray_menu(app: &AppHandle, app_state: &AppState) {
    if let Some(hook) = REFRESH_MENU_HOOK.get() {
        hook(app, app_state);
    }
}

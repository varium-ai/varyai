//! Callback hooks registered by the top-level Tauri shell so backend failover
//! and security runtime updates can refresh tray menus/icons without depending
//! directly on the Tauri shell crate.

use std::sync::OnceLock;
use tauri::AppHandle;

use crate::store::AppState;

type RefreshMenuHook = fn(&AppHandle, &AppState);
type SecurityIconHook = fn(&AppHandle, bool);

static REFRESH_MENU_HOOK: OnceLock<RefreshMenuHook> = OnceLock::new();
static SECURITY_ICON_HOOK: OnceLock<SecurityIconHook> = OnceLock::new();

pub fn register_tray_hooks(refresh_menu: RefreshMenuHook, update_security_icon: SecurityIconHook) {
    let _ = REFRESH_MENU_HOOK.set(refresh_menu);
    let _ = SECURITY_ICON_HOOK.set(update_security_icon);
}

pub fn refresh_tray_menu(app: &AppHandle, app_state: &AppState) {
    if let Some(hook) = REFRESH_MENU_HOOK.get() {
        hook(app, app_state);
    }
}

pub fn update_security_audit_icon(app: &AppHandle, enabled: bool) {
    if let Some(hook) = SECURITY_ICON_HOOK.get() {
        hook(app, enabled);
    }
}

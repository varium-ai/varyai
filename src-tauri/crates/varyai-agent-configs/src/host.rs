//! Lock-free host hooks supplied by `varyai-backend` so standalone Agent config
//! modules can query user settings overrides without creating a circular crate
//! dependency.

use std::path::PathBuf;
use std::sync::OnceLock;

/// Callbacks provided by the host runtime (`varyai-backend::settings` and
/// `varyai-backend::config`).
#[derive(Clone, Copy)]
pub struct ConfigHost {
    pub app_config_dir: fn() -> PathBuf,
    pub backup_retain_count: fn() -> usize,
    pub claude_mcp_path: fn() -> PathBuf,
    pub codex_override_dir: fn() -> Option<PathBuf>,
    pub unify_codex_session_history: fn() -> bool,
    pub preserve_codex_official_auth_on_switch: fn() -> bool,
    pub gemini_override_dir: fn() -> Option<PathBuf>,
    pub hermes_override_dir: fn() -> Option<PathBuf>,
    pub openclaw_override_dir: fn() -> Option<PathBuf>,
    pub pi_override_dir: fn() -> Option<PathBuf>,
    pub workbuddy_override_dir: fn() -> Option<PathBuf>,
}

static CONFIG_HOST: OnceLock<ConfigHost> = OnceLock::new();

/// Register the host callbacks once at startup (idempotent).
pub fn register_config_host(host: ConfigHost) {
    let _ = CONFIG_HOST.set(host);
}

#[cfg(test)]
thread_local! {
    static TEST_HERMES_OVERRIDE: std::cell::RefCell<Option<Option<PathBuf>>> =
        const { std::cell::RefCell::new(None) };
}

#[cfg(test)]
pub(crate) fn with_test_hermes_override<T>(dir: Option<PathBuf>, run: impl FnOnce() -> T) -> T {
    struct Reset(Option<Option<PathBuf>>);
    impl Drop for Reset {
        fn drop(&mut self) {
            TEST_HERMES_OVERRIDE.with(|slot| *slot.borrow_mut() = self.0.take());
        }
    }
    let previous = TEST_HERMES_OVERRIDE.with(|slot| slot.replace(Some(dir)));
    let _reset = Reset(previous);
    run()
}

pub fn app_config_dir() -> PathBuf {
    CONFIG_HOST
        .get()
        .map_or_else(crate::fs_io::get_device_config_dir, |h| {
            (h.app_config_dir)()
        })
}

pub fn backup_retain_count() -> usize {
    CONFIG_HOST.get().map_or(10, |h| (h.backup_retain_count)())
}

pub fn claude_mcp_path() -> PathBuf {
    CONFIG_HOST.get().map_or_else(
        || crate::fs_io::get_home_dir().join(".claude.json"),
        |h| (h.claude_mcp_path)(),
    )
}

pub fn codex_override_dir() -> Option<PathBuf> {
    CONFIG_HOST.get().and_then(|h| (h.codex_override_dir)())
}

pub fn unify_codex_session_history() -> bool {
    CONFIG_HOST
        .get()
        .is_some_and(|h| (h.unify_codex_session_history)())
}

pub fn preserve_codex_official_auth_on_switch() -> bool {
    CONFIG_HOST
        .get()
        .is_some_and(|h| (h.preserve_codex_official_auth_on_switch)())
}

pub fn gemini_override_dir() -> Option<PathBuf> {
    CONFIG_HOST.get().and_then(|h| (h.gemini_override_dir)())
}

pub fn hermes_override_dir() -> Option<PathBuf> {
    #[cfg(test)]
    if let Some(override_val) = TEST_HERMES_OVERRIDE.with(|slot| slot.borrow().clone()) {
        return override_val;
    }
    CONFIG_HOST.get().and_then(|h| (h.hermes_override_dir)())
}

pub fn openclaw_override_dir() -> Option<PathBuf> {
    CONFIG_HOST.get().and_then(|h| (h.openclaw_override_dir)())
}

pub fn pi_override_dir() -> Option<PathBuf> {
    CONFIG_HOST.get().and_then(|h| (h.pi_override_dir)())
}

pub fn workbuddy_override_dir() -> Option<PathBuf> {
    CONFIG_HOST.get().and_then(|h| (h.workbuddy_override_dir)())
}

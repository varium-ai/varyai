//! Shared catalog control is isolated by desktop edition; audit consent is not shared.
use super::*;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ForeignModel {
    pub id: String,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub display_name: Option<String>,
    #[serde(default)]
    pub base_url: Option<String>,
    #[serde(default)]
    pub provider: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Edition {
    China,
    International,
}
impl Edition {
    pub const ALL: [Self; 2] = [Self::China, Self::International];

    pub fn parse(app: &str) -> Option<Self> {
        match app {
            "trae" => Some(Self::China),
            "trae-intl" => Some(Self::International),
            _ => None,
        }
    }
    pub fn app(self) -> &'static str {
        match self {
            Self::China => "trae",
            Self::International => "trae-intl",
        }
    }
    pub fn consent_key(self) -> &'static str {
        match self {
            Self::China => CONSENT_KEY,
            Self::International => "trae_intl_local_connection_consent",
        }
    }
    pub fn session_id(self, id: &str) -> Option<String> {
        use crate::proxy::tool_observation::types::normalized_session_id;
        let id = normalized_session_id(Some(id))?;
        let (prefix, previous) = match self {
            Self::China => ("trae_cn_", "trae_"),
            Self::International => ("trae_", "trae-intl_"),
        };
        if id.starts_with(prefix) {
            return Some(id);
        }
        let raw = id.strip_prefix(previous).unwrap_or(&id);
        if raw.is_empty() {
            return None;
        }
        normalized_session_id(Some(&format!("{prefix}{raw}")))
    }
}
#[cfg(target_os = "windows")]
fn regular_installed_file(path: &std::path::Path) -> bool {
    path.is_file()
        && !path.is_symlink()
        && path.canonicalize().is_ok_and(|canonical| {
            canonical
                .to_string_lossy()
                .trim_start_matches(r"\\?\")
                .eq_ignore_ascii_case(&path.to_string_lossy())
        })
}

#[derive(Clone, Copy)]
pub struct Client(pub Edition);
impl Client {
    pub fn directory(self) -> Result<PathBuf, AppError> {
        Ok(crate::config::get_device_config_dir().join(match self.0 {
            Edition::China => "trae-bridge",
            Edition::International => "trae-intl-bridge",
        }))
    }
    pub fn argv_path(self) -> Result<PathBuf, AppError> {
        #[cfg(any(test, feature = "test-support"))]
        let home = crate::config::get_home_dir();
        #[cfg(not(any(test, feature = "test-support")))]
        let home = dirs::home_dir().ok_or_else(unavailable)?;
        Ok(home.join(match self.0 {
            Edition::China => ".trae-cn/argv.json",
            Edition::International => ".trae/argv.json",
        }))
    }
    #[cfg(target_os = "macos")]
    pub(super) fn port_path(self) -> Result<PathBuf, AppError> {
        Ok(dirs::home_dir()
            .ok_or_else(unavailable)?
            .join("Library/Application Support")
            .join(match self.0 {
                Edition::China => "Trae CN",
                Edition::International => "Trae",
            })
            .join("DevToolsActivePort"))
    }
    #[cfg(target_os = "windows")]
    pub(super) fn port_path(self) -> Result<PathBuf, AppError> {
        Ok(dirs::data_dir()
            .ok_or_else(unavailable)?
            .join(match self.0 {
                Edition::China => "Trae CN",
                Edition::International => "Trae",
            })
            .join("DevToolsActivePort"))
    }
    #[cfg(target_os = "windows")]
    pub fn installed_executable(self) -> Result<PathBuf, AppError> {
        // The registry records the user's chosen install location, which is
        // often on a non-system drive. Probe it first, then fall back to the
        // standard Program Files / LOCALAPPDATA layouts.
        if let Some(path) = crate::commands::registered_windows_desktop_executables(self.0.app())
            .into_iter()
            .map(PathBuf::from)
            .find(|path| regular_installed_file(path))
        {
            return Ok(path);
        }
        let (folder, name) = match self.0 {
            Edition::China => ("Trae CN", "Trae CN.exe"),
            Edition::International => ("Trae", "Trae.exe"),
        };
        let mut roots = Vec::new();
        if let Some(programs) = std::env::var_os("ProgramFiles") {
            roots.push(PathBuf::from(programs));
        }
        if let Some(local) = std::env::var_os("LOCALAPPDATA") {
            roots.push(PathBuf::from(local).join("Programs"));
        }
        roots
            .into_iter()
            .map(|root| root.join(folder).join(name))
            .find(|path| regular_installed_file(path))
            .ok_or_else(unavailable)
    }
    #[cfg(target_os = "macos")]
    pub fn installed_executable(self) -> Result<PathBuf, AppError> {
        // Reuse the presence adapter's on-disk bundle identity checks.
        let bundle =
            crate::commands::find_agent_desktop_bundle(self.0.app()).ok_or_else(unavailable)?;
        let executable = bundle.join("Contents/MacOS/Electron");
        if !executable.is_file() || executable.is_symlink() {
            return Err(unavailable());
        }
        Ok(executable)
    }
    /// Whether this edition's desktop client is installed locally. On platforms
    /// without the bridge helper this is always false, which only makes cleanup
    /// skip a client that can never reconnect.
    pub fn installed(self) -> bool {
        #[cfg(any(test, feature = "test-support"))]
        {
            // Tests model installation inside the disposable bridge directory.
            // Never let the host's installed applications decide cleanup assertions.
            self.directory()
                .is_ok_and(|directory| directory.join("installed-fixture").is_file())
        }
        #[cfg(all(
            not(any(test, feature = "test-support")),
            any(target_os = "macos", target_os = "windows")
        ))]
        {
            self.installed_executable().is_ok()
        }
        #[cfg(all(
            not(any(test, feature = "test-support")),
            not(any(target_os = "macos", target_os = "windows"))
        ))]
        {
            false
        }
    }
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    pub(super) fn connection_executable(self) -> Result<PathBuf, AppError> {
        // DevToolsActivePort can survive the application that wrote it.
        super::super::agent_connections::desktop::running_executable(self.0.app())
            .map_err(|_| unavailable())?
            .ok_or_else(unavailable)
    }
    pub(super) fn request(self, command: &Value) -> Result<Value, AppError> {
        request_in(&self.directory()?, command, false)
    }
    pub(super) fn request_all(self, command: &Value) -> Result<Value, AppError> {
        request_in(&self.directory()?, command, true)
    }
    pub fn history_models(self, ids: &[&str]) -> Result<Value, AppError> {
        self.request(&json!({"op":"history_models","ids":ids}))
    }
    pub fn history(self, session: Option<&str>) -> Result<Value, AppError> {
        match session {
            Some(id) => self.request(&json!({"op":"history_messages","id":id})),
            None => self.request(&json!({"op":"history_list"})),
        }
    }
    pub fn launch_configured(self) -> Option<bool> {
        super::freshness::launch_configured(&self.argv_path().ok()?)
    }
    pub fn applied_at_ms(self) -> Option<i64> {
        super::freshness::applied_at_ms(&self.directory().ok()?, &self.argv_path().ok()?)
    }
    pub fn prepare(self) -> Result<(), AppError> {
        if self.0 == Edition::China {
            return prepare_shared();
        }
        #[cfg(any(target_os = "macos", target_os = "windows"))]
        let _ = self.installed_executable().inspect_err(|_| {
            log::warn!(
                "[TraeBridge] launch preparation failed app={} stage=installation",
                self.0.app()
            );
        })?;
        prepare_connection(&self.directory()?, &self.argv_path()?)
    }
    pub fn reconnect(self) -> Result<(), AppError> {
        ensure_ready_for(self.0)
    }
    pub fn restore(self) -> Result<(), AppError> {
        restore_connection(&self.directory()?, &self.argv_path()?)
    }
    pub fn apply(self, provider: &Provider) -> Result<(), AppError> {
        super::super::agent_clients::validate(&provider.settings_config)?;
        self.request(&json!({"op":"apply","id":provider.id,"name":provider.name,"config":provider.settings_config}))?;
        Ok(())
    }
    pub fn reapply(self, provider: &Provider) -> Result<(), AppError> {
        super::super::agent_clients::validate(&provider.settings_config)?;
        self.request(&json!({"op":"replace","id":provider.id,"name":provider.name,"config":provider.settings_config}))?;
        Ok(())
    }
    pub fn remove(self, id: &str) -> Result<(), AppError> {
        // A stopped client keeps the durable outbox until cleanup is acknowledged.
        self.request(&json!({"op":"remove","id":id}))?;
        Ok(())
    }
    pub fn list_foreign(self) -> Result<Vec<ForeignModel>, AppError> {
        let value = self.request(&json!({"op":"list_foreign","edition":self.0.app()}))?;
        serde_json::from_value(value).map_err(|_| unavailable())
    }
    pub fn remove_foreign(self, ids: &[String]) -> Result<Vec<String>, AppError> {
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        let value =
            self.request(&json!({"op":"remove_foreign","ids":ids,"edition":self.0.app()}))?;
        serde_json::from_value(value["removed"].clone()).map_err(|_| unavailable())
    }
    pub fn selection_pending(self, id: &str, model: &str) -> Option<bool> {
        self.request(&json!({"op":"selection_pending","id":id,"model":model}))
            .ok()?
            .as_bool()
    }
    pub fn select(self, id: &str, model: &str) -> Result<(), AppError> {
        if self.request(&json!({"op":"select","id":id,"model":model}))? != true {
            return Err(unavailable());
        }
        Ok(())
    }
    pub fn switch(self, target: &Provider, previous: &[Provider]) -> Result<bool, AppError> {
        if target.category.as_deref() != Some("official") {
            super::super::agent_clients::validate(&target.settings_config)?;
        }
        for provider in previous {
            super::super::agent_clients::validate(&provider.settings_config)?;
        }
        let Ok(health) = self.request(&json!({"op":"health"})) else {
            return Ok(false);
        };
        if health["ready"] != true {
            return Ok(false);
        }
        require_model_replacement(&health)?;
        replace_with(
            target,
            previous,
            |provider| {
                if provider.id != target.id {
                    return self.apply(provider);
                }
                let config = if provider.category.as_deref() == Some("official") {
                    Value::Null
                } else {
                    provider.settings_config.clone()
                };
                self.request(
                    &json!({"op":"replace","id":provider.id,"name":provider.name,"config":config}),
                )?;
                Ok(())
            },
            |id| self.remove(id),
        )?;
        Ok(true)
    }
    pub fn matches(self, provider: &Provider) -> Option<bool> {
        self.request(&json!({"op":"matches","id":provider.id,"config":provider.settings_config}))
            .ok()?
            .as_bool()
    }
}

//! Shared freshness snapshot helpers and worker handle trait for Codex app-server.
//!
//! Full macOS/Windows process discovery and restart worker live in
//! `varyai_ops::services::codex_app_server`.

#![allow(clippy::result_unit_err)]

pub mod freshness;

pub use super::agent_connections::ReloadState;

use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{fs, path::Path};

#[cfg(any(target_os = "macos", windows))]
use std::{
    future::Future,
    pin::Pin,
    sync::{Arc, OnceLock, Weak},
};

pub fn read(path: &Path) -> Result<Option<Vec<u8>>, ()> {
    match fs::symlink_metadata(path) {
        Ok(meta)
            if meta.file_type().is_symlink() || !meta.is_file() || meta.len() > 8 * 1024 * 1024 =>
        {
            Err(())
        }
        Ok(_) => fs::read(path).map(Some).map_err(|_| ()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(_) => Err(()),
    }
}

pub fn config_doc(config: &Path) -> Result<toml::Value, ()> {
    let bytes = read(config)?.unwrap_or_default();
    std::str::from_utf8(&bytes)
        .map_err(|_| ())?
        .parse()
        .map_err(|_| ())
}

pub fn selected_profile(doc: &toml::Value) -> Result<Option<&toml::Value>, ()> {
    doc.get("profile")
        .map(|profile| {
            doc.get("profiles")
                .and_then(|profiles| profiles.get(profile.as_str()?))
                .filter(|profile| profile.is_table())
                .ok_or(())
        })
        .transpose()
}

pub fn modified_us(path: &Path) -> Result<u64, ()> {
    match fs::symlink_metadata(path) {
        Ok(meta) => u64::try_from(
            meta.modified()
                .map_err(|_| ())?
                .duration_since(std::time::SystemTime::UNIX_EPOCH)
                .map_err(|_| ())?
                .as_micros(),
        )
        .map_err(|_| ()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(0),
        Err(_) => Err(()),
    }
}

pub fn catalog_sample(config: &Path) -> Result<([u8; 32], u64), ()> {
    let doc = config_doc(config)?;
    let mut modified = modified_us(config)?;
    let profile = selected_profile(&doc)?;
    let catalog = profile
        .and_then(|profile| profile.get("model_catalog_json"))
        .or_else(|| doc.get("model_catalog_json"));
    let mut digest = Sha256::new();
    if let Some(catalog) = catalog {
        let path = catalog.as_str().ok_or(())?;
        let home = config.parent().ok_or(())?;
        let path_on_disk = home.join(path);
        let bytes = read(&path_on_disk)?.ok_or(())?;
        modified = modified.max(modified_us(&path_on_disk)?);
        let value: Value = serde_json::from_slice(&bytes).map_err(|_| ())?;
        if !value.get("models").is_some_and(Value::is_array) {
            return Err(());
        }
        digest.update(path.as_bytes());
        let mut models = value["models"]
            .as_array()
            .ok_or(())?
            .iter()
            .map(|model| {
                let slug = model.get("slug").and_then(Value::as_str).ok_or(())?;
                let visibility = model
                    .get("visibility")
                    .map(|value| value.as_str().ok_or(()))
                    .transpose()?
                    .unwrap_or("");
                Ok((slug, visibility))
            })
            .collect::<Result<Vec<_>, ()>>()?;
        models.sort_unstable();
        digest.update(serde_json::to_vec(&models).map_err(|_| ())?);
    }
    Ok((digest.finalize().into(), modified))
}

pub fn catalog_fingerprint(config: &Path) -> Result<[u8; 32], ()> {
    catalog_sample(config).map(|sample| sample.0)
}

pub fn fingerprint(config: &Path) -> Result<[u8; 32], ()> {
    let doc = config_doc(config)?;
    let profile = selected_profile(&doc)?;
    let get = |key: &str| profile.and_then(|p| p.get(key)).or_else(|| doc.get(key));
    let provider = match get("model_provider") {
        Some(value) => value.as_str().filter(|value| !value.is_empty()).ok_or(())?,
        None => "openai",
    };
    if get("openai_base_url").is_some_and(|url| !url.is_str()) {
        return Err(());
    }
    let mut table = doc
        .get("model_providers")
        .and_then(|p| p.get(provider))
        .cloned();
    if (provider != "openai" && table.is_none())
        || table.as_ref().is_some_and(|table| {
            !table.is_table()
                || table.get("base_url").is_some_and(|url| !url.is_str())
                || table
                    .get("requires_openai_auth")
                    .is_some_and(|auth| !auth.is_bool())
        })
    {
        return Err(());
    }
    let no_account = provider != "openai"
        && table
            .as_ref()
            .and_then(|table| table.get("requires_openai_auth"))
            .and_then(toml::Value::as_bool)
            != Some(true);
    if let Some(table) = table.as_mut().and_then(toml::Value::as_table_mut) {
        table.remove("name");
    }
    let mut digest = Sha256::new();
    let route = json!({
        "provider": provider,
        "table": table,
        "native_url": get("openai_base_url"),
        "auth_store": get("cli_auth_credentials_store"),
        "login_method": get("forced_login_method"),
        "login_workspace": get("forced_chatgpt_workspace_id"),
    });
    digest.update(serde_json::to_vec(&route).map_err(|_| ())?);
    let home = config.parent().ok_or(())?;
    if let Some(bytes) = if no_account {
        None
    } else {
        read(&home.join("auth.json"))?
    } {
        let auth: Value = serde_json::from_slice(&bytes).map_err(|_| ())?;
        if !auth.is_object() {
            return Err(());
        }
        use base64::Engine;
        let identity = auth
            .pointer("/tokens/id_token")
            .and_then(Value::as_str)
            .and_then(|token| token.split('.').nth(1))
            .and_then(|part| {
                base64::engine::general_purpose::URL_SAFE_NO_PAD
                    .decode(part)
                    .ok()
            })
            .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok());
        digest.update(
            serde_json::to_vec(&json!({
                "mode": auth.get("auth_mode"),
                "api_key": auth.get("OPENAI_API_KEY"),
                "account": auth.pointer("/tokens/account_id"),
                "subject": identity.as_ref().and_then(|v| v.get("sub")),
            }))
            .map_err(|_| ())?,
        );
    }
    Ok(digest.finalize().into())
}

#[cfg(any(target_os = "macos", windows))]
pub trait CodexAppServerWorker: Send {
    fn snapshot(&self) -> ReloadState;
    fn first_sample_receiver(&self) -> tokio::sync::watch::Receiver<bool>;
    fn stop(self: Box<Self>) -> Pin<Box<dyn Future<Output = ()> + Send>>;
}

#[cfg(any(target_os = "macos", windows))]
pub type WorkerStarter = fn(
    Weak<super::intent_routing::client::Manager>,
    crate::proxy::switch_lock::SwitchLockManager,
    Arc<crate::proxy::client_activity::Activity>,
    Arc<super::agent_connections::Manager>,
) -> Box<dyn CodexAppServerWorker>;

#[cfg(any(target_os = "macos", windows))]
static WORKER_STARTER: OnceLock<WorkerStarter> = OnceLock::new();

/// Register the `varyai-ops` Codex app-server worker starter at startup.
#[cfg(any(target_os = "macos", windows))]
pub fn register_worker_starter(starter: WorkerStarter) {
    let _ = WORKER_STARTER.set(starter);
}

#[cfg(any(target_os = "macos", windows))]
pub fn start(
    manager: Weak<super::intent_routing::client::Manager>,
    locks: crate::proxy::switch_lock::SwitchLockManager,
    requests: Arc<crate::proxy::client_activity::Activity>,
    desktop: Arc<super::agent_connections::Manager>,
) -> Option<Box<dyn CodexAppServerWorker>> {
    WORKER_STARTER
        .get()
        .map(|starter| starter(manager, locks, requests, desktop))
}

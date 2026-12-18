//! Shared Qoder proxy settings helpers and `QoderProxyController` trait facade.
//!
//! Full Qoder certificate management, TLS listener, and endpoint takeover
//! controller live in `varyai_ops::services::qoder_proxy`.

use crate::{database::Database, qoder_config as native};
use serde::Serialize;
use serde_json::Value;
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, OnceLock};

pub const ENABLED_KEY: &str = "qoder_proxy_enabled";
pub const CERTIFICATE_CLEARED_KEY: &str = "qoder_certificate_manually_cleared";

#[derive(Serialize)]
pub struct CertificateStatus {
    pub expires_at: Option<i64>,
    pub expired: bool,
    pub active: bool,
    pub fingerprint: Option<String>,
}

#[derive(Serialize)]
pub struct SettingsSnapshot {
    pub path: String,
    pub content: String,
    pub revision: String,
}

pub fn settings_snapshot() -> Result<SettingsSnapshot, String> {
    use sha2::{Digest, Sha256};
    let path = native::path();
    let (_, bytes) = native::read_at(&path).map_err(|e| e.to_string())?;
    let hash = serde_json::to_vec(&(&path, &bytes)).map_err(|_| native::invalid().to_string())?;
    Ok(SettingsSnapshot {
        path: path.to_string_lossy().into_owned(),
        content: bytes
            .map(String::from_utf8)
            .transpose()
            .map_err(|_| native::invalid().to_string())?
            .unwrap_or_else(|| "{}".into()),
        revision: format!("{:x}", Sha256::digest(hash)),
    })
}

pub fn save_settings(
    db: &Database,
    revision: &str,
    content: &str,
    active: bool,
) -> Result<(), String> {
    let snapshot = settings_snapshot()?;
    if snapshot.revision != revision {
        return Err(native::invalid().to_string());
    }
    let document: Value =
        serde_json::from_str(content).map_err(|_| native::invalid().to_string())?;
    if !document.is_object() || document.get("providers").is_some_and(|v| !v.is_object()) {
        return Err(native::invalid().to_string());
    }
    if active {
        let current: Value =
            serde_json::from_str(&snapshot.content).map_err(|_| native::invalid().to_string())?;
        for p in db
            .get_all_providers("qoder")
            .map_err(|e| e.to_string())?
            .values()
            .filter(|p| p.category.as_deref() != Some("official"))
        {
            let key = native::native_id(&p.id);
            if let Some(old) = current["providers"].get(&key) {
                for field in ["baseUrl", "apiKey"] {
                    if document["providers"][&key][field] != old[field] {
                        return Err("路由开启时模型地址与凭据由 Vary AI 维护，请先关闭 Qoder 接管 / Disable Qoder routing before editing managed endpoints or credentials".into());
                    }
                }
            }
        }
    }
    if settings_snapshot()?.revision != revision {
        return Err(native::invalid().to_string());
    }
    crate::config::atomic_write_private(&native::path(), content.as_bytes())
        .map_err(|e| e.to_string())
}

pub trait QoderProxyController: Send + Sync {
    fn set_app_handle(&self, app: tauri::AppHandle);
    fn is_active(&self) -> bool;
    fn certificate_status(&self) -> CertificateStatus;
    fn allow_certificate_creation(&self) -> Result<(), String>;
    fn clear_certificate(&self) -> Pin<Box<dyn Future<Output = Result<(), String>> + Send + '_>>;
    fn enable<'a>(
        &'a self,
        custom_origin: &'a str,
    ) -> Pin<Box<dyn Future<Output = Result<(), String>> + Send + 'a>>;
    fn suspend(&self) -> Pin<Box<dyn Future<Output = Result<(), String>> + Send + '_>>;
    fn restore(&self) -> Pin<Box<dyn Future<Output = Result<(), String>> + Send + '_>>;
}

struct NoopController;

impl QoderProxyController for NoopController {
    fn set_app_handle(&self, _app: tauri::AppHandle) {}
    fn is_active(&self) -> bool {
        false
    }
    fn certificate_status(&self) -> CertificateStatus {
        CertificateStatus {
            expires_at: None,
            expired: false,
            active: false,
            fingerprint: None,
        }
    }
    fn allow_certificate_creation(&self) -> Result<(), String> {
        Ok(())
    }
    fn clear_certificate(&self) -> Pin<Box<dyn Future<Output = Result<(), String>> + Send + '_>> {
        Box::pin(async { Ok(()) })
    }
    fn enable<'a>(
        &'a self,
        _custom_origin: &'a str,
    ) -> Pin<Box<dyn Future<Output = Result<(), String>> + Send + 'a>> {
        Box::pin(async { Err("Qoder proxy controller is unavailable".into()) })
    }
    fn suspend(&self) -> Pin<Box<dyn Future<Output = Result<(), String>> + Send + '_>> {
        Box::pin(async { Ok(()) })
    }
    fn restore(&self) -> Pin<Box<dyn Future<Output = Result<(), String>> + Send + '_>> {
        Box::pin(async { Ok(()) })
    }
}

pub type ControllerFactory = fn(
    Arc<Database>,
    Arc<crate::proxy::intent::trace::Store>,
) -> Arc<dyn QoderProxyController>;

static CONTROLLER_FACTORY: OnceLock<ControllerFactory> = OnceLock::new();

/// Register the `varyai-ops` Qoder proxy controller factory at startup.
pub fn register_controller_factory(factory: ControllerFactory) {
    let _ = CONTROLLER_FACTORY.set(factory);
}

pub fn new_controller(
    db: Arc<Database>,
    traces: Arc<crate::proxy::intent::trace::Store>,
) -> Arc<dyn QoderProxyController> {
    match CONTROLLER_FACTORY.get() {
        Some(factory) => factory(db, traces),
        None => Arc::new(NoopController),
    }
}

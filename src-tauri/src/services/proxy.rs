//! 代理服务业务逻辑层
//!
//! 提供代理服务器的启动、停止和配置管理

use crate::app_config::AppType;
use crate::config::{get_claude_settings_path, read_json_file, write_json_file};
use crate::database::Database;
use crate::provider::Provider;
use crate::proxy::providers::codex_oauth_auth::CodexOAuthManager;
use crate::proxy::server::ProxyServer;
use crate::proxy::switch_lock::SwitchLockManager;
use crate::proxy::types::*;
use crate::services::provider::{
    build_effective_provider_for_live_with_codex_oauth_manager,
    build_effective_settings_with_common_config,
    write_live_with_common_config_for_codex_oauth_manager,
};
use serde_json::{json, Map, Value};
use std::str::FromStr;
use std::sync::Arc;
use tauri::Emitter;
use tokio::sync::RwLock;

mod catalog_sync;

/// 用于接管 Live 配置时的占位符（避免客户端提示缺少 key，同时不泄露真实 Token）
const PROXY_TOKEN_PLACEHOLDER: &str = "PROXY_MANAGED";

/// 代理接管模式下需要从 Claude Live 配置中移除的"模型覆盖"字段。
///
/// 再由本地代理映射到当前供应商真实模型；`*_MODEL_NAME` 也需要同步接管，
/// 否则 Claude Code 模型菜单会残留上一个供应商的显示名称。
const CLAUDE_MODEL_OVERRIDE_ENV_KEYS: [&str; 12] = [
    "ANTHROPIC_MODEL",
    "ANTHROPIC_REASONING_MODEL", // legacy: 已废弃，但旧配置可能残留
    "ANTHROPIC_DEFAULT_HAIKU_MODEL",
    "ANTHROPIC_DEFAULT_HAIKU_MODEL_NAME",
    "ANTHROPIC_DEFAULT_SONNET_MODEL",
    "ANTHROPIC_DEFAULT_SONNET_MODEL_NAME",
    "ANTHROPIC_DEFAULT_OPUS_MODEL",
    "ANTHROPIC_DEFAULT_OPUS_MODEL_NAME",
    "ANTHROPIC_DEFAULT_FABLE_MODEL",
    "ANTHROPIC_DEFAULT_FABLE_MODEL_NAME",
    "ANTHROPIC_SMALL_FAST_MODEL", // Legacy key (已废弃)：历史版本使用该字段区分 small/fast 模型
    "CLAUDE_CODE_SUBAGENT_MODEL",
];

const CLAUDE_TAKEOVER_HAIKU_MODEL: &str = "claude-haiku-4-5";
const CLAUDE_TAKEOVER_SONNET_MODEL: &str = "claude-sonnet-5";
const CLAUDE_TAKEOVER_OPUS_MODEL: &str = "claude-opus-5";
const CLAUDE_TAKEOVER_FABLE_MODEL: &str = "claude-fable-5";
// 写给 Claude Code 时沿用文档示例的大写形式；解析侧大小写不敏感。
const CLAUDE_ONE_M_MARKER_FOR_CLIENT: &str = "[1M]";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ClaudeTakeoverAuthPolicy {
    PreserveExistingOrAuthToken,
    ManagedAccount { keep_auth_token: bool },
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct CodexAuthFileSnapshot {
    contents: Option<Vec<u8>>,
}

impl CodexAuthFileSnapshot {
    fn capture() -> Result<Self, String> {
        let path = crate::codex_config::get_codex_auth_path();
        match std::fs::read(&path) {
            Ok(contents) => Ok(Self {
                contents: Some(contents),
            }),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                Ok(Self { contents: None })
            }
            Err(error) => Err(format!(
                "读取 Codex auth 失败 ({}): {error}",
                path.display()
            )),
        }
    }

    fn value(&self) -> Result<Option<Value>, String> {
        self.contents
            .as_deref()
            .map(serde_json::from_slice)
            .transpose()
            .map_err(|error| format!("读取 Codex auth 失败: {error}"))
    }
}

/// Owns the exact auth.json generation observed at restore start.
///
/// A plain compare-then-write is unsafe because Codex can replace auth.json
/// between those two operations. We instead atomically move the current path
/// aside, compare the moved bytes, and only install a replacement if the path
/// is still vacant. A newer Codex login therefore always wins.
struct CodexAuthFileTransaction {
    path: std::path::PathBuf,
    quarantined: Option<std::path::PathBuf>,
    installed: Option<Vec<u8>>,
    finished: bool,
}

impl CodexAuthFileTransaction {
    fn begin(expected: &CodexAuthFileSnapshot) -> Result<Self, String> {
        let path = crate::codex_config::get_codex_auth_path();
        let mut transaction = Self {
            path: path.clone(),
            quarantined: None,
            installed: None,
            finished: false,
        };

        let Some(expected_contents) = expected.contents.as_deref() else {
            return match std::fs::read(&path) {
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(transaction),
                Ok(_) => Err(Self::changed_error()),
                Err(error) => Err(format!(
                    "读取 Codex auth 失败 ({}): {error}",
                    path.display()
                )),
            };
        };

        // The no-clobber install/rollback protocol below requires hard links.
        // Probe before moving the live credentials so unsupported custom Codex
        // directories fail closed with auth.json still in place.
        let probe = Self::unique_sibling_path(&path, "restore-probe")?;
        match std::fs::hard_link(&path, &probe) {
            Ok(()) => {
                std::fs::remove_file(&probe).map_err(|error| {
                    format!(
                        "清理 Codex auth 事务能力探针失败 ({}): {error}",
                        probe.display()
                    )
                })?;
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return Err(Self::changed_error());
            }
            Err(error) => {
                return Err(format!(
                    "Codex auth 所在文件系统不支持安全恢复，原凭据未修改 ({}): {error}",
                    path.display()
                ));
            }
        }

        let quarantine = Self::unique_sibling_path(&path, "restore-backup")?;
        match std::fs::rename(&path, &quarantine) {
            Ok(()) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return Err(Self::changed_error());
            }
            Err(error) => {
                return Err(format!(
                    "认领 Codex auth 失败 ({}): {error}",
                    path.display()
                ));
            }
        }
        transaction.quarantined = Some(quarantine.clone());

        let actual = std::fs::read(&quarantine).map_err(|error| {
            format!(
                "读取已认领的 Codex auth 失败 ({}): {error}",
                quarantine.display()
            )
        })?;
        if actual != expected_contents {
            let restore_result = transaction.restore_quarantined_if_vacant();
            transaction.finished = true;
            return match restore_result {
                Ok(()) => Err(Self::changed_error()),
                Err(restore_error) => Err(format!(
                    "{}; 恢复较新的 Codex auth 失败: {restore_error}",
                    Self::changed_error()
                )),
            };
        }

        Ok(transaction)
    }

    fn install(&mut self, replacement: Option<Vec<u8>>) -> Result<(), String> {
        let Some(contents) = replacement else {
            return Ok(());
        };

        if let Some(parent) = self.path.parent() {
            std::fs::create_dir_all(parent).map_err(|error| {
                format!("创建 Codex auth 目录失败 ({}): {error}", parent.display())
            })?;
        }
        let temporary = Self::unique_sibling_path(&self.path, "restore-new")?;
        let write_result = (|| -> Result<(), String> {
            let mut options = std::fs::OpenOptions::new();
            options.write(true).create_new(true);
            #[cfg(unix)]
            {
                use std::os::unix::fs::OpenOptionsExt;
                options.mode(0o600);
            }
            let mut file = options.open(&temporary).map_err(|error| {
                format!(
                    "创建 Codex auth 临时文件失败 ({}): {error}",
                    temporary.display()
                )
            })?;
            use std::io::Write;
            file.write_all(&contents)
                .and_then(|_| file.flush())
                .map_err(|error| {
                    format!(
                        "写入 Codex auth 临时文件失败 ({}): {error}",
                        temporary.display()
                    )
                })?;
            drop(file);

            match std::fs::hard_link(&temporary, &self.path) {
                Ok(()) => Ok(()),
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
                    Err(Self::changed_error())
                }
                Err(error) => Err(format!(
                    "安装 Codex auth 失败 ({}): {error}",
                    self.path.display()
                )),
            }
        })();
        let _ = std::fs::remove_file(&temporary);

        if let Err(error) = write_result {
            // If Codex created a newer path while the expected generation was
            // quarantined, never put the older generation back over it.
            if self.path.exists() {
                self.discard_quarantined();
                self.finished = true;
            }
            return Err(error);
        }

        self.installed = Some(contents);
        Ok(())
    }

    fn commit(mut self) -> Result<(), String> {
        self.discard_quarantined();
        self.finished = true;
        Ok(())
    }

    fn rollback(mut self) -> Result<(), String> {
        let result = self.rollback_inner();
        self.finished = true;
        result
    }

    fn rollback_inner(&mut self) -> Result<(), String> {
        if let Some(installed) = self.installed.take() {
            let replacement_quarantine = Self::unique_sibling_path(&self.path, "restore-rollback")?;
            match std::fs::rename(&self.path, &replacement_quarantine) {
                Ok(()) => {
                    let current = std::fs::read(&replacement_quarantine).map_err(|error| {
                        format!(
                            "读取待回滚 Codex auth 失败 ({}): {error}",
                            replacement_quarantine.display()
                        )
                    })?;
                    if current == installed {
                        std::fs::remove_file(&replacement_quarantine).map_err(|error| {
                            format!(
                                "删除待回滚 Codex auth 失败 ({}): {error}",
                                replacement_quarantine.display()
                            )
                        })?;
                    } else {
                        // Codex replaced our installed generation. Restore that
                        // newer file if the path is still vacant and discard the
                        // old expected generation.
                        Self::restore_file_if_vacant(&replacement_quarantine, &self.path)?;
                        self.discard_quarantined();
                        return Ok(());
                    }
                }
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                    // A concurrent logout removed our generation. Missing auth
                    // is newer state too; do not resurrect the old credentials.
                    self.discard_quarantined();
                    return Ok(());
                }
                Err(error) => {
                    return Err(format!(
                        "回滚 Codex auth 失败 ({}): {error}",
                        self.path.display()
                    ));
                }
            }
        }

        self.restore_quarantined_if_vacant()
    }

    fn restore_quarantined_if_vacant(&mut self) -> Result<(), String> {
        let Some(quarantined) = self.quarantined.take() else {
            return Ok(());
        };
        Self::restore_file_if_vacant(&quarantined, &self.path)
    }

    fn restore_file_if_vacant(
        source: &std::path::Path,
        destination: &std::path::Path,
    ) -> Result<(), String> {
        match std::fs::hard_link(source, destination) {
            Ok(()) => {
                std::fs::remove_file(source).map_err(|error| {
                    format!(
                        "清理 Codex auth 事务文件失败 ({}): {error}",
                        source.display()
                    )
                })?;
                Ok(())
            }
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
                // The destination was recreated by Codex and is newer than the
                // quarantined generation.
                std::fs::remove_file(source).map_err(|remove_error| {
                    format!(
                        "清理旧 Codex auth 事务文件失败 ({}): {remove_error}",
                        source.display()
                    )
                })?;
                Ok(())
            }
            Err(error) => Err(format!(
                "恢复 Codex auth 事务文件失败 ({} -> {}): {error}",
                source.display(),
                destination.display()
            )),
        }
    }

    fn discard_quarantined(&mut self) {
        if let Some(path) = self.quarantined.take() {
            if let Err(error) = std::fs::remove_file(&path) {
                log::warn!(
                    "清理旧 Codex auth 事务文件失败 ({}): {error}",
                    path.display()
                );
            }
        }
    }

    fn unique_sibling_path(
        path: &std::path::Path,
        label: &str,
    ) -> Result<std::path::PathBuf, String> {
        let parent = path
            .parent()
            .ok_or_else(|| format!("无效的 Codex auth 路径: {}", path.display()))?;
        let file_name = path
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("auth.json");
        Ok(parent.join(format!(
            ".{file_name}.cc-switch-{label}-{}",
            uuid::Uuid::new_v4()
        )))
    }

    fn changed_error() -> String {
        "Codex auth 在恢复期间发生变化；为避免覆盖新凭据，本次恢复已取消，请重试".to_string()
    }
}

impl Drop for CodexAuthFileTransaction {
    fn drop(&mut self) {
        if !self.finished {
            if let Err(error) = self.rollback_inner() {
                log::error!("Codex auth 事务自动回滚失败: {error}");
            }
        }
    }
}

#[derive(Debug, Clone, Copy, Default)]
pub struct HotSwitchOutcome {
    pub logical_target_changed: bool,
}

pub(crate) struct StartupRestoreGuard {
    tx: Arc<tokio::sync::watch::Sender<bool>>,
}

impl Drop for StartupRestoreGuard {
    fn drop(&mut self) {
        self.tx.send_replace(true);
    }
}

#[derive(Clone)]
pub struct ProxyService {
    db: Arc<Database>,
    codex_oauth_manager: Arc<CodexOAuthManager>,
    server: Arc<RwLock<Option<ProxyServer>>>,
    server_start_lock: Arc<tokio::sync::Mutex<()>>,
    /// AppHandle，用于传递给 ProxyServer 以支持故障转移时的 UI 更新
    app_handle: Arc<RwLock<Option<tauri::AppHandle>>>,
    switch_locks: SwitchLockManager,
    /// Reconnection may wait for a closed client; it must not queue local configuration writes.
    trae_audit_lock: Arc<tokio::sync::Mutex<()>>,
    trae_refresh: Arc<[tokio::sync::Notify; 2]>,
    qoder: Arc<super::qoder_proxy::Manager>,
    doubaowork: Arc<super::doubao_work::Manager>,
    pub(crate) pi_routing: Arc<super::pi_routing::Manager>,
    pub(crate) intent_runtime: Arc<crate::proxy::intent::Runtime>,
    pub(crate) agent_connections: Arc<super::agent_connections::Manager>,
    global_routing_lock: Arc<tokio::sync::Mutex<()>>,
    catalog_sync: Arc<catalog_sync::CatalogSync>,
    pub(crate) intent_client: Arc<super::intent_routing::client::Manager>,
    native_checkpoint_key: std::path::PathBuf,
    codex_thread_worker: Arc<std::sync::Mutex<Option<tokio::task::AbortHandle>>>,
    #[cfg(any(target_os = "macos", windows))]
    codex_app_server_worker: Arc<std::sync::Mutex<Option<super::codex_app_server::Worker>>>,
    startup_restore: Arc<tokio::sync::watch::Sender<bool>>,
    upstream_protocol_backfill_inflight:
        Arc<std::sync::Mutex<std::collections::HashSet<(String, String)>>>,
}

impl ProxyService {
    pub fn new(db: Arc<Database>) -> Self {
        let codex_oauth_manager = Arc::new(CodexOAuthManager::new(
            crate::config::get_device_config_dir(),
        ));

        Self::new_with_codex_oauth_manager(db, codex_oauth_manager)
    }

    pub fn new_with_codex_oauth_manager(
        db: Arc<Database>,
        codex_oauth_manager: Arc<CodexOAuthManager>,
    ) -> Self {
        #[cfg(not(test))]
        let pi_path = super::pi_routing::settings_path();
        #[cfg(test)]
        let pi_path = std::env::temp_dir()
            .join(format!("vary-pi-test-{}", uuid::Uuid::new_v4()))
            .join("pi-routing.json");
        #[allow(unused_mut)]
        let mut runtime = crate::proxy::intent::Runtime::default();
        #[cfg(not(test))]
        {
            runtime.connections = crate::proxy::connections::Connections::with_desktop(
                crate::config::get_app_config_dir().join("claude-desktop.model"),
                crate::claude_desktop_config::selector_roots(),
            )
            .unwrap_or_default();
            runtime.traces = Arc::new(
                crate::proxy::intent::trace::Store::with_history(
                    crate::config::get_app_config_dir().join("routing-history"),
                )
                .unwrap_or_default()
                .with_gateway_index(&crate::config::get_device_config_dir()),
            );
        }
        let intent_runtime = Arc::new(runtime);
        #[cfg(not(test))]
        let (intent_config, intent_receipt) = (
            crate::codex_config::get_codex_config_path(),
            crate::config::get_app_config_dir().join("intent-routing-client.json"),
        );
        #[cfg(test)]
        let (intent_config, intent_receipt) = (
            pi_path.with_file_name("codex.toml"),
            pi_path.with_file_name("intent-routing-client.json"),
        );
        let native_checkpoint_key = intent_receipt.with_file_name("intent-routing-checkpoint.key");
        let agent_connections = Arc::new(super::agent_connections::Manager {
            root: intent_receipt.with_file_name("agent-connections"),
        });
        for app in super::agent_connections::APPS
            .iter()
            .filter(|app| **app != "codex")
        {
            if agent_connections
                .status(app)
                .is_ok_and(|status| status.configured)
            {
                if let Ok(Some(receipt)) = agent_connections.load(app) {
                    if !receipt.suspended {
                        let _ = intent_runtime.connections.install(&receipt);
                    }
                }
            }
        }
        for edition in super::trae_bridge::shared::Edition::ALL {
            if db.get_bool_flag(edition.consent_key()).unwrap_or(false) {
                let _ = agent_connections
                    .bridge_for(edition)
                    .restore_admission(|receipt| match receipt {
                        Some(receipt) => intent_runtime.connections.install(receipt),
                        None => {
                            intent_runtime
                                .connections
                                .revoke(edition.app(), "trae_admission_unavailable");
                            Ok(())
                        }
                    });
            }
        }
        let intent_client = Arc::new(super::intent_routing::client::Manager::new(
            intent_config,
            intent_receipt,
            intent_runtime.clone(),
        ));
        let global_routing_lock: Arc<tokio::sync::Mutex<()>> = Arc::default();
        {
            let db = db.clone();
            let codex_oauth_manager = codex_oauth_manager.clone();
            let weak_runtime = Arc::downgrade(&intent_runtime);
            let lock = global_routing_lock.clone();
            intent_runtime.set_global_refresher(Arc::new(move || {
                let db = db.clone();
                let codex_oauth_manager = codex_oauth_manager.clone();
                let weak_runtime = weak_runtime.clone();
                let lock = lock.clone();
                Box::pin(async move {
                    let Some(runtime) = weak_runtime.upgrade() else {
                        return Err("intentRouting.failed".into());
                    };
                    Self::ensure_global_routing_with(db, codex_oauth_manager, runtime, lock).await
                })
            }));
        }
        {
            let db = db.clone();
            let codex_oauth_manager = codex_oauth_manager.clone();
            let weak_runtime = Arc::downgrade(&intent_runtime);
            let menu_lock: Arc<tokio::sync::Mutex<()>> = Arc::default();
            intent_runtime.set_menu_refresher(Some(Arc::new(move || {
                let db = db.clone();
                let codex_oauth_manager = codex_oauth_manager.clone();
                let weak_runtime = weak_runtime.clone();
                let menu_lock = menu_lock.clone();
                Box::pin(async move {
                    let Some(runtime) = weak_runtime.upgrade() else {
                        return Err("intentRouting.failed".into());
                    };
                    Self::refresh_codex_menu_with(db, codex_oauth_manager, runtime, menu_lock).await
                })
            })));
        }
        Self {
            pi_routing: Arc::new(super::pi_routing::Manager::new(pi_path)),
            qoder: Arc::new(super::qoder_proxy::Manager::with_traces(
                db.clone(),
                intent_runtime.traces.clone(),
            )),
            intent_runtime,
            agent_connections,
            global_routing_lock,
            catalog_sync: Arc::default(),
            intent_client,
            native_checkpoint_key,
            codex_thread_worker: Arc::default(),
            #[cfg(any(target_os = "macos", windows))]
            codex_app_server_worker: Arc::default(),
            startup_restore: Arc::new(tokio::sync::watch::channel(true).0),
            doubaowork: Arc::new(super::doubao_work::Manager::default()),
            db,
            codex_oauth_manager,
            server: Arc::new(RwLock::new(None)),
            server_start_lock: Arc::default(),
            app_handle: Arc::new(RwLock::new(None)),
            switch_locks: SwitchLockManager::new(),
            trae_audit_lock: Arc::new(tokio::sync::Mutex::new(())),
            trae_refresh: Arc::default(),
            upstream_protocol_backfill_inflight: Arc::default(),
        }
    }

    #[cfg(test)]
    fn apply_claude_takeover_fields(config: &mut Value, proxy_url: &str) {
        Self::apply_claude_takeover_fields_with_policy(
            config,
            proxy_url,
            ClaudeTakeoverAuthPolicy::PreserveExistingOrAuthToken,
        );
    }

    fn apply_claude_takeover_fields_for_provider(
        config: &mut Value,
        proxy_url: &str,
        provider: &Provider,
    ) {
        let auth_policy = if provider.uses_managed_account_auth() {
            // Codex 系（含仅凭 base_url 识别、无 provider_type meta 的）必须保留
            // ANTHROPIC_AUTH_TOKEN 占位符：Claude Code 缺该键会弹登录提示（#3784）。
            // Copilot 默认同样注入 AUTH_TOKEN 占位符：Claude Code（实测 2.1.220）
            // 对 ANTHROPIC_API_KEY 会弹"是否使用该自定义 key"确认框且默认
            // "No (recommended)"，按默认走后占位符被忽略、落入 Not logged in
            // （并非 sk-ant-* 格式校验——headless 下占位符原样出站）；AUTH_TOKEN
            // 作为网关 Bearer 被直接信任，零弹窗。仅当供应商表单显式选择了
            // ANTHROPIC_API_KEY（meta.apiKeyField）时才保留 API_KEY 占位，以规避
            // 与 /login 管理的 key 冲突（#1049）。
            ClaudeTakeoverAuthPolicy::ManagedAccount {
                keep_auth_token: !provider.is_github_copilot()
                    || !provider.claude_uses_api_key_field(),
            }
        } else {
            ClaudeTakeoverAuthPolicy::PreserveExistingOrAuthToken
        };
        // Copilot/Codex 接管时 live config 可能还是旧供应商；显示模型必须跟随目标 provider。
        let takeover_model_fields = if provider.uses_managed_account_auth() {
            Self::build_claude_takeover_model_fields(&provider.settings_config)
        } else {
            Self::build_claude_takeover_model_fields(config)
        };

        Self::apply_claude_takeover_fields_with_policy_and_models(
            config,
            proxy_url,
            auth_policy,
            takeover_model_fields,
        );
    }

    fn apply_claude_takeover_fields_with_policy(
        config: &mut Value,
        proxy_url: &str,
        auth_policy: ClaudeTakeoverAuthPolicy,
    ) {
        // 必须在 remove/insert 前 snapshot：避免读到自己刚写入的接管别名。
        let takeover_model_fields = Self::build_claude_takeover_model_fields(config);

        Self::apply_claude_takeover_fields_with_policy_and_models(
            config,
            proxy_url,
            auth_policy,
            takeover_model_fields,
        );
    }

    fn apply_claude_takeover_fields_with_policy_and_models(
        config: &mut Value,
        proxy_url: &str,
        auth_policy: ClaudeTakeoverAuthPolicy,
        takeover_model_fields: Vec<(&'static str, String)>,
    ) {
        if !config.is_object() {
            *config = json!({});
        }

        let root = config
            .as_object_mut()
            .expect("Claude config should be normalized to an object");
        let env = root.entry("env".to_string()).or_insert_with(|| json!({}));
        if !env.is_object() {
            *env = json!({});
        }

        let env = env
            .as_object_mut()
            .expect("Claude env should be normalized to an object");
        env.insert("ANTHROPIC_BASE_URL".to_string(), json!(proxy_url));

        for key in CLAUDE_MODEL_OVERRIDE_ENV_KEYS {
            env.remove(key);
        }

        for (key, value) in takeover_model_fields {
            env.insert(key.to_string(), Value::String(value));
        }

        let token_keys = [
            "ANTHROPIC_AUTH_TOKEN",
            "ANTHROPIC_API_KEY",
            "OPENROUTER_API_KEY",
            "OPENAI_API_KEY",
        ];

        match auth_policy {
            ClaudeTakeoverAuthPolicy::PreserveExistingOrAuthToken => {
                let mut replaced_any = false;
                for key in token_keys {
                    if env.contains_key(key) {
                        env.insert(key.to_string(), json!(PROXY_TOKEN_PLACEHOLDER));
                        replaced_any = true;
                    }
                }

                if !replaced_any {
                    env.insert(
                        "ANTHROPIC_AUTH_TOKEN".to_string(),
                        json!(PROXY_TOKEN_PLACEHOLDER),
                    );
                }
            }
            ClaudeTakeoverAuthPolicy::ManagedAccount { keep_auth_token } => {
                for key in token_keys {
                    env.remove(key);
                }
                // 只注入一个认证键：两者同时存在会触发 Claude Code 的
                // "Both ANTHROPIC_AUTH_TOKEN and ANTHROPIC_API_KEY set" 警告（#4919）。
                // - Codex 系保留 AUTH_TOKEN：缺该键 Claude Code 会弹登录提示（#3784）。
                //   无条件注入而非"已存在才保留"：热切换路径传入的是 provider
                //   settings（预设不含该键），且旧版接管已把存量用户 live 中的键删光。
                // - Copilot 默认 AUTH_TOKEN：API_KEY 占位符会触发 Claude Code 的
                //   自定义 key 确认框（默认 "No (recommended)"），按默认走即
                //   Not logged in；仅当表单显式选择了 ANTHROPIC_API_KEY 时才用
                //   API_KEY 占位以规避 /login key 冲突（#1049）。
                if keep_auth_token {
                    env.insert(
                        "ANTHROPIC_AUTH_TOKEN".to_string(),
                        json!(PROXY_TOKEN_PLACEHOLDER),
                    );
                } else {
                    env.insert(
                        "ANTHROPIC_API_KEY".to_string(),
                        json!(PROXY_TOKEN_PLACEHOLDER),
                    );
                }
            }
        }
    }

    fn build_claude_takeover_model_fields(config: &Value) -> Vec<(&'static str, String)> {
        let Some(env) = config.get("env").and_then(Value::as_object) else {
            return Vec::new();
        };

        let default_model = Self::claude_env_string(env, "ANTHROPIC_MODEL");
        let small_fast_model = Self::claude_env_string(env, "ANTHROPIC_SMALL_FAST_MODEL");
        let haiku_model = Self::claude_env_string(env, "ANTHROPIC_DEFAULT_HAIKU_MODEL")
            .or(small_fast_model)
            .or(default_model);
        let sonnet_model = Self::claude_env_string(env, "ANTHROPIC_DEFAULT_SONNET_MODEL")
            .or(default_model)
            .or(small_fast_model);
        let opus_model = Self::claude_env_string(env, "ANTHROPIC_DEFAULT_OPUS_MODEL")
            .or(default_model)
            .or(small_fast_model);
        // Fable 未配置时不写稳定别名；映射侧会 fable→opus 降级（与官方一致）。
        let fable_model = Self::claude_env_string(env, "ANTHROPIC_DEFAULT_FABLE_MODEL");

        let subagent_model = Self::claude_env_string(env, "CLAUDE_CODE_SUBAGENT_MODEL");

        let mut fields = Vec::with_capacity(9);
        Self::push_claude_takeover_role_fields(
            &mut fields,
            env,
            "ANTHROPIC_DEFAULT_HAIKU_MODEL",
            "ANTHROPIC_DEFAULT_HAIKU_MODEL_NAME",
            CLAUDE_TAKEOVER_HAIKU_MODEL,
            false,
            haiku_model,
        );
        Self::push_claude_takeover_role_fields(
            &mut fields,
            env,
            "ANTHROPIC_DEFAULT_SONNET_MODEL",
            "ANTHROPIC_DEFAULT_SONNET_MODEL_NAME",
            CLAUDE_TAKEOVER_SONNET_MODEL,
            true,
            sonnet_model,
        );
        Self::push_claude_takeover_role_fields(
            &mut fields,
            env,
            "ANTHROPIC_DEFAULT_OPUS_MODEL",
            "ANTHROPIC_DEFAULT_OPUS_MODEL_NAME",
            CLAUDE_TAKEOVER_OPUS_MODEL,
            true,
            opus_model,
        );
        Self::push_claude_takeover_role_fields(
            &mut fields,
            env,
            "ANTHROPIC_DEFAULT_FABLE_MODEL",
            "ANTHROPIC_DEFAULT_FABLE_MODEL_NAME",
            CLAUDE_TAKEOVER_FABLE_MODEL,
            true,
            fable_model,
        );
        if let Some(subagent_model) = subagent_model {
            fields.push(("CLAUDE_CODE_SUBAGENT_MODEL", subagent_model.to_string()));
        }
        fields
    }

    fn push_claude_takeover_role_fields(
        fields: &mut Vec<(&'static str, String)>,
        env: &Map<String, Value>,
        model_key: &'static str,
        name_key: &'static str,
        takeover_model: &'static str,
        supports_one_m: bool,
        upstream_model: Option<&str>,
    ) {
        let Some(upstream_model) = upstream_model else {
            return;
        };

        let mut client_model = takeover_model.to_string();
        if supports_one_m && Self::has_claude_one_m_marker(upstream_model) {
            client_model.push_str(CLAUDE_ONE_M_MARKER_FOR_CLIENT);
        }
        fields.push((model_key, client_model));

        let display_name = Self::claude_env_string(env, name_key)
            .map(str::to_string)
            .unwrap_or_else(|| Self::strip_claude_one_m_marker(upstream_model));
        if !display_name.is_empty() {
            fields.push((name_key, display_name));
        }
    }

    fn claude_env_string<'a>(env: &'a Map<String, Value>, key: &str) -> Option<&'a str> {
        env.get(key)
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|value| !value.is_empty())
    }

    fn has_claude_one_m_marker(model: &str) -> bool {
        model
            .trim_end()
            .to_ascii_lowercase()
            .ends_with(crate::claude_desktop_config::ONE_M_CONTEXT_MARKER)
    }

    fn strip_claude_one_m_marker(model: &str) -> String {
        crate::proxy::model_mapper::strip_one_m_suffix_for_upstream(model)
            .trim()
            .to_string()
    }

    fn claude_provider_with_effective_settings(
        &self,
        provider: &Provider,
    ) -> Result<Provider, String> {
        let mut effective_provider = provider.clone();
        effective_provider.settings_config = build_effective_settings_with_common_config(
            self.db.as_ref(),
            &AppType::Claude,
            provider,
        )
        .map_err(|e| format!("构建 claude 有效配置失败: {e}"))?;
        Ok(effective_provider)
    }

    pub async fn sync_claude_live_from_provider_while_proxy_active(
        &self,
        provider: &Provider,
    ) -> Result<(), String> {
        let effective_provider = self.claude_provider_with_effective_settings(provider)?;
        let mut effective_settings = effective_provider.settings_config.clone();
        let (proxy_url, _) = self.build_proxy_urls().await?;

        Self::apply_claude_takeover_fields_for_provider(
            &mut effective_settings,
            &proxy_url,
            &effective_provider,
        );
        self.write_claude_live(&effective_settings)?;
        Ok(())
    }

    pub async fn sync_codex_live_from_provider_while_proxy_active(
        &self,
        provider: &Provider,
    ) -> Result<(), String> {
        self.sync_codex_live_from_provider_while_proxy_active_guarded(provider, None, None)
            .await
    }

    pub(crate) async fn sync_codex_live_from_provider_while_proxy_active_guarded(
        &self,
        provider: &Provider,
        outgoing_managed_account_id: Option<&str>,
        expected_outgoing_refresh_token: Option<&str>,
    ) -> Result<(), String> {
        let existing_live = self.read_codex_live().ok();
        let mut effective_settings = build_effective_provider_for_live_with_codex_oauth_manager(
            self.db.as_ref(),
            &AppType::Codex,
            provider,
            &self.codex_oauth_manager,
        )
        .map_err(|e| format!("构建 codex 有效配置失败: {e}"))?
        .settings_config;
        if let Some(existing_live) = existing_live.as_ref() {
            Self::preserve_toml_mcp_servers_from_existing_config(
                &mut effective_settings,
                existing_live,
            )?;
        }
        let (_, proxy_codex_base_url) = self.build_proxy_urls().await?;

        Self::apply_codex_takeover_fields_for_provider(
            &mut effective_settings,
            &proxy_codex_base_url,
            provider,
        )?;

        if let (Some(account_id), Some(expected_refresh_token)) =
            (outgoing_managed_account_id, expected_outgoing_refresh_token)
        {
            crate::codex_config::ensure_codex_live_auth_unchanged_for_managed_account(
                account_id,
                expected_refresh_token,
            )
            .map_err(|error| error.to_string())?;
        }

        self.write_codex_takeover_live_for_provider(&effective_settings, Some(provider))?;
        Ok(())
    }

    pub async fn sync_gemini_live_from_provider_while_proxy_active(
        &self,
        provider: &Provider,
    ) -> Result<(), String> {
        let mut effective_provider = provider.clone();
        effective_provider.settings_config = build_effective_settings_with_common_config(
            self.db.as_ref(),
            &AppType::Gemini,
            provider,
        )
        .map_err(|e| format!("Failed to build Gemini configuration: {e}"))?;
        let (proxy_url, _) = self.build_proxy_urls().await?;
        let settings = &mut effective_provider.settings_config;
        settings["env"]["GOOGLE_GEMINI_BASE_URL"] = json!(proxy_url);
        settings["env"]["GEMINI_API_KEY"] = json!(PROXY_TOKEN_PLACEHOLDER);
        crate::services::provider::write_gemini_live(&effective_provider)
            .map_err(|e| format!("Failed to write Gemini configuration: {e}"))
    }

    pub async fn sync_grok_live_from_provider_while_proxy_active(
        &self,
        provider: &Provider,
    ) -> Result<(), String> {
        let existing_live = self.read_grok_live().ok();
        let mut effective_settings = build_effective_settings_with_common_config(
            self.db.as_ref(),
            &AppType::GrokBuild,
            provider,
        )
        .map_err(|e| format!("构建 Grok Build 有效配置失败: {e}"))?;
        if let Some(existing_live) = existing_live.as_ref() {
            Self::preserve_toml_mcp_servers_from_existing_config(
                &mut effective_settings,
                existing_live,
            )?;
        }
        let (proxy_url, _) = self.build_proxy_urls().await?;
        let proxy_grok_base_url = format!("{}/grokbuild/v1", proxy_url.trim_end_matches('/'));
        Self::apply_grok_takeover_fields(&mut effective_settings, &proxy_grok_base_url)?;
        self.write_grok_live(&effective_settings)
    }

    fn get_current_provider_for_app(&self, app_type: &AppType) -> Result<Option<Provider>, String> {
        let Some(current_id) = crate::settings::get_effective_current_provider(&self.db, app_type)
            .map_err(|e| format!("获取 {app_type:?} 当前供应商失败: {e}"))?
        else {
            return Ok(None);
        };

        self.db
            .get_provider_by_id(&current_id, app_type.as_str())
            .map_err(|e| format!("读取 {app_type:?} 当前供应商失败: {e}"))
    }

    fn should_preserve_current_codex_auth(&self) -> Result<bool, String> {
        // Unknown current state is handled conservatively: preserving the live
        // auth file cannot roll a refresh generation back, while restoring an
        // unclassified legacy backup can. A concrete non-official provider is
        // the only case where its stored auth should replace the live file.
        Ok(self
            .get_current_provider_for_app(&AppType::Codex)?
            .as_ref()
            .is_none_or(crate::proxy::providers::is_codex_official_provider))
    }

    /// Official Codex auth is a live, independently rotating login. A takeover
    /// backup may restore config/catalog, but must never freeze refresh tokens
    /// that Codex CLI can advance while the proxy is active.
    fn strip_current_official_codex_auth_from_backup(
        &self,
        config: &mut Value,
    ) -> Result<(), String> {
        if self.should_preserve_current_codex_auth()? {
            if let Some(root) = config.as_object_mut() {
                root.remove("auth");
            }
        }
        Ok(())
    }

    async fn rollback_failed_takeover_activation(
        &self,
        app_type: &AppType,
        codex_snapshot: Option<&crate::codex_config::CodexLiveStateSnapshot>,
    ) -> Result<(), String> {
        if let Some(snapshot) = codex_snapshot {
            return snapshot
                .restore_preserving_newer_same_account_auth()
                .map_err(|error| error.to_string());
        }
        self.restore_live_config_for_app_inner(app_type).await
    }

    async fn refresh_active_target_from_current_provider(&self, app_type: &AppType) {
        let Ok(Some(provider)) = self.get_current_provider_for_app(app_type) else {
            return;
        };
        if let Some(server) = self.server.read().await.as_ref() {
            server
                .set_active_target(app_type.as_str(), &provider.id, &provider.name)
                .await;
        }
    }

    async fn rollback_hot_switch_preparation(
        &self,
        app_type: &AppType,
        previous_backup: Option<&LiveBackup>,
        previous_provider_id: Option<&str>,
        should_sync_backup: bool,
        live_taken_over: bool,
        previous_codex_live_state: Option<&crate::codex_config::CodexLiveStateSnapshot>,
    ) {
        if !should_sync_backup {
            return;
        }

        let rollback_result = match previous_backup {
            Some(backup) => {
                self.db
                    .save_live_backup(app_type.as_str(), &backup.original_config)
                    .await
            }
            None => self.db.delete_live_backup(app_type.as_str()).await,
        };
        if let Err(error) = rollback_result {
            log::error!("{} 热切换失败后恢复原备份失败: {error}", app_type.as_str());
        }

        if let Some(previous_live) = previous_codex_live_state {
            if let Err(error) = previous_live.restore_preserving_newer_same_account_auth() {
                log::error!(
                    "{} 热切换失败后恢复 Codex Live 状态失败: {error}",
                    app_type.as_str()
                );
            }
            return;
        }

        let Some(previous_provider_id) = previous_provider_id else {
            return;
        };
        let Ok(Some(previous_provider)) = self
            .db
            .get_provider_by_id(previous_provider_id, app_type.as_str())
        else {
            return;
        };

        let live_result = if matches!(app_type, AppType::Claude) {
            self.sync_claude_live_from_provider_while_proxy_active(&previous_provider)
                .await
        } else if live_taken_over && matches!(app_type, AppType::Codex) {
            self.sync_codex_live_from_provider_while_proxy_active(&previous_provider)
                .await
        } else if live_taken_over && matches!(app_type, AppType::GrokBuild) {
            self.sync_grok_live_from_provider_while_proxy_active(&previous_provider)
                .await
        } else if live_taken_over && matches!(app_type, AppType::Gemini) {
            self.sync_gemini_live_from_provider_while_proxy_active(&previous_provider)
                .await
        } else {
            Ok(())
        };
        if let Err(error) = live_result {
            log::error!(
                "{} 热切换失败后恢复原 Live 配置失败: {error}",
                app_type.as_str()
            );
        }
    }

    fn require_current_provider_for_app(&self, app_type: &AppType) -> Result<Provider, String> {
        self.get_current_provider_for_app(app_type)?
            .ok_or_else(|| format!("{app_type:?} 当前供应商不存在，无法接管 Live 配置"))
    }

    /// 设置 AppHandle（在应用初始化时调用）
    pub fn set_app_handle(&self, handle: tauri::AppHandle) {
        self.qoder.set_app_handle(handle.clone());
        futures::executor::block_on(async {
            *self.app_handle.write().await = Some(handle);
        });
    }

    pub(crate) fn begin_startup_restore(&self) -> StartupRestoreGuard {
        self.startup_restore.send_replace(false);
        StartupRestoreGuard {
            tx: self.startup_restore.clone(),
        }
    }

    pub(crate) async fn wait_for_startup_restore(&self, timeout: std::time::Duration) {
        let mut rx = self.startup_restore.subscribe();
        if *rx.borrow() {
            return;
        }
        let _ = tokio::time::timeout(timeout, rx.wait_for(|ready| *ready)).await;
    }

    pub(crate) fn start_codex_app_server_worker(&self) {
        #[cfg(any(target_os = "macos", windows))]
        if let Ok(mut worker) = self.codex_app_server_worker.lock() {
            if worker.is_none() {
                *worker = Some(super::codex_app_server::start(
                    Arc::downgrade(&self.intent_client),
                    self.switch_locks.clone(),
                    self.intent_runtime.codex_activity.clone(),
                    self.agent_connections.clone(),
                ));
            }
        }
    }

    pub(crate) async fn wait_codex_app_server_first_sample(&self, timeout: std::time::Duration) {
        #[cfg(any(target_os = "macos", windows))]
        {
            let receiver = self
                .codex_app_server_worker
                .lock()
                .ok()
                .and_then(|worker| worker.as_ref().map(|w| w.first_sample_receiver()));
            if let Some(mut rx) = receiver {
                if !*rx.borrow() {
                    let _ = tokio::time::timeout(timeout, rx.wait_for(|ready| *ready)).await;
                }
            }
        }
        #[cfg(not(any(target_os = "macos", windows)))]
        let _ = timeout;
    }

    pub(crate) async fn stop_codex_app_server_worker(&self) {
        #[cfg(any(target_os = "macos", windows))]
        {
            let worker = self
                .codex_app_server_worker
                .lock()
                .ok()
                .and_then(|mut worker| worker.take());
            if let Some(worker) = worker {
                worker.stop().await;
            }
        }
    }

    pub(crate) fn codex_reload_state(&self) -> Option<super::agent_connections::ReloadState> {
        #[cfg(any(target_os = "macos", windows))]
        {
            self.codex_app_server_worker
                .lock()
                .ok()?
                .as_ref()
                .map(|worker| worker.snapshot())
        }
        #[cfg(not(any(target_os = "macos", windows)))]
        {
            None
        }
    }

    pub(crate) async fn lock_switch_for_app(
        &self,
        app_type: &str,
    ) -> tokio::sync::OwnedMutexGuard<()> {
        self.switch_locks.lock_for_app(app_type).await
    }

    async fn lock_trae_audit(&self) -> tokio::sync::OwnedMutexGuard<()> {
        self.trae_audit_lock.clone().lock_owned().await
    }

    /// 该应用是否正有切换 / 接管操作在进行中。见 `SwitchLockManager::is_locked_for_app`。
    pub(crate) async fn is_switch_in_progress_for_app(&self, app_type: &str) -> bool {
        self.switch_locks.is_locked_for_app(app_type).await
    }

    /// Security inspection requires local routing; disabling inspection leaves routing active.
    pub async fn update_security_audit_settings(
        &self,
        settings: &crate::database::SecurityAuditSettings,
    ) -> Result<(), String> {
        if settings.enabled && !self.is_running().await {
            self.start().await?;
        }
        crate::proxy::security::runtime::update_security_runtime(&self.db, |db| {
            db.update_security_settings(settings)
        })
        .map_err(|e| e.to_string())?;
        if let Some(app) = self.app_handle.read().await.as_ref() {
            crate::tray::update_security_audit_icon(app, settings.enabled);
        }
        Ok(())
    }

    /// 启动代理服务器
    pub async fn start(&self) -> Result<ProxyServerInfo, String> {
        // Independent Agent operations may share the first gateway startup.
        let _start_guard = self.server_start_lock.lock().await;
        // 1. 启动时自动设置 proxy_enabled = true
        let mut global_config = self
            .db
            .get_global_proxy_config()
            .await
            .map_err(|e| format!("获取全局代理配置失败: {e}"))?;

        if !global_config.proxy_enabled {
            global_config.proxy_enabled = true;
            self.db
                .update_global_proxy_config(global_config.clone())
                .await
                .map_err(|e| format!("更新代理总开关失败: {e}"))?;
        }

        // 2. 获取配置
        let config = self
            .db
            .get_proxy_config()
            .await
            .map_err(|e| format!("获取代理配置失败: {e}"))?;

        if self.pi_routing.enabled().unwrap_or(false) {
            Self::pi_origin(&config.listen_address, config.listen_port)?;
        }

        // Existing Pi connections need the helper even before a catalog is published.
        let manager = self.agent_connections.clone();
        let pi_routing = self.pi_routing.clone();
        let _ = tokio::task::spawn_blocking(move || {
            if pi_routing.enabled().unwrap_or(false)
                || manager
                    .load("pi")
                    .is_ok_and(|receipt| receipt.is_some_and(|receipt| !receipt.suspended))
            {
                crate::pi_config::session::ensure_installed();
            }
        })
        .await;

        // 3. 若已在运行：确保持久化状态（如需要）并返回当前信息
        if let Some(server) = self.server.read().await.as_ref() {
            let status = server.get_status().await;
            return Ok(ProxyServerInfo {
                address: status.address,
                port: status.port,
                // 无法精确取回首次启动时间，返回当前时间用于 UI 展示即可
                started_at: chrono::Utc::now().to_rfc3339(),
            });
        }

        self.intent_runtime
            .prepare_continuations(
                self.native_checkpoint_key
                    .with_file_name("intent-routing-continuations.json"),
            )
            .await;

        // 4. 创建并启动服务器
        let app_handle = self.app_handle.read().await.clone();
        let server = ProxyServer::new(config.clone(), self.db.clone(), app_handle)
            .with_intent_runtime(self.intent_runtime.clone())
            .with_pi_runtime(self.pi_routing.runtime.clone());
        let info = server
            .start()
            .await
            .map_err(|e| format!("启动代理服务器失败: {e}"))?;
        if let Err(e) = self
            .persist_ephemeral_listen_port_if_needed(&config, info.port)
            .await
        {
            let _ = server.stop().await;
            return Err(e);
        }

        // 5. 保存服务器实例
        *self.server.write().await = Some(server);
        self.queue_trae_responses();

        if self.pi_routing.enabled().unwrap_or(false) {
            if let Err(code) = self
                .pi_routing
                .refresh(&self.db, &Self::pi_origin(&info.address, info.port)?)
            {
                log::warn!("[Pi] routing restoration failed: {code}");
            }
        }
        if self.refresh_global_routing().await.is_err() {
            log::warn!("Global routing catalog is unavailable; stale targets were revoked");
        }
        self.schedule_upstream_endpoint_backfill();
        self.catalog_sync.pause_clients(false);
        log::info!("代理服务器已启动: {}:{}", info.address, info.port);
        Ok(info)
    }

    async fn persist_ephemeral_listen_port_if_needed(
        &self,
        config: &ProxyConfig,
        actual_port: u16,
    ) -> Result<(), String> {
        if config.listen_port != 0 {
            return Ok(());
        }

        // 端口是全局字段，不能通过旧接口回写各应用独立的重试和超时配置。
        let mut resolved_config = self
            .db
            .get_global_proxy_config()
            .await
            .map_err(|e| format!("获取全局代理配置失败: {e}"))?;
        resolved_config.listen_port = actual_port;
        self.db
            .update_global_proxy_config(resolved_config)
            .await
            .map_err(|e| format!("保存动态代理端口失败: {e}"))
    }

    async fn start_before_takeover_if_ephemeral_port(&self) -> Result<bool, String> {
        let config = self
            .db
            .get_proxy_config()
            .await
            .map_err(|e| format!("获取代理配置失败: {e}"))?;
        if config.listen_port != 0 || self.is_running().await {
            return Ok(false);
        }

        self.start().await?;
        Ok(true)
    }

    /// 启动代理服务器（带 Live 配置接管）
    pub async fn start_with_takeover(&self) -> Result<ProxyServerInfo, String> {
        if self.agent_connections.bridge_owned()
            || super::agent_connections::APPS
                .iter()
                .any(|app| self.agent_connections.owns(app))
        {
            return Err(super::agent_connections::CONFLICT.into());
        }
        if self.intent_client.active_or_pending() {
            return Err(
                "Exit Codex routing-group takeover before enabling ordinary takeover".into(),
            );
        }
        // 1. 备份各应用的 Live 配置
        self.backup_live_configs().await?;

        // 2. 同步 Live 配置中的 Token 到数据库（确保代理能读到最新的 Token）
        if let Err(e) = self.sync_live_to_providers().await {
            // 同步失败时尚未写入接管配置，但备份可能包含敏感信息，尽量清理
            if let Err(clean_err) = self.db.delete_all_live_backups().await {
                log::warn!("清理 Live 备份失败: {clean_err}");
            }
            return Err(e);
        }

        // 端口 0 需要先启动代理拿到 OS 分配的真实端口，否则接管 Live 配置会写出 :0。
        let started_proxy_before_takeover =
            match self.start_before_takeover_if_ephemeral_port().await {
                Ok(started) => started,
                Err(e) => {
                    if let Err(clean_err) = self.db.delete_all_live_backups().await {
                        log::warn!("清理 Live 备份失败: {clean_err}");
                    }
                    return Err(e);
                }
            };

        // 3. 在写入接管配置之前先落盘接管标志：
        //    这样即使在接管过程中断电/kill，下次启动也能检测到并自动恢复。
        if let Err(e) = self.db.set_live_takeover_active(true).await {
            if let Err(clean_err) = self.db.delete_all_live_backups().await {
                log::warn!("清理 Live 备份失败: {clean_err}");
            }
            if started_proxy_before_takeover {
                let _ = self.stop().await;
            }
            return Err(format!("设置接管状态失败: {e}"));
        }

        // 4. 接管各应用的 Live 配置（写入代理地址，清空 Token）
        if let Err(e) = self.takeover_live_configs().await {
            // 接管失败（可能是部分写入），尝试恢复原始配置；若恢复失败则保留标志与备份，等待下次启动自动恢复。
            log::error!("接管 Live 配置失败，尝试恢复原始配置: {e}");
            match self.restore_live_configs().await {
                Ok(()) => {
                    let _ = self.db.set_live_takeover_active(false).await;
                    let _ = self.db.delete_all_live_backups().await;
                }
                Err(restore_err) => {
                    log::error!("恢复原始配置失败，将保留备份以便下次启动恢复: {restore_err}");
                }
            }
            if started_proxy_before_takeover {
                let _ = self.stop().await;
            }
            return Err(e);
        }

        // 5. 启动代理服务器
        match self.start().await {
            Ok(info) => Ok(info),
            Err(e) => {
                // 启动失败，恢复原始配置
                log::error!("代理启动失败，尝试恢复原始配置: {e}");
                match self.restore_live_configs().await {
                    Ok(()) => {
                        let _ = self.db.set_live_takeover_active(false).await;
                        let _ = self.db.delete_all_live_backups().await;
                    }
                    Err(restore_err) => {
                        log::error!("恢复原始配置失败，将保留备份以便下次启动恢复: {restore_err}");
                    }
                }
                if started_proxy_before_takeover {
                    let _ = self.stop().await;
                }
                Err(e)
            }
        }
    }

    /// 获取各应用的接管状态（是否改写该应用的 Live 配置指向本地代理）
    pub fn get_qoder_certificate_status(&self) -> super::qoder_proxy::CertificateStatus {
        self.qoder.certificate_status()
    }
    pub async fn clear_qoder_certificate(&self) -> Result<(), String> {
        let _guard = self.switch_locks.lock_for_app("qoder").await;
        self.qoder.clear_certificate().await
    }
    pub async fn rebuild_qoder_certificate(&self) -> Result<(), String> {
        let _guard = self.switch_locks.lock_for_app("qoder").await;
        self.qoder.clear_certificate().await?;
        if !self.is_running().await {
            self.start().await?;
        }
        let (origin, _) = self.build_proxy_urls().await?;
        self.qoder.allow_certificate_creation()?;
        self.qoder.enable(&origin).await
    }

    pub async fn get_takeover_status(&self) -> Result<ProxyTakeoverStatus, String> {
        // 从 proxy_config.enabled 读取（优先），兼容旧的 live_backup 备份检测
        let claude_enabled = self
            .db
            .get_proxy_config_for_app("claude")
            .await
            .map(|c| c.enabled)
            .unwrap_or(false);
        let codex_enabled = self
            .db
            .get_proxy_config_for_app("codex")
            .await
            .map(|c| c.enabled)
            .unwrap_or(false)
            || self.intent_client.active_or_pending();
        let gemini_enabled = self
            .db
            .get_proxy_config_for_app("gemini")
            .await
            .map(|c| c.enabled)
            .unwrap_or(false);
        let grokbuild_enabled = self
            .db
            .get_proxy_config_for_app("grokbuild")
            .await
            .map(|c| c.enabled)
            .unwrap_or(false);
        // OpenCode and OpenClaw don't support proxy features, always return false
        let opencode_enabled = false;
        let openclaw_enabled = false;

        let trae = self.is_running().await
            && tokio::task::spawn_blocking(super::trae_bridge::active)
                .await
                .unwrap_or(false);
        Ok(ProxyTakeoverStatus {
            claude_desktop: self.is_running().await
                && crate::claude_desktop_config::routing_enabled(&self.db)
                    .map_err(|e| e.to_string())?
                && crate::claude_desktop_config::routing_applied(&self.db).unwrap_or(false),
            doubaowork: self.doubaowork.active(),
            doubaowork_waiting: !self.doubaowork.active()
                && self
                    .db
                    .get_bool_flag(super::doubao_work::ENABLED_KEY)
                    .unwrap_or(false),
            trae_waiting: !trae
                && self
                    .db
                    .get_bool_flag(super::trae_bridge::ENABLED_KEY)
                    .unwrap_or(false)
                && self
                    .db
                    .get_bool_flag(super::trae_bridge::CONSENT_KEY)
                    .unwrap_or(false),
            bosagent: self.is_running().await && self.intent_runtime.connections.active("bosagent"),
            t3code: self.is_running().await && self.intent_runtime.connections.active("t3code"),
            kimi: self.native_agent_active("kimi").await,
            qwen: self.native_agent_active("qwen").await,
            zcode: self.native_agent_active("zcode").await,
            deepseek_harness: self.native_agent_active("deepseek-harness").await,
            glm: self.native_agent_active("glm").await,
            trae,
            trae_intl: self.intent_runtime.connections.active("trae-intl"),
            pi: self.pi_routing.enabled()?,
            qoder: self.qoder.is_active()
                && self
                    .db
                    .get_bool_flag(super::qoder_proxy::ENABLED_KEY)
                    .map_err(|e| e.to_string())?,
            workbuddy: self.workbuddy_active().await,
            workbuddy_ai: self.is_running().await
                && self.intent_runtime.connections.active("workbuddy-ai"),
            claude: claude_enabled,
            codex: codex_enabled,
            gemini: gemini_enabled,
            grokbuild: grokbuild_enabled,
            opencode: opencode_enabled,
            openclaw: openclaw_enabled,
        })
    }

    pub(crate) fn is_agent_connection_active(&self, app: &str) -> bool {
        self.intent_runtime.connections.active(app)
    }

    pub(crate) fn doubaowork_connection_status(&self) -> (bool, bool) {
        let active = self.doubaowork.active();
        let waiting = !active
            && self
                .db
                .get_bool_flag(super::doubao_work::ENABLED_KEY)
                .unwrap_or(false);
        (active, waiting)
    }

    pub(crate) async fn legacy_agent_connection_active(&self, app: &str) -> Result<bool, String> {
        Ok(match app {
            "claude" | "gemini" | "grokbuild" => {
                self.db
                    .get_proxy_config_for_app(app)
                    .await
                    .map_err(|_| super::agent_connections::FAILED)?
                    .enabled
            }
            "pi" => self.pi_routing.enabled()?,
            "workbuddy" => self
                .db
                .get_bool_flag(super::workbuddy_proxy::ENABLED_KEY)
                .map_err(|_| super::agent_connections::FAILED)?,
            "kimi" | "qwen" | "zcode" | "deepseek-harness" => self
                .db
                .get_bool_flag(&super::agent_clients::enabled_key(app))
                .map_err(|_| super::agent_connections::FAILED)?,
            "qoder" => self
                .db
                .get_bool_flag(super::qoder_proxy::ENABLED_KEY)
                .map_err(|_| super::agent_connections::FAILED)?,
            // Desktop's shared adapter snapshots profiles rather than using legacy takeover.
            "claude-desktop" | "opencode" | "openclaw" | "hermes" | "workbuddy-ai" | "t3code"
            | "bosagent" => false,
            _ => return Err(super::agent_connections::FAILED.into()),
        })
    }

    // Caller holds this Agent's switch lock and has validated the shared projection.
    pub(crate) async fn release_legacy_agent_connection(&self, app: &str) -> Result<(), String> {
        match app {
            "claude" | "gemini" | "grokbuild" => {
                let kind = AppType::from_str(app).map_err(|_| super::agent_connections::FAILED)?;
                if self
                    .db
                    .get_proxy_config_for_app(app)
                    .await
                    .map_err(|_| super::agent_connections::FAILED)?
                    .enabled
                {
                    self.set_ordinary_takeover_inner(&kind, false, false)
                        .await?;
                } else {
                    self.restore_live_config_for_app_with_fallback_inner(&kind)
                        .await?;
                    self.db
                        .delete_live_backup(app)
                        .await
                        .map_err(|_| super::agent_connections::FAILED)?;
                }
            }
            "workbuddy" => {
                self.restore_workbuddy_live_inner().await?;
                self.db
                    .set_setting(super::workbuddy_proxy::ENABLED_KEY, "false")
                    .map_err(|_| super::agent_connections::FAILED)?;
            }
            "kimi" | "qwen" | "zcode" | "deepseek-harness" => {
                super::agent_clients::restore(&self.db, app)
                    .await
                    .map_err(|_| super::agent_connections::FAILED)?;
                self.db
                    .set_setting(&super::agent_clients::enabled_key(app), "false")
                    .map_err(|_| super::agent_connections::FAILED)?;
            }
            "qoder" => {
                self.qoder.restore().await?;
                self.db
                    .set_setting(super::qoder_proxy::ENABLED_KEY, "false")
                    .map_err(|_| super::agent_connections::FAILED)?;
            }
            "pi" => self.pi_routing.disable()?,
            _ => return Err(super::agent_connections::CONFLICT.into()),
        }
        Ok(())
    }

    async fn workbuddy_active(&self) -> bool {
        if !self.is_running().await
            || !self
                .db
                .get_bool_flag(super::workbuddy_proxy::ENABLED_KEY)
                .unwrap_or(false)
        {
            return false;
        }
        let Ok(Some(saved)) = self.db.get_live_backup("workbuddy").await else {
            return false;
        };
        let Ok(backup) =
            serde_json::from_str::<super::workbuddy_proxy::Backup>(&saved.original_config)
        else {
            return false;
        };
        tokio::task::spawn_blocking(move || backup.is_applied())
            .await
            .ok()
            .and_then(Result::ok)
            .unwrap_or(false)
    }

    pub(crate) async fn get_qoder_settings(
        &self,
    ) -> Result<super::qoder_proxy::SettingsSnapshot, String> {
        let _guard = self.switch_locks.lock_for_app("qoder").await;
        super::qoder_proxy::settings_snapshot()
    }
    pub(crate) async fn save_qoder_settings(
        &self,
        revision: &str,
        content: &str,
    ) -> Result<(), String> {
        let _guard = self.switch_locks.lock_for_app("qoder").await;
        let active = self
            .db
            .get_live_backup("qoder")
            .await
            .map_err(|e| e.to_string())?
            .is_some();
        super::qoder_proxy::save_settings(&self.db, revision, content, active)
    }

    pub(crate) async fn get_workbuddy_settings(
        &self,
    ) -> Result<super::workbuddy_proxy::SettingsSnapshot, String> {
        let _guard = self.switch_locks.lock_for_app("workbuddy").await;
        super::workbuddy_proxy::settings_snapshot(&crate::workbuddy_config::get_workbuddy_dir())
    }

    pub(crate) async fn save_workbuddy_settings(
        &self,
        revision: &str,
        content: &str,
    ) -> Result<(), String> {
        let _guard = self.switch_locks.lock_for_app("workbuddy").await;
        let backup = self
            .db
            .get_live_backup("workbuddy")
            .await
            .map_err(|error| error.to_string())?
            .map(|saved| {
                serde_json::from_str::<super::workbuddy_proxy::Backup>(&saved.original_config)
                    .map_err(|_| "WorkBuddy recovery backup is invalid".to_string())
            })
            .transpose()?;
        super::workbuddy_proxy::save_settings(
            &crate::workbuddy_config::get_workbuddy_dir(),
            revision,
            content,
            backup.as_ref(),
        )
    }

    async fn restore_workbuddy_live_inner(&self) -> Result<(), String> {
        use super::workbuddy_proxy::Backup;
        if let Some(saved) = self
            .db
            .get_live_backup("workbuddy")
            .await
            .map_err(|e| e.to_string())?
        {
            let backup: Backup = serde_json::from_str(&saved.original_config)
                .map_err(|_| "WorkBuddy recovery backup is invalid".to_string())?;
            // Always attempt both files; a corrupt models.json must not strand official traffic.
            let models_result = backup.project_models(&self.db, false);
            let settings_result = backup.restore();
            models_result?;
            settings_result?;
            self.db
                .delete_live_backup("workbuddy")
                .await
                .map_err(|e| e.to_string())?;
        }
        if let Some(server) = self.server.read().await.as_ref() {
            server.set_workbuddy_upstream(None).await;
        }
        Ok(())
    }

    async fn set_workbuddy_takeover_at(
        &self,
        directory: &std::path::Path,
        enabled: bool,
    ) -> Result<(), String> {
        use super::workbuddy_proxy::{Backup, ENABLED_KEY};
        let _guard = self.switch_locks.lock_for_app("workbuddy").await;
        let was_running = self.is_running().await;
        let result = async {
            self.restore_workbuddy_live_inner().await?;
            self.db
                .set_setting(ENABLED_KEY, "false")
                .map_err(|e| e.to_string())?;
            if enabled {
                if !self.is_running().await {
                    self.start().await?;
                }
                let (origin, _) = self.build_proxy_urls().await?;
                let backup = Backup::prepare(directory, &format!("{origin}/workbuddy/v1"))?;
                let encoded = serde_json::to_string(&backup)
                    .map_err(|_| "Cannot encode WorkBuddy recovery backup".to_string())?;
                self.db
                    .save_live_backup("workbuddy", &encoded)
                    .await
                    .map_err(|e| e.to_string())?;
                if let Some(server) = self.server.read().await.as_ref() {
                    server
                        .set_workbuddy_upstream(Some(backup.upstream.clone()))
                        .await;
                }
                let applied = backup
                    .apply()
                    .and_then(|_| backup.project_models(&self.db, true))
                    .and_then(|_| {
                        self.db
                            .set_setting(ENABLED_KEY, "true")
                            .map_err(|e| e.to_string())
                    });
                if let Err(error) = applied {
                    // Retain the durable backup if recovery itself fails.
                    self.restore_workbuddy_live_inner().await?;
                    return Err(error);
                }
            } else if !self
                .db
                .is_live_takeover_active()
                .await
                .map_err(|e| e.to_string())?
                && !self.pi_routing.enabled().unwrap_or(true)
                && self.is_running().await
            {
                self.stop().await?;
            }
            Ok(())
        }
        .await;
        if result.is_err()
            && !was_running
            && !self.db.is_live_takeover_active().await.unwrap_or(true)
            && !self.pi_routing.enabled().unwrap_or(true)
            && self.is_running().await
        {
            let _ = self.stop().await;
        }
        result
    }

    /// 为指定应用开启/关闭 Live 接管
    ///
    /// - 开启：自动启动代理服务，仅接管当前 app 的 Live 配置
    /// - 关闭：仅恢复当前 app 的 Live 配置；若无其它接管，则自动停止代理服务
    async fn native_agent_active(&self, app: &str) -> bool {
        self.is_running().await
            && self
                .db
                .get_bool_flag(&super::agent_clients::enabled_key(app))
                .unwrap_or(false)
            && self.db.get_live_backup(app).await.ok().flatten().is_some()
    }

    pub(crate) async fn refresh_trae_takeover(&self) {
        use super::trae_bridge::shared::Edition;
        tokio::join!(
            self.refresh_shared_trae(Edition::China),
            self.refresh_shared_trae(Edition::International),
            self.refresh_trae_native_features(),
        );
    }

    pub(crate) async fn refresh_shared_trae(&self, edition: super::trae_bridge::shared::Edition) {
        if !self.agent_connections.bridge_for(edition).bridge_owned() {
            return;
        }
        // Reconnect outside the switch lock so each edition can deliver independently.
        if self.is_running().await
            && self
                .db
                .get_bool_flag(edition.consent_key())
                .unwrap_or(false)
        {
            let _ = tokio::task::spawn_blocking(move || {
                super::trae_bridge::shared::Client(edition).reconnect()
            })
            .await;
        }
        self.sync_shared_trae_edition(edition, false).await;
    }

    pub(crate) async fn refresh_trae_native_features(&self) {
        // Native pre-execution observation is independent of text DLP and model routing.
        // Automatic native configuration never touches real clients during unit tests.
        if !cfg!(test) {
            use super::trae_bridge::shared::Edition;
            let origin =
                if self.is_running().await && super::tool_risk::runtime::collection_enabled() {
                    self.build_proxy_urls().await.ok().map(|(origin, _)| origin)
                } else {
                    None
                };
            for edition in [Edition::China, Edition::International] {
                let origin = origin.clone().filter(|_| {
                    self.db
                        .get_bool_flag(edition.consent_key())
                        .unwrap_or(false)
                });
                let _ = tokio::task::spawn_blocking(move || {
                    super::trae_bridge::tool_risk::sync(edition, origin.as_deref())
                })
                .await;
            }
        }
        self.refresh_trae_responses().await;
        {
            let _guard = self.lock_trae_audit().await;
            if self.is_running().await
                && self
                    .db
                    .get_bool_flag(super::trae_bridge::CONSENT_KEY)
                    .unwrap_or(false)
                && self
                    .db
                    .get_bool_flag(super::trae_bridge::ENABLED_KEY)
                    .unwrap_or(false)
            {
                if let Ok((origin, _)) = self.build_proxy_urls().await {
                    let _ =
                        tokio::task::spawn_blocking(move || super::trae_bridge::reconnect(&origin))
                            .await;
                }
            }
        }
        // Model delivery is independent of auditing and contacts only an existing bridge.
        let pending = super::trae_bridge::selection::PENDING_KEY;
        if !self.agent_connections.bridge_owned() && self.db.get_bool_flag(pending).unwrap_or(false)
        {
            let _guard = self.lock_switch_for_app("trae").await;
            if self.db.get_bool_flag(pending).unwrap_or(false) {
                let db = self.db.clone();
                let _ =
                    tokio::task::spawn_blocking(move || super::trae_bridge::selection::sync(&db))
                        .await;
            }
        }
    }

    fn queue_trae_responses(&self) {
        use super::trae_bridge::{selection, shared::Edition};
        for edition in Edition::ALL {
            if selection::has_managed_responses(&self.db, edition).unwrap_or(false)
                && self
                    .db
                    .set_setting(selection::route_pending_key(edition), "true")
                    .is_err()
            {
                log::warn!(
                    "Could not queue the Responses endpoint refresh for {}",
                    edition.app()
                );
            }
        }
    }

    async fn refresh_trae_responses(&self) {
        use super::trae_bridge::{selection, shared::Edition};
        for edition in Edition::ALL {
            let pending = selection::route_pending_key(edition);
            if !self.is_running().await || !self.db.get_bool_flag(pending).unwrap_or(false) {
                continue;
            }
            let _guard = self.lock_switch_for_app(edition.app()).await;
            if self.is_running().await && self.db.get_bool_flag(pending).unwrap_or(false) {
                let db = self.db.clone();
                let _ = tokio::task::spawn_blocking(move || {
                    selection::sync_response_route(&db, edition)
                })
                .await;
            }
        }
    }

    #[cfg(test)]
    pub(crate) async fn select_shared_trae_connection(&self, enabled: bool) -> Result<(), String> {
        self.select_shared_trae_connection_model(enabled, None)
            .await
    }

    pub(crate) async fn select_shared_trae_connection_model(
        &self,
        enabled: bool,
        model: Option<String>,
    ) -> Result<(), String> {
        let _audit_guard = if enabled {
            Some(self.lock_trae_audit().await)
        } else {
            None
        };
        if enabled
            && self
                .db
                .get_bool_flag(super::trae_bridge::ENABLED_KEY)
                .map_err(|_| super::agent_connections::FAILED)?
        {
            tokio::task::spawn_blocking(super::trae_bridge::suspend_inspection)
                .await
                .map_err(|_| super::agent_connections::FAILED)?
                .map_err(|_| super::agent_connections::CONFLICT)?;
            self.db
                .set_setting(super::trae_bridge::ENABLED_KEY, "false")
                .map_err(|_| super::agent_connections::FAILED)?;
        }
        self.set_shared_trae_intent(super::trae_bridge::shared::Edition::China, enabled, model)
            .await
    }

    pub(crate) async fn set_shared_trae_intent(
        &self,
        edition: super::trae_bridge::shared::Edition,
        enabled: bool,
        model: Option<String>,
    ) -> Result<(), String> {
        let manager = self.agent_connections.clone();
        let runtime = self.intent_runtime.clone();
        tokio::task::spawn_blocking(move || {
            manager.bridge_for(edition).set_intent(enabled, model, || {
                runtime
                    .connections
                    .revoke(edition.app(), "trae_intent_disabled")
            })
        })
        .await
        .map_err(|_| super::agent_connections::FAILED)?
    }

    pub(crate) async fn ensure_trae_routing(&self) -> Result<(), String> {
        if !self.is_running().await {
            self.start().await?;
        }
        self.ensure_global_routing().await
    }

    pub(crate) fn schedule_trae_delivery(
        &self,
        edition: super::trae_bridge::shared::Edition,
        enabled: bool,
    ) {
        if enabled && super::trae_bridge::shared::Client(edition).launch_configured() != Some(true)
        {
            let service = self.clone();
            tauri::async_runtime::spawn(async move {
                if !service.prepare_shared_trae(edition).await {
                    log::warn!(
                        "[TraeBridge] launch preparation incomplete app={}",
                        edition.app()
                    );
                }
                service.wake_trae_delivery(edition);
            });
        } else {
            self.wake_trae_delivery(edition);
        }
    }

    pub(crate) fn wake_trae_delivery(&self, edition: super::trae_bridge::shared::Edition) {
        self.trae_refresh[edition as usize].notify_one();
    }

    pub(crate) async fn wait_for_trae_refresh(&self, edition: super::trae_bridge::shared::Edition) {
        // A notification arriving during delivery is retained for the next iteration.
        let _ = tokio::time::timeout(
            std::time::Duration::from_secs(2),
            self.trae_refresh[edition as usize].notified(),
        )
        .await;
    }

    pub(crate) async fn prepare_shared_trae(
        &self,
        edition: super::trae_bridge::shared::Edition,
    ) -> bool {
        // Serialize native setup and restoration while allowing new user intent to be saved.
        let _guard = self.lock_switch_for_app(edition.app()).await;
        if self.catalog_sync.clients_paused()
            || !self.is_running().await
            || !self.agent_connections.bridge_for(edition).bridge_enabled()
            || !self
                .db
                .get_bool_flag(edition.consent_key())
                .unwrap_or(false)
        {
            return false;
        }
        let manager = self.agent_connections.clone();
        matches!(
            tokio::task::spawn_blocking(move || manager.bridge_for(edition).prepare()).await,
            Ok(Ok(()))
        )
    }

    pub(crate) async fn sync_shared_trae(&self, suspend: bool) {
        self.sync_shared_trae_edition(super::trae_bridge::shared::Edition::China, suspend)
            .await;
    }

    pub(crate) async fn sync_shared_trae_intl(&self, suspend: bool) {
        self.sync_shared_trae_edition(super::trae_bridge::shared::Edition::International, suspend)
            .await;
    }

    async fn sync_shared_trae_edition(
        &self,
        edition: super::trae_bridge::shared::Edition,
        suspend: bool,
    ) {
        let _guard = self.lock_switch_for_app(edition.app()).await;
        let bridge = self.agent_connections.bridge_for(edition);
        if !bridge.bridge_owned() {
            return;
        }
        if !self
            .db
            .get_bool_flag(edition.consent_key())
            .unwrap_or(false)
        {
            self.intent_runtime
                .connections
                .revoke(edition.app(), "trae_consent_unavailable");
            return;
        }
        let running = self.is_running().await && !suspend && !self.catalog_sync.clients_paused();
        if running {
            let runtime = self.intent_runtime.clone();
            let manager = self.agent_connections.clone();
            let catalog_sync = self.catalog_sync.clone();
            let _ = tokio::task::spawn_blocking(move || {
                manager
                    .bridge_for(edition)
                    .restore_admission(|receipt| match receipt {
                        Some(receipt) if !catalog_sync.clients_paused() => {
                            runtime.connections.install(receipt)
                        }
                        _ => {
                            runtime
                                .connections
                                .revoke(edition.app(), "trae_admission_unavailable");
                            Ok(())
                        }
                    })
            })
            .await;
        }
        let menu = running
            .then(|| self.intent_runtime.global_snapshot().ok().flatten())
            .flatten();
        // A paused or unprepared catalog must never remove models used by open chats.
        if !suspend && menu.is_none() && bridge.bridge_enabled() {
            return;
        }
        let port = self
            .get_status()
            .await
            .map(|status| status.port)
            .unwrap_or(0);
        let manager = self.agent_connections.clone();
        let runtime = self.intent_runtime.clone();
        let catalog_sync = self.catalog_sync.clone();
        let synced = tokio::task::spawn_blocking(move || {
            manager.bridge_for(edition).bridge_sync(
                menu.as_deref(),
                &format!("http://127.0.0.1:{port}"),
                !running,
                |receipt| match receipt {
                    Some(receipt) if !catalog_sync.clients_paused() => {
                        runtime.connections.install(receipt)
                    }
                    _ => {
                        runtime
                            .connections
                            .revoke(edition.app(), "trae_admission_unavailable");
                        Ok(())
                    }
                },
            )
        })
        .await;
        if !matches!(synced, Ok(Ok(()))) {
            log::warn!(
                "[AgentConnections] TRAE catalog delivery pending: agent={}",
                edition.app()
            );
        }
    }

    pub async fn set_takeover_for_app(&self, app_type: &str, enabled: bool) -> Result<(), String> {
        if self.agent_connections.owns(app_type) {
            return Err(super::agent_connections::CONFLICT.into());
        }
        if app_type == "claude-desktop" {
            let _guard = self.switch_locks.lock_for_app(app_type).await;
            let previous = crate::claude_desktop_config::routing_enabled(&self.db)
                .map_err(|e| e.to_string())?;
            let provider =
                crate::settings::get_effective_current_provider(&self.db, &AppType::ClaudeDesktop)
                    .map_err(|e| e.to_string())?
                    .map(|id| self.db.get_provider_by_id(&id, app_type))
                    .transpose()
                    .map_err(|e| e.to_string())?
                    .flatten();
            if enabled {
                let provider = provider
                    .as_ref()
                    .filter(|provider| {
                        !crate::claude_desktop_config::is_official_provider(provider)
                    })
                    .ok_or("homeAudit.desktopSetup")?;
                crate::claude_desktop_config::validate_proxy_provider(provider)
                    .map_err(|_| "homeAudit.desktopSetup")?;
                self.start().await?;
            }
            self.db
                .set_setting(
                    crate::claude_desktop_config::ROUTING_ENABLED_KEY,
                    if enabled { "true" } else { "false" },
                )
                .map_err(|e| e.to_string())?;
            let applied = if enabled {
                provider
                    .as_ref()
                    .ok_or_else(|| "homeAudit.desktopSetup".to_string())
                    .and_then(|provider| {
                        crate::claude_desktop_config::apply_provider(&self.db, provider)
                            .map_err(|e| e.to_string())
                    })
            } else {
                crate::claude_desktop_config::suspend_routing(&self.db).map_err(|e| e.to_string())
            };
            if let Err(error) = applied {
                self.db
                    .set_setting(
                        crate::claude_desktop_config::ROUTING_ENABLED_KEY,
                        if previous { "true" } else { "false" },
                    )
                    .map_err(|e| e.to_string())?;
                return Err(error);
            }
            if enabled {
                self.refresh_active_target_from_current_provider(&AppType::ClaudeDesktop)
                    .await;
            } else if let Some(server) = self.server.read().await.as_ref() {
                server.clear_active_target(app_type).await;
            }
            return Ok(());
        }
        if app_type == "doubaowork" {
            let _guard = self.switch_locks.lock_for_app("doubaowork").await;
            if enabled {
                if !self
                    .db
                    .get_bool_flag(super::doubao_work::CONSENT_KEY)
                    .map_err(|e| e.to_string())?
                {
                    return Err("homeAudit.doubaoConsentRequired".into());
                }
                if !self.is_running().await {
                    self.start().await?;
                }
                self.doubaowork.enable().await;
                let manager = self.agent_connections.clone();
                let _ = tokio::task::spawn_blocking(move || {
                    manager.record_doubaowork_desktop_application()
                })
                .await;
            } else {
                self.doubaowork.disable().await;
                let manager = self.agent_connections.clone();
                let _ = tokio::task::spawn_blocking(move || {
                    manager.record_doubaowork_desktop_application()
                })
                .await;
            }
            self.db
                .set_setting(
                    super::doubao_work::ENABLED_KEY,
                    if enabled { "true" } else { "false" },
                )
                .map_err(|e| e.to_string())?;
            return Ok(());
        }
        if app_type == "trae" {
            let _guard = self.lock_trae_audit().await;
            if self.agent_connections.bridge_owned() {
                return Err(super::agent_connections::CONFLICT.into());
            }
            if enabled {
                if !self
                    .db
                    .get_bool_flag(super::trae_bridge::CONSENT_KEY)
                    .map_err(|e| e.to_string())?
                {
                    return Err("TRAE local connection consent is required".into());
                }
                if !self.is_running().await {
                    self.start().await?;
                }
                let (origin, _) = self.build_proxy_urls().await?;
                tokio::task::spawn_blocking(move || super::trae_bridge::enable(&origin))
                    .await
                    .map_err(|_| "TRAE bridge unavailable".to_string())?
                    .map_err(|e| e.to_string())?;
            } else {
                tokio::task::spawn_blocking(super::trae_bridge::suspend_inspection)
                    .await
                    .map_err(|_| "TRAE bridge unavailable".to_string())?
                    .map_err(|e| e.to_string())?;
            }
            self.db
                .set_setting(
                    super::trae_bridge::ENABLED_KEY,
                    if enabled { "true" } else { "false" },
                )
                .map_err(|e| e.to_string())?;
            if !enabled
                && !super::trae_bridge::selection::has_managed_responses(
                    &self.db,
                    super::trae_bridge::shared::Edition::China,
                )
                .map_err(|e| e.to_string())?
            {
                let _ = tokio::task::spawn_blocking(super::trae_bridge::finish_disconnect).await;
            }
            drop(_guard);
            self.refresh_trae_takeover().await;
            return Ok(());
        }
        if super::agent_clients::supported(app_type) {
            if enabled && app_type == "glm" {
                return Err(super::agent_clients::glm_native_config_unsupported().to_string());
            }
            let _guard = self.switch_locks.lock_for_app(app_type).await;
            if enabled {
                if !self.is_running().await {
                    self.start().await?;
                }
                let (origin, _) = self.build_proxy_urls().await?;
                if let Err(error) = super::agent_clients::enable(&self.db, app_type, &origin).await
                {
                    let _ = self
                        .db
                        .set_setting(&super::agent_clients::enabled_key(app_type), "false");
                    let _ = super::agent_clients::restore(&self.db, app_type).await;
                    return Err(match error {
                        crate::error::AppError::Localized {
                            key: "agents.no_models",
                            ..
                        } if app_type == "qwen" => "homeAudit.qwenSetup".into(),
                        error => error.to_string(),
                    });
                }
            } else {
                self.db
                    .set_setting(&super::agent_clients::enabled_key(app_type), "false")
                    .map_err(|e| e.to_string())?;
                super::agent_clients::restore(&self.db, app_type)
                    .await
                    .map_err(|e| e.to_string())?;
            }
            return Ok(());
        }
        if app_type == "pi" {
            if !enabled {
                return self.disable_pi_routing().await;
            }
            let _guard = self.switch_locks.lock_for_app("pi").await;
            let ids = self.pi_routing.source_ids(&self.db)?;
            let origin = self.pi_configured_origin().await?;
            let preview = self.pi_routing.preview(&self.db, &ids, &origin)?;
            if preview.targets.is_empty() {
                return Err(if preview
                    .issues
                    .iter()
                    .any(|issue| issue.code == "piRouting.sourceRecoveryRequired")
                {
                    "piRouting.sourceRecoveryRequired"
                } else {
                    "piRouting.noAvailableModels"
                }
                .into());
            }
            let info = self.start().await?;
            let origin = Self::pi_origin(&info.address, info.port)?;
            return self.pi_routing.configure(&self.db, &ids, &origin);
        }
        if app_type == "qoder" {
            let _guard = self.switch_locks.lock_for_app("qoder").await;
            if enabled {
                if !self.is_running().await {
                    self.start().await?;
                }
                let (origin, _) = self.build_proxy_urls().await?;
                if !self
                    .db
                    .get_bool_flag("qoder_certificate_consent")
                    .map_err(|e| e.to_string())?
                {
                    return Err("Qoder certificate consent is required".into());
                }
                if let Err(error) = self.qoder.enable(&origin).await {
                    let _ = self
                        .db
                        .set_setting(super::qoder_proxy::ENABLED_KEY, "false");
                    return Err(error);
                }
            } else {
                self.db
                    .set_setting(super::qoder_proxy::ENABLED_KEY, "false")
                    .map_err(|e| e.to_string())?;
                self.qoder.suspend().await?;
            }
            return Ok(());
        }
        if app_type == "workbuddy" {
            return self
                .set_workbuddy_takeover_at(&crate::workbuddy_config::get_workbuddy_dir(), enabled)
                .await;
        }
        let app = AppType::from_str(app_type).map_err(|e| format!("无效的应用类型: {e}"))?;
        if !app.supports_local_proxy() {
            return Err(format!("{} 不支持本地路由", app.as_str()));
        }
        let app_type_str = app.as_str();
        let _guard = self.switch_locks.lock_for_app(app_type_str).await;
        if app_type == "codex" && self.intent_client.active_or_pending() {
            if enabled {
                let manager = self.intent_client.clone();
                let status = tokio::task::spawn_blocking(move || manager.status())
                    .await
                    .map_err(|_| "intentRouting.clientFailed")??;
                return if status.enabled {
                    Ok(())
                } else {
                    Err("intentRouting.clientConflict".into())
                };
            }
            let manager = self.intent_client.clone();
            return tokio::task::spawn_blocking(move || manager.restore())
                .await
                .map_err(|_| "intentRouting.clientFailed")?;
        }

        self.set_ordinary_takeover_inner(&app, enabled, true).await
    }

    // Caller holds the per-app switch lock. Mode changes keep the listener alive.
    pub(crate) async fn set_ordinary_takeover_inner(
        &self,
        app: &AppType,
        enabled: bool,
        stop_idle: bool,
    ) -> Result<(), String> {
        let app_type_str = app.as_str();

        if enabled {
            let initialized = match &app {
                AppType::Claude => get_claude_settings_path().is_file(),
                AppType::Codex => {
                    crate::codex_config::get_codex_auth_path().is_file()
                        || crate::codex_config::get_codex_config_path().is_file()
                }
                AppType::Gemini => crate::gemini_config::get_gemini_env_path().is_file(),
                AppType::GrokBuild => crate::grok_config::get_grok_config_path().is_file(),
                _ => true,
            };
            if !initialized {
                return Err("proxy.takeover.setupRequired".into());
            }

            // 1) 代理服务未运行则自动启动
            if !self.is_running().await {
                self.start().await?;
            }

            // 2) 已接管则直接返回（幂等）；但如果缺少备份或占位符残留，需要重建接管
            let current_config = self
                .db
                .get_proxy_config_for_app(app_type_str)
                .await
                .map_err(|e| format!("获取 {app_type_str} 配置失败: {e}"))?;

            let mut restore_existing_backup_before_takeover = false;
            if current_config.enabled {
                let has_backup = match self.db.get_live_backup(app_type_str).await {
                    Ok(v) => v.is_some(),
                    Err(e) => {
                        log::warn!("读取 {app_type_str} 备份失败（将继续重建接管）: {e}");
                        false
                    }
                };
                let live_matches_current_proxy =
                    match self.live_takeover_matches_current_proxy(app).await {
                        Ok(value) => value,
                        Err(e) => {
                            log::warn!("检测 {app_type_str} 接管配置失败（将继续重建接管）: {e}");
                            false
                        }
                    };

                // 必须 backup 存在，且 live 确实指向当前代理地址，才算真接管。
                // 只看占位符会把半接管/旧端口残留误判为可复用，导致开启接管后
                // live 文件仍停留在普通供应商配置。
                if has_backup && live_matches_current_proxy {
                    self.refresh_active_target_from_current_provider(app).await;
                    return Ok(());
                }
                restore_existing_backup_before_takeover = has_backup;

                log::warn!(
                    "{app_type_str} 标记为已接管，但 backup={has_backup} live_matches_current_proxy={live_matches_current_proxy}，正在重新接管并补齐 Live"
                );
            }

            // 3) 备份 Live 配置（严格：目标 app 不存在则报错）
            if restore_existing_backup_before_takeover {
                self.restore_live_config_for_app_inner(app).await?;
            } else {
                self.backup_live_config_strict(app).await?;

                // 4) 同步 Live Token 到数据库（仅当前 app）
                if let Err(e) = self.sync_live_to_provider(app).await {
                    let _ = self.db.delete_live_backup(app_type_str).await;
                    return Err(e);
                }
            }

            // The persistent Official backup intentionally excludes auth.json
            // because its refresh token keeps rotating during takeover. Keep an
            // exact in-memory pre-write snapshot for activation failures so a
            // partial managed write can still restore the user's prior login.
            let codex_live_before_takeover = if matches!(app, AppType::Codex) {
                Some(
                    crate::codex_config::CodexLiveStateSnapshot::capture()
                        .map_err(|error| format!("捕获 Codex 接管前状态失败: {error}"))?,
                )
            } else {
                None
            };

            // 5) 写入接管配置（仅当前 app）
            if let Err(e) = self.takeover_live_config_strict(app).await {
                log::error!("{app_type_str} 接管 Live 配置失败，尝试恢复: {e}");
                match self
                    .rollback_failed_takeover_activation(app, codex_live_before_takeover.as_ref())
                    .await
                {
                    Ok(()) => {
                        // 恢复成功才清理备份，避免失败场景下丢失唯一可回滚来源
                        let _ = self.db.delete_live_backup(app_type_str).await;
                    }
                    Err(restore_err) => {
                        log::error!(
                            "{app_type_str} 恢复 Live 配置失败，将保留备份以便下次启动恢复: {restore_err}"
                        );
                    }
                }
                return Err(e);
            }

            // 6) 设置 proxy_config.enabled = true
            let enable_result = async {
                let mut updated_config = self
                    .db
                    .get_proxy_config_for_app(app_type_str)
                    .await
                    .map_err(|e| format!("获取 {app_type_str} 配置失败: {e}"))?;
                updated_config.enabled = true;
                self.db
                    .update_proxy_config_for_app(updated_config)
                    .await
                    .map_err(|e| format!("设置 {app_type_str} enabled 状态失败: {e}"))
            }
            .await;
            if let Err(error) = enable_result {
                log::error!("{app_type_str} 提交接管状态失败，尝试恢复 Live: {error}");
                match self
                    .rollback_failed_takeover_activation(app, codex_live_before_takeover.as_ref())
                    .await
                {
                    Ok(()) => {
                        let _ = self.db.delete_live_backup(app_type_str).await;
                    }
                    Err(restore_error) => {
                        log::error!(
                            "{app_type_str} 恢复 Live 配置失败，将保留备份以便下次恢复: {restore_error}"
                        );
                    }
                }
                return Err(error);
            }

            // 7) 兼容旧逻辑：写入 any-of 标志（失败不影响功能）
            let _ = self.db.set_live_takeover_active(true).await;

            self.refresh_active_target_from_current_provider(app).await;

            // 8) Warn if the current provider is official (risk of account ban via proxy)
            if let Ok(Some(current_id)) =
                crate::settings::get_effective_current_provider(&self.db, app)
            {
                if let Ok(Some(provider)) = self.db.get_provider_by_id(&current_id, app_type_str) {
                    if provider.category.as_deref() == Some("official")
                        && !crate::services::provider::official_provider_supports_proxy_takeover(
                            app, &provider,
                        )
                    {
                        if let Some(handle) = self.app_handle.read().await.as_ref() {
                            let _ = handle.emit(
                                "proxy-official-warning",
                                serde_json::json!({
                                    "appType": app_type_str,
                                    "providerName": provider.name,
                                }),
                            );
                        }
                    }
                }
            }

            return Ok(());
        }

        // 关闭接管：检查 enabled 状态
        let current_config = self
            .db
            .get_proxy_config_for_app(app_type_str)
            .await
            .map_err(|e| format!("获取 {app_type_str} 配置失败: {e}"))?;

        if !current_config.enabled {
            return Ok(()); // 未接管，幂等返回
        }

        // 1) 恢复 Live 配置
        //
        // 必须走 with_fallback 版本：备份 → SSOT → 清理占位符 的三层兜底。
        // 简版 restore_live_config_for_app 在备份缺失时会静默 Ok(())，
        // 留下接管时写入的占位符（代理地址/PROXY_MANAGED token），客户端无法工作。
        self.restore_live_config_for_app_with_fallback_inner(app)
            .await?;

        // 2) 删除该 app 的备份（避免长期存储敏感 Token）
        self.db
            .delete_live_backup(app_type_str)
            .await
            .map_err(|e| format!("删除 {app_type_str} Live 备份失败: {e}"))?;

        // 3) 设置 proxy_config.enabled = false
        let mut updated_config = self
            .db
            .get_proxy_config_for_app(app_type_str)
            .await
            .map_err(|e| format!("获取 {app_type_str} 配置失败: {e}"))?;
        updated_config.enabled = false;
        self.db
            .update_proxy_config_for_app(updated_config)
            .await
            .map_err(|e| format!("清除 {app_type_str} enabled 状态失败: {e}"))?;

        // 4) 清除该应用的健康状态（关闭代理时重置队列状态）
        self.db
            .clear_provider_health_for_app(app_type_str)
            .await
            .map_err(|e| format!("清除 {app_type_str} 健康状态失败: {e}"))?;

        // 5) 若无其它接管，更新旧标志，并停止代理服务
        // 检查是否还有其它 app 的 enabled = true
        let any_enabled = self
            .db
            .is_live_takeover_active()
            .await
            .map_err(|e| format!("检查接管状态失败: {e}"))?;

        if stop_idle
            && !any_enabled
            && !self.pi_routing.enabled().unwrap_or(true)
            && !self.intent_client.active_or_pending()
        {
            let _ = self.db.set_live_takeover_active(false).await;

            if self.is_running().await {
                // 此时没有任何 app 处于接管状态，停止服务即可
                let _ = self.stop().await;
            }
        }

        Ok(())
    }

    /// 同步关闭指定应用的 Live 接管（恢复配置并清标志，不停止代理服务）。
    ///
    /// 用于 `ProfileService::apply` 等 sync 路径：调用者所在线程可能没有 Tokio
    /// runtime，无法执行 `set_takeover_for_app(false)` 里的停止服务/等待任务等
    /// Tokio IO。这里只恢复 Live 文件、删除备份、清除 DB 接管标志，让后续
    /// `ProviderService::switch` 能正常写入官方供应商配置。
    ///
    /// 代理服务本身保持运行；当最后一个应用也关闭接管后，下次用户手动关闭
    /// 代理或程序退出时会自然停止。
    pub fn disable_takeover_for_app_sync(&self, app_type: &AppType) -> Result<(), String> {
        let app_type_str = app_type.as_str();

        // 1) 恢复原始 Live 配置（备份 → SSOT → 清理占位符 三层兜底）
        futures::executor::block_on(self.restore_live_config_for_app_with_fallback_inner(app_type))
            .map_err(|e| format!("恢复 {app_type_str} Live 配置失败: {e}"))?;

        // 2) 删除该 app 的备份
        futures::executor::block_on(self.db.delete_live_backup(app_type_str))
            .map_err(|e| format!("删除 {app_type_str} Live 备份失败: {e}"))?;

        // 3) 设置 proxy_config.enabled = false
        let mut config =
            futures::executor::block_on(self.db.get_proxy_config_for_app(app_type_str))
                .map_err(|e| format!("获取 {app_type_str} 配置失败: {e}"))?;
        if config.enabled {
            config.enabled = false;
            futures::executor::block_on(self.db.update_proxy_config_for_app(config))
                .map_err(|e| format!("清除 {app_type_str} enabled 状态失败: {e}"))?;
        }

        // 4) 清除该应用的健康状态
        futures::executor::block_on(self.db.clear_provider_health_for_app(app_type_str))
            .map_err(|e| format!("清除 {app_type_str} 健康状态失败: {e}"))?;

        // 5) 清旧标志
        let _ = futures::executor::block_on(self.db.set_live_takeover_active(false));

        Ok(())
    }

    /// 同步 Live 配置中的 Token 到数据库
    ///
    /// 在清空 Live Token 之前调用，确保数据库中的 Provider 配置有最新的 Token。
    /// 这样代理才能从数据库读取到正确的认证信息。
    async fn sync_live_to_provider(&self, app_type: &AppType) -> Result<(), String> {
        let live_config = match app_type {
            AppType::Claude => self.read_claude_live()?,
            AppType::Codex => self.read_codex_live()?,
            AppType::Gemini => self.read_gemini_live()?,
            AppType::GrokBuild => self.read_grok_live()?,
            _ => return Err("该应用不支持代理功能".to_string()),
        };

        self.sync_live_config_to_provider(app_type, &live_config)
            .await
    }

    async fn sync_live_config_to_provider(
        &self,
        app_type: &AppType,
        live_config: &Value,
    ) -> Result<(), String> {
        if self.agent_connections.owns(app_type.as_str()) {
            return Ok(());
        }
        match app_type {
            AppType::Claude => {
                let provider_id =
                    crate::settings::get_effective_current_provider(&self.db, &AppType::Claude)
                        .map_err(|e| format!("获取 Claude 当前供应商失败: {e}"))?;

                if let Some(provider_id) = provider_id {
                    if let Ok(Some(mut provider)) =
                        self.db.get_provider_by_id(&provider_id, "claude")
                    {
                        if let Some(env) = live_config.get("env").and_then(|v| v.as_object()) {
                            let token_pair = [
                                "ANTHROPIC_AUTH_TOKEN",
                                "ANTHROPIC_API_KEY",
                                "OPENROUTER_API_KEY",
                                "OPENAI_API_KEY",
                            ]
                            .into_iter()
                            .find_map(|key| {
                                env.get(key)
                                    .and_then(|v| v.as_str())
                                    .map(|s| (key, s.trim()))
                            })
                            .filter(|(_, token)| {
                                !token.is_empty() && *token != PROXY_TOKEN_PLACEHOLDER
                            });

                            if let Some((token_key, token)) = token_pair {
                                let env_obj = provider
                                    .settings_config
                                    .get_mut("env")
                                    .and_then(|v| v.as_object_mut());

                                match env_obj {
                                    Some(obj) => {
                                        if token_key == "ANTHROPIC_AUTH_TOKEN"
                                            || token_key == "ANTHROPIC_API_KEY"
                                        {
                                            let mut updated = false;
                                            if obj.contains_key("ANTHROPIC_AUTH_TOKEN") {
                                                obj.insert(
                                                    "ANTHROPIC_AUTH_TOKEN".to_string(),
                                                    json!(token),
                                                );
                                                updated = true;
                                            }
                                            if obj.contains_key("ANTHROPIC_API_KEY") {
                                                obj.insert(
                                                    "ANTHROPIC_API_KEY".to_string(),
                                                    json!(token),
                                                );
                                                updated = true;
                                            }
                                            if !updated {
                                                obj.insert(token_key.to_string(), json!(token));
                                            }
                                        } else {
                                            obj.insert(token_key.to_string(), json!(token));
                                        }
                                    }
                                    None => {
                                        // 至少写入一份可用的 Token
                                        if provider.settings_config.is_null() {
                                            provider.settings_config = json!({});
                                        }

                                        if let Some(root) = provider.settings_config.as_object_mut()
                                        {
                                            root.insert(
                                                "env".to_string(),
                                                json!({ token_key: token }),
                                            );
                                        } else {
                                            log::warn!(
                                                "Claude provider settings_config 格式异常（非对象），跳过写入 Token (provider: {provider_id})"
                                            );
                                        }
                                    }
                                }

                                if let Err(e) = self.db.update_provider_settings_config(
                                    "claude",
                                    &provider_id,
                                    &provider.settings_config,
                                ) {
                                    log::warn!("同步 Claude Token 到数据库失败: {e}");
                                } else {
                                    log::info!(
                                        "已同步 Claude Token 到数据库 (provider: {provider_id})"
                                    );
                                }
                            }
                        }
                    }
                }
            }
            AppType::Codex => {
                let provider_id =
                    crate::settings::get_effective_current_provider(&self.db, &AppType::Codex)
                        .map_err(|e| format!("获取 Codex 当前供应商失败: {e}"))?;

                if let Some(provider_id) = provider_id {
                    if let Ok(Some(mut provider)) =
                        self.db.get_provider_by_id(&provider_id, "codex")
                    {
                        // Official rows are routing/account selectors, not
                        // credential stores. Their auth must remain empty even
                        // when the live Codex login uses OPENAI_API_KEY mode.
                        if crate::proxy::providers::is_codex_official_provider(&provider) {
                            return Ok(());
                        }
                        if let Some(token) = live_config
                            .get("auth")
                            .and_then(|v| v.get("OPENAI_API_KEY"))
                            .and_then(|v| v.as_str())
                            .map(|s| s.trim())
                            .filter(|s| !s.is_empty() && *s != PROXY_TOKEN_PLACEHOLDER)
                        {
                            if let Some(auth_obj) = provider
                                .settings_config
                                .get_mut("auth")
                                .and_then(|v| v.as_object_mut())
                            {
                                auth_obj.insert("OPENAI_API_KEY".to_string(), json!(token));
                            } else {
                                if provider.settings_config.is_null() {
                                    provider.settings_config = json!({});
                                }

                                if let Some(root) = provider.settings_config.as_object_mut() {
                                    root.insert(
                                        "auth".to_string(),
                                        json!({ "OPENAI_API_KEY": token }),
                                    );
                                } else {
                                    log::warn!(
                                        "Codex provider settings_config 格式异常（非对象），跳过写入 Token (provider: {provider_id})"
                                    );
                                }
                            }

                            if let Err(e) = self.db.update_provider_settings_config(
                                "codex",
                                &provider_id,
                                &provider.settings_config,
                            ) {
                                log::warn!("同步 Codex Token 到数据库失败: {e}");
                            } else {
                                log::info!("已同步 Codex Token 到数据库 (provider: {provider_id})");
                            }
                        }
                    }
                }
            }
            AppType::Gemini => {
                let provider_id =
                    crate::settings::get_effective_current_provider(&self.db, &AppType::Gemini)
                        .map_err(|e| format!("获取 Gemini 当前供应商失败: {e}"))?;

                if let Some(provider_id) = provider_id {
                    if let Ok(Some(mut provider)) =
                        self.db.get_provider_by_id(&provider_id, "gemini")
                    {
                        if let Some(token) = live_config
                            .get("env")
                            .and_then(|v| v.get("GEMINI_API_KEY"))
                            .and_then(|v| v.as_str())
                            .map(|s| s.trim())
                            .filter(|s| !s.is_empty() && *s != PROXY_TOKEN_PLACEHOLDER)
                        {
                            if let Some(env_obj) = provider
                                .settings_config
                                .get_mut("env")
                                .and_then(|v| v.as_object_mut())
                            {
                                env_obj.insert("GEMINI_API_KEY".to_string(), json!(token));
                            } else {
                                if provider.settings_config.is_null() {
                                    provider.settings_config = json!({});
                                }

                                if let Some(root) = provider.settings_config.as_object_mut() {
                                    root.insert(
                                        "env".to_string(),
                                        json!({ "GEMINI_API_KEY": token }),
                                    );
                                } else {
                                    log::warn!(
                                        "Gemini provider settings_config 格式异常（非对象），跳过写入 Token (provider: {provider_id})"
                                    );
                                }
                            }

                            if let Err(e) = self.db.update_provider_settings_config(
                                "gemini",
                                &provider_id,
                                &provider.settings_config,
                            ) {
                                log::warn!("同步 Gemini Token 到数据库失败: {e}");
                            } else {
                                log::info!(
                                    "已同步 Gemini Token 到数据库 (provider: {provider_id})"
                                );
                            }
                        }
                    }
                }
            }
            AppType::GrokBuild => {
                let provider_id =
                    crate::settings::get_effective_current_provider(&self.db, &AppType::GrokBuild)
                        .map_err(|e| format!("获取 Grok Build 当前供应商失败: {e}"))?;

                if let Some(provider_id) = provider_id {
                    if let Ok(Some(mut provider)) =
                        self.db.get_provider_by_id(&provider_id, "grokbuild")
                    {
                        let live_config_toml = live_config
                            .get("config")
                            .and_then(Value::as_str)
                            .unwrap_or_default();
                        if let Some(token) =
                            crate::grok_config::extract_inline_api_key(live_config_toml)
                        {
                            if !token.is_empty() && token != PROXY_TOKEN_PLACEHOLDER {
                                if let Some(provider_config) = provider
                                    .settings_config
                                    .get("config")
                                    .and_then(Value::as_str)
                                {
                                    let updated =
                                        crate::grok_config::update_api_key(provider_config, &token)
                                            .map_err(|e| {
                                                format!("更新 Grok Build API Key 失败: {e}")
                                            })?;
                                    provider.settings_config["config"] = json!(updated);
                                    self.db
                                        .update_provider_settings_config(
                                            "grokbuild",
                                            &provider_id,
                                            &provider.settings_config,
                                        )
                                        .map_err(|e| {
                                            format!("同步 Grok Build Token 到数据库失败: {e}")
                                        })?;
                                }
                            }
                        }
                    }
                }
            }
            _ => {}
        }

        Ok(())
    }

    async fn sync_live_to_providers(&self) -> Result<(), String> {
        if let Ok(live_config) = self.read_claude_live() {
            self.sync_live_config_to_provider(&AppType::Claude, &live_config)
                .await?;
        }

        if let Ok(live_config) = self.read_codex_live() {
            self.sync_live_config_to_provider(&AppType::Codex, &live_config)
                .await?;
        }

        if let Ok(live_config) = self.read_gemini_live() {
            self.sync_live_config_to_provider(&AppType::Gemini, &live_config)
                .await?;
        }

        if let Ok(live_config) = self.read_grok_live() {
            self.sync_live_config_to_provider(&AppType::GrokBuild, &live_config)
                .await?;
        }

        log::info!("Live 配置 Token 同步完成");
        Ok(())
    }

    /// 停止代理服务器
    pub async fn stop(&self) -> Result<(), String> {
        self.stop_inner(false).await
    }

    pub(crate) async fn stop_before_exit(&self) -> Result<(), String> {
        // Stop the Codex app-server worker before shutdown restores config.toml so it
        // cannot sample the temporary restored config and advance startup freshness.
        self.stop_codex_app_server_worker().await;
        self.stop_inner(true).await
    }

    async fn stop_inner(&self, keep_trae_catalogs: bool) -> Result<(), String> {
        // A late catalog writer must not undo a client's shutdown restoration.
        // Writers recheck this flag while holding their own configuration lock.
        self.catalog_sync.pause_clients(true);
        self.reset_native_status();
        self.intent_runtime.flush_continuations().await;
        let client = self.intent_client.clone();
        let manager = self.agent_connections.clone();
        let _ = tokio::task::spawn_blocking(move || {
            if manager.codex_intent()?.is_some() {
                if let Some(selected) = client.selected_model()? {
                    manager.set_codex_intent(Some(&selected), true)?;
                }
            }
            Ok::<_, String>(())
        })
        .await;
        let intent_cleanup = if self.intent_client.active_or_pending() {
            self.disable_intent_client().await
        } else {
            Ok(())
        };
        let shared_cleanup = self
            .restore_shared_connections(true, keep_trae_catalogs)
            .await;
        self.doubaowork.disable().await;
        if let Some(server) = self.server.write().await.take() {
            if let Ok(mut snapshot) = self.pi_routing.runtime.catalog.write() {
                *snapshot = None;
            }
            server
                .stop()
                .await
                .map_err(|e| format!("停止代理服务器失败: {e}"))?;

            // 停止时设置 proxy_enabled = false
            let mut global_config = self
                .db
                .get_global_proxy_config()
                .await
                .map_err(|e| format!("获取全局代理配置失败: {e}"))?;

            if global_config.proxy_enabled {
                global_config.proxy_enabled = false;
                if let Err(e) = self.db.update_global_proxy_config(global_config).await {
                    log::warn!("更新代理总开关失败: {e}");
                }
            }

            log::info!("代理服务器已停止");
            intent_cleanup.and(shared_cleanup)
        } else {
            intent_cleanup
                .and(shared_cleanup)
                .and(Err("代理服务器未运行".to_string()))
        }
    }

    async fn restore_shared_connections(
        &self,
        preserve_intent: bool,
        keep_trae_catalogs: bool,
    ) -> Result<(), String> {
        // Each adapter owns separate files and a separate switch lock. A slow
        // desktop bridge must not delay restoration of unrelated clients.
        let results = futures::future::join_all(
            super::agent_connections::APPS
                .iter()
                .copied()
                .filter(|app| *app != "codex")
                .chain(["trae", "trae-intl"])
                .map(|app| {
                    self.restore_shared_connection(app, preserve_intent, keep_trae_catalogs)
                }),
        )
        .await;
        results
            .into_iter()
            .collect::<Result<Vec<_>, _>>()
            .map(|_| ())
    }

    async fn restore_shared_connection(
        &self,
        app: &'static str,
        preserve_intent: bool,
        keep_trae_catalogs: bool,
    ) -> Result<(), String> {
        use super::{
            agent_connections::CONFLICT,
            trae_bridge::shared::{Client, Edition},
        };
        if !self.agent_connections.owns(app) {
            return Ok(());
        }
        let guard = self.lock_switch_for_app(app).await;
        if !self.agent_connections.owns(app) {
            return Ok(());
        }
        self.intent_runtime
            .connections
            .revoke(app, "agent_settings_restored");
        let manager = self.agent_connections.clone();
        if let Some(edition) = Edition::parse(app) {
            if keep_trae_catalogs && manager.bridge_for(edition).bridge_enabled() {
                // Restore the launch preferences without removing model IDs from open chats.
                return tokio::task::spawn_blocking(move || Client(edition).restore())
                    .await
                    .map_err(|_| CONFLICT.to_owned())?
                    .map_err(|_| CONFLICT.to_owned());
            }
            if !preserve_intent {
                tokio::task::spawn_blocking(move || match edition {
                    Edition::China => manager.bridge_select(false),
                    Edition::International => manager.bridge_for(edition).bridge_select(false),
                })
                .await
                .map_err(|_| super::agent_connections::FAILED)??;
            }
            drop(guard);
            match edition {
                Edition::China => self.sync_shared_trae(true).await,
                Edition::International => self.sync_shared_trae_intl(true).await,
            }
            return Ok(());
        }
        tokio::task::spawn_blocking(move || {
            if preserve_intent {
                manager.suspend(app)
            } else {
                manager.disconnect(app)
            }
        })
        .await
        .map_err(|_| CONFLICT.to_owned())?
        .map_err(|_| CONFLICT.to_owned())
    }

    pub(crate) fn reset_native_status(&self) {
        self.intent_runtime.native.reset_status();
    }

    pub(crate) async fn disable_intent_client(&self) -> Result<(), String> {
        self.restore_codex_connection(false).await
    }

    pub(crate) async fn disconnect_codex_agent(&self) -> Result<(), String> {
        self.restore_codex_connection(true).await
    }

    async fn restore_codex_connection(&self, explicit: bool) -> Result<(), String> {
        self.reset_native_status();
        self.intent_runtime.flush_continuations().await;
        let _guard = self.lock_switch_for_app("codex").await;
        let manager = self.intent_client.clone();
        let result = tokio::task::spawn_blocking(move || {
            if explicit {
                manager.disconnect()
            } else {
                manager.restore()
            }
        })
        .await
        .map_err(|_| "intentRouting.clientFailed")?;
        self.schedule_codex_thread_sync();
        result
    }

    fn schedule_codex_thread_sync(&self) {
        let Ok(mut worker) = self.codex_thread_worker.lock() else {
            return;
        };
        if worker.as_ref().is_some_and(|task| !task.is_finished()) {
            return;
        }
        let manager = self.intent_client.clone();
        let locks = self.switch_locks.clone();
        let task = tokio::spawn(async move {
            loop {
                tokio::time::sleep(std::time::Duration::from_secs(65)).await;
                let _guard = locks.lock_for_app("codex").await;
                let manager = manager.clone();
                let pending = tokio::task::spawn_blocking(move || {
                    if !manager.thread_sync_pending() {
                        return false;
                    }
                    if manager.sync_threads().is_err() {
                        log::warn!("Codex conversation provider recovery remains pending");
                    }
                    manager.thread_sync_pending()
                })
                .await
                .unwrap_or(false);
                if !pending {
                    break;
                }
            }
        });
        *worker = Some(task.abort_handle());
    }

    /// Publish enabled global resources without changing any client's live configuration.
    pub(crate) async fn refresh_global_routing(&self) -> Result<(), String> {
        let _guard = self.global_routing_lock.lock().await;
        self.refresh_global_routing_inner().await
    }

    async fn refresh_codex_menu_with(
        db: Arc<Database>,
        codex_oauth_manager: Arc<CodexOAuthManager>,
        intent_runtime: Arc<crate::proxy::intent::Runtime>,
        menu_lock: Arc<tokio::sync::Mutex<()>>,
    ) -> Result<(), String> {
        use super::intent_routing::{catalog, menu};
        let _guard = menu_lock.lock().await;
        if !intent_runtime.menu_active() {
            return Ok(());
        }
        let generation = db.routing_generation();
        let (providers, _) =
            catalog::prepare_providers(db.clone(), codex_oauth_manager.clone(), false).await?;
        let discovery = providers.clone();
        let db_for_catalog = db.clone();
        let (groups, stand_ins, current, context_settings) =
            tokio::task::spawn_blocking(move || {
                let catalog =
                    db_for_catalog.intent_routing_catalog_with_providers(Some(discovery))?;
                let current = crate::settings::get_effective_current_provider(
                    &db_for_catalog,
                    &AppType::Codex,
                )
                .map_err(|_| "intentRouting.failed")?;
                Ok::<_, String>((
                    catalog.groups,
                    catalog.stand_ins,
                    current,
                    catalog.context_settings,
                ))
            })
            .await
            .map_err(|_| "intentRouting.failed")??;
        let mut prepared = menu::prepare_with_stand_ins(
            codex_oauth_manager,
            providers,
            groups,
            current,
            stand_ins,
        )
        .await?;
        prepared.context_settings = context_settings;
        if let Some(previous) = intent_runtime.menu_snapshot()? {
            prepared.preserve_from(&previous);
        }
        if db.routing_generation() != generation {
            return Err("intentRouting.conflict".into());
        }
        let published = crate::proxy::intent::PublishedMenu::new(Arc::new(prepared), generation);
        intent_runtime
            .native
            .refresh_published_menu(published.clone());
        intent_runtime.set_menu(published)?;
        Ok(())
    }

    pub(crate) async fn ensure_global_routing(&self) -> Result<(), String> {
        Self::ensure_global_routing_with(
            self.db.clone(),
            self.codex_oauth_manager.clone(),
            self.intent_runtime.clone(),
            self.global_routing_lock.clone(),
        )
        .await
    }

    pub(crate) fn schedule_upstream_endpoint_backfill(&self) {
        #[cfg(not(test))]
        {
            let service = self.clone();
            tokio::spawn(async move {
                service.backfill_routing_upstream_endpoints().await;
            });
        }
    }

    #[cfg(not(test))]
    pub(crate) async fn backfill_routing_upstream_endpoints(&self) -> usize {
        let Ok(client) = crate::proxy::http_client::get_without_redirects() else {
            return 0;
        };
        self.backfill_routing_upstream_endpoints_with_client(&client)
            .await
    }

    pub(crate) async fn backfill_routing_upstream_endpoints_with_client(
        &self,
        client: &reqwest::Client,
    ) -> usize {
        use crate::services::provider_protocol_detection::{
            detect_missing_endpoints, pick_probe_model_for_format,
        };
        use crate::services::routing_upstreams::UpstreamSource;
        use futures::stream::StreamExt;

        struct InflightGuard {
            inflight: Arc<std::sync::Mutex<std::collections::HashSet<(String, String)>>>,
            key: (String, String),
        }
        impl Drop for InflightGuard {
            fn drop(&mut self) {
                if let Ok(mut guard) = self.inflight.lock() {
                    guard.remove(&self.key);
                }
            }
        }

        const PROBE_FORMATS: [&str; 4] = [
            "openai_chat",
            "openai_responses",
            "anthropic",
            "gemini_native",
        ];

        struct ProbeTask {
            id: String,
            revision: u32,
            fingerprint: String,
            base_url: String,
            api_key: String,
            anthropic_auth_field: &'static str,
            format_models: Vec<(&'static str, String)>,
            _guard: InflightGuard,
        }

        let db = self.db.clone();
        let Ok(Ok((records, probed))) = tokio::task::spawn_blocking(move || {
            let records = db.private_routing_upstreams()?;
            let probed = db.list_upstream_protocol_probes()?;
            Ok::<_, String>((records, probed))
        })
        .await
        else {
            return 0;
        };

        let mut tasks = Vec::new();
        for record in records {
            if !record.enabled || !record.has_enabled_key() {
                continue;
            }
            if record.transport.as_ref().is_some_and(|t| {
                t.full_url || t.primary_protocol.is_some() || t.endpoints.len() > 1
            }) {
                continue;
            }
            let UpstreamSource::Api {
                base_url,
                api_key,
                api_format,
                models,
                catalog,
                auth_type,
                ..
            } = &record.source
            else {
                continue;
            };
            let fingerprint = Database::upstream_protocol_probe_fingerprint(
                base_url,
                api_format,
                auth_type.as_deref(),
            );
            if probed
                .get(&record.id)
                .is_some_and(|existing| existing == &fingerprint)
            {
                continue;
            }
            let primary_off = record.transport.as_ref().is_some_and(|t| t.primary_off);
            let active_key = if !primary_off {
                api_key.as_deref().filter(|k| !k.trim().is_empty())
            } else {
                record.transport.as_ref().and_then(|t| {
                    t.keys
                        .iter()
                        .find(|k| k.enabled && k.api_format.is_none())
                        .and_then(|k| k.key.as_deref())
                        .filter(|k| !k.trim().is_empty())
                })
            };
            let Some(active_key) = active_key else {
                continue;
            };

            let mut format_models = Vec::new();
            let mut missing_model = false;
            for format in PROBE_FORMATS {
                if format == api_format
                    || record
                        .transport
                        .as_ref()
                        .is_some_and(|t| t.endpoints.contains_key(format))
                {
                    continue;
                }
                let Some(model) = pick_probe_model_for_format(models, catalog, format) else {
                    missing_model = true;
                    break;
                };
                format_models.push((format, model));
            }
            if missing_model || format_models.is_empty() {
                continue;
            }

            let claim_key = (record.id.clone(), fingerprint.clone());
            let claimed = self
                .upstream_protocol_backfill_inflight
                .lock()
                .map(|mut set| set.insert(claim_key.clone()))
                .unwrap_or(false);
            if !claimed {
                continue;
            }

            let anthropic_auth_field = if auth_type.as_deref() == Some("api-key") {
                "ANTHROPIC_API_KEY"
            } else {
                "ANTHROPIC_AUTH_TOKEN"
            };
            tasks.push(ProbeTask {
                id: record.id,
                revision: record.revision,
                fingerprint,
                base_url: base_url.clone(),
                api_key: active_key.to_owned(),
                anthropic_auth_field,
                format_models,
                _guard: InflightGuard {
                    inflight: self.upstream_protocol_backfill_inflight.clone(),
                    key: claim_key,
                },
            });
        }

        if tasks.is_empty() {
            return 0;
        }

        let results: Vec<(ProbeTask, Result<_, String>)> = futures::stream::iter(tasks)
            .map(|task| async move {
                let res = detect_missing_endpoints(
                    client,
                    &task.base_url,
                    &task.api_key,
                    Some(task.anthropic_auth_field),
                    &task.format_models,
                )
                .await;
                (task, res)
            })
            .buffer_unordered(4)
            .collect()
            .await;

        let mut updated = 0usize;
        for (task, outcome) in results {
            let Ok(report) = outcome else {
                continue;
            };
            if !report.decisive {
                continue;
            }
            let added_formats: Vec<&'static str> =
                report.verified.iter().map(|(fmt, _)| *fmt).collect();
            let id = task.id.clone();
            let fingerprint = task.fingerprint.clone();
            let db = self.db.clone();
            let verified = report.verified;
            if let Ok(Ok(true)) = tokio::task::spawn_blocking(move || {
                db.record_probed_routing_upstream_endpoints(
                    &id,
                    task.revision,
                    &fingerprint,
                    &verified,
                )
            })
            .await
            {
                updated += 1;
                log::info!(
                    "[RoutingUpstreams] Backfilled protocol endpoints for provider={}: formats={added_formats:?}",
                    task.id
                );
            }
        }

        if updated > 0 {
            self.schedule_routing_refresh().await;
        }
        updated
    }

    async fn ensure_global_routing_with(
        db: Arc<Database>,
        codex_oauth_manager: Arc<CodexOAuthManager>,
        intent_runtime: Arc<crate::proxy::intent::Runtime>,
        global_routing_lock: Arc<tokio::sync::Mutex<()>>,
    ) -> Result<(), String> {
        let _guard = global_routing_lock.lock().await;
        if intent_runtime.global_snapshot()?.is_some()
            && intent_runtime.global_current(db.routing_generation())
        {
            return Ok(());
        }
        Self::refresh_global_routing_with(db, codex_oauth_manager, intent_runtime).await
    }

    async fn refresh_global_routing_inner(&self) -> Result<(), String> {
        Self::refresh_global_routing_with(
            self.db.clone(),
            self.codex_oauth_manager.clone(),
            self.intent_runtime.clone(),
        )
        .await
    }

    async fn refresh_global_routing_with(
        db: Arc<Database>,
        codex_oauth_manager: Arc<CodexOAuthManager>,
        intent_runtime: Arc<crate::proxy::intent::Runtime>,
    ) -> Result<(), String> {
        use super::intent_routing::{catalog, menu};
        let started = std::time::Instant::now();
        let result = async {
            let generation = db.routing_generation();
            let (providers, _) =
                catalog::prepare_providers(db.clone(), codex_oauth_manager.clone(), false).await?;
            let providers_ready = started.elapsed();
            let discovery = providers.clone();
            let db_for_catalog = db.clone();
            let (groups, stand_ins) = tokio::task::spawn_blocking(move || {
                let catalog =
                    db_for_catalog.intent_routing_catalog_with_providers(Some(discovery))?;
                Ok::<_, String>((catalog.groups, catalog.stand_ins))
            })
            .await
            .map_err(|_| "intentRouting.failed")??;
            let catalog_ready = started.elapsed();
            intent_runtime.reserve_global_aliases(groups.iter().map(|g| g.alias()))?;
            if providers.is_empty() && !groups.iter().any(|group| group.enabled) {
                intent_runtime.clear_global();
                return Ok(());
            }
            let mut prepared = menu::prepare_with_stand_ins(
                codex_oauth_manager.clone(),
                providers,
                groups,
                None,
                stand_ins,
            )
            .await?;
            log::info!(
                "Routing catalog prepared: providers_ms={} definitions_ms={} targets_ms={}",
                providers_ready.as_millis(),
                catalog_ready.saturating_sub(providers_ready).as_millis(),
                started.elapsed().saturating_sub(catalog_ready).as_millis()
            );
            prepared.context_settings = db.routing_context_settings()?;
            if db.routing_generation() != generation {
                return Err("intentRouting.conflict".into());
            }
            intent_runtime.set_global(prepared, generation)
        }
        .await;
        if result.is_err() {
            // Never leave a previous account or deleted resource executable after a failed refresh.
            intent_runtime.invalidate_global();
        }
        result
    }

    pub(crate) async fn sync_codex_configuration(&self) {
        // Recovery must also resume after startup, including a stopped gateway.
        self.schedule_codex_thread_sync();
        if !self.is_running().await {
            return;
        }
        let _guard = self.lock_switch_for_app("codex").await;
        if self.catalog_sync.clients_paused() {
            return;
        }
        let Ok(status) = self.get_status().await else {
            return;
        };
        let manager = self.intent_client.clone();
        let base = format!("http://127.0.0.1:{}/intent/v1", status.port);
        if !matches!(
            tokio::task::spawn_blocking(move || manager.sync_configuration(&base)).await,
            Ok(Ok(()))
        ) {
            log::warn!("Codex configuration repair could not complete; check connection status");
        }
    }

    pub(crate) async fn sync_shared_agent_catalogs(&self) {
        if !self.is_running().await {
            return;
        }
        // Keep each client's serialization and completion barrier while allowing
        // other clients to progress during a busy lock or a slow bridge request.
        futures::future::join_all(
            super::agent_connections::APPS
                .iter()
                .copied()
                .chain(["trae", "trae-intl"])
                .map(|app| async move {
                    let started = std::time::Instant::now();
                    match app {
                        "codex" => self.sync_codex_configuration().await,
                        "trae" => self.sync_shared_trae(false).await,
                        "trae-intl" => self.sync_shared_trae_intl(false).await,
                        _ => self.sync_shared_agent_catalog(app).await,
                    }
                    log::info!(
                        "Routing client sync completed: client={app} elapsed_ms={}",
                        started.elapsed().as_millis()
                    );
                }),
        )
        .await;
    }

    pub(crate) async fn sync_shared_agent_catalog(&self, app: &str) {
        if !self.is_running().await {
            return;
        }
        let _guard = self.lock_switch_for_app(app).await;
        if self.catalog_sync.clients_paused() {
            return;
        }
        let Some(menu) = self.intent_runtime.global_snapshot().ok().flatten() else {
            // Admission belongs to the Agent connection. Catalog readiness is
            // checked independently before model discovery or forwarding.
            return;
        };
        let port = match self.get_status().await {
            Ok(status) => status.port,
            Err(_) => return,
        };
        let manager = self.agent_connections.clone();
        let origin = format!("http://127.0.0.1:{port}");
        let app_id = app.to_owned();
        match tokio::task::spawn_blocking(move || manager.refresh(&app_id, &menu, &origin)).await {
            Ok(Ok(Some(receipt))) => {
                let _ = self.intent_runtime.connections.install(&receipt);
            }
            Ok(Ok(None)) => {}
            _ => {
                self.intent_runtime
                    .connections
                    .revoke(app, "agent_catalog_sync_failed");
                log::warn!(
                    "Agent catalog could not be synchronized; reconnect is required: agent={app}"
                );
            }
        }
    }

    pub(crate) async fn reapply_agent_connection(&self, app: &str) -> Result<(), String> {
        use super::agent_connections::{self, EMPTY, FAILED};
        if !agent_connections::APPS.contains(&app) {
            return Err(FAILED.into());
        }
        // Validate the current catalog before releasing any existing connection fields.
        let info = self.start().await?;
        self.refresh_global_routing().await?;
        let menu = self.intent_runtime.global_snapshot()?.ok_or(EMPTY)?;
        let catalog = agent_connections::models(&menu);
        let manager = self.agent_connections.clone();
        let app_id = app.to_owned();
        let selected = if app == "codex" {
            let client = self.intent_client.clone();
            tokio::task::spawn_blocking(move || {
                let desired = manager.codex_intent()?;
                if desired.is_none()
                    && !client.active_or_pending()
                    && !client.status()?.orphaned_config
                {
                    return Err(agent_connections::CONFLICT.into());
                }
                Ok::<_, String>(client.selected_model()?.or(desired.flatten()))
            })
            .await
            .map_err(|_| FAILED)??
        } else {
            tokio::task::spawn_blocking(move || {
                manager
                    .load(&app_id)?
                    .map(|receipt| Some(receipt.model))
                    .ok_or_else(|| agent_connections::CONFLICT.to_owned())
            })
            .await
            .map_err(|_| FAILED)??
        };
        let selected = selected
            .filter(|model| catalog.iter().any(|entry| &entry.id == model))
            .or_else(|| menu.default_model.clone())
            .or_else(|| catalog.first().map(|entry| entry.id.clone()))
            .ok_or(EMPTY)?;
        if app == "codex" {
            self.connect_codex_agent_inner(true, false, Some(selected.clone()), true)
                .await?;
            let manager = self.agent_connections.clone();
            return tokio::task::spawn_blocking(move || {
                manager.set_codex_intent(Some(&selected), true)
            })
            .await
            .map_err(|_| FAILED)?;
        }
        let _guard = self.lock_switch_for_app(app).await;
        let manager = self.agent_connections.clone();
        let runtime = self.intent_runtime.clone();
        let app_id = app.to_owned();
        let result = tokio::task::spawn_blocking(move || {
            let origin = format!("http://127.0.0.1:{}", info.port);
            if let Some(receipt) =
                manager.refresh_for_reapply(&app_id, &menu, &origin, &selected)?
            {
                return runtime.connections.install(&receipt);
            }
            runtime.connections.revoke(&app_id, "connection_reapplied");
            if app_id == "claude-desktop" {
                manager.model_visibility(&app_id)?;
            }
            manager.release_for_reapply(&app_id)?;
            let receipt = manager.build(&app_id, &menu, &origin, &selected)?;
            manager.install(receipt.clone())?;
            runtime.connections.install(&receipt)
        })
        .await
        .unwrap_or_else(|_| Err(FAILED.into()));
        result.inspect_err(|_| {
            self.intent_runtime
                .connections
                .revoke(app, "connection_reapply_failed")
        })
    }

    pub(crate) async fn connect_codex_menu(
        &self,
        consent: bool,
        refresh: bool,
    ) -> Result<super::intent_routing::client::Status, String> {
        self.connect_codex_agent(consent, refresh, None).await
    }

    pub(crate) async fn connect_codex_agent(
        &self,
        consent: bool,
        refresh: bool,
        selected: Option<String>,
    ) -> Result<super::intent_routing::client::Status, String> {
        self.connect_codex_agent_inner(consent, refresh, selected, false)
            .await
    }

    async fn connect_codex_agent_inner(
        &self,
        consent: bool,
        refresh: bool,
        selected: Option<String>,
        reapply: bool,
    ) -> Result<super::intent_routing::client::Status, String> {
        use super::intent_routing::{catalog, menu};
        let _guard = self.lock_switch_for_app("codex").await;
        if !consent && self.catalog_sync.clients_paused() {
            return Err("intentRouting.proxyRequired".into());
        }
        let generation = self.db.routing_generation();
        let result = async {
            if !consent && !self.intent_runtime.menu_active() {
                return Err("intentRouting.invalid".into());
            }
            if !self.is_running().await {
                return Err("intentRouting.proxyRequired".into());
            }
            let (providers, _) = catalog::prepare_providers(
                self.db.clone(),
                self.codex_oauth_manager.clone(),
                refresh,
            )
            .await?;
            let db = self.db.clone();
            let discovery = providers.clone();
            let (groups, stand_ins, current, context_settings) =
                tokio::task::spawn_blocking(move || {
                    let catalog = db.intent_routing_catalog_with_providers(Some(discovery))?;
                    let current =
                        crate::settings::get_effective_current_provider(&db, &AppType::Codex)
                            .map_err(|_| "intentRouting.failed")?;
                    Ok::<_, String>((
                        catalog.groups,
                        catalog.stand_ins,
                        current,
                        catalog.context_settings,
                    ))
                })
                .await
                .map_err(|_| "intentRouting.failed")??;
            let mut menu = menu::prepare_with_stand_ins(
                self.codex_oauth_manager.clone(),
                providers,
                groups,
                current,
                stand_ins,
            )
            .await?;
            menu.context_settings = context_settings;
            if let Some(previous) = self.intent_runtime.menu_snapshot()? {
                menu.preserve_from(&previous);
            }
            let selected = selected.or_else(|| {
                if !consent || self.intent_runtime.menu_active() {
                    return None;
                }
                self.agent_connections
                    .remembered_model("codex")
                    .filter(|alias| menu.groups.contains_key(alias))
            });
            if selected
                .as_ref()
                .is_some_and(|alias| !menu.groups.contains_key(alias))
            {
                return Err("agentConnections.noModels".into());
            }
            let port = self
                .get_status()
                .await
                .map_err(|_| "intentRouting.clientFailed")?
                .port;
            self.activate_codex_groups_inner(
                crate::proxy::intent::PublishedMenu::new(Arc::new(menu), generation),
                format!("http://127.0.0.1:{port}/intent/v1"),
                consent,
                selected,
                reapply,
            )
            .await?;
            let manager = self.intent_client.clone();
            tokio::task::spawn_blocking(move || manager.status())
                .await
                .map_err(|_| "intentRouting.clientFailed")?
        }
        .await;
        if result.is_err() && self.db.routing_generation() == generation {
            self.reset_native_status();
            if !consent {
                // Revoke stale targets before releasing the configuration switch lock.
                self.intent_runtime.clear_menu();
            }
        }
        result
    }

    #[cfg(test)]
    async fn activate_codex_groups(
        &self,
        menu: Arc<crate::proxy::intent::Menu>,
        base: String,
    ) -> Result<(), String> {
        self.activate_codex_groups_inner(menu, base, true, None, false)
            .await
    }

    // The caller owns Codex's switch lock and has already prepared every target.
    async fn activate_codex_groups_inner(
        &self,
        menu: impl Into<crate::proxy::intent::PublishedMenu>,
        base: String,
        reconnect: bool,
        selected: Option<String>,
        reapply: bool,
    ) -> Result<(), String> {
        use crate::proxy::intent::native;
        let menu = menu.into();
        let ordinary = self
            .db
            .get_proxy_config_for_app("codex")
            .await
            .map_err(|_| "intentRouting.clientFailed")?
            .enabled;
        if ordinary {
            if self.intent_client.active_or_pending() {
                return Err("intentRouting.clientConflict".into());
            }
            self.set_ordinary_takeover_inner(&AppType::Codex, false, false)
                .await
                .map_err(|_| "intentRouting.clientFailed")?;
        }
        let manager = self.intent_client.clone();
        let repair_base = base.clone();
        let restored = tokio::task::spawn_blocking(move || {
            manager.sync_configuration(&repair_base)?;
            manager.config_snapshot()
        })
        .await
        .map_err(|_| "intentRouting.clientFailed")??;
        let manager = self.intent_client.clone();
        let runtime = self.intent_runtime.clone();
        let checkpoint_key = self.native_checkpoint_key.clone();
        let native_url = Self::native_codex_url(&base);
        let candidate = tokio::task::spawn_blocking(move || {
            let url = native_url.ok_or("unsupported")?;
            // Validate the selected Codex files, not Vary's inherited launcher environment.
            let snapshot = manager
                .config_snapshot()
                .map_err(|_| "reconnect_required")?;
            let doc: toml::Value = snapshot
                .as_deref()
                .unwrap_or("")
                .parse()
                .map_err(|_| "unsupported")?;
            let owned = manager
                .native_owned_url()
                .map_err(|_| "reconnect_required")?;
            let was_native = owned.is_some()
                || doc.get("openai_base_url").and_then(toml::Value::as_str) == Some(url.as_str());
            if !native::signed_in(manager.config_path()).unwrap_or(was_native) {
                return Err("unsupported");
            }
            if !reapply && !reconnect && doc.get("openai_base_url").is_some() && !was_native {
                return Err("reconnect_required");
            }
            runtime
                .native
                .prepare_checkpoints(&checkpoint_key)
                .map_err(|_| "unsupported")?;
            Ok(url)
        })
        .await
        .unwrap_or(Err("reconnect_required"));
        if let Err(status) = &candidate {
            self.intent_runtime.native.set_status(status);
        }
        let manager = self.intent_client.clone();
        let requested_native = candidate.as_ref().ok().cloned();
        let activation_base = base.clone();
        let activation_menu = menu.clone();
        let activation = tokio::task::spawn_blocking(move || {
            let apply = |menu, native_url: Option<&str>| {
                if reapply {
                    manager.reapply_menu_with_selection(
                        menu,
                        &activation_base,
                        native_url,
                        selected.as_deref(),
                    )
                } else {
                    manager.activate_menu_with_selection(
                        menu,
                        &activation_base,
                        native_url,
                        reconnect,
                        selected.as_deref(),
                    )
                }
            };
            match apply(activation_menu, requested_native.as_deref()) {
                Err(error)
                    if requested_native.is_some() && error == "intentRouting.nativeConflict" =>
                {
                    // This conflict is reported before any catalog or receipt writes.
                    apply(menu, None)?;
                    Ok(false)
                }
                result => result.map(|()| requested_native.is_some()),
            }
        })
        .await
        .map_err(|_| "intentRouting.clientFailed".to_string())
        .and_then(|r| r);
        match &activation {
            Ok(true) => self.intent_runtime.native.set_status("pending"),
            Ok(false) if candidate.is_ok() => {
                self.intent_runtime.native.set_status("reconnect_required")
            }
            Err(_) => self.intent_runtime.native.set_status("reconnect_required"),
            _ => {}
        }
        if activation.is_err() && ordinary {
            // A failed journaled install must recover before another writer resumes.
            let manager = self.intent_client.clone();
            tokio::task::spawn_blocking(move || {
                manager.restore()?;
                if manager.config_snapshot()? != restored {
                    return Err("intentRouting.clientConflict".into());
                }
                Ok::<_, String>(())
            })
            .await
            .map_err(|_| "intentRouting.clientConflict")??;
            self.set_ordinary_takeover_inner(&AppType::Codex, true, false)
                .await
                .map_err(|_| "intentRouting.modeRecoveryRequired")?;
        }
        self.schedule_codex_thread_sync();
        let result = activation.map(|_| ());
        if result.is_ok() {
            let manager = self.agent_connections.clone();
            let _ = tokio::task::spawn_blocking(move || manager.record_codex_desktop_application())
                .await;
        }
        result
    }

    fn native_codex_url(base: &str) -> Option<String> {
        let mut url = url::Url::parse(base).ok()?;
        if url.scheme() != "http"
            || !url.username().is_empty()
            || url.password().is_some()
            || !matches!(url.host_str(), Some("127.0.0.1" | "[::1]" | "localhost"))
            || !url.port().is_some_and(|port| port != 0)
            || url.path() != "/intent/v1"
            || url.query().is_some()
            || url.fragment().is_some()
        {
            return None;
        }
        url.set_path("/backend-api/codex");
        Some(url.to_string())
    }

    /// 停止代理服务器（恢复 Live 配置，用户手动关闭时使用）
    ///
    /// 会清除 settings 表中的代理状态，下次启动不会自动恢复。
    pub async fn stop_with_restore(&self) -> Result<(), String> {
        self.reset_native_status();
        self.intent_runtime.flush_continuations().await;
        self.update_security_audit_settings(&crate::database::SecurityAuditSettings {
            enabled: false,
        })
        .await?;

        // Configuration conflicts must not prevent an explicit gateway shutdown.
        let pi_cleanup_error = match self.pi_routing.enabled() {
            Ok(true) => self.disable_pi_routing().await.err(),
            Ok(false) => None,
            Err(error) => Some(error),
        };
        // 1. 停止代理服务器（即使未运行也继续执行恢复逻辑）
        if let Err(e) = self.stop().await {
            log::warn!("停止代理服务器失败（将继续恢复 Live 配置）: {e}");
        }

        if self.intent_client.active_or_pending() {
            return Err("intentRouting.clientConflict".into());
        }
        // 2. 恢复原始 Live 配置
        self.restore_live_configs().await?;

        self.restore_shared_connections(false, false).await?;
        let manager = self.agent_connections.clone();
        tokio::task::spawn_blocking(move || manager.set_codex_intent(None, false))
            .await
            .map_err(|_| super::agent_connections::FAILED)??;

        // 3. 清除 proxy_config 表中的接管状态（兼容旧版）
        self.db
            .set_live_takeover_active(false)
            .await
            .map_err(|e| format!("清除接管状态失败: {e}"))?;

        self.db
            .set_setting(super::qoder_proxy::ENABLED_KEY, "false")
            .map_err(|e| e.to_string())?;

        self.db
            .set_setting(super::doubao_work::ENABLED_KEY, "false")
            .map_err(|e| e.to_string())?;
        self.db
            .set_setting(super::trae_bridge::ENABLED_KEY, "false")
            .map_err(|e| e.to_string())?;

        for app in super::agent_clients::APPS {
            self.db
                .set_setting(&super::agent_clients::enabled_key(app), "false")
                .map_err(|e| e.to_string())?;
        }

        // 4. 清除所有应用的 enabled 状态（用户手动关闭，不需要下次自动恢复）
        for app_type in ["claude", "codex", "gemini", "grokbuild"] {
            if let Ok(mut config) = self.db.get_proxy_config_for_app(app_type).await {
                if config.enabled {
                    config.enabled = false;
                    if let Err(e) = self.db.update_proxy_config_for_app(config).await {
                        log::warn!("清除 {app_type} enabled 状态失败: {e}");
                    }
                }
            }
        }

        self.db
            .set_setting(super::workbuddy_proxy::ENABLED_KEY, "false")
            .map_err(|e| e.to_string())?;

        // 5. 删除备份
        self.db
            .set_setting(crate::claude_desktop_config::ROUTING_ENABLED_KEY, "false")
            .map_err(|e| e.to_string())?;
        self.db
            .delete_all_live_backups()
            .await
            .map_err(|e| format!("删除备份失败: {e}"))?;

        // 6. 重置健康状态（让健康徽章恢复为正常）
        self.db
            .clear_all_provider_health()
            .await
            .map_err(|e| format!("重置健康状态失败: {e}"))?;

        // 注意：不清除故障转移队列和开关状态，保留供下次开启代理时使用
        log::info!("代理已停止，Live 配置已恢复");
        match pi_cleanup_error {
            Some(error) => Err(error),
            None => Ok(()),
        }
    }

    /// 停止代理服务器（恢复 Live 配置，但保留 settings 表中的代理状态）
    ///
    /// 用于程序正常退出时，保留代理状态以便下次启动时自动恢复
    pub async fn stop_with_restore_keep_state(&self) -> Result<(), String> {
        // 1. 停止代理服务器（即使未运行也继续执行恢复逻辑）
        if let Err(e) = self.stop_before_exit().await {
            log::warn!("停止代理服务器失败（将继续恢复 Live 配置）: {e}");
        }

        if self.intent_client.active_or_pending() {
            return Err("intentRouting.clientConflict".into());
        }
        // 2. 恢复原始 Live 配置
        self.restore_live_configs().await?;

        // 保留各应用的 enabled 和故障转移配置，下次启动时自动恢复。
        // live_takeover_active 已废弃，无需通过旧接口回写配置。

        // 3. 删除备份（Live 配置已恢复，备份不再需要）
        self.db
            .delete_all_live_backups()
            .await
            .map_err(|e| format!("删除备份失败: {e}"))?;

        // 4. 重置健康状态
        self.db
            .clear_all_provider_health()
            .await
            .map_err(|e| format!("重置健康状态失败: {e}"))?;

        log::info!("代理已停止，Live 配置已恢复（保留代理状态，下次启动将自动恢复）");
        Ok(())
    }

    /// 备份各应用的 Live 配置
    async fn backup_live_configs(&self) -> Result<(), String> {
        // Claude
        if let Ok(config) = self.read_claude_live() {
            // 跳过已被代理接管的 Live：避免把代理占位符当作"原始 Live"存进备份槽。
            // 否则下次 start_with_takeover 在异常历史状态下（Live 已是占位符）再次
            // 调用本函数，会用代理配置覆盖一个原本正常的备份；之后 stop 恢复时
            // 即便走到备份路径也会把代理占位符再写回 Live，永久卡在 127.0.0.1:15721。
            if Self::live_has_proxy_placeholder_for_app(&AppType::Claude, &config) {
                log::warn!("claude Live 已被代理接管，不备份（避免把代理配置固化进备份槽）；下次 stop 会从 SSOT 重建 Live");
            } else {
                let json_str = serde_json::to_string(&config)
                    .map_err(|e| format!("序列化 Claude 配置失败: {e}"))?;
                self.db
                    .save_live_backup("claude", &json_str)
                    .await
                    .map_err(|e| format!("备份 Claude 配置失败: {e}"))?;
            }
        }

        // Codex
        if let Ok(mut config) = self.read_codex_live() {
            if Self::live_has_proxy_placeholder_for_app(&AppType::Codex, &config) {
                log::warn!("codex Live 已被代理接管，不备份（避免把代理配置固化进备份槽）；下次 stop 会从 SSOT 重建 Live");
            } else {
                self.strip_current_official_codex_auth_from_backup(&mut config)?;
                let json_str = serde_json::to_string(&config)
                    .map_err(|e| format!("序列化 Codex 配置失败: {e}"))?;
                self.db
                    .save_live_backup("codex", &json_str)
                    .await
                    .map_err(|e| format!("备份 Codex 配置失败: {e}"))?;
            }
        }

        // Gemini
        if let Ok(config) = self.read_gemini_live() {
            if Self::live_has_proxy_placeholder_for_app(&AppType::Gemini, &config) {
                log::warn!("gemini Live 已被代理接管，不备份（避免把代理配置固化进备份槽）；下次 stop 会从 SSOT 重建 Live");
            } else {
                let json_str = serde_json::to_string(&config)
                    .map_err(|e| format!("序列化 Gemini 配置失败: {e}"))?;
                self.db
                    .save_live_backup("gemini", &json_str)
                    .await
                    .map_err(|e| format!("备份 Gemini 配置失败: {e}"))?;
            }
        }

        // Grok Build
        if let Ok(config) = self.read_grok_live() {
            if Self::live_has_proxy_placeholder_for_app(&AppType::GrokBuild, &config) {
                log::warn!("grokbuild Live 已被代理接管，不备份；下次 stop 会从 SSOT 重建 Live");
            } else {
                let json_str = serde_json::to_string(&config)
                    .map_err(|e| format!("序列化 Grok Build 配置失败: {e}"))?;
                self.db
                    .save_live_backup("grokbuild", &json_str)
                    .await
                    .map_err(|e| format!("备份 Grok Build 配置失败: {e}"))?;
            }
        }

        log::info!("已备份所有应用的 Live 配置");
        Ok(())
    }

    /// 备份指定应用的 Live 配置（严格模式：目标配置不存在则返回错误）
    async fn backup_live_config_strict(&self, app_type: &AppType) -> Result<(), String> {
        let (app_type_str, mut config) = match app_type {
            AppType::Claude => ("claude", self.read_claude_live()?),
            AppType::Codex => ("codex", self.read_codex_live()?),
            AppType::Gemini => ("gemini", self.read_gemini_live()?),
            AppType::GrokBuild => ("grokbuild", self.read_grok_live()?),
            _ => return Err("该应用不支持代理功能".to_string()),
        };

        // 跳过已被代理接管的 Live：避免把代理占位符当作"原始 Live"存进备份槽
        // （见 backup_live_configs 中的注释）。
        if Self::live_has_proxy_placeholder_for_app(app_type, &config) {
            log::warn!(
                "{app_type_str} Live 已被代理接管，不备份（避免把代理配置固化进备份槽）；下次 stop 会从 SSOT 重建 Live"
            );
            return Ok(());
        }

        if matches!(app_type, AppType::Codex) {
            self.strip_current_official_codex_auth_from_backup(&mut config)?;
        }

        let json_str = serde_json::to_string(&config)
            .map_err(|e| format!("序列化 {app_type_str} 配置失败: {e}"))?;
        self.db
            .save_live_backup(app_type_str, &json_str)
            .await
            .map_err(|e| format!("备份 {app_type_str} 配置失败: {e}"))?;

        Ok(())
    }

    /// 构造写入 Live 的代理地址（处理 0.0.0.0 / IPv6 等特殊情况）
    async fn build_proxy_urls(&self) -> Result<(String, String), String> {
        let config = self
            .db
            .get_proxy_config()
            .await
            .map_err(|e| format!("获取代理配置失败: {e}"))?;

        // listen_address 可能是 0.0.0.0（用于监听所有网卡），但客户端无法用 0.0.0.0 连接；
        // 因此写回到各应用配置时，优先使用本机回环地址。
        let connect_host = match config.listen_address.as_str() {
            "0.0.0.0" => "127.0.0.1".to_string(),
            "::" => "::1".to_string(),
            _ => config.listen_address.clone(),
        };
        let connect_host_for_url = if connect_host.contains(':') && !connect_host.starts_with('[') {
            format!("[{connect_host}]")
        } else {
            connect_host
        };

        let mut listen_port = config.listen_port;
        if let Some(server) = self.server.read().await.as_ref() {
            let status = server.get_status().await;
            if status.running {
                listen_port = status.port;
            }
        }
        if listen_port == 0 {
            return Err("代理监听端口为 0，但代理服务器尚未运行，无法生成接管地址".to_string());
        }

        let proxy_origin = format!("http://{}:{}", connect_host_for_url, listen_port);
        let proxy_url = proxy_origin.clone();
        let proxy_codex_base_url = format!("{}/v1", proxy_origin.trim_end_matches('/'));

        Ok((proxy_url, proxy_codex_base_url))
    }

    /// Grok Build live 是否具备可接管的自定义模型表。
    ///
    /// 官方态 live（Grok CLI 自带 OAuth 登录、无 `[model.*]` 表）没有注入
    /// 占位符的落点：Grok CLI 以「config 是否为空」区分官方 OAuth / 自定义
    /// 供应商两种模式，表达不出「官方 OAuth + 自定义 base_url」。官方供应商
    /// 的接管能力门见 `official_provider_supports_proxy_takeover`（按应用逐个
    /// 开，目前仅 Codex），调用方应跳过接管或直接报错。官方态的用量统计由
    /// `session_usage_grokbuild` 从会话日志导入，不依赖代理。
    fn grok_live_config_supports_takeover(config: &Value) -> bool {
        config
            .get("config")
            .and_then(Value::as_str)
            .and_then(crate::grok_config::extract_model_config)
            .is_some()
    }

    fn apply_grok_takeover_fields(config: &mut Value, proxy_base_url: &str) -> Result<(), String> {
        let config_toml = config
            .get("config")
            .and_then(Value::as_str)
            .ok_or_else(|| "Grok Build 配置缺少 config 字段".to_string())?;
        let updated = crate::grok_config::apply_proxy_takeover(
            config_toml,
            proxy_base_url,
            PROXY_TOKEN_PLACEHOLDER,
        )
        .map_err(|e| format!("更新 Grok Build 接管配置失败: {e}"))?;
        config["config"] = json!(updated);
        Ok(())
    }

    /// 接管各应用的 Live 配置（写入代理地址）
    ///
    /// 代理服务器的路由已经根据 API 端点自动区分应用类型：
    /// - `/v1/messages` → Claude
    /// - `/v1/chat/completions`, `/v1/responses` → Codex
    /// - `/v1beta/*` → Gemini
    ///
    /// 因此不需要在 URL 中添加应用前缀。
    async fn takeover_live_configs(&self) -> Result<(), String> {
        let (proxy_url, proxy_codex_base_url) = self.build_proxy_urls().await?;
        let proxy_grok_base_url = format!("{}/grokbuild/v1", proxy_url.trim_end_matches('/'));

        // Claude: 修改 ANTHROPIC_BASE_URL，使用占位符替代真实 Token（代理会注入真实 Token）
        if let Ok(mut live_config) = self.read_claude_live() {
            let claude_provider = self.require_current_provider_for_app(&AppType::Claude)?;
            let claude_provider = self.claude_provider_with_effective_settings(&claude_provider)?;
            Self::apply_claude_takeover_fields_for_provider(
                &mut live_config,
                &proxy_url,
                &claude_provider,
            );
            self.write_claude_live(&live_config)?;
            log::info!("Claude Live 配置已接管，代理地址: {proxy_url}");
        }

        // Codex: project the selected provider through the local Responses endpoint.
        if self.read_codex_live().is_ok() {
            let codex_provider = self.require_current_provider_for_app(&AppType::Codex)?;
            self.sync_codex_live_from_provider_while_proxy_active(&codex_provider)
                .await?;
            log::info!("Codex Live 配置已接管，代理地址: {proxy_codex_base_url}");
        }

        // Gemini: 修改 GOOGLE_GEMINI_BASE_URL，使用占位符替代真实 Token（代理会注入真实 Token）
        if let Ok(mut live_config) = self.read_gemini_live() {
            if let Some(env) = live_config.get_mut("env").and_then(|v| v.as_object_mut()) {
                env.insert("GOOGLE_GEMINI_BASE_URL".to_string(), json!(&proxy_url));
                // 使用占位符，避免显示缺少 key 的警告
                env.insert("GEMINI_API_KEY".to_string(), json!(PROXY_TOKEN_PLACEHOLDER));
            } else {
                live_config["env"] = json!({
                    "GOOGLE_GEMINI_BASE_URL": &proxy_url,
                    "GEMINI_API_KEY": PROXY_TOKEN_PLACEHOLDER
                });
            }
            self.write_gemini_live(&live_config)?;
            log::info!("Gemini Live 配置已接管，代理地址: {proxy_url}");
        }

        // Grok Build: keep its own provider namespace while reusing Responses forwarding.
        if let Ok(mut live_config) = self.read_grok_live() {
            if Self::grok_live_config_supports_takeover(&live_config) {
                Self::apply_grok_takeover_fields(&mut live_config, &proxy_grok_base_url)?;
                self.write_grok_live(&live_config)?;
                log::info!("Grok Build Live 配置已接管，代理地址: {proxy_grok_base_url}");
            } else {
                log::info!("Grok Build Live 处于官方登录态（无自定义模型表），跳过代理接管");
            }
        }

        Ok(())
    }

    /// 接管指定应用的 Live 配置（严格模式：目标配置不存在则返回错误）
    async fn takeover_live_config_strict(&self, app_type: &AppType) -> Result<(), String> {
        let (proxy_url, proxy_codex_base_url) = self.build_proxy_urls().await?;
        let proxy_grok_base_url = format!("{}/grokbuild/v1", proxy_url.trim_end_matches('/'));

        match app_type {
            AppType::Claude => {
                let mut live_config = self.read_claude_live()?;
                let claude_provider = self.require_current_provider_for_app(&AppType::Claude)?;
                let claude_provider =
                    self.claude_provider_with_effective_settings(&claude_provider)?;
                Self::apply_claude_takeover_fields_for_provider(
                    &mut live_config,
                    &proxy_url,
                    &claude_provider,
                );
                self.write_claude_live(&live_config)?;
                log::info!("Claude Live 配置已接管，代理地址: {proxy_url}");
            }
            AppType::Codex => {
                self.read_codex_live()?;
                let codex_provider = self.require_current_provider_for_app(&AppType::Codex)?;
                self.sync_codex_live_from_provider_while_proxy_active(&codex_provider)
                    .await?;
                log::info!("Codex Live 配置已接管，代理地址: {proxy_codex_base_url}");
            }
            AppType::Gemini => {
                let mut live_config = self.read_gemini_live()?;

                if let Some(env) = live_config.get_mut("env").and_then(|v| v.as_object_mut()) {
                    env.insert("GOOGLE_GEMINI_BASE_URL".to_string(), json!(&proxy_url));
                    env.insert("GEMINI_API_KEY".to_string(), json!(PROXY_TOKEN_PLACEHOLDER));
                } else {
                    live_config["env"] = json!({
                        "GOOGLE_GEMINI_BASE_URL": &proxy_url,
                        "GEMINI_API_KEY": PROXY_TOKEN_PLACEHOLDER
                    });
                }

                self.write_gemini_live(&live_config)?;
                log::info!("Gemini Live 配置已接管，代理地址: {proxy_url}");
            }
            AppType::GrokBuild => {
                let mut live_config = self.read_grok_live()?;
                if !Self::grok_live_config_supports_takeover(&live_config) {
                    return Err(
                        "Grok Build 当前为官方登录态（无自定义模型表），官方供应商不支持代理接管 \
                         (Grok Build is using the official login without a custom model table; \
                         official providers cannot be taken over by the proxy)"
                            .to_string(),
                    );
                }
                Self::apply_grok_takeover_fields(&mut live_config, &proxy_grok_base_url)?;
                self.write_grok_live(&live_config)?;
                log::info!("Grok Build Live 配置已接管，代理地址: {proxy_grok_base_url}");
            }
            _ => return Err("该应用不支持代理功能".to_string()),
        }

        Ok(())
    }

    /// 接管指定应用的 Live 配置（尽力而为：配置不存在/读取失败则跳过）
    async fn takeover_live_config_best_effort(&self, app_type: &AppType) -> Result<(), String> {
        let (proxy_url, _) = self.build_proxy_urls().await?;
        let proxy_grok_base_url = format!("{}/grokbuild/v1", proxy_url.trim_end_matches('/'));

        match app_type {
            AppType::Claude => {
                if let Ok(mut live_config) = self.read_claude_live() {
                    let claude_provider = self
                        .get_current_provider_for_app(&AppType::Claude)
                        .ok()
                        .flatten();
                    if let Some(provider) = claude_provider.as_ref() {
                        let provider = self.claude_provider_with_effective_settings(provider)?;
                        Self::apply_claude_takeover_fields_for_provider(
                            &mut live_config,
                            &proxy_url,
                            &provider,
                        );
                    } else {
                        Self::apply_claude_takeover_fields_with_policy(
                            &mut live_config,
                            &proxy_url,
                            ClaudeTakeoverAuthPolicy::PreserveExistingOrAuthToken,
                        );
                    }
                    let _ = self.write_claude_live(&live_config);
                }
            }
            AppType::Codex if self.read_codex_live().is_ok() => {
                let codex_provider = self.require_current_provider_for_app(&AppType::Codex)?;
                self.sync_codex_live_from_provider_while_proxy_active(&codex_provider)
                    .await?;
            }
            AppType::Gemini => {
                if let Ok(mut live_config) = self.read_gemini_live() {
                    if let Some(env) = live_config.get_mut("env").and_then(|v| v.as_object_mut()) {
                        env.insert("GOOGLE_GEMINI_BASE_URL".to_string(), json!(&proxy_url));
                        env.insert("GEMINI_API_KEY".to_string(), json!(PROXY_TOKEN_PLACEHOLDER));
                    } else {
                        live_config["env"] = json!({
                            "GOOGLE_GEMINI_BASE_URL": &proxy_url,
                            "GEMINI_API_KEY": PROXY_TOKEN_PLACEHOLDER
                        });
                    }

                    let _ = self.write_gemini_live(&live_config);
                }
            }
            AppType::GrokBuild => {
                if let Ok(mut live_config) = self.read_grok_live() {
                    if Self::grok_live_config_supports_takeover(&live_config) {
                        Self::apply_grok_takeover_fields(&mut live_config, &proxy_grok_base_url)?;
                        let _ = self.write_grok_live(&live_config);
                    } else {
                        log::info!(
                            "Grok Build Live 处于官方登录态（无自定义模型表），跳过代理接管"
                        );
                    }
                }
            }
            _ => {}
        }

        Ok(())
    }

    /// Re-project an app's takeover Live config after a proxy restart.
    ///
    /// The per-app switch lock is shared with provider switch/update and Auth
    /// Center credential removal. Re-read `enabled` only after acquiring it so
    /// a stale pre-lock takeover snapshot cannot recreate Live state after a
    /// concurrent disable/remove transaction has committed.
    async fn reproject_takeover_live_config_if_enabled(
        &self,
        app_type: &AppType,
    ) -> Result<bool, String> {
        let app_type_str = app_type.as_str();
        let _guard = self.switch_locks.lock_for_app(app_type_str).await;
        let current_config = match self.db.get_proxy_config_for_app(app_type_str).await {
            Ok(config) => config,
            Err(error) => {
                log::warn!(
                    "读取 {app_type_str} 接管状态失败，跳过代理重启后的 Live 重投影: {error}"
                );
                return Ok(false);
            }
        };
        if !current_config.enabled {
            return Ok(false);
        }

        self.takeover_live_config_best_effort(app_type).await?;
        Ok(true)
    }

    async fn restore_live_config_for_app_inner(&self, app_type: &AppType) -> Result<(), String> {
        match app_type {
            AppType::Claude => {
                if let Ok(Some(backup)) = self.db.get_live_backup("claude").await {
                    let config: Value = serde_json::from_str(&backup.original_config)
                        .map_err(|e| format!("解析 Claude 备份失败: {e}"))?;
                    self.write_claude_live(&config)?;
                    log::info!("Claude Live 配置已恢复");
                }
            }
            AppType::Codex => {
                if let Ok(Some(backup)) = self.db.get_live_backup("codex").await {
                    let config: Value = serde_json::from_str(&backup.original_config)
                        .map_err(|e| format!("解析 Codex 备份失败: {e}"))?;
                    self.write_codex_restore_backup(&config)?;
                    log::info!("Codex Live 配置已恢复");
                }
            }
            AppType::Gemini => {
                if let Ok(Some(backup)) = self.db.get_live_backup("gemini").await {
                    let config: Value = serde_json::from_str(&backup.original_config)
                        .map_err(|e| format!("解析 Gemini 备份失败: {e}"))?;
                    self.write_gemini_live(&config)?;
                    log::info!("Gemini Live 配置已恢复");
                }
            }
            AppType::GrokBuild => {
                if let Ok(Some(backup)) = self.db.get_live_backup("grokbuild").await {
                    let config: Value = serde_json::from_str(&backup.original_config)
                        .map_err(|e| format!("解析 Grok Build 备份失败: {e}"))?;
                    self.write_grok_live(&config)?;
                    log::info!("Grok Build Live 配置已恢复");
                }
            }
            _ => {}
        }

        Ok(())
    }

    /// 恢复原始 Live 配置
    async fn restore_live_configs(&self) -> Result<(), String> {
        self.doubaowork.disable().await;
        let mut errors = Vec::new();
        {
            let _guard = self.switch_locks.lock_for_app("claude-desktop").await;
            if let Err(error) = crate::claude_desktop_config::suspend_routing(&self.db) {
                errors.push(error.to_string());
            }
        }
        {
            let _guard = self.lock_trae_audit().await;
            let pending = self
                .db
                .get_bool_flag(super::trae_bridge::selection::ROUTE_PENDING_KEY)
                .unwrap_or(true)
                || super::trae_bridge::selection::has_managed_responses(
                    &self.db,
                    super::trae_bridge::shared::Edition::China,
                )
                .unwrap_or(true);
            match tokio::task::spawn_blocking(move || {
                if pending {
                    super::trae_bridge::suspend_inspection()
                } else {
                    super::trae_bridge::disable()
                }
            })
            .await
            {
                Ok(Ok(())) => {}
                Ok(Err(error)) => errors.push(format!("TRAE bridge recovery: {error}")),
                Err(error) => errors.push(format!("TRAE bridge recovery: {error}")),
            }
        }

        {
            let _guard = self.switch_locks.lock_for_app("qoder").await;
            if let Err(error) = self.qoder.restore().await {
                errors.push(error);
            }
        }

        for app_type in [
            AppType::Claude,
            AppType::Codex,
            AppType::Gemini,
            AppType::GrokBuild,
        ] {
            if self.agent_connections.owns(app_type.as_str()) {
                continue;
            }
            if app_type == AppType::Codex && self.agent_connections.codex_intent()?.is_some() {
                continue;
            }
            if let Err(e) = self
                .restore_live_config_for_app_with_fallback(&app_type)
                .await
            {
                errors.push(e);
            }
        }

        {
            let _guard = self.switch_locks.lock_for_app("workbuddy").await;
            if !self.agent_connections.owns("workbuddy") {
                if let Err(error) = self.restore_workbuddy_live_inner().await {
                    errors.push(error);
                }
            }
        }

        for app in super::agent_clients::APPS {
            let _guard = self.switch_locks.lock_for_app(app).await;
            if let Err(error) = super::agent_clients::restore(&self.db, app).await {
                errors.push(error.to_string());
            }
        }

        if errors.is_empty() {
            Ok(())
        } else {
            Err(errors.join("；"))
        }
    }

    async fn restore_live_config_for_app_with_fallback(
        &self,
        app_type: &AppType,
    ) -> Result<(), String> {
        let _guard = self.switch_locks.lock_for_app(app_type.as_str()).await;
        self.restore_live_config_for_app_with_fallback_inner(app_type)
            .await
    }

    pub(crate) async fn restore_live_config_for_app_with_fallback_inner(
        &self,
        app_type: &AppType,
    ) -> Result<(), String> {
        let app_type_str = app_type.as_str();

        // Shared client placeholders alone cannot establish ownership after storage isolation.
        if self
            .db
            .is_native_storage()
            .map_err(|_| "Cannot inspect VaryAI storage identity".to_string())?
            && self
                .db
                .get_live_backup(app_type_str)
                .await
                .map_err(|_| "Cannot inspect client recovery state".to_string())?
                .is_none()
            && !self
                .db
                .get_proxy_config_for_app(app_type_str)
                .await
                .map_err(|_| "Cannot inspect client routing state".to_string())?
                .enabled
        {
            return Ok(());
        }

        // 1) 优先从 Live 备份恢复（这是"原始 Live"的唯一可靠来源）
        let backup = self
            .db
            .get_live_backup(app_type_str)
            .await
            .map_err(|e| format!("获取 {app_type_str} Live 备份失败: {e}"))?;
        if let Some(backup) = backup {
            let config: Value = serde_json::from_str(&backup.original_config)
                .map_err(|e| format!("解析 {app_type_str} 备份失败: {e}"))?;

            // 备份若是代理占位符（异常历史：上次 stop 失败导致 Live 留在了代理状态，
            // 下次接管时又被错误地备份成"原始 Live"），不能直接用 — 否则 stop 后
            // Live 永远卡在 127.0.0.1:15721。落到下面的 SSOT 兜底重建。
            if Self::live_has_proxy_placeholder_for_app(app_type, &config) {
                log::warn!(
                    "{app_type_str} 备份本身已是代理占位符（异常历史状态），跳过备份，改走 SSOT 重建 Live"
                );
            } else {
                self.write_live_config_for_app(app_type, &config)?;
                log::info!("{app_type_str} Live 配置已从备份恢复");
                return Ok(());
            }
        }

        // 2) 兜底：备份缺失，但 Live 仍包含接管占位符（异常退出/历史 bug 场景）
        if !self.detect_takeover_in_live_config_for_app(app_type) {
            return Ok(());
        }

        // 2.1) 优先从 SSOT（当前供应商）重建 Live（比"清理字段"更可用）
        match self.restore_live_from_ssot_for_app(app_type) {
            Ok(true) => {
                log::info!("{app_type_str} Live 配置已从 SSOT 恢复（无备份兜底）");
                return Ok(());
            }
            Ok(false) => {
                log::warn!(
                    "{app_type_str} Live 备份缺失，且无法从 SSOT 恢复，将尝试清理接管占位符"
                );
            }
            Err(e) => {
                log::error!(
                    "{app_type_str} Live 备份缺失，SSOT 恢复失败，将尝试清理接管占位符: {e}"
                );
            }
        }

        // 2.2) 最后兜底：尽力清理占位符与本地代理地址，避免长期卡在代理占位符状态
        self.cleanup_takeover_placeholders_in_live_for_app(app_type)?;
        log::info!("{app_type_str} Live 接管占位符已清理（无备份兜底）");
        Ok(())
    }

    fn write_live_config_for_app(&self, app_type: &AppType, config: &Value) -> Result<(), String> {
        match app_type {
            AppType::Claude => self.write_claude_live(config),
            AppType::Codex => self.write_codex_restore_backup(config),
            AppType::Gemini => self.write_gemini_live(config),
            AppType::GrokBuild => self.write_grok_live(config),
            _ => Err("该应用不支持代理功能".to_string()),
        }
    }

    pub fn detect_takeover_in_live_config_for_app(&self, app_type: &AppType) -> bool {
        match app_type {
            AppType::Claude => match self.read_claude_live() {
                Ok(config) => Self::is_claude_live_taken_over(&config),
                Err(_) => false,
            },
            AppType::Codex => match self.read_codex_live() {
                Ok(config) => Self::is_codex_live_taken_over(&config),
                Err(_) => false,
            },
            AppType::Gemini => match self.read_gemini_live() {
                Ok(config) => Self::is_gemini_live_taken_over(&config),
                Err(_) => false,
            },
            AppType::GrokBuild => match self.read_grok_live() {
                Ok(config) => Self::is_grok_live_taken_over(&config),
                Err(_) => false,
            },
            _ => false,
        }
    }

    /// 当 Live 备份缺失时，尝试用 SSOT（当前供应商）写回 Live，以解除占位符接管。
    ///
    /// 返回值：
    /// - Ok(true)：已成功写回
    /// - Ok(false)：缺少当前供应商/供应商不存在/供应商本身含占位符，无法写回
    fn restore_live_from_ssot_for_app(&self, app_type: &AppType) -> Result<bool, String> {
        let current_id = crate::settings::get_effective_current_provider(&self.db, app_type)
            .map_err(|e| format!("获取 {app_type:?} 当前供应商失败: {e}"))?;

        let Some(current_id) = current_id else {
            return Ok(false);
        };

        let providers = self
            .db
            .get_all_providers(app_type.as_str())
            .map_err(|e| format!("读取 {app_type:?} 供应商列表失败: {e}"))?;

        let Some(provider) = providers.get(&current_id) else {
            return Ok(false);
        };

        // 供应商配置本身含接管占位符时不可写回（历史异常：接管期间 Live 被
        // 误导入成了供应商）。写回只会把占位符固化进 Live；返回 Ok(false)
        // 让调用方落到"清理占位符"兜底。
        if Self::live_has_proxy_placeholder_for_app(app_type, &provider.settings_config) {
            log::warn!(
                "{app_type:?} 当前供应商配置含代理接管占位符（疑似接管期间被导入的残留），跳过 SSOT 写回，改走占位符清理"
            );
            return Ok(false);
        }

        write_live_with_common_config_for_codex_oauth_manager(
            self.db.as_ref(),
            app_type,
            provider,
            &self.codex_oauth_manager,
        )
        .map_err(|e| format!("写入 {app_type:?} Live 配置失败: {e}"))?;

        Ok(true)
    }

    fn cleanup_takeover_placeholders_in_live_for_app(
        &self,
        app_type: &AppType,
    ) -> Result<(), String> {
        match app_type {
            AppType::Claude => self.cleanup_claude_takeover_placeholders_in_live(),
            AppType::Codex => self.cleanup_codex_takeover_placeholders_in_live(),
            AppType::Gemini => self.cleanup_gemini_takeover_placeholders_in_live(),
            AppType::GrokBuild => self.cleanup_grok_takeover_placeholders_in_live(),
            _ => Ok(()),
        }
    }

    fn is_local_proxy_url(url: &str) -> bool {
        let url = url.trim();
        if !url.starts_with("http://") {
            return false;
        }
        let rest = &url["http://".len()..];
        rest.starts_with("127.0.0.1")
            || rest.starts_with("localhost")
            || rest.starts_with("0.0.0.0")
            || rest.starts_with("[::1]")
            || rest.starts_with("[::]")
            || rest.starts_with("::1")
            || rest.starts_with("::")
    }

    fn proxy_urls_match(actual: &str, expected: &str) -> bool {
        actual.trim().trim_end_matches('/') == expected.trim().trim_end_matches('/')
    }

    fn codex_config_has_base_url_matching(
        config_text: &str,
        predicate: impl Fn(&str) -> bool,
    ) -> bool {
        let Ok(doc) = toml::from_str::<toml::Value>(config_text) else {
            return false;
        };

        let active_provider = doc
            .get("model_provider")
            .and_then(|value| value.as_str())
            .map(str::trim)
            .filter(|id| !id.is_empty());

        if let Some(provider_id) = active_provider {
            if doc
                .get("model_providers")
                .and_then(|value| value.get(provider_id))
                .and_then(|value| value.get("base_url"))
                .and_then(|value| value.as_str())
                .is_some_and(&predicate)
            {
                return true;
            }
        }

        doc.get("base_url")
            .and_then(|value| value.as_str())
            .is_some_and(predicate)
    }

    async fn live_takeover_matches_current_proxy(
        &self,
        app_type: &AppType,
    ) -> Result<bool, String> {
        let (proxy_url, proxy_codex_base_url) = self.build_proxy_urls().await?;
        let proxy_grok_base_url = format!("{}/grokbuild/v1", proxy_url.trim_end_matches('/'));

        match app_type {
            AppType::Claude => {
                let config = self.read_claude_live()?;
                let base_url_matches = config
                    .get("env")
                    .and_then(|value| value.get("ANTHROPIC_BASE_URL"))
                    .and_then(|value| value.as_str())
                    .is_some_and(|url| Self::proxy_urls_match(url, &proxy_url));
                Ok(Self::is_claude_live_taken_over(&config) && base_url_matches)
            }
            AppType::Codex => {
                let config = self.read_codex_live()?;
                let base_url_matches = config
                    .get("config")
                    .and_then(|value| value.as_str())
                    .is_some_and(|config_text| {
                        Self::codex_config_has_base_url_matching(config_text, |url| {
                            Self::proxy_urls_match(url, &proxy_codex_base_url)
                        })
                    });
                Ok(Self::is_codex_live_taken_over(&config) && base_url_matches)
            }
            AppType::Gemini => {
                let config = self.read_gemini_live()?;
                let base_url_matches = config
                    .get("env")
                    .and_then(|value| value.get("GOOGLE_GEMINI_BASE_URL"))
                    .and_then(|value| value.as_str())
                    .is_some_and(|url| Self::proxy_urls_match(url, &proxy_url));
                Ok(Self::is_gemini_live_taken_over(&config) && base_url_matches)
            }
            AppType::GrokBuild => {
                let config = self.read_grok_live()?;
                let base_url_matches =
                    config
                        .get("config")
                        .and_then(Value::as_str)
                        .is_some_and(|config_toml| {
                            crate::grok_config::base_url_matches(config_toml, |url| {
                                Self::proxy_urls_match(url, &proxy_grok_base_url)
                            })
                        });
                Ok(Self::is_grok_live_taken_over(&config) && base_url_matches)
            }
            _ => Ok(false),
        }
    }

    fn cleanup_claude_takeover_placeholders_in_live(&self) -> Result<(), String> {
        let mut config = self.read_claude_live()?;

        let Some(env) = config.get_mut("env").and_then(|v| v.as_object_mut()) else {
            return Ok(());
        };

        for key in [
            "ANTHROPIC_AUTH_TOKEN",
            "ANTHROPIC_API_KEY",
            "OPENROUTER_API_KEY",
            "OPENAI_API_KEY",
        ] {
            if env.get(key).and_then(|v| v.as_str()) == Some(PROXY_TOKEN_PLACEHOLDER) {
                env.remove(key);
            }
        }

        if env
            .get("ANTHROPIC_BASE_URL")
            .and_then(|v| v.as_str())
            .map(Self::is_local_proxy_url)
            .unwrap_or(false)
        {
            env.remove("ANTHROPIC_BASE_URL");
        }

        self.write_claude_live(&config)?;
        Ok(())
    }

    fn cleanup_codex_takeover_placeholders_in_live(&self) -> Result<(), String> {
        let mut config = self.read_codex_live()?;

        if let Some(auth) = config.get_mut("auth").and_then(|v| v.as_object_mut()) {
            if auth.get("OPENAI_API_KEY").and_then(|v| v.as_str()) == Some(PROXY_TOKEN_PLACEHOLDER)
            {
                auth.remove("OPENAI_API_KEY");
            }
        }

        if let Some(cfg_str) = config.get("config").and_then(|v| v.as_str()) {
            let updated = Self::remove_local_toml_base_url(cfg_str);
            let updated =
                crate::codex_config::remove_codex_experimental_bearer_token_if(&updated, |token| {
                    token == PROXY_TOKEN_PLACEHOLDER
                })
                .map_err(|e| format!("清理 Codex 接管占位符失败: {e}"))?;
            let updated = crate::codex_config::remove_codex_official_proxy_route(&updated)
                .map_err(|e| format!("清理 Codex 官方接管路由失败: {e}"))?;
            config["config"] = json!(updated);
        }

        self.write_codex_live(&config)?;
        Ok(())
    }

    /// Remove local proxy base_url from TOML（委托给 codex_config 共享实现）
    fn remove_local_toml_base_url(toml_str: &str) -> String {
        crate::codex_config::remove_codex_toml_base_url_if(toml_str, Self::is_local_proxy_url)
    }

    fn cleanup_gemini_takeover_placeholders_in_live(&self) -> Result<(), String> {
        let mut config = self.read_gemini_live()?;

        let Some(env) = config.get_mut("env").and_then(|v| v.as_object_mut()) else {
            return Ok(());
        };

        if env.get("GEMINI_API_KEY").and_then(|v| v.as_str()) == Some(PROXY_TOKEN_PLACEHOLDER) {
            env.remove("GEMINI_API_KEY");
        }

        if env
            .get("GOOGLE_GEMINI_BASE_URL")
            .and_then(|v| v.as_str())
            .map(Self::is_local_proxy_url)
            .unwrap_or(false)
        {
            env.remove("GOOGLE_GEMINI_BASE_URL");
        }

        self.write_gemini_live(&config)?;
        Ok(())
    }

    fn cleanup_grok_takeover_placeholders_in_live(&self) -> Result<(), String> {
        let config = self.read_grok_live()?;
        let Some(config_toml) = config.get("config").and_then(Value::as_str) else {
            return Ok(());
        };
        if !crate::grok_config::has_proxy_placeholder(config_toml, PROXY_TOKEN_PLACEHOLDER) {
            return Ok(());
        }

        // A valid provider snapshot should normally restore before this fallback.
        // Clearing the token prevents a stale local route from looking usable.
        let updated = crate::grok_config::update_api_key(config_toml, "")
            .map_err(|e| format!("清理 Grok Build 接管占位符失败: {e}"))?;
        crate::config::write_text_file(&crate::grok_config::get_grok_config_path(), &updated)
            .map_err(|e| format!("写入 Grok Build 配置失败: {e}"))
    }

    /// 检查是否处于 Live 接管模式
    pub async fn is_takeover_active(&self) -> Result<bool, String> {
        let status = self.get_takeover_status().await?;
        Ok(status.has_active_routes())
    }

    /// 从异常退出中恢复（启动时调用）
    ///
    /// 检测到 Live 备份残留时调用此方法。
    /// 会恢复 Live 配置、清除接管标志、删除备份。
    pub async fn recover_from_crash(&self) -> Result<(), String> {
        // 1. 恢复 Live 配置
        self.restore_live_configs().await?;

        // 2. 清除接管标志
        self.db
            .set_live_takeover_active(false)
            .await
            .map_err(|e| format!("清除接管状态失败: {e}"))?;

        // 3. 删除备份
        self.db
            .delete_all_live_backups()
            .await
            .map_err(|e| format!("删除备份失败: {e}"))?;

        log::info!("已从异常退出中恢复 Live 配置");
        Ok(())
    }

    /// 检测 Live 配置是否处于"被接管"的残留状态
    ///
    /// 用于兜底处理：当数据库备份缺失但 Live 文件已经写成代理占位符时，
    /// 启动流程可以据此触发恢复逻辑。
    pub fn detect_takeover_in_live_configs(&self) -> bool {
        if let Ok(config) = self.read_claude_live() {
            if Self::is_claude_live_taken_over(&config) {
                return true;
            }
        }

        if let Ok(config) = self.read_codex_live() {
            if Self::is_codex_live_taken_over(&config) {
                return true;
            }
        }

        if let Ok(config) = self.read_gemini_live() {
            if Self::is_gemini_live_taken_over(&config) {
                return true;
            }
        }

        if let Ok(config) = self.read_grok_live() {
            if Self::is_grok_live_taken_over(&config) {
                return true;
            }
        }

        false
    }

    fn is_claude_live_taken_over(config: &Value) -> bool {
        let env = match config.get("env").and_then(|v| v.as_object()) {
            Some(env) => env,
            None => return false,
        };

        for key in [
            "ANTHROPIC_AUTH_TOKEN",
            "ANTHROPIC_API_KEY",
            "OPENROUTER_API_KEY",
            "OPENAI_API_KEY",
        ] {
            if env.get(key).and_then(|v| v.as_str()) == Some(PROXY_TOKEN_PLACEHOLDER) {
                return true;
            }
        }

        false
    }

    fn codex_live_has_proxy_placeholder(config: &Value) -> bool {
        if config
            .get("auth")
            .and_then(|v| v.as_object())
            .and_then(|auth| auth.get("OPENAI_API_KEY"))
            .and_then(|v| v.as_str())
            == Some(PROXY_TOKEN_PLACEHOLDER)
        {
            return true;
        }

        config
            .get("config")
            .and_then(|v| v.as_str())
            .and_then(crate::codex_config::extract_codex_experimental_bearer_token)
            .as_deref()
            == Some(PROXY_TOKEN_PLACEHOLDER)
    }

    fn is_codex_live_taken_over(config: &Value) -> bool {
        Self::codex_live_has_proxy_placeholder(config)
            || config
                .get("config")
                .and_then(|v| v.as_str())
                .is_some_and(crate::codex_config::codex_config_has_official_proxy_route)
    }

    fn is_gemini_live_taken_over(config: &Value) -> bool {
        let env = match config.get("env").and_then(|v| v.as_object()) {
            Some(env) => env,
            None => return false,
        };
        env.get("GEMINI_API_KEY").and_then(|v| v.as_str()) == Some(PROXY_TOKEN_PLACEHOLDER)
    }

    fn is_grok_live_taken_over(config: &Value) -> bool {
        config
            .get("config")
            .and_then(Value::as_str)
            .is_some_and(|config_toml| {
                crate::grok_config::has_proxy_placeholder(config_toml, PROXY_TOKEN_PLACEHOLDER)
            })
    }

    /// 判断给定的 Live/备份配置是否已被代理接管（包含占位符）
    ///
    /// 用途：检测"备份里存的其实是代理配置"这种异常历史状态。
    /// 如果发现，备份不可信，备份路径不能写入（否则会把代理配置固化进备份槽），
    /// 恢复路径不能读取（否则会把代理占位符原样写回 Live，永久卡在代理地址）。
    /// 两种情况下都应该走 SSOT 兜底重建 Live。
    fn live_has_proxy_placeholder_for_app(app_type: &AppType, config: &Value) -> bool {
        match app_type {
            AppType::Claude => Self::is_claude_live_taken_over(config),
            AppType::Codex => Self::is_codex_live_taken_over(config),
            AppType::Gemini => Self::is_gemini_live_taken_over(config),
            AppType::GrokBuild => Self::is_grok_live_taken_over(config),
            _ => false,
        }
    }

    /// 从供应商配置更新 Live 备份（用于代理模式下的热切换）
    ///
    /// 与 backup_live_configs() 不同，此方法从供应商的 settings_config 生成备份，
    /// 而不是从 Live 文件读取（因为 Live 文件已被代理接管）。
    pub async fn update_live_backup_from_provider(
        &self,
        app_type: &str,
        provider: &Provider,
    ) -> Result<(), String> {
        let _guard = self.switch_locks.lock_for_app(app_type).await;
        self.update_live_backup_from_provider_inner(app_type, provider, None)
            .await
    }

    /// 仅供已持有 per-app 切换锁的调用方使用。
    pub(crate) async fn update_live_backup_from_provider_inner(
        &self,
        app_type: &str,
        provider: &Provider,
        clear_codex_auth_for_account: Option<&str>,
    ) -> Result<(), String> {
        let app_type_enum =
            AppType::from_str(app_type).map_err(|_| format!("未知的应用类型: {app_type}"))?;
        let mut effective_settings = if matches!(app_type_enum, AppType::Codex) {
            build_effective_provider_for_live_with_codex_oauth_manager(
                self.db.as_ref(),
                &app_type_enum,
                provider,
                &self.codex_oauth_manager,
            )
            .map_err(|e| format!("构建 {app_type} 有效配置失败: {e}"))?
            .settings_config
        } else {
            build_effective_settings_with_common_config(self.db.as_ref(), &app_type_enum, provider)
                .map_err(|e| format!("构建 {app_type} 有效配置失败: {e}"))?
        };

        if matches!(app_type_enum, AppType::Codex) {
            let is_codex_official = crate::proxy::providers::is_codex_official_provider(provider);
            let existing_backup_value = self
                .db
                .get_live_backup(app_type)
                .await
                .map_err(|e| format!("读取 {app_type} 现有备份失败: {e}"))?
                .map(|backup| {
                    serde_json::from_str::<Value>(&backup.original_config)
                        .map_err(|e| format!("解析 {app_type} 现有备份失败: {e}"))
                })
                .transpose()?;
            // A stale takeover marker can survive without its DB backup (for
            // example after a partial cleanup). In that abnormal state the live
            // auth file is still the only copy of the user's login, so use it as
            // the preservation source instead of replacing it with the empty
            // official seed snapshot.
            let existing_backup_value =
                existing_backup_value.or_else(|| self.read_codex_live().ok());

            if let Some(existing_value) = existing_backup_value.as_ref() {
                Self::preserve_toml_mcp_servers_from_existing_config(
                    &mut effective_settings,
                    existing_value,
                )?;
                if let Some(account_id) = clear_codex_auth_for_account {
                    Self::clear_codex_auth_in_backup(
                        &mut effective_settings,
                        existing_value,
                        account_id,
                    )?;
                } else if provider
                    .meta
                    .as_ref()
                    .and_then(|meta| meta.managed_account_id_for("codex_oauth"))
                    .is_none()
                {
                    Self::preserve_codex_auth_in_backup(
                        &mut effective_settings,
                        existing_value,
                        is_codex_official,
                    )?;
                }
            }

            // 统一会话开关：备份是接管释放时恢复 live 的来源，官方配置的
            // 共享 custom 路由注入必须落在备份里，否则恢复后开关失效。
            crate::codex_config::apply_codex_unified_session_bucket_to_settings(
                if is_codex_official {
                    Some("official")
                } else {
                    provider.category.as_deref()
                },
                &mut effective_settings,
            )
            .map_err(|e| format!("注入统一会话路由失败: {e}"))?;

            if is_codex_official {
                // auth.json keeps rotating independently while takeover is
                // active. Persisting it in the DB backup would later roll a
                // valid R1 generation back to the frozen R0 generation.
                if let Some(root) = effective_settings.as_object_mut() {
                    root.remove("auth");
                }
            }
        }

        if matches!(app_type_enum, AppType::GrokBuild) {
            let existing_value = self
                .db
                .get_live_backup(app_type)
                .await
                .map_err(|e| format!("读取 {app_type} 现有备份失败: {e}"))?
                .map(|backup| {
                    serde_json::from_str::<Value>(&backup.original_config)
                        .map_err(|e| format!("解析 {app_type} 现有备份失败: {e}"))
                })
                .transpose()?
                .or_else(|| self.read_grok_live().ok());
            if let Some(existing_value) = existing_value.as_ref() {
                Self::preserve_toml_mcp_servers_from_existing_config(
                    &mut effective_settings,
                    existing_value,
                )?;
            }
        }

        let backup_json = match app_type_enum {
            AppType::Claude => serde_json::to_string(&effective_settings)
                .map_err(|e| format!("序列化 Claude 配置失败: {e}"))?,
            AppType::Codex => serde_json::to_string(&effective_settings)
                .map_err(|e| format!("序列化 Codex 配置失败: {e}"))?,
            AppType::GrokBuild => serde_json::to_string(&effective_settings)
                .map_err(|e| format!("序列化 Grok Build 配置失败: {e}"))?,
            AppType::Gemini => {
                // Gemini takeover 仅修改 .env；settings.json（含 mcpServers）保持原样。
                let env_backup = if let Some(env) = effective_settings.get("env") {
                    json!({ "env": env })
                } else {
                    json!({ "env": {} })
                };
                serde_json::to_string(&env_backup)
                    .map_err(|e| format!("序列化 Gemini 配置失败: {e}"))?
            }
            _ => return Err(format!("未知的应用类型: {app_type}")),
        };

        self.db
            .save_live_backup(app_type, &backup_json)
            .await
            .map_err(|e| format!("更新 {app_type} 备份失败: {e}"))?;

        log::info!("已更新 {app_type} Live 备份（热切换）");
        Ok(())
    }

    pub async fn hot_switch_provider(
        &self,
        app_type: &str,
        provider_id: &str,
    ) -> Result<HotSwitchOutcome, String> {
        let _guard = self.switch_locks.lock_for_app(app_type).await;
        self.hot_switch_provider_inner(app_type, provider_id).await
    }

    pub(crate) async fn hot_switch_provider_inner(
        &self,
        app_type: &str,
        provider_id: &str,
    ) -> Result<HotSwitchOutcome, String> {
        if app_type == "codex" && self.intent_client.active_or_pending() {
            return Err("Exit Codex routing-group takeover before switching providers".into());
        }
        let app_type_enum =
            AppType::from_str(app_type).map_err(|_| format!("无效的应用类型: {app_type}"))?;
        let provider = self
            .db
            .get_provider_by_id(provider_id, app_type)
            .map_err(|e| format!("读取供应商失败: {e}"))?
            .ok_or_else(|| format!("供应商不存在: {provider_id}"))?;

        // Defense-in-depth: only Codex official providers support native OpenAI
        // auth passthrough during takeover.
        if provider.category.as_deref() == Some("official")
            && !crate::services::provider::official_provider_supports_proxy_takeover(
                &app_type_enum,
                &provider,
            )
        {
            return Err(
                "代理接管模式下不能切换到官方供应商 (Cannot switch to official provider during proxy takeover)"
                    .to_string(),
            );
        }

        let previous_provider_id =
            crate::settings::get_effective_current_provider(&self.db, &app_type_enum)
                .map_err(|e| format!("读取当前供应商失败: {e}"))?;
        let previous_provider = previous_provider_id
            .as_deref()
            .map(|id| {
                self.db
                    .get_provider_by_id(id, app_type_enum.as_str())
                    .map_err(|error| format!("读取原供应商失败: {error}"))
            })
            .transpose()?
            .flatten();
        let previous_managed_codex_account_id = previous_provider
            .as_ref()
            .and_then(|provider| provider.meta.as_ref())
            .and_then(|meta| meta.managed_account_id_for("codex_oauth"))
            .map(|account_id| account_id.trim().to_string())
            .filter(|account_id| !account_id.is_empty());
        let target_managed_codex_account_id = provider
            .meta
            .as_ref()
            .and_then(|meta| meta.managed_account_id_for("codex_oauth"))
            .map(|account_id| account_id.trim().to_string())
            .filter(|account_id| !account_id.is_empty());
        let outgoing_managed_codex_account_id = previous_managed_codex_account_id
            .as_ref()
            .filter(|account_id| target_managed_codex_account_id.as_ref() != Some(*account_id))
            .cloned();
        let previous_local_provider_id = crate::settings::get_current_provider(&app_type_enum);
        let logical_target_changed = previous_provider_id.as_deref() != Some(provider_id);

        let has_backup = self
            .db
            .get_live_backup(app_type_enum.as_str())
            .await
            .map_err(|e| format!("读取 {app_type} 备份失败: {e}"))?
            .is_some();
        let live_taken_over = self.detect_takeover_in_live_config_for_app(&app_type_enum);
        let should_sync_backup = has_backup || live_taken_over;
        let outgoing_live_refresh_token =
            if should_sync_backup && matches!(app_type_enum, AppType::Codex) {
                match outgoing_managed_codex_account_id.as_deref() {
                    Some(account_id) => self
                        .codex_oauth_manager
                        .prepare_live_auth_for_account_switch_away(account_id)
                        .await
                        .map_err(|error| error.to_string())?,
                    None => None,
                }
            } else {
                None
            };

        // All fallible backup/live writes must finish before committing the logical
        // current provider. Otherwise a failed hot switch leaves the UI pointing at
        // the new provider while the proxy still serves the old one (and the next
        // query may fall back to the first provider).
        let previous_backup = if should_sync_backup {
            self.db
                .get_live_backup(app_type_enum.as_str())
                .await
                .map_err(|e| format!("读取 {app_type} 原备份失败: {e}"))?
        } else {
            None
        };
        let previous_codex_live_state =
            if should_sync_backup && matches!(app_type_enum, AppType::Codex) {
                Some(
                    crate::codex_config::CodexLiveStateSnapshot::capture()
                        .map_err(|error| format!("捕获 Codex 热切换前状态失败: {error}"))?,
                )
            } else {
                None
            };

        let prepare_result: Result<(), String> = async {
            if should_sync_backup {
                self.update_live_backup_from_provider_inner(
                    app_type,
                    &provider,
                    outgoing_managed_codex_account_id.as_deref(),
                )
                .await?;

                if matches!(app_type_enum, AppType::Claude) {
                    self.sync_claude_live_from_provider_while_proxy_active(&provider)
                        .await?;
                } else if live_taken_over && matches!(app_type_enum, AppType::Codex) {
                    self.sync_codex_live_from_provider_while_proxy_active_guarded(
                        &provider,
                        outgoing_managed_codex_account_id.as_deref(),
                        outgoing_live_refresh_token.as_deref(),
                    )
                    .await?;
                } else if live_taken_over && matches!(app_type_enum, AppType::GrokBuild) {
                    self.sync_grok_live_from_provider_while_proxy_active(&provider)
                        .await?;
                } else if live_taken_over && matches!(app_type_enum, AppType::Gemini) {
                    self.sync_gemini_live_from_provider_while_proxy_active(&provider)
                        .await?;
                }
            }

            if has_backup && !live_taken_over && matches!(app_type_enum, AppType::Codex) {
                let effective_provider =
                    build_effective_provider_for_live_with_codex_oauth_manager(
                        self.db.as_ref(),
                        &AppType::Codex,
                        &provider,
                        &self.codex_oauth_manager,
                    )
                    .map_err(|e| format!("构建 Codex 有效配置失败: {e}"))?;
                let effective_settings = &effective_provider.settings_config;
                let auth = effective_settings
                    .get("auth")
                    .ok_or_else(|| "Codex 供应商缺少 auth 配置".to_string())?;
                let config_str = effective_settings.get("config").and_then(|v| v.as_str());
                let profile = crate::proxy::providers::resolve_codex_catalog_tool_profile(
                    &effective_provider,
                );

                if let (Some(account_id), Some(expected_refresh_token)) = (
                    outgoing_managed_codex_account_id.as_deref(),
                    outgoing_live_refresh_token.as_deref(),
                ) {
                    crate::codex_config::ensure_codex_live_auth_unchanged_for_managed_account(
                        account_id,
                        expected_refresh_token,
                    )
                    .map_err(|error| error.to_string())?;
                }

                crate::codex_config::write_codex_provider_live_with_catalog(
                    effective_settings,
                    effective_provider.category.as_deref(),
                    auth,
                    config_str,
                    profile,
                )
                .map_err(|e| format!("写入 Codex 配置失败: {e}"))?;
                if let Some(account_id) = target_managed_codex_account_id.as_deref() {
                    crate::codex_config::record_codex_managed_oauth_live_auth(auth, account_id)
                        .map_err(|error| format!("记录 Codex 托管认证标记失败: {error}"))?;
                }
            }

            if should_sync_backup && matches!(app_type_enum, AppType::Codex) {
                if let Some(account_id) = outgoing_managed_codex_account_id.as_deref() {
                    if let Some(expected_refresh_token) = outgoing_live_refresh_token.as_deref() {
                        crate::codex_config::clear_codex_live_auth_for_managed_account_if_unchanged(
                            account_id,
                            Some(expected_refresh_token),
                        )
                        .map_err(|error| error.to_string())?;
                    } else {
                        crate::codex_config::clear_codex_live_auth_for_managed_account(account_id)
                            .map_err(|error| error.to_string())?;
                    }
                }
            }

            Ok(())
        }
        .await;

        if let Err(error) = prepare_result {
            self.rollback_hot_switch_preparation(
                &app_type_enum,
                previous_backup.as_ref(),
                previous_provider_id.as_deref(),
                should_sync_backup,
                live_taken_over,
                previous_codex_live_state.as_ref(),
            )
            .await;
            return Err(error);
        }

        if let Err(error) = crate::settings::set_current_provider(&app_type_enum, Some(provider_id))
        {
            self.rollback_hot_switch_preparation(
                &app_type_enum,
                previous_backup.as_ref(),
                previous_provider_id.as_deref(),
                should_sync_backup,
                live_taken_over,
                previous_codex_live_state.as_ref(),
            )
            .await;
            return Err(format!("更新本地当前供应商失败: {error}"));
        }
        if let Err(error) = self
            .db
            .set_current_provider(app_type_enum.as_str(), provider_id)
        {
            if let Err(rollback_error) = crate::settings::set_current_provider(
                &app_type_enum,
                previous_local_provider_id.as_deref(),
            ) {
                log::error!("数据库切换失败后恢复本地当前供应商失败: {rollback_error}");
            }
            self.rollback_hot_switch_preparation(
                &app_type_enum,
                previous_backup.as_ref(),
                previous_provider_id.as_deref(),
                should_sync_backup,
                live_taken_over,
                previous_codex_live_state.as_ref(),
            )
            .await;
            return Err(format!("更新当前供应商失败: {error}"));
        }

        if let Some(server) = self.server.read().await.as_ref() {
            server
                .set_active_target(app_type_enum.as_str(), &provider.id, &provider.name)
                .await;
        }

        Ok(HotSwitchOutcome {
            logical_target_changed,
        })
    }

    #[cfg(test)]
    async fn lock_switch_for_test(&self, app_type: &str) -> tokio::sync::OwnedMutexGuard<()> {
        self.switch_locks.lock_for_app(app_type).await
    }

    fn preserve_toml_mcp_servers_from_existing_config(
        target_settings: &mut Value,
        existing_config: &Value,
    ) -> Result<(), String> {
        let target_obj = target_settings
            .as_object_mut()
            .ok_or_else(|| "TOML 应用备份必须是 JSON 对象".to_string())?;

        let target_config = target_obj
            .get("config")
            .and_then(|v| v.as_str())
            .unwrap_or("");
        let mut target_doc = if target_config.trim().is_empty() {
            toml_edit::DocumentMut::new()
        } else {
            target_config
                .parse::<toml_edit::DocumentMut>()
                .map_err(|e| format!("解析新的 config.toml 失败: {e}"))?
        };

        let existing_config = existing_config
            .get("config")
            .and_then(|v| v.as_str())
            .unwrap_or("");
        if existing_config.trim().is_empty() {
            target_obj.insert("config".to_string(), json!(target_doc.to_string()));
            return Ok(());
        }

        let existing_doc = existing_config
            .parse::<toml_edit::DocumentMut>()
            .map_err(|e| format!("解析现有 config.toml 备份失败: {e}"))?;

        if let Some(existing_mcp_servers) = existing_doc.get("mcp_servers") {
            match target_doc.get_mut("mcp_servers") {
                Some(target_mcp_servers) => {
                    if let (Some(target_table), Some(existing_table)) = (
                        target_mcp_servers.as_table_like_mut(),
                        existing_mcp_servers.as_table_like(),
                    ) {
                        for (server_id, server_item) in existing_table.iter() {
                            if target_table.get(server_id).is_none() {
                                target_table.insert(server_id, server_item.clone());
                            }
                        }
                    } else {
                        log::warn!(
                            "config.toml contains a non-table mcp_servers section; skipping MCP merge"
                        );
                    }
                }
                None => {
                    target_doc["mcp_servers"] = existing_mcp_servers.clone();
                }
            }
        }

        target_obj.insert("config".to_string(), json!(target_doc.to_string()));
        Ok(())
    }

    fn clear_codex_auth_in_backup(
        target_settings: &mut Value,
        existing_backup: &Value,
        account_id: &str,
    ) -> Result<(), String> {
        let Some(existing_auth) = existing_backup.get("auth") else {
            return Ok(());
        };
        let Some(target_obj) = target_settings.as_object_mut() else {
            return Err("Codex 备份必须是 JSON 对象".to_string());
        };

        // Access and refresh tokens rotate independently while Codex is running,
        // so backup stripping uses the stable local-account marker plus workspace
        // ID rather than a token fingerprint.
        if crate::codex_config::codex_live_auth_is_managed_chatgpt_login(existing_auth, account_id)
        {
            // Do not copy the outgoing managed bundle over the target. Keep the
            // target provider's own auth material intact (important for a
            // managed -> third-party hot switch); unbound official targets are
            // already empty and official backups are stripped below.
            return Ok(());
        }

        target_obj.insert("auth".to_string(), existing_auth.clone());
        Ok(())
    }

    fn preserve_codex_auth_in_backup(
        target_settings: &mut Value,
        existing_backup: &Value,
        preserve_api_key: bool,
    ) -> Result<(), String> {
        let Some(existing_auth) = existing_backup
            .get("auth")
            .filter(|auth| {
                !Self::codex_auth_has_proxy_placeholder(auth)
                    && (crate::codex_config::codex_auth_has_oauth_login_material(auth)
                        || (preserve_api_key
                            && crate::codex_config::codex_auth_has_login_material(auth)))
            })
            .cloned()
        else {
            return Ok(());
        };

        let Some(target_obj) = target_settings.as_object_mut() else {
            return Ok(());
        };

        let provider_auth = target_obj.get("auth").cloned().unwrap_or_else(|| json!({}));
        if let Some(config_text) = target_obj.get("config").and_then(|value| value.as_str()) {
            let live_config = crate::codex_config::prepare_codex_provider_live_config(
                &provider_auth,
                config_text,
            )
            .map_err(|e| format!("更新 Codex 备份配置失败: {e}"))?;
            target_obj.insert("config".to_string(), json!(live_config));
        }
        target_obj.insert("auth".to_string(), existing_auth);

        Ok(())
    }

    /// 恢复备份到 Codex live 时绝不覆盖官方 ChatGPT 登录。
    ///
    /// 备份是接管开启时的快照，而 live 的 `auth.json` 可能被 Codex
    /// （登录 / token 自刷新）或接管中的托管账号切换更新——所以只要 live
    /// 持有真实登录凭据（非接管占位符），它就比快照新，必须获胜：登录发生在接管期间时备份
    /// 里是第三方 API key（#6277 的循环覆盖链），把它降级进 config 的
    /// `experimental_bearer_token`；备份也是官方形态时它的 tokens 只是旧
    /// 副本，同样不写回。摘掉备份 auth 槽后 `write_codex_live_verbatim`
    /// 只写 config.toml，live 登录零接触。判定用
    /// `codex_auth_has_credential_login_material`——`last_refresh` /
    /// `tokens.account_id` 等元数据残留不算登录，既不让 sk-+元数据形态的
    /// 备份逃过降级，也不把元数据残留的 live 误当官方登录。与
    /// `auth.json` 独立读取，避免损坏的 config.toml 掩盖有效登录。官方
    /// provider 缺失 auth 文件时也必须保留，因为它表示接管期间主动登出；
    /// 当前 provider 无法归类时沿用备份侧的保守策略，不回放未知来源的旧凭据。
    /// 与 `preserve_codex_auth_in_backup` 语义对称（那边保护备份方向），同样
    /// 不受"非接管切换保留官方登录"设置门控（接管子系统的既有不变量是
    /// 无条件不清官方登录）。
    fn preserve_codex_oauth_login_on_restore(
        &self,
        target: &mut Value,
    ) -> Result<CodexAuthFileSnapshot, String> {
        let auth_snapshot = CodexAuthFileSnapshot::capture()?;
        let live_auth = auth_snapshot.value()?;
        let live_has_login = live_auth.as_ref().is_some_and(|auth| {
            !Self::codex_auth_has_proxy_placeholder(auth)
                && crate::codex_config::codex_auth_has_credential_login_material(auth)
        });
        let Some(target_obj) = target.as_object_mut() else {
            return Ok(auth_snapshot);
        };

        if live_has_login {
            if let Some(config_text) = target_obj
                .get("config")
                .and_then(|value| value.as_str())
                .map(str::to_string)
            {
                let provider_auth = target_obj.get("auth").cloned().unwrap_or_else(|| json!({}));
                match crate::codex_config::prepare_codex_provider_live_config(
                    &provider_auth,
                    &config_text,
                ) {
                    Ok(live_config) => {
                        target_obj.insert("config".to_string(), json!(live_config));
                    }
                    Err(e) => {
                        // 降级失败时仍优先保住登录：API key 可从 DB 供应商配置随时
                        // 重新落盘，OAuth 登录被覆盖则只能重新登录。
                        log::warn!(
                            "Codex 恢复：备份 API key 降级进 config 失败，仅跳过 auth 覆盖: {e}"
                        );
                    }
                }
            }
            target_obj.remove("auth");
            log::info!(
                "Codex 恢复：live 持有官方 ChatGPT 登录凭据（恒比备份快照新），保留登录，仅恢复 config"
            );
            return Ok(auth_snapshot);
        }

        let missing_preservable_auth =
            live_auth.is_none() && self.should_preserve_current_codex_auth()?;
        if missing_preservable_auth {
            target_obj.remove("auth");
            log::info!("Codex 恢复：保留当前缺失的 auth 状态，仅恢复 config");
        }
        Ok(auth_snapshot)
    }

    /// 代理模式下切换供应商（热切换，并按需刷新代理安全的 Live 显示字段）
    pub async fn switch_proxy_target(
        &self,
        app_type: &str,
        provider_id: &str,
    ) -> Result<(), String> {
        let app = AppType::from_str(app_type).map_err(|e| format!("无效的应用类型: {e}"))?;
        if !app.supports_local_proxy() {
            return Err(format!("{} 不支持本地路由", app.as_str()));
        }
        let outcome = self.hot_switch_provider(app_type, provider_id).await?;

        if outcome.logical_target_changed {
            log::info!("代理模式：已切换 {app_type} 的目标供应商为 {provider_id}");
        } else {
            log::debug!("代理模式：{app_type} 已对齐到目标供应商 {provider_id}");
        }
        Ok(())
    }

    // ==================== Live 配置读写辅助方法 ====================

    /// 接管 Codex 时，本地客户端必须继续以 Responses wire API 访问代理。
    /// 真实上游是否走 Chat Completions 由 provider 配置决定，并在代理内部转换。
    fn apply_codex_proxy_toml_config_for_provider(
        toml_str: &str,
        proxy_url: &str,
        provider: Option<&Provider>,
    ) -> Result<String, String> {
        if provider.is_some_and(crate::proxy::providers::is_codex_official_provider) {
            return crate::codex_config::apply_codex_official_proxy_route(toml_str, proxy_url)
                .map_err(|e| format!("生成 Codex 官方接管配置失败: {e}"));
        }

        let updated = crate::codex_config::update_codex_toml_field(toml_str, "base_url", proxy_url)
            .map_err(|e| format!("更新 Codex 代理地址失败: {e}"))?;
        let mut updated =
            crate::codex_config::update_codex_toml_field(&updated, "wire_api", "responses")
                .map_err(|e| format!("更新 Codex wire_api 失败: {e}"))?;

        if let Some(upstream_model) =
            provider.and_then(crate::proxy::providers::codex_provider_upstream_model)
        {
            updated =
                crate::codex_config::update_codex_toml_field(&updated, "model", &upstream_model)
                    .map_err(|e| format!("更新 Codex 上游模型失败: {e}"))?;
        }

        Ok(updated)
    }

    fn apply_codex_takeover_auth_placeholder(settings: &mut Value, provider: Option<&Provider>) {
        if provider.is_some_and(crate::proxy::providers::is_codex_official_provider) {
            return;
        }

        if let Some(auth) = settings.get_mut("auth").and_then(|v| v.as_object_mut()) {
            auth.insert("OPENAI_API_KEY".to_string(), json!(PROXY_TOKEN_PLACEHOLDER));
        } else if let Some(root) = settings.as_object_mut() {
            root.insert(
                "auth".to_string(),
                json!({ "OPENAI_API_KEY": PROXY_TOKEN_PLACEHOLDER }),
            );
        }
    }

    fn apply_codex_takeover_fields_for_provider(
        settings: &mut Value,
        proxy_base_url: &str,
        provider: &Provider,
    ) -> Result<(), String> {
        Self::apply_codex_takeover_auth_placeholder(settings, Some(provider));
        let config_text = settings
            .get("config")
            .and_then(|value| value.as_str())
            .unwrap_or("")
            .to_string();
        let projected = Self::apply_codex_proxy_toml_config_for_provider(
            &config_text,
            proxy_base_url,
            Some(provider),
        )?;
        settings["config"] = json!(projected);
        Self::attach_codex_model_catalog_from_provider(settings, Some(provider));
        Ok(())
    }

    fn attach_codex_model_catalog_from_provider(
        live_config: &mut Value,
        provider: Option<&Provider>,
    ) {
        let Some(provider) = provider else {
            return;
        };

        let model_catalog = provider
            .settings_config
            .get("modelCatalog")
            .cloned()
            .unwrap_or_else(|| json!({ "models": [] }));

        if let Some(root) = live_config.as_object_mut() {
            root.insert("modelCatalog".to_string(), model_catalog);
        }
    }

    fn read_claude_live(&self) -> Result<Value, String> {
        let path = get_claude_settings_path();
        if !path.exists() {
            return Err("Claude 配置文件不存在".to_string());
        }

        let mut value: Value =
            read_json_file(&path).map_err(|e| format!("读取 Claude 配置失败: {e}"))?;

        if value.is_null() {
            value = json!({});
        }

        if !value.is_object() {
            let kind = match &value {
                Value::Null => "null",
                Value::Bool(_) => "boolean",
                Value::Number(_) => "number",
                Value::String(_) => "string",
                Value::Array(_) => "array",
                Value::Object(_) => "object",
            };
            return Err(format!(
                "Claude 配置文件格式错误：根节点必须是 JSON 对象（当前为 {kind}），路径: {}",
                path.display()
            ));
        }

        Ok(value)
    }

    fn write_claude_live(&self, config: &Value) -> Result<(), String> {
        let path = get_claude_settings_path();
        let settings = crate::services::provider::sanitize_claude_settings_for_live(config);
        write_json_file(&path, &settings).map_err(|e| format!("写入 Claude 配置失败: {e}"))
    }

    fn read_codex_live(&self) -> Result<Value, String> {
        crate::codex_config::read_codex_live_settings()
            .map_err(|e| format!("读取 Codex Live 配置失败: {e}"))
    }

    fn write_codex_live(&self, config: &Value) -> Result<(), String> {
        self.write_codex_live_verbatim(config)
    }

    fn write_codex_restore_backup(&self, config: &Value) -> Result<(), String> {
        let mut config = config.clone();
        let auth_snapshot = self.preserve_codex_oauth_login_on_restore(&mut config)?;
        self.write_codex_live_verbatim_with_auth_guard(&config, Some(&auth_snapshot))
    }

    fn write_codex_live_for_provider(
        &self,
        config: &Value,
        provider: Option<&Provider>,
    ) -> Result<(), String> {
        let Some(provider) = provider else {
            if crate::settings::preserve_codex_official_auth_on_switch() {
                if let (Some(auth), Some(config_str)) = (
                    config.get("auth"),
                    config.get("config").and_then(|v| v.as_str()),
                ) {
                    if auth.get("OPENAI_API_KEY").and_then(|v| v.as_str())
                        == Some(PROXY_TOKEN_PLACEHOLDER)
                    {
                        let live_config = crate::codex_config::prepare_codex_provider_live_config(
                            auth, config_str,
                        )
                        .map_err(|e| format!("写入 Codex 配置失败: {e}"))?;
                        crate::codex_config::write_codex_live_config_atomic(Some(&live_config))
                            .map_err(|e| format!("写入 Codex 配置失败: {e}"))?;
                        return Ok(());
                    }
                }
            }

            return self.write_codex_live_verbatim(config);
        };

        let auth = config
            .get("auth")
            .ok_or_else(|| "Codex 配置缺少 auth 字段".to_string())?;
        let config_str = config.get("config").and_then(|v| v.as_str());
        let profile = crate::proxy::providers::resolve_codex_catalog_tool_profile(provider);

        crate::codex_config::write_codex_provider_live_with_catalog(
            config,
            provider.category.as_deref(),
            auth,
            config_str,
            profile,
        )
        .map_err(|e| format!("写入 Codex 配置失败: {e}"))
    }

    fn codex_auth_has_proxy_placeholder(auth: &Value) -> bool {
        auth.get("OPENAI_API_KEY").and_then(|v| v.as_str()) == Some(PROXY_TOKEN_PLACEHOLDER)
    }

    /// The login state Codex will observe for `config_text`, as far as
    /// cc-switch can tell without touching the keyring: `Some(true)` signed
    /// in, `Some(false)` signed out, `None` undecidable. Which store Codex
    /// reads is decided first (`cli_auth_credentials_store`), and
    /// `auth.json` is only opened for the one mode that reads it:
    /// - `file` (the default): the file decides — see
    ///   `codex_auth_file_has_login`;
    /// - `ephemeral`: every process starts signed out, whatever is on disk;
    /// - `keyring`: Codex never opens the file (and deletes it after saving
    ///   to the keyring), so the file says nothing — undecidable;
    /// - `auto` (`AutoAuthStorage::load`): the keyring wins whenever it holds
    ///   anything and the file is only a fallback, so even a login in the
    ///   file cannot be ranked without reading the keyring — undecidable;
    /// - anything Codex would reject: undecidable.
    fn codex_live_login_state(config_text: &str) -> Option<bool> {
        use crate::codex_config::CodexAuthStoreMode;

        match crate::codex_config::codex_config_auth_store_mode(config_text) {
            CodexAuthStoreMode::File => Some(Self::codex_auth_file_has_login()),
            CodexAuthStoreMode::Ephemeral => Some(false),
            CodexAuthStoreMode::Keyring
            | CodexAuthStoreMode::Auto
            | CodexAuthStoreMode::Unknown => None,
        }
    }

    /// Whether the live `auth.json` holds a login Codex's file store would
    /// load. The takeover placeholder is not a login, and neither are
    /// Bedrock credentials or leftover metadata
    /// (`codex_auth_has_openai_account_material`). A file that is missing,
    /// unreadable or unparsable is "no stored auth" to Codex as well
    /// (`FileAuthStorage::load` fails and `AuthManager::load_auth` swallows
    /// it with `.ok()`), so it means signed out here and must never fail the
    /// takeover write.
    fn codex_auth_file_has_login() -> bool {
        let auth = match CodexAuthFileSnapshot::capture().and_then(|snapshot| snapshot.value()) {
            Ok(Some(auth)) => auth,
            Ok(None) => return false,
            Err(error) => {
                log::warn!("Codex auth.json 不可读，按未登录处理: {error}");
                return false;
            }
        };
        !Self::codex_auth_has_proxy_placeholder(&auth)
            && crate::codex_config::codex_auth_has_openai_account_material(&auth)
    }

    fn write_codex_takeover_live_for_provider(
        &self,
        config: &Value,
        provider: Option<&Provider>,
    ) -> Result<(), String> {
        let official_passthrough =
            provider.is_some_and(crate::proxy::providers::is_codex_official_provider);
        let managed_account_id = provider
            .and_then(|provider| provider.meta.as_ref())
            .and_then(|meta| meta.managed_account_id_for("codex_oauth"))
            .filter(|account_id| !account_id.trim().is_empty());
        let managed_official = official_passthrough && managed_account_id.is_some();
        let placeholder_auth = config
            .get("auth")
            .is_some_and(Self::codex_auth_has_proxy_placeholder);

        // Takeover must never overwrite Codex's long-lived ChatGPT login. For
        // third-party providers the placeholder is moved into config.toml; for
        // codex-official no placeholder is needed because requires_openai_auth
        // makes Codex supply its native authorization.
        if official_passthrough || placeholder_auth {
            let config_str = config.get("config").and_then(|v| v.as_str()).unwrap_or("");
            let profile = provider
                .map(crate::proxy::providers::resolve_codex_catalog_tool_profile)
                .unwrap_or(crate::codex_config::CodexCatalogToolProfile::ProxyChat);
            let prepared_config =
                crate::codex_config::prepare_codex_live_config_text_with_optional_catalog(
                    config, config_str, profile,
                )
                .map_err(|e| format!("写入 Codex 配置失败: {e}"))?;
            if managed_official {
                let auth = config
                    .get("auth")
                    .ok_or_else(|| "Codex 托管官方配置缺少 auth 字段".to_string())?;
                // An explicitly managed official account is different from the
                // unbound native-login passthrough: the selected account owns
                // auth.json and must replace any previously active account.
                crate::codex_config::write_codex_live_for_provider(
                    Some("official"),
                    auth,
                    Some(&prepared_config),
                )
                .map_err(|e| format!("写入 Codex 配置失败: {e}"))?;
                crate::codex_config::record_codex_managed_oauth_live_auth(
                    auth,
                    managed_account_id
                        .as_deref()
                        .expect("managed official account checked"),
                )
                .map_err(|e| format!("记录 Codex 托管认证标记失败: {e}"))?;
                return Ok(());
            }
            let live_config = if official_passthrough {
                prepared_config
            } else {
                let injected = crate::codex_config::prepare_codex_provider_live_config(
                    config.get("auth").unwrap_or(&Value::Null),
                    &prepared_config,
                )
                .map_err(|e| format!("写入 Codex 配置失败: {e}"))?;
                // Takeover never touches auth.json, but it no longer owns the
                // file's presence: a preservation-off direct switch deletes
                // the login before takeover is enabled, and `codex logout`
                // can remove it mid-takeover. The stored card's
                // `requires_openai_auth` (presets carried `true` from the
                // pre-0.149 era) would then trap the TUI in the login screen
                // — Codex decides that screen from the flag and its account
                // probe alone, never from the bearer token — so stamp the
                // flag to the observed login state, exactly as the direct
                // switch does. When the state is undecidable from disk
                // (keyring-backed or auto stores) the card's flag is left
                // alone. Proxy-injected OAuth cards (xai_oauth, copilot) are
                // excluded outright: the effective snapshot already carries
                // the neutralized `false` (`neutralize_codex_proxy_oauth_fallback`)
                // because the official login is never their credential, and
                // a login on disk must not raise it back to `true`.
                let proxy_injected_oauth =
                    provider.is_some_and(Provider::uses_proxy_injected_oauth);
                let live_login_state = if proxy_injected_oauth {
                    None
                } else {
                    Self::codex_live_login_state(&injected)
                };
                match live_login_state {
                    Some(live_has_login) => {
                        crate::codex_config::align_codex_requires_openai_auth_with_login_preservation(
                            &injected,
                            live_has_login,
                        )
                        .map_err(|e| format!("写入 Codex 配置失败: {e}"))?
                    }
                    None => injected,
                }
            };
            crate::codex_config::write_codex_live_config_atomic(Some(&live_config))
                .map_err(|e| format!("写入 Codex 配置失败: {e}"))?;
            return Ok(());
        }

        self.write_codex_live_for_provider(config, provider)
    }

    fn write_codex_live_verbatim(&self, config: &Value) -> Result<(), String> {
        self.write_codex_live_verbatim_with_auth_guard(config, None)
    }

    fn write_codex_live_verbatim_with_auth_guard(
        &self,
        config: &Value,
        expected_auth: Option<&CodexAuthFileSnapshot>,
    ) -> Result<(), String> {
        use crate::codex_config::{get_codex_auth_path, get_codex_config_path};

        let auth = config.get("auth");
        let config_str = config.get("config").and_then(|v| v.as_str());

        let catalog_snapshot = if expected_auth.is_some()
            && config_str.is_some()
            && config.get("modelCatalog").is_some()
        {
            Some(
                crate::codex_config::CodexModelCatalogFileSnapshot::capture()
                    .map_err(|e| format!("捕获 Codex 模型目录失败: {e}"))?,
            )
        } else {
            None
        };

        // Decide the config.toml text ONCE, before splitting on auth. A stored
        // Codex backup comes in two shapes needing opposite handling:
        //  - snapshot backup (`read_codex_live_settings`): no inline `modelCatalog`;
        //    the config text already carries the live `model_catalog_json` pointer
        //    → keep raw, or projection would strip it.
        //  - provider-rebuilt backup (`update_live_backup_from_provider`): inline
        //    `modelCatalog` (DB SSOT) with a pointer-less config text → project,
        //    or the mapping is lost on restore.
        // The projection decision is orthogonal to auth: a provider-rebuilt backup
        // can pair an inline `modelCatalog` with empty/absent `auth.json` (the key
        // living in the config's `experimental_bearer_token`). Computing it up here
        // keeps every config-writing branch — write-auth, delete-auth, no-auth —
        // consistent instead of letting the empty-auth path skip projection.
        // Verbatim restore has no Provider in hand (we only have the stored
        // backup config), so the catalog tool profile can't be recovered here.
        // Default to ProxyChat: a restored native-direct backup keeps its inline
        // modelCatalog but would not get apply_patch re-stripped until the next
        // provider switch rewrites it via write_live_snapshot. Acceptable known
        // limitation (restore-of-deleted-provider-backup only).
        let prepared_cfg_result = config_str
            .map(|cfg| {
                crate::codex_config::prepare_codex_live_config_text_with_optional_catalog(
                    config,
                    cfg,
                    crate::codex_config::CodexCatalogToolProfile::ProxyChat,
                )
            })
            .transpose()
            .map_err(|e| format!("写入 Codex 配置失败: {e}"));
        let prepared_cfg = match prepared_cfg_result {
            Ok(prepared_cfg) => prepared_cfg,
            Err(error) => {
                if let Some(snapshot) = catalog_snapshot.as_ref() {
                    snapshot.restore().map_err(|rollback_error| {
                        format!("{error}; 回滚 Codex 模型目录失败: {rollback_error}")
                    })?;
                }
                return Err(error);
            }
        };

        let write_result = if let (Some(expected_auth), Some(auth)) = (expected_auth, auth) {
            (|| -> Result<(), String> {
                let replacement = if auth.as_object().is_some_and(Map::is_empty) {
                    None
                } else {
                    Some(
                        serde_json::to_vec_pretty(auth)
                            .map_err(|error| format!("序列化 Codex auth 失败: {error}"))?,
                    )
                };
                let mut transaction = CodexAuthFileTransaction::begin(expected_auth)?;
                if let Err(error) = transaction.install(replacement) {
                    return match transaction.rollback() {
                        Ok(()) => Err(error),
                        Err(rollback_error) => {
                            Err(format!("{error}; 回滚 Codex auth 失败: {rollback_error}"))
                        }
                    };
                }

                let config_result = prepared_cfg.as_deref().map_or(Ok(()), |cfg| {
                    crate::config::write_text_file(&get_codex_config_path(), cfg)
                        .map_err(|error| format!("写入 Codex config 失败: {error}"))
                });
                match config_result {
                    Ok(()) => transaction.commit(),
                    Err(error) => match transaction.rollback() {
                        Ok(()) => Err(error),
                        Err(rollback_error) => {
                            Err(format!("{error}; 回滚 Codex auth 失败: {rollback_error}"))
                        }
                    },
                }
            })()
        } else {
            match (auth, prepared_cfg.as_deref()) {
                (Some(auth), Some(cfg)) => {
                    if auth.as_object().is_some_and(Map::is_empty) {
                        // Unguarded provider writes preserve an existing login;
                        // only restore transactions interpret empty auth as an
                        // exact-generation deletion.
                        crate::config::write_text_file(&get_codex_config_path(), cfg)
                            .map_err(|e| format!("写入 Codex config 失败: {e}"))
                    } else {
                        crate::codex_config::write_codex_live_atomic(auth, Some(cfg))
                            .map_err(|e| format!("写入 Codex 配置失败: {e}"))
                    }
                }
                (Some(auth), None) => {
                    if auth.as_object().is_some_and(Map::is_empty) {
                        Ok(())
                    } else {
                        write_json_file(&get_codex_auth_path(), auth)
                            .map_err(|e| format!("写入 Codex auth 失败: {e}"))
                    }
                }
                (None, Some(cfg)) => crate::config::write_text_file(&get_codex_config_path(), cfg)
                    .map_err(|e| format!("写入 Codex config 失败: {e}")),
                (None, None) => Ok(()),
            }
        };

        if let Err(error) = write_result {
            if let Some(snapshot) = catalog_snapshot.as_ref() {
                snapshot.restore().map_err(|rollback_error| {
                    format!("{error}; 回滚 Codex 模型目录失败: {rollback_error}")
                })?;
            }
            return Err(error);
        }

        Ok(())
    }

    fn read_gemini_live(&self) -> Result<Value, String> {
        use crate::gemini_config::{env_to_json, get_gemini_env_path, read_gemini_env};

        let env_path = get_gemini_env_path();
        if !env_path.exists() {
            return Err("Gemini .env 文件不存在".to_string());
        }

        let env_map = read_gemini_env().map_err(|e| format!("读取 Gemini env 失败: {e}"))?;
        Ok(env_to_json(&env_map))
    }

    fn write_gemini_live(&self, config: &Value) -> Result<(), String> {
        use crate::gemini_config::{json_to_env, write_gemini_env_atomic};

        let env_map = json_to_env(config).map_err(|e| format!("转换 Gemini 配置失败: {e}"))?;
        write_gemini_env_atomic(&env_map).map_err(|e| format!("写入 Gemini env 失败: {e}"))?;
        Ok(())
    }

    fn read_grok_live(&self) -> Result<Value, String> {
        crate::grok_config::read_grok_live_settings()
            .map_err(|e| format!("读取 Grok Build 配置失败: {e}"))
    }

    fn write_grok_live(&self, config: &Value) -> Result<(), String> {
        crate::grok_config::write_grok_live_settings(config)
            .map_err(|e| format!("写入 Grok Build 配置失败: {e}"))
    }

    // ==================== 原有方法 ====================

    /// 获取服务器状态
    pub async fn get_status(&self) -> Result<ProxyStatus, String> {
        if let Some(server) = self.server.read().await.as_ref() {
            Ok(server.get_status().await)
        } else {
            // 服务器未运行时返回默认状态
            Ok(ProxyStatus {
                running: false,
                ..Default::default()
            })
        }
    }

    /// 获取代理配置
    pub async fn get_config(&self) -> Result<ProxyConfig, String> {
        self.db
            .get_proxy_config()
            .await
            .map_err(|e| format!("获取代理配置失败: {e}"))
    }

    fn pi_origin(address: &str, port: u16) -> Result<String, String> {
        let ip = address
            .parse::<std::net::IpAddr>()
            .map_err(|_| "piRouting.invalidListener")?;
        if !ip.is_loopback() {
            return Err("piRouting.invalidListener".into());
        }
        Ok(format!("http://{}", std::net::SocketAddr::new(ip, port)))
    }
    async fn pi_configured_origin(&self) -> Result<String, String> {
        let config = self
            .db
            .get_proxy_config()
            .await
            .map_err(|_| "piRouting.invalidListener")?;
        Self::pi_origin(&config.listen_address, config.listen_port)
    }
    pub(crate) async fn pi_routing_status(&self) -> Result<super::pi_routing::Status, String> {
        let origin = self.pi_configured_origin().await.unwrap_or_else(|_| {
            format!(
                "http://127.0.0.1:{}",
                crate::proxy::types::DEFAULT_PROXY_PORT
            )
        });
        self.pi_routing
            .status(&self.db, self.is_running().await, &origin)
    }
    pub(crate) async fn preview_pi_routing(
        &self,
        ids: &[String],
    ) -> Result<super::pi_routing::Status, String> {
        let mut status = self.pi_routing_status().await?;
        let catalog =
            self.pi_routing
                .preview(&self.db, ids, &self.pi_configured_origin().await?)?;
        status.provider_ids = ids.to_vec();
        status.model_count = catalog.targets.len();
        status.issues = catalog.issues;
        Ok(status)
    }
    pub(crate) async fn configure_pi_routing(&self, ids: &[String]) -> Result<(), String> {
        let _guard = self.switch_locks.lock_for_app("pi").await;
        self.pi_configured_origin().await?;
        let info = self.start().await?;
        let origin = Self::pi_origin(&info.address, info.port)?;
        self.pi_routing.configure(&self.db, ids, &origin)
    }
    pub(crate) async fn disable_pi_routing(&self) -> Result<(), String> {
        let _guard = self.switch_locks.lock_for_app("pi").await;
        self.pi_routing.disable()
    }
    pub(crate) async fn restore_pi_routing(&self) -> Result<(), String> {
        if self.pi_routing.enabled()? {
            let ids = self.pi_routing.source_ids(&self.db)?;
            self.configure_pi_routing(&ids).await?;
        }
        Ok(())
    }
    // Caller already holds the Pi switch lock; never acquire it recursively.
    pub(crate) fn refresh_pi_routing_locked(&self) {
        if !self.pi_routing.enabled().unwrap_or(false) {
            return;
        }
        let origin = futures::executor::block_on(self.pi_configured_origin());
        let result = origin.and_then(|origin| self.pi_routing.refresh(&self.db, &origin));
        if let Err(code) = result {
            log::warn!("[Pi] source refresh failed: {code}");
        }
    }
    pub(crate) async fn update_global_config(
        &self,
        mut config: GlobalProxyConfig,
    ) -> Result<(), String> {
        if !self.pi_routing.enabled()? {
            return self
                .db
                .update_global_proxy_config(config)
                .await
                .map_err(|e| e.to_string());
        }
        let _guard = self.switch_locks.lock_for_app("pi").await;
        let previous = self
            .db
            .get_global_proxy_config()
            .await
            .map_err(|e| e.to_string())?;
        let origin = Self::pi_origin(&config.listen_address, config.listen_port)?;
        let changed = config.listen_address != previous.listen_address
            || config.listen_port != previous.listen_port;
        if !changed {
            return self
                .db
                .update_global_proxy_config(config)
                .await
                .map_err(|e| e.to_string());
        }
        let ids = self
            .pi_routing
            .status(
                &self.db,
                false,
                &Self::pi_origin(&previous.listen_address, previous.listen_port)?,
            )?
            .provider_ids;
        if !self.is_running().await {
            self.pi_routing.configure(&self.db, &ids, &origin)?;
            if let Err(error) = self.db.update_global_proxy_config(config).await {
                let _ = self.pi_routing.configure(
                    &self.db,
                    &ids,
                    &Self::pi_origin(&previous.listen_address, previous.listen_port)?,
                );
                return Err(error.to_string());
            }
            return Ok(());
        }
        let mut listener_config = self.get_config().await?;
        listener_config.listen_address = config.listen_address.clone();
        listener_config.listen_port = config.listen_port;
        let server = ProxyServer::new(
            listener_config,
            self.db.clone(),
            self.app_handle.read().await.clone(),
        )
        .with_intent_runtime(self.intent_runtime.clone())
        .with_pi_runtime(self.pi_routing.runtime.clone());
        let info = server
            .start()
            .await
            .map_err(|_| "piRouting.listenerFailed")?;
        let new_origin = Self::pi_origin(&info.address, info.port)?;
        if let Err(error) = self.pi_routing.configure(&self.db, &ids, &new_origin) {
            let _ = server.stop().await;
            return Err(error);
        }
        config.listen_port = info.port;
        if self.db.update_global_proxy_config(config).await.is_err() {
            let _ = server.stop().await;
            let _ = self.pi_routing.configure(
                &self.db,
                &ids,
                &Self::pi_origin(&previous.listen_address, previous.listen_port)?,
            );
            return Err("piRouting.settingsWriteFailed".into());
        }
        let old = self.server.write().await.replace(server);
        if let Some(old) = old {
            let _ = old.stop().await;
        }
        drop(_guard);
        for app in [
            AppType::Claude,
            AppType::Codex,
            AppType::Gemini,
            AppType::GrokBuild,
        ] {
            self.reproject_takeover_live_config_if_enabled(&app).await?;
        }
        Ok(())
    }
    /// 更新代理配置
    pub async fn update_config(&self, config: &ProxyConfig) -> Result<(), String> {
        if self.intent_client.active_or_pending() {
            let current = self.get_config().await?;
            if current.listen_port != config.listen_port
                || current.listen_address != config.listen_address
            {
                return Err(
                    "Exit Codex routing-group takeover before changing the listening address"
                        .into(),
                );
            }
        }
        // 记录旧配置用于判定是否需要重启
        let previous = self
            .db
            .get_proxy_config()
            .await
            .map_err(|e| format!("获取代理配置失败: {e}"))?;

        if self.pi_routing.enabled()? {
            Self::pi_origin(&config.listen_address, config.listen_port)?;
            let _guard = self.switch_locks.lock_for_app("pi").await;
            let restart = config.listen_address != previous.listen_address
                || config.listen_port != previous.listen_port;
            if restart && self.is_running().await {
                let mut updated = config.clone();
                updated.live_takeover_active = previous.live_takeover_active;
                let handle = self.app_handle.read().await.clone();
                let server = ProxyServer::new(updated.clone(), self.db.clone(), handle)
                    .with_intent_runtime(self.intent_runtime.clone())
                    .with_pi_runtime(self.pi_routing.runtime.clone());
                let info = server
                    .start()
                    .await
                    .map_err(|_| "piRouting.listenerFailed")?;
                let origin = Self::pi_origin(&info.address, info.port)?;
                if let Err(code) = self.pi_routing.refresh(&self.db, &origin) {
                    let _ = server.stop().await;
                    let _ = self.pi_routing.refresh(
                        &self.db,
                        &Self::pi_origin(&previous.listen_address, previous.listen_port)?,
                    );
                    return Err(code);
                }
                updated.listen_port = info.port;
                if self.db.update_proxy_config(updated).await.is_err() {
                    let _ = server.stop().await;
                    let _ = self.pi_routing.refresh(
                        &self.db,
                        &Self::pi_origin(&previous.listen_address, previous.listen_port)?,
                    );
                    return Err("piRouting.settingsWriteFailed".into());
                }
                let old = self.server.write().await.replace(server);
                if let Some(old) = old {
                    let _ = old.stop().await;
                }
                drop(_guard);
                for app in [
                    AppType::Claude,
                    AppType::Codex,
                    AppType::Gemini,
                    AppType::GrokBuild,
                ] {
                    self.reproject_takeover_live_config_if_enabled(&app).await?;
                }
                return Ok(());
            }
        }

        // 保存到数据库（保持 live_takeover_active 状态不变）
        let mut new_config = config.clone();
        new_config.live_takeover_active = previous.live_takeover_active;

        self.db
            .update_proxy_config(new_config.clone())
            .await
            .map_err(|e| format!("保存代理配置失败: {e}"))?;

        // 检查服务器当前状态
        let mut server_guard = self.server.write().await;
        if server_guard.is_none() {
            return Ok(());
        }

        // 判断是否需要重启（地址或端口变更）
        let require_restart = new_config.listen_address != previous.listen_address
            || new_config.listen_port != previous.listen_port;

        if require_restart {
            if let Some(server) = server_guard.take() {
                server
                    .stop()
                    .await
                    .map_err(|e| format!("重启前停止代理服务器失败: {e}"))?;
            }

            let app_handle = self.app_handle.read().await.clone();
            let new_server = ProxyServer::new(new_config.clone(), self.db.clone(), app_handle)
                .with_intent_runtime(self.intent_runtime.clone())
                .with_pi_runtime(self.pi_routing.runtime.clone());
            let info = new_server
                .start()
                .await
                .map_err(|e| format!("重启代理服务器失败: {e}"))?;
            if let Err(e) = self
                .persist_ephemeral_listen_port_if_needed(&new_config, info.port)
                .await
            {
                let _ = new_server.stop().await;
                return Err(e);
            }

            *server_guard = Some(new_server);
            self.queue_trae_responses();
            log::info!("代理配置已更新，服务器已自动重启应用最新配置");

            // 如果当前存在任意 app 的 Live 接管，需要同步更新 Live 中的代理地址（否则客户端仍指向旧端口）。
            // 必须先释放 server 写锁，再逐 app 获取 switch lock：set_takeover_for_app
            // 按 switch lock -> server lock 的顺序执行，反向持锁会造成死锁。
            drop(server_guard);
            let mut updated_any = false;
            for app_type in [
                AppType::Claude,
                AppType::Codex,
                AppType::Gemini,
                AppType::GrokBuild,
            ] {
                updated_any |= self
                    .reproject_takeover_live_config_if_enabled(&app_type)
                    .await?;
            }

            if updated_any {
                log::info!("已同步更新 Live 配置中的代理地址");
            }

            return Ok(());
        } else if let Some(server) = server_guard.as_ref() {
            server.apply_runtime_config(&new_config).await;
            log::info!("代理配置已实时应用，无需重启代理服务器");
        }

        Ok(())
    }

    /// 检查服务器是否正在运行
    pub async fn is_running(&self) -> bool {
        self.server.read().await.is_some()
    }

    /// 热更新熔断器配置
    ///
    /// 如果代理服务器正在运行，将新配置应用到所有已创建的熔断器实例
    pub async fn update_circuit_breaker_configs(
        &self,
        config: crate::proxy::CircuitBreakerConfig,
    ) -> Result<(), String> {
        if let Some(server) = self.server.read().await.as_ref() {
            server.update_circuit_breaker_configs(config).await;
            log::info!("已热更新运行中的熔断器配置");
        } else {
            log::debug!("代理服务器未运行，熔断器配置将在下次启动时生效");
        }
        Ok(())
    }

    /// 热更新指定应用的熔断器配置
    pub async fn update_circuit_breaker_config_for_app(
        &self,
        app_type: &str,
        config: crate::proxy::CircuitBreakerConfig,
    ) -> Result<(), String> {
        if let Some(server) = self.server.read().await.as_ref() {
            server
                .update_circuit_breaker_config_for_app(app_type, config)
                .await;
            log::info!("已热更新 {app_type} 运行中的熔断器配置");
        } else {
            log::debug!("{app_type} 熔断器配置将在下次代理启动时生效");
        }
        Ok(())
    }

    /// 重置指定 Provider 的熔断器
    ///
    /// 如果代理服务器正在运行，立即重置内存中的熔断器状态
    pub async fn reset_provider_circuit_breaker(
        &self,
        provider_id: &str,
        app_type: &str,
    ) -> Result<(), String> {
        if let Some(server) = self.server.read().await.as_ref() {
            server
                .reset_provider_circuit_breaker(provider_id, app_type)
                .await;
            log::info!("已重置 Provider {provider_id} (app: {app_type}) 的熔断器");
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::provider::{AuthBinding, AuthBindingSource, ProviderMeta};
    use serial_test::serial;
    use std::env;
    use tempfile::TempDir;

    #[tokio::test]
    #[serial]
    async fn starting_existing_pi_connection_installs_session_extension_without_catalog(
    ) -> Result<(), Box<dyn std::error::Error>> {
        for state in [None, Some(true), Some(false)] {
            let directory = TempDir::new()?;
            let agent = directory.path().join("pi");
            let _agent = crate::pi_config::test_support::TestAgentDir::at(&agent);
            std::fs::create_dir_all(&agent)?;
            let settings = agent.join("settings.json");
            std::fs::write(&settings, r#"{"theme":"synthetic"}"#)?;
            let db = Arc::new(Database::memory()?);
            use_ephemeral_proxy_port(&db).await;
            let mut service = ProxyService::new_with_codex_oauth_manager(
                db,
                Arc::new(CodexOAuthManager::new(directory.path().join("oauth"))),
            );
            service.agent_connections = Arc::new(super::super::agent_connections::Manager {
                root: directory.path().join("receipts"),
            });
            if let Some(suspended) = state {
                std::fs::create_dir_all(&service.agent_connections.root)?;
                std::fs::write(
                    service.agent_connections.root.join("pi.json"),
                    serde_json::to_vec(&json!({
                        "app":"pi", "token":"synthetic", "model":"synthetic",
                        "model_map":{}, "suspended":suspended,
                        "files":[{"path":settings,"original":null,"installed":{},"fields":[]}]
                    }))?,
                )?;
            }
            assert!(service.intent_runtime.global_snapshot()?.is_none());
            let extension = agent.join("extensions/varyai-session-id.js");
            service.start().await?;
            let installed = extension.is_file();
            if installed {
                std::fs::remove_file(&extension)?;
                service.start().await?;
            }
            let repaired_while_running = extension.is_file();
            service.stop().await?;
            assert_eq!(installed, state == Some(false));
            assert_eq!(repaired_while_running, state == Some(false));
            assert_eq!(
                std::fs::read_to_string(settings)?,
                r#"{"theme":"synthetic"}"#
            );
        }
        Ok(())
    }

    #[tokio::test]
    #[serial]
    async fn independent_agent_switches_share_one_concurrent_gateway_start(
    ) -> Result<(), Box<dyn std::error::Error>> {
        let _home = TempHome::new();
        let db = Arc::new(Database::memory()?);
        let mut config = db.get_proxy_config().await?;
        config.listen_port = 0;
        db.update_proxy_config(config).await?;
        let service = ProxyService::new(db);
        let (first, second) = tokio::join!(service.start(), service.start());
        let first = first?;
        let second = second?;
        let status = service.get_status().await?;
        service.stop().await?;
        assert_eq!(
            first.port, second.port,
            "concurrent switches must reuse the same listener"
        );
        assert_eq!(status.port, first.port);
        Ok(())
    }

    async fn agent_latency_fixture() -> Result<ProxyService, Box<dyn std::error::Error>> {
        let db = Arc::new(Database::memory()?);
        use_ephemeral_proxy_port(&db).await;
        let service = ProxyService::new(db.clone());
        let info = service.start().await?;
        let menu = super::super::intent_routing::menu::prepare(
            service.codex_oauth_manager.clone(),
            vec![Provider::with_id(
                "synthetic".into(),
                "Synthetic".into(),
                json!({"auth":{"OPENAI_API_KEY":"synthetic-key"},"apiFormat":"openai_responses",
                    "config":"model='synthetic-model'\nmodel_provider='synthetic'\n[model_providers.synthetic]\nbase_url='https://synthetic.invalid/v1'\nwire_api='responses'"}),
                None,
            )],
            vec![],
            None,
        )
        .await?;
        let selected = menu
            .models
            .values()
            .next()
            .ok_or("missing model")?
            .alias
            .clone();
        for app in ["claude", "gemini"] {
            let receipt = service.agent_connections.build(
                app,
                &menu,
                &format!("http://127.0.0.1:{}", info.port),
                &selected,
            )?;
            service.agent_connections.install(receipt)?;
        }
        service
            .intent_runtime
            .set_global(menu, db.routing_generation())?;
        Ok(service)
    }

    #[tokio::test]
    #[serial]
    async fn resource_edit_does_not_wait_for_busy_client_catalogs(
    ) -> Result<(), Box<dyn std::error::Error>> {
        for busy_app in ["global", "codex", "trae", "claude"] {
            let _home = TempHome::new();
            let service = agent_latency_fixture().await?;
            let held = if busy_app == "global" {
                service.global_routing_lock.clone().lock_owned().await
            } else {
                service.lock_switch_for_app(busy_app).await
            };
            let completed = tokio::time::timeout(
                std::time::Duration::from_millis(250),
                super::super::intent_routing::menu::refresh_after_change(&service),
            )
            .await;
            drop(held);
            service.catalog_sync.drain().await;
            service.stop().await?;
            assert!(completed.is_ok(), "resource edit waited for {busy_app}");
        }
        Ok(())
    }

    #[tokio::test]
    #[serial]
    async fn queued_resource_edits_reach_other_agents_while_codex_is_busy(
    ) -> Result<(), Box<dyn std::error::Error>> {
        use super::super::intent_routing::menu::refresh_after_change;
        let _home = TempHome::new();
        let service = agent_latency_fixture().await?;
        let provider = Provider::with_id(
            "synthetic".into(),
            "Synthetic".into(),
            json!({"auth":{"OPENAI_API_KEY":"synthetic-key"},"apiFormat":"openai_responses",
                "config":"model='synthetic-model'\nmodel_provider='synthetic'\n[model_providers.synthetic]\nbase_url='https://synthetic.invalid/v1'\nwire_api='responses'"}),
            None,
        );
        service.db.save_provider("codex", &provider)?;
        service.db.set_intent_routing_auto_create(false)?;
        let mut record = service.db.register_routing_fixture("codex", "synthetic")?;
        service.refresh_global_routing().await?;
        service.connect_codex_menu(true, false).await?;
        let token = service
            .intent_runtime
            .menu_snapshot()?
            .ok_or("menu")?
            .token
            .clone();
        let held = service.lock_switch_for_app("codex").await;
        let ready = async {
            for model in ["synthetic-first-edit", "synthetic-newest-edit"] {
                if let super::super::routing_upstreams::UpstreamSource::Api { models, .. } =
                    &mut record.source
                {
                    *models = vec![json!({"model":model})];
                }
                record = service.db.save_routing_upstream(record.clone())?;
                refresh_after_change(&service).await;
                tokio::time::timeout(std::time::Duration::from_secs(3), async {
                    loop {
                        if service
                            .agent_connections
                            .load("gemini")?
                            .is_some_and(|receipt| {
                                service
                                    .intent_runtime
                                    .global_snapshot()
                                    .ok()
                                    .flatten()
                                    .and_then(|menu| menu.groups.get(&receipt.model).cloned())
                                    .is_some_and(|session| {
                                        session.targets.iter().any(|target| target.model == model)
                                    })
                            })
                        {
                            return Ok::<_, String>(());
                        }
                        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
                    }
                })
                .await??;
            }
            assert!(!service
                .intent_runtime
                .menu_publication()?
                .ok_or("menu")?
                .current(service.db.routing_generation()));
            Ok::<_, Box<dyn std::error::Error>>(())
        }
        .await;
        drop(held);
        tokio::time::timeout(
            std::time::Duration::from_secs(5),
            service.catalog_sync.drain(),
        )
        .await?;
        let current = service.intent_runtime.menu_publication()?.ok_or("menu")?;
        service.stop().await?;
        ready?;
        assert!(current.current(service.db.routing_generation()));
        assert_eq!(current.token, token);
        assert!(current.groups.values().any(|session| session
            .targets
            .iter()
            .any(|target| target.model == "synthetic-newest-edit")));
        Ok(())
    }

    #[tokio::test]
    #[serial]
    async fn late_catalog_sync_does_not_resume_a_client_during_shutdown(
    ) -> Result<(), Box<dyn std::error::Error>> {
        let _home = TempHome::new();
        let service = agent_latency_fixture().await?;
        let menu = service.intent_runtime.global_snapshot()?.ok_or("menu")?;
        let held = service.lock_switch_for_app("claude").await;
        let stopping = service.clone();
        let stop = tokio::spawn(async move { stopping.stop().await });
        let suspended = tokio::time::timeout(std::time::Duration::from_secs(3), async {
            loop {
                if service
                    .agent_connections
                    .load("gemini")?
                    .is_some_and(|receipt| receipt.suspended)
                {
                    return Ok::<_, String>(());
                }
                tokio::time::sleep(std::time::Duration::from_millis(5)).await;
            }
        })
        .await;
        service.sync_shared_agent_catalog("gemini").await;
        let stayed_suspended = service
            .agent_connections
            .load("gemini")?
            .is_some_and(|receipt| receipt.suspended);
        drop(held);
        stop.await??;
        suspended??;
        assert!(
            stayed_suspended,
            "late publication must not undo shutdown restoration"
        );
        service.start().await?;
        service
            .intent_runtime
            .set_global((*menu).clone(), service.db.routing_generation())?;
        service.sync_shared_agent_catalog("gemini").await;
        let resumed = service
            .agent_connections
            .load("gemini")?
            .is_some_and(|receipt| !receipt.suspended);
        service.stop().await?;
        assert!(
            resumed,
            "an explicit restart must allow catalog synchronization again"
        );
        Ok(())
    }

    #[tokio::test]
    #[serial]
    async fn slow_agent_catalog_does_not_delay_other_agent_catalogs(
    ) -> Result<(), Box<dyn std::error::Error>> {
        for busy_app in ["codex", "trae", "trae-intl", "claude"] {
            let _home = TempHome::new();
            let service = agent_latency_fixture().await?;
            let held = service.lock_switch_for_app(busy_app).await;
            let cloned = service.clone();
            let worker = tokio::spawn(async move { cloned.sync_shared_agent_catalogs().await });
            let ready = tokio::time::timeout(std::time::Duration::from_secs(1), async {
                while !service.intent_runtime.connections.active("gemini") {
                    tokio::time::sleep(std::time::Duration::from_millis(5)).await;
                }
            })
            .await;
            let waited_for_busy_agent = !worker.is_finished();
            drop(held);
            worker.await?;
            service.stop().await?;
            assert!(ready.is_ok(), "Gemini catalog waited for {busy_app}");
            assert!(
                waited_for_busy_agent,
                "bulk refresh must still await all agents"
            );
        }
        Ok(())
    }

    #[tokio::test]
    #[serial]
    async fn slow_agent_restore_does_not_delay_other_agent_restoration(
    ) -> Result<(), Box<dyn std::error::Error>> {
        use super::super::trae_bridge::shared::Edition;
        for preserve_intent in [true, false] {
            for busy_app in ["trae", "trae-intl", "claude"] {
                let _home = TempHome::new();
                let service = agent_latency_fixture().await?;
                let receipt = service
                    .agent_connections
                    .load("gemini")?
                    .ok_or("missing receipt")?;
                service.intent_runtime.connections.install(&receipt)?;
                if let Some(edition) = Edition::parse(busy_app) {
                    service
                        .agent_connections
                        .bridge_for(edition)
                        .bridge_select(true)?;
                }
                let held = service.lock_switch_for_app(busy_app).await;
                let cloned = service.clone();
                let worker = tokio::spawn(async move {
                    cloned
                        .restore_shared_connections(preserve_intent, false)
                        .await
                });
                let ready = tokio::time::timeout(std::time::Duration::from_secs(1), async {
                    while service
                        .agent_connections
                        .status("gemini")
                        .map_or(true, |status| status.configured)
                    {
                        tokio::time::sleep(std::time::Duration::from_millis(5)).await;
                    }
                })
                .await;
                let revoked = !service.intent_runtime.connections.active("gemini");
                let waited_for_busy_agent = !worker.is_finished();
                drop(held);
                worker.await??;
                service.stop().await?;
                assert!(ready.is_ok(), "Gemini restoration waited for {busy_app}");
                assert!(revoked);
                assert!(
                    waited_for_busy_agent,
                    "bulk restoration must still await all agents"
                );
                assert_eq!(
                    service.agent_connections.load("gemini")?.is_some(),
                    preserve_intent
                );
            }
        }
        Ok(())
    }

    #[tokio::test]
    #[serial]
    async fn unowned_agent_switch_does_not_delay_shared_restoration(
    ) -> Result<(), Box<dyn std::error::Error>> {
        let _home = TempHome::new();
        let service = ProxyService::new(Arc::new(Database::memory()?));
        for app in ["trae", "trae-intl", "opencode"] {
            let held = service.lock_switch_for_app(app).await;
            let restored = tokio::time::timeout(
                std::time::Duration::from_secs(1),
                service.restore_shared_connections(true, false),
            )
            .await;
            drop(held);
            restored.map_err(|_| "restoration waited for an unowned Agent")??;
        }
        Ok(())
    }

    #[tokio::test]
    async fn trae_reconnection_does_not_queue_local_configuration_switches() {
        let service = ProxyService::new(Arc::new(Database::memory().unwrap()));
        let _reconnecting = service.lock_trae_audit().await;
        let local_switch = tokio::time::timeout(
            std::time::Duration::from_millis(100),
            service.lock_switch_for_app("trae"),
        )
        .await;
        assert!(
            local_switch.is_ok(),
            "client reconnection blocked local configuration switching"
        );
        let cloned = service.clone();
        assert!(
            tokio::time::timeout(
                std::time::Duration::from_millis(20),
                cloned.lock_trae_audit()
            )
            .await
            .is_err(),
            "audit toggles and reconnects must still serialize with each other"
        );
    }

    #[tokio::test]
    #[serial]
    async fn trae_exit_keeps_the_catalog_bound_to_open_chats_in_both_editions(
    ) -> Result<(), Box<dyn std::error::Error>> {
        use super::super::trae_bridge::shared::{Client, Edition};
        let home = TempHome::new();
        let db = Arc::new(Database::memory()?);
        let service = ProxyService::new(db.clone());
        let mut published = Vec::new();
        let original = "{\"synthetic\":true}";
        let applied = "{\"synthetic\":true,\"remote-debugging-port\":\"0\"}";
        for edition in Edition::ALL {
            db.set_setting(edition.consent_key(), "true")?;
            service
                .agent_connections
                .bridge_for(edition)
                .bridge_select_model(true, Some("synthetic".into()))?;
            let file = service
                .agent_connections
                .root
                .join(format!("{}-shared.json", edition.app()));
            let mut outbox: Value = serde_json::from_slice(&std::fs::read(&file)?)?;
            outbox["delivered"] = json!(true);
            let bytes = serde_json::to_vec(&outbox)?;
            std::fs::write(&file, &bytes)?;
            let client = Client(edition);
            let argv = client.argv_path()?;
            let backup = client.directory()?.join("launch-backup.json");
            assert!(argv.starts_with(home.dir.path()));
            assert!(backup.starts_with(home.dir.path()));
            std::fs::create_dir_all(argv.parent().ok_or("missing launch settings directory")?)?;
            std::fs::create_dir_all(backup.parent().ok_or("missing launch backup directory")?)?;
            std::fs::write(&argv, applied)?;
            std::fs::write(
                &backup,
                serde_json::to_vec(&json!({ "original": original, "applied": applied }))?,
            )?;
            published.push((file, bytes, argv, backup));
        }
        service.catalog_sync.pause_clients(true);
        service.restore_shared_connections(true, true).await?;
        service.sync_shared_trae(false).await;
        service.sync_shared_trae_intl(false).await;
        for (file, bytes, argv, backup) in &published {
            assert_eq!(&std::fs::read(file)?, bytes);
            assert_eq!(std::fs::read_to_string(argv)?, original);
            assert!(!backup.exists());
        }
        service.restore_shared_connections(false, false).await?;
        for edition in Edition::ALL {
            assert!(!service
                .agent_connections
                .bridge_for(edition)
                .bridge_enabled());
        }
        Ok(())
    }

    #[tokio::test]
    #[serial]
    async fn trae_active_model_switch_does_not_wait_for_another_delivery(
    ) -> Result<(), Box<dyn std::error::Error>> {
        use super::super::trae_bridge::shared::{Client, Edition};
        let home = TempHome::new();
        let service = ProxyService::new(Arc::new(Database::memory()?));
        for edition in [Edition::China, Edition::International] {
            let argv = Client(edition).argv_path()?;
            assert!(argv.starts_with(home.dir.path()));
            std::fs::create_dir_all(argv.parent().ok_or("missing launch settings directory")?)?;
            std::fs::write(argv, r#"{"remote-debugging-port":"0"}"#)?;
            service.intent_runtime.connections.install(
                &super::super::agent_connections::Receipt {
                    app: edition.app().into(),
                    token: "synthetic".into(),
                    model: "synthetic".into(),
                    model_map: Default::default(),
                    visible_models: None,
                    files: vec![],
                    suspended: false,
                    applied_at_ms: None,
                },
            )?;
            let _delivery = service.lock_switch_for_app(edition.app()).await;
            service.schedule_trae_delivery(edition, true);
            tokio::time::timeout(
                std::time::Duration::from_millis(250),
                service.wait_for_trae_refresh(edition),
            )
            .await?;
            tokio::time::timeout(
                std::time::Duration::from_secs(1),
                service.set_shared_trae_intent(edition, true, Some("selected".into())),
            )
            .await??;
            assert!(service.intent_runtime.connections.active(edition.app()));
            tokio::time::timeout(std::time::Duration::from_secs(1), async {
                service.set_shared_trae_intent(edition, false, None).await?;
                service.schedule_trae_delivery(edition, false);
                Ok::<_, String>(())
            })
            .await??;
            // A completed choice wakes this edition even if its worker is between polls.
            tokio::time::timeout(
                std::time::Duration::from_millis(250),
                service.wait_for_trae_refresh(edition),
            )
            .await?;
            assert!(!service.intent_runtime.connections.active(edition.app()));
        }
        Ok(())
    }

    #[tokio::test]
    #[serial]
    async fn trae_model_changes_reuse_a_running_gateway_during_other_startup_work(
    ) -> Result<(), Box<dyn std::error::Error>> {
        let _home = TempHome::new();
        let db = Arc::new(Database::memory()?);
        use_ephemeral_proxy_port(&db).await;
        let service = ProxyService::new(db);
        service.ensure_trae_routing().await?;
        let guard = service.server_start_lock.lock().await;
        tokio::time::timeout(
            std::time::Duration::from_secs(1),
            service.ensure_trae_routing(),
        )
        .await??;
        drop(guard);
        service.stop().await?;
        Ok(())
    }

    #[tokio::test]
    #[serial]
    async fn both_trae_editions_accept_disconnect_while_first_setup_is_queued(
    ) -> Result<(), Box<dyn std::error::Error>> {
        use super::super::trae_bridge::shared::Edition;
        let _home = TempHome::new();
        let service = ProxyService::new(Arc::new(Database::memory()?));
        for edition in Edition::ALL {
            let busy = service.lock_switch_for_app(edition.app()).await;
            service.set_shared_trae_intent(edition, true, None).await?;
            service.schedule_trae_delivery(edition, true);
            tokio::time::timeout(
                std::time::Duration::from_secs(1),
                service.set_shared_trae_intent(edition, false, None),
            )
            .await??;
            drop(busy);
            tokio::time::timeout(
                std::time::Duration::from_secs(1),
                service.wait_for_trae_refresh(edition),
            )
            .await?;
            assert!(!service
                .agent_connections
                .bridge_for(edition)
                .bridge_enabled());
            assert!(!service.is_agent_connection_active(edition.app()));
        }
        Ok(())
    }

    #[tokio::test]
    #[serial]
    async fn trae_disconnected_edition_refreshes_while_the_other_is_busy(
    ) -> Result<(), Box<dyn std::error::Error>> {
        use super::super::trae_bridge::shared::Edition;
        let _home = TempHome::new();
        let db = Arc::new(Database::memory()?);
        let service = ProxyService::new(db.clone());
        for (busy, disconnected) in [
            (Edition::China, Edition::International),
            (Edition::International, Edition::China),
        ] {
            let directory = super::super::trae_bridge::shared::Client(disconnected).directory()?;
            std::fs::create_dir_all(&directory)?;
            std::fs::write(directory.join("installed-fixture"), b"synthetic")?;
            service
                .agent_connections
                .bridge_for(busy)
                .bridge_select(true)?;
            let bridge = service.agent_connections.bridge_for(disconnected);
            bridge.bridge_select(true)?;
            bridge.bridge_select(false)?;
            db.set_setting(disconnected.consent_key(), "true")?;
            service.intent_runtime.connections.install(
                &super::super::agent_connections::Receipt {
                    app: disconnected.app().into(),
                    token: "synthetic".into(),
                    model: "synthetic".into(),
                    model_map: Default::default(),
                    visible_models: None,
                    files: vec![],
                    suspended: false,
                    applied_at_ms: None,
                },
            )?;
            let _busy_delivery = service.lock_switch_for_app(busy.app()).await;
            let busy_refresh = service.refresh_shared_trae(busy);
            tokio::pin!(busy_refresh);
            assert!(futures::poll!(busy_refresh.as_mut()).is_pending());
            tokio::time::timeout(
                std::time::Duration::from_secs(1),
                service.refresh_shared_trae(disconnected),
            )
            .await?;
            assert!(!service
                .intent_runtime
                .connections
                .active(disconnected.app()));
            assert!(bridge.bridge_owned(), "offline cleanup must remain queued");
        }
        Ok(())
    }

    #[tokio::test]
    #[serial]
    async fn uninstalled_trae_editions_finish_disconnected_cleanup(
    ) -> Result<(), Box<dyn std::error::Error>> {
        use super::super::trae_bridge::shared::{Client, Edition};
        let _home = TempHome::new();
        let service = ProxyService::new(Arc::new(Database::memory()?));
        for edition in Edition::ALL {
            assert!(!Client(edition).installed());
            service.db.set_setting(edition.consent_key(), "true")?;
            let bridge = service.agent_connections.bridge_for(edition);
            bridge.bridge_select(true)?;
            bridge.bridge_select(false)?;
            service.refresh_shared_trae(edition).await;
            assert!(!service.intent_runtime.connections.active(edition.app()));
            assert!(!bridge.bridge_owned());
        }
        Ok(())
    }

    #[tokio::test]
    #[serial]
    async fn explicit_trae_preparation_requires_existing_intent_and_consent(
    ) -> Result<(), Box<dyn std::error::Error>> {
        use super::super::trae_bridge::shared::Edition;
        let _home = TempHome::new();
        let db = Arc::new(Database::memory()?);
        use_ephemeral_proxy_port(&db).await;
        let service = ProxyService::new(db.clone());
        service.start().await?;
        for edition in [Edition::China, Edition::International] {
            assert!(!service.prepare_shared_trae(edition).await);
            service
                .agent_connections
                .bridge_for(edition)
                .bridge_select(true)?;
            assert!(!service.prepare_shared_trae(edition).await);
            assert!(!service.intent_runtime.connections.active(edition.app()));
        }
        let _ = service.stop().await;
        Ok(())
    }

    #[cfg(unix)]
    #[tokio::test]
    #[serial]
    async fn routing_catalog_refresh_queues_both_trae_editions_without_connection_setup(
    ) -> Result<(), Box<dyn std::error::Error>> {
        use super::super::trae_bridge::shared::{Client, Edition};
        let home = TempHome::new();
        let db = Arc::new(Database::memory()?);
        use_ephemeral_proxy_port(&db).await;
        let service = ProxyService::new(db.clone());
        service.start().await?;
        let provider = Provider::with_id(
            "synthetic".into(),
            "Synthetic".into(),
            json!({"auth":{"OPENAI_API_KEY":"synthetic-key"},"apiFormat":"openai_responses",
                "config":"model='synthetic-model'\nmodel_provider='synthetic'\n[model_providers.synthetic]\nbase_url='https://synthetic.invalid/v1'\nwire_api='responses'"}),
            None,
        );
        let menu = super::super::intent_routing::menu::prepare(
            service.codex_oauth_manager.clone(),
            vec![provider],
            vec![],
            None,
        )
        .await?;
        service
            .intent_runtime
            .set_global(menu, db.routing_generation())?;
        let original = "{\"remote-debugging-port\":9229,\"syntheticUserSetting\":true}";
        for edition in [Edition::China, Edition::International] {
            db.set_setting(edition.consent_key(), "true")?;
            service
                .agent_connections
                .bridge_for(edition)
                .bridge_select(true)?;
            let argv = Client(edition).argv_path()?;
            assert!(argv.starts_with(home.dir.path()));
            std::fs::create_dir_all(argv.parent().ok_or("argv parent")?)?;
            std::fs::write(argv, original)?;
        }
        service.sync_shared_agent_catalogs().await;
        for (edition, file) in [
            (Edition::China, "trae-shared.json"),
            (Edition::International, "trae-intl-shared.json"),
        ] {
            let outbox: serde_json::Value =
                serde_json::from_slice(&std::fs::read(service.agent_connections.root.join(file))?)?;
            assert!(
                outbox["provider"].is_object(),
                "latest catalog was not queued for {}",
                edition.app()
            );
            assert_eq!(outbox["enabled"], true);
            assert_eq!(outbox["delivered"], false);
            assert!(!service.intent_runtime.connections.active(edition.app()));
            assert_eq!(
                std::fs::read_to_string(Client(edition).argv_path()?)?,
                original
            );
            assert!(!Client(edition)
                .directory()?
                .join("launch-backup.json")
                .exists());
        }
        let _ = service.stop().await;
        assert!(!service.is_running().await);
        Ok(())
    }

    #[cfg(unix)]
    #[tokio::test]
    #[serial]
    async fn trae_reconnection_delivers_latest_offline_selection_without_enabling_audit() {
        use std::{
            io::{BufRead, BufReader, Write},
            os::unix::{fs::PermissionsExt, net::UnixListener},
            sync::{
                atomic::{AtomicBool, Ordering},
                Mutex,
            },
        };
        let _home = TempHome::new();
        let short_home = tempfile::Builder::new()
            .prefix("vary-trae-")
            .tempdir_in("/tmp")
            .unwrap();
        env::set_var("CC_SWITCH_TEST_HOME", short_home.path());
        env::set_var("HOME", short_home.path());
        let db = Arc::new(Database::memory().unwrap());
        let state = crate::store::AppState::new(db.clone());
        crate::services::ProviderService::list(&state, AppType::Trae).unwrap();
        for id in ["trae-a", "trae-b"] {
            crate::services::ProviderService::add(&state, AppType::Trae, crate::provider::Provider::with_id(
                id.into(), id.into(), json!({"baseUrl":"https://upstream.example/v1","apiKey":"synthetic-key","protocol":"openai","models":[{"model":"shared-model"}]}), None
            ), false).unwrap();
            crate::services::ProviderService::switch(&state, AppType::Trae, id).unwrap();
        }
        let directory = short_home.path().join(".varyai/trae-bridge");
        std::fs::create_dir_all(&directory).unwrap();
        let path = directory.join("bridge-agent-offline.sock");
        let listener = UnixListener::bind(&path).unwrap();
        listener.set_nonblocking(true).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).unwrap();
        let models = Arc::new(Mutex::new(vec!["trae-a".to_string()]));
        let reject = Arc::new(AtomicBool::new(false));
        let replacement_capability = Arc::new(AtomicBool::new(true));
        let native_capability = replacement_capability.clone();
        let run = Arc::new(AtomicBool::new(true));
        let (native_models, reject_target, running) = (models.clone(), reject.clone(), run.clone());
        let helper_revision: u64 = include_str!("../../resources/trae-bridge/agent.cjs")
            .lines()
            .find_map(|line| line.strip_prefix("const REVISION = "))
            .and_then(|value| value.trim_end_matches(';').parse().ok())
            .expect("bundled TRAE helper revision");
        let worker = std::thread::spawn(move || {
            while running.load(Ordering::Relaxed) {
                let (mut socket, _) = match listener.accept() {
                    Ok(value) => value,
                    Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                        std::thread::sleep(std::time::Duration::from_millis(2));
                        continue;
                    }
                    Err(_) => break,
                };
                socket.set_nonblocking(false).unwrap();
                let mut line = String::new();
                BufReader::new(socket.try_clone().unwrap())
                    .read_line(&mut line)
                    .unwrap();
                let request: serde_json::Value = serde_json::from_str(&line).unwrap();
                let mut models = native_models.lock().unwrap();
                let response = match request["op"].as_str().unwrap() {
                    "health" => {
                        json!({"result":{"ready":true,"enabled":false,"revision":helper_revision,"modelVerification":1,"startingModel":1,"modelReplacement":native_capability.load(Ordering::Relaxed)}})
                    }
                    "list" => json!({"result":[]}),
                    "remove" => {
                        models.retain(|id| id != request["id"].as_str().unwrap());
                        json!({"result":true})
                    }
                    "replace" if request["config"].is_null() => {
                        models.clear();
                        json!({"result":true})
                    }
                    "apply" | "replace" => {
                        let id = request["id"].as_str().unwrap();
                        if (id == "trae-a" && reject_target.load(Ordering::Relaxed))
                            || models.iter().any(|existing| existing != id)
                        {
                            json!({"error":"synthetic native model rejection"})
                        } else {
                            *models = vec![id.into()];
                            json!({"result":true})
                        }
                    }
                    _ => panic!("configuration sync must not enable auditing"),
                };
                writeln!(socket, "{response}").unwrap();
            }
        });
        struct Stop(Arc<AtomicBool>, Option<std::thread::JoinHandle<()>>);
        impl Drop for Stop {
            fn drop(&mut self) {
                self.0.store(false, Ordering::Relaxed);
                if let Some(worker) = self.1.take() {
                    let result = worker.join();
                    if !std::thread::panicking() {
                        assert!(result.is_ok(), "synthetic bridge worker failed");
                    }
                }
            }
        }
        let _stop = Stop(run, Some(worker));
        state.proxy_service.refresh_trae_takeover().await;
        assert_eq!(*models.lock().unwrap(), ["trae-b"]);
        assert!(!db
            .get_bool_flag(super::super::trae_bridge::selection::PENDING_KEY)
            .unwrap());

        // Connected model failures still reject the switch and restore the old provider.
        reject.store(true, Ordering::Relaxed);
        assert!(crate::services::ProviderService::switch(&state, AppType::Trae, "trae-a").is_err());
        assert_eq!(
            db.get_current_provider("trae").unwrap().as_deref(),
            Some("trae-b")
        );
        assert_eq!(*models.lock().unwrap(), ["trae-b"]);
        let offline = path.with_extension("offline");
        std::fs::rename(&path, &offline).unwrap();
        crate::services::ProviderService::switch(&state, AppType::Trae, "trae-official").unwrap();
        assert_eq!(*models.lock().unwrap(), ["trae-b"]);
        std::fs::rename(&offline, &path).unwrap();
        state.proxy_service.refresh_trae_takeover().await;
        assert!(models.lock().unwrap().is_empty());
        assert!(!db
            .get_bool_flag(super::super::trae_bridge::selection::PENDING_KEY)
            .unwrap());
        // An older bridge must be rejected before withdrawing inactive models.
        models.lock().unwrap().push("trae-a".into());
        replacement_capability.store(false, Ordering::Relaxed);
        db.set_setting(super::super::trae_bridge::selection::PENDING_KEY, "true")
            .unwrap();
        state.proxy_service.refresh_trae_takeover().await;
        assert_eq!(*models.lock().unwrap(), ["trae-a"]);
        assert!(db
            .get_bool_flag(super::super::trae_bridge::selection::PENDING_KEY)
            .unwrap());
        assert!(!short_home.path().join(".trae-cn/argv.json").exists());
    }

    struct TempHome {
        #[allow(dead_code)]
        dir: TempDir,
        original_home: Option<String>,
        original_userprofile: Option<String>,
        original_test_home: Option<String>,
    }

    impl TempHome {
        fn new() -> Self {
            let dir = TempDir::new().expect("failed to create temp home");
            let original_home = env::var("HOME").ok();
            let original_userprofile = env::var("USERPROFILE").ok();
            let original_test_home = env::var("CC_SWITCH_TEST_HOME").ok();

            env::set_var("HOME", dir.path());
            env::set_var("USERPROFILE", dir.path());
            env::set_var("CC_SWITCH_TEST_HOME", dir.path());

            Self {
                dir,
                original_home,
                original_userprofile,
                original_test_home,
            }
        }
    }

    impl Drop for TempHome {
        fn drop(&mut self) {
            match &self.original_home {
                Some(value) => env::set_var("HOME", value),
                None => env::remove_var("HOME"),
            }

            match &self.original_userprofile {
                Some(value) => env::set_var("USERPROFILE", value),
                None => env::remove_var("USERPROFILE"),
            }

            match &self.original_test_home {
                Some(value) => env::set_var("CC_SWITCH_TEST_HOME", value),
                None => env::remove_var("CC_SWITCH_TEST_HOME"),
            }
        }
    }

    #[tokio::test]
    #[serial]
    #[cfg(any(target_os = "macos", windows))]
    async fn claude_desktop_takeover_is_independent_and_restores_on_exit() {
        let _home = TempHome::new();
        let previous = crate::settings::get_settings();
        crate::settings::update_settings(crate::settings::AppSettings::default()).unwrap();
        let db = Arc::new(Database::memory().unwrap());
        let mut provider = crate::provider::Provider::with_id(
            "desktop-fixture".into(),
            "Fixture".into(),
            json!({"env":{"ANTHROPIC_BASE_URL":"https://synthetic.invalid/v1","ANTHROPIC_AUTH_TOKEN":"synthetic-key"}}),
            None,
        );
        provider.meta = Some(ProviderMeta {
            api_format: Some("openai_chat".into()),
            claude_desktop_mode: Some(crate::provider::ClaudeDesktopMode::Proxy),
            claude_desktop_model_routes: std::collections::HashMap::from([(
                "claude-sonnet-5".into(),
                crate::provider::ClaudeDesktopModelRoute {
                    model: "synthetic-model".into(),
                    label_override: Some("Synthetic".into()),
                    supports_1m: None,
                },
            )]),
            ..Default::default()
        });
        db.save_provider("claude-desktop", &provider).unwrap();
        db.set_current_provider("claude-desktop", &provider.id)
            .unwrap();
        crate::settings::set_current_provider(&AppType::ClaudeDesktop, Some(&provider.id)).unwrap();
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        drop(listener);
        db.update_proxy_config(crate::proxy::types::ProxyConfig {
            listen_port: port,
            ..Default::default()
        })
        .await
        .unwrap();
        let service = ProxyService::new(db.clone());
        service
            .set_takeover_for_app("claude-desktop", true)
            .await
            .unwrap();
        assert!(service.get_takeover_status().await.unwrap().claude_desktop);
        let mut codex = db.get_proxy_config_for_app("codex").await.unwrap();
        codex.enabled = true;
        db.update_proxy_config_for_app(codex).await.unwrap();
        let token = crate::claude_desktop_config::get_or_create_gateway_token(&db).unwrap();
        let url = format!("http://127.0.0.1:{port}/claude-desktop/v1/models");
        let client = reqwest::Client::builder().no_proxy().build().unwrap();
        assert!(client
            .get(&url)
            .bearer_auth(&token)
            .send()
            .await
            .unwrap()
            .status()
            .is_success());
        service
            .set_takeover_for_app("claude-desktop", false)
            .await
            .unwrap();
        let status = service.get_takeover_status().await.unwrap();
        assert!(!status.claude_desktop);
        assert!(status.codex);
        assert!(service.is_running().await);
        assert!(!client
            .get(&url)
            .bearer_auth(&token)
            .send()
            .await
            .unwrap()
            .status()
            .is_success());
        assert!(!crate::claude_desktop_config::routing_applied(&db).unwrap());
        service
            .set_takeover_for_app("claude-desktop", true)
            .await
            .unwrap();
        let profile_path =
            crate::claude_desktop_config::profile_configuration_paths().unwrap()[2].clone();
        let external = serde_json::to_vec(&json!({"inferenceGatewayBaseUrl":"https://external.invalid/v1","inferenceGatewayApiKey":"synthetic-external"})).unwrap();
        std::fs::write(&profile_path, &external).unwrap();
        service
            .set_takeover_for_app("claude-desktop", false)
            .await
            .unwrap();
        assert_eq!(std::fs::read(&profile_path).unwrap(), external);
        service
            .set_takeover_for_app("claude-desktop", true)
            .await
            .unwrap();
        service.stop_with_restore_keep_state().await.unwrap();
        assert!(crate::claude_desktop_config::routing_enabled(&db).unwrap());
        assert!(!crate::claude_desktop_config::routing_applied(&db).unwrap());
        service
            .set_takeover_for_app("claude-desktop", true)
            .await
            .unwrap();
        assert!(service.get_takeover_status().await.unwrap().claude_desktop);
        service.stop_with_restore().await.unwrap();
        assert!(!crate::claude_desktop_config::routing_enabled(&db).unwrap());
        crate::settings::update_settings(previous).unwrap();
    }

    #[tokio::test]
    #[serial]
    async fn native_recovery_leaves_another_managers_client_untouched() {
        let home = TempHome::new();
        let previous = crate::settings::get_settings();
        crate::settings::update_settings(crate::settings::AppSettings::default()).unwrap();
        let db =
            Arc::new(Database::init_native_at(&home.dir.path().join("data/varyai.db")).unwrap());
        let codex = home.dir.path().join(".codex/config.toml");
        std::fs::create_dir_all(codex.parent().unwrap()).unwrap();
        let foreign = "model_provider = \"cc-switch-official\"\n[model_providers.cc-switch-official]\nname = \"Synthetic external owner\"\nbase_url = \"http://127.0.0.1:0/v1\"\nwire_api = \"responses\"\n";
        std::fs::write(&codex, foreign).unwrap();
        let claude = home.dir.path().join(".claude/settings.json");
        std::fs::create_dir_all(claude.parent().unwrap()).unwrap();
        std::fs::write(&claude, r#"{"env":{"ANTHROPIC_API_KEY":"PROXY_MANAGED"}}"#).unwrap();
        let own = r#"{"env":{"ANTHROPIC_API_KEY":"synthetic-owned-key"}}"#;
        db.save_live_backup("claude", own).await.unwrap();
        ProxyService::new(db).recover_from_crash().await.unwrap();
        assert_eq!(std::fs::read_to_string(codex).unwrap(), foreign);
        let restored: Value =
            serde_json::from_str(&std::fs::read_to_string(claude).unwrap()).unwrap();
        assert_eq!(restored["env"]["ANTHROPIC_API_KEY"], "synthetic-owned-key");
        crate::settings::update_settings(previous).unwrap();
    }

    #[tokio::test]
    #[serial]
    async fn uninitialized_clients_return_setup_guidance_without_starting_the_gateway() {
        let _home = TempHome::new();
        let previous = crate::settings::get_settings();
        crate::settings::update_settings(crate::settings::AppSettings::default()).unwrap();
        let db = Arc::new(Database::memory().unwrap());
        use_ephemeral_proxy_port(&db).await;
        let service = ProxyService::new(db.clone());
        for app in ["claude", "codex", "gemini", "grokbuild"] {
            assert_eq!(
                service.set_takeover_for_app(app, true).await.unwrap_err(),
                "proxy.takeover.setupRequired"
            );
            assert!(!service.is_running().await);
            assert!(!db.get_proxy_config_for_app(app).await.unwrap().enabled);
            assert!(db.get_live_backup(app).await.unwrap().is_none());
        }
        crate::settings::update_settings(previous).unwrap();
    }

    fn assert_env_str(env: &Map<String, Value>, key: &str, expected: Option<&str>) {
        assert_eq!(env.get(key).and_then(|value| value.as_str()), expected);
    }

    #[tokio::test]
    #[serial]
    async fn disabling_desktop_routing_clears_only_its_active_target_after_main_merge(
    ) -> Result<(), Box<dyn std::error::Error>> {
        let _home = TempHome::new();
        let db = Arc::new(Database::memory()?);
        let service = ProxyService::new(db.clone());
        let server = ProxyServer::new(
            ProxyConfig {
                listen_port: 0,
                ..Default::default()
            },
            db,
            None,
        )
        .with_restoration_gateway(
            crate::proxy::security::http_restoration::RestorationGateway::new_default(),
        );
        server
            .set_active_target("claude-desktop", "synthetic-desktop", "Synthetic Desktop")
            .await;
        server
            .set_active_target("codex", "synthetic-codex", "Synthetic Codex")
            .await;
        *service.server.write().await = Some(server);

        assert!(
            service
                .set_takeover_for_app("claude-desktop", false)
                .await
                .is_ok(),
            "desktop_disable_rejected"
        );
        assert!(
            service
                .set_takeover_for_app("claude-desktop", false)
                .await
                .is_ok(),
            "desktop_disable_not_idempotent"
        );
        let guard = service.server.read().await;
        let server = guard.as_ref().ok_or("synthetic_server_missing")?;
        let status = server.get_status().await;
        assert_eq!(status.active_targets.len(), 1, "active_target_count");
        assert!(
            status.active_targets.iter().all(|target| {
                target.app_type == "codex" && target.provider_id == "synthetic-codex"
            }),
            "unrelated_target_changed"
        );
        assert!(!status.running, "fixture_started_listener");
        Ok(())
    }

    async fn use_ephemeral_proxy_port(db: &Arc<Database>) {
        let mut proxy_config = db.get_proxy_config().await.expect("get test proxy config");
        proxy_config.listen_port = 0;
        db.update_proxy_config(proxy_config)
            .await
            .expect("set test proxy config to an ephemeral port");
    }

    #[tokio::test]
    #[serial]
    #[cfg(target_os = "macos")]
    async fn desktop_model_visibility_survives_refresh_resume_and_reapply(
    ) -> Result<(), Box<dyn std::error::Error>> {
        use super::super::{
            agent_connections::{self, ModelVisibility},
            routing_upstreams::{RoutingUpstream, UpstreamSource},
        };
        let _home = TempHome::new();
        crate::settings::reload_settings()?;
        let db = Arc::new(Database::memory()?);
        use_ephemeral_proxy_port(&db).await;
        let mut upstream = RoutingUpstream {
            notes: None,
            icon: None,
            transport: None,
            schema_version: 1,
            preset_id: None,
            region: None,
            codex_settings: None,
            id: uuid::Uuid::new_v4().to_string(),
            name: "Synthetic provider".into(),
            revision: 0,
            has_api_key: false,
            enabled: true,
            source: UpstreamSource::Api {
                catalog: vec![],
                mode: crate::services::codex_provider::ModelMode::Picked,
                groups_only: false,
                base_url: "https://synthetic.invalid/v1".into(),
                api_key: Some("synthetic-only".into()),
                api_format: "openai_responses".into(),
                models: vec![json!({"model":"first"}), json!({"model":"second"})],
                auth_type: None,
            },
        };
        upstream = db.save_routing_upstream(upstream)?;
        let service = ProxyService::new(db.clone());
        let info = service.start().await?;
        let menu = service
            .intent_runtime
            .global_snapshot()?
            .ok_or("missing menu")?;
        let catalog = agent_connections::models(&menu);
        assert_eq!(catalog.len(), 2);
        let manager = &service.agent_connections;
        let origin = format!("http://127.0.0.1:{}", info.port);
        let receipt = manager.build("claude-desktop", &menu, &origin, &catalog[0].id)?;
        manager.install(receipt.clone())?;
        service.intent_runtime.connections.install(&receipt)?;
        let policy = ModelVisibility {
            only: true,
            ids: vec![catalog[0].id.clone()],
            order: vec![],
        };
        let receipt = manager
            .set_model_visibility("claude-desktop", &policy, &menu, &origin)?
            .ok_or("missing receipt")?;
        assert_eq!(receipt.model_map.len(), 2);
        assert_eq!(
            receipt
                .model_map
                .get(&crate::claude_desktop_config::shared_plain_model_name(
                    &catalog[1].id
                )),
            Some(&catalog[1].id)
        );
        assert_eq!(
            receipt
                .visible_models
                .as_ref()
                .ok_or("missing visibility")?
                .iter()
                .collect::<Vec<_>>(),
            vec![&catalog[0].id]
        );
        service.intent_runtime.connections.install(&receipt)?;
        let client = reqwest::Client::builder().no_proxy().build()?;
        let response: Value = client
            .get(format!("{origin}/connections/claude-desktop/v1/models"))
            .bearer_auth(&receipt.token)
            .send()
            .await?
            .json()
            .await?;
        assert_eq!(
            response["data"].as_array().ok_or("missing models")?.len(),
            1
        );
        assert!(receipt
            .model_map
            .contains_key(response["data"][0]["id"].as_str().ok_or("missing wire")?));
        // Locate the profile from the owned receipt instead of relying on a product-specific ID.
        let files = serde_json::to_value(&receipt)?;
        let path = files["files"]
            .as_array()
            .ok_or("missing files")?
            .iter()
            .find(|file| file["installed"].get("inferenceModels").is_some())
            .and_then(|file| file["path"].as_str())
            .ok_or("missing profile")?;
        let profile = std::path::PathBuf::from(path);
        let read_profile = || -> Result<Value, Box<dyn std::error::Error>> {
            Ok(serde_json::from_slice(&std::fs::read(&profile)?)?)
        };
        assert_eq!(
            read_profile()?["inferenceModels"]
                .as_array()
                .ok_or("missing inference models")?
                .len(),
            1
        );
        assert_eq!(agent_connections::models(&menu).len(), 2);
        if let UpstreamSource::Api { models, .. } = &mut upstream.source {
            models.push(json!({"model":"new-model"}));
        }
        db.save_routing_upstream(upstream)?;
        service.refresh_global_routing().await?;
        service.sync_shared_agent_catalogs().await;
        assert_eq!(
            manager
                .load("claude-desktop")?
                .ok_or("missing receipt")?
                .visible_models
                .as_ref()
                .ok_or("missing visibility")?
                .len(),
            1
        );
        let current = service
            .intent_runtime
            .global_snapshot()?
            .ok_or("missing menu")?;
        assert_eq!(agent_connections::models(&current).len(), 3);
        service.stop().await?;
        assert!(
            manager
                .load("claude-desktop")?
                .ok_or("missing receipt")?
                .suspended
        );
        service.start().await?;
        service.sync_shared_agent_catalogs().await;
        assert_eq!(
            manager
                .load("claude-desktop")?
                .ok_or("missing receipt")?
                .visible_models
                .as_ref()
                .ok_or("missing visibility")?
                .len(),
            1
        );
        service.reapply_agent_connection("claude-desktop").await?;
        let active_port = service.get_status().await?.port;
        let catalog_url =
            format!("http://127.0.0.1:{active_port}/connections/claude-desktop/v1/models");
        assert_eq!(
            client
                .get(&catalog_url)
                .bearer_auth(&receipt.token)
                .send()
                .await?
                .status(),
            reqwest::StatusCode::OK
        );
        assert_eq!(
            manager
                .load("claude-desktop")?
                .ok_or("missing receipt")?
                .visible_models
                .as_ref()
                .ok_or("missing visibility")?
                .len(),
            1
        );
        let menu = service
            .intent_runtime
            .global_snapshot()?
            .ok_or("missing menu")?;
        let hidden = ModelVisibility {
            only: true,
            ids: vec![],
            order: vec![],
        };
        let receipt = manager
            .set_model_visibility("claude-desktop", &hidden, &menu, &origin)?
            .ok_or("missing receipt")?;
        service.intent_runtime.connections.install(&receipt)?;
        assert_eq!(read_profile()?["inferenceModels"], json!([]));
        let port = service.get_status().await?.port;
        let response: Value = client
            .get(format!(
                "http://127.0.0.1:{port}/connections/claude-desktop/v1/models"
            ))
            .bearer_auth(&receipt.token)
            .send()
            .await?
            .json()
            .await?;
        assert_eq!(response["data"], json!([]));
        assert_eq!(receipt.model_map.len(), 3);
        let mut external = read_profile()?;
        external["inferenceProvider"] = json!("external");
        std::fs::write(&profile, serde_json::to_vec(&external)?)?;
        assert!(manager
            .set_model_visibility(
                "claude-desktop",
                &ModelVisibility::default(),
                &menu,
                &origin
            )
            .is_err());
        assert_eq!(manager.model_visibility("claude-desktop")?, hidden);
        assert_eq!(read_profile()?, external);
        external["inferenceProvider"] = json!("gateway");
        std::fs::write(&profile, serde_json::to_vec(&external)?)?;
        service.reapply_agent_connection("claude-desktop").await?;
        manager.disconnect("claude-desktop")?;
        assert_eq!(manager.model_visibility("claude-desktop")?, hidden);
        let retired = receipt.token;
        let receipt = manager.build("claude-desktop", &menu, &origin, &catalog[0].id)?;
        assert!(retired != receipt.token);
        assert_eq!(receipt.visible_models, Some(vec![]));
        manager.install(receipt)?;
        let receipt = manager
            .set_model_visibility(
                "claude-desktop",
                &ModelVisibility::default(),
                &menu,
                &origin,
            )?
            .ok_or("missing receipt")?;
        assert_eq!(receipt.model_map.len(), 3);
        service.stop().await?;
        Ok(())
    }

    #[tokio::test]
    #[serial]
    async fn codex_shared_profile_roundtrip_restores_the_selection_and_owned_receipt(
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        tokio::task::spawn_blocking(|| -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
            use super::super::{
                agent_connections, profile_bundle,
                routing_upstreams::{RoutingUpstream, UpstreamSource},
            };
            let _home = TempHome::new();
            crate::settings::reload_settings()?;
            let db = Arc::new(Database::memory()?);
            futures::executor::block_on(use_ephemeral_proxy_port(&db));
            db.save_routing_upstream(RoutingUpstream {
                notes: None,
                icon: None,
                transport: None,
                schema_version: 1,
                preset_id: None,
                region: None,
                codex_settings: None,
                id: String::new(),
                name: "Profile fixture".into(),
                revision: 0,
                has_api_key: false,
                enabled: true,
                source: UpstreamSource::Api {
                    catalog: vec![],
                    mode: crate::services::codex_provider::ModelMode::Picked,
                    groups_only: false,
                    base_url: "https://synthetic.invalid/v1".into(),
                    api_key: Some("synthetic-profile-secret".into()),
                    api_format: "openai_responses".into(),
                    models: vec![json!({"model":"fixture-a"}), json!({"model":"fixture-b"})],
                    auth_type: None,
                },
            })?;
            let state = crate::store::AppState::new(db);
            let service = &state.proxy_service;
            let info = futures::executor::block_on(service.start())?;
            let menu = service
                .intent_runtime
                .global_snapshot()?
                .ok_or("missing menu")?;
            let models = agent_connections::models(&menu);
            let model_a = &models[0].id;
            let model_b = &models[1].id;
            let origin = format!("http://127.0.0.1:{}", info.port);

            let select = |model: &str| -> Result<(), String> {
                service.intent_client.activate_menu_with_selection(
                    menu.clone(),
                    &format!("{origin}/intent/v1"),
                    None,
                    true,
                    Some(model),
                )?;
                service
                    .agent_connections
                    .set_codex_intent(Some(model), true)
            };
            select(model_a)?;
            assert!(profile_bundle::agents(&state)?
                .iter()
                .any(|agent| agent.app == AppType::Codex && agent.available));
            let saved = profile_bundle::ProfileBundleService::capture(
                &state,
                "Codex shared fixture",
                &["codex".into()],
                None,
            )?;
            let payload: serde_json::Value = serde_json::from_str(&saved.payload)?;
            assert_eq!(
                payload["bundle"]["selections"][0]["connection"]["model"],
                *model_a
            );
            assert!(!saved.payload.contains("synthetic-profile-secret"));
            assert!(!saved.payload.contains("127.0.0.1"));
            assert!(state.db.get_all_providers("codex")?.is_empty());
            let saved_wire: toml::Value =
                std::fs::read_to_string(service.intent_client.config_path())?.parse()?;
            let saved_wire = saved_wire["model"]
                .as_str()
                .ok_or("missing saved wire model")?
                .to_owned();
            select(model_b)?;
            let config = service.intent_client.config_path();
            let before = std::fs::read(config)?;
            let receipt_path = config.with_file_name("intent-routing-client.json");
            let receipt_before = std::fs::read(&receipt_path)?;
            let token = service
                .intent_runtime
                .menu_snapshot()?
                .ok_or("missing active menu")?
                .token
                .clone();
            assert!(!saved.payload.contains(&token));
            let preview = profile_bundle::ProfileBundleService::preview(&state, &saved.id)?;
            assert_eq!(preview.changes[0].current_provider, "Vary AI");
            assert_eq!(preview.changes[0].target_provider, "Vary AI");
            assert_eq!(
                preview.changes[0].current_models,
                vec!["fixture-b · Profile fixture"]
            );
            assert_eq!(
                preview.changes[0].models,
                vec!["fixture-a · Profile fixture"]
            );
            let mut external: toml_edit::DocumentMut = std::fs::read_to_string(config)?.parse()?;
            external["theme"] = toml_edit::value("synthetic-external-edit");
            std::fs::write(config, external.to_string())?;
            assert!(profile_bundle::ProfileBundleService::apply(
                &state,
                &saved.id,
                &preview.revision
            )
            .is_err());
            std::fs::write(config, &before)?;
            let preview = profile_bundle::ProfileBundleService::preview(&state, &saved.id)?;
            let result =
                profile_bundle::ProfileBundleService::apply(&state, &saved.id, &preview.revision)?;
            assert!(result.success);
            assert_eq!(
                service.intent_client.selected_model()?.as_ref(),
                Some(model_a)
            );
            assert_eq!(
                service.agent_connections.codex_intent()?,
                Some(Some(model_a.clone()))
            );
            assert!(service.intent_client.status()?.enabled);
            profile_bundle::ProfileBundleService::undo(
                &state,
                result.undo_id.as_deref().ok_or("missing undo")?,
            )?;
            assert_eq!(
                service.intent_client.selected_model()?.as_ref(),
                Some(model_b)
            );
            assert_eq!(
                service.agent_connections.codex_intent()?,
                Some(Some(model_b.clone()))
            );
            assert!(
                std::fs::read(config)? == before,
                "Codex configuration must be restored"
            );
            assert!(
                std::fs::read(receipt_path)? == receipt_before,
                "Codex ownership receipt must be restored"
            );
            assert!(
                service
                    .intent_runtime
                    .menu_snapshot()?
                    .ok_or("missing restored menu")?
                    .token
                    == token,
                "Codex runtime authority must match the restored receipt"
            );
            assert!(service.intent_client.status()?.enabled);
            assert!(state.db.get_all_providers("codex")?.is_empty());
            // Old bundles captured a native supplier and wire alias even for a shared connection.
            let mut legacy = saved.clone();
            let mut payload: serde_json::Value = serde_json::from_str(&legacy.payload)?;
            let selection = &mut payload["bundle"]["selections"][0];
            selection["connection"] = serde_json::Value::Null;
            selection["providerId"] = json!("synthetic-deleted-legacy-supplier");
            selection["models"] = json!({"model":saved_wire,"model_reasoning_effort":"none"});
            legacy.payload = payload.to_string();
            state.db.save_profile(&legacy)?;
            let preview = profile_bundle::ProfileBundleService::preview(&state, &legacy.id)?;
            assert!(preview.skipped.is_empty());
            assert_eq!(preview.changes[0].target_provider, "Vary AI");
            assert_eq!(
                preview.changes[0].models,
                vec!["fixture-a · Profile fixture"]
            );
            let applied =
                profile_bundle::ProfileBundleService::apply(&state, &legacy.id, &preview.revision)?;
            assert!(applied.success);
            assert_eq!(
                service.intent_client.selected_model()?.as_ref(),
                Some(model_a)
            );
            profile_bundle::ProfileBundleService::undo(
                &state,
                applied.undo_id.as_deref().ok_or("missing legacy undo")?,
            )?;
            assert_eq!(
                service.intent_client.selected_model()?.as_ref(),
                Some(model_b)
            );
            payload["bundle"]["selections"][0]["models"]["model"] =
                json!("synthetic-unregistered-model");
            legacy.payload = payload.to_string();
            state.db.save_profile(&legacy)?;
            let missing = profile_bundle::ProfileBundleService::preview(&state, &legacy.id)?;
            assert!(missing.changes.is_empty());
            assert_eq!(missing.skipped.len(), 1);
            futures::executor::block_on(service.stop())?;
            Ok(())
        })
        .await?
    }
    // Profile commands run on a blocking pool while gateway tasks keep progressing.
    #[tokio::test]
    #[serial]
    async fn shared_catalog_profiles_capture_apply_and_undo_without_legacy_providers(
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        tokio::task::spawn_blocking(|| -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
            use super::super::{
                agent_connections, profile_bundle,
                routing_upstreams::{RoutingUpstream, UpstreamSource},
            };
            let _home = TempHome::new();
            crate::settings::reload_settings()?;
            let db = Arc::new(Database::memory()?);
            futures::executor::block_on(use_ephemeral_proxy_port(&db));
            db.save_routing_upstream(RoutingUpstream {
                notes: None,
                icon: None,
                transport: None,
                schema_version: 1,
                preset_id: None,
                region: None,
                codex_settings: None,
                id: String::new(),
                name: "Profile fixture".into(),
                revision: 0,
                has_api_key: false,
                enabled: true,
                source: UpstreamSource::Api {
                    catalog: vec![],
                    mode: crate::services::codex_provider::ModelMode::Picked,
                    groups_only: false,
                    base_url: "https://synthetic.invalid/v1".into(),
                    api_key: Some("synthetic-profile-secret".into()),
                    api_format: "openai_responses".into(),
                    models: vec![json!({"model":"fixture-a"}), json!({"model":"fixture-b"})],
                    auth_type: None,
                },
            })?;
            let state = crate::store::AppState::new(db);
            let service = &state.proxy_service;
            let info = futures::executor::block_on(service.start())?;
            let menu = service
                .intent_runtime
                .global_snapshot()?
                .ok_or("missing menu")?;
            let models = agent_connections::models(&menu);
            let model_a = &models[0].id;
            let model_b = &models[1].id;
            let origin = format!("http://127.0.0.1:{}", info.port);
            let mut apps = vec![
                "deepseek-harness",
                "gemini",
                "qoder",
                "opencode",
                "openclaw",
                "hermes",
                "pi",
                "workbuddy",
                "workbuddy-ai",
            ];
            if !cfg!(target_os = "linux") {
                apps.push("claude-desktop");
            }
            for app in &apps {
                assert!(state.db.get_all_providers(app)?.is_empty());
                let receipt = service
                    .agent_connections
                    .build(app, &menu, &origin, model_a)?;
                service.agent_connections.install(receipt.clone())?;
                service.intent_runtime.connections.install(&receipt)?;
                assert!(
                    profile_bundle::agents(&state)?
                        .iter()
                        .any(|agent| agent.app.as_str() == *app && agent.available),
                    "shared connection must be selectable: {app}"
                );
            }
            let visibility = |id: &str| agent_connections::ModelVisibility {
                only: true,
                ids: vec![id.into()],
                order: vec![],
            };
            if apps.contains(&"claude-desktop") {
                service.agent_connections.set_model_visibility(
                    "claude-desktop",
                    &visibility(model_a),
                    &menu,
                    &origin,
                )?;
            }
            let saved = profile_bundle::ProfileBundleService::capture(
                &state,
                "Shared fixture",
                &apps.iter().map(|app| (*app).into()).collect::<Vec<_>>(),
                None,
            )?;
            assert!(!saved.payload.contains("synthetic-profile-secret"));
            assert!(!saved.payload.contains("127.0.0.1"));
            for app in &apps {
                let receipt = service
                    .agent_connections
                    .update(app, &menu, &origin, Some(model_b))?
                    .ok_or("missing receipt")?;
                assert!(!saved.payload.contains(&receipt.token));
                service.intent_runtime.connections.install(&receipt)?;
            }
            if apps.contains(&"claude-desktop") {
                service.agent_connections.set_model_visibility(
                    "claude-desktop",
                    &visibility(model_b),
                    &menu,
                    &origin,
                )?;
            }
            let preview = profile_bundle::ProfileBundleService::preview(&state, &saved.id)?;
            assert_eq!(preview.changes.len(), apps.len());
            let harness_path = crate::services::agent_clients::config_path("deepseek-harness")?;
            let live = std::fs::read_to_string(&harness_path)?;
            std::fs::write(&harness_path, format!("# Synthetic external edit\n{live}"))?;
            assert!(profile_bundle::ProfileBundleService::apply(
                &state,
                &saved.id,
                &preview.revision
            )
            .is_err());
            let preview = profile_bundle::ProfileBundleService::preview(&state, &saved.id)?;
            let result =
                profile_bundle::ProfileBundleService::apply(&state, &saved.id, &preview.revision)?;
            assert!(result.success);
            for app in &apps {
                assert_eq!(
                    service
                        .agent_connections
                        .load(app)?
                        .ok_or("missing receipt")?
                        .model,
                    *model_a
                );
                assert!(service.intent_runtime.connections.active(app));
                assert!(state.db.get_all_providers(app)?.is_empty());
            }
            if apps.contains(&"claude-desktop") {
                assert_eq!(
                    service
                        .agent_connections
                        .model_visibility("claude-desktop")?,
                    visibility(model_a)
                );
            }
            profile_bundle::ProfileBundleService::undo(
                &state,
                result.undo_id.as_deref().ok_or("missing undo")?,
            )?;
            for app in &apps {
                if *app != "claude-desktop" {
                    assert_eq!(
                        service
                            .agent_connections
                            .load(app)?
                            .ok_or("missing receipt")?
                            .model,
                        *model_b,
                        "restored starting model for {app}"
                    );
                }
                assert!(service.agent_connections.status(app)?.configured);
            }
            if apps.contains(&"claude-desktop") {
                assert_eq!(
                    service
                        .agent_connections
                        .model_visibility("claude-desktop")?,
                    visibility(model_b)
                );
            }
            service.agent_connections.disconnect("deepseek-harness")?;
            service
                .intent_runtime
                .connections
                .revoke("deepseek-harness", "test");
            let preview = profile_bundle::ProfileBundleService::preview(&state, &saved.id)?;
            let restored =
                profile_bundle::ProfileBundleService::apply(&state, &saved.id, &preview.revision)?;
            assert!(restored.success);
            assert!(state.db.get_all_providers("deepseek-harness")?.is_empty());
            assert!(service
                .intent_runtime
                .connections
                .active("deepseek-harness"));
            profile_bundle::ProfileBundleService::undo(
                &state,
                restored.undo_id.as_deref().ok_or("missing undo")?,
            )?;
            assert!(service
                .agent_connections
                .load("deepseek-harness")?
                .is_none());
            assert!(!service
                .intent_runtime
                .connections
                .active("deepseek-harness"));
            let mut upstream = state.db.list_routing_upstreams()?.remove(0);
            upstream.enabled = false;
            state.db.save_routing_upstream(upstream)?;
            futures::executor::block_on(service.refresh_global_routing())?;
            let missing = profile_bundle::ProfileBundleService::preview(&state, &saved.id)?;
            assert!(missing.changes.is_empty());
            assert_eq!(missing.skipped.len(), apps.len());
            futures::executor::block_on(service.stop())?;
            Ok(())
        })
        .await?
    }

    #[tokio::test]
    #[serial]
    async fn shared_agents_suspend_resume_and_restore_without_legacy_provider_projection() {
        use super::super::{
            agent_connections,
            routing_upstreams::{RoutingUpstream, UpstreamSource},
        };
        let _home = TempHome::new();
        crate::settings::reload_settings().expect("isolated settings");
        let db = Arc::new(Database::memory().expect("database"));
        use_ephemeral_proxy_port(&db).await;
        db.save_routing_upstream(RoutingUpstream {
            notes: None,
            icon: None,
            transport: None,
            schema_version: 1,
            preset_id: None,
            region: None,
            codex_settings: None,
            id: uuid::Uuid::new_v4().to_string(),
            name: "Synthetic shared".into(),
            revision: 0,
            has_api_key: false,
            enabled: true,
            source: UpstreamSource::Api {
                catalog: vec![],
                mode: crate::services::codex_provider::ModelMode::Picked,
                groups_only: false,
                base_url: "https://synthetic.invalid/v1".into(),
                api_key: Some("synthetic-only".into()),
                api_format: "openai_responses".into(),
                models: vec![
                    json!({"model":"synthetic","contextWindow":1_000_000}),
                    json!({"model":"synthetic-second"}),
                ],
                auth_type: None,
            },
        })
        .expect("global provider");
        let state = crate::store::AppState::new(db.clone());
        let service = &state.proxy_service;
        let original = r#"{"env":{"USER_SETTING":"keep"},"theme":"light"}"#;
        let path = crate::config::get_claude_settings_path();
        std::fs::create_dir_all(path.parent().expect("parent")).expect("directory");
        std::fs::write(&path, original).expect("original config");
        let info = service.start().await.expect("gateway");
        let menu = service
            .intent_runtime
            .global_snapshot()
            .expect("snapshot")
            .expect("menu");
        let alias = menu.default_model.clone().expect("default");
        let receipt = agent_connections::build(
            "claude",
            &menu,
            &format!("http://127.0.0.1:{}", info.port),
            &alias,
        )
        .expect("projection");
        service
            .agent_connections
            .install(receipt.clone())
            .expect("install");
        service
            .intent_runtime
            .connections
            .install(&receipt)
            .expect("auth");
        for app in ["kimi", "qwen"] {
            let receipt = service
                .agent_connections
                .build(
                    app,
                    &menu,
                    &format!("http://127.0.0.1:{}", info.port),
                    &alias,
                )
                .expect("native projection");
            let chosen = receipt
                .model_map
                .iter()
                .find(|(_, id)| **id != alias)
                .map(|(name, _)| name.clone())
                .expect("second model");
            service
                .agent_connections
                .install(receipt.clone())
                .expect("native install");
            service
                .intent_runtime
                .connections
                .install(&receipt)
                .expect("native auth");
            let path = super::super::agent_clients::config_path(app).expect("native path");
            let mut doc = super::super::agent_clients::Document::read(app, &path)
                .expect("native configuration");
            let selection = if app == "kimi" {
                json!(chosen)
            } else {
                let mut selection = doc.selection(app);
                selection["model"] = json!(chosen);
                selection
            };
            doc.set_selection(app, &selection)
                .expect("native model switch");
            doc.write(&path).expect("persist native choice");
            let mut upstream = db.list_routing_upstreams().expect("upstreams").remove(0);
            if let UpstreamSource::Api { models, .. } = &mut upstream.source {
                models.push(json!({"model":format!("new-{app}")}));
            }
            db.save_routing_upstream(upstream).expect("catalog update");
            service
                .refresh_global_routing()
                .await
                .expect("refresh menu");
            service.sync_shared_agent_catalogs().await;
            assert!(
                service
                    .agent_connections
                    .status(app)
                    .expect("status")
                    .configured
            );
            assert!(service.intent_runtime.connections.active(app));
            assert_eq!(
                super::super::agent_clients::Document::read(app, &path)
                    .expect("updated configuration")
                    .selection(app),
                selection
            );
            assert!(std::fs::read_to_string(&path)
                .expect("updated catalog")
                .contains(&format!("new-{app}")));
        }
        assert!(service.set_takeover_for_app("claude", true).await.is_err());
        service.stop().await.expect("suspend without deadlock");
        assert_eq!(std::fs::read_to_string(&path).expect("restored"), original);
        assert!(
            service
                .agent_connections
                .load("claude")
                .expect("receipt")
                .expect("desired")
                .suspended
        );
        let changed = r#"{"env":{"USER_SETTING":"new"},"theme":"dark"}"#;
        std::fs::write(&path, changed).expect("edit while suspended");
        crate::restore_proxy_state_on_startup(&state).await;
        assert!(
            service
                .agent_connections
                .status("claude")
                .expect("status")
                .configured
        );
        assert!(service.intent_runtime.connections.active("claude"));
        service.stop_with_restore().await.expect("explicit restore");
        assert_eq!(std::fs::read_to_string(&path).expect("restored"), changed);
        assert!(!service.agent_connections.owns("claude"));
        assert!(db
            .get_all_providers("claude")
            .expect("providers")
            .is_empty());
    }

    #[tokio::test]
    #[serial]
    async fn explicit_agent_reapply_preserves_external_settings_and_does_not_require_a_live_runtime(
    ) -> Result<(), Box<dyn std::error::Error>> {
        use super::super::{
            agent_connections,
            routing_upstreams::{RoutingUpstream, UpstreamSource},
        };
        let _home = TempHome::new();
        crate::settings::reload_settings()?;
        let db = Arc::new(Database::memory()?);
        use_ephemeral_proxy_port(&db).await;
        let upstream = db.save_routing_upstream(RoutingUpstream {
            notes: None,
            icon: None,
            transport: None,
            schema_version: 1,
            preset_id: None,
            region: None,
            codex_settings: None,
            id: String::new(),
            name: "Synthetic".into(),
            revision: 0,
            has_api_key: false,
            enabled: true,
            source: UpstreamSource::Api {
                catalog: vec![],
                mode: crate::services::codex_provider::ModelMode::Picked,
                groups_only: false,
                base_url: "https://synthetic.example/v1".into(),
                api_key: Some("synthetic-reapply-fixture".into()),
                api_format: "openai_responses".into(),
                models: vec![json!({"model":"synthetic-model"})],
                auth_type: None,
            },
        })?;
        let service = ProxyService::new(db.clone());
        let info = service.start().await?;
        service.refresh_global_routing().await?;
        let menu = service.intent_runtime.global_snapshot()?.ok_or("menu")?;
        let model = menu.default_model.clone().ok_or("default model")?;
        let path = crate::config::get_claude_settings_path();
        std::fs::create_dir_all(path.parent().ok_or("parent")?)?;
        std::fs::write(&path, r#"{"env":{"USER_SETTING":"original"}}"#)?;
        let receipt = agent_connections::build(
            "claude",
            &menu,
            &format!("http://127.0.0.1:{}", info.port),
            &model,
        )?;
        service.agent_connections.install(receipt)?;
        let mut edited: Value = serde_json::from_str(&std::fs::read_to_string(&path)?)?;
        edited["env"]["ANTHROPIC_MODEL"] = json!("external-choice");
        edited["env"]["ANTHROPIC_BASE_URL"] = json!("https://synthetic-external.invalid");
        edited["env"]["USER_SETTING"] = json!("keep-external");
        std::fs::write(&path, edited.to_string())?;
        // Passive refresh silently merges external changes back instead of
        // surfacing a conflict.
        service
            .agent_connections
            .refresh("claude", &menu, "http://127.0.0.1:1234")
            .map_err(|error| format!("synthetic Claude passive refresh: {error}"))?;
        assert!(service.agent_connections.status("claude")?.configured);
        service
            .reapply_agent_connection("claude")
            .await
            .map_err(|error| format!("synthetic Claude reapply: {error}"))?;
        assert!(service.agent_connections.status("claude")?.configured);
        assert!(service.intent_runtime.connections.active("claude"));
        service
            .agent_connections
            .disconnect("claude")
            .map_err(|error| format!("synthetic Claude disconnect: {error}"))?;
        let restored: Value = serde_json::from_str(&std::fs::read_to_string(&path)?)?;
        assert_eq!(restored["env"]["ANTHROPIC_MODEL"], "external-choice");
        assert_eq!(restored["env"]["USER_SETTING"], "keep-external");

        let codex = service.intent_client.config_path().to_owned();
        std::fs::create_dir_all(codex.parent().ok_or("parent")?)?;
        std::fs::write(&codex, "model='original'\nmodel_provider='external'\n")?;
        let auth = codex.parent().ok_or("parent")?.join("auth.json");
        std::fs::write(&auth, r#"{"auth_mode":"headers","fixture":"unchanged"}"#)?;
        let auth_before = std::fs::read(&auth)?;
        service
            .connect_codex_agent(true, false, Some(model.clone()))
            .await?;
        service
            .agent_connections
            .set_codex_intent(Some(&model), true)?;
        let codex_home = codex.parent().ok_or("fixture home")?;
        let sessions = codex_home.join("sessions");
        std::fs::create_dir_all(&sessions)?;
        let rollout = sessions.join("rollout-synthetic-reapply-chat.jsonl");
        let history = json!({"type":"session_meta","payload":{"id":"synthetic-reapply-chat","model_provider":"varyai"}}).to_string();
        std::fs::write(&rollout, &history)?;
        let thread_db = rusqlite::Connection::open(codex_home.join("state_5.sqlite"))?;
        thread_db.execute("CREATE TABLE threads (id TEXT PRIMARY KEY, rollout_path TEXT NOT NULL, model_provider TEXT NOT NULL)", [])?;
        thread_db.execute(
            "INSERT INTO threads VALUES (?1, ?2, ?3)",
            rusqlite::params![
                "synthetic-reapply-chat",
                rollout.to_string_lossy(),
                "varyai"
            ],
        )?;
        service.intent_runtime.clear_menu();
        assert!(service.intent_client.status()?.configuration_owned);
        service
            .reapply_agent_connection("codex")
            .await
            .map_err(|error| format!("synthetic Codex reapply: {error}"))?;
        assert!(service.intent_client.status()?.enabled);
        assert_eq!(std::fs::read_to_string(&rollout)?, history);
        let mut edited: toml_edit::DocumentMut = std::fs::read_to_string(&codex)?.parse()?;
        edited["model_provider"] = toml_edit::value("external");
        edited["model"] = toml_edit::value("external-choice");
        edited["theme"] = toml_edit::value("keep-external");
        std::fs::write(&codex, edited.to_string())?;
        assert!(!service.intent_client.status()?.configuration_owned);
        service
            .connect_codex_agent(true, false, Some(model.clone()))
            .await
            .map_err(|error| format!("synthetic Codex explicit reconnect: {error}"))?;
        assert!(service.intent_client.status()?.configuration_owned);
        service
            .reapply_agent_connection("codex")
            .await
            .map_err(|error| format!("synthetic Codex reapply: {error}"))?;
        assert!(service.intent_client.status()?.enabled);
        assert_eq!(std::fs::read(&auth)?, auth_before);
        assert_eq!(std::fs::read_to_string(&rollout)?, history);

        let mut disabled = upstream;
        disabled.enabled = false;
        db.save_routing_upstream(disabled)?;
        let before = std::fs::read(&codex)?;
        assert_eq!(
            service
                .reapply_agent_connection("codex")
                .await
                .err()
                .as_deref(),
            Some(agent_connections::EMPTY)
        );
        assert_eq!(std::fs::read(&codex)?, before);
        std::fs::OpenOptions::new()
            .write(true)
            .open(&rollout)?
            .set_times(std::fs::FileTimes::new().set_modified(
                std::time::SystemTime::now() - std::time::Duration::from_secs(120),
            ))?;
        service.stop_with_restore().await?;
        let restored: toml::Value = std::fs::read_to_string(&codex)?.parse()?;
        assert_eq!(restored["model"].as_str(), Some("external-choice"));
        assert_eq!(restored["model_provider"].as_str(), Some("external"));
        assert_eq!(restored["theme"].as_str(), Some("keep-external"));
        assert_eq!(std::fs::read(&auth)?, auth_before);
        let restored_provider: String = thread_db.query_row(
            "SELECT model_provider FROM threads WHERE id = ?1",
            ["synthetic-reapply-chat"],
            |row| row.get(0),
        )?;
        assert_eq!(restored_provider, "external");
        Ok(())
    }

    fn synthetic_codex_menu() -> Arc<crate::proxy::intent::Menu> {
        let group = serde_json::from_value(json!({
            "id":"fixture", "name":"Fixture", "revision":0,"client":"codex","enabled":false,
            "members":[{"id":"member","providerId":"fixture","modelId":"fixture-model"}],
            "defaultMemberId":"member", "fallbackMemberIds":[], "intentRecognitionEnabled":false,
            "classifierTarget":null,"classificationBudgetMs":2000,"rules":[]
        }))
        .expect("group");
        Arc::new(crate::proxy::intent::Menu {
            models: Default::default(),
            default_model: None,
            omitted_entries: 0,
            context_settings: Default::default(),
            token: "synthetic-local-token".into(),
            groups: std::collections::HashMap::from([(
                "vary-auto/fixture".into(),
                Arc::new(crate::proxy::intent::Session {
                    group,
                    targets: Vec::new(),
                    classifier: None,
                    client: reqwest::Client::builder()
                        .no_proxy()
                        .build()
                        .expect("client"),
                    created: std::time::Instant::now(),
                    bindings: Arc::default(),
                }),
            )]),
        })
    }

    fn native_lifecycle_fixture(
        config_text: &str,
        auth: serde_json::Value,
    ) -> (TempDir, ProxyService, std::path::PathBuf) {
        let dir = tempfile::tempdir().expect("fixture directory");
        let config = dir.path().join("config.toml");
        std::fs::write(&config, config_text).expect("synthetic config");
        std::fs::write(dir.path().join("auth.json"), auth.to_string()).expect("synthetic auth");
        let mut service = ProxyService::new_with_codex_oauth_manager(
            Arc::new(Database::memory().expect("fixture database")),
            Arc::new(CodexOAuthManager::new(dir.path().join("manager"))),
        );
        service.intent_client = Arc::new(super::super::intent_routing::client::Manager::new(
            config.clone(),
            dir.path().join("receipt.json"),
            service.intent_runtime.clone(),
        ));
        service.native_checkpoint_key = dir.path().join("checkpoint.key");
        (dir, service, config)
    }

    #[tokio::test]
    #[serial]
    async fn disconnected_codex_identity_does_not_enable_routing_on_startup(
    ) -> Result<(), Box<dyn std::error::Error>> {
        let _home = TempHome::new();
        crate::settings::reload_settings()?;
        let db = Arc::new(Database::memory()?);
        use_ephemeral_proxy_port(&db).await;
        let state = crate::store::AppState::new(db);
        let service = &state.proxy_service;
        let config = service.intent_client.config_path();
        std::fs::create_dir_all(config.parent().ok_or("fixture parent")?)?;
        std::fs::write(config, "model='original'\n")?;
        let info = service.start().await?;
        service
            .activate_codex_groups(
                synthetic_codex_menu(),
                format!("http://127.0.0.1:{}/intent/v1", info.port),
            )
            .await?;
        let chosen = service
            .intent_client
            .selected_model()?
            .ok_or("fixture selected model")?;
        service
            .agent_connections
            .set_codex_intent(Some(&chosen), true)?;
        service.disconnect_codex_agent().await?;
        service.agent_connections.set_codex_intent(None, false)?;
        assert_eq!(service.agent_connections.codex_intent()?, None);
        assert_eq!(
            service
                .agent_connections
                .remembered_model("codex")
                .as_deref(),
            Some(chosen.as_str())
        );
        service.stop().await?;
        crate::restore_proxy_state_on_startup(&state).await;
        assert!(!service.is_running().await);
        assert!(!service.intent_runtime.menu_active());
        assert!(!service.intent_client.status()?.enabled);
        Ok(())
    }

    fn native_lifecycle_auth(user: &str, token: &str) -> Value {
        json!({
            "auth_mode":"chatgpt",
            "tokens": {
                "access_token":token,
                "account_id":"synthetic-workspace",
                "id_token":crate::codex_config::test_codex_id_token(user)
            }
        })
    }

    struct NativeTestEnvironment(Vec<(&'static str, Option<std::ffi::OsString>)>);

    impl NativeTestEnvironment {
        fn isolated() -> Self {
            Self(
                [
                    "CODEX_HOME",
                    "OPENAI_BASE_URL",
                    "OPENAI_API_KEY",
                    "CODEX_API_KEY",
                ]
                .into_iter()
                .map(|key| {
                    let previous = env::var_os(key);
                    env::remove_var(key);
                    (key, previous)
                })
                .collect(),
            )
        }
    }

    impl Drop for NativeTestEnvironment {
        fn drop(&mut self) {
            for (key, previous) in &self.0 {
                match previous {
                    Some(value) => env::set_var(key, value),
                    None => env::remove_var(key),
                }
            }
        }
    }

    #[test]
    fn native_codex_url_uses_only_explicit_loopback_origin() {
        for base in [
            "https://127.0.0.1:32123/intent/v1",
            "http://example.test:32123/intent/v1",
            "http://user:password@127.0.0.1:32123/intent/v1",
            "http://127.0.0.1:32123/intent/v1?token=synthetic",
            "http://127.0.0.1:32123/intent/v1#fragment",
            "http://127.0.0.1/intent/v1",
            "http://127.0.0.1:0/intent/v1",
            "http://127.0.0.1:32123/not-intent",
        ] {
            assert!(ProxyService::native_codex_url(base).is_none());
        }
        assert_eq!(
            ProxyService::native_codex_url("http://127.0.0.1:32123/intent/v1").as_deref(),
            Some("http://127.0.0.1:32123/backend-api/codex")
        );
    }

    #[tokio::test]
    #[serial]
    async fn native_codex_takeover_and_restore_preserve_auth_rollout_and_conversation_files() {
        let _environment = NativeTestEnvironment::isolated();
        let (dir, service, _config) = native_lifecycle_fixture(
            "# synthetic config\n",
            native_lifecycle_auth("synthetic-user", "synthetic-token"),
        );
        let paths = [
            dir.path().join("auth.json"),
            dir.path().join("state_5.sqlite"),
            dir.path().join("rollouts/synthetic.jsonl"),
        ];
        std::fs::create_dir(dir.path().join("rollouts")).expect("fixture rollouts");
        std::fs::write(&paths[1], b"synthetic conversation database sentinel")
            .expect("fixture database");
        std::fs::write(&paths[2], b"synthetic rollout sentinel").expect("fixture rollout");
        let before = paths
            .iter()
            .map(|path| std::fs::read(path).expect("fixture bytes"))
            .collect::<Vec<_>>();
        service
            .activate_codex_groups(
                synthetic_codex_menu(),
                "http://127.0.0.1:32123/intent/v1".into(),
            )
            .await
            .expect("activate");
        assert_eq!(service.intent_runtime.native.status(), "pending");
        for (path, bytes) in paths.iter().zip(&before) {
            assert_eq!(&std::fs::read(path).expect("unchanged fixture"), bytes);
        }
        service.disable_intent_client().await.expect("restore");
        crate::services::intent_routing::client::tests::assert_restored_config(
            &service.intent_client,
            "# synthetic config\n",
        );
        for (path, bytes) in paths.iter().zip(&before) {
            assert_eq!(&std::fs::read(path).expect("unchanged fixture"), bytes);
        }
    }

    #[tokio::test]
    #[serial]
    async fn native_codex_explicit_enable_replaces_previous_url_and_restores_it() {
        let _environment = NativeTestEnvironment::isolated();
        // The gateway process environment is not the separately running Codex client's.
        env::set_var("OPENAI_BASE_URL", "https://synthetic-launcher.example/v1");
        let original = "openai_base_url='https://synthetic.example/backend-api/codex'\n";
        let (_dir, service, config) = native_lifecycle_fixture(
            original,
            native_lifecycle_auth("synthetic-user", "synthetic-token"),
        );
        service
            .activate_codex_groups_inner(
                synthetic_codex_menu(),
                "http://127.0.0.1:32123/intent/v1".into(),
                false,
                None,
                false,
            )
            .await
            .expect("custom activation");
        assert!(service.intent_client.status().expect("status").enabled);
        assert_eq!(service.intent_runtime.native.status(), "reconnect_required");
        let doc: toml::Value = std::fs::read_to_string(&config)
            .expect("projection")
            .parse()
            .expect("toml");
        assert_eq!(
            doc["openai_base_url"].as_str(),
            Some("https://synthetic.example/backend-api/codex")
        );
        service
            .activate_codex_groups_inner(
                synthetic_codex_menu(),
                "http://127.0.0.1:32123/intent/v1".into(),
                true,
                None,
                false,
            )
            .await
            .expect("explicit native connection");
        assert_eq!(service.intent_runtime.native.status(), "pending");
        let applied: toml::Value = std::fs::read_to_string(&config)
            .expect("applied config")
            .parse()
            .expect("toml");
        assert_eq!(
            applied["openai_base_url"].as_str(),
            Some("http://127.0.0.1:32123/backend-api/codex")
        );
        service.disable_intent_client().await.expect("restore");
        crate::services::intent_routing::client::tests::assert_restored_config(
            &service.intent_client,
            original,
        );
    }

    #[tokio::test]
    #[serial]
    async fn native_codex_refresh_preserves_routing_during_auth_rewrites_and_rotation() {
        let _environment = NativeTestEnvironment::isolated();
        let (_dir, service, config) = native_lifecycle_fixture(
            "",
            native_lifecycle_auth("synthetic-user", "synthetic-first"),
        );
        let base = "http://127.0.0.1:32123/intent/v1";
        service
            .activate_codex_groups(synthetic_codex_menu(), base.into())
            .await
            .expect("initial connection");
        for auth in [
            String::new(),
            "{\"tokens\":".into(),
            native_lifecycle_auth("synthetic-user", "synthetic-rotated").to_string(),
            native_lifecycle_auth("synthetic-other-user", "synthetic-other-token").to_string(),
        ] {
            std::fs::write(config.with_file_name("auth.json"), &auth)
                .expect("synthetic auth rewrite");
            service
                .activate_codex_groups_inner(
                    synthetic_codex_menu(),
                    base.into(),
                    false,
                    None,
                    false,
                )
                .await
                .expect("menu refresh");
            let current: toml::Value = std::fs::read_to_string(&config)
                .expect("synthetic config")
                .parse()
                .expect("TOML");
            assert_eq!(
                current["openai_base_url"].as_str(),
                Some("http://127.0.0.1:32123/backend-api/codex")
            );
            assert!(service.intent_client.status().expect("status").enabled);
            assert_eq!(
                std::fs::read_to_string(config.with_file_name("auth.json")).expect("auth"),
                auth
            );
        }
        service.disable_intent_client().await.expect("restore");
    }

    #[tokio::test]
    #[serial]
    async fn native_codex_disable_preserves_restore_conflict_evidence() {
        let _environment = NativeTestEnvironment::isolated();
        let (dir, service, config) = native_lifecycle_fixture(
            "",
            native_lifecycle_auth("synthetic-user", "synthetic-token"),
        );
        service
            .activate_codex_groups(
                synthetic_codex_menu(),
                "http://127.0.0.1:32123/intent/v1".into(),
            )
            .await
            .expect("activation");
        let external = "model_provider='external'\nopenai_base_url='unterminated\n";
        std::fs::write(&config, external).expect("external edit");
        assert!(service.disable_intent_client().await.is_err());
        assert!(
            dir.path().join("receipt.json").exists(),
            "restore conflict erased recovery evidence"
        );
        assert_eq!(
            std::fs::read_to_string(config).expect("external config"),
            external
        );
    }

    #[tokio::test]
    #[serial]
    async fn native_codex_unsupported_auth_keeps_custom_menu_available() {
        let _environment = NativeTestEnvironment::isolated();
        for (config_text, auth) in [
            (
                "cli_auth_credentials_store='keyring'\n",
                native_lifecycle_auth("synthetic-user", "synthetic-token"),
            ),
            ("", json!({"OPENAI_API_KEY":"synthetic-api-key"})),
        ] {
            let (_dir, service, config) = native_lifecycle_fixture(config_text, auth);
            service
                .activate_codex_groups(
                    synthetic_codex_menu(),
                    "http://127.0.0.1:32123/intent/v1".into(),
                )
                .await
                .expect("custom menu remains supported");
            assert!(service.intent_runtime.menu_active());
            assert!(service.intent_client.status().expect("status").enabled);
            assert_eq!(service.intent_runtime.native.status(), "unsupported");
            assert!(!std::fs::read_to_string(config)
                .expect("config")
                .contains("openai_base_url"));
            service
                .disable_intent_client()
                .await
                .expect("restore custom menu");
        }
    }

    #[tokio::test]
    #[serial]
    async fn global_refresh_requires_explicit_import_and_preserves_deletions() {
        let _home = TempHome::new();
        let db = Arc::new(Database::memory().expect("db"));
        db.set_intent_routing_auto_create(true).expect("on");
        let mut provider = crate::provider::Provider::with_id(
            "fixture".into(),
            "Synthetic source".into(),
            json!({
                "auth":{"OPENAI_API_KEY":"synthetic-fixture-key"},
                "apiFormat":"openai_responses",
                "config":"model='exact-model'\nmodel_provider='fixture'\n[model_providers.fixture]\nbase_url='https://synthetic.example/v1'\nwire_api='responses'",
                "modelCatalog":{"models":[{"model":"exact-model","contextWindow":1000000}]}
            }),
            None,
        );
        db.save_provider("codex", &provider).expect("source");
        let service = ProxyService::new(db.clone());
        service
            .refresh_global_routing()
            .await
            .expect("unimported refresh");
        assert!(db.list_routing_upstreams().expect("registry").is_empty());
        assert!(service
            .intent_runtime
            .global_snapshot()
            .expect("snapshot")
            .is_none());
        let imported = db
            .register_routing_fixture("codex", "fixture")
            .expect("explicit import");
        service
            .refresh_global_routing()
            .await
            .expect("imported refresh");
        assert_eq!(
            service
                .intent_runtime
                .global_snapshot()
                .expect("snapshot")
                .expect("menu")
                .groups
                .len(),
            1
        );
        db.delete_routing_upstream(&imported.id, imported.revision)
            .expect("delete");
        provider.name = "Updated synthetic source".into();
        db.save_provider("codex", &provider).expect("source edit");
        for _ in 0..2 {
            service
                .refresh_global_routing()
                .await
                .expect("deleted refresh");
            assert!(db.list_routing_upstreams().expect("registry").is_empty());
            assert!(service
                .intent_runtime
                .global_snapshot()
                .expect("snapshot")
                .is_none());
        }
        assert!(db
            .get_provider_by_id("fixture", "codex")
            .expect("source")
            .is_some());
        assert!(!service.is_running().await);
    }

    #[tokio::test]
    #[serial]
    async fn automatic_groups_reach_global_execution_and_reseat_clients_when_discovery_is_off(
    ) -> Result<(), Box<dyn std::error::Error>> {
        use crate::services::routing_upstreams::{RoutingUpstream, UpstreamSource};
        let _home = TempHome::new();
        let db = Arc::new(Database::memory()?);
        db.set_intent_routing_auto_create(true)?;
        let mut upstreams = Vec::new();
        for name in ["First", "Second"] {
            upstreams.push(db.save_routing_upstream(RoutingUpstream {
                notes: None,
                icon: None,
                transport: None,
                schema_version: 1,
                preset_id: None,
                region: None,
                codex_settings: None,
                id: String::new(),
                name: name.into(),
                revision: 0,
                has_api_key: false,
                enabled: true,
                source: UpstreamSource::Api {
                    catalog: vec![],
                    mode: crate::services::codex_provider::ModelMode::Picked,
                    groups_only: false,
                    base_url: "https://synthetic.example/v1".into(),
                    api_key: Some("synthetic-fixture-only".into()),
                    api_format: "openai_responses".into(),
                    models: vec![json!({"model":"shared-model"})],
                    auth_type: None,
                },
            })?);
        }
        let group = db.intent_routing_catalog()?.groups.remove(0);
        let alias = group.alias();
        let first = group.members[0].provider_id.clone();
        assert_eq!(first, upstreams[0].id);
        let service = ProxyService::new(db.clone());
        service.refresh_global_routing().await?;
        let menu = service.intent_runtime.global_snapshot()?.ok_or("menu")?;
        assert_eq!(menu.groups[&alias].targets.len(), 2);
        assert!(menu.listed_aliases().any(|model| model == &alias));
        let origin = "http://127.0.0.1:1234";
        let receipt = crate::services::agent_connections::build("claude", &menu, origin, &alias)?;
        service.agent_connections.install(receipt)?;
        let config = _home.dir.path().join("codex-fixture.toml");
        let codex = crate::services::intent_routing::client::Manager::new(
            config.clone(),
            _home.dir.path().join("codex-fixture-receipt.json"),
            Arc::default(),
        );
        codex.activate_menu_with_selection(menu.clone(), origin, None, true, Some(&alias))?;

        let mut idle = upstreams
            .iter()
            .find(|upstream| upstream.id != first)
            .ok_or("second")?
            .clone();
        idle.enabled = false;
        let idle = db.save_routing_upstream(idle)?;
        service.refresh_global_routing().await?;
        let partial = service
            .intent_runtime
            .global_snapshot()?
            .ok_or("partial menu")?;
        assert_eq!(partial.groups[&alias].group.members.len(), 2);
        assert_eq!(partial.groups[&alias].targets.len(), 1);
        assert_eq!(partial.groups[&alias].targets[0].provider_id, first);
        assert_eq!(partial.groups[&alias].group.off.len(), 1);
        let mut resumed = idle;
        resumed.enabled = true;
        db.save_routing_upstream(resumed)?;
        db.set_intent_routing_auto_create(false)?;
        service.refresh_global_routing().await?;
        let off = service
            .intent_runtime
            .global_snapshot()?
            .ok_or("off menu")?;
        assert!(!off.listed_aliases().any(|model| model == &alias));
        assert_eq!(off.groups[&alias].targets.len(), 1);
        let direct = off.stand_in_direct(&alias).ok_or("stand-in")?;
        assert_eq!(off.groups[direct].targets[0].provider_id, first);
        let refreshed = service
            .agent_connections
            .refresh("claude", &off, origin)?
            .ok_or("receipt")?;
        assert_eq!(refreshed.model, direct);
        codex.activate_menu_with_selection(off.clone(), origin, None, false, None)?;
        let projection = std::fs::read_to_string(&config)?.parse::<toml::Value>()?;
        assert_eq!(projection["model"].as_str(), Some("first/shared-model"));
        assert_eq!(codex.selected_model()?.as_deref(), Some(direct));
        service.agent_connections.disconnect("claude")?;
        codex.restore()?;
        assert!(!service.is_running().await);
        Ok(())
    }

    #[tokio::test]
    #[serial]
    #[ignore = "manual synthetic save timing profile"]
    async fn routing_save_timing_profile() -> Result<(), Box<dyn std::error::Error>> {
        struct TimingLogger;
        impl log::Log for TimingLogger {
            fn enabled(&self, _: &log::Metadata<'_>) -> bool {
                true
            }
            fn log(&self, record: &log::Record<'_>) {
                let message = record.args().to_string();
                if message.starts_with("Routing ") {
                    eprintln!("{message}");
                }
            }
            fn flush(&self) {}
        }
        static LOGGER: TimingLogger = TimingLogger;
        let _ = log::set_logger(&LOGGER);
        log::set_max_level(log::LevelFilter::Info);
        let _home = TempHome::new();
        crate::settings::reload_settings()?;
        let db = Arc::new(Database::memory()?);
        db.set_intent_routing_auto_create(false)?;
        use_ephemeral_proxy_port(&db).await;
        let mut sources = Vec::new();
        for index in 0..12 {
            let provider = crate::provider::Provider::with_id(
                format!("source-{index}"),
                format!("Synthetic {index}"),
                json!({
                    "auth":{"OPENAI_API_KEY":"synthetic-key"}, "apiFormat":"openai_responses",
                    "config":"model='fixture-model'\nmodel_provider='fixture'\n[model_providers.fixture]\nbase_url='https://synthetic.invalid/v1'\nwire_api='responses'",
                    "modelCatalog":{"models":(0..16).map(|model| json!({"model":format!("model-{model}")})).collect::<Vec<_>>()}
                }),
                None,
            );
            db.save_provider("codex", &provider)?;
            sources.push(db.register_routing_fixture("codex", &provider.id)?.id);
        }
        crate::codex_config::write_codex_live_atomic(
            &json!({"OPENAI_API_KEY":"synthetic-original"}),
            Some("model='original'\n"),
        )?;
        let mut service = ProxyService::new(db.clone());
        service.intent_client = Arc::new(super::super::intent_routing::client::Manager::new(
            crate::codex_config::get_codex_config_path(),
            crate::config::get_app_config_dir().join("intent-test.json"),
            service.intent_runtime.clone(),
        ));
        service.start().await?;
        service.connect_codex_menu(true, false).await?;
        let mut group = synthetic_codex_menu().groups["vary-auto/fixture"]
            .group
            .clone();
        group.enabled = true;
        group.members[0].provider_id = sources[0].clone();
        for queued in [false, true] {
            for _ in 0..3 {
                let started = std::time::Instant::now();
                group = db.save_intent_routing_group(group)?;
                eprintln!(
                    "Routing profile: persistence_us={}",
                    started.elapsed().as_micros()
                );
                if queued {
                    super::super::intent_routing::menu::refresh_after_change(&service).await;
                } else {
                    super::super::intent_routing::menu::refresh_active(&service).await;
                }
                eprintln!(
                    "Routing profile: queued={} save_total_us={}",
                    queued,
                    started.elapsed().as_micros()
                );
                service.catalog_sync.drain().await;
                assert!(service
                    .intent_runtime
                    .global_current(db.routing_generation()));
                assert!(service
                    .intent_runtime
                    .menu_snapshot()?
                    .ok_or("menu")?
                    .groups
                    .contains_key("vary-auto/fixture"));
            }
        }
        service.stop().await?;
        Ok(())
    }

    #[tokio::test]
    async fn global_groups_publish_without_codex_activation_and_revoke_on_resource_changes() {
        use crate::services::routing_upstreams::{RoutingUpstream, UpstreamSource};
        let db = Arc::new(Database::memory().expect("db"));
        db.set_intent_routing_auto_create(true).expect("on");
        db.save_routing_upstream(RoutingUpstream {
            notes: None,
            icon: None,
            transport: None,
            schema_version: 1,
            preset_id: None,
            region: None,
            codex_settings: None,
            id: String::new(),
            name: "Synthetic upstream".into(),
            revision: 0,
            has_api_key: false,
            enabled: true,
            source: UpstreamSource::Api {
                catalog: vec![],
                mode: crate::services::codex_provider::ModelMode::Picked,
                groups_only: false,
                base_url: "https://synthetic.example/v1".into(),
                api_key: Some("synthetic-fixture-key".into()),
                api_format: "openai_responses".into(),
                models: vec![json!({"model":"exact-model"})],
                auth_type: None,
            },
        })
        .expect("upstream");
        let upstream = db.list_routing_upstreams().expect("upstreams").remove(0);
        let mut group: crate::services::intent_routing::RoutingGroup = serde_json::from_value(json!({
            "id":"shared", "name":"Shared", "revision":0, "client":"global", "enabled":false,
            "members":[{"id":"target", "providerId":upstream.id, "modelId":"exact-model"}],
            "defaultMemberId":"target", "fallbackMemberIds":[], "intentRecognitionEnabled":false,
            "classifierTarget":null, "classificationBudgetMs":2000, "rules":[]
        })).expect("group");
        group = db.save_intent_routing_group(group).expect("draft");
        let service = ProxyService::new(db.clone());
        service
            .refresh_global_routing()
            .await
            .expect("empty refresh");
        assert!(service
            .intent_runtime
            .global_snapshot()
            .expect("snapshot")
            .is_some_and(
                |menu| menu.groups.len() == 1 && !menu.groups.contains_key("vary-auto/shared")
            ));
        group.enabled = true;
        group = db.save_intent_routing_group(group).expect("publish");
        service
            .refresh_global_routing()
            .await
            .expect("publish refresh");
        assert!(!service.intent_runtime.menu_active());
        let menu = service
            .intent_runtime
            .global_snapshot()
            .expect("snapshot")
            .expect("global");
        assert!(menu.groups.contains_key("vary-auto/shared"));
        assert_eq!(menu.groups.len(), 2);
        assert!(service
            .intent_runtime
            .global_current(db.routing_generation()));
        let mut changed = upstream;
        if let UpstreamSource::Api {
            base_url, api_key, ..
        } = &mut changed.source
        {
            *api_key = Some("synthetic-replacement-key".into());
            *base_url = "https://replacement.synthetic.example/v1".into();
        }
        db.save_routing_upstream(changed).expect("change source");
        assert!(!service
            .intent_runtime
            .global_current(db.routing_generation()));
        service
            .refresh_global_routing()
            .await
            .expect("source refresh");
        assert!(service
            .intent_runtime
            .global_current(db.routing_generation()));
        group.enabled = false;
        db.save_intent_routing_group(group).expect("unpublish");
        service
            .refresh_global_routing()
            .await
            .expect("unpublish refresh");
        assert!(service
            .intent_runtime
            .global_snapshot()
            .expect("snapshot")
            .is_some_and(
                |menu| menu.groups.len() == 1 && !menu.groups.contains_key("vary-auto/shared")
            ));
    }

    #[tokio::test]
    #[serial]
    async fn codex_coexisting_menu_refresh_preserves_only_unchanged_destinations() {
        let _home = TempHome::new();
        crate::settings::reload_settings().expect("settings");
        let db = Arc::new(Database::memory().expect("db"));
        db.set_intent_routing_auto_create(true).expect("on");
        use_ephemeral_proxy_port(&db).await;
        let mut provider = crate::provider::Provider::with_id(
            "fixture".into(),
            "Fixture".into(),
            json!({
                "auth":{"OPENAI_API_KEY":"synthetic-key"},"apiFormat":"openai_responses",
                "config":"model='fixture-model'\nmodel_provider='fixture'\n[model_providers.fixture]\nbase_url='https://synthetic.example/v1'\nwire_api='responses'"
            }),
            None,
        );
        db.save_provider("codex", &provider).expect("provider");
        db.register_routing_fixture("codex", &provider.id)
            .expect("explicit import");
        db.set_current_provider("codex", "fixture")
            .expect("current");
        crate::settings::set_current_provider(&AppType::Codex, Some("fixture")).expect("settings");
        let original = "model='original'\n";
        crate::codex_config::write_codex_live_atomic(
            &json!({"OPENAI_API_KEY":"synthetic-original"}),
            Some(original),
        )
        .expect("config");
        let mut service = ProxyService::new(db.clone());
        service.intent_client = Arc::new(super::super::intent_routing::client::Manager::new(
            crate::codex_config::get_codex_config_path(),
            crate::config::get_app_config_dir().join("intent-test.json"),
            service.intent_runtime.clone(),
        ));
        service.start().await.expect("gateway");
        assert!(service.connect_codex_menu(false, false).await.is_err());
        service
            .connect_codex_menu(true, false)
            .await
            .expect("connect without groups");
        let before = service
            .intent_runtime
            .menu_snapshot()
            .expect("runtime")
            .expect("menu");
        assert_eq!(before.groups.len(), 1);
        let direct_alias = before
            .default_model
            .clone()
            .expect("current provider default");
        let mut group = synthetic_codex_menu().groups["vary-auto/fixture"]
            .group
            .clone();
        group.enabled = true;
        let mut saved = db.save_intent_routing_group(group).expect("save group");
        super::super::intent_routing::menu::refresh_active(&service).await;
        let after = service
            .intent_runtime
            .menu_snapshot()
            .expect("runtime")
            .expect("menu");
        assert_eq!(after.groups.len(), 2);
        assert_eq!(after.token, before.token);
        assert!(Arc::ptr_eq(
            &before.groups[&direct_alias].bindings,
            &after.groups[&direct_alias].bindings
        ));
        assert!(!Arc::ptr_eq(
            &after.groups[&direct_alias].bindings,
            &after.groups["vary-auto/fixture"].bindings
        ));
        saved.routing = super::super::intent_routing::RoutingStrategy::Fastest;
        saved.members[0].free = Some(true);
        saved = db.save_intent_routing_group(saved).expect("save fastest");
        super::super::intent_routing::menu::refresh_active(&service).await;
        let fastest = service
            .intent_runtime
            .menu_snapshot()
            .expect("runtime")
            .expect("menu");
        assert!(Arc::ptr_eq(
            &after.groups["vary-auto/fixture"].bindings,
            &fastest.groups["vary-auto/fixture"].bindings
        ));
        assert!(Arc::ptr_eq(
            &after.groups["vary-auto/fixture"].targets[0].scheduling,
            &fastest.groups["vary-auto/fixture"].targets[0].scheduling
        ));
        assert_eq!(
            fastest.groups["vary-auto/fixture"].group.routing,
            super::super::intent_routing::RoutingStrategy::Fastest
        );
        saved.routing = super::super::intent_routing::RoutingStrategy::Ordered;
        saved = db.save_intent_routing_group(saved).expect("save ordered");
        super::super::intent_routing::menu::refresh_active(&service).await;
        let ordered = service
            .intent_runtime
            .menu_snapshot()
            .expect("runtime")
            .expect("menu");
        assert!(Arc::ptr_eq(
            &after.groups["vary-auto/fixture"].bindings,
            &ordered.groups["vary-auto/fixture"].bindings
        ));
        provider.settings_config["auth"]["OPENAI_API_KEY"] = json!("synthetic-new-key");
        db.save_provider("codex", &provider)
            .expect("rotate credential");
        db.register_routing_fixture("codex", &provider.id)
            .expect("rotate native credential");
        super::super::intent_routing::menu::refresh_active(&service).await;
        let rotated = service
            .intent_runtime
            .menu_snapshot()
            .expect("runtime")
            .expect("menu");
        assert!(!Arc::ptr_eq(
            &after.groups[&direct_alias].bindings,
            &rotated.groups[&direct_alias].bindings
        ));
        for enabled in [false, true] {
            saved.enabled = enabled;
            saved = db
                .save_intent_routing_group(saved)
                .expect("set publication");
            service.schedule_routing_refresh().await;
            service.catalog_sync.drain().await;

            let alias = "vary-auto/fixture";
            let global = service
                .intent_runtime
                .global_snapshot()
                .expect("global snapshot")
                .expect("global catalog");
            assert_eq!(global.listed_aliases().any(|model| model == alias), enabled);
            let (codex, catalog) = service.intent_runtime.native.menu().expect("Codex catalog");
            assert_eq!(codex.groups.contains_key(alias), enabled);
            assert_eq!(
                catalog["models"]
                    .as_array()
                    .expect("Codex model entries")
                    .iter()
                    .any(|model| model["display_name"] == "Fixture · routing group"),
                enabled
            );
            assert!(codex.groups.contains_key(&direct_alias));

            let config: toml::Value = std::fs::read_to_string(service.intent_client.config_path())
                .expect("Codex config")
                .parse()
                .expect("TOML");
            let on_disk: Value = serde_json::from_slice(
                &std::fs::read(config["model_catalog_json"].as_str().expect("catalog path"))
                    .expect("standalone Codex catalog"),
            )
            .expect("JSON");
            assert_eq!(on_disk, catalog);
        }
        db.delete_intent_routing_group_with_providers(
            "fixture",
            saved.revision,
            Some(vec![provider]),
        )
        .expect("delete group");
        super::super::intent_routing::menu::refresh_active(&service).await;
        let deleted = service
            .intent_runtime
            .menu_snapshot()
            .expect("runtime")
            .expect("menu");
        assert_eq!(deleted.groups.len(), 1);
        assert!(!deleted.groups.contains_key("vary-auto/fixture"));
        std::fs::write(
            crate::codex_config::get_codex_config_path(),
            "model_provider='external'\n",
        )
        .expect("external edit");
        super::super::intent_routing::menu::refresh_active(&service).await;
        assert!(!service.intent_runtime.menu_active());
        assert!(
            service
                .intent_client
                .status()
                .expect("status")
                .recovery_pending
        );
        service.stop().await.expect("stop");
        assert!(
            std::fs::read_to_string(crate::codex_config::get_codex_config_path())
                .expect("config")
                .contains("external")
        );
    }

    #[tokio::test]
    #[serial]
    async fn codex_unified_native_menu_keeps_current_model_and_restores_original() {
        let _home = TempHome::new();
        crate::settings::reload_settings().expect("settings");
        let db = Arc::new(Database::memory().expect("db"));
        use_ephemeral_proxy_port(&db).await;
        db.init_default_official_providers().expect("seed");
        let auth = json!({"auth_mode":"chatgpt","tokens":{"access_token":"synthetic","account_id":"synthetic-account"}});
        let original = "model = 'fixture-model'\n# unrelated setting\n";
        crate::codex_config::write_codex_live_atomic(&auth, Some(original)).expect("native config");
        let mut service = ProxyService::new(db.clone());
        service.intent_client = Arc::new(super::super::intent_routing::client::Manager::new(
            crate::codex_config::get_codex_config_path(),
            crate::config::get_app_config_dir().join("intent-test.json"),
            service.intent_runtime.clone(),
        ));
        service
            .set_takeover_for_app("codex", true)
            .await
            .expect("ordinary");
        assert!(
            db.get_proxy_config_for_app("codex")
                .await
                .expect("ordinary state")
                .enabled
        );
        let port = service.get_status().await.expect("status").port;
        let base = format!("http://127.0.0.1:{port}/intent/v1");
        let guard = service.lock_switch_for_app("codex").await;
        service
            .activate_codex_groups(synthetic_codex_menu(), base.clone())
            .await
            .expect("groups");
        drop(guard);
        assert!(
            !db.get_proxy_config_for_app("codex")
                .await
                .expect("state")
                .enabled
        );
        assert!(db.get_live_backup("codex").await.expect("backup").is_none());
        assert!(service.get_takeover_status().await.expect("state").codex);
        let projection = std::fs::read_to_string(crate::codex_config::get_codex_config_path())
            .expect("group config");
        let configured: toml::Value = projection.parse().expect("config");
        assert!(configured.get("model_provider").is_none());
        assert!(configured.get("model_catalog_json").is_none());
        assert_eq!(configured["model"].as_str(), Some("fixture-model"));
        assert_eq!(
            configured["model_providers"]["varyai"]["requires_openai_auth"].as_bool(),
            Some(true)
        );
        assert_eq!(
            configured["openai_base_url"].as_str(),
            Some(format!("http://127.0.0.1:{port}/backend-api/codex").as_str())
        );
        service
            .set_takeover_for_app("codex", true)
            .await
            .expect("idempotent unified enable");
        assert_eq!(
            std::fs::read_to_string(crate::codex_config::get_codex_config_path()).expect("config"),
            projection
        );
        service
            .set_takeover_for_app("codex", false)
            .await
            .expect("unified disable");
        assert!(!service.get_takeover_status().await.expect("state").codex);
        crate::services::intent_routing::client::tests::assert_restored_config(
            &service.intent_client,
            original,
        );
        assert_eq!(
            crate::config::read_json_file::<Value>(&crate::codex_config::get_codex_auth_path())
                .expect("auth"),
            auth
        );
        service.stop().await.expect("stop");
    }

    #[tokio::test]
    #[serial]
    async fn codex_unified_unsigned_menu_selects_gateway_without_openai_auth() {
        let _home = TempHome::new();
        crate::settings::reload_settings().expect("settings");
        let db = Arc::new(Database::memory().expect("db"));
        use_ephemeral_proxy_port(&db).await;
        db.init_default_official_providers().expect("seed");
        let config_path = crate::codex_config::get_codex_config_path();
        if let Some(parent) = config_path.parent() {
            std::fs::create_dir_all(parent).expect("codex dir");
        }
        let original = "model = 'fixture-model'\n";
        std::fs::write(&config_path, original).expect("unsigned config");
        let mut service = ProxyService::new(db.clone());
        service.intent_client = Arc::new(super::super::intent_routing::client::Manager::new(
            config_path.clone(),
            crate::config::get_app_config_dir().join("intent-unsigned-test.json"),
            service.intent_runtime.clone(),
        ));
        service.start().await.expect("start proxy");
        let port = service.get_status().await.expect("status").port;
        let base = format!("http://127.0.0.1:{port}/intent/v1");
        let guard = service.lock_switch_for_app("codex").await;
        service
            .activate_codex_groups(synthetic_codex_menu(), base)
            .await
            .expect("groups");
        drop(guard);
        let projection = std::fs::read_to_string(&config_path).expect("group config");
        let configured: toml::Value = projection.parse().expect("config");
        assert_eq!(configured["model_provider"].as_str(), Some("varyai"));
        assert!(configured.get("model_catalog_json").is_some());
        assert_eq!(configured["model"].as_str(), Some("group/fixture"));
        assert!(configured.get("openai_base_url").is_none());
        assert!(configured["model_providers"]["varyai"]
            .get("requires_openai_auth")
            .is_none());
        service
            .set_takeover_for_app("codex", false)
            .await
            .expect("unified disable");
        crate::services::intent_routing::client::tests::assert_restored_config(
            &service.intent_client,
            original,
        );
        service.stop().await.expect("stop");
    }

    #[tokio::test]
    #[serial]
    async fn codex_failed_group_activation_restores_provider_without_stopping_listener() {
        let _home = TempHome::new();
        crate::settings::reload_settings().expect("settings");
        let db = Arc::new(Database::memory().expect("db"));
        use_ephemeral_proxy_port(&db).await;
        db.init_default_official_providers().expect("seed");
        crate::codex_config::write_codex_live_atomic(
            &json!({"auth_mode":"chatgpt","tokens":{"access_token":"synthetic"}}),
            Some("model='fixture'\n"),
        )
        .expect("config");
        let service = ProxyService::new(db.clone());
        service
            .set_takeover_for_app("codex", true)
            .await
            .expect("ordinary");
        let invalid = Arc::new(crate::proxy::intent::Menu {
            models: Default::default(),
            default_model: None,
            omitted_entries: 0,
            context_settings: Default::default(),
            token: "synthetic".into(),
            groups: Default::default(),
        });
        let guard = service.lock_switch_for_app("codex").await;
        assert!(service
            .activate_codex_groups(invalid, "http://127.0.0.1:1/intent/v1".into())
            .await
            .is_err());
        drop(guard);
        assert!(service.is_running().await);
        assert!(
            db.get_proxy_config_for_app("codex")
                .await
                .expect("state")
                .enabled
        );
        assert!(!service.intent_client.active_or_pending());
        assert!(!service.intent_runtime.menu_active());
        service.stop_with_restore().await.expect("restore");
    }

    #[test]
    fn qwen_protection_reports_missing_models_but_accepts_native_configuration() {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("runtime");
        let configured = json!({
            "modelProviders":{"openai":[{"id":"native-model","baseUrl":"https://models.example/v1","envKey":"EXTERNAL_API_KEY"}]},
            "model":{"name":"native-model"},
            "security":{"auth":{"selectedType":"openai"}},
            "nativeSetting":"keep"
        });
        for original in [None, Some(json!({})), Some(configured)] {
            let dir = tempfile::tempdir().expect("dir");
            let path = dir.path().join("settings.json");
            if let Some(original) = &original {
                std::fs::write(&path, original.to_string()).expect("native config");
            }
            super::super::agent_clients::with_test_config(&path, || {
                runtime.block_on(async {
                    let db = Arc::new(Database::memory().expect("db"));
                    use_ephemeral_proxy_port(&db).await;
                    assert!(db
                        .get_all_providers("qwen")
                        .expect("saved providers")
                        .is_empty());
                    let service = ProxyService::new(db.clone());
                    let result = service.set_takeover_for_app("qwen", true).await;
                    if original
                        .as_ref()
                        .is_some_and(|v| v.get("modelProviders").is_some())
                    {
                        result.expect("native model config can be protected without a VaryAI card");
                        assert!(service.native_agent_active("qwen").await);
                        service
                            .set_takeover_for_app("qwen", false)
                            .await
                            .expect("restore");
                    } else {
                        assert_eq!(result, Err("homeAudit.qwenSetup".into()));
                        assert!(!db.get_bool_flag("qwen_proxy_enabled").expect("flag"));
                        assert!(db.get_live_backup("qwen").await.expect("backup").is_none());
                    }
                    service.stop().await.expect("stop");
                    match &original {
                        Some(original) => assert_eq!(
                            serde_json::from_str::<Value>(
                                &std::fs::read_to_string(&path).expect("config")
                            )
                            .expect("json"),
                            *original
                        ),
                        None => assert!(!path.exists()),
                    }
                });
            });
        }
    }

    #[tokio::test]
    #[serial]
    async fn security_settings_save_requires_successful_policy_publication(
    ) -> Result<(), Box<dyn std::error::Error>> {
        struct Restore(crate::proxy::security::SecurityRuntimeConfig);
        impl Drop for Restore {
            fn drop(&mut self) {
                crate::proxy::security::runtime::set_security_runtime_for_test(self.0.clone());
            }
        }
        let _restore = Restore((*crate::proxy::security::get_security_runtime()).clone());
        let db = Arc::new(Database::memory()?);
        crate::proxy::security::reload_security_runtime(&db)?;
        db.extension_connection()
            .lock()
            .map_err(|_| "fixture lock")?
            .execute_batch("DROP TABLE security_custom_rules")?;
        let service = ProxyService::new(db.clone());
        let result = service
            .update_security_audit_settings(&crate::database::SecurityAuditSettings {
                enabled: false,
            })
            .await;
        assert_eq!(result, Err("dlp_unavailable".into()));
        assert!(
            !db.get_security_settings()?.enabled,
            "save committed before source load failed"
        );
        let mut body = json!({"input":"synthetic harmless fixture"});
        let response = crate::proxy::security::inspect_and_intercept_mut(
            &crate::app_config::AppType::Codex,
            &mut body,
        )?;
        assert_eq!(
            response
                .ok_or("failed publication must close HTTP admission")?
                .status(),
            axum::http::StatusCode::SERVICE_UNAVAILABLE
        );
        Ok(())
    }

    #[tokio::test]
    #[serial]
    async fn security_settings_persistence_failure_closes_policy_before_attempting_save(
    ) -> Result<(), Box<dyn std::error::Error>> {
        struct Restore(crate::proxy::security::SecurityRuntimeConfig);
        impl Drop for Restore {
            fn drop(&mut self) {
                crate::proxy::security::runtime::set_security_runtime_for_test(self.0.clone());
            }
        }
        let _restore = Restore((*crate::proxy::security::get_security_runtime()).clone());
        let db = Arc::new(Database::memory()?);
        crate::proxy::security::reload_security_runtime(&db)?;
        db.extension_connection().lock().map_err(|_| "fixture lock")?
            .execute_batch("CREATE TRIGGER synthetic_settings_save_failure BEFORE INSERT ON security_settings BEGIN SELECT RAISE(ABORT, 'synthetic private persistence detail'); END")?;
        let service = ProxyService::new(db);
        let result = service
            .update_security_audit_settings(&crate::database::SecurityAuditSettings {
                enabled: false,
            })
            .await;
        assert_eq!(result, Err("dlp_unavailable".into()));
        let mut body = json!({"input":"synthetic harmless fixture"});
        let response = crate::proxy::security::inspect_and_intercept_mut(
            &crate::app_config::AppType::Codex,
            &mut body,
        )?;
        assert_eq!(
            response
                .ok_or("save failure must leave admission closed")?
                .status(),
            axum::http::StatusCode::SERVICE_UNAVAILABLE
        );
        Ok(())
    }

    #[tokio::test]
    #[serial]
    async fn security_audit_and_routing_follow_master_switch_dependency() {
        let _home = TempHome::new();
        crate::settings::reload_settings().expect("reload settings");
        let db = Arc::new(Database::memory().expect("init db"));
        use_ephemeral_proxy_port(&db).await;
        let service = ProxyService::new(db.clone());
        let on = crate::database::SecurityAuditSettings { enabled: true };
        let off = crate::database::SecurityAuditSettings { enabled: false };

        service
            .update_security_audit_settings(&on)
            .await
            .expect("enable audit");
        assert!(service.is_running().await);
        assert!(db.get_security_settings().expect("settings").enabled);

        service
            .update_security_audit_settings(&off)
            .await
            .expect("disable audit");
        assert!(
            service.is_running().await,
            "disabling audit must preserve routing"
        );
        assert!(!db.get_security_settings().expect("settings").enabled);

        service
            .update_security_audit_settings(&on)
            .await
            .expect("enable again");
        service.stop_with_restore().await.expect("disable routing");
        assert!(!service.is_running().await);
        assert!(!db.get_security_settings().expect("settings").enabled);
        service.start().await.expect("start routing only");
        assert!(!db.get_security_settings().expect("settings").enabled);
        service.stop().await.expect("cleanup");
    }

    #[tokio::test]
    #[serial]
    async fn audit_is_not_enabled_when_routing_cannot_start() {
        let _home = TempHome::new();
        let db = Arc::new(Database::memory().expect("init db"));
        db.update_security_settings(&crate::database::SecurityAuditSettings { enabled: false })
            .expect("audit initially off");
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("occupied port");
        let mut config = db.get_global_proxy_config().await.expect("config");
        config.listen_address = "127.0.0.1".into();
        config.listen_port = listener.local_addr().expect("address").port();
        db.update_global_proxy_config(config)
            .await
            .expect("save config");
        let service = ProxyService::new(db.clone());
        assert!(service
            .update_security_audit_settings(&crate::database::SecurityAuditSettings {
                enabled: true
            })
            .await
            .is_err());
        assert!(!db.get_security_settings().expect("settings").enabled);
        assert!(!service.is_running().await);
    }

    #[tokio::test]
    #[serial]
    async fn normal_exit_preserves_saved_audit_preference() {
        let _home = TempHome::new();
        crate::settings::reload_settings().expect("reload settings");
        let db = Arc::new(Database::memory().expect("init db"));
        use_ephemeral_proxy_port(&db).await;
        let service = ProxyService::new(db.clone());
        service
            .update_security_audit_settings(&crate::database::SecurityAuditSettings {
                enabled: true,
            })
            .await
            .expect("enable audit");
        service
            .stop_with_restore_keep_state()
            .await
            .expect("normal exit");
        assert!(!service.is_running().await);
        assert!(db.get_security_settings().expect("settings").enabled);
        service
            .update_security_audit_settings(&crate::database::SecurityAuditSettings {
                enabled: false,
            })
            .await
            .expect("reset runtime after test");
    }

    async fn seed_distinct_app_proxy_configs(db: &Database) -> Vec<Value> {
        let mut configs = Vec::new();
        for (app, retries) in [("claude", 6), ("codex", 0), ("gemini", 2), ("grokbuild", 3)] {
            let mut config = db.get_proxy_config_for_app(app).await.unwrap();
            config.enabled = retries % 2 == 0;
            config.auto_failover_enabled = retries % 2 != 0;
            config.max_retries = retries;
            config.streaming_first_byte_timeout = 30 + retries;
            config.streaming_idle_timeout = 90 + retries;
            config.non_streaming_timeout = 300 + retries;
            config.circuit_failure_threshold = 5 + retries;
            configs.push(serde_json::to_value(&config).unwrap());
            db.update_proxy_config_for_app(config).await.unwrap();
        }
        configs
    }

    async fn assert_app_proxy_configs_unchanged(db: &Database, configs: &[Value]) {
        for expected in configs {
            let app = expected["appType"].as_str().unwrap();
            let actual = db.get_proxy_config_for_app(app).await.unwrap();
            assert_eq!(serde_json::to_value(actual).unwrap(), *expected, "{app}");
        }
    }

    #[tokio::test]
    #[serial]
    async fn shutdown_preserves_app_proxy_configs() {
        let _home = TempHome::new();
        crate::settings::reload_settings().unwrap();
        let db = Arc::new(Database::memory().unwrap());
        let configs = seed_distinct_app_proxy_configs(&db).await;
        let service = ProxyService::new(db.clone());

        let backup = json!({"env": {"ANTHROPIC_BASE_URL": "https://example.com"}});
        db.save_live_backup("claude", &backup.to_string())
            .await
            .unwrap();

        service.stop_with_restore_keep_state().await.unwrap();

        assert_app_proxy_configs_unchanged(&db, &configs).await;
        assert_eq!(
            read_json_file::<Value>(&get_claude_settings_path()).unwrap(),
            backup
        );
        assert!(db.get_live_backup("claude").await.unwrap().is_none());
    }

    #[tokio::test]
    async fn ephemeral_port_preserves_app_proxy_configs() {
        let db = Arc::new(Database::memory().unwrap());
        let configs = seed_distinct_app_proxy_configs(&db).await;
        let service = ProxyService::new(db.clone());
        let mut config = db.get_proxy_config().await.unwrap();
        config.listen_port = 0;
        let mut expected_global = db.get_global_proxy_config().await.unwrap();
        expected_global.listen_port = 23456;

        service
            .persist_ephemeral_listen_port_if_needed(&config, 23456)
            .await
            .unwrap();

        assert_app_proxy_configs_unchanged(&db, &configs).await;
        assert_eq!(
            serde_json::to_value(db.get_global_proxy_config().await.unwrap()).unwrap(),
            serde_json::to_value(expected_global).unwrap()
        );

        config.listen_port = 23456;
        service
            .persist_ephemeral_listen_port_if_needed(&config, 34567)
            .await
            .unwrap();
        assert_eq!(
            db.get_global_proxy_config().await.unwrap().listen_port,
            23456
        );
        assert_app_proxy_configs_unchanged(&db, &configs).await;
    }

    #[tokio::test]
    async fn unsupported_apps_are_rejected_before_proxy_side_effects() {
        let db = Arc::new(Database::memory().expect("init db"));
        let service = ProxyService::new(db);

        assert!(service
            .set_takeover_for_app("opencode", true)
            .await
            .is_err());
        assert!(!service.is_running().await);
        assert!(service.switch_proxy_target("pi", "missing").await.is_err());
    }

    async fn running_codex_base_url(service: &ProxyService) -> String {
        let status = service.get_status().await.expect("get proxy status");
        format!("http://127.0.0.1:{}/v1", status.port)
    }

    fn seed_codex_model_template() {
        let codex_dir = crate::codex_config::get_codex_config_dir();
        std::fs::create_dir_all(&codex_dir).expect("create codex dir");
        std::fs::write(
            codex_dir.join("models_cache.json"),
            serde_json::to_string(&serde_json::json!({
                "models": [{
                    "slug": "gpt-5.5",
                    "display_name": "GPT-5.5",
                    "model_messages": { "instructions_template": "t" },
                    "additional_speed_tiers": [],
                    "context_window": 128000
                }]
            }))
            .expect("serialize models_cache"),
        )
        .expect("write models_cache.json");
    }

    #[test]
    fn managed_account_claude_takeover_uses_auth_token_placeholder() {
        let mut provider = Provider::with_id(
            "copilot".to_string(),
            "GitHub Copilot".to_string(),
            json!({
                "env": {
                    "ANTHROPIC_BASE_URL": "https://api.githubcopilot.com",
                    "ANTHROPIC_MODEL": "claude-haiku-4.5"
                }
            }),
            None,
        );
        provider.meta = Some(ProviderMeta {
            provider_type: Some("github_copilot".to_string()),
            ..Default::default()
        });

        let mut live_config = provider.settings_config.clone();
        ProxyService::apply_claude_takeover_fields_for_provider(
            &mut live_config,
            "http://127.0.0.1:15721",
            &provider,
        );

        let env = live_config
            .get("env")
            .and_then(|value| value.as_object())
            .expect("env should exist");
        assert_eq!(
            env.get("ANTHROPIC_AUTH_TOKEN")
                .and_then(|value| value.as_str()),
            Some(PROXY_TOKEN_PLACEHOLDER)
        );
        assert!(
            env.get("ANTHROPIC_API_KEY").is_none(),
            "API_KEY placeholders trigger Claude Code's custom-key approval prompt (defaults to No), landing users in Not logged in"
        );
    }

    #[test]
    fn managed_account_claude_takeover_sources_copilot_models_from_provider() {
        let mut provider = Provider::with_id(
            "copilot".to_string(),
            "GitHub Copilot".to_string(),
            json!({
                "env": {
                    "ANTHROPIC_BASE_URL": "https://api.githubcopilot.com",
                    "ANTHROPIC_MODEL": "claude-sonnet-4.6",
                    "ANTHROPIC_DEFAULT_HAIKU_MODEL": "claude-haiku-4.5",
                    "ANTHROPIC_DEFAULT_SONNET_MODEL": "claude-sonnet-4.6",
                    "ANTHROPIC_DEFAULT_OPUS_MODEL": "claude-sonnet-4.6",
                    "CLAUDE_CODE_SUBAGENT_MODEL": "claude-sonnet-4.6[1M]"
                }
            }),
            None,
        );
        provider.meta = Some(ProviderMeta {
            provider_type: Some("github_copilot".to_string()),
            ..Default::default()
        });

        let mut live_config = json!({
            "env": {
                "ANTHROPIC_BASE_URL": "https://stale.example.com",
                "ANTHROPIC_API_KEY": "stale-key",
                "ANTHROPIC_MODEL": "stale-model",
                "ANTHROPIC_DEFAULT_HAIKU_MODEL": "stale-haiku",
                "ANTHROPIC_DEFAULT_HAIKU_MODEL_NAME": "Stale Haiku",
                "ANTHROPIC_DEFAULT_SONNET_MODEL": "stale-sonnet",
                "ANTHROPIC_DEFAULT_SONNET_MODEL_NAME": "Stale Sonnet",
                "ANTHROPIC_DEFAULT_OPUS_MODEL": "stale-opus",
                "ANTHROPIC_DEFAULT_OPUS_MODEL_NAME": "Stale Opus",
                "CLAUDE_CODE_SUBAGENT_MODEL": "stale-subagent"
            }
        });
        ProxyService::apply_claude_takeover_fields_for_provider(
            &mut live_config,
            "http://127.0.0.1:15721",
            &provider,
        );

        let env = live_config
            .get("env")
            .and_then(|value| value.as_object())
            .expect("env should exist");
        assert_env_str(env, "ANTHROPIC_MODEL", None);
        assert_env_str(
            env,
            "ANTHROPIC_DEFAULT_HAIKU_MODEL",
            Some("claude-haiku-4-5"),
        );
        assert_env_str(
            env,
            "ANTHROPIC_DEFAULT_HAIKU_MODEL_NAME",
            Some("claude-haiku-4.5"),
        );
        assert_env_str(
            env,
            "ANTHROPIC_DEFAULT_SONNET_MODEL",
            Some("claude-sonnet-5"),
        );
        assert_env_str(
            env,
            "ANTHROPIC_DEFAULT_SONNET_MODEL_NAME",
            Some("claude-sonnet-4.6"),
        );
        assert_env_str(env, "ANTHROPIC_DEFAULT_OPUS_MODEL", Some("claude-opus-5"));
        assert_env_str(
            env,
            "ANTHROPIC_DEFAULT_OPUS_MODEL_NAME",
            Some("claude-sonnet-4.6"),
        );
        assert_env_str(
            env,
            "CLAUDE_CODE_SUBAGENT_MODEL",
            Some("claude-sonnet-4.6[1M]"),
        );
        assert_env_str(env, "ANTHROPIC_AUTH_TOKEN", Some(PROXY_TOKEN_PLACEHOLDER));
        assert_env_str(env, "ANTHROPIC_API_KEY", None);
    }

    #[test]
    fn managed_account_claude_takeover_removes_stale_subagent_model_when_provider_omits_it() {
        let mut provider = Provider::with_id(
            "codex".to_string(),
            "Codex".to_string(),
            json!({
                "env": {
                    "ANTHROPIC_BASE_URL": "https://chatgpt.com/backend-api/codex",
                    "ANTHROPIC_DEFAULT_SONNET_MODEL": "provider-sonnet"
                }
            }),
            None,
        );
        provider.meta = Some(ProviderMeta {
            provider_type: Some("codex_oauth".to_string()),
            ..Default::default()
        });

        let mut live_config = json!({
            "env": {
                "ANTHROPIC_BASE_URL": "https://stale.example.com",
                "ANTHROPIC_API_KEY": "stale-key",
                "CLAUDE_CODE_SUBAGENT_MODEL": "stale-subagent"
            }
        });
        ProxyService::apply_claude_takeover_fields_for_provider(
            &mut live_config,
            "http://127.0.0.1:15721",
            &provider,
        );

        let env = live_config
            .get("env")
            .and_then(|value| value.as_object())
            .expect("env should exist");
        assert_env_str(env, "CLAUDE_CODE_SUBAGENT_MODEL", None);
    }

    #[test]
    fn managed_account_claude_takeover_sources_codex_models_from_provider() {
        let mut provider = Provider::with_id(
            "codex".to_string(),
            "Codex".to_string(),
            json!({
                "env": {
                    "ANTHROPIC_BASE_URL": "https://chatgpt.com/backend-api/codex",
                    "ANTHROPIC_MODEL": "gpt-5.4",
                    "ANTHROPIC_DEFAULT_HAIKU_MODEL": "gpt-5.4-mini",
                    "ANTHROPIC_DEFAULT_SONNET_MODEL": "gpt-5.4",
                    "ANTHROPIC_DEFAULT_OPUS_MODEL": "gpt-5.4"
                }
            }),
            None,
        );
        provider.meta = Some(ProviderMeta {
            provider_type: Some("codex_oauth".to_string()),
            ..Default::default()
        });

        let mut live_config = json!({
            "env": {
                "ANTHROPIC_BASE_URL": "https://stale.example.com",
                "ANTHROPIC_AUTH_TOKEN": "stale-token",
                "ANTHROPIC_MODEL": "stale-model",
                "ANTHROPIC_DEFAULT_HAIKU_MODEL": "stale-haiku",
                "ANTHROPIC_DEFAULT_HAIKU_MODEL_NAME": "Stale Haiku",
                "ANTHROPIC_DEFAULT_SONNET_MODEL": "stale-sonnet",
                "ANTHROPIC_DEFAULT_SONNET_MODEL_NAME": "Stale Sonnet",
                "ANTHROPIC_DEFAULT_OPUS_MODEL": "stale-opus",
                "ANTHROPIC_DEFAULT_OPUS_MODEL_NAME": "Stale Opus"
            }
        });
        ProxyService::apply_claude_takeover_fields_for_provider(
            &mut live_config,
            "http://127.0.0.1:15721",
            &provider,
        );

        let env = live_config
            .get("env")
            .and_then(|value| value.as_object())
            .expect("env should exist");
        assert_env_str(env, "ANTHROPIC_MODEL", None);
        assert_env_str(
            env,
            "ANTHROPIC_DEFAULT_HAIKU_MODEL",
            Some("claude-haiku-4-5"),
        );
        assert_env_str(
            env,
            "ANTHROPIC_DEFAULT_HAIKU_MODEL_NAME",
            Some("gpt-5.4-mini"),
        );
        assert_env_str(
            env,
            "ANTHROPIC_DEFAULT_SONNET_MODEL",
            Some("claude-sonnet-5"),
        );
        assert_env_str(env, "ANTHROPIC_DEFAULT_SONNET_MODEL_NAME", Some("gpt-5.4"));
        assert_env_str(env, "ANTHROPIC_DEFAULT_OPUS_MODEL", Some("claude-opus-5"));
        assert_env_str(env, "ANTHROPIC_DEFAULT_OPUS_MODEL_NAME", Some("gpt-5.4"));
        // Codex 系只保留 AUTH_TOKEN；双键会触发 Claude Code 告警（#4919）
        assert_env_str(env, "ANTHROPIC_API_KEY", None);
        assert_env_str(env, "ANTHROPIC_AUTH_TOKEN", Some(PROXY_TOKEN_PLACEHOLDER));
    }

    #[test]
    fn managed_account_claude_takeover_codex_injects_auth_token_without_preexisting_key() {
        let mut provider = Provider::with_id(
            "codex".to_string(),
            "Codex".to_string(),
            json!({
                "env": {
                    "ANTHROPIC_BASE_URL": "https://chatgpt.com/backend-api/codex"
                }
            }),
            None,
        );
        provider.meta = Some(ProviderMeta {
            provider_type: Some("codex_oauth".to_string()),
            ..Default::default()
        });

        // 全新安装/热切换形态：传入的 env 没有任何 token 键。
        let mut live_config = provider.settings_config.clone();
        ProxyService::apply_claude_takeover_fields_for_provider(
            &mut live_config,
            "http://127.0.0.1:15721",
            &provider,
        );

        let env = live_config
            .get("env")
            .and_then(|value| value.as_object())
            .expect("env should exist");
        assert_env_str(env, "ANTHROPIC_API_KEY", None);
        assert_env_str(env, "ANTHROPIC_AUTH_TOKEN", Some(PROXY_TOKEN_PLACEHOLDER));
    }

    #[test]
    fn managed_account_claude_takeover_xai_keeps_one_auth_key() {
        let mut provider = Provider::with_id(
            "xai".to_string(),
            "xAI".to_string(),
            json!({
                "env": {
                    "ANTHROPIC_BASE_URL": "https://api.x.ai/v1"
                }
            }),
            None,
        );
        provider.meta = Some(ProviderMeta {
            provider_type: Some("xai_oauth".to_string()),
            ..Default::default()
        });

        let mut live_config = json!({
            "env": {
                "ANTHROPIC_AUTH_TOKEN": "old-token",
                "ANTHROPIC_API_KEY": "old-key",
                "OPENAI_API_KEY": "old-openai-key"
            }
        });
        ProxyService::apply_claude_takeover_fields_for_provider(
            &mut live_config,
            "http://127.0.0.1:15721",
            &provider,
        );

        let env = live_config
            .get("env")
            .and_then(Value::as_object)
            .expect("env should exist");
        assert_env_str(env, "ANTHROPIC_AUTH_TOKEN", Some(PROXY_TOKEN_PLACEHOLDER));
        assert_env_str(env, "ANTHROPIC_API_KEY", None);
        assert_env_str(env, "OPENAI_API_KEY", None);
    }

    #[test]
    fn managed_account_claude_takeover_codex_by_base_url_keeps_auth_token() {
        // 无 provider_type meta、仅凭 base_url 识别为受管 codex 的供应商，
        // 也必须保留 AUTH_TOKEN 占位符（与策略选择共用同一判定族）。
        let provider = Provider::with_id(
            "codex-url-only".to_string(),
            "Codex (URL only)".to_string(),
            json!({
                "env": {
                    "ANTHROPIC_BASE_URL": "https://chatgpt.com/backend-api/codex"
                }
            }),
            None,
        );
        assert!(provider.uses_managed_account_auth());
        assert!(!provider.is_codex_oauth());

        let mut live_config = provider.settings_config.clone();
        ProxyService::apply_claude_takeover_fields_for_provider(
            &mut live_config,
            "http://127.0.0.1:15721",
            &provider,
        );

        let env = live_config
            .get("env")
            .and_then(|value| value.as_object())
            .expect("env should exist");
        assert_env_str(env, "ANTHROPIC_API_KEY", None);
        assert_env_str(env, "ANTHROPIC_AUTH_TOKEN", Some(PROXY_TOKEN_PLACEHOLDER));
    }

    // #4919 复现场景：从第三方 Claude 供应商（live 已有 AUTH_TOKEN）切换到
    // Codex 受管供应商时，只应保留 AUTH_TOKEN 占位符，不得同时写入 API_KEY。
    #[test]
    fn managed_account_claude_takeover_codex_from_third_party_keeps_single_auth_key() {
        let mut provider = Provider::with_id(
            "codex".to_string(),
            "Codex".to_string(),
            json!({
                "env": {
                    "ANTHROPIC_BASE_URL": "https://chatgpt.com/backend-api/codex"
                }
            }),
            None,
        );
        provider.meta = Some(ProviderMeta {
            provider_type: Some("codex_oauth".to_string()),
            ..Default::default()
        });

        let mut live_config = json!({
            "env": {
                "ANTHROPIC_BASE_URL": "https://api.deepseek.com/anthropic",
                "ANTHROPIC_AUTH_TOKEN": "sk-third-party"
            }
        });
        ProxyService::apply_claude_takeover_fields_for_provider(
            &mut live_config,
            "http://127.0.0.1:15721",
            &provider,
        );

        let env = live_config
            .get("env")
            .and_then(|value| value.as_object())
            .expect("env should exist");
        assert_env_str(env, "ANTHROPIC_AUTH_TOKEN", Some(PROXY_TOKEN_PLACEHOLDER));
        assert_env_str(env, "ANTHROPIC_API_KEY", None);
    }

    #[test]
    fn managed_account_claude_takeover_copilot_defaults_to_auth_token() {
        let mut provider = Provider::with_id(
            "copilot".to_string(),
            "GitHub Copilot".to_string(),
            json!({
                "env": {
                    "ANTHROPIC_BASE_URL": "https://api.githubcopilot.com"
                }
            }),
            None,
        );
        provider.meta = Some(ProviderMeta {
            provider_type: Some("github_copilot".to_string()),
            ..Default::default()
        });

        let mut live_config = json!({
            "env": {
                "ANTHROPIC_BASE_URL": "https://stale.example.com",
                "ANTHROPIC_AUTH_TOKEN": "stale-token",
                "ANTHROPIC_API_KEY": "stale-key"
            }
        });
        ProxyService::apply_claude_takeover_fields_for_provider(
            &mut live_config,
            "http://127.0.0.1:15721",
            &provider,
        );

        let env = live_config
            .get("env")
            .and_then(|value| value.as_object())
            .expect("env should exist");
        // Default Copilot takeover injects AUTH_TOKEN: the API_KEY placeholder
        // triggers Claude Code's custom-key approval prompt (defaults to
        // "No (recommended)"), which lands users in "Not logged in".
        assert_env_str(env, "ANTHROPIC_AUTH_TOKEN", Some(PROXY_TOKEN_PLACEHOLDER));
        assert_env_str(env, "ANTHROPIC_API_KEY", None);
    }

    #[test]
    fn managed_account_claude_takeover_copilot_honors_api_key_field_choice() {
        let mut provider = Provider::with_id(
            "copilot".to_string(),
            "GitHub Copilot".to_string(),
            json!({
                "env": {
                    "ANTHROPIC_BASE_URL": "https://api.githubcopilot.com"
                }
            }),
            None,
        );
        provider.meta = Some(ProviderMeta {
            provider_type: Some("github_copilot".to_string()),
            api_key_field: Some("ANTHROPIC_API_KEY".to_string()),
            ..Default::default()
        });

        let mut live_config = json!({
            "env": {
                "ANTHROPIC_BASE_URL": "https://stale.example.com",
                "ANTHROPIC_AUTH_TOKEN": "stale-token"
            }
        });
        ProxyService::apply_claude_takeover_fields_for_provider(
            &mut live_config,
            "http://127.0.0.1:15721",
            &provider,
        );

        let env = live_config
            .get("env")
            .and_then(|value| value.as_object())
            .expect("env should exist");
        // Explicit API-key-field choice keeps the API_KEY placeholder to avoid
        // conflicting with the /login-managed key (#1049).
        assert_env_str(env, "ANTHROPIC_API_KEY", Some(PROXY_TOKEN_PLACEHOLDER));
        assert_env_str(env, "ANTHROPIC_AUTH_TOKEN", None);
    }

    #[test]
    fn normal_claude_takeover_without_token_keeps_auth_token_fallback() {
        let mut live_config = json!({
            "env": {
                "ANTHROPIC_BASE_URL": "https://api.example.com",
                "ANTHROPIC_MODEL": "claude-haiku-4.5"
            }
        });

        ProxyService::apply_claude_takeover_fields(&mut live_config, "http://127.0.0.1:15721");

        assert_eq!(
            live_config
                .get("env")
                .and_then(|env| env.get("ANTHROPIC_AUTH_TOKEN"))
                .and_then(|value| value.as_str()),
            Some(PROXY_TOKEN_PLACEHOLDER)
        );
        assert!(
            live_config
                .get("env")
                .and_then(|env| env.get("ANTHROPIC_API_KEY"))
                .is_none(),
            "non-managed providers should retain the legacy fallback behavior"
        );
    }

    #[tokio::test]
    #[serial]
    async fn codex_takeover_works_after_repairing_an_unselected_official_seed() {
        let _home = TempHome::new();
        crate::settings::reload_settings().expect("reload settings");
        let db = Arc::new(Database::memory().expect("init db"));
        use_ephemeral_proxy_port(&db).await;
        db.init_default_official_providers().expect("seed");
        db.set_current_provider("codex", "missing")
            .expect("simulate old database");
        db.init_default_official_providers()
            .expect("startup repair");

        let auth = json!({
            "auth_mode": "chatgpt",
            "tokens": { "id_token": "test-id", "access_token": "test-access" }
        });
        crate::codex_config::write_codex_live_atomic(&auth, Some("model = \"gpt-5.4\"\n"))
            .expect("seed native Codex config");
        let service = ProxyService::new(db);
        service
            .set_takeover_for_app("codex", true)
            .await
            .expect("enable Codex routing");
        assert!(service.get_takeover_status().await.expect("status").codex);
        let config = std::fs::read_to_string(crate::codex_config::get_codex_config_path())
            .expect("read routed config");
        assert!(crate::codex_config::codex_config_has_official_proxy_route(
            &config
        ));
        assert!(!config.contains(":0"));
        assert_eq!(
            crate::config::read_json_file::<Value>(&crate::codex_config::get_codex_auth_path())
                .expect("read auth"),
            auth
        );
        service.stop_with_restore().await.expect("stop and restore");
        assert_eq!(
            crate::config::read_json_file::<Value>(&crate::codex_config::get_codex_auth_path())
                .expect("restored auth"),
            auth
        );
    }

    #[tokio::test]
    #[serial]
    async fn start_with_takeover_ephemeral_port_writes_actual_live_url() {
        let _home = TempHome::new();
        crate::settings::reload_settings().expect("reload settings");

        let db = Arc::new(Database::memory().expect("init db"));
        use_ephemeral_proxy_port(&db).await;
        let service = ProxyService::new(db.clone());

        let provider = Provider::with_id(
            "p1".to_string(),
            "P1".to_string(),
            json!({
                "env": {
                    "ANTHROPIC_API_KEY": "provider-key",
                    "ANTHROPIC_BASE_URL": "https://api.anthropic.com"
                }
            }),
            None,
        );
        db.save_provider("claude", &provider)
            .expect("save provider");
        db.set_current_provider("claude", "p1")
            .expect("set db current provider");
        crate::settings::set_current_provider(&AppType::Claude, Some("p1"))
            .expect("set local current provider");
        service
            .write_claude_live(&json!({
                "env": {
                    "ANTHROPIC_API_KEY": "live-key",
                    "ANTHROPIC_BASE_URL": "https://api.anthropic.com"
                }
            }))
            .expect("seed claude live config");

        let info = service
            .start_with_takeover()
            .await
            .expect("start proxy with takeover");
        assert_ne!(info.port, 0, "OS should assign a concrete port");

        let stored_config = db.get_proxy_config().await.expect("read proxy config");
        assert_eq!(
            stored_config.listen_port, info.port,
            "resolved dynamic port should be persisted for DB-only proxy URL paths"
        );

        let live = service.read_claude_live().expect("read taken-over live");
        let base_url = live
            .get("env")
            .and_then(|env| env.get("ANTHROPIC_BASE_URL"))
            .and_then(|value| value.as_str())
            .expect("taken-over base url");
        assert_eq!(base_url, format!("http://127.0.0.1:{}", info.port));
        assert!(
            !base_url.contains(":0"),
            "takeover must never write an unresolved :0 port"
        );

        service
            .stop_with_restore()
            .await
            .expect("stop proxy and restore live config");
    }

    #[tokio::test]
    #[serial]
    async fn update_config_reprojection_waits_for_codex_switch_lock_before_rebuilding_live_auth() {
        use tokio::time::{sleep, timeout, Duration};

        let _home = TempHome::new();
        crate::settings::reload_settings().expect("reload settings");

        let db = Arc::new(Database::memory().expect("init db"));
        use_ephemeral_proxy_port(&db).await;
        let state = crate::store::AppState::new(db.clone());
        state
            .codex_oauth_manager
            .add_test_account_with_user_identity("acct-managed", "managed-access", "managed-user")
            .await
            .expect("seed managed account");

        let mut provider = Provider::with_id(
            "managed-official".to_string(),
            "OpenAI Official".to_string(),
            json!({ "auth": {}, "config": "model = \"gpt-5.4\"\n" }),
            None,
        );
        provider.category = Some("official".to_string());
        provider.meta = Some(ProviderMeta {
            auth_binding: Some(AuthBinding {
                source: AuthBindingSource::ManagedAccount,
                auth_provider: Some("codex_oauth".to_string()),
                account_id: Some("acct-managed".to_string()),
            }),
            ..Default::default()
        });
        db.save_provider(AppType::Codex.as_str(), &provider)
            .expect("save managed official provider");
        db.set_current_provider(AppType::Codex.as_str(), &provider.id)
            .expect("set DB current provider");
        crate::settings::set_current_provider(&AppType::Codex, Some(&provider.id))
            .expect("set local current provider");

        let initial_info = state
            .proxy_service
            .start()
            .await
            .expect("start proxy server");
        db.save_live_backup(
            AppType::Codex.as_str(),
            &serde_json::to_string(&provider.settings_config).expect("serialize backup"),
        )
        .await
        .expect("seed takeover backup");
        let mut codex_proxy_config = db
            .get_proxy_config_for_app(AppType::Codex.as_str())
            .await
            .expect("get Codex proxy config");
        codex_proxy_config.enabled = true;
        db.update_proxy_config_for_app(codex_proxy_config)
            .await
            .expect("enable Codex takeover state");
        state
            .proxy_service
            .sync_codex_live_from_provider_while_proxy_active(&provider)
            .await
            .expect("seed managed Codex takeover Live config");
        assert!(crate::codex_config::get_codex_auth_path().exists());
        assert!(crate::codex_config::codex_managed_oauth_live_auth_marker_exists());

        let port_reservation =
            std::net::TcpListener::bind(("127.0.0.1", 0)).expect("reserve replacement port");
        let replacement_port = port_reservation
            .local_addr()
            .expect("read replacement port")
            .port();
        assert_ne!(replacement_port, initial_info.port);
        drop(port_reservation);

        let switch_guard = state
            .proxy_service
            .lock_switch_for_app(AppType::Codex.as_str())
            .await;
        let mut new_config = state
            .proxy_service
            .get_config()
            .await
            .expect("get current proxy config");
        new_config.listen_port = replacement_port;
        let service_for_update = state.proxy_service.clone();
        let mut update_task =
            tokio::spawn(async move { service_for_update.update_config(&new_config).await });

        timeout(Duration::from_secs(5), async {
            loop {
                let status = state
                    .proxy_service
                    .get_status()
                    .await
                    .expect("get restarted proxy status");
                if status.port == replacement_port {
                    break;
                }
                tokio::task::yield_now().await;
            }
        })
        .await
        .expect("proxy should restart on the replacement port");
        sleep(Duration::from_millis(50)).await;
        assert!(
            !update_task.is_finished(),
            "update_config must wait for the Codex switch lock before re-projecting Live auth"
        );

        // Perform the credential-removal critical section while owning the same
        // lock. Once released, update_config must rebuild from current manager
        // state instead of a credential bundle prepared before removal.
        state
            .codex_oauth_manager
            .remove_account("acct-managed")
            .await
            .expect("remove managed account while switch lock is held");
        assert!(!crate::codex_config::get_codex_auth_path().exists());
        assert!(!crate::codex_config::codex_managed_oauth_live_auth_marker_exists());
        drop(switch_guard);

        let _update_result = timeout(Duration::from_secs(5), &mut update_task)
            .await
            .expect("update_config should finish after releasing the Codex switch lock")
            .expect("join update_config task");
        assert!(
            !crate::codex_config::get_codex_auth_path().exists(),
            "post-removal restart reprojection must not recreate auth.json"
        );
        assert!(
            !crate::codex_config::codex_managed_oauth_live_auth_marker_exists(),
            "post-removal restart reprojection must not recreate the ownership marker"
        );

        state.proxy_service.stop().await.expect("stop proxy server");
    }

    #[test]
    #[serial]
    fn codex_custom_provider_live_write_preserves_oauth_auth_json() {
        let _home = TempHome::new();
        crate::settings::reload_settings().expect("reload settings");
        crate::settings::update_settings(crate::settings::AppSettings {
            preserve_codex_official_auth_on_switch: true,
            ..Default::default()
        })
        .expect("enable Codex official auth preservation");

        let db = Arc::new(Database::memory().expect("init db"));
        let service = ProxyService::new(db);
        let oauth_auth = json!({
            "auth_mode": "chatgpt",
            "tokens": {
                "id_token": "oauth-id",
                "access_token": "oauth-access"
            }
        });
        crate::codex_config::write_codex_live_atomic(
            &oauth_auth,
            Some(
                r#"model_provider = "openai"
model = "gpt-5-codex"
"#,
            ),
        )
        .expect("seed live OAuth auth");

        let mut provider = Provider::with_id(
            "rightcode".to_string(),
            "RightCode".to_string(),
            json!({
                "auth": {
                    "OPENAI_API_KEY": "rightcode-key"
                },
                "config": r#"model_provider = "rightcode"
model = "gpt-5-codex"

[model_providers.rightcode]
name = "RightCode"
base_url = "https://rightcode.example/v1"
wire_api = "responses"
"#
            }),
            None,
        );
        provider.category = Some("custom".to_string());
        let takeover_settings = json!({
            "auth": {
                "OPENAI_API_KEY": PROXY_TOKEN_PLACEHOLDER
            },
            "config": r#"model_provider = "rightcode"
model = "gpt-5-codex"

[model_providers.rightcode]
name = "RightCode"
base_url = "http://127.0.0.1:15721/v1"
wire_api = "responses"
"#
        });

        service
            .write_codex_live_for_provider(&takeover_settings, Some(&provider))
            .expect("write provider-driven Codex live config");

        let live_auth: Value =
            crate::config::read_json_file(&crate::codex_config::get_codex_auth_path())
                .expect("read live auth");
        assert_eq!(
            live_auth, oauth_auth,
            "third-party Codex proxy writes must not overwrite ChatGPT OAuth login state"
        );

        let live_config = std::fs::read_to_string(crate::codex_config::get_codex_config_path())
            .expect("read live config");
        assert!(
            live_config.contains("experimental_bearer_token"),
            "proxy placeholder should move into config.toml instead of auth.json"
        );
        assert!(
            live_config.contains(PROXY_TOKEN_PLACEHOLDER),
            "live config should carry the proxy placeholder token"
        );

        crate::settings::update_settings(crate::settings::AppSettings::default())
            .expect("reset settings");
    }

    #[tokio::test]
    #[serial]
    async fn codex_takeover_preserves_oauth_auth_json_when_preserve_enabled() {
        let _home = TempHome::new();
        crate::settings::reload_settings().expect("reload settings");
        crate::settings::update_settings(crate::settings::AppSettings {
            preserve_codex_official_auth_on_switch: true,
            ..Default::default()
        })
        .expect("enable Codex official auth preservation");

        let db = Arc::new(Database::memory().expect("init db"));
        let service = ProxyService::new(db.clone());
        let oauth_auth = json!({
            "auth_mode": "chatgpt",
            "tokens": {
                "id_token": "oauth-id",
                "access_token": "oauth-access"
            }
        });
        let deepseek_live_config = r#"model_provider = "deepseek"
model = "deepseek-v4-flash"

[model_providers.deepseek]
name = "DeepSeek"
base_url = "https://api.deepseek.com/v1"
wire_api = "responses"
experimental_bearer_token = "deepseek-key"
"#;
        crate::codex_config::write_codex_live_atomic(&oauth_auth, Some(deepseek_live_config))
            .expect("seed live OAuth auth with DeepSeek config");

        let mut provider = Provider::with_id(
            "deepseek".to_string(),
            "DeepSeek".to_string(),
            json!({
                "auth": {
                    "OPENAI_API_KEY": "deepseek-key"
                },
                "config": r#"model_provider = "deepseek"
model = "deepseek-v4-flash"

[model_providers.deepseek]
name = "DeepSeek"
base_url = "https://api.deepseek.com/v1"
wire_api = "responses"
"#
            }),
            None,
        );
        provider.category = Some("cn_official".to_string());
        db.save_provider("codex", &provider)
            .expect("save DeepSeek provider");
        db.set_current_provider("codex", "deepseek")
            .expect("set current provider");
        crate::settings::set_current_provider(&AppType::Codex, Some("deepseek"))
            .expect("set local current provider");

        service
            .takeover_live_config_strict(&AppType::Codex)
            .await
            .expect("take over Codex live config");

        let live_auth: Value =
            crate::config::read_json_file(&crate::codex_config::get_codex_auth_path())
                .expect("read live auth");
        assert_eq!(
            live_auth, oauth_auth,
            "Codex takeover should not overwrite ChatGPT OAuth auth when preservation is enabled"
        );

        let live_config = std::fs::read_to_string(crate::codex_config::get_codex_config_path())
            .expect("read live config");
        assert!(
            live_config.contains(PROXY_TOKEN_PLACEHOLDER),
            "takeover placeholder should move into config.toml"
        );
        assert!(
            service.detect_takeover_in_live_config_for_app(&AppType::Codex),
            "Codex takeover detection should recognize config.toml placeholders"
        );

        crate::settings::update_settings(crate::settings::AppSettings::default())
            .expect("reset settings");
    }

    #[tokio::test]
    #[serial]
    async fn codex_takeover_preserves_oauth_auth_json_even_when_provider_category_is_official() {
        let _home = TempHome::new();
        crate::settings::reload_settings().expect("reload settings");
        crate::settings::update_settings(crate::settings::AppSettings {
            preserve_codex_official_auth_on_switch: true,
            ..Default::default()
        })
        .expect("enable Codex official auth preservation");

        let db = Arc::new(Database::memory().expect("init db"));
        let service = ProxyService::new(db.clone());
        let oauth_auth = json!({
            "auth_mode": "chatgpt",
            "tokens": {
                "id_token": "oauth-id",
                "access_token": "oauth-access"
            }
        });
        let deepseek_live_config = r#"model_provider = "deepseek"
model = "deepseek-v4-flash"

[model_providers.deepseek]
name = "DeepSeek"
base_url = "https://api.deepseek.com/v1"
wire_api = "responses"
experimental_bearer_token = "deepseek-key"
"#;
        crate::codex_config::write_codex_live_atomic(&oauth_auth, Some(deepseek_live_config))
            .expect("seed live OAuth auth with DeepSeek config");

        let mut provider = Provider::with_id(
            "deepseek".to_string(),
            "DeepSeek".to_string(),
            json!({
                "auth": {
                    "OPENAI_API_KEY": "deepseek-key"
                },
                "config": r#"model_provider = "deepseek"
model = "deepseek-v4-flash"

[model_providers.deepseek]
name = "DeepSeek"
base_url = "https://api.deepseek.com/v1"
wire_api = "responses"
"#
            }),
            None,
        );
        provider.category = Some("official".to_string());
        db.save_provider("codex", &provider)
            .expect("save misclassified DeepSeek provider");
        db.set_current_provider("codex", "deepseek")
            .expect("set current provider");
        crate::settings::set_current_provider(&AppType::Codex, Some("deepseek"))
            .expect("set local current provider");

        service
            .takeover_live_config_strict(&AppType::Codex)
            .await
            .expect("take over Codex live config");

        let live_auth: Value =
            crate::config::read_json_file(&crate::codex_config::get_codex_auth_path())
                .expect("read live auth");
        assert_eq!(
            live_auth, oauth_auth,
            "Codex takeover must not rewrite auth.json when preservation is enabled, even if provider category is stale or misclassified"
        );

        let live_config = std::fs::read_to_string(crate::codex_config::get_codex_config_path())
            .expect("read live config");
        assert!(
            live_config.contains(PROXY_TOKEN_PLACEHOLDER),
            "takeover placeholder should move into config.toml"
        );

        crate::settings::update_settings(crate::settings::AppSettings::default())
            .expect("reset settings");
    }

    #[tokio::test]
    #[serial]
    async fn codex_takeover_hot_switches_between_builtin_official_and_third_party() {
        let _home = TempHome::new();
        crate::settings::reload_settings().expect("reload settings");
        // Exercise the default setting: takeover itself must now preserve native
        // auth regardless of the legacy compatibility toggle.
        crate::settings::update_settings(crate::settings::AppSettings::default())
            .expect("reset settings");

        let db = Arc::new(Database::memory().expect("init db"));
        use_ephemeral_proxy_port(&db).await;
        let service = ProxyService::new(db.clone());
        let oauth_auth = json!({
            "auth_mode": "chatgpt",
            "tokens": {
                "id_token": "oauth-id",
                "access_token": "oauth-access"
            }
        });
        crate::codex_config::write_codex_live_atomic(&oauth_auth, Some("model = \"gpt-5.4\"\n"))
            .expect("seed official live config");

        let mut official = Provider::with_id(
            "codex-official".to_string(),
            "OpenAI Official".to_string(),
            json!({ "auth": {}, "config": "model = \"gpt-5.4\"\n" }),
            None,
        );
        official.category = Some("official".to_string());
        db.save_provider("codex", &official)
            .expect("save official provider");

        let mut third_party = Provider::with_id(
            "rightcode".to_string(),
            "RightCode".to_string(),
            json!({
                "auth": { "OPENAI_API_KEY": "rightcode-key" },
                "config": r#"model_provider = "rightcode"

[model_providers.rightcode]
name = "RightCode"
base_url = "https://rightcode.example/v1"
wire_api = "responses"
"#
            }),
            None,
        );
        third_party.category = Some("custom".to_string());
        db.save_provider("codex", &third_party)
            .expect("save third-party provider");
        db.set_current_provider("codex", "codex-official")
            .expect("set current provider");
        crate::settings::set_current_provider(&AppType::Codex, Some("codex-official"))
            .expect("set local current provider");

        service
            .set_takeover_for_app("codex", true)
            .await
            .expect("enable official takeover");

        let read_auth = || -> Value {
            crate::config::read_json_file(&crate::codex_config::get_codex_auth_path())
                .expect("read live auth")
        };
        assert_eq!(read_auth(), oauth_auth);
        let official_live = std::fs::read_to_string(crate::codex_config::get_codex_config_path())
            .expect("read official takeover config");
        assert!(crate::codex_config::codex_config_has_official_proxy_route(
            &official_live
        ));
        assert!(official_live.contains("requires_openai_auth = true"));
        assert!(!official_live.contains(PROXY_TOKEN_PLACEHOLDER));

        service
            .hot_switch_provider("codex", "rightcode")
            .await
            .expect("switch to third-party provider");
        assert_eq!(
            read_auth(),
            oauth_auth,
            "third-party route must preserve OAuth"
        );
        let third_party_live =
            std::fs::read_to_string(crate::codex_config::get_codex_config_path())
                .expect("read third-party takeover config");
        assert!(third_party_live.contains(PROXY_TOKEN_PLACEHOLDER));
        assert!(!crate::codex_config::codex_config_has_official_proxy_route(
            &third_party_live
        ));

        service
            .hot_switch_provider("codex", "codex-official")
            .await
            .expect("switch back to official provider");
        assert_eq!(
            read_auth(),
            oauth_auth,
            "official switch must reuse native OAuth"
        );
        let official_live = std::fs::read_to_string(crate::codex_config::get_codex_config_path())
            .expect("read restored official takeover config");
        assert!(crate::codex_config::codex_config_has_official_proxy_route(
            &official_live
        ));
        assert!(!official_live.contains(PROXY_TOKEN_PLACEHOLDER));

        service
            .set_takeover_for_app("codex", false)
            .await
            .expect("disable takeover");
        assert_eq!(read_auth(), oauth_auth);
    }

    #[tokio::test]
    #[serial]
    async fn codex_takeover_hot_switch_adopts_and_clears_outgoing_managed_auth() {
        let _home = TempHome::new();
        crate::settings::reload_settings().expect("reload settings");
        crate::settings::update_settings(crate::settings::AppSettings::default())
            .expect("reset settings");

        let db = Arc::new(Database::memory().expect("init db"));
        use_ephemeral_proxy_port(&db).await;
        let service = ProxyService::new(db.clone());
        service
            .codex_oauth_manager
            .add_test_account_with_user_identity("acct-managed", "managed-access", "managed-user")
            .await
            .expect("seed managed account");

        let mut managed = Provider::with_id(
            "managed-official".to_string(),
            "OpenAI Official".to_string(),
            json!({ "auth": {}, "config": "model = \"gpt-5.4\"\n" }),
            None,
        );
        managed.meta = Some(ProviderMeta {
            auth_binding: Some(AuthBinding {
                source: AuthBindingSource::ManagedAccount,
                auth_provider: Some("codex_oauth".to_string()),
                account_id: Some("acct-managed".to_string()),
            }),
            ..Default::default()
        });
        let mut third_party = Provider::with_id(
            "rightcode".to_string(),
            "RightCode".to_string(),
            json!({
                "auth": { "OPENAI_API_KEY": "rightcode-key" },
                "config": r#"model_provider = "rightcode"
[model_providers.rightcode]
name = "RightCode"
base_url = "https://rightcode.example/v1"
wire_api = "responses"
"#
            }),
            None,
        );
        third_party.category = Some("custom".to_string());
        db.save_provider("codex", &managed)
            .expect("save managed official");
        db.save_provider("codex", &third_party)
            .expect("save third party");
        db.set_current_provider("codex", &managed.id)
            .expect("set managed current");
        crate::settings::set_current_provider(&AppType::Codex, Some(&managed.id))
            .expect("set local current");
        crate::services::provider::write_live_with_common_config_for_codex_oauth_manager(
            db.as_ref(),
            &AppType::Codex,
            &managed,
            &service.codex_oauth_manager,
        )
        .expect("seed managed normal live config");

        service
            .set_takeover_for_app("codex", true)
            .await
            .expect("enable managed takeover");
        let id_token = crate::codex_config::test_codex_id_token("managed-user");
        crate::config::write_json_file(
            &crate::codex_config::get_codex_auth_path(),
            &crate::codex_config::codex_managed_oauth_auth_value(
                "acct-managed",
                "cli-access-r1",
                Some(&id_token),
                "cli-refresh-r1",
                "2099-02-01T00:00:00Z",
            ),
        )
        .expect("simulate CLI refresh during takeover");

        service
            .hot_switch_provider("codex", &third_party.id)
            .await
            .expect("hot switch managed official to third party");

        assert!(
            !crate::codex_config::get_codex_auth_path().exists(),
            "managed auth must not remain live after takeover hot-switch"
        );
        assert!(!crate::codex_config::codex_managed_oauth_live_auth_marker_exists());
        assert_eq!(
            service
                .codex_oauth_manager
                .test_refresh_token_for_account("acct-managed")
                .await
                .as_deref(),
            Some("cli-refresh-r1")
        );
        let backup = db
            .get_live_backup("codex")
            .await
            .expect("read backup")
            .expect("backup exists");
        let backup: Value = serde_json::from_str(&backup.original_config).expect("parse backup");
        assert_eq!(
            backup
                .pointer("/auth/OPENAI_API_KEY")
                .and_then(Value::as_str),
            Some("rightcode-key"),
            "stripping outgoing managed auth must preserve the target provider key"
        );
    }

    #[tokio::test]
    #[serial]
    async fn codex_active_takeover_hot_switches_between_managed_accounts() {
        let _home = TempHome::new();
        crate::settings::reload_settings().expect("reload settings");
        crate::settings::update_settings(crate::settings::AppSettings::default())
            .expect("reset settings");

        let db = Arc::new(Database::memory().expect("init db"));
        use_ephemeral_proxy_port(&db).await;
        let service = ProxyService::new(db.clone());
        service
            .codex_oauth_manager
            .add_test_account_with_user_identity("acct-managed-a", "managed-access-a", "user-a")
            .await
            .expect("seed managed account A");
        service
            .codex_oauth_manager
            .add_test_account_with_user_identity("acct-managed-b", "managed-access-b", "user-b")
            .await
            .expect("seed managed account B");

        let mut managed_a = Provider::with_id(
            "managed-a".to_string(),
            "OpenAI Official A".to_string(),
            json!({ "auth": {}, "config": "model = \"gpt-5.4\"\n" }),
            None,
        );
        managed_a.category = Some("official".to_string());
        managed_a.meta = Some(ProviderMeta {
            auth_binding: Some(AuthBinding {
                source: AuthBindingSource::ManagedAccount,
                auth_provider: Some("codex_oauth".to_string()),
                account_id: Some("acct-managed-a".to_string()),
            }),
            ..Default::default()
        });
        let mut managed_b = Provider::with_id(
            "managed-official-b".to_string(),
            "OpenAI Official B".to_string(),
            json!({ "auth": {}, "config": "model = \"gpt-5.4\"\n" }),
            None,
        );
        managed_b.category = Some("official".to_string());
        managed_b.meta = Some(ProviderMeta {
            auth_binding: Some(AuthBinding {
                source: AuthBindingSource::ManagedAccount,
                auth_provider: Some("codex_oauth".to_string()),
                account_id: Some("acct-managed-b".to_string()),
            }),
            ..Default::default()
        });
        db.save_provider("codex", &managed_a)
            .expect("save managed provider A");
        db.save_provider("codex", &managed_b)
            .expect("save managed provider B");
        db.set_current_provider("codex", &managed_a.id)
            .expect("set managed A current");
        crate::settings::set_current_provider(&AppType::Codex, Some(&managed_a.id))
            .expect("set local managed A current");
        crate::services::provider::write_live_with_common_config_for_codex_oauth_manager(
            db.as_ref(),
            &AppType::Codex,
            &managed_a,
            &service.codex_oauth_manager,
        )
        .expect("seed managed A normal live config");

        service
            .set_takeover_for_app("codex", true)
            .await
            .expect("enable managed A takeover");
        let id_token_a = crate::codex_config::test_codex_id_token("user-a");
        crate::config::write_json_file(
            &crate::codex_config::get_codex_auth_path(),
            &crate::codex_config::codex_managed_oauth_auth_value(
                "acct-managed-a",
                "cli-access-a1",
                Some(&id_token_a),
                "cli-refresh-a1",
                "2099-02-01T00:00:00Z",
            ),
        )
        .expect("simulate account A CLI refresh during takeover");

        service
            .hot_switch_provider("codex", &managed_b.id)
            .await
            .expect("hot switch managed A to managed B");

        assert_eq!(
            service
                .codex_oauth_manager
                .test_refresh_token_for_account("acct-managed-a")
                .await
                .as_deref(),
            Some("cli-refresh-a1"),
            "A's CLI-rotated refresh token must be adopted before B overwrites live auth"
        );
        let live_auth: Value =
            crate::config::read_json_file(&crate::codex_config::get_codex_auth_path())
                .expect("read managed B live auth");
        assert_eq!(
            live_auth
                .pointer("/tokens/account_id")
                .and_then(Value::as_str),
            Some("acct-managed-b")
        );
        assert_eq!(
            live_auth
                .pointer("/tokens/access_token")
                .and_then(Value::as_str),
            Some("managed-access-b")
        );
        assert!(
            crate::codex_config::codex_auth_matches_recorded_managed_oauth(
                &live_auth,
                "acct-managed-b"
            )
            .expect("check managed B marker"),
            "the live ownership marker must move to account B"
        );

        let backup = db
            .get_live_backup("codex")
            .await
            .expect("read managed B backup")
            .expect("managed B backup exists");
        let backup_value: Value =
            serde_json::from_str(&backup.original_config).expect("parse managed B backup");
        assert!(
            backup_value.get("auth").is_none(),
            "managed official auth must remain live-only instead of freezing account A in backup"
        );
        assert!(
            !backup.original_config.contains("cli-access-a1")
                && !backup.original_config.contains("cli-refresh-a1")
                && !backup.original_config.contains("cli-id-a1"),
            "the restore backup must not contain account A's rotated auth generation"
        );
        assert_eq!(
            db.get_current_provider("codex")
                .expect("read DB current provider")
                .as_deref(),
            Some(managed_b.id.as_str())
        );
    }

    #[tokio::test]
    #[serial]
    async fn codex_half_takeover_hot_switch_to_managed_records_marker() {
        let _home = TempHome::new();
        crate::settings::reload_settings().expect("reload settings");
        let db = Arc::new(Database::memory().expect("init db"));
        let service = ProxyService::new(db.clone());
        service
            .codex_oauth_manager
            .add_test_account_with_user_identity("acct-managed", "managed-access", "managed-user")
            .await
            .expect("seed managed account");

        let previous = Provider::with_id(
            "previous".to_string(),
            "Previous".to_string(),
            json!({
                "auth": { "OPENAI_API_KEY": "previous-key" },
                "config": "model_provider = \"previous\"\n"
            }),
            None,
        );
        let mut managed = Provider::with_id(
            "managed-official".to_string(),
            "OpenAI Official".to_string(),
            json!({ "auth": {}, "config": "model = \"gpt-5.4\"\n" }),
            None,
        );
        managed.category = Some("official".to_string());
        managed.meta = Some(ProviderMeta {
            auth_binding: Some(AuthBinding {
                source: AuthBindingSource::ManagedAccount,
                auth_provider: Some("codex_oauth".to_string()),
                account_id: Some("acct-managed".to_string()),
            }),
            ..Default::default()
        });
        db.save_provider("codex", &previous)
            .expect("save previous provider");
        db.save_provider("codex", &managed)
            .expect("save managed provider");
        db.set_current_provider("codex", &previous.id)
            .expect("set previous current");
        crate::settings::set_current_provider(&AppType::Codex, Some(&previous.id))
            .expect("set local current");
        db.save_live_backup(
            "codex",
            &serde_json::to_string(&previous.settings_config).expect("serialize backup"),
        )
        .await
        .expect("seed backup without live takeover marker");

        service
            .hot_switch_provider("codex", &managed.id)
            .await
            .expect("hot switch half-takeover to managed official");

        let live_auth: Value =
            crate::config::read_json_file(&crate::codex_config::get_codex_auth_path())
                .expect("read managed auth");
        assert!(
            crate::codex_config::codex_auth_matches_recorded_managed_oauth(
                &live_auth,
                "acct-managed"
            )
            .expect("check managed marker"),
            "semi-takeover managed write must record the ownership marker"
        );
    }

    #[test]
    fn codex_takeover_backup_preserves_api_key_login_material() {
        let mut target = json!({ "auth": {}, "config": "" });
        let existing = json!({
            "auth": { "OPENAI_API_KEY": "sk-real" },
            "config": "model = \"gpt-5.4\"\n"
        });

        ProxyService::preserve_codex_auth_in_backup(&mut target, &existing, true)
            .expect("preserve API-key auth");
        assert_eq!(target["auth"]["OPENAI_API_KEY"], "sk-real");
    }

    #[tokio::test]
    #[serial]
    async fn codex_official_backup_rebuild_keeps_live_auth_out_of_backup() {
        let _home = TempHome::new();
        crate::settings::reload_settings().expect("reload settings");
        let db = Arc::new(Database::memory().expect("init db"));
        let service = ProxyService::new(db.clone());
        crate::codex_config::write_codex_live_atomic(
            &json!({ "OPENAI_API_KEY": "sk-real" }),
            Some("model = \"gpt-5.4\"\n"),
        )
        .expect("seed live auth");
        let mut official = Provider::with_id(
            crate::database::CODEX_OFFICIAL_PROVIDER_ID.to_string(),
            "OpenAI Official".to_string(),
            json!({ "auth": {}, "config": "" }),
            None,
        );
        official.category = Some("official".to_string());

        service
            .update_live_backup_from_provider_inner("codex", &official, None)
            .await
            .expect("rebuild backup");
        let backup = db
            .get_live_backup("codex")
            .await
            .expect("read backup")
            .expect("backup exists");
        let value: Value = serde_json::from_str(&backup.original_config).expect("parse backup");
        assert!(
            value.get("auth").is_none(),
            "official login material must remain live-only"
        );
    }

    #[test]
    #[serial]
    fn codex_empty_restore_snapshot_does_not_delete_existing_auth_json() {
        let _home = TempHome::new();
        crate::settings::reload_settings().expect("reload settings");
        let db = Arc::new(Database::memory().expect("init db"));
        let service = ProxyService::new(db);
        let auth = json!({ "OPENAI_API_KEY": "sk-real" });
        crate::codex_config::write_codex_live_atomic(&auth, Some("model = \"gpt-5.4\"\n"))
            .expect("seed auth");

        service
            .write_codex_live_verbatim(&json!({
                "auth": {},
                "config": "model = \"gpt-5.4-mini\"\n"
            }))
            .expect("restore empty snapshot");

        let live_auth: Value =
            crate::config::read_json_file(&crate::codex_config::get_codex_auth_path())
                .expect("read auth");
        assert_eq!(live_auth, auth);
    }

    #[tokio::test]
    #[serial]
    async fn codex_sync_live_does_not_store_credentials_in_builtin_official_row() {
        let _home = TempHome::new();
        crate::settings::reload_settings().expect("reload settings");
        let db = Arc::new(Database::memory().expect("init db"));
        let service = ProxyService::new(db.clone());
        let mut official = Provider::with_id(
            crate::database::CODEX_OFFICIAL_PROVIDER_ID.to_string(),
            "OpenAI Official".to_string(),
            json!({ "auth": {}, "config": "" }),
            None,
        );
        official.category = Some("official".to_string());
        db.save_provider("codex", &official).expect("save official");
        db.set_current_provider("codex", crate::database::CODEX_OFFICIAL_PROVIDER_ID)
            .expect("set current");
        crate::settings::set_current_provider(
            &AppType::Codex,
            Some(crate::database::CODEX_OFFICIAL_PROVIDER_ID),
        )
        .expect("set local current");
        crate::codex_config::write_codex_live_atomic(
            &json!({ "OPENAI_API_KEY": "sk-real" }),
            Some("model = \"gpt-5.4\"\n"),
        )
        .expect("seed live auth");

        service
            .sync_live_to_provider(&AppType::Codex)
            .await
            .expect("sync live");

        let stored = db
            .get_provider_by_id(crate::database::CODEX_OFFICIAL_PROVIDER_ID, "codex")
            .expect("read official")
            .expect("official exists");
        assert_eq!(stored.settings_config["auth"], json!({}));
    }

    #[tokio::test]
    #[serial]
    async fn codex_set_takeover_for_app_preserves_oauth_auth_json_when_preserve_enabled() {
        let _home = TempHome::new();
        crate::settings::reload_settings().expect("reload settings");
        crate::settings::update_settings(crate::settings::AppSettings {
            preserve_codex_official_auth_on_switch: true,
            ..Default::default()
        })
        .expect("enable Codex official auth preservation");

        let db = Arc::new(Database::memory().expect("init db"));
        use_ephemeral_proxy_port(&db).await;
        let service = ProxyService::new(db.clone());
        let oauth_auth = json!({
            "auth_mode": "chatgpt",
            "tokens": {
                "id_token": "oauth-id",
                "access_token": "oauth-access"
            }
        });
        let deepseek_live_config = r#"model_provider = "deepseek"
model = "deepseek-v4-flash"

[model_providers.deepseek]
name = "DeepSeek"
base_url = "https://api.deepseek.com/v1"
wire_api = "responses"
experimental_bearer_token = "deepseek-key"
"#;
        crate::codex_config::write_codex_live_atomic(&oauth_auth, Some(deepseek_live_config))
            .expect("seed live OAuth auth with DeepSeek config");

        let mut provider = Provider::with_id(
            "deepseek".to_string(),
            "DeepSeek".to_string(),
            json!({
                "auth": {
                    "OPENAI_API_KEY": "deepseek-key"
                },
                "config": r#"model_provider = "deepseek"
model = "deepseek-v4-flash"

[model_providers.deepseek]
name = "DeepSeek"
base_url = "https://api.deepseek.com/v1"
wire_api = "responses"
"#
            }),
            None,
        );
        provider.category = Some("official".to_string());
        db.save_provider("codex", &provider)
            .expect("save misclassified DeepSeek provider");
        db.set_current_provider("codex", "deepseek")
            .expect("set current provider");
        crate::settings::set_current_provider(&AppType::Codex, Some("deepseek"))
            .expect("set local current provider");

        service
            .set_takeover_for_app("codex", true)
            .await
            .expect("enable Codex takeover");

        let live_auth: Value =
            crate::config::read_json_file(&crate::codex_config::get_codex_auth_path())
                .expect("read live auth");
        assert_eq!(
            live_auth, oauth_auth,
            "the public takeover command path must not rewrite auth.json when preservation is enabled"
        );

        service
            .set_takeover_for_app("codex", false)
            .await
            .expect("disable Codex takeover");
        crate::settings::update_settings(crate::settings::AppSettings::default())
            .expect("reset settings");
    }

    #[tokio::test]
    #[serial]
    async fn codex_auth_helper_export_survives_public_takeover_round_trip() {
        let _home = TempHome::new();
        crate::settings::reload_settings().expect("reload settings");
        let db = Arc::new(Database::memory().expect("init db"));
        use_ephemeral_proxy_port(&db).await;
        let service = ProxyService::new(db.clone());
        let mut provider = Provider::with_id(
            crate::database::CODEX_OFFICIAL_PROVIDER_ID.to_string(),
            "OpenAI Official".to_string(),
            json!({ "auth": {}, "config": "model = \"gpt-5.4\"\n" }),
            None,
        );
        provider.category = Some("official".to_string());
        db.save_provider("codex", &provider).expect("save provider");
        db.set_current_provider("codex", &provider.id)
            .expect("set DB current provider");
        crate::settings::set_current_provider(&AppType::Codex, Some(&provider.id))
            .expect("set local current provider");

        for preserve in [false, true] {
            crate::settings::update_settings(crate::settings::AppSettings {
                preserve_codex_official_auth_on_switch: preserve,
                ..Default::default()
            })
            .expect("set direct-switch preservation");
            for refresh in ["placeholder", "synthetic-web-session"] {
                // Match the helper's export shape using synthetic credentials only.
                let auth = json!({
                    "auth_mode": "chatgpt",
                    "OPENAI_API_KEY": null,
                    "tokens": {
                        "id_token": "synthetic-header.synthetic-payload.synthetic",
                        "access_token": "synthetic-web-access",
                        "refresh_token": refresh,
                        "account_id": "synthetic-account"
                    },
                    "last_refresh": "2026-10-28T00:00:00Z"
                });
                crate::codex_config::write_codex_live_atomic(&auth, Some("model = \"gpt-5.4\"\n"))
                    .expect("seed helper-shaped auth");
                let auth_path = crate::codex_config::get_codex_auth_path();
                let original = std::fs::read(&auth_path).expect("read original auth bytes");
                for enabled in [true, false] {
                    service
                        .set_takeover_for_app("codex", enabled)
                        .await
                        .expect("toggle Codex takeover");
                    assert_eq!(
                        std::fs::read(&auth_path).expect("read auth after toggle"),
                        original,
                        "routing must preserve helper-shaped auth byte for byte"
                    );
                }
            }
        }
        service.stop_with_restore().await.expect("stop test proxy");
        crate::settings::update_settings(crate::settings::AppSettings::default())
            .expect("reset settings");
    }

    #[tokio::test]
    #[serial]
    async fn codex_takeover_enabled_commit_failure_restores_native_live_bundle() {
        let _home = TempHome::new();
        crate::settings::reload_settings().expect("reload settings");

        let db = Arc::new(Database::memory().expect("init db"));
        use_ephemeral_proxy_port(&db).await;
        let service = ProxyService::new(db.clone());
        service
            .codex_oauth_manager
            .add_test_account_with_user_identity("acct-managed", "managed-access", "managed-user")
            .await
            .expect("seed managed account");

        let native_auth = json!({
            "auth_mode": "chatgpt",
            "OPENAI_API_KEY": null,
            "tokens": {
                "id_token": "native-id",
                "access_token": "native-access",
                "refresh_token": "native-refresh",
                "account_id": "acct-native"
            },
            "last_refresh": "2026-01-01T00:00:00Z"
        });
        let native_config = "model = \"gpt-5.4\"\n";
        crate::codex_config::write_codex_live_atomic(&native_auth, Some(native_config))
            .expect("seed native live bundle");

        let mut provider = Provider::with_id(
            "managed-official".to_string(),
            "OpenAI Official".to_string(),
            json!({ "auth": {}, "config": native_config }),
            None,
        );
        provider.category = Some("official".to_string());
        provider.meta = Some(ProviderMeta {
            auth_binding: Some(AuthBinding {
                source: AuthBindingSource::ManagedAccount,
                auth_provider: Some("codex_oauth".to_string()),
                account_id: Some("acct-managed".to_string()),
            }),
            ..Default::default()
        });
        db.save_provider("codex", &provider)
            .expect("save managed official");
        db.set_current_provider("codex", &provider.id)
            .expect("set DB current");
        crate::settings::set_current_provider(&AppType::Codex, Some(&provider.id))
            .expect("set local current");

        {
            let conn = db.conn.lock().expect("lock database");
            conn.execute_batch(
                "CREATE TRIGGER reject_codex_takeover_enabled_commit
                 BEFORE UPDATE OF enabled ON proxy_config
                 WHEN NEW.app_type = 'codex' AND NEW.enabled = 1
                 BEGIN
                   SELECT RAISE(ABORT, 'forced Codex takeover enabled failure');
                 END;",
            )
            .expect("install enabled failure trigger");
        }

        let error = service
            .set_takeover_for_app("codex", true)
            .await
            .expect_err("enabled DB failure must abort takeover");
        service.stop().await.expect("stop test proxy");

        assert!(
            error.contains("forced Codex takeover enabled failure"),
            "surface DB failure: {error}"
        );
        let restored = service
            .read_codex_live()
            .expect("read restored live bundle");
        assert_eq!(restored.get("auth"), Some(&native_auth));
        assert_eq!(
            restored.get("config").and_then(Value::as_str),
            Some(native_config)
        );
        assert!(
            db.get_live_backup("codex")
                .await
                .expect("read backup")
                .is_none(),
            "successful in-memory rollback should clean the takeover backup"
        );
        assert!(
            !db.get_proxy_config_for_app("codex")
                .await
                .expect("read Codex proxy config")
                .enabled
        );
    }

    #[tokio::test]
    #[serial]
    async fn codex_sync_current_to_live_during_takeover_preserves_oauth_auth_json() {
        let _home = TempHome::new();
        crate::settings::reload_settings().expect("reload settings");
        crate::settings::update_settings(crate::settings::AppSettings {
            preserve_codex_official_auth_on_switch: true,
            ..Default::default()
        })
        .expect("enable Codex official auth preservation");

        let db = Arc::new(Database::memory().expect("init db"));
        use_ephemeral_proxy_port(&db).await;
        let state = crate::store::AppState::new(db.clone());
        let oauth_auth = json!({
            "auth_mode": "chatgpt",
            "tokens": {
                "id_token": "oauth-id",
                "access_token": "oauth-access"
            }
        });
        let deepseek_live_config = r#"model_provider = "deepseek"
model = "deepseek-v4-flash"

[model_providers.deepseek]
name = "DeepSeek"
base_url = "https://api.deepseek.com/v1"
wire_api = "responses"
experimental_bearer_token = "deepseek-key"
"#;
        crate::codex_config::write_codex_live_atomic(&oauth_auth, Some(deepseek_live_config))
            .expect("seed live OAuth auth with DeepSeek config");

        let mut provider = Provider::with_id(
            "deepseek".to_string(),
            "DeepSeek".to_string(),
            json!({
                "auth": {
                    "OPENAI_API_KEY": "deepseek-key"
                },
                "config": r#"model_provider = "deepseek"
model = "deepseek-v4-flash"

[model_providers.deepseek]
name = "DeepSeek"
base_url = "https://api.deepseek.com/v1"
wire_api = "responses"
"#
            }),
            None,
        );
        provider.category = Some("official".to_string());
        db.save_provider("codex", &provider)
            .expect("save misclassified DeepSeek provider");
        db.set_current_provider("codex", "deepseek")
            .expect("set current provider");
        crate::settings::set_current_provider(&AppType::Codex, Some("deepseek"))
            .expect("set local current provider");

        state
            .proxy_service
            .set_takeover_for_app("codex", true)
            .await
            .expect("enable Codex takeover");

        crate::services::provider::ProviderService::sync_current_to_live(&state)
            .expect("sync current providers while Codex is taken over");

        let live_auth: Value =
            crate::config::read_json_file(&crate::codex_config::get_codex_auth_path())
                .expect("read live auth");
        assert_eq!(
            live_auth, oauth_auth,
            "post-change provider sync must not rewrite Codex auth.json during takeover"
        );

        let backup = db
            .get_live_backup("codex")
            .await
            .expect("get live backup")
            .expect("backup exists");
        let backup_value: Value =
            serde_json::from_str(&backup.original_config).expect("parse backup");
        assert_eq!(
            backup_value.get("auth"),
            Some(&oauth_auth),
            "provider-derived takeover backup should preserve official OAuth auth"
        );
        assert!(
            backup_value
                .get("config")
                .and_then(|value| value.as_str())
                .is_some_and(|config| config.contains("deepseek-key")),
            "provider token should be carried by config.toml in the restore backup"
        );

        state
            .proxy_service
            .set_takeover_for_app("codex", false)
            .await
            .expect("disable Codex takeover");
        let restored_auth: Value =
            crate::config::read_json_file(&crate::codex_config::get_codex_auth_path())
                .expect("read restored auth");
        assert_eq!(
            restored_auth, oauth_auth,
            "turning takeover off should restore the preserved official OAuth auth"
        );

        crate::settings::update_settings(crate::settings::AppSettings::default())
            .expect("reset settings");
    }

    #[tokio::test]
    #[serial]
    async fn codex_sync_current_to_live_during_takeover_activation_keeps_proxy_live_config() {
        let _home = TempHome::new();
        crate::settings::reload_settings().expect("reload settings");
        crate::settings::update_settings(crate::settings::AppSettings {
            preserve_codex_official_auth_on_switch: true,
            ..Default::default()
        })
        .expect("enable Codex official auth preservation");

        let db = Arc::new(Database::memory().expect("init db"));
        let state = crate::store::AppState::new(db.clone());
        let oauth_auth = json!({
            "auth_mode": "chatgpt",
            "tokens": {
                "id_token": "oauth-id",
                "access_token": "oauth-access"
            }
        });
        let deepseek_live_config = r#"model_provider = "deepseek"
model = "deepseek-v4-flash"

[model_providers.deepseek]
name = "DeepSeek"
base_url = "https://api.deepseek.com/v1"
wire_api = "responses"
experimental_bearer_token = "deepseek-key"
"#;
        crate::codex_config::write_codex_live_atomic(&oauth_auth, Some(deepseek_live_config))
            .expect("seed live OAuth auth with DeepSeek config");

        let mut provider = Provider::with_id(
            "deepseek".to_string(),
            "DeepSeek".to_string(),
            json!({
                "auth": {
                    "OPENAI_API_KEY": "deepseek-key"
                },
                "config": r#"model_provider = "deepseek"
model = "deepseek-v4-flash"

[model_providers.deepseek]
name = "DeepSeek"
base_url = "https://api.deepseek.com/v1"
wire_api = "responses"
"#
            }),
            None,
        );
        provider.category = Some("official".to_string());
        db.save_provider("codex", &provider)
            .expect("save misclassified DeepSeek provider");
        db.set_current_provider("codex", "deepseek")
            .expect("set current provider");
        crate::settings::set_current_provider(&AppType::Codex, Some("deepseek"))
            .expect("set local current provider");

        state
            .proxy_service
            .backup_live_config_strict(&AppType::Codex)
            .await
            .expect("backup Codex live config");
        state
            .proxy_service
            .takeover_live_config_strict(&AppType::Codex)
            .await
            .expect("take over Codex live config");
        assert!(
            !db.get_proxy_config_for_app("codex")
                .await
                .expect("get Codex proxy config")
                .enabled,
            "this reproduces the activation window before set_takeover_for_app marks enabled=true"
        );

        crate::services::provider::ProviderService::sync_current_to_live(&state)
            .expect("sync current providers during takeover activation");

        let live_auth: Value =
            crate::config::read_json_file(&crate::codex_config::get_codex_auth_path())
                .expect("read live auth");
        assert_eq!(
            live_auth, oauth_auth,
            "activation-time provider sync must not rewrite Codex OAuth auth.json"
        );

        let live_config = std::fs::read_to_string(crate::codex_config::get_codex_config_path())
            .expect("read live config");
        assert!(
            live_config.contains(PROXY_TOKEN_PLACEHOLDER),
            "activation-time provider sync must keep the proxy bearer placeholder"
        );
        assert!(
            live_config.contains("http://127.0.0.1"),
            "activation-time provider sync must keep the local proxy base_url"
        );
        assert!(
            state
                .proxy_service
                .detect_takeover_in_live_config_for_app(&AppType::Codex),
            "Codex live config should still be detected as taken over"
        );

        crate::settings::update_settings(crate::settings::AppSettings::default())
            .expect("reset settings");
    }

    #[tokio::test]
    #[serial]
    async fn codex_set_takeover_rebuilds_stale_enabled_state_without_overwriting_backup() {
        let _home = TempHome::new();
        crate::settings::reload_settings().expect("reload settings");
        crate::settings::update_settings(crate::settings::AppSettings {
            preserve_codex_official_auth_on_switch: true,
            ..Default::default()
        })
        .expect("enable Codex official auth preservation");

        let db = Arc::new(Database::memory().expect("init db"));
        use_ephemeral_proxy_port(&db).await;
        let service = ProxyService::new(db.clone());
        let oauth_auth = json!({
            "auth_mode": "chatgpt",
            "tokens": {
                "id_token": "oauth-id",
                "access_token": "oauth-access"
            }
        });
        let original_deepseek_config = r#"model_provider = "deepseek"
model = "deepseek-v4-flash"

[model_providers.deepseek]
name = "DeepSeek"
base_url = "https://api.deepseek.com/v1"
wire_api = "responses"
experimental_bearer_token = "deepseek-key"
"#;
        let stale_live_config = r#"model_provider = "deepseek"
model = "deepseek-v4-flash"

[model_providers.deepseek]
name = "DeepSeek"
base_url = "https://api.deepseek.com/v1"
wire_api = "responses"
experimental_bearer_token = "PROXY_MANAGED"
"#;
        crate::codex_config::write_codex_live_atomic(&oauth_auth, Some(stale_live_config))
            .expect("seed stale Codex live config");

        let mut provider = Provider::with_id(
            "deepseek".to_string(),
            "DeepSeek".to_string(),
            json!({
                "auth": {
                    "OPENAI_API_KEY": "deepseek-key"
                },
                "config": r#"model_provider = "deepseek"
model = "deepseek-v4-flash"

[model_providers.deepseek]
name = "DeepSeek"
base_url = "https://api.deepseek.com/v1"
wire_api = "responses"
"#
            }),
            None,
        );
        provider.category = Some("official".to_string());
        db.save_provider("codex", &provider)
            .expect("save misclassified DeepSeek provider");
        db.set_current_provider("codex", "deepseek")
            .expect("set current provider");
        crate::settings::set_current_provider(&AppType::Codex, Some("deepseek"))
            .expect("set local current provider");
        db.save_live_backup(
            "codex",
            &serde_json::to_string(&json!({
                "auth": oauth_auth,
                "config": original_deepseek_config
            }))
            .expect("serialize original backup"),
        )
        .await
        .expect("seed original live backup");
        let mut proxy_config = db
            .get_proxy_config_for_app("codex")
            .await
            .expect("get Codex proxy config");
        proxy_config.enabled = true;
        db.update_proxy_config_for_app(proxy_config)
            .await
            .expect("mark Codex takeover enabled");

        service
            .set_takeover_for_app("codex", true)
            .await
            .expect("rebuild Codex takeover");

        let live_auth: Value =
            crate::config::read_json_file(&crate::codex_config::get_codex_auth_path())
                .expect("read live auth");
        assert_eq!(
            live_auth, oauth_auth,
            "repairing stale takeover must restore the preserved OAuth auth from backup"
        );

        let live_config = std::fs::read_to_string(crate::codex_config::get_codex_config_path())
            .expect("read live config");
        let expected_base_url = running_codex_base_url(&service).await;
        assert!(
            live_config.contains(&expected_base_url),
            "stale enabled takeover must be rebuilt to the current proxy base_url"
        );
        assert!(
            live_config.contains(PROXY_TOKEN_PLACEHOLDER),
            "rebuilt takeover should keep the proxy bearer placeholder"
        );
        assert!(
            service
                .live_takeover_matches_current_proxy(&AppType::Codex)
                .await
                .expect("detect rebuilt Codex takeover"),
            "rebuilt Codex live config should match the active proxy address"
        );

        let backup = db
            .get_live_backup("codex")
            .await
            .expect("get Codex live backup")
            .expect("backup exists");
        let backup_value: Value =
            serde_json::from_str(&backup.original_config).expect("parse backup");
        assert_eq!(
            backup_value.get("auth"),
            Some(&oauth_auth),
            "rebuilding stale takeover must not overwrite the original OAuth backup"
        );
        assert!(
            backup_value
                .get("config")
                .and_then(|value| value.as_str())
                .is_some_and(|config| config.contains("deepseek-key")
                    && !config.contains("http://127.0.0.1")),
            "backup should remain the restorable DeepSeek config, not the proxy config"
        );

        service
            .set_takeover_for_app("codex", false)
            .await
            .expect("disable Codex takeover");
        crate::settings::update_settings(crate::settings::AppSettings::default())
            .expect("reset settings");
    }

    #[tokio::test]
    #[serial]
    async fn codex_takeover_preserves_native_auth_even_when_legacy_toggle_is_disabled() {
        let _home = TempHome::new();
        crate::settings::reload_settings().expect("reload settings");
        crate::settings::update_settings(crate::settings::AppSettings {
            preserve_codex_official_auth_on_switch: false,
            ..Default::default()
        })
        .expect("disable Codex official auth preservation");

        let db = Arc::new(Database::memory().expect("init db"));
        let service = ProxyService::new(db.clone());
        let oauth_auth = json!({
            "auth_mode": "chatgpt",
            "tokens": {
                "id_token": "oauth-id",
                "access_token": "oauth-access"
            }
        });
        let deepseek_live_config = r#"model_provider = "deepseek"
model = "deepseek-v4-flash"

[model_providers.deepseek]
name = "DeepSeek"
base_url = "https://api.deepseek.com/v1"
wire_api = "responses"
"#;
        crate::codex_config::write_codex_live_atomic(&oauth_auth, Some(deepseek_live_config))
            .expect("seed live OAuth auth with DeepSeek config");

        let mut provider = Provider::with_id(
            "deepseek".to_string(),
            "DeepSeek".to_string(),
            json!({
                "auth": {
                    "OPENAI_API_KEY": "deepseek-key"
                },
                "config": r#"model_provider = "deepseek"
model = "deepseek-v4-flash"

[model_providers.deepseek]
name = "DeepSeek"
base_url = "https://api.deepseek.com/v1"
wire_api = "responses"
"#
            }),
            None,
        );
        provider.category = Some("cn_official".to_string());
        db.save_provider("codex", &provider)
            .expect("save DeepSeek provider");
        db.set_current_provider("codex", "deepseek")
            .expect("set current provider");
        crate::settings::set_current_provider(&AppType::Codex, Some("deepseek"))
            .expect("set local current provider");

        service
            .takeover_live_config_strict(&AppType::Codex)
            .await
            .expect("take over Codex live config");

        let live_auth: Value =
            crate::config::read_json_file(&crate::codex_config::get_codex_auth_path())
                .expect("read live auth");
        assert_eq!(
            live_auth, oauth_auth,
            "takeover must preserve native OAuth independently of the legacy toggle"
        );

        let live_config = std::fs::read_to_string(crate::codex_config::get_codex_config_path())
            .expect("read live config");
        assert!(
            live_config.contains(PROXY_TOKEN_PLACEHOLDER),
            "third-party takeover should carry its local placeholder in config.toml"
        );

        crate::settings::update_settings(crate::settings::AppSettings::default())
            .expect("reset settings");
    }

    #[test]
    #[serial]
    fn codex_takeover_cleanup_removes_config_placeholder_without_touching_oauth_auth() {
        let _home = TempHome::new();
        crate::settings::reload_settings().expect("reload settings");

        let db = Arc::new(Database::memory().expect("init db"));
        let service = ProxyService::new(db);
        let oauth_auth = json!({
            "auth_mode": "chatgpt",
            "tokens": {
                "id_token": "oauth-id",
                "access_token": "oauth-access"
            }
        });
        crate::codex_config::write_codex_live_atomic(
            &oauth_auth,
            Some(
                r#"model_provider = "deepseek"
model = "deepseek-v4-flash"

[model_providers.deepseek]
name = "DeepSeek"
base_url = "http://127.0.0.1:15721/v1"
wire_api = "responses"
experimental_bearer_token = "PROXY_MANAGED"
"#,
            ),
        )
        .expect("seed taken-over Codex live config");

        assert!(
            service.detect_takeover_in_live_config_for_app(&AppType::Codex),
            "config.toml placeholder should be detected before cleanup"
        );

        service
            .cleanup_codex_takeover_placeholders_in_live()
            .expect("cleanup Codex takeover placeholders");

        let live_auth: Value =
            crate::config::read_json_file(&crate::codex_config::get_codex_auth_path())
                .expect("read live auth");
        assert_eq!(
            live_auth, oauth_auth,
            "cleanup should preserve ChatGPT OAuth auth"
        );

        let live_config = std::fs::read_to_string(crate::codex_config::get_codex_config_path())
            .expect("read live config");
        assert!(
            !live_config.contains(PROXY_TOKEN_PLACEHOLDER),
            "cleanup should remove config.toml proxy bearer placeholder"
        );
        assert!(
            !live_config.contains("http://127.0.0.1:15721"),
            "cleanup should remove local proxy base_url"
        );
    }

    #[test]
    #[serial]
    fn codex_takeover_stamps_requires_openai_auth_false_when_auth_json_absent() {
        let _home = TempHome::new();
        crate::settings::reload_settings().expect("reload settings");
        // Preservation off: the direct switch that preceded takeover already
        // deleted auth.json (see plan_codex_live_write).
        crate::settings::update_settings(crate::settings::AppSettings {
            preserve_codex_official_auth_on_switch: false,
            ..Default::default()
        })
        .expect("disable Codex official auth preservation");

        let db = Arc::new(Database::memory().expect("init db"));
        let service = ProxyService::new(db);
        assert!(!crate::codex_config::get_codex_auth_path().exists());

        // Stored cards carry `requires_openai_auth = true` from the pre-0.149
        // presets; the takeover projection must not replay it onto a login-less
        // auth.json or Codex traps the TUI in the login screen.
        let mut provider = Provider::with_id(
            "kimi".to_string(),
            "Kimi".to_string(),
            json!({
                "auth": { "OPENAI_API_KEY": "kimi-key" },
                "config": r#"model_provider = "kimi"
model = "kimi-k2"

[model_providers.kimi]
name = "Kimi"
base_url = "https://api.moonshot.cn/v1"
wire_api = "responses"
requires_openai_auth = true
"#
            }),
            None,
        );
        provider.category = Some("custom".to_string());

        let mut takeover_settings = provider.settings_config.clone();
        ProxyService::apply_codex_takeover_fields_for_provider(
            &mut takeover_settings,
            "http://127.0.0.1:15721/v1",
            &provider,
        )
        .expect("apply takeover fields");
        service
            .write_codex_takeover_live_for_provider(&takeover_settings, Some(&provider))
            .expect("write takeover live config");

        let live_config = std::fs::read_to_string(crate::codex_config::get_codex_config_path())
            .expect("read live config");
        assert!(
            live_config.contains("requires_openai_auth = false"),
            "no login on disk: the stored `true` must be stamped false; got:\n{live_config}"
        );
        assert!(
            live_config.contains(&format!(
                "experimental_bearer_token = \"{PROXY_TOKEN_PLACEHOLDER}\""
            )),
            "placeholder must still ride as the provider token; got:\n{live_config}"
        );
        assert!(live_config.contains("base_url = \"http://127.0.0.1:15721/v1\""));
        assert!(
            !crate::codex_config::get_codex_auth_path().exists(),
            "takeover must not create auth.json"
        );

        crate::settings::update_settings(crate::settings::AppSettings::default())
            .expect("reset settings");
    }

    #[test]
    #[serial]
    fn codex_takeover_stamps_requires_openai_auth_true_when_login_present() {
        let _home = TempHome::new();
        crate::settings::reload_settings().expect("reload settings");

        let db = Arc::new(Database::memory().expect("init db"));
        let service = ProxyService::new(db);
        let oauth_auth = json!({
            "auth_mode": "chatgpt",
            "tokens": {
                "id_token": "oauth-id",
                "access_token": "oauth-access",
                "refresh_token": "oauth-refresh"
            }
        });
        crate::codex_config::write_codex_live_atomic(
            &oauth_auth,
            Some(
                r#"model_provider = "openai"
model = "gpt-5-codex"
"#,
            ),
        )
        .expect("seed live OAuth auth");

        // The card omits the flag: with a login on disk it is stamped true so
        // Codex keeps showing the account and refreshing the preserved tokens
        // (the placeholder bearer token still short-circuits request auth).
        let mut provider = Provider::with_id(
            "kimi".to_string(),
            "Kimi".to_string(),
            json!({
                "auth": { "OPENAI_API_KEY": "kimi-key" },
                "config": r#"model_provider = "kimi"
model = "kimi-k2"

[model_providers.kimi]
name = "Kimi"
base_url = "https://api.moonshot.cn/v1"
wire_api = "responses"
"#
            }),
            None,
        );
        provider.category = Some("custom".to_string());

        let mut takeover_settings = provider.settings_config.clone();
        ProxyService::apply_codex_takeover_fields_for_provider(
            &mut takeover_settings,
            "http://127.0.0.1:15721/v1",
            &provider,
        )
        .expect("apply takeover fields");
        service
            .write_codex_takeover_live_for_provider(&takeover_settings, Some(&provider))
            .expect("write takeover live config");

        let live_config = std::fs::read_to_string(crate::codex_config::get_codex_config_path())
            .expect("read live config");
        assert!(
            live_config.contains("requires_openai_auth = true"),
            "login on disk: the flag must be stamped true; got:\n{live_config}"
        );
        assert!(live_config.contains(&format!(
            "experimental_bearer_token = \"{PROXY_TOKEN_PLACEHOLDER}\""
        )));

        let auth_after: Value = serde_json::from_str(
            &std::fs::read_to_string(crate::codex_config::get_codex_auth_path())
                .expect("read auth.json"),
        )
        .expect("parse auth.json");
        assert_eq!(
            auth_after, oauth_auth,
            "takeover must leave the OAuth login untouched"
        );
    }

    #[test]
    #[serial]
    fn codex_takeover_does_not_stamp_true_over_bedrock_only_auth_json() {
        let _home = TempHome::new();
        crate::settings::reload_settings().expect("reload settings");

        let db = Arc::new(Database::memory().expect("init db"));
        let service = ProxyService::new(db);
        // Bedrock credentials are a login for the Bedrock provider only: on
        // any requires_openai_auth provider Codex's account probe returns
        // UnsupportedBedrockApiKeyAuth and the TUI fails to start.
        let bedrock_auth = json!({ "bedrock_api_key": "bedrock-key" });
        crate::codex_config::write_codex_live_atomic(
            &bedrock_auth,
            Some("model_provider = \"amazon-bedrock\"\nmodel = \"claude\"\n"),
        )
        .expect("seed bedrock auth");

        let mut provider = Provider::with_id(
            "kimi".to_string(),
            "Kimi".to_string(),
            json!({
                "auth": { "OPENAI_API_KEY": "kimi-key" },
                "config": r#"model_provider = "kimi"
model = "kimi-k2"

[model_providers.kimi]
name = "Kimi"
base_url = "https://api.moonshot.cn/v1"
wire_api = "responses"
"#
            }),
            None,
        );
        provider.category = Some("custom".to_string());

        let mut takeover_settings = provider.settings_config.clone();
        ProxyService::apply_codex_takeover_fields_for_provider(
            &mut takeover_settings,
            "http://127.0.0.1:15721/v1",
            &provider,
        )
        .expect("apply takeover fields");
        service
            .write_codex_takeover_live_for_provider(&takeover_settings, Some(&provider))
            .expect("write takeover live config");

        let live_config = std::fs::read_to_string(crate::codex_config::get_codex_config_path())
            .expect("read live config");
        assert!(
            !live_config.contains("requires_openai_auth = true"),
            "bedrock-only auth.json must never be promoted to an OpenAI login; got:\n{live_config}"
        );
        assert!(live_config.contains("requires_openai_auth = false"));
        let auth_after: Value = serde_json::from_str(
            &std::fs::read_to_string(crate::codex_config::get_codex_auth_path())
                .expect("read auth.json"),
        )
        .expect("parse auth.json");
        assert_eq!(
            auth_after, bedrock_auth,
            "takeover must leave auth.json untouched"
        );
    }

    #[test]
    #[serial]
    fn codex_takeover_keeps_stored_flag_when_auth_store_is_keyring_backed() {
        let _home = TempHome::new();
        crate::settings::reload_settings().expect("reload settings");

        let db = Arc::new(Database::memory().expect("init db"));
        let service = ProxyService::new(db);
        assert!(!crate::codex_config::get_codex_auth_path().exists());

        // Codex deletes auth.json after saving to the keyring, so an absent
        // file says nothing about login state under these store modes: the
        // stored `true` must survive instead of being rewritten to false
        // (which would hide a valid keyring login).
        for mode in ["keyring", "auto"] {
            let mut provider = Provider::with_id(
                "kimi".to_string(),
                "Kimi".to_string(),
                json!({
                    "auth": { "OPENAI_API_KEY": "kimi-key" },
                    "config": format!(
                        r#"model_provider = "kimi"
model = "kimi-k2"
cli_auth_credentials_store = "{mode}"

[model_providers.kimi]
name = "Kimi"
base_url = "https://api.moonshot.cn/v1"
wire_api = "responses"
requires_openai_auth = true
"#
                    )
                }),
                None,
            );
            provider.category = Some("custom".to_string());

            let mut takeover_settings = provider.settings_config.clone();
            ProxyService::apply_codex_takeover_fields_for_provider(
                &mut takeover_settings,
                "http://127.0.0.1:15721/v1",
                &provider,
            )
            .expect("apply takeover fields");
            service
                .write_codex_takeover_live_for_provider(&takeover_settings, Some(&provider))
                .expect("write takeover live config");

            let live_config = std::fs::read_to_string(crate::codex_config::get_codex_config_path())
                .expect("read live config");
            assert!(
                live_config.contains("requires_openai_auth = true"),
                "store mode {mode}: stored flag must be left alone; got:\n{live_config}"
            );
            assert!(
                live_config.contains(&format!("cli_auth_credentials_store = \"{mode}\"")),
                "store mode key must survive projection; got:\n{live_config}"
            );
            assert!(!crate::codex_config::get_codex_auth_path().exists());
        }
    }

    #[test]
    #[serial]
    fn codex_takeover_stamps_false_when_bedrock_outranks_stale_openai_key() {
        let _home = TempHome::new();
        crate::settings::reload_settings().expect("reload settings");

        let db = Arc::new(Database::memory().expect("init db"));
        let service = ProxyService::new(db);
        // AuthDotJson::resolved_mode ranks bedrock_api_key above
        // OPENAI_API_KEY, so Codex loads this as Bedrock auth; a stamped
        // `true` would make account_state() fail with
        // UnsupportedBedrockApiKeyAuth.
        let mixed_auth = json!({
            "OPENAI_API_KEY": "sk-stale",
            "bedrock_api_key": "bedrock-key"
        });
        crate::codex_config::write_codex_live_atomic(
            &mixed_auth,
            Some("model_provider = \"amazon-bedrock\"\nmodel = \"claude\"\n"),
        )
        .expect("seed mixed auth");

        let mut provider = Provider::with_id(
            "kimi".to_string(),
            "Kimi".to_string(),
            json!({
                "auth": { "OPENAI_API_KEY": "kimi-key" },
                "config": r#"model_provider = "kimi"
model = "kimi-k2"

[model_providers.kimi]
name = "Kimi"
base_url = "https://api.moonshot.cn/v1"
wire_api = "responses"
requires_openai_auth = true
"#
            }),
            None,
        );
        provider.category = Some("custom".to_string());

        let mut takeover_settings = provider.settings_config.clone();
        ProxyService::apply_codex_takeover_fields_for_provider(
            &mut takeover_settings,
            "http://127.0.0.1:15721/v1",
            &provider,
        )
        .expect("apply takeover fields");
        service
            .write_codex_takeover_live_for_provider(&takeover_settings, Some(&provider))
            .expect("write takeover live config");

        let live_config = std::fs::read_to_string(crate::codex_config::get_codex_config_path())
            .expect("read live config");
        assert!(
            live_config.contains("requires_openai_auth = false"),
            "bedrock outranks the stale key: the stored `true` must be stamped false; got:\n{live_config}"
        );
        let auth_after: Value = serde_json::from_str(
            &std::fs::read_to_string(crate::codex_config::get_codex_auth_path())
                .expect("read auth.json"),
        )
        .expect("parse auth.json");
        assert_eq!(
            auth_after, mixed_auth,
            "takeover must leave auth.json untouched"
        );
    }

    #[test]
    #[serial]
    fn codex_takeover_keeps_stored_flag_under_auto_even_when_file_holds_login() {
        let _home = TempHome::new();
        crate::settings::reload_settings().expect("reload settings");

        let db = Arc::new(Database::memory().expect("init db"));
        let service = ProxyService::new(db);
        // Under `auto` the keyring is consulted first and the file is only a
        // fallback: a keyring entry (say Bedrock) would shadow this login, so
        // the file alone cannot justify forcing the flag to true.
        let file_login = json!({
            "auth_mode": "chatgpt",
            "tokens": {
                "id_token": "oauth-id",
                "access_token": "oauth-access",
                "refresh_token": "oauth-refresh"
            }
        });
        crate::codex_config::write_codex_live_atomic(
            &file_login,
            Some("model_provider = \"openai\"\nmodel = \"gpt-5-codex\"\n"),
        )
        .expect("seed file login");

        let mut provider = Provider::with_id(
            "kimi".to_string(),
            "Kimi".to_string(),
            json!({
                "auth": { "OPENAI_API_KEY": "kimi-key" },
                "config": r#"model_provider = "kimi"
model = "kimi-k2"
cli_auth_credentials_store = "auto"

[model_providers.kimi]
name = "Kimi"
base_url = "https://api.moonshot.cn/v1"
wire_api = "responses"
requires_openai_auth = false
"#
            }),
            None,
        );
        provider.category = Some("custom".to_string());

        let mut takeover_settings = provider.settings_config.clone();
        ProxyService::apply_codex_takeover_fields_for_provider(
            &mut takeover_settings,
            "http://127.0.0.1:15721/v1",
            &provider,
        )
        .expect("apply takeover fields");
        service
            .write_codex_takeover_live_for_provider(&takeover_settings, Some(&provider))
            .expect("write takeover live config");

        let live_config = std::fs::read_to_string(crate::codex_config::get_codex_config_path())
            .expect("read live config");
        assert!(
            live_config.contains("requires_openai_auth = false"),
            "auto store: the stored flag must be left alone, not forced true by the fallback file; got:\n{live_config}"
        );
        assert!(!live_config.contains("requires_openai_auth = true"));
        let auth_after: Value = serde_json::from_str(
            &std::fs::read_to_string(crate::codex_config::get_codex_auth_path())
                .expect("read auth.json"),
        )
        .expect("parse auth.json");
        assert_eq!(
            auth_after, file_login,
            "takeover must leave auth.json untouched"
        );
    }

    #[test]
    #[serial]
    fn codex_takeover_tolerates_corrupt_auth_json_for_every_store_mode() {
        let _home = TempHome::new();
        crate::settings::reload_settings().expect("reload settings");

        let db = Arc::new(Database::memory().expect("init db"));
        let service = ProxyService::new(db);
        let auth_path = crate::codex_config::get_codex_auth_path();
        std::fs::create_dir_all(auth_path.parent().expect("codex dir")).expect("mkdir");
        // A leftover file Codex itself cannot parse. Keyring/ephemeral stores
        // never open it, and the file store treats the failed load as "no
        // stored auth"; in no case may it fail the takeover write.
        std::fs::write(&auth_path, "{").expect("seed corrupt auth.json");

        // (store line, expected flag after projection)
        let cases = [
            (
                "cli_auth_credentials_store = \"keyring\"\n",
                "requires_openai_auth = true",
            ),
            (
                "cli_auth_credentials_store = \"auto\"\n",
                "requires_openai_auth = true",
            ),
            (
                "cli_auth_credentials_store = \"ephemeral\"\n",
                "requires_openai_auth = false",
            ),
            ("", "requires_openai_auth = false"),
        ];
        for (store_line, expected) in cases {
            let mut provider = Provider::with_id(
                "kimi".to_string(),
                "Kimi".to_string(),
                json!({
                    "auth": { "OPENAI_API_KEY": "kimi-key" },
                    "config": format!(
                        r#"model_provider = "kimi"
model = "kimi-k2"
{store_line}
[model_providers.kimi]
name = "Kimi"
base_url = "https://api.moonshot.cn/v1"
wire_api = "responses"
requires_openai_auth = true
"#
                    )
                }),
                None,
            );
            provider.category = Some("custom".to_string());

            let mut takeover_settings = provider.settings_config.clone();
            ProxyService::apply_codex_takeover_fields_for_provider(
                &mut takeover_settings,
                "http://127.0.0.1:15721/v1",
                &provider,
            )
            .expect("apply takeover fields");
            service
                .write_codex_takeover_live_for_provider(&takeover_settings, Some(&provider))
                .unwrap_or_else(|error| {
                    panic!(
                        "store {store_line:?}: corrupt auth.json must not fail the write: {error}"
                    )
                });

            let live_config = std::fs::read_to_string(crate::codex_config::get_codex_config_path())
                .expect("read live config");
            assert!(
                live_config.contains(expected),
                "store {store_line:?}: expected `{expected}`; got:\n{live_config}"
            );
            assert_eq!(
                std::fs::read_to_string(&auth_path).expect("read auth.json"),
                "{",
                "takeover must leave the corrupt file untouched"
            );
        }
    }

    #[test]
    #[serial]
    fn codex_takeover_never_raises_flag_on_proxy_injected_oauth_card_with_login_on_disk() {
        let _home = TempHome::new();
        crate::settings::reload_settings().expect("reload settings");

        let db = Arc::new(Database::memory().expect("init db"));
        let service = ProxyService::new(db);
        // A preserved ChatGPT login is on disk (file store), which would
        // stamp an ordinary third-party card to `true`.
        let oauth_auth = json!({
            "auth_mode": "chatgpt",
            "tokens": {
                "id_token": "oauth-id",
                "access_token": "oauth-access",
                "refresh_token": "oauth-refresh"
            }
        });
        crate::codex_config::write_codex_live_atomic(
            &oauth_auth,
            Some("model_provider = \"openai\"\nmodel = \"gpt-5-codex\"\n"),
        )
        .expect("seed live OAuth auth");

        // Preset snapshot of a proxy-injected OAuth card still carrying the
        // pre-0.149 `true`; the effective builder neutralizes it to `false`
        // before the takeover writer ever sees it.
        let stored = r#"model_provider = "xai"
model = "grok-4"

[model_providers.xai]
name = "xAI"
base_url = "https://api.x.ai/v1"
wire_api = "responses"
requires_openai_auth = true
"#;
        let neutralized =
            crate::codex_config::neutralize_codex_official_auth_fallback_for_proxy_oauth(stored)
                .expect("legacy true is neutralized");
        let mut provider = Provider::with_id(
            "xai".to_string(),
            "xAI".to_string(),
            json!({ "auth": {}, "config": neutralized }),
            None,
        );
        provider.category = Some("custom".to_string());
        provider.meta = Some(ProviderMeta {
            provider_type: Some("xai_oauth".to_string()),
            ..Default::default()
        });
        assert!(provider.uses_proxy_injected_oauth());

        let mut takeover_settings = provider.settings_config.clone();
        ProxyService::apply_codex_takeover_fields_for_provider(
            &mut takeover_settings,
            "http://127.0.0.1:15721/v1",
            &provider,
        )
        .expect("apply takeover fields");
        service
            .write_codex_takeover_live_for_provider(&takeover_settings, Some(&provider))
            .expect("write takeover live config");

        let live_config = std::fs::read_to_string(crate::codex_config::get_codex_config_path())
            .expect("read live config");
        assert!(
            live_config.contains("requires_openai_auth = false"),
            "proxy-injected OAuth card must keep its neutralized flag; got:\n{live_config}"
        );
        assert!(
            !live_config.contains("requires_openai_auth = true"),
            "a login on disk must not raise the flag on a keyless OAuth card; got:\n{live_config}"
        );
        assert!(
            live_config.contains(&format!(
                "experimental_bearer_token = \"{PROXY_TOKEN_PLACEHOLDER}\""
            )),
            "placeholder must still ride as the provider token; got:\n{live_config}"
        );
        let auth_after: Value = serde_json::from_str(
            &std::fs::read_to_string(crate::codex_config::get_codex_auth_path())
                .expect("read auth.json"),
        )
        .expect("parse auth.json");
        assert_eq!(
            auth_after, oauth_auth,
            "takeover must leave the login untouched"
        );
    }

    #[test]
    #[serial]
    fn codex_custom_provider_live_write_removes_auth_when_preserve_disabled() {
        let _home = TempHome::new();
        crate::settings::reload_settings().expect("reload settings");
        crate::settings::update_settings(crate::settings::AppSettings {
            preserve_codex_official_auth_on_switch: false,
            ..Default::default()
        })
        .expect("disable Codex official auth preservation");

        let db = Arc::new(Database::memory().expect("init db"));
        let service = ProxyService::new(db);
        let oauth_auth = json!({
            "auth_mode": "chatgpt",
            "tokens": {
                "id_token": "oauth-id",
                "access_token": "oauth-access"
            }
        });
        crate::codex_config::write_codex_live_atomic(
            &oauth_auth,
            Some(
                r#"model_provider = "openai"
model = "gpt-5-codex"
"#,
            ),
        )
        .expect("seed live OAuth auth");

        let mut provider = Provider::with_id(
            "rightcode".to_string(),
            "RightCode".to_string(),
            json!({
                "auth": {
                    "OPENAI_API_KEY": "rightcode-key"
                },
                "config": r#"model_provider = "rightcode"
model = "gpt-5-codex"

[model_providers.rightcode]
name = "RightCode"
base_url = "https://rightcode.example/v1"
wire_api = "responses"
"#
            }),
            None,
        );
        provider.category = Some("custom".to_string());
        let takeover_auth = json!({
            "OPENAI_API_KEY": PROXY_TOKEN_PLACEHOLDER
        });
        let takeover_settings = json!({
            "auth": takeover_auth,
            "config": r#"model_provider = "rightcode"
model = "gpt-5-codex"

[model_providers.rightcode]
name = "RightCode"
base_url = "http://127.0.0.1:15721/v1"
wire_api = "responses"
"#
        });

        service
            .write_codex_live_for_provider(&takeover_settings, Some(&provider))
            .expect("write provider-driven Codex live config");

        // Disabled preservation historically overwrote the OAuth login with
        // the placeholder; config-only switching removes auth.json instead —
        // the login is equally gone, and the placeholder now travels as the
        // provider-scoped bearer token that Codex >= 0.149 actually sends.
        assert!(
            !crate::codex_config::get_codex_auth_path().exists(),
            "disabled preservation removes auth.json on a third-party takeover write"
        );

        let live_config = std::fs::read_to_string(crate::codex_config::get_codex_config_path())
            .expect("read live config");
        assert!(
            live_config.contains(&format!(
                "experimental_bearer_token = \"{PROXY_TOKEN_PLACEHOLDER}\""
            )),
            "the placeholder must ride in config.toml as the provider token; got:\n{live_config}"
        );

        crate::settings::update_settings(crate::settings::AppSettings::default())
            .expect("reset settings");
    }

    #[test]
    fn update_toml_base_url_updates_active_model_provider_base_url() {
        let input = r#"
model_provider = "any"
model = "gpt-5.1-codex"
disable_response_storage = true

[model_providers.any]
name = "any"
base_url = "https://anyrouter.top/v1"
wire_api = "responses"
requires_openai_auth = true
"#;

        let new_url = "http://127.0.0.1:5000/v1";
        let output = crate::codex_config::update_codex_toml_field(input, "base_url", new_url)
            .expect("update base_url");

        let parsed: toml::Value =
            toml::from_str(&output).expect("updated config should be valid TOML");

        let base_url = parsed
            .get("model_providers")
            .and_then(|v| v.get("any"))
            .and_then(|v| v.get("base_url"))
            .and_then(|v| v.as_str())
            .expect("model_providers.any.base_url should exist");

        assert_eq!(base_url, new_url);
        assert!(
            parsed.get("base_url").is_none(),
            "should not write top-level base_url"
        );

        let wire_api = parsed
            .get("model_providers")
            .and_then(|v| v.get("any"))
            .and_then(|v| v.get("wire_api"))
            .and_then(|v| v.as_str())
            .expect("model_providers.any.wire_api should exist");
        assert_eq!(wire_api, "responses");
    }

    #[test]
    fn codex_takeover_without_provider_selects_a_local_authenticated_route() {
        for input in [
            "",
            "model = \"gpt-5\"\nbase_url = \"https://old.example/v1\"\n",
            "model_providers = { cc-switch = { name = \"Existing\", base_url = \"https://keep.example/v1\" } }\n",
        ] {
            let url = "http://127.0.0.1:15721/v1";
            let projected = ProxyService::apply_codex_proxy_toml_config_for_provider(input, url, None).unwrap();
            let auth = json!({"OPENAI_API_KEY": PROXY_TOKEN_PLACEHOLDER});
            let live = crate::codex_config::prepare_codex_provider_live_config(&auth, &projected).unwrap();
            println!("takeover_fixture={}", serde_json::to_string(&live).unwrap());
            let doc: toml::Value = toml::from_str(&live).unwrap();
            let id = doc["model_provider"].as_str().expect("explicit provider");
            assert_ne!(id, "openai");
            let table = &doc["model_providers"][id];
            assert_eq!(table["base_url"].as_str(), Some(url));
            assert_eq!(table["wire_api"].as_str(), Some("responses"));
            assert_eq!(table["experimental_bearer_token"].as_str(), Some(PROXY_TOKEN_PLACEHOLDER));
            if input.contains("Existing") {
                assert_eq!(doc["model_providers"]["cc-switch"]["base_url"].as_str(), Some("https://keep.example/v1"));
            }
            let repeated = ProxyService::apply_codex_proxy_toml_config_for_provider(&live, url, None).unwrap();
            let repeated = crate::codex_config::prepare_codex_provider_live_config(&auth, &repeated).unwrap();
            assert_eq!(toml::from_str::<toml::Value>(&repeated).unwrap(), doc);
        }
    }

    #[test]
    fn apply_codex_proxy_toml_config_forces_local_responses_wire_api() {
        let input = r#"
model_provider = "chat_only"
model = "gpt-5.1-codex"

[model_providers.chat_only]
name = "Chat Only"
base_url = "https://chat-only.example/v1"
wire_api = "chat"
"#;

        let proxy_url = "http://127.0.0.1:5000/v1";
        let output =
            ProxyService::apply_codex_proxy_toml_config_for_provider(input, proxy_url, None)
                .expect("apply proxy config");
        let parsed: toml::Value =
            toml::from_str(&output).expect("updated config should be valid TOML");

        let provider = parsed
            .get("model_providers")
            .and_then(|v| v.get("chat_only"))
            .expect("model_providers.chat_only should exist");

        assert_eq!(
            provider.get("base_url").and_then(|v| v.as_str()),
            Some(proxy_url)
        );
        assert_eq!(
            provider.get("wire_api").and_then(|v| v.as_str()),
            Some("responses")
        );
    }

    #[test]
    fn apply_codex_proxy_toml_config_routes_builtin_official_with_native_auth() {
        let mut provider = Provider::with_id(
            "codex-official".to_string(),
            "OpenAI Official".to_string(),
            json!({ "auth": {}, "config": "" }),
            None,
        );
        provider.category = Some("official".to_string());
        let proxy_url = "http://127.0.0.1:5000/v1";

        let output = ProxyService::apply_codex_proxy_toml_config_for_provider(
            "experimental_bearer_token = \"PROXY_MANAGED\"\n",
            proxy_url,
            Some(&provider),
        )
        .expect("apply official proxy config");
        let parsed: toml::Value = toml::from_str(&output).expect("valid official route");
        let route_id = crate::codex_config::CC_SWITCH_CODEX_OFFICIAL_PROXY_PROVIDER_ID;
        let route = &parsed["model_providers"][route_id];

        assert_eq!(parsed["model_provider"].as_str(), Some(route_id));
        assert_eq!(route["base_url"].as_str(), Some(proxy_url));
        assert_eq!(route["requires_openai_auth"].as_bool(), Some(true));
        assert!(parsed.get("experimental_bearer_token").is_none());
    }

    #[test]
    fn apply_codex_proxy_toml_config_fails_closed_for_invalid_official_config() {
        let mut provider = Provider::with_id(
            crate::database::CODEX_OFFICIAL_PROVIDER_ID.to_string(),
            "OpenAI Official".to_string(),
            json!({ "auth": {}, "config": "" }),
            None,
        );
        provider.category = Some("official".to_string());

        let result = ProxyService::apply_codex_proxy_toml_config_for_provider(
            "model_providers = 3\n",
            "http://127.0.0.1:5000/v1",
            Some(&provider),
        );
        assert!(result.is_err());
    }

    #[test]
    fn apply_codex_proxy_toml_config_keeps_upstream_model_for_chat_provider() {
        let input = r#"
model_provider = "deepseek"
model = "deepseek-v4-flash"

[model_providers.deepseek]
name = "DeepSeek"
base_url = "https://api.deepseek.com/v1"
wire_api = "responses"
"#;
        let mut provider = Provider::with_id(
            "deepseek".to_string(),
            "DeepSeek".to_string(),
            json!({
                "config": input
            }),
            None,
        );
        provider.meta = Some(ProviderMeta {
            api_format: Some("openai_chat".to_string()),
            ..Default::default()
        });

        let proxy_url = "http://127.0.0.1:5000/v1";
        let output = ProxyService::apply_codex_proxy_toml_config_for_provider(
            input,
            proxy_url,
            Some(&provider),
        )
        .expect("apply chat proxy config");
        let parsed: toml::Value =
            toml::from_str(&output).expect("updated config should be valid TOML");

        assert_eq!(
            parsed.get("model").and_then(|v| v.as_str()),
            Some("deepseek-v4-flash")
        );
        assert_eq!(
            parsed
                .get("model_providers")
                .and_then(|v| v.get("deepseek"))
                .and_then(|v| v.get("base_url"))
                .and_then(|v| v.as_str()),
            Some(proxy_url)
        );
    }

    #[test]
    fn apply_codex_proxy_toml_config_preserves_model_for_responses_provider() {
        let input = r#"
model_provider = "responses"
model = "upstream-responses-model"

[model_providers.responses]
name = "Responses"
base_url = "https://responses.example/v1"
wire_api = "responses"
"#;
        let mut provider = Provider::with_id(
            "responses".to_string(),
            "Responses".to_string(),
            json!({
                "config": input
            }),
            None,
        );
        provider.meta = Some(ProviderMeta {
            api_format: Some("openai_responses".to_string()),
            ..Default::default()
        });

        let output = ProxyService::apply_codex_proxy_toml_config_for_provider(
            input,
            "http://127.0.0.1:5000/v1",
            Some(&provider),
        )
        .expect("apply responses proxy config");
        let parsed: toml::Value =
            toml::from_str(&output).expect("updated config should be valid TOML");

        assert_eq!(
            parsed.get("model").and_then(|v| v.as_str()),
            Some("upstream-responses-model")
        );
    }

    #[test]
    fn apply_codex_proxy_toml_config_restores_upstream_model_for_responses_provider() {
        let input = r#"
model_provider = "responses"
model = "gpt-5.4"

[model_providers.responses]
name = "Responses"
base_url = "http://127.0.0.1:5000/v1"
wire_api = "responses"
"#;
        let mut provider = Provider::with_id(
            "responses".to_string(),
            "Responses".to_string(),
            json!({
                "config": r#"model_provider = "responses"
model = "upstream-responses-model"

[model_providers.responses]
name = "Responses"
base_url = "https://responses.example/v1"
wire_api = "responses"
"#
            }),
            None,
        );
        provider.meta = Some(ProviderMeta {
            api_format: Some("openai_responses".to_string()),
            ..Default::default()
        });

        let output = ProxyService::apply_codex_proxy_toml_config_for_provider(
            input,
            "http://127.0.0.1:5000/v1",
            Some(&provider),
        )
        .expect("restore responses model");
        let parsed: toml::Value =
            toml::from_str(&output).expect("updated config should be valid TOML");

        assert_eq!(
            parsed.get("model").and_then(|v| v.as_str()),
            Some("upstream-responses-model")
        );
    }

    #[test]
    fn update_toml_base_url_uses_implicit_openai_override() {
        let input = r#"
model = "gpt-5.1-codex"
"#;

        let new_url = "http://127.0.0.1:5000/v1";
        let output = crate::codex_config::update_codex_toml_field(input, "base_url", new_url)
            .expect("update implicit openai base_url");

        let parsed: toml::Value =
            toml::from_str(&output).expect("updated config should be valid TOML");

        let base_url = parsed
            .get("openai_base_url")
            .and_then(|v| v.as_str())
            .expect("openai_base_url should exist");

        assert_eq!(base_url, new_url);
    }

    #[tokio::test]
    #[serial]
    async fn sync_claude_token_does_not_add_anthropic_api_key() {
        let _home = TempHome::new();
        crate::settings::reload_settings().expect("reload settings");

        let db = Arc::new(Database::memory().expect("init db"));
        let service = ProxyService::new(db.clone());

        let provider = Provider::with_id(
            "p1".to_string(),
            "P1".to_string(),
            json!({
                "env": {
                    "ANTHROPIC_BASE_URL": "https://api.anthropic.com",
                    "ANTHROPIC_AUTH_TOKEN": "stale"
                }
            }),
            None,
        );
        db.save_provider("claude", &provider)
            .expect("save provider");
        db.set_current_provider("claude", "p1")
            .expect("set current provider");

        let live_config = json!({
            "env": {
                "ANTHROPIC_AUTH_TOKEN": "fresh"
            }
        });

        service
            .sync_live_config_to_provider(&AppType::Claude, &live_config)
            .await
            .expect("sync");

        let updated = db
            .get_provider_by_id("p1", "claude")
            .expect("get provider")
            .expect("provider exists");
        let env = updated
            .settings_config
            .get("env")
            .and_then(|v| v.as_object())
            .expect("env object");

        assert_eq!(
            env.get("ANTHROPIC_AUTH_TOKEN").and_then(|v| v.as_str()),
            Some("fresh")
        );
        assert!(
            !env.contains_key("ANTHROPIC_API_KEY"),
            "should not add ANTHROPIC_API_KEY when absent"
        );
    }

    #[tokio::test]
    #[serial]
    async fn sync_claude_token_respects_existing_api_key_field() {
        let _home = TempHome::new();
        crate::settings::reload_settings().expect("reload settings");

        let db = Arc::new(Database::memory().expect("init db"));
        let service = ProxyService::new(db.clone());

        let provider = Provider::with_id(
            "p1".to_string(),
            "P1".to_string(),
            json!({
                "env": {
                    "ANTHROPIC_BASE_URL": "https://api.anthropic.com",
                    "ANTHROPIC_API_KEY": "stale"
                }
            }),
            None,
        );
        db.save_provider("claude", &provider)
            .expect("save provider");
        db.set_current_provider("claude", "p1")
            .expect("set current provider");

        let live_config = json!({
            "env": {
                "ANTHROPIC_AUTH_TOKEN": "fresh"
            }
        });

        service
            .sync_live_config_to_provider(&AppType::Claude, &live_config)
            .await
            .expect("sync");

        let updated = db
            .get_provider_by_id("p1", "claude")
            .expect("get provider")
            .expect("provider exists");
        let env = updated
            .settings_config
            .get("env")
            .and_then(|v| v.as_object())
            .expect("env object");

        assert_eq!(
            env.get("ANTHROPIC_API_KEY").and_then(|v| v.as_str()),
            Some("fresh")
        );
        assert!(
            !env.contains_key("ANTHROPIC_AUTH_TOKEN"),
            "should not add ANTHROPIC_AUTH_TOKEN when absent"
        );
    }

    #[tokio::test]
    #[serial]
    async fn switch_proxy_target_updates_live_backup_when_taken_over() {
        let _home = TempHome::new();
        crate::settings::reload_settings().expect("reload settings");

        let db = Arc::new(Database::memory().expect("init db"));
        let service = ProxyService::new(db.clone());

        let provider_a = Provider::with_id(
            "a".to_string(),
            "A".to_string(),
            json!({
                "env": {
                    "ANTHROPIC_API_KEY": "a-key"
                }
            }),
            None,
        );
        let provider_b = Provider::with_id(
            "b".to_string(),
            "B".to_string(),
            json!({
                "env": {
                    "ANTHROPIC_API_KEY": "b-key"
                }
            }),
            None,
        );
        db.save_provider("claude", &provider_a)
            .expect("save provider a");
        db.save_provider("claude", &provider_b)
            .expect("save provider b");
        db.set_current_provider("claude", "a")
            .expect("set current provider");

        // 模拟"已接管"状态：存在 Live 备份（内容不重要，会被热切换更新）
        db.save_live_backup("claude", "{\"env\":{}}")
            .await
            .expect("seed live backup");

        service
            .switch_proxy_target("claude", "b")
            .await
            .expect("switch proxy target");

        // 断言：本地 settings 的 current provider 已同步
        assert_eq!(
            crate::settings::get_current_provider(&AppType::Claude).as_deref(),
            Some("b")
        );

        // 断言：Live 备份已更新为目标供应商配置（用于 stop_with_restore 恢复）
        let backup = db
            .get_live_backup("claude")
            .await
            .expect("get live backup")
            .expect("backup exists");
        let expected = serde_json::to_string(&provider_b.settings_config).expect("serialize");
        assert_eq!(backup.original_config, expected);
    }

    #[tokio::test]
    #[serial]
    async fn hot_switch_provider_updates_claude_live_while_preserving_takeover_fields() {
        let _home = TempHome::new();
        crate::settings::reload_settings().expect("reload settings");

        let db = Arc::new(Database::memory().expect("init db"));
        let service = ProxyService::new(db.clone());

        let provider_a = Provider::with_id(
            "a".to_string(),
            "A".to_string(),
            json!({
                "env": {
                    "ANTHROPIC_API_KEY": "a-key",
                    "ANTHROPIC_BASE_URL": "https://api.a.example",
                    "ANTHROPIC_MODEL": "claude-old"
                },
                "permissions": { "allow": ["Bash"] }
            }),
            None,
        );
        let provider_b = Provider::with_id(
            "b".to_string(),
            "B".to_string(),
            json!({
                "env": {
                    "ANTHROPIC_API_KEY": "b-key",
                    "ANTHROPIC_BASE_URL": "https://api.b.example",
                    "ANTHROPIC_MODEL": "claude-new",
                    "ANTHROPIC_DEFAULT_HAIKU_MODEL": "deepseek-v4-flash",
                    "ANTHROPIC_DEFAULT_HAIKU_MODEL_NAME": "DeepSeek V4 Flash",
                    "ANTHROPIC_DEFAULT_SONNET_MODEL": "deepseek-v4-pro[1M]",
                    "ANTHROPIC_DEFAULT_SONNET_MODEL_NAME": "DeepSeek V4 Pro",
                    "ANTHROPIC_DEFAULT_OPUS_MODEL": "deepseek-v4-ultra [1m]",
                    "CLAUDE_CODE_SUBAGENT_MODEL": "deepseek-v4-pro[1M]"
                },
                "permissions": { "allow": ["Read"] }
            }),
            None,
        );

        db.save_provider("claude", &provider_a)
            .expect("save provider a");
        db.save_provider("claude", &provider_b)
            .expect("save provider b");
        db.set_current_provider("claude", "a")
            .expect("set current provider");
        crate::settings::set_current_provider(&AppType::Claude, Some("a"))
            .expect("set local current provider");
        db.save_live_backup(
            "claude",
            &serde_json::to_string(&provider_a.settings_config).expect("serialize provider a"),
        )
        .await
        .expect("seed live backup");
        service
            .write_claude_live(&json!({
                "env": {
                    "ANTHROPIC_BASE_URL": "http://127.0.0.1:15721",
                    "ANTHROPIC_API_KEY": PROXY_TOKEN_PLACEHOLDER,
                    "ANTHROPIC_MODEL": "stale-model",
                    "ANTHROPIC_DEFAULT_SONNET_MODEL_NAME": "Stale Sonnet",
                    "CLAUDE_CODE_SUBAGENT_MODEL": "stale-subagent"
                },
                "permissions": { "allow": ["Bash"] }
            }))
            .expect("seed taken-over live file");

        service
            .hot_switch_provider("claude", "b")
            .await
            .expect("hot switch provider");

        let live = service.read_claude_live().expect("read live config");
        assert_eq!(
            live.get("permissions"),
            provider_b.settings_config.get("permissions"),
            "provider-derived live settings should be refreshed"
        );
        assert_eq!(
            live.get("env")
                .and_then(|env| env.get("ANTHROPIC_API_KEY"))
                .and_then(|v| v.as_str()),
            Some(PROXY_TOKEN_PLACEHOLDER),
            "takeover token placeholder should be preserved"
        );
        assert_eq!(
            live.get("env")
                .and_then(|env| env.get("ANTHROPIC_BASE_URL"))
                .and_then(|v| v.as_str()),
            Some("http://127.0.0.1:15721"),
            "takeover proxy URL should remain active"
        );
        assert!(
            live.get("env")
                .and_then(|env| env.get("ANTHROPIC_MODEL"))
                .is_none(),
            "fallback model override should be removed in takeover mode"
        );
        let live_env = live
            .get("env")
            .and_then(|env| env.as_object())
            .expect("live env");
        assert_eq!(
            live_env
                .get("ANTHROPIC_DEFAULT_HAIKU_MODEL")
                .and_then(|v| v.as_str()),
            Some("claude-haiku-4-5"),
            "takeover mode should expose a stable Haiku role model"
        );
        assert_eq!(
            live_env
                .get("ANTHROPIC_DEFAULT_HAIKU_MODEL_NAME")
                .and_then(|v| v.as_str()),
            Some("DeepSeek V4 Flash"),
            "model menu should show the current provider Haiku display name"
        );
        assert_eq!(
            live_env
                .get("ANTHROPIC_DEFAULT_SONNET_MODEL")
                .and_then(|v| v.as_str()),
            Some("claude-sonnet-5[1M]"),
            "Sonnet role should carry the local 1M declaration for Claude Code"
        );
        assert_eq!(
            live_env
                .get("ANTHROPIC_DEFAULT_SONNET_MODEL_NAME")
                .and_then(|v| v.as_str()),
            Some("DeepSeek V4 Pro"),
            "stale model display names should be replaced during hot switch"
        );
        assert_eq!(
            live_env
                .get("ANTHROPIC_DEFAULT_OPUS_MODEL")
                .and_then(|v| v.as_str()),
            Some("claude-opus-5[1M]"),
            "Opus role should preserve the current provider 1M capability marker"
        );
        assert_eq!(
            live_env
                .get("ANTHROPIC_DEFAULT_OPUS_MODEL_NAME")
                .and_then(|v| v.as_str()),
            Some("deepseek-v4-ultra"),
            "implicit display names should strip the local 1M marker"
        );
        assert_eq!(
            live_env
                .get("CLAUDE_CODE_SUBAGENT_MODEL")
                .and_then(|v| v.as_str()),
            Some("deepseek-v4-pro[1M]"),
            "subagent model should follow the target provider during hot switch"
        );

        let backup = db
            .get_live_backup("claude")
            .await
            .expect("get live backup")
            .expect("backup exists");
        let expected = serde_json::to_string(&provider_b.settings_config).expect("serialize");
        assert_eq!(backup.original_config, expected);
    }

    #[tokio::test]
    #[serial]
    async fn hot_switch_provider_serializes_same_app_switches() {
        use tokio::time::{sleep, Duration};

        let _home = TempHome::new();
        crate::settings::reload_settings().expect("reload settings");

        let db = Arc::new(Database::memory().expect("init db"));
        let service = ProxyService::new(db.clone());

        let provider_a = Provider::with_id(
            "a".to_string(),
            "A".to_string(),
            json!({ "env": { "ANTHROPIC_API_KEY": "a-key" } }),
            None,
        );
        let provider_b = Provider::with_id(
            "b".to_string(),
            "B".to_string(),
            json!({ "env": { "ANTHROPIC_API_KEY": "b-key" } }),
            None,
        );
        let provider_c = Provider::with_id(
            "c".to_string(),
            "C".to_string(),
            json!({ "env": { "ANTHROPIC_API_KEY": "c-key" } }),
            None,
        );

        db.save_provider("claude", &provider_a)
            .expect("save provider a");
        db.save_provider("claude", &provider_b)
            .expect("save provider b");
        db.save_provider("claude", &provider_c)
            .expect("save provider c");
        db.set_current_provider("claude", "a")
            .expect("set current provider");
        crate::settings::set_current_provider(&AppType::Claude, Some("a"))
            .expect("set local current provider");
        db.save_live_backup("claude", "{\"env\":{}}")
            .await
            .expect("seed live backup");

        let guard = service.lock_switch_for_test("claude").await;
        let service_for_b = service.clone();
        let service_for_c = service.clone();

        let switch_b = tokio::spawn(async move {
            service_for_b
                .hot_switch_provider("claude", "b")
                .await
                .expect("switch to b")
        });
        sleep(Duration::from_millis(20)).await;
        let switch_c = tokio::spawn(async move {
            service_for_c
                .hot_switch_provider("claude", "c")
                .await
                .expect("switch to c")
        });

        sleep(Duration::from_millis(20)).await;
        drop(guard);

        let outcome_b = switch_b.await.expect("join switch b");
        let outcome_c = switch_c.await.expect("join switch c");
        assert!(outcome_b.logical_target_changed);
        assert!(outcome_c.logical_target_changed);

        assert_eq!(
            crate::settings::get_effective_current_provider(&db, &AppType::Claude)
                .expect("effective current"),
            Some("c".to_string())
        );
        assert_eq!(
            crate::settings::get_current_provider(&AppType::Claude).as_deref(),
            Some("c")
        );
        assert_eq!(
            db.get_current_provider("claude").expect("db current"),
            Some("c".to_string())
        );

        let backup = db
            .get_live_backup("claude")
            .await
            .expect("get live backup")
            .expect("backup exists");
        let expected = serde_json::to_string(&provider_c.settings_config).expect("serialize");
        assert_eq!(backup.original_config, expected);
    }

    #[tokio::test]
    #[serial]
    async fn restore_waits_for_hot_switch_and_restores_latest_backup() {
        use tokio::time::{sleep, Duration};

        let _home = TempHome::new();
        crate::settings::reload_settings().expect("reload settings");

        let db = Arc::new(Database::memory().expect("init db"));
        let service = ProxyService::new(db.clone());

        let provider_a = Provider::with_id(
            "a".to_string(),
            "A".to_string(),
            json!({ "env": { "ANTHROPIC_API_KEY": "a-key" } }),
            None,
        );
        let provider_b = Provider::with_id(
            "b".to_string(),
            "B".to_string(),
            json!({ "env": { "ANTHROPIC_API_KEY": "b-key" } }),
            None,
        );

        db.save_provider("claude", &provider_a)
            .expect("save provider a");
        db.save_provider("claude", &provider_b)
            .expect("save provider b");
        db.set_current_provider("claude", "a")
            .expect("set current provider");
        crate::settings::set_current_provider(&AppType::Claude, Some("a"))
            .expect("set local current provider");
        db.save_live_backup(
            "claude",
            &serde_json::to_string(&provider_a.settings_config).expect("serialize provider a"),
        )
        .await
        .expect("seed live backup");
        service
            .write_claude_live(&json!({ "env": { "ANTHROPIC_API_KEY": "stale" } }))
            .expect("seed live file");

        let guard = service.lock_switch_for_test("claude").await;
        let service_for_switch = service.clone();
        let service_for_restore = service.clone();

        let switch_to_b = tokio::spawn(async move {
            service_for_switch
                .hot_switch_provider("claude", "b")
                .await
                .expect("switch to b")
        });
        sleep(Duration::from_millis(20)).await;
        let restore = tokio::spawn(async move {
            service_for_restore
                .restore_live_config_for_app_with_fallback(&AppType::Claude)
                .await
                .expect("restore claude live")
        });

        sleep(Duration::from_millis(20)).await;
        drop(guard);

        let outcome = switch_to_b.await.expect("join switch");
        restore.await.expect("join restore");
        assert!(outcome.logical_target_changed);

        assert_eq!(
            crate::settings::get_effective_current_provider(&db, &AppType::Claude)
                .expect("effective current"),
            Some("b".to_string())
        );

        let backup = db
            .get_live_backup("claude")
            .await
            .expect("get live backup")
            .expect("backup exists");
        let expected = serde_json::to_string(&provider_b.settings_config).expect("serialize");
        assert_eq!(backup.original_config, expected);
        assert_eq!(
            service.read_claude_live().expect("read live"),
            provider_b.settings_config
        );
    }

    #[tokio::test]
    #[serial]
    async fn update_live_backup_from_provider_applies_claude_common_config() {
        let _home = TempHome::new();
        crate::settings::reload_settings().expect("reload settings");

        let db = Arc::new(Database::memory().expect("init db"));
        db.set_config_snippet(
            "claude",
            Some(
                serde_json::json!({
                    "includeCoAuthoredBy": false
                })
                .to_string(),
            ),
        )
        .expect("set common config snippet");

        let service = ProxyService::new(db.clone());

        let mut provider = Provider::with_id(
            "p1".to_string(),
            "P1".to_string(),
            json!({
                "env": {
                    "ANTHROPIC_AUTH_TOKEN": "token",
                    "ANTHROPIC_BASE_URL": "https://claude.example"
                }
            }),
            None,
        );
        provider.meta = Some(ProviderMeta {
            common_config_enabled: Some(true),
            ..Default::default()
        });

        service
            .update_live_backup_from_provider("claude", &provider)
            .await
            .expect("update live backup");

        let backup = db
            .get_live_backup("claude")
            .await
            .expect("get live backup")
            .expect("backup exists");
        let stored: Value =
            serde_json::from_str(&backup.original_config).expect("parse backup json");

        assert_eq!(
            stored.get("includeCoAuthoredBy").and_then(|v| v.as_bool()),
            Some(false),
            "common config should be applied into Claude restore backup"
        );
    }

    #[tokio::test]
    #[serial]
    async fn update_live_backup_from_provider_applies_codex_common_config() {
        let _home = TempHome::new();
        crate::settings::reload_settings().expect("reload settings");

        let db = Arc::new(Database::memory().expect("init db"));
        db.set_config_snippet(
            "codex",
            Some("disable_response_storage = true\n".to_string()),
        )
        .expect("set common config snippet");

        let service = ProxyService::new(db.clone());

        let mut provider = Provider::with_id(
            "p1".to_string(),
            "P1".to_string(),
            json!({
                "auth": {
                    "OPENAI_API_KEY": "token"
                },
                "config": r#"model_provider = "any"
model = "gpt-5"

[model_providers.any]
base_url = "https://codex.example/v1"
"#
            }),
            None,
        );
        provider.meta = Some(ProviderMeta {
            common_config_enabled: Some(true),
            ..Default::default()
        });

        service
            .update_live_backup_from_provider("codex", &provider)
            .await
            .expect("update live backup");

        let backup = db
            .get_live_backup("codex")
            .await
            .expect("get live backup")
            .expect("backup exists");
        let stored: Value =
            serde_json::from_str(&backup.original_config).expect("parse backup json");
        let config = stored
            .get("config")
            .and_then(|v| v.as_str())
            .expect("config string");

        assert!(
            config.contains("disable_response_storage = true"),
            "common config should be applied into Codex restore backup"
        );
    }

    #[tokio::test]
    #[serial]
    async fn update_live_backup_from_managed_official_does_not_freeze_oauth_tokens() {
        let _home = TempHome::new();
        crate::settings::reload_settings().expect("reload settings");
        crate::settings::update_settings(crate::settings::AppSettings {
            preserve_codex_official_auth_on_switch: true,
            ..Default::default()
        })
        .expect("enable official auth preservation");

        let db = Arc::new(Database::memory().expect("init db"));
        let service = ProxyService::new(db.clone());
        service
            .codex_oauth_manager
            .add_test_account_with_user_identity("acct-managed", "managed-token", "managed-user")
            .await
            .expect("seed managed Codex OAuth account");

        db.save_live_backup(
            "codex",
            &serde_json::to_string(&json!({
                "auth": {
                    "auth_mode": "chatgpt",
                    "OPENAI_API_KEY": null,
                    "tokens": {
                        "access_token": "old-native-token",
                        "account_id": "acct-native"
                    }
                },
                "config": ""
            }))
            .expect("serialize seed backup"),
        )
        .await
        .expect("seed live backup");

        let mut provider = Provider::with_id(
            "managed-official".to_string(),
            "OpenAI Official".to_string(),
            json!({
                "auth": {},
                "config": ""
            }),
            None,
        );
        provider.category = Some("official".to_string());
        provider.meta = Some(ProviderMeta {
            auth_binding: Some(AuthBinding {
                source: AuthBindingSource::ManagedAccount,
                auth_provider: Some("codex_oauth".to_string()),
                account_id: Some("acct-managed".to_string()),
            }),
            ..Default::default()
        });

        service
            .update_live_backup_from_provider("codex", &provider)
            .await
            .expect("update live backup");

        let backup = db
            .get_live_backup("codex")
            .await
            .expect("get live backup")
            .expect("backup exists");
        let stored: Value =
            serde_json::from_str(&backup.original_config).expect("parse backup json");

        assert!(
            stored.get("auth").is_none(),
            "official OAuth generations must remain live-only so restore cannot roll them back"
        );
    }

    #[tokio::test]
    #[serial]
    async fn codex_takeover_switch_to_managed_official_replaces_native_account() {
        let _home = TempHome::new();
        crate::settings::reload_settings().expect("reload settings");

        let db = Arc::new(Database::memory().expect("init db"));
        db.update_proxy_config(ProxyConfig {
            listen_port: 15_721,
            ..Default::default()
        })
        .await
        .expect("set proxy port");
        let service = ProxyService::new(db);
        service
            .codex_oauth_manager
            .add_test_account_with_user_identity("acct-managed", "managed-access", "managed-user")
            .await
            .expect("seed managed account");

        let native_auth = json!({
            "auth_mode": "chatgpt",
            "OPENAI_API_KEY": null,
            "tokens": {
                "id_token": "native-id",
                "access_token": "native-access",
                "refresh_token": "native-refresh",
                "account_id": "acct-native"
            },
            "last_refresh": "2026-01-01T00:00:00Z"
        });
        crate::codex_config::write_codex_live_atomic(&native_auth, Some("model = \"gpt-5.4\"\n"))
            .expect("seed native auth");

        let mut provider = Provider::with_id(
            "managed-official".to_string(),
            "OpenAI Official".to_string(),
            json!({ "auth": {}, "config": "model = \"gpt-5.4\"\n" }),
            None,
        );
        provider.category = Some("official".to_string());
        provider.meta = Some(ProviderMeta {
            auth_binding: Some(AuthBinding {
                source: AuthBindingSource::ManagedAccount,
                auth_provider: Some("codex_oauth".to_string()),
                account_id: Some("acct-managed".to_string()),
            }),
            ..Default::default()
        });

        service
            .sync_codex_live_from_provider_while_proxy_active(&provider)
            .await
            .expect("sync managed official takeover");

        let live_auth: Value =
            crate::config::read_json_file(&crate::codex_config::get_codex_auth_path())
                .expect("read managed live auth");
        assert_eq!(
            live_auth
                .pointer("/tokens/account_id")
                .and_then(Value::as_str),
            Some("acct-managed")
        );
        assert_eq!(
            live_auth
                .pointer("/tokens/access_token")
                .and_then(Value::as_str),
            Some("managed-access")
        );
        assert!(
            crate::codex_config::codex_auth_matches_recorded_managed_oauth(
                &live_auth,
                "acct-managed"
            )
            .expect("read managed marker"),
            "takeover write must record ownership of the managed auth"
        );
    }

    #[tokio::test]
    #[serial]
    async fn codex_takeover_unbound_official_preserves_native_account() {
        let _home = TempHome::new();
        crate::settings::reload_settings().expect("reload settings");

        let db = Arc::new(Database::memory().expect("init db"));
        db.update_proxy_config(ProxyConfig {
            listen_port: 15_721,
            ..Default::default()
        })
        .await
        .expect("set proxy port");
        let service = ProxyService::new(db);
        let native_auth = json!({
            "auth_mode": "chatgpt",
            "OPENAI_API_KEY": null,
            "tokens": {
                "id_token": "native-id",
                "access_token": "native-access",
                "refresh_token": "native-refresh",
                "account_id": "acct-native"
            },
            "last_refresh": "2026-01-01T00:00:00Z"
        });
        crate::codex_config::write_codex_live_atomic(&native_auth, Some("model = \"gpt-5.4\"\n"))
            .expect("seed native auth");

        let mut provider = Provider::with_id(
            crate::database::CODEX_OFFICIAL_PROVIDER_ID.to_string(),
            "OpenAI Official".to_string(),
            json!({ "auth": {}, "config": "model = \"gpt-5.4\"\n" }),
            None,
        );
        provider.category = Some("official".to_string());

        service
            .sync_codex_live_from_provider_while_proxy_active(&provider)
            .await
            .expect("sync unbound official takeover");

        let live_auth: Value =
            crate::config::read_json_file(&crate::codex_config::get_codex_auth_path())
                .expect("read native live auth");
        assert_eq!(live_auth, native_auth);
    }

    #[tokio::test]
    #[serial]
    async fn restoring_official_codex_takeover_preserves_rotated_live_auth() {
        let _home = TempHome::new();
        crate::settings::reload_settings().expect("reload settings");

        let db = Arc::new(Database::memory().expect("init db"));
        let service = ProxyService::new(db.clone());
        let mut provider = Provider::with_id(
            "managed-official".to_string(),
            "OpenAI Official".to_string(),
            json!({ "auth": {}, "config": "" }),
            None,
        );
        provider.category = Some("official".to_string());
        provider.meta = Some(ProviderMeta {
            auth_binding: Some(AuthBinding {
                source: AuthBindingSource::ManagedAccount,
                auth_provider: Some("codex_oauth".to_string()),
                account_id: Some("acct-managed".to_string()),
            }),
            ..Default::default()
        });
        db.save_provider("codex", &provider)
            .expect("save official provider");
        db.set_current_provider("codex", &provider.id)
            .expect("set DB current");
        crate::settings::set_current_provider(&AppType::Codex, Some(&provider.id))
            .expect("set local current");

        let stale_backup_auth = json!({
            "auth_mode": "chatgpt",
            "OPENAI_API_KEY": null,
            "tokens": {
                "id_token": "id-r0",
                "access_token": "access-r0",
                "refresh_token": "refresh-r0",
                "account_id": "acct-managed"
            },
            "last_refresh": "2026-01-01T00:00:00Z"
        });
        db.save_live_backup(
            "codex",
            &serde_json::to_string(&json!({
                "auth": stale_backup_auth,
                "config": "model = \"gpt-5.4\"\n"
            }))
            .expect("serialize stale backup"),
        )
        .await
        .expect("save stale backup");

        let rotated_live_auth = json!({
            "auth_mode": "chatgpt",
            "OPENAI_API_KEY": null,
            "tokens": {
                "id_token": "id-r1",
                "access_token": "access-r1",
                "refresh_token": "refresh-r1",
                "account_id": "acct-managed"
            },
            "last_refresh": "2026-01-02T00:00:00Z"
        });
        crate::codex_config::write_codex_live_atomic(
            &rotated_live_auth,
            Some(
                r#"model_provider = "cc-switch"
[model_providers.cc-switch]
base_url = "http://127.0.0.1:15721/v1"
wire_api = "responses"
"#,
            ),
        )
        .expect("seed rotated takeover live");

        service
            .restore_live_config_for_app_with_fallback(&AppType::Codex)
            .await
            .expect("restore official Codex config");

        let restored = service.read_codex_live().expect("read restored Codex live");
        assert_eq!(restored.get("auth"), Some(&rotated_live_auth));
        assert_eq!(
            restored.get("config").and_then(Value::as_str),
            Some("model = \"gpt-5.4\"\n")
        );
    }

    #[test]
    #[serial]
    fn codex_snapshot_rollback_preserves_newer_native_login_without_marker() {
        let _home = TempHome::new();
        crate::settings::reload_settings().expect("reload settings");
        let id_token = crate::codex_config::test_codex_id_token("native-user");

        let auth_r0 = json!({
            "auth_mode": "chatgpt",
            "OPENAI_API_KEY": null,
            "tokens": {
                "id_token": id_token,
                "access_token": "access-r0",
                "refresh_token": "refresh-r0",
                "account_id": "acct-a"
            },
            "last_refresh": "2026-01-01T00:00:00Z"
        });
        crate::codex_config::write_codex_live_atomic(&auth_r0, Some("model = \"before\"\n"))
            .expect("seed R0 live");
        let snapshot = crate::codex_config::CodexLiveStateSnapshot::capture()
            .expect("capture transaction snapshot");

        let auth_r1 = json!({
            "auth_mode": "chatgpt",
            "OPENAI_API_KEY": null,
            "tokens": {
                "id_token": crate::codex_config::test_codex_id_token("native-user"),
                "access_token": "access-r1",
                "refresh_token": "refresh-r1",
                "account_id": "acct-a"
            },
            "last_refresh": "2026-01-02T00:00:00Z"
        });
        crate::codex_config::write_codex_live_atomic(&auth_r1, Some("model = \"after\"\n"))
            .expect("write concurrent R1 live");

        snapshot
            .restore_preserving_newer_same_account_auth()
            .expect("selective rollback");

        let restored: Value =
            crate::config::read_json_file(&crate::codex_config::get_codex_auth_path())
                .expect("read restored auth");
        assert_eq!(restored, auth_r1, "newer same-account auth must survive");
        assert!(!crate::codex_config::codex_managed_oauth_live_auth_marker_exists());
        assert_eq!(
            std::fs::read_to_string(crate::codex_config::get_codex_config_path())
                .expect("read rolled-back config"),
            "model = \"before\"\n"
        );
    }

    #[test]
    #[serial]
    fn codex_snapshot_rollback_restores_previous_local_account_in_same_workspace() {
        let _home = TempHome::new();
        crate::settings::reload_settings().expect("reload settings");
        let id_token_a = crate::codex_config::test_codex_id_token("user-a");

        let auth_a = json!({
            "auth_mode": "chatgpt",
            "OPENAI_API_KEY": null,
            "tokens": {
                "id_token": id_token_a,
                "access_token": "access-a",
                "refresh_token": "refresh-a",
                "account_id": "workspace-shared"
            },
            "last_refresh": "2026-01-01T00:00:00Z"
        });
        crate::codex_config::write_codex_live_atomic(&auth_a, Some("model = \"before\"\n"))
            .expect("seed account A live");
        crate::codex_config::record_codex_managed_oauth_live_auth(&auth_a, "local-a")
            .expect("record A marker");
        let snapshot = crate::codex_config::CodexLiveStateSnapshot::capture()
            .expect("capture account A snapshot");

        let auth_b = json!({
            "auth_mode": "chatgpt",
            "OPENAI_API_KEY": null,
            "tokens": {
                "id_token": crate::codex_config::test_codex_id_token("user-b"),
                "access_token": "access-b",
                "refresh_token": "refresh-b",
                "account_id": "workspace-shared"
            },
            "last_refresh": "2026-01-02T00:00:00Z"
        });
        crate::codex_config::write_codex_live_atomic(&auth_b, Some("model = \"after\"\n"))
            .expect("write account B live");
        crate::codex_config::record_codex_managed_oauth_live_auth(&auth_b, "local-b")
            .expect("record B marker");

        snapshot
            .restore_preserving_newer_same_account_auth()
            .expect("cross-account rollback");

        let restored: Value =
            crate::config::read_json_file(&crate::codex_config::get_codex_auth_path())
                .expect("read restored auth");
        assert_eq!(restored, auth_a, "failed A to B change must restore A");
        assert!(
            crate::codex_config::codex_auth_matches_recorded_managed_oauth(&restored, "local-a")
                .expect("check restored A marker")
        );
        assert_eq!(
            std::fs::read_to_string(crate::codex_config::get_codex_config_path())
                .expect("read rolled-back config"),
            "model = \"before\"\n"
        );
    }

    #[tokio::test]
    #[serial]
    async fn update_live_backup_clearing_managed_codex_auth_keeps_official_auth_live_only() {
        let _home = TempHome::new();
        crate::settings::reload_settings().expect("reload settings");
        crate::settings::update_settings(crate::settings::AppSettings {
            preserve_codex_official_auth_on_switch: true,
            ..Default::default()
        })
        .expect("enable official auth preservation");

        let db = Arc::new(Database::memory().expect("init db"));
        let service = ProxyService::new(db.clone());
        let native_auth = json!({
            "auth_mode": "chatgpt",
            "OPENAI_API_KEY": null,
            "tokens": {
                "access_token": "native-token",
                "account_id": "acct-managed"
            }
        });

        db.save_live_backup(
            "codex",
            &serde_json::to_string(&json!({
                "auth": native_auth,
                "config": ""
            }))
            .expect("serialize seed backup"),
        )
        .await
        .expect("seed live backup");

        let mut provider = Provider::with_id(
            crate::database::CODEX_OFFICIAL_PROVIDER_ID.to_string(),
            "OpenAI Official".to_string(),
            json!({
                "auth": {},
                "config": ""
            }),
            None,
        );
        provider.category = Some("official".to_string());

        service
            .update_live_backup_from_provider_inner("codex", &provider, Some("acct-managed"))
            .await
            .expect("update live backup");

        let backup = db
            .get_live_backup("codex")
            .await
            .expect("get live backup")
            .expect("backup exists");
        let stored: Value =
            serde_json::from_str(&backup.original_config).expect("parse backup json");

        assert!(
            stored.get("auth").is_none(),
            "official native auth must not be frozen into the restore backup"
        );
    }

    #[tokio::test]
    #[serial]
    async fn update_live_backup_from_provider_preserves_codex_mcp_servers() {
        let _home = TempHome::new();
        crate::settings::reload_settings().expect("reload settings");

        let db = Arc::new(Database::memory().expect("init db"));
        let service = ProxyService::new(db.clone());

        db.save_live_backup(
            "codex",
            &serde_json::to_string(&json!({
                "auth": {
                    "OPENAI_API_KEY": "old-token"
                },
                "config": r#"model_provider = "any"
model = "gpt-4"

[model_providers.any]
base_url = "https://old.example/v1"

[mcp_servers.echo]
command = "npx"
args = ["echo-server"]
"#
            }))
            .expect("serialize seed backup"),
        )
        .await
        .expect("seed live backup");

        let provider = Provider::with_id(
            "p2".to_string(),
            "P2".to_string(),
            json!({
                "auth": {
                    "OPENAI_API_KEY": "new-token"
                },
                "config": r#"model_provider = "any"
model = "gpt-5"

[model_providers.any]
base_url = "https://new.example/v1"
"#
            }),
            None,
        );

        service
            .update_live_backup_from_provider("codex", &provider)
            .await
            .expect("update live backup");

        let backup = db
            .get_live_backup("codex")
            .await
            .expect("get live backup")
            .expect("backup exists");
        let stored: Value =
            serde_json::from_str(&backup.original_config).expect("parse backup json");
        let config = stored
            .get("config")
            .and_then(|v| v.as_str())
            .expect("config string");

        assert!(
            config.contains("[mcp_servers.echo]"),
            "existing Codex MCP section should survive proxy hot-switch backup update"
        );
        assert!(
            config.contains("https://new.example/v1"),
            "provider-specific base_url should still update to the new provider"
        );
    }

    #[tokio::test]
    #[serial]
    async fn hot_switch_codex_provider_preserves_provider_model_provider_in_backup_and_restore() {
        let _home = TempHome::new();
        crate::settings::reload_settings().expect("reload settings");

        let db = Arc::new(Database::memory().expect("init db"));
        let service = ProxyService::new(db.clone());

        let provider_a = Provider::with_id(
            "a".to_string(),
            "RightCode".to_string(),
            json!({
                "auth": {
                    "OPENAI_API_KEY": "rightcode-key"
                },
                "config": r#"model_provider = "rightcode"
model = "gpt-5.4"

[model_providers.rightcode]
name = "RightCode"
base_url = "https://rightcode.example/v1"
wire_api = "responses"
requires_openai_auth = true
"#
            }),
            None,
        );
        let provider_b = Provider::with_id(
            "b".to_string(),
            "AiHubMix".to_string(),
            json!({
                "auth": {
                    "OPENAI_API_KEY": "aihubmix-key"
                },
                "config": r#"model_provider = "aihubmix"
model = "gpt-5.4"

[model_providers.aihubmix]
name = "AiHubMix"
base_url = "https://aihubmix.example/v1"
wire_api = "responses"
requires_openai_auth = true
"#
            }),
            None,
        );

        db.save_provider("codex", &provider_a)
            .expect("save provider a");
        db.save_provider("codex", &provider_b)
            .expect("save provider b");
        db.set_current_provider("codex", "a")
            .expect("set current provider");
        crate::settings::set_current_provider(&AppType::Codex, Some("a"))
            .expect("set local current provider");
        db.save_live_backup(
            "codex",
            &serde_json::to_string(&provider_a.settings_config).expect("serialize provider a"),
        )
        .await
        .expect("seed live backup");
        service
            .write_codex_live(&json!({
                "auth": {
                    "OPENAI_API_KEY": PROXY_TOKEN_PLACEHOLDER
                },
                "config": r#"model_provider = "rightcode"
model = "gpt-5.4"

[model_providers.rightcode]
name = "RightCode"
base_url = "http://127.0.0.1:15721/v1"
wire_api = "responses"
requires_openai_auth = true
"#
            }))
            .expect("seed taken-over Codex live config");

        service
            .hot_switch_provider("codex", "b")
            .await
            .expect("hot switch Codex provider");

        let backup = db
            .get_live_backup("codex")
            .await
            .expect("get live backup")
            .expect("backup exists");
        let stored: Value =
            serde_json::from_str(&backup.original_config).expect("parse backup json");
        let backup_config = stored
            .get("config")
            .and_then(|v| v.as_str())
            .expect("backup config string");
        let parsed_backup: toml::Value =
            toml::from_str(backup_config).expect("parse backup config");
        assert_eq!(
            parsed_backup.get("model_provider").and_then(|v| v.as_str()),
            Some("aihubmix"),
            "provider-derived restore backup should preserve the provider's model_provider"
        );
        let backup_model_providers = parsed_backup
            .get("model_providers")
            .and_then(|v| v.as_table())
            .expect("backup model_providers");
        assert!(backup_model_providers.get("custom").is_none());
        assert_eq!(
            backup_model_providers
                .get("aihubmix")
                .and_then(|v| v.get("base_url"))
                .and_then(|v| v.as_str()),
            Some("https://aihubmix.example/v1"),
            "provider id should point at the hot-switched provider endpoint"
        );

        let live = service.read_codex_live().expect("read Codex live config");
        let live_config = live
            .get("config")
            .and_then(|v| v.as_str())
            .expect("live config string");
        let parsed_live: toml::Value = toml::from_str(live_config).expect("parse live config");
        assert_eq!(
            parsed_live.get("model_provider").and_then(|v| v.as_str()),
            Some("aihubmix"),
            "hot-switched Codex live config should expose the selected provider"
        );
        assert_eq!(
            parsed_live
                .get("model_providers")
                .and_then(|v| v.get("aihubmix"))
                .and_then(|v| v.get("name"))
                .and_then(|v| v.as_str()),
            Some("AiHubMix"),
            "Codex app provider label should follow the selected provider"
        );
        assert_eq!(
            parsed_live
                .get("model_providers")
                .and_then(|v| v.get("aihubmix"))
                .and_then(|v| v.get("base_url"))
                .and_then(|v| v.as_str()),
            Some("http://127.0.0.1:15721/v1"),
            "taken-over live config should stay pointed at the local proxy"
        );

        service
            .restore_live_config_for_app_with_fallback(&AppType::Codex)
            .await
            .expect("restore Codex live config");

        let live = service.read_codex_live().expect("read Codex live config");
        let live_config = live
            .get("config")
            .and_then(|v| v.as_str())
            .expect("live config string");
        let parsed_live: toml::Value = toml::from_str(live_config).expect("parse live config");
        assert_eq!(
            parsed_live.get("model_provider").and_then(|v| v.as_str()),
            Some("aihubmix"),
            "restored Codex live config should preserve the provider's model_provider"
        );
        assert_eq!(
            live.get("auth")
                .and_then(|auth| auth.get("OPENAI_API_KEY"))
                .and_then(|v| v.as_str()),
            Some("aihubmix-key"),
            "restore should still use the hot-switched provider auth"
        );
    }

    #[tokio::test]
    #[serial]
    async fn hot_switch_codex_chat_provider_updates_live_provider_display() {
        let _home = TempHome::new();
        crate::settings::reload_settings().expect("reload settings");

        let db = Arc::new(Database::memory().expect("init db"));
        let service = ProxyService::new(db.clone());

        let provider_a = Provider::with_id(
            "a".to_string(),
            "Responses".to_string(),
            json!({
                "auth": {
                    "OPENAI_API_KEY": "responses-key"
                },
                "config": r#"model_provider = "stable"
model = "responses-model"

[model_providers.stable]
name = "Stable"
base_url = "https://responses.example/v1"
wire_api = "responses"
requires_openai_auth = true
"#
            }),
            None,
        );
        let mut provider_b = Provider::with_id(
            "b".to_string(),
            "DeepSeek".to_string(),
            json!({
                "auth": {
                    "OPENAI_API_KEY": "deepseek-key"
                },
                "config": r#"model_provider = "deepseek"
model = "deepseek-v4-flash"

[model_providers.deepseek]
name = "DeepSeek"
base_url = "https://api.deepseek.com/v1"
wire_api = "responses"
requires_openai_auth = true
"#
            }),
            None,
        );
        provider_b.meta = Some(ProviderMeta {
            api_format: Some("openai_chat".to_string()),
            ..Default::default()
        });

        db.save_provider("codex", &provider_a)
            .expect("save provider a");
        db.save_provider("codex", &provider_b)
            .expect("save provider b");
        db.set_current_provider("codex", "a")
            .expect("set current provider");
        crate::settings::set_current_provider(&AppType::Codex, Some("a"))
            .expect("set local current provider");
        db.save_live_backup(
            "codex",
            &serde_json::to_string(&provider_a.settings_config).expect("serialize provider a"),
        )
        .await
        .expect("seed live backup");
        service
            .write_codex_live(&json!({
                "auth": {
                    "OPENAI_API_KEY": PROXY_TOKEN_PLACEHOLDER
                },
                "config": r#"model_provider = "stable"
model = "responses-model"

[model_providers.stable]
name = "Stable"
base_url = "http://127.0.0.1:15721/v1"
wire_api = "responses"
requires_openai_auth = true
"#
            }))
            .expect("seed taken-over Codex live config");

        service
            .hot_switch_provider("codex", "b")
            .await
            .expect("hot switch Codex provider");

        let live = service.read_codex_live().expect("read Codex live config");
        let live_config = live
            .get("config")
            .and_then(|v| v.as_str())
            .expect("live config string");
        let parsed_live: toml::Value = toml::from_str(live_config).expect("parse live config");

        assert_eq!(
            parsed_live.get("model_provider").and_then(|v| v.as_str()),
            Some("deepseek")
        );
        assert_eq!(
            parsed_live
                .get("model_providers")
                .and_then(|v| v.get("deepseek"))
                .and_then(|v| v.get("name"))
                .and_then(|v| v.as_str()),
            Some("DeepSeek")
        );
        assert_eq!(
            parsed_live
                .get("model_providers")
                .and_then(|v| v.get("deepseek"))
                .and_then(|v| v.get("base_url"))
                .and_then(|v| v.as_str()),
            Some("http://127.0.0.1:15721/v1")
        );
        assert_eq!(
            parsed_live.get("model").and_then(|v| v.as_str()),
            Some("deepseek-v4-flash")
        );
        assert_eq!(
            live.get("auth")
                .and_then(|auth| auth.get("OPENAI_API_KEY"))
                .and_then(|v| v.as_str()),
            Some(PROXY_TOKEN_PLACEHOLDER)
        );
    }

    #[tokio::test]
    #[serial]
    async fn update_live_backup_from_provider_keeps_new_codex_mcp_entries_on_conflict() {
        let _home = TempHome::new();
        crate::settings::reload_settings().expect("reload settings");

        let db = Arc::new(Database::memory().expect("init db"));
        let service = ProxyService::new(db.clone());

        db.save_live_backup(
            "codex",
            &serde_json::to_string(&json!({
                "auth": {
                    "OPENAI_API_KEY": "old-token"
                },
                "config": r#"[mcp_servers.shared]
command = "old-command"

[mcp_servers.legacy]
command = "legacy-command"
"#
            }))
            .expect("serialize seed backup"),
        )
        .await
        .expect("seed live backup");

        let provider = Provider::with_id(
            "p2".to_string(),
            "P2".to_string(),
            json!({
                "auth": {
                    "OPENAI_API_KEY": "new-token"
                },
                "config": r#"[mcp_servers.shared]
command = "new-command"

[mcp_servers.latest]
command = "latest-command"
"#
            }),
            None,
        );

        service
            .update_live_backup_from_provider("codex", &provider)
            .await
            .expect("update live backup");

        let backup = db
            .get_live_backup("codex")
            .await
            .expect("get live backup")
            .expect("backup exists");
        let stored: Value =
            serde_json::from_str(&backup.original_config).expect("parse backup json");
        let config = stored
            .get("config")
            .and_then(|v| v.as_str())
            .expect("config string");
        let parsed: toml::Value = toml::from_str(config).expect("parse merged codex config");

        let mcp_servers = parsed
            .get("mcp_servers")
            .expect("mcp_servers should be present");
        assert_eq!(
            mcp_servers
                .get("shared")
                .and_then(|v| v.get("command"))
                .and_then(|v| v.as_str()),
            Some("new-command"),
            "new provider/common-config MCP definition should win on conflict"
        );
        assert_eq!(
            mcp_servers
                .get("legacy")
                .and_then(|v| v.get("command"))
                .and_then(|v| v.as_str()),
            Some("legacy-command"),
            "backup-only MCP entries should still be preserved"
        );
        assert_eq!(
            mcp_servers
                .get("latest")
                .and_then(|v| v.get("command"))
                .and_then(|v| v.as_str()),
            Some("latest-command"),
            "new MCP entries should remain in the restore backup"
        );
    }

    #[tokio::test]
    #[serial]
    async fn provider_switch_with_restored_codex_backup_refreshes_catalog_and_common_config() {
        let _home = TempHome::new();
        crate::settings::reload_settings().expect("reload settings");
        seed_codex_model_template();

        let db = Arc::new(Database::memory().expect("init db"));
        let state = crate::store::AppState::new(db.clone());

        db.set_config_snippet(
            "codex",
            Some(
                r#"[mcp_servers.shared]
command = "shared-command"
"#
                .to_string(),
            ),
        )
        .expect("set common config snippet");

        let proxy_config = ProxyConfig {
            listen_port: 0,
            ..Default::default()
        };
        db.update_proxy_config(proxy_config)
            .await
            .expect("set test proxy config");
        state
            .proxy_service
            .start()
            .await
            .expect("start proxy server");

        let config_a = r#"model_provider = "provider-a"
model = "model-a"

[model_providers.provider-a]
name = "ProviderA"
base_url = "https://provider-a.example/v1"
wire_api = "responses"
requires_openai_auth = true
"#;
        let config_b = r#"model_provider = "provider-b"
model = "model-b"

[model_providers.provider-b]
name = "ProviderB"
base_url = "https://provider-b.example/v1"
wire_api = "responses"
requires_openai_auth = true
"#;

        let provider_a = Provider::with_id(
            "a".to_string(),
            "ProviderA".to_string(),
            serde_json::json!({
                "auth": { "OPENAI_API_KEY": "key-a" },
                "config": config_a,
                "modelCatalog": { "models": [{ "model": "model-a" }] }
            }),
            None,
        );
        let mut provider_b = Provider::with_id(
            "b".to_string(),
            "ProviderB".to_string(),
            serde_json::json!({
                "auth": { "OPENAI_API_KEY": "key-b" },
                "config": config_b,
                "modelCatalog": { "models": [{ "model": "model-b" }] }
            }),
            None,
        );
        provider_b.meta = Some(ProviderMeta {
            common_config_enabled: Some(true),
            ..Default::default()
        });

        db.save_provider("codex", &provider_a)
            .expect("save provider a");
        db.save_provider("codex", &provider_b)
            .expect("save provider b");
        db.set_current_provider("codex", "a")
            .expect("set current provider a");
        crate::settings::set_current_provider(&AppType::Codex, Some("a"))
            .expect("set local current provider a");

        state
            .proxy_service
            .write_codex_live_for_provider(&provider_a.settings_config, Some(&provider_a))
            .expect("seed live codex config");
        assert!(
            !state
                .proxy_service
                .detect_takeover_in_live_config_for_app(&AppType::Codex),
            "seeded live config should not be proxy-taken-over"
        );

        db.save_live_backup(
            "codex",
            &serde_json::to_string(&provider_a.settings_config).expect("serialize backup"),
        )
        .await
        .expect("seed restored backup");

        crate::services::provider::ProviderService::switch(&state, AppType::Codex, "b")
            .expect("provider switch to provider b");
        state.proxy_service.stop().await.expect("stop proxy server");

        let catalog_path = crate::codex_config::get_codex_model_catalog_path();
        assert!(
            catalog_path.exists(),
            "cc-switch-model-catalog.json must be created on provider switch"
        );
        let catalog_text = std::fs::read_to_string(&catalog_path).expect("read catalog json");
        let catalog: serde_json::Value =
            serde_json::from_str(&catalog_text).expect("parse catalog json");
        let slugs: Vec<&str> = catalog
            .get("models")
            .and_then(|m| m.as_array())
            .map(|arr| {
                arr.iter()
                    .filter_map(|e| e.get("slug").and_then(|s| s.as_str()))
                    .collect()
            })
            .unwrap_or_default();
        assert!(
            slugs.contains(&"model-b"),
            "catalog must contain provider B's model after switch; got: {slugs:?}"
        );
        assert!(
            !slugs.contains(&"model-a"),
            "catalog must not contain stale provider A model after switch; got: {slugs:?}"
        );

        let config_path = crate::codex_config::get_codex_config_path();
        let config_text = std::fs::read_to_string(&config_path).expect("read config.toml");
        assert!(
            config_text.contains("model_catalog_json"),
            "config.toml must reference model_catalog_json after switch"
        );
        assert!(
            config_text.contains("[mcp_servers.shared]"),
            "config.toml must keep common config after switch"
        );
        assert!(
            config_text.contains(r#"command = "shared-command""#),
            "config.toml must include common config content after switch"
        );
    }

    #[tokio::test]
    #[serial]
    async fn provider_switch_with_restored_codex_backup_propagates_catalog_write_errors() {
        let _home = TempHome::new();
        crate::settings::reload_settings().expect("reload settings");
        seed_codex_model_template();

        let db = Arc::new(Database::memory().expect("init db"));
        let state = crate::store::AppState::new(db.clone());

        let proxy_config = ProxyConfig {
            listen_port: 0,
            ..Default::default()
        };
        db.update_proxy_config(proxy_config)
            .await
            .expect("set test proxy config");
        state
            .proxy_service
            .start()
            .await
            .expect("start proxy server");

        let config_a = r#"model_provider = "provider-a"
model = "model-a"

[model_providers.provider-a]
name = "ProviderA"
base_url = "https://provider-a.example/v1"
wire_api = "responses"
requires_openai_auth = true
"#;
        let config_b = r#"model_provider = "provider-b"
model = "model-b"

[model_providers.provider-b]
name = "ProviderB"
base_url = "https://provider-b.example/v1"
wire_api = "responses"
requires_openai_auth = true
"#;

        let provider_a = Provider::with_id(
            "a".to_string(),
            "ProviderA".to_string(),
            serde_json::json!({
                "auth": { "OPENAI_API_KEY": "key-a" },
                "config": config_a,
                "modelCatalog": { "models": [{ "model": "model-a" }] }
            }),
            None,
        );
        let provider_b = Provider::with_id(
            "b".to_string(),
            "ProviderB".to_string(),
            serde_json::json!({
                "auth": { "OPENAI_API_KEY": "key-b" },
                "config": config_b,
                "modelCatalog": { "models": [{ "model": "model-b" }] }
            }),
            None,
        );

        db.save_provider("codex", &provider_a)
            .expect("save provider a");
        db.save_provider("codex", &provider_b)
            .expect("save provider b");
        db.set_current_provider("codex", "a")
            .expect("set current provider a");
        crate::settings::set_current_provider(&AppType::Codex, Some("a"))
            .expect("set local current provider a");

        state
            .proxy_service
            .write_codex_live_for_provider(&provider_a.settings_config, Some(&provider_a))
            .expect("seed live codex config");
        assert!(
            !state
                .proxy_service
                .detect_takeover_in_live_config_for_app(&AppType::Codex),
            "seeded live config should not be proxy-taken-over"
        );

        db.save_live_backup(
            "codex",
            &serde_json::to_string(&provider_a.settings_config).expect("serialize backup"),
        )
        .await
        .expect("seed restored backup");

        let catalog_path = crate::codex_config::get_codex_model_catalog_path();
        if catalog_path.exists() {
            std::fs::remove_file(&catalog_path).expect("remove catalog file");
        }
        std::fs::create_dir_all(&catalog_path).expect("turn catalog path into directory");

        let err = crate::services::provider::ProviderService::switch(&state, AppType::Codex, "b")
            .expect_err("provider switch should fail when catalog cannot be written");
        state.proxy_service.stop().await.expect("stop proxy server");

        let message = err.to_string();
        assert!(
            message.contains("写入 Codex 配置失败")
                || message.contains("原子替换失败")
                || (message.contains("捕获 Codex 热切换前状态失败")
                    && message
                        .contains(crate::codex_config::CC_SWITCH_CODEX_MODEL_CATALOG_FILENAME)),
            "switch should surface catalog write failure, got: {message}"
        );
    }

    #[tokio::test]
    #[serial]
    async fn codex_direct_live_write_rolls_back_when_provider_commit_fails() {
        let _home = TempHome::new();
        crate::settings::reload_settings().expect("reload settings");

        let db = Arc::new(Database::memory().expect("init db"));
        let state = crate::store::AppState::new(db.clone());
        db.update_proxy_config(ProxyConfig {
            listen_port: 0,
            ..Default::default()
        })
        .await
        .expect("set test proxy config");
        state
            .proxy_service
            .start()
            .await
            .expect("start proxy server");

        let provider_a = Provider::with_id(
            "a".to_string(),
            "Provider A".to_string(),
            json!({
                "auth": { "OPENAI_API_KEY": "key-a" },
                "config": "model_provider = \"provider-a\"\nmodel = \"model-a\"\n\n[model_providers.provider-a]\nname = \"Provider A\"\nbase_url = \"https://a.example/v1\"\nwire_api = \"responses\"\nrequires_openai_auth = true\n"
            }),
            None,
        );
        let provider_b = Provider::with_id(
            "b".to_string(),
            "Provider B".to_string(),
            json!({
                "auth": { "OPENAI_API_KEY": "key-b" },
                "config": "model_provider = \"provider-b\"\nmodel = \"model-b\"\n\n[model_providers.provider-b]\nname = \"Provider B\"\nbase_url = \"https://b.example/v1\"\nwire_api = \"responses\"\nrequires_openai_auth = true\n"
            }),
            None,
        );
        db.save_provider("codex", &provider_a)
            .expect("save provider a");
        db.save_provider("codex", &provider_b)
            .expect("save provider b");
        db.set_current_provider("codex", "a")
            .expect("set current provider a");
        crate::settings::set_current_provider(&AppType::Codex, Some("a"))
            .expect("set local current provider a");
        state
            .proxy_service
            .write_codex_live_for_provider(&provider_a.settings_config, Some(&provider_a))
            .expect("seed direct live config");
        db.save_live_backup(
            "codex",
            &serde_json::to_string(&provider_a.settings_config).expect("serialize backup"),
        )
        .await
        .expect("seed restored backup");
        let original_live = state
            .proxy_service
            .read_codex_live()
            .expect("read original live config");

        {
            let conn = db.conn.lock().expect("lock database");
            conn.execute_batch(
                "CREATE TRIGGER reject_codex_current_update
                 BEFORE UPDATE OF is_current ON providers
                 WHEN NEW.app_type = 'codex'
                 BEGIN
                   SELECT RAISE(ABORT, 'forced current-provider commit failure');
                 END;",
            )
            .expect("install failure trigger");
        }

        let error = crate::services::provider::ProviderService::switch(&state, AppType::Codex, "b")
            .expect_err("database commit should fail");
        state.proxy_service.stop().await.expect("stop proxy server");

        assert!(error
            .to_string()
            .contains("forced current-provider commit failure"));
        assert_eq!(
            state
                .proxy_service
                .read_codex_live()
                .expect("read rolled-back live config"),
            original_live,
            "commit failure must restore the exact direct Live snapshot"
        );
        assert_eq!(
            db.get_current_provider("codex")
                .expect("read current provider")
                .as_deref(),
            Some("a")
        );
        assert_eq!(
            crate::settings::get_current_provider(&AppType::Codex).as_deref(),
            Some("a")
        );
    }

    #[tokio::test]
    #[serial]
    async fn codex_active_takeover_hot_switch_failure_restores_native_official_auth() {
        let _home = TempHome::new();
        crate::settings::reload_settings().expect("reload settings");

        let db = Arc::new(Database::memory().expect("init db"));
        use_ephemeral_proxy_port(&db).await;
        let service = ProxyService::new(db.clone());
        service
            .codex_oauth_manager
            .add_test_account_with_user_identity("acct-managed-b", "managed-access-b", "user-b")
            .await
            .expect("seed managed account B");

        let native_auth = json!({
            "auth_mode": "chatgpt",
            "OPENAI_API_KEY": null,
            "tokens": {
                "id_token": "native-id",
                "access_token": "native-access",
                "refresh_token": "native-refresh",
                "account_id": "acct-native"
            },
            "last_refresh": "2026-01-01T00:00:00Z"
        });
        crate::codex_config::write_codex_live_atomic(&native_auth, Some("model = \"gpt-5.4\"\n"))
            .expect("seed native official live");

        let mut official = Provider::with_id(
            crate::database::CODEX_OFFICIAL_PROVIDER_ID.to_string(),
            "OpenAI Official".to_string(),
            json!({ "auth": {}, "config": "model = \"gpt-5.4\"\n" }),
            None,
        );
        official.category = Some("official".to_string());
        db.save_provider("codex", &official)
            .expect("save unbound official");
        db.set_current_provider("codex", &official.id)
            .expect("set DB current");
        crate::settings::set_current_provider(&AppType::Codex, Some(&official.id))
            .expect("set local current");

        service
            .set_takeover_for_app("codex", true)
            .await
            .expect("enable unbound official takeover");
        let backup_before = db
            .get_live_backup("codex")
            .await
            .expect("read original backup")
            .expect("backup exists");
        let live_before = crate::codex_config::CodexLiveStateSnapshot::capture()
            .expect("capture native takeover live");

        official.meta = Some(ProviderMeta {
            auth_binding: Some(AuthBinding {
                source: AuthBindingSource::ManagedAccount,
                auth_provider: Some("codex_oauth".to_string()),
                account_id: Some("acct-managed-b".to_string()),
            }),
            ..Default::default()
        });
        db.save_provider("codex", &official)
            .expect("persist managed target before hot-switch projection");
        {
            let conn = db.conn.lock().expect("lock database");
            conn.execute_batch(
                "CREATE TRIGGER reject_managed_official_current_commit
                 BEFORE UPDATE OF is_current ON providers
                 WHEN NEW.app_type = 'codex'
                 BEGIN
                   SELECT RAISE(ABORT, 'forced managed official current failure');
                 END;",
            )
            .expect("install current failure trigger");
        }

        let error = service
            .hot_switch_provider("codex", &official.id)
            .await
            .expect_err("current commit failure should abort hot-switch");
        service.stop().await.expect("stop test proxy");

        assert!(error.contains("forced managed official current failure"));
        assert_eq!(
            db.get_live_backup("codex")
                .await
                .expect("read rolled-back backup")
                .expect("backup remains")
                .original_config,
            backup_before.original_config
        );
        assert_eq!(
            crate::codex_config::CodexLiveStateSnapshot::capture()
                .expect("capture rolled-back takeover live"),
            live_before,
            "failed projection must restore native auth/config/catalog/marker exactly"
        );
        assert_eq!(
            db.get_current_provider("codex")
                .expect("read DB current")
                .as_deref(),
            Some(official.id.as_str())
        );
    }

    /// Regression: turning proxy takeover off restores Live from the backup. The
    /// backup snapshot is `read_codex_live_settings()` output (`{auth, config}`,
    /// never an inline `modelCatalog`). The restore must NOT route the config
    /// through catalog projection, which would see no specs and strip the
    /// `model_catalog_json` pointer — silently dropping the user's Codex model
    /// mapping from Live even though the DB SSOT still holds it.
    #[tokio::test]
    #[serial]
    async fn codex_restore_from_backup_preserves_model_catalog_pointer() {
        let _home = TempHome::new();
        crate::settings::reload_settings().expect("reload settings");

        let db = Arc::new(Database::memory().expect("init db"));
        let service = ProxyService::new(db.clone());

        // Pre-takeover Live state: config.toml points at the cc-switch generated
        // catalog file, and that file exists on disk (takeover never touches it).
        let catalog_path = crate::codex_config::get_codex_model_catalog_path();
        if let Some(parent) = catalog_path.parent() {
            std::fs::create_dir_all(parent).expect("create codex dir");
        }
        std::fs::write(
            &catalog_path,
            r#"{"models":[{"slug":"deepseek-v4-flash"}]}"#,
        )
        .expect("seed generated catalog file");

        let pointer = catalog_path.to_string_lossy().replace('\\', "/");
        let backup_config = format!(
            "model_provider = \"custom\"\n\
             model = \"deepseek-v4-flash\"\n\
             model_catalog_json = \"{pointer}\"\n\n\
             [model_providers.custom]\n\
             name = \"DeepSeek\"\n\
             base_url = \"https://api.deepseek.example/v1\"\n\
             wire_api = \"responses\"\n"
        );
        let backup_json = serde_json::to_string(&json!({
            "auth": { "OPENAI_API_KEY": "deepseek-key" },
            "config": backup_config,
        }))
        .expect("serialize backup");
        db.save_live_backup("codex", &backup_json)
            .await
            .expect("seed live backup");

        // Turning takeover off restores Live from this backup.
        service
            .restore_live_config_for_app_with_fallback(&AppType::Codex)
            .await
            .expect("restore codex live from backup");

        let restored = std::fs::read_to_string(crate::codex_config::get_codex_config_path())
            .expect("read restored config.toml");
        assert!(
            restored.contains("model_catalog_json"),
            "restore must preserve the model_catalog_json pointer, got:\n{restored}"
        );
        assert!(
            restored.contains(pointer.as_str()),
            "restored pointer must still reference the cc-switch generated catalog file"
        );
    }

    /// Regression: a hot-switch during takeover rebuilds the backup from the DB
    /// provider (`update_live_backup_from_provider`), so the backup carries an
    /// inline `modelCatalog` (DB SSOT) but a `config.toml` text WITHOUT a
    /// `model_catalog_json` pointer. Restoring that backup must project the
    /// inline catalog — (re)generating both the catalog file and the pointer —
    /// or the Codex model mapping vanishes from Live after takeover-off.
    #[tokio::test]
    #[serial]
    async fn codex_restore_from_backup_projects_inline_model_catalog() {
        let _home = TempHome::new();
        crate::settings::reload_settings().expect("reload settings");

        let db = Arc::new(Database::memory().expect("init db"));
        let service = ProxyService::new(db.clone());

        // Catalog projection needs a model template; seed `models_cache.json`
        // with the template slug so we don't depend on the `codex` CLI.
        let codex_dir = crate::codex_config::get_codex_config_dir();
        std::fs::create_dir_all(&codex_dir).expect("create codex dir");
        std::fs::write(
            codex_dir.join("models_cache.json"),
            r#"{"models":[{"slug":"gpt-5.5"}]}"#,
        )
        .expect("seed models_cache template");

        // Provider-rebuilt backup shape: inline modelCatalog, pointer-less config.
        let backup_json = serde_json::to_string(&json!({
            "auth": { "OPENAI_API_KEY": "deepseek-key" },
            "config": "model_provider = \"custom\"\nmodel = \"deepseek-v4-flash\"\n\n[model_providers.custom]\nname = \"DeepSeek\"\nbase_url = \"https://api.deepseek.example/v1\"\nwire_api = \"responses\"\n",
            "modelCatalog": {
                "models": [
                    { "model": "deepseek-v4-flash", "displayName": "DeepSeek V4 Flash", "contextWindow": 1_000_000 }
                ]
            }
        }))
        .expect("serialize backup");
        db.save_live_backup("codex", &backup_json)
            .await
            .expect("seed live backup");
        write_json_file(
            &crate::codex_config::get_codex_auth_path(),
            &json!({ "OPENAI_API_KEY": PROXY_TOKEN_PLACEHOLDER }),
        )
        .expect("seed takeover placeholder auth");

        service
            .restore_live_config_for_app_with_fallback(&AppType::Codex)
            .await
            .expect("restore codex live from backup");

        let restored = std::fs::read_to_string(crate::codex_config::get_codex_config_path())
            .expect("read restored config.toml");
        let catalog_path = crate::codex_config::get_codex_model_catalog_path();
        assert!(
            restored.contains("model_catalog_json"),
            "restore must (re)generate the model_catalog_json pointer from inline catalog, got:\n{restored}"
        );
        assert!(
            catalog_path.exists(),
            "restore must generate the cc-switch catalog file on disk"
        );
        let catalog: Value = serde_json::from_str(
            &std::fs::read_to_string(&catalog_path).expect("read generated catalog"),
        )
        .expect("parse generated catalog");
        let slugs: Vec<&str> = catalog
            .get("models")
            .and_then(|m| m.as_array())
            .expect("catalog models")
            .iter()
            .filter_map(|m| m.get("slug").and_then(|s| s.as_str()))
            .collect();
        assert!(
            slugs.contains(&"deepseek-v4-flash"),
            "generated catalog must contain the inline model, got slugs: {slugs:?}"
        );
    }

    /// Regression: a provider-rebuilt backup can pair an inline `modelCatalog`
    /// with EMPTY `auth.json` (`{}`) — the bearer-token / Mobile-compat shape
    /// where the API key lives in the config's `experimental_bearer_token`. The
    /// empty-auth restore branch deletes `auth.json` and writes config raw; it
    /// must still project the inline catalog (decision is orthogonal to auth), or
    /// the model mapping vanishes on takeover-off for this provider shape.
    #[tokio::test]
    #[serial]
    async fn codex_restore_empty_auth_backup_still_projects_inline_catalog() {
        let _home = TempHome::new();
        crate::settings::reload_settings().expect("reload settings");

        let db = Arc::new(Database::memory().expect("init db"));
        let service = ProxyService::new(db.clone());

        let codex_dir = crate::codex_config::get_codex_config_dir();
        std::fs::create_dir_all(&codex_dir).expect("create codex dir");
        std::fs::write(
            codex_dir.join("models_cache.json"),
            r#"{"models":[{"slug":"gpt-5.5"}]}"#,
        )
        .expect("seed models_cache template");

        // Empty auth.json + key carried in config.toml's experimental_bearer_token,
        // plus the inline modelCatalog (DB SSOT).
        let backup_json = serde_json::to_string(&json!({
            "auth": {},
            "config": "model_provider = \"custom\"\nmodel = \"deepseek-v4-flash\"\n\n[model_providers.custom]\nname = \"DeepSeek\"\nbase_url = \"https://api.deepseek.example/v1\"\nwire_api = \"responses\"\nexperimental_bearer_token = \"sk-deepseek\"\n",
            "modelCatalog": {
                "models": [ { "model": "deepseek-v4-flash", "displayName": "DeepSeek V4 Flash" } ]
            }
        }))
        .expect("serialize backup");
        db.save_live_backup("codex", &backup_json)
            .await
            .expect("seed live backup");

        service
            .restore_live_config_for_app_with_fallback(&AppType::Codex)
            .await
            .expect("restore codex live from backup");

        let restored = std::fs::read_to_string(crate::codex_config::get_codex_config_path())
            .expect("read restored config.toml");
        assert!(
            restored.contains("model_catalog_json"),
            "empty-auth restore must still project the inline catalog pointer, got:\n{restored}"
        );
        assert!(
            crate::codex_config::get_codex_model_catalog_path().exists(),
            "empty-auth restore must generate the cc-switch catalog file"
        );
        assert!(
            !crate::codex_config::get_codex_auth_path().exists(),
            "empty-auth restore must delete auth.json rather than write an empty one"
        );
    }

    /// Regression: when the backup row itself contains the proxy placeholder
    /// (a corrupted state where previous start/stop cycles saved the proxy
    /// config as the "original Live"), restore must NOT write it back to Live.
    /// It should fall through to the SSOT (current provider) path and rebuild
    /// Live from the provider DB instead.
    #[tokio::test]
    #[serial]
    async fn restore_falls_through_to_ssot_when_backup_is_proxy_placeholder() {
        let _home = TempHome::new();
        crate::settings::reload_settings().expect("reload settings");

        let db = Arc::new(Database::memory().expect("init db"));
        let service = ProxyService::new(db.clone());

        // Seed DB with a current provider that has a real API key
        let provider = Provider::with_id(
            "p1".to_string(),
            "P1".to_string(),
            json!({
                "env": {
                    "ANTHROPIC_BASE_URL": "https://api.minimaxi.com/anthropic",
                    "ANTHROPIC_API_KEY": "real-key-from-db"
                }
            }),
            None,
        );
        db.save_provider("claude", &provider)
            .expect("save provider");
        db.set_current_provider("claude", "p1")
            .expect("set current provider");

        // Seed backup with proxy placeholder (the corrupted state)
        let corrupted_backup = serde_json::to_string(&json!({
            "env": {
                "ANTHROPIC_AUTH_TOKEN": PROXY_TOKEN_PLACEHOLDER,
                "ANTHROPIC_BASE_URL": "http://127.0.0.1:15721"
            }
        }))
        .expect("serialize corrupted backup");
        db.save_live_backup("claude", &corrupted_backup)
            .await
            .expect("seed corrupted backup");

        // Seed Live with the same proxy placeholder (matches the corrupted state)
        service
            .write_claude_live(&json!({
                "env": {
                    "ANTHROPIC_AUTH_TOKEN": PROXY_TOKEN_PLACEHOLDER,
                    "ANTHROPIC_BASE_URL": "http://127.0.0.1:15721"
                }
            }))
            .expect("seed taken-over live file");

        // Restore: must NOT use the corrupted backup
        service
            .restore_live_config_for_app_with_fallback(&AppType::Claude)
            .await
            .expect("restore should succeed via SSOT");

        // The backup should still be the corrupted one (we didn't touch it on this path)
        let backup_after = db
            .get_live_backup("claude")
            .await
            .expect("get backup")
            .expect("backup still exists");
        assert_eq!(
            backup_after.original_config, corrupted_backup,
            "restore must NOT overwrite the corrupted backup"
        );

        // Live should now reflect the SSOT (provider DB), NOT the proxy URL
        let restored_live = service.read_claude_live().expect("read live");
        let restored_url = restored_live
            .get("env")
            .and_then(|env| env.get("ANTHROPIC_BASE_URL"))
            .and_then(|v| v.as_str());
        assert_eq!(
            restored_url,
            Some("https://api.minimaxi.com/anthropic"),
            "Live must be rebuilt from SSOT, not from the corrupted backup"
        );
        let restored_key = restored_live
            .get("env")
            .and_then(|env| env.get("ANTHROPIC_API_KEY"))
            .and_then(|v| v.as_str());
        assert_eq!(
            restored_key,
            Some("real-key-from-db"),
            "Live must carry the real API key from the provider DB"
        );
        assert_ne!(
            restored_live
                .get("env")
                .and_then(|env| env.get("ANTHROPIC_AUTH_TOKEN"))
                .and_then(|v| v.as_str()),
            Some(PROXY_TOKEN_PLACEHOLDER),
            "Live must not still carry the proxy placeholder"
        );
    }

    /// Regression for #6277: the restore backup is a snapshot taken when
    /// takeover started. If the user logs into official ChatGPT DURING
    /// takeover, live auth.json holds OAuth tokens the backup never saw;
    /// restoring the backup verbatim on exit/crash-recovery would wipe the
    /// login every restart. Restore must keep the live OAuth login and demote
    /// the backup's API key into config.toml instead.
    #[tokio::test]
    #[serial]
    async fn restore_keeps_codex_oauth_login_when_backup_has_api_key_only() {
        let _home = TempHome::new();
        crate::settings::reload_settings().expect("reload settings");

        let db = Arc::new(Database::memory().expect("init db"));
        let service = ProxyService::new(db.clone());

        // Backup snapshot: third-party API-key shape (pre-login state)
        db.save_live_backup(
            "codex",
            &serde_json::to_string(&json!({
                "auth": { "OPENAI_API_KEY": "sk-third-party" },
                "config": r#"model_provider = "any"
model = "gpt-5"

[model_providers.any]
base_url = "https://third.example/v1"
"#
            }))
            .expect("serialize backup"),
        )
        .await
        .expect("seed live backup");

        // Live: user logged into official ChatGPT during takeover
        crate::codex_config::write_codex_live_atomic(
            &json!({
                "auth_mode": "chatgpt",
                "OPENAI_API_KEY": null,
                "tokens": {
                    "id_token": "idt",
                    "access_token": "at",
                    "refresh_token": "rt",
                    "account_id": "acc"
                },
                "last_refresh": "2026-08-10T00:00:00Z"
            }),
            Some("model_provider = \"any\"\n"),
        )
        .expect("seed live codex files");

        service
            .restore_live_config_for_app_with_fallback(&AppType::Codex)
            .await
            .expect("restore codex");

        let live = service.read_codex_live().expect("read live");
        let auth = live.get("auth").expect("auth present");
        assert_eq!(
            auth.get("tokens")
                .and_then(|t| t.get("refresh_token"))
                .and_then(|v| v.as_str()),
            Some("rt"),
            "official ChatGPT login must survive restore"
        );
        assert!(
            crate::codex_config::codex_auth_has_oauth_login_material(auth),
            "restored auth.json must keep OAuth login material"
        );

        let config_text = live
            .get("config")
            .and_then(|v| v.as_str())
            .expect("config text");
        assert!(
            config_text.contains("https://third.example/v1"),
            "backup config.toml must still be restored"
        );
        assert!(
            config_text.contains("sk-third-party"),
            "backup API key must be demoted into config.toml as experimental_bearer_token"
        );
    }

    /// The normal restore path (no login happened during takeover): live auth
    /// only carries the takeover placeholder, so the backup must be restored
    /// verbatim including its auth.json.
    #[tokio::test]
    #[serial]
    async fn restore_writes_codex_backup_auth_verbatim_when_live_has_no_oauth_login() {
        let _home = TempHome::new();
        crate::settings::reload_settings().expect("reload settings");

        let db = Arc::new(Database::memory().expect("init db"));
        let service = ProxyService::new(db.clone());

        db.save_live_backup(
            "codex",
            &serde_json::to_string(&json!({
                "auth": { "OPENAI_API_KEY": "sk-third-party" },
                "config": "model_provider = \"any\"\n"
            }))
            .expect("serialize backup"),
        )
        .await
        .expect("seed live backup");

        crate::codex_config::write_codex_live_atomic(
            &json!({ "OPENAI_API_KEY": PROXY_TOKEN_PLACEHOLDER }),
            Some("model_provider = \"any\"\n"),
        )
        .expect("seed live codex files");

        service
            .restore_live_config_for_app_with_fallback(&AppType::Codex)
            .await
            .expect("restore codex");

        let live = service.read_codex_live().expect("read live");
        assert_eq!(
            live.get("auth")
                .and_then(|auth| auth.get("OPENAI_API_KEY"))
                .and_then(|v| v.as_str()),
            Some("sk-third-party"),
            "without a live OAuth login the backup auth must be restored verbatim"
        );
    }

    #[tokio::test]
    #[serial]
    async fn restore_preserves_logged_out_official_codex_state() {
        let _home = TempHome::new();
        crate::settings::reload_settings().expect("reload settings");

        let db = Arc::new(Database::memory().expect("init db"));
        let service = ProxyService::new(db.clone());
        let mut official = Provider::with_id(
            crate::database::CODEX_OFFICIAL_PROVIDER_ID.to_string(),
            "OpenAI Official".to_string(),
            json!({ "auth": {}, "config": "model = \"gpt-5.4\"\n" }),
            None,
        );
        official.category = Some("official".to_string());
        db.save_provider("codex", &official)
            .expect("save official provider");
        db.set_current_provider("codex", &official.id)
            .expect("set DB current provider");
        crate::settings::set_current_provider(&AppType::Codex, Some(&official.id))
            .expect("set local current provider");

        db.save_live_backup(
            "codex",
            &serde_json::to_string(&json!({
                "auth": {
                    "auth_mode": "chatgpt",
                    "tokens": { "refresh_token": "stale-rt" }
                },
                "config": "model_provider = \"any\"\n"
            }))
            .expect("serialize backup"),
        )
        .await
        .expect("seed live backup");
        crate::codex_config::write_codex_live_config_atomic(Some("model_provider = \"any\"\n"))
            .expect("seed logged-out live config");

        service
            .restore_live_config_for_app_with_fallback(&AppType::Codex)
            .await
            .expect("restore codex");

        assert!(
            !crate::codex_config::get_codex_auth_path().exists(),
            "restore must not replay stale backup credentials after logout"
        );

        let auth_path = crate::codex_config::get_codex_auth_path();
        std::fs::write(&auth_path, b"{").expect("seed malformed live auth");
        let error = service
            .restore_live_config_for_app_with_fallback(&AppType::Codex)
            .await
            .expect_err("malformed live auth must stop restore");
        assert!(error.contains("读取 Codex auth 失败"));
        assert_eq!(
            std::fs::read(&auth_path).expect("read malformed auth"),
            b"{"
        );
    }

    #[tokio::test]
    #[serial]
    async fn restore_preserves_missing_codex_auth_when_current_provider_is_unknown() {
        let _home = TempHome::new();
        crate::settings::reload_settings().expect("reload settings");

        let db = Arc::new(Database::memory().expect("init db"));
        let service = ProxyService::new(db.clone());
        db.save_live_backup(
            "codex",
            &serde_json::to_string(&json!({
                "auth": {
                    "auth_mode": "chatgpt",
                    "tokens": { "refresh_token": "stale-rt" }
                },
                "config": "model_provider = \"any\"\n"
            }))
            .expect("serialize backup"),
        )
        .await
        .expect("seed live backup");
        crate::codex_config::write_codex_live_config_atomic(Some("model = \"gpt-5.4\"\n"))
            .expect("seed config without auth");

        service
            .restore_live_config_for_app_with_fallback(&AppType::Codex)
            .await
            .expect("restore codex");

        assert!(
            !crate::codex_config::get_codex_auth_path().exists(),
            "an unclassified backup must not replay credentials over missing live auth"
        );
    }

    #[test]
    #[serial]
    fn guarded_codex_restore_rejects_a_changed_auth_file() {
        let _home = TempHome::new();
        crate::settings::reload_settings().expect("reload settings");

        let db = Arc::new(Database::memory().expect("init db"));
        let service = ProxyService::new(db);
        let auth_path = crate::codex_config::get_codex_auth_path();
        write_json_file(
            &auth_path,
            &json!({ "OPENAI_API_KEY": PROXY_TOKEN_PLACEHOLDER }),
        )
        .expect("seed observed auth");
        let observed = CodexAuthFileSnapshot::capture().expect("capture auth");
        write_json_file(
            &auth_path,
            &json!({
                "auth_mode": "chatgpt",
                "tokens": { "refresh_token": "new-rt" }
            }),
        )
        .expect("simulate concurrent login");

        let error = service
            .write_codex_live_verbatim_with_auth_guard(
                &json!({
                    "auth": { "OPENAI_API_KEY": "stale-key" },
                    "config": "model_provider = \"any\"\n"
                }),
                Some(&observed),
            )
            .expect_err("changed auth must cancel restore");

        assert!(error.contains("发生变化"));
        let current: Value = read_json_file(&auth_path).expect("read current auth");
        assert_eq!(
            current
                .pointer("/tokens/refresh_token")
                .and_then(Value::as_str),
            Some("new-rt")
        );
    }

    #[tokio::test]
    #[serial]
    async fn restore_empty_auth_without_config_keeps_auth_file_absent() {
        let _home = TempHome::new();
        crate::settings::reload_settings().expect("reload settings");

        let db = Arc::new(Database::memory().expect("init db"));
        let service = ProxyService::new(db.clone());
        let provider = Provider::with_id(
            "third-party".to_string(),
            "Third Party".to_string(),
            json!({
                "auth": { "OPENAI_API_KEY": "sk-third-party" },
                "config": "model_provider = \"third-party\"\n"
            }),
            None,
        );
        db.save_provider("codex", &provider)
            .expect("save current provider");
        db.set_current_provider("codex", &provider.id)
            .expect("set current provider");
        db.save_live_backup(
            "codex",
            &serde_json::to_string(&json!({
                "auth": {},
                "config": null
            }))
            .expect("serialize backup"),
        )
        .await
        .expect("seed live backup");

        service
            .restore_live_config_for_app_with_fallback(&AppType::Codex)
            .await
            .expect("restore empty auth backup");

        assert!(
            !crate::codex_config::get_codex_auth_path().exists(),
            "an empty backup must preserve the missing-file logout state"
        );
    }

    #[test]
    #[serial]
    fn changed_auth_after_catalog_prepare_rolls_catalog_back() {
        let _home = TempHome::new();
        crate::settings::reload_settings().expect("reload settings");
        seed_codex_model_template();

        let catalog_path = crate::codex_config::get_codex_model_catalog_path();
        write_json_file(&catalog_path, &json!({ "models": ["old"] })).expect("seed catalog");
        let auth_snapshot = CodexAuthFileSnapshot::capture().expect("capture missing auth");

        let auth_path = crate::codex_config::get_codex_auth_path();
        write_json_file(
            &auth_path,
            &json!({
                "auth_mode": "chatgpt",
                "tokens": { "refresh_token": "new-rt" }
            }),
        )
        .expect("simulate concurrent login");

        let db = Arc::new(Database::memory().expect("init db"));
        let service = ProxyService::new(db);
        let error = service
            .write_codex_live_verbatim_with_auth_guard(
                &json!({
                    "auth": { "OPENAI_API_KEY": "stale-key" },
                    "config": "model = \"model-a\"\n",
                    "modelCatalog": { "models": [{ "model": "model-a" }] }
                }),
                Some(&auth_snapshot),
            )
            .expect_err("changed auth must cancel the prepared restore");

        assert!(error.contains("发生变化"));
        let catalog: Value = read_json_file(&catalog_path).expect("read rolled-back catalog");
        assert_eq!(catalog, json!({ "models": ["old"] }));
        let auth: Value = read_json_file(&auth_path).expect("read concurrent auth");
        assert_eq!(
            auth.pointer("/tokens/refresh_token")
                .and_then(Value::as_str),
            Some("new-rt")
        );
    }

    #[test]
    #[serial]
    fn guarded_restore_delete_preserves_login_created_after_auth_claim() {
        let _home = TempHome::new();
        crate::settings::reload_settings().expect("reload settings");

        let auth_path = crate::codex_config::get_codex_auth_path();
        write_json_file(
            &auth_path,
            &json!({ "OPENAI_API_KEY": PROXY_TOKEN_PLACEHOLDER }),
        )
        .expect("seed takeover auth");
        let auth_snapshot = CodexAuthFileSnapshot::capture().expect("capture takeover auth");
        let mut transaction =
            CodexAuthFileTransaction::begin(&auth_snapshot).expect("claim takeover auth");

        write_json_file(
            &auth_path,
            &json!({
                "auth_mode": "chatgpt",
                "tokens": { "refresh_token": "new-rt" }
            }),
        )
        .expect("simulate login after claim");
        transaction.install(None).expect("stage auth deletion");
        transaction.commit().expect("commit auth deletion");

        let current: Value = read_json_file(&auth_path).expect("read newer auth");
        assert_eq!(
            current
                .pointer("/tokens/refresh_token")
                .and_then(Value::as_str),
            Some("new-rt")
        );
    }

    #[test]
    #[serial]
    fn guarded_restore_write_rejects_login_created_after_auth_claim() {
        let _home = TempHome::new();
        crate::settings::reload_settings().expect("reload settings");

        let auth_path = crate::codex_config::get_codex_auth_path();
        write_json_file(
            &auth_path,
            &json!({ "OPENAI_API_KEY": PROXY_TOKEN_PLACEHOLDER }),
        )
        .expect("seed takeover auth");
        let auth_snapshot = CodexAuthFileSnapshot::capture().expect("capture takeover auth");
        let mut transaction =
            CodexAuthFileTransaction::begin(&auth_snapshot).expect("claim takeover auth");

        write_json_file(
            &auth_path,
            &json!({
                "auth_mode": "chatgpt",
                "tokens": { "refresh_token": "new-rt" }
            }),
        )
        .expect("simulate login after claim");
        transaction
            .install(Some(br#"{"OPENAI_API_KEY":"stale-key"}"#.to_vec()))
            .expect_err("newer login must win the no-clobber install");

        let current: Value = read_json_file(&auth_path).expect("read newer auth");
        assert_eq!(
            current
                .pointer("/tokens/refresh_token")
                .and_then(Value::as_str),
            Some("new-rt")
        );
    }

    #[test]
    #[serial]
    fn guarded_restore_final_config_failure_rolls_back_auth_and_catalog() {
        let _home = TempHome::new();
        crate::settings::reload_settings().expect("reload settings");
        seed_codex_model_template();

        let auth_path = crate::codex_config::get_codex_auth_path();
        let original_auth = json!({ "OPENAI_API_KEY": PROXY_TOKEN_PLACEHOLDER });
        write_json_file(&auth_path, &original_auth).expect("seed takeover auth");
        let auth_snapshot = CodexAuthFileSnapshot::capture().expect("capture takeover auth");

        let catalog_path = crate::codex_config::get_codex_model_catalog_path();
        let original_catalog = json!({ "models": ["old"] });
        write_json_file(&catalog_path, &original_catalog).expect("seed catalog");

        let config_path = crate::codex_config::get_codex_config_path();
        std::fs::create_dir(&config_path).expect("make config target unwritable as a file");

        let db = Arc::new(Database::memory().expect("init db"));
        let service = ProxyService::new(db);
        let error = service
            .write_codex_live_verbatim_with_auth_guard(
                &json!({
                    "auth": { "OPENAI_API_KEY": "restored-key" },
                    "config": "model = \"model-a\"\n",
                    "modelCatalog": { "models": [{ "model": "model-a" }] }
                }),
                Some(&auth_snapshot),
            )
            .expect_err("config write must fail");

        assert!(error.contains("config"));
        let auth: Value = read_json_file(&auth_path).expect("read rolled-back auth");
        assert_eq!(auth, original_auth);
        let catalog: Value = read_json_file(&catalog_path).expect("read rolled-back catalog");
        assert_eq!(catalog, original_catalog);
    }

    /// Live auth.json can advance through Codex login/token refresh or a managed
    /// account switch. That state is newer than the takeover-start snapshot, so
    /// even an official-shape backup must not roll live tokens back. The auth
    /// check must not depend on config.toml parsing.
    #[tokio::test]
    #[serial]
    async fn restore_prefers_live_codex_oauth_tokens_over_backup_snapshot() {
        let _home = TempHome::new();
        crate::settings::reload_settings().expect("reload settings");

        let db = Arc::new(Database::memory().expect("init db"));
        let service = ProxyService::new(db.clone());

        db.save_live_backup(
            "codex",
            &serde_json::to_string(&json!({
                "auth": {
                    "auth_mode": "chatgpt",
                    "OPENAI_API_KEY": null,
                    "tokens": { "refresh_token": "backup-rt" }
                },
                "config": "model_provider = \"any\"\n"
            }))
            .expect("serialize backup"),
        )
        .await
        .expect("seed live backup");

        crate::codex_config::write_codex_live_atomic(
            &json!({
                "auth_mode": "chatgpt",
                "OPENAI_API_KEY": null,
                "tokens": { "refresh_token": "live-rt" }
            }),
            Some("model_provider = \"any\"\n"),
        )
        .expect("seed live codex files");
        crate::config::write_text_file(
            &crate::codex_config::get_codex_config_path(),
            "model_provider = [",
        )
        .expect("corrupt live config after writing valid auth");

        service
            .restore_live_config_for_app_with_fallback(&AppType::Codex)
            .await
            .expect("restore codex");

        let live = service.read_codex_live().expect("read live");
        assert_eq!(
            live.get("auth")
                .and_then(|auth| auth.get("tokens"))
                .and_then(|t| t.get("refresh_token"))
                .and_then(|v| v.as_str()),
            Some("live-rt"),
            "restore must not roll live tokens back to the takeover-start snapshot"
        );
    }

    /// Regression for #6277 with the metadata-residue backup shape: an
    /// `OPENAI_API_KEY` accompanied by `last_refresh` / `tokens.account_id`
    /// is NOT a login and must not be restored over a real live login.
    #[tokio::test]
    #[serial]
    async fn restore_keeps_codex_oauth_login_when_backup_key_carries_metadata_residue() {
        let _home = TempHome::new();
        crate::settings::reload_settings().expect("reload settings");

        let db = Arc::new(Database::memory().expect("init db"));
        let service = ProxyService::new(db.clone());

        db.save_live_backup(
            "codex",
            &serde_json::to_string(&json!({
                "auth": {
                    "OPENAI_API_KEY": "sk-third-party",
                    "last_refresh": "2026-08-01T00:00:00Z",
                    "tokens": { "account_id": "acc" }
                },
                "config": "model_provider = \"any\"\n"
            }))
            .expect("serialize backup"),
        )
        .await
        .expect("seed live backup");

        crate::codex_config::write_codex_live_atomic(
            &json!({
                "auth_mode": "chatgpt",
                "OPENAI_API_KEY": null,
                "tokens": { "refresh_token": "rt" }
            }),
            Some("model_provider = \"any\"\n"),
        )
        .expect("seed live codex files");

        service
            .restore_live_config_for_app_with_fallback(&AppType::Codex)
            .await
            .expect("restore codex");

        let live = service.read_codex_live().expect("read live");
        assert_eq!(
            live.get("auth")
                .and_then(|auth| auth.get("tokens"))
                .and_then(|t| t.get("refresh_token"))
                .and_then(|v| v.as_str()),
            Some("rt"),
            "metadata residue must not shield the backup API key from demotion"
        );
        assert!(
            live.get("config")
                .and_then(|v| v.as_str())
                .is_some_and(|cfg| cfg.contains("sk-third-party")),
            "backup API key must still be demoted into config.toml"
        );
    }

    /// Metadata residue on the LIVE side is not a login either: restore must
    /// still write the backup auth verbatim instead of protecting stale
    /// `last_refresh` / `tokens.account_id` leftovers.
    #[tokio::test]
    #[serial]
    async fn restore_writes_codex_backup_auth_when_live_has_only_metadata_residue() {
        let _home = TempHome::new();
        crate::settings::reload_settings().expect("reload settings");

        let db = Arc::new(Database::memory().expect("init db"));
        let service = ProxyService::new(db.clone());

        db.save_live_backup(
            "codex",
            &serde_json::to_string(&json!({
                "auth": { "OPENAI_API_KEY": "sk-restored" },
                "config": "model_provider = \"any\"\n"
            }))
            .expect("serialize backup"),
        )
        .await
        .expect("seed live backup");

        crate::codex_config::write_codex_live_atomic(
            &json!({
                "OPENAI_API_KEY": "sk-stale",
                "last_refresh": "2026-08-01T00:00:00Z",
                "tokens": { "account_id": "acc" }
            }),
            Some("model_provider = \"any\"\n"),
        )
        .expect("seed live codex files");

        service
            .restore_live_config_for_app_with_fallback(&AppType::Codex)
            .await
            .expect("restore codex");

        let live = service.read_codex_live().expect("read live");
        assert_eq!(
            live.get("auth")
                .and_then(|auth| auth.get("OPENAI_API_KEY"))
                .and_then(|v| v.as_str()),
            Some("sk-restored"),
            "live metadata residue is not a login and must not block the restore"
        );
    }

    /// The simple restore path (`restore_live_config_for_app_inner`, used by
    /// takeover rebuild and takeover-failure rollback) must apply the same
    /// OAuth-login protection as the with_fallback path.
    #[tokio::test]
    #[serial]
    async fn simple_restore_path_keeps_codex_oauth_login() {
        let _home = TempHome::new();
        crate::settings::reload_settings().expect("reload settings");

        let db = Arc::new(Database::memory().expect("init db"));
        let service = ProxyService::new(db.clone());

        db.save_live_backup(
            "codex",
            &serde_json::to_string(&json!({
                "auth": { "OPENAI_API_KEY": "sk-third-party" },
                "config": "model_provider = \"any\"\n"
            }))
            .expect("serialize backup"),
        )
        .await
        .expect("seed live backup");

        crate::codex_config::write_codex_live_atomic(
            &json!({
                "auth_mode": "chatgpt",
                "OPENAI_API_KEY": null,
                "tokens": { "refresh_token": "rt" }
            }),
            Some("model_provider = \"any\"\n"),
        )
        .expect("seed live codex files");

        service
            .restore_live_config_for_app_inner(&AppType::Codex)
            .await
            .expect("restore codex via simple path");

        let live = service.read_codex_live().expect("read live");
        assert_eq!(
            live.get("auth")
                .and_then(|auth| auth.get("tokens"))
                .and_then(|t| t.get("refresh_token"))
                .and_then(|v| v.as_str()),
            Some("rt"),
            "takeover rebuild / rollback restore must not wipe the ChatGPT login"
        );
        assert!(
            live.get("config")
                .and_then(|v| v.as_str())
                .is_some_and(|cfg| cfg.contains("sk-third-party")),
            "backup API key must be demoted into config.toml on the simple path too"
        );
    }

    /// Regression: when Live is already a proxy placeholder (a corrupted state
    /// where previous stop failed to restore), backup must NOT overwrite a
    /// previously-good backup with the proxy config. This prevents the bug
    /// where stop-then-start cycles permanently corrupt the backup.
    #[tokio::test]
    #[serial]
    async fn backup_skips_when_live_is_already_proxy_placeholder() {
        let _home = TempHome::new();
        crate::settings::reload_settings().expect("reload settings");

        let db = Arc::new(Database::memory().expect("init db"));
        let service = ProxyService::new(db.clone());

        // Seed a GOOD backup (the "real" original Live)
        let good_backup = serde_json::to_string(&json!({
            "env": {
                "ANTHROPIC_BASE_URL": "https://api.minimaxi.com/anthropic",
                "ANTHROPIC_AUTH_TOKEN": "real-token"
            }
        }))
        .expect("serialize good backup");
        db.save_live_backup("claude", &good_backup)
            .await
            .expect("seed good backup");

        // Seed Live with proxy placeholder (the corrupted state)
        service
            .write_claude_live(&json!({
                "env": {
                    "ANTHROPIC_AUTH_TOKEN": PROXY_TOKEN_PLACEHOLDER,
                    "ANTHROPIC_BASE_URL": "http://127.0.0.1:15721"
                }
            }))
            .expect("seed taken-over live file");

        // Call backup_live_config_strict: must skip
        service
            .backup_live_config_strict(&AppType::Claude)
            .await
            .expect("backup should succeed (no-op when live is placeholder)");

        // The good backup must still be intact
        let backup_after = db
            .get_live_backup("claude")
            .await
            .expect("get backup")
            .expect("backup still exists");
        assert_eq!(
            backup_after.original_config, good_backup,
            "must not overwrite a good backup with a proxy placeholder"
        );
    }

    /// Regression: when ALL apps have Live=proxy-placeholder (worst-case
    /// corrupted state), the bulk `backup_live_configs` path used by
    /// `start_with_takeover` must skip every save — instead of overwriting
    /// good backups with the proxy config.
    #[tokio::test]
    #[serial]
    async fn bulk_backup_skips_all_when_live_is_proxy_placeholder() {
        let _home = TempHome::new();
        crate::settings::reload_settings().expect("reload settings");

        let db = Arc::new(Database::memory().expect("init db"));
        let service = ProxyService::new(db.clone());

        // Seed good backups for all three apps
        let good_backup = serde_json::to_string(&json!({
            "env": {
                "ANTHROPIC_AUTH_TOKEN": "real-token"
            }
        }))
        .expect("serialize good backup");
        db.save_live_backup("claude", &good_backup)
            .await
            .expect("seed claude backup");

        let codex_good_backup = serde_json::to_string(&json!({
            "auth": { "OPENAI_API_KEY": "real-codex-token" }
        }))
        .expect("serialize codex good backup");
        db.save_live_backup("codex", &codex_good_backup)
            .await
            .expect("seed codex backup");

        let gemini_good_backup = serde_json::to_string(&json!({
            "env": { "GEMINI_API_KEY": "real-gemini-key" }
        }))
        .expect("serialize gemini good backup");
        db.save_live_backup("gemini", &gemini_good_backup)
            .await
            .expect("seed gemini backup");

        // Seed all three Live files with proxy placeholders
        service
            .write_claude_live(&json!({
                "env": {
                    "ANTHROPIC_AUTH_TOKEN": PROXY_TOKEN_PLACEHOLDER,
                    "ANTHROPIC_BASE_URL": "http://127.0.0.1:15721"
                }
            }))
            .expect("seed claude live");
        let codex_dir = crate::codex_config::get_codex_config_dir();
        std::fs::create_dir_all(&codex_dir).expect("create codex dir");
        std::fs::write(
            crate::codex_config::get_codex_config_path(),
            r#"model_provider = "custom"

[model_providers.custom]
name = "Custom"
base_url = "http://127.0.0.1:15721/v1"
wire_api = "chat"
experimental_bearer_token = "PROXY_MANAGED"
"#,
        )
        .expect("seed codex config.toml");
        std::fs::write(
            crate::codex_config::get_codex_auth_path(),
            r#"{"OPENAI_API_KEY":"PROXY_MANAGED"}"#,
        )
        .expect("seed codex auth.json");
        let gemini_env_path = crate::gemini_config::get_gemini_env_path();
        if let Some(parent) = gemini_env_path.parent() {
            std::fs::create_dir_all(parent).expect("create gemini dir");
        }
        std::fs::write(&gemini_env_path, "GEMINI_API_KEY=PROXY_MANAGED\n")
            .expect("seed gemini env");

        // Call bulk backup: must skip all three apps
        service
            .backup_live_configs()
            .await
            .expect("bulk backup should succeed (no-op when all live are placeholders)");

        // All three good backups must still be intact
        for (app_type, original) in [
            ("claude", good_backup.as_str()),
            ("codex", codex_good_backup.as_str()),
            ("gemini", gemini_good_backup.as_str()),
        ] {
            let backup_after = db
                .get_live_backup(app_type)
                .await
                .expect("get backup")
                .expect("backup still exists");
            assert_eq!(
                backup_after.original_config, original,
                "must not overwrite good backup for {app_type} with proxy placeholder"
            );
        }
    }

    fn grok_provider_config(base_url: &str, api_key: &str) -> Value {
        json!({
            "config": format!(
                "[models]\ndefault = \"grok-4.5\"\n\n[model.\"grok-4.5\"]\nmodel = \"grok-4.5\"\nbase_url = \"{base_url}\"\nname = \"Grok\"\napi_key = \"{api_key}\"\napi_backend = \"responses\"\ncontext_window = 500000\n"
            )
        })
    }

    #[tokio::test]
    #[serial]
    async fn hot_switch_grokbuild_updates_backup_and_current_provider() {
        let _home = TempHome::new();
        crate::settings::reload_settings().expect("reload settings");

        let db = Arc::new(Database::memory().expect("init db"));
        let service = ProxyService::new(db.clone());
        let provider_a = Provider::with_id(
            "grok-a".to_string(),
            "Grok A".to_string(),
            grok_provider_config("https://a.example.com/v1", "a-key"),
            None,
        );
        let provider_b = Provider::with_id(
            "grok-b".to_string(),
            "Grok B".to_string(),
            grok_provider_config("https://b.example.com/v1", "b-key"),
            None,
        );
        db.save_provider("grokbuild", &provider_a)
            .expect("save provider a");
        db.save_provider("grokbuild", &provider_b)
            .expect("save provider b");
        db.set_current_provider("grokbuild", "grok-a")
            .expect("set db current");
        crate::settings::set_current_provider(&AppType::GrokBuild, Some("grok-a"))
            .expect("set local current");
        let mut original_settings = provider_a.settings_config.clone();
        original_settings["config"] = json!(format!(
            "{}\n[mcp_servers.demo]\ncommand = \"demo\"\n",
            original_settings["config"]
                .as_str()
                .expect("provider config")
        ));
        db.save_live_backup(
            "grokbuild",
            &serde_json::to_string(&original_settings).expect("serialize backup"),
        )
        .await
        .expect("seed backup");

        service
            .hot_switch_provider("grokbuild", "grok-b")
            .await
            .expect("hot switch Grok Build");

        assert_eq!(
            crate::settings::get_effective_current_provider(&db, &AppType::GrokBuild)
                .expect("read current")
                .as_deref(),
            Some("grok-b")
        );
        let backup = db
            .get_live_backup("grokbuild")
            .await
            .expect("read backup")
            .expect("backup exists");
        let backup: Value = serde_json::from_str(&backup.original_config).expect("parse backup");
        assert!(backup["config"]
            .as_str()
            .is_some_and(|config| config.contains("https://b.example.com/v1")));
        assert!(backup["config"]
            .as_str()
            .is_some_and(|config| config.contains("[mcp_servers.demo]")));
    }

    #[tokio::test]
    #[serial]
    async fn failed_hot_switch_grokbuild_keeps_previous_current_and_backup() {
        let _home = TempHome::new();
        crate::settings::reload_settings().expect("reload settings");

        let db = Arc::new(Database::memory().expect("init db"));
        let service = ProxyService::new(db.clone());
        let provider_a = Provider::with_id(
            "grok-a".to_string(),
            "Grok A".to_string(),
            grok_provider_config("https://a.example.com/v1", "a-key"),
            None,
        );
        let provider_b = Provider::with_id(
            "grok-b".to_string(),
            "Broken Grok".to_string(),
            json!({ "config": "not valid toml = [" }),
            None,
        );
        db.save_provider("grokbuild", &provider_a)
            .expect("save provider a");
        db.save_provider("grokbuild", &provider_b)
            .expect("save provider b");
        db.set_current_provider("grokbuild", "grok-a")
            .expect("set db current");
        crate::settings::set_current_provider(&AppType::GrokBuild, Some("grok-a"))
            .expect("set local current");

        let original_backup =
            serde_json::to_string(&provider_a.settings_config).expect("serialize backup");
        db.save_live_backup("grokbuild", &original_backup)
            .await
            .expect("seed backup");
        let takeover = crate::grok_config::apply_proxy_takeover(
            provider_a.settings_config["config"]
                .as_str()
                .expect("provider config"),
            "http://127.0.0.1:15721/grokbuild/v1",
            PROXY_TOKEN_PLACEHOLDER,
        )
        .expect("build takeover config");
        service
            .write_grok_live(&json!({ "config": takeover }))
            .expect("seed taken-over live");

        service
            .hot_switch_provider("grokbuild", "grok-b")
            .await
            .expect_err("invalid Grok config must fail");

        assert_eq!(
            crate::settings::get_effective_current_provider(&db, &AppType::GrokBuild)
                .expect("read current")
                .as_deref(),
            Some("grok-a")
        );
        assert_eq!(
            crate::settings::get_current_provider(&AppType::GrokBuild).as_deref(),
            Some("grok-a")
        );
        let backup = db
            .get_live_backup("grokbuild")
            .await
            .expect("read backup")
            .expect("backup exists");
        assert_eq!(backup.original_config, original_backup);
    }
    #[tokio::test]
    async fn workbuddy_restore_attempts_official_settings_even_when_native_models_are_corrupt() {
        let db = Arc::new(Database::memory().expect("db"));
        let mut config = db.get_proxy_config().await.expect("config");
        config.listen_port = 0;
        db.update_proxy_config(config).await.expect("port");
        let service = ProxyService::new(db.clone());
        let dir = tempfile::tempdir().expect("dir");
        let original = r#"{"env":{"CODEBUDDY_BASE_URL":"https://official.example/v2"}}"#;
        std::fs::write(dir.path().join("settings.json"), original).expect("settings");
        service
            .set_workbuddy_takeover_at(dir.path(), true)
            .await
            .expect("enable");
        std::fs::write(dir.path().join("models.json"), "invalid JSON").expect("external edit");
        service
            .restore_workbuddy_live_inner()
            .await
            .expect_err("retain recovery backup");
        assert_eq!(
            std::fs::read_to_string(dir.path().join("settings.json")).expect("settings"),
            original
        );
        assert!(db
            .get_live_backup("workbuddy")
            .await
            .expect("backup")
            .is_some());
        std::fs::remove_file(dir.path().join("models.json")).expect("repair models");
        service
            .set_workbuddy_takeover_at(dir.path(), false)
            .await
            .expect("recover and stop");
    }

    #[tokio::test]
    async fn workbuddy_custom_models_are_protected_and_restored_without_touching_unmanaged_models()
    {
        let db = Arc::new(Database::memory().expect("db"));
        let mut config = db.get_proxy_config().await.expect("config");
        config.listen_port = 0;
        db.update_proxy_config(config).await.expect("port");
        let service = ProxyService::new(db.clone());
        let dir = tempfile::tempdir().expect("dir");
        std::fs::write(
            dir.path().join("settings.json"),
            r#"{"env":{"CODEBUDDY_BASE_URL":"https://official.example/v2"}}"#,
        )
        .expect("settings");
        let model = json!({"id":"third-party","name":"Third party","apiKey":"synthetic-test-key","url":"https://api.example/v1/chat/completions","supportsImages":true,"extra":{"keep":true}});
        let provider = Provider::with_id("api-provider".into(), "API".into(), model.clone(), None);
        db.save_provider("workbuddy", &provider).expect("provider");
        let unmanaged = json!({"id":"unmanaged","url":"https://other.example/chat/completions"});
        std::fs::write(dir.path().join("models.json"), serde_json::to_vec(&json!({"models":[model,unmanaged],"availableModels":["third-party","unmanaged"],"extra":42})).expect("JSON")).expect("models");
        service
            .set_workbuddy_takeover_at(dir.path(), true)
            .await
            .expect("enable");
        let read = || -> Value {
            serde_json::from_slice(&std::fs::read(dir.path().join("models.json")).expect("read"))
                .expect("JSON")
        };
        let projected = read();
        assert!(projected["models"][0]["url"]
            .as_str()
            .expect("url")
            .contains("/workbuddy/providers/api-provider/chat/completions"));
        assert_eq!(projected["models"][0]["apiKey"], "synthetic-test-key");
        assert_eq!(projected["models"][0]["extra"], json!({"keep":true}));
        assert_eq!(projected["models"][1], unmanaged);
        // A client edit while running must survive recovery.
        let mut edited = projected;
        edited["models"][0]["supportsImages"] = json!(false);
        std::fs::write(
            dir.path().join("models.json"),
            serde_json::to_vec(&edited).expect("JSON"),
        )
        .expect("edit");
        service
            .set_workbuddy_takeover_at(dir.path(), false)
            .await
            .expect("disable");
        let restored = read();
        assert_eq!(restored["models"][0]["url"], model["url"]);
        assert_eq!(restored["models"][0]["supportsImages"], false);
        assert_eq!(restored["models"][1], unmanaged);
        assert_eq!(restored["extra"], 42);
        assert_eq!(
            restored["availableModels"],
            json!(["third-party", "unmanaged"])
        );
    }
    #[tokio::test]
    async fn workbuddy_takeover_restores_configuration_and_counts_as_active() {
        let db = Arc::new(Database::memory().expect("db"));
        let mut config = db.get_proxy_config().await.expect("config");
        config.listen_port = 0;
        db.update_proxy_config(config.clone())
            .await
            .expect("ephemeral port");
        let service = ProxyService::new(db.clone());
        let dir = tempfile::tempdir().expect("dir");
        std::fs::create_dir(dir.path().join("cache")).expect("cache");
        std::fs::write(
            dir.path()
                .join("cache/acc-product-config-v3-200-fixture.json"),
            r#"{"endpoint":"https://www.workbuddy.cn"}"#,
        )
        .expect("product");
        std::fs::write(dir.path().join("settings.json"), "{}").expect("settings");
        service
            .set_workbuddy_takeover_at(dir.path(), true)
            .await
            .expect("enable");
        assert!(
            service
                .get_takeover_status()
                .await
                .expect("status")
                .workbuddy
        );
        assert!(db.is_live_takeover_active().await.expect("active"));
        assert!(db.is_live_takeover_active_sync());
        assert!(service.is_running().await);
        service
            .set_workbuddy_takeover_at(dir.path(), true)
            .await
            .expect("repeat enable");
        // A clean exit restores the file but retains the user's enabled preference.
        service.stop().await.expect("exit stop");
        service
            .restore_workbuddy_live_inner()
            .await
            .expect("exit restore");
        // A released ephemeral port can be assigned to another parallel test.
        db.update_proxy_config(config.clone())
            .await
            .expect("fresh ephemeral restart port");
        assert!(db
            .get_bool_flag(super::super::workbuddy_proxy::ENABLED_KEY)
            .expect("preference"));
        assert_eq!(
            std::fs::read_to_string(dir.path().join("settings.json")).expect("restored on exit"),
            "{}"
        );
        service.start().await.expect("proxy serving another client");
        assert!(
            !service
                .get_takeover_status()
                .await
                .expect("restored status")
                .workbuddy,
            "a saved preference must not claim a restored client is protected"
        );
        service
            .set_workbuddy_takeover_at(dir.path(), true)
            .await
            .expect("restore on startup");
        // A crash leaves the durable backup and injected endpoint; re-enabling recovers both.
        service.stop().await.expect("simulate crash");
        // A released ephemeral port can be assigned to another parallel test.
        db.update_proxy_config(config.clone())
            .await
            .expect("fresh ephemeral restart port");
        service
            .set_workbuddy_takeover_at(dir.path(), true)
            .await
            .expect("recover after crash");
        service
            .set_workbuddy_takeover_at(dir.path(), false)
            .await
            .expect("disable");
        assert_eq!(
            std::fs::read_to_string(dir.path().join("settings.json")).expect("restored"),
            "{}"
        );
        assert!(!db.is_live_takeover_active().await.expect("inactive"));
        assert!(!service.is_running().await);
        assert!(db
            .get_live_backup("workbuddy")
            .await
            .expect("backup")
            .is_none());
        // Reproduce another test claiming the released port before this restart.
        let released_port = db
            .get_global_proxy_config()
            .await
            .expect("released config")
            .listen_port;
        let _competing_listener = match std::net::TcpListener::bind(("127.0.0.1", released_port)) {
            Ok(listener) => Some(listener),
            // A parallel test may already have created the intended contention.
            Err(error) if error.kind() == std::io::ErrorKind::AddrInUse => None,
            Err(error) => panic!("claim released port: {error}"),
        };
        db.update_proxy_config(config.clone())
            .await
            .expect("fresh ephemeral re-enable port");
        service
            .set_workbuddy_takeover_at(dir.path(), true)
            .await
            .expect("enable with another client");
        let mut codex = db
            .get_proxy_config_for_app("codex")
            .await
            .expect("codex config");
        codex.enabled = true;
        db.update_proxy_config_for_app(codex.clone())
            .await
            .expect("other client active");
        service
            .set_workbuddy_takeover_at(dir.path(), false)
            .await
            .expect("disable only WorkBuddy");
        assert!(
            service.is_running().await,
            "another client still needs the gateway"
        );
        codex.enabled = false;
        db.update_proxy_config_for_app(codex)
            .await
            .expect("clear fake client");
        service.stop().await.expect("stop test server");
    }

    #[tokio::test]
    #[serial]
    async fn backfill_routing_upstream_discovers_responses_and_skips_when_cached(
    ) -> Result<(), Box<dyn std::error::Error>> {
        use super::super::{
            codex_provider::ModelMode,
            routing_upstreams::{resolve_provider, variants, RoutingUpstream, UpstreamSource},
        };
        use axum::{http::StatusCode, response::IntoResponse, routing::post, Router};
        use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

        let _home = TempHome::new();
        crate::settings::reload_settings()?;
        let db = Arc::new(Database::memory()?);

        let transient = Arc::new(AtomicBool::new(true));
        let hits = Arc::new(AtomicUsize::new(0));
        let transient_flag = transient.clone();
        let hit_counter = hits.clone();
        let mock = Router::new().fallback(post(move |req: axum::extract::Request| {
            let transient_flag = transient_flag.clone();
            let hit_counter = hit_counter.clone();
            async move {
                hit_counter.fetch_add(1, Ordering::SeqCst);
                let path = req.uri().path().to_owned();
                let _ = axum::body::to_bytes(req.into_body(), 4096).await;
                if transient_flag.load(Ordering::SeqCst) {
                    return (StatusCode::SERVICE_UNAVAILABLE, "transient").into_response();
                }
                if path.ends_with("/responses") {
                    axum::Json(json!({
                        "status": "completed",
                        "output": [{"content": [{"type": "output_text", "text": "ok"}]}]
                    }))
                    .into_response()
                } else {
                    (StatusCode::NOT_FOUND, "unsupported").into_response()
                }
            }
        }));
        let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0)).await?;
        let address = listener.local_addr()?;
        let server = tokio::spawn(async move {
            let _ = axum::serve(listener, mock).await;
        });

        let saved = db.save_routing_upstream(RoutingUpstream {
            schema_version: 1,
            id: "legacy-sol".into(),
            name: "Legacy Relay".into(),
            notes: None,
            icon: None,
            revision: 0,
            source: UpstreamSource::Api {
                base_url: format!("http://{address}/v1"),
                api_key: Some("synthetic-key".into()),
                api_format: "openai_chat".into(),
                models: vec![json!({"model": "gpt-6.2-sol"})],
                catalog: vec![],
                mode: ModelMode::Picked,
                groups_only: false,
                auth_type: None,
            },
            has_api_key: false,
            enabled: true,
            preset_id: None,
            region: None,
            codex_settings: None,
            transport: None,
        })?;

        let service = ProxyService::new(db.clone());
        let client = reqwest::Client::builder().no_proxy().build()?;

        // Transient 503 must not cache a negative probe fingerprint.
        assert_eq!(
            service
                .backfill_routing_upstream_endpoints_with_client(&client)
                .await,
            0
        );
        assert!(db.list_upstream_protocol_probes()?.is_empty());

        // Recovery allows decisive probing and persists openai_responses alongside openai_chat.
        transient.store(false, Ordering::SeqCst);
        let hits_before_success = hits.load(Ordering::SeqCst);
        assert_eq!(
            service
                .backfill_routing_upstream_endpoints_with_client(&client)
                .await,
            1
        );
        assert!(hits.load(Ordering::SeqCst) > hits_before_success);
        service.catalog_sync.drain().await;

        let updated = db
            .list_routing_upstreams()?
            .into_iter()
            .find(|r| r.id == saved.id)
            .ok_or("missing updated upstream")?;
        assert_eq!(updated.revision, saved.revision + 1);
        let endpoints = &updated
            .transport
            .as_ref()
            .ok_or("missing transport")?
            .endpoints;
        assert_eq!(
            endpoints.get("openai_chat").map(String::as_str),
            Some(format!("http://{address}/v1").as_str())
        );
        assert_eq!(
            endpoints.get("openai_responses").map(String::as_str),
            Some(format!("http://{address}/v1").as_str())
        );
        assert!(!endpoints.contains_key("anthropic"));
        assert!(!endpoints.contains_key("gemini_native"));

        let resolved = resolve_provider(
            &db.private_routing_upstreams()?
                .into_iter()
                .find(|r| r.id == saved.id)
                .ok_or("missing private upstream")?,
        )?;
        let formats: Vec<_> = variants(&resolved)
            .into_iter()
            .filter_map(|v| v.meta.and_then(|m| m.api_format))
            .collect();
        assert!(formats.contains(&"openai_chat".to_owned()));
        assert!(formats.contains(&"openai_responses".to_owned()));

        // Subsequent backfill runs must not make any HTTP requests once fingerprinted.
        let hits_after_success = hits.load(Ordering::SeqCst);
        assert_eq!(
            service
                .backfill_routing_upstream_endpoints_with_client(&client)
                .await,
            0
        );
        assert_eq!(hits.load(Ordering::SeqCst), hits_after_success);

        server.abort();
        Ok(())
    }

    #[tokio::test]
    async fn startup_restore_barrier_waits_for_guard_and_respects_timeout(
    ) -> Result<(), Box<dyn std::error::Error>> {
        let dir = tempfile::tempdir()?;
        let service = ProxyService::new_with_codex_oauth_manager(
            Arc::new(Database::memory()?),
            Arc::new(CodexOAuthManager::new(dir.path().join("oauth"))),
        );
        // Ready by default so callers without startup restoration do not wait.
        tokio::time::timeout(
            std::time::Duration::from_millis(50),
            service.wait_for_startup_restore(std::time::Duration::from_secs(5)),
        )
        .await?;

        let guard = service.begin_startup_restore();
        let waiter_service = service.clone();
        let blocked = tokio::spawn(async move {
            waiter_service
                .wait_for_startup_restore(std::time::Duration::from_secs(5))
                .await;
        });
        tokio::time::sleep(std::time::Duration::from_millis(40)).await;
        assert!(!blocked.is_finished());

        // Dropping the guard releases waiting callers promptly.
        drop(guard);
        tokio::time::timeout(std::time::Duration::from_millis(200), blocked).await??;
        Ok(())
    }

    #[tokio::test]
    async fn stop_before_exit_stops_codex_worker() -> Result<(), Box<dyn std::error::Error>> {
        let dir = tempfile::tempdir()?;
        let mut service = ProxyService::new_with_codex_oauth_manager(
            Arc::new(Database::memory()?),
            Arc::new(CodexOAuthManager::new(dir.path().join("oauth"))),
        );
        let config = dir.path().join("config.toml");
        std::fs::write(&config, "model='synthetic'\n")?;
        service.intent_client = Arc::new(super::super::intent_routing::client::Manager::new(
            config.clone(),
            dir.path().join("receipt.json"),
            service.intent_runtime.clone(),
        ));
        service.start_codex_app_server_worker();
        service
            .wait_codex_app_server_first_sample(std::time::Duration::from_secs(2))
            .await;
        #[cfg(any(target_os = "macos", windows))]
        assert!(service
            .codex_app_server_worker
            .lock()
            .expect("worker lock")
            .is_some());

        let _ = service.stop_before_exit().await;
        #[cfg(any(target_os = "macos", windows))]
        assert!(service
            .codex_app_server_worker
            .lock()
            .expect("worker lock")
            .is_none());
        // Calling again is a safe no-op.
        service.stop_codex_app_server_worker().await;
        Ok(())
    }
}

//! TRAE's vendor component API owns account authentication and model storage.
//! Only explicit message text reaches VaryAI; the helper never exports login credentials.
pub(crate) mod connection_log;
#[cfg(any(windows, test))]
mod directory_security;
mod freshness;
pub mod selection;
pub mod shared;
pub mod tool_risk;

use crate::{error::AppError, provider::Provider};
use serde_json::{json, Value};
#[cfg(unix)]
use std::io::{BufRead, BufReader, Write};
use std::{path::PathBuf, sync::Mutex, time::Duration};
pub const ENABLED_KEY: &str = "trae_audit_enabled";
pub const CONSENT_KEY: &str = "trae_local_connection_consent";
const HELPER_REVISION: u64 = 35;
#[cfg(any(unix, target_os = "windows"))]
const CONTROL_RESPONSE_LIMIT: usize = 2 * 1024 * 1024;
static AUDIT_TOKEN: Mutex<Option<String>> = Mutex::new(None);
static CHINA_HELPER_START: Mutex<()> = Mutex::new(());
static INTERNATIONAL_HELPER_START: Mutex<()> = Mutex::new(());
fn command_timeout(command: &Value) -> Duration {
    if matches!(
        command["op"].as_str(),
        Some(
            "apply"
                | "replace"
                | "remove"
                | "list_foreign"
                | "remove_foreign"
                | "select"
                | "matches"
        )
    ) {
        Duration::from_secs(330)
    } else {
        Duration::from_secs(20)
    }
}
fn unavailable() -> AppError {
    AppError::localized(
        "agents.trae_bridge",
        "TRAE 尚未连接，请自行打开 TRAE CN；首次配置后请完全退出并重新打开一次",
        "TRAE is not connected. Open TRAE CN yourself; restart it once after initial setup",
    )
}
fn directory() -> Result<PathBuf, AppError> {
    Ok(crate::config::get_device_config_dir().join("trae-bridge"))
}
fn socket_failure(path: &std::path::Path, stage: &'static str, error: &std::io::Error) -> AppError {
    if let Some(edition) = path
        .parent()
        .and_then(connection_log::edition_for_directory)
    {
        connection_log::record(
            edition,
            stage,
            connection_log::Outcome::Failed,
            error.raw_os_error(),
        );
    }
    unavailable()
}
#[cfg(unix)]
fn request_socket(path: &std::path::Path, command: &Value) -> Result<Value, AppError> {
    use std::os::unix::{fs::PermissionsExt, net::UnixStream};
    let metadata = std::fs::symlink_metadata(path).map_err(|_| unavailable())?;
    if metadata.permissions().mode() & 0o077 != 0 {
        return Err(unavailable());
    }
    let mut stream = UnixStream::connect(path)
        .map_err(|error| socket_failure(path, "socket_connect", &error))?;
    stream
        .set_read_timeout(Some(command_timeout(command)))
        .map_err(|_| unavailable())?;
    stream
        .set_write_timeout(Some(Duration::from_secs(5)))
        .map_err(|_| unavailable())?;
    serde_json::to_writer(&mut stream, command).map_err(|_| unavailable())?;
    stream.write_all(b"\n").map_err(|_| unavailable())?;
    let mut bytes = Vec::new();
    use std::io::Read;
    let mut reader = BufReader::new(stream);
    if command["op"] == "history_messages" {
        reader.read_until(b'\n', &mut bytes)
    } else {
        reader
            .take(CONTROL_RESPONSE_LIMIT as u64)
            .read_until(b'\n', &mut bytes)
    }
    .map_err(|_| unavailable())?;
    let value: Value = serde_json::from_slice(&bytes).map_err(|_| unavailable())?;
    socket_response(command, value)
}
fn socket_response(command: &Value, value: Value) -> Result<Value, AppError> {
    if value.get("error").is_some() {
        if matches!(
            command["op"].as_str(),
            Some("apply" | "replace" | "remove" | "list_foreign" | "remove_foreign")
        ) {
            let (stage, code) = connection_log::native_rejection(&value["error"]);
            log::warn!("[TraeBridge] native operation rejected stage={stage} code={code:?}");
            if value["error"] == "sign_in_required" {
                return Err(AppError::localized(
                    "agents.trae_sign_in_required",
                    "TRAE 尚未登录账号，请先登录 TRAE 再重新接入",
                    "TRAE is not signed in. Sign in to TRAE, then reconnect",
                ));
            }
            if value["error"] == "foreign_model_conflict" {
                return Err(AppError::localized(
                    "agents.trae_foreign_model_conflict",
                    "检测到同名模型已从其他设备同步到当前 TRAE 账号，为避免互相覆盖凭证，VaryAI 未修改该条目。请先在下方手动清理非本机条目，或核对多端配置后重试",
                    "A matching model appears to be synced from another device to this TRAE account. VaryAI left it untouched to avoid overwriting credentials. Review and manually remove unowned entries below before retrying",
                ));
            }
            if value["error"] == "model_recovery_unavailable" {
                return Err(AppError::localized(
                    "agents.trae_recovery_unavailable",
                    "TRAE 未提供旧模型的恢复凭证，已保留原配置。请先在 TRAE CN 中备份并清理旧的 VaryAI 模型，再重新切换",
                    "TRAE did not provide recovery credentials for the old models. The original configuration was preserved. Back up and remove the old VaryAI models in TRAE CN, then switch again",
                ));
            }
            let detail = value["error"].as_str().and_then(|message| {
                let (operation, code) = message.split_once(':')?;
                let (zh, en) = match operation {
                    "model_add_failed" => ("新增模型", "adding a model"),
                    "model_update_failed" => ("更新模型", "updating a model"),
                    "model_remove_failed" => ("清理旧模型", "removing an old model"),
                    "model_restore_failed" => ("恢复旧模型", "restoring old models"),
                    _ => return None,
                };
                let code = code.parse::<i64>().ok()?;
                Some((
                    format!("（{zh}，错误码 {code}）"),
                    format!(" ({en}, code {code})"),
                ))
            });
            let (zh_detail, en_detail) = detail.unwrap_or_default();
            return Err(AppError::localized(
                "agents.trae_model_configuration",
                format!("TRAE 模型配置失败{zh_detail}，请在 TRAE CN 中检查自定义模型设置后重试"),
                format!("TRAE model configuration failed{en_detail}. Check custom model settings in TRAE CN and retry"),
            ));
        }
        return Err(unavailable());
    }
    value.get("result").cloned().ok_or_else(unavailable)
}
#[cfg(not(any(unix, target_os = "windows")))]
fn request_socket(_: &std::path::Path, _: &Value) -> Result<Value, AppError> {
    Err(unavailable())
}
#[cfg(target_os = "windows")]
fn request_socket(path: &std::path::Path, command: &Value) -> Result<Value, AppError> {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let metadata = std::fs::symlink_metadata(path).map_err(|_| unavailable())?;
    if !metadata.is_file() || metadata.file_type().is_symlink() || metadata.len() > 8192 {
        return Err(unavailable());
    }
    let marker: Value = serde_json::from_slice(&std::fs::read(path).map_err(|_| unavailable())?)
        .map_err(|_| unavailable())?;
    let pipe = marker["pipe"].as_str().ok_or_else(unavailable)?;
    let auth = marker["auth"]
        .as_str()
        .filter(|value| value.len() == 64 && value.bytes().all(|byte| byte.is_ascii_hexdigit()))
        .ok_or_else(unavailable)?;
    let suffix = pipe
        .strip_prefix(r"\\.\pipe\varyai-trae-")
        .ok_or_else(unavailable)?;
    if suffix.len() > 90
        || !suffix
            .bytes()
            .all(|byte| byte.is_ascii_hexdigit() || byte == b'-')
    {
        return Err(unavailable());
    }
    let mut request = command.clone();
    request["auth"] = auth.into();
    let mut bytes = serde_json::to_vec(&request).map_err(|_| unavailable())?;
    bytes.push(b'\n');
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|_| unavailable())?;
    let response = runtime.block_on(async {
        tokio::time::timeout(command_timeout(command), async {
            let mut client = loop {
                match tokio::net::windows::named_pipe::ClientOptions::new().open(pipe) {
                    Ok(client) => break client,
                    Err(error) if error.raw_os_error() == Some(231) => {
                        tokio::time::sleep(Duration::from_millis(20)).await
                    }
                    Err(error) => return Err(socket_failure(path, "pipe_connect", &error)),
                }
            };
            client
                .write_all(&bytes)
                .await
                .map_err(|error| socket_failure(path, "pipe_write", &error))?;
            let mut response = Vec::new();
            let mut buffer = [0; 4096];
            loop {
                let count = client
                    .read(&mut buffer)
                    .await
                    .map_err(|error| socket_failure(path, "pipe_read", &error))?;
                if count == 0 {
                    return Err(unavailable());
                }
                response.extend_from_slice(&buffer[..count]);
                if command["op"] != "history_messages" && response.len() > CONTROL_RESPONSE_LIMIT {
                    return Err(unavailable());
                }
                if let Some(end) = buffer[..count].iter().position(|byte| *byte == b'\n') {
                    let end = response.len() - count + end;
                    response.truncate(end);
                    return serde_json::from_slice::<Value>(&response).map_err(|_| unavailable());
                }
            }
        })
        .await
        .map_err(|_| unavailable())?
    })?;
    socket_response(command, response)
}
fn socket_paths(directory: &std::path::Path, include_legacy: bool) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(directory) else {
        return Vec::new();
    };
    let mut paths: Vec<_> = entries
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            (name.ends_with(".sock")
                && (name.starts_with("bridge-agent-")
                    || (include_legacy && name.starts_with("bridge-"))))
            .then(|| entry.path())
        })
        .collect();
    if !include_legacy {
        // Prefer the merged helper, then the newest legacy feature variants.
        let preferred = [
            format!("bridge-agent-v{HELPER_REVISION}-"),
            "bridge-agent-v2-selection-".into(),
            "bridge-agent-v2-models-".into(),
        ]
        .into_iter()
        .find(|prefix| {
            paths.iter().any(|path| {
                path.file_name()
                    .is_some_and(|name| name.to_string_lossy().starts_with(prefix))
            })
        });
        if let Some(prefix) = preferred {
            paths.retain(|path| {
                path.file_name()
                    .is_some_and(|name| name.to_string_lossy().starts_with(&prefix))
            });
        }
    }
    paths
}
fn request(command: &Value, all: bool) -> Result<Value, AppError> {
    request_in(&directory()?, command, all)
}
fn request_in(directory: &std::path::Path, command: &Value, all: bool) -> Result<Value, AppError> {
    let mut result = None;
    let mut failure = unavailable();
    for path in socket_paths(
        directory,
        command["op"] == "disable" || !cfg!(target_os = "macos"),
    ) {
        match request_socket(&path, command) {
            Ok(value) => {
                result = Some(value);
                if !all {
                    break;
                }
            }
            Err(error) => failure = error,
        }
    }
    if result.is_none() {
        if let Some(edition) = connection_log::edition_for_directory(directory) {
            connection_log::record(
                edition,
                "helper_request",
                connection_log::Outcome::Waiting,
                None,
            );
        }
    }
    result.ok_or(failure)
}
pub fn active() -> bool {
    AUDIT_TOKEN.lock().ok().is_some_and(|token| token.is_some())
        && request(&json!({"op":"health"}), false)
            .ok()
            .is_some_and(|v| v["enabled"] == true)
}
fn reconnect_in(directory: &std::path::Path, origin: &str, token: &str) -> bool {
    let mut connected = false;
    let mut protected = true;
    for path in socket_paths(directory, !cfg!(target_os = "macos")) {
        let Ok(health) = request_socket(&path, &json!({"op":"health"})) else {
            continue;
        };
        connected = true;
        if health["enabled"] != true {
            let enabled = request_socket(
                &path,
                &json!({
                    "op":"enable", "url":format!("{origin}/private/trae/audit"), "token":token
                }),
            )
            .is_ok();
            let restored = enabled
                && request_socket(&path, &json!({"op":"health"}))
                    .ok()
                    .is_some_and(|health| health["enabled"] == true);
            protected &= restored;
            if restored {
                log::info!("TRAE bridge reconnected; security audit restored");
            }
        }
    }
    connected && protected
}
/// Observe user-launched TRAE and attach its local helper. Never launch the client.
pub fn reconnect(origin: &str) -> bool {
    let Ok(directory) = directory() else {
        return false;
    };
    let Ok(argv) = argv_path() else {
        return false;
    };
    if prepare_connection(&directory, &argv).is_err() {
        return false;
    }
    let Ok(token) = audit_token() else {
        return false;
    };
    if ensure_ready().is_err() {
        return false;
    }
    reconnect_in(&directory, origin, &token)
}
fn audit_token() -> Result<String, AppError> {
    let mut token = AUDIT_TOKEN.lock().map_err(|_| unavailable())?;
    Ok(token
        .get_or_insert_with(|| {
            format!(
                "{}{}",
                uuid::Uuid::new_v4().simple(),
                uuid::Uuid::new_v4().simple()
            )
        })
        .clone())
}
pub fn authorized(value: &str) -> bool {
    AUDIT_TOKEN
        .lock()
        .ok()
        .and_then(|v| v.clone())
        .is_some_and(|token| {
            value.len() == token.len()
                && value
                    .bytes()
                    .zip(token.bytes())
                    .fold(0u8, |diff, (a, b)| diff | (a ^ b))
                    == 0
        })
}
#[cfg(target_os = "windows")]
fn protect_directory(path: &std::path::Path) -> Result<(), AppError> {
    directory_security::protect(path).map_err(|(stage, code)| {
        let directory = if path.file_name().is_some_and(|name| name == "runtime") {
            path.parent().unwrap_or(path)
        } else {
            path
        };
        if let Some(edition) = connection_log::edition_for_directory(directory) {
            connection_log::record(edition, stage, connection_log::Outcome::Failed, code);
        }
        unavailable()
    })
}
#[cfg(any(target_os = "macos", target_os = "windows", test))]
fn install_runtime(directory: &std::path::Path) -> Result<PathBuf, AppError> {
    let runtime = directory.join("runtime");
    std::fs::create_dir_all(&runtime).map_err(|_| unavailable())?;
    #[cfg(target_os = "windows")]
    {
        protect_directory(directory)?;
        protect_directory(&runtime)?;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        for path in [directory, runtime.as_path()] {
            std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o700))
                .map_err(|_| unavailable())?;
        }
    }
    for (name, source) in [
        (
            "agent.cjs",
            include_str!("../../../../resources/trae-bridge/agent.cjs"),
        ),
        (
            "renderer.cjs",
            include_str!("../../../../resources/trae-bridge/renderer.cjs"),
        ),
        (
            "history.cjs",
            include_str!("../../../../resources/trae-bridge/history.cjs"),
        ),
        (
            "starting-model.cjs",
            include_str!("../../../../resources/trae-bridge/starting-model.cjs"),
        ),
        (
            "rewards.cjs",
            include_str!("../../../../resources/trae-bridge/rewards.cjs"),
        ),
    ] {
        let path = runtime.join(name);
        #[cfg(target_os = "windows")]
        crate::config::atomic_write_private(&path, source.as_bytes())?;
        #[cfg(not(target_os = "windows"))]
        std::fs::write(&path, source).map_err(|_| unavailable())?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))
                .map_err(|_| unavailable())?;
        }
    }
    Ok(runtime.join("agent.cjs"))
}
#[cfg(target_os = "macos")]
fn installed_executable() -> Result<PathBuf, AppError> {
    let home = dirs::home_dir().ok_or_else(unavailable)?;
    [
        PathBuf::from("/Applications/TRAE CN.app"),
        home.join("Applications/TRAE CN.app"),
    ]
    .into_iter()
    .map(|p| p.join("Contents/MacOS/Electron"))
    .find(|p| p.is_file())
    .ok_or_else(unavailable)
}
fn prepare_connection(directory: &std::path::Path, argv: &std::path::Path) -> Result<(), AppError> {
    let app = match argv
        .parent()
        .and_then(|dir| dir.file_name())
        .and_then(|name| name.to_str())
    {
        Some(".trae") => "trae-intl",
        Some(".trae-cn") => "trae",
        _ => "unknown",
    };
    let failed = |stage: &'static str| {
        if let Some(edition) = shared::Edition::parse(app) {
            connection_log::record(edition, stage, connection_log::Outcome::Failed, None);
        }
        log::warn!("[TraeBridge] launch preparation failed app={app} stage={stage}");
        unavailable()
    };
    #[cfg(target_os = "windows")]
    protect_directory(directory).map_err(|_| failed("directory_acl"))?;
    let backup = directory.join("launch-backup.json");
    let original = freshness::read(argv).map_err(|_| failed("read_argv"))?;
    let mut value: Value =
        json5::from_str(original.as_deref().unwrap_or("{}")).map_err(|_| failed("parse_argv"))?;
    let object = value.as_object_mut().ok_or_else(|| failed("argv_shape"))?;
    let random_port = matches!(object.get("remote-debugging-port"), Some(Value::String(port)) if port == "0")
        || object.get("remote-debugging-port") == Some(&json!(0));
    // Reuse an existing random endpoint without claiming ownership of its launch setting.
    // This also permits reconnecting after local recovery metadata was removed.
    if random_port {
        let _ = freshness::record(directory, argv);
        if let Some(edition) = shared::Edition::parse(app) {
            connection_log::record(
                edition,
                "launch_config",
                connection_log::Outcome::Ready,
                None,
            );
        }
        return Ok(());
    }
    // Never replace a user's own debugger configuration.
    if object.contains_key("remote-debugging-port") {
        return Err(failed("port_conflict"));
    }
    // TRAE can regenerate argv.json, or a previous attempt may have stopped after
    // saving the backup. Restore the latest user preferences on disconnect.
    object.insert("remote-debugging-port".into(), json!("0"));
    let applied = serde_json::to_string_pretty(&value).map_err(|_| unavailable())?;
    let encoded = serde_json::to_vec(&json!({"original":original,"applied":applied}))
        .map_err(|_| unavailable())?;
    crate::config::atomic_write_private(&backup, &encoded).map_err(|_| failed("write_backup"))?;
    if freshness::read(argv).map_err(|_| failed("reread_argv"))? != original {
        return Err(failed("argv_changed"));
    }
    crate::config::atomic_write_private(argv, applied.as_bytes())
        .map_err(|_| failed("write_argv"))?;
    let _ = freshness::record(directory, argv);
    if let Some(edition) = shared::Edition::parse(app) {
        connection_log::record(
            edition,
            "launch_config",
            connection_log::Outcome::Ready,
            None,
        );
    }
    Ok(())
}
fn restore_connection(directory: &std::path::Path, argv: &std::path::Path) -> Result<(), AppError> {
    let backup = directory.join("launch-backup.json");
    if !backup.exists() {
        return Ok(());
    }
    let saved: Value = serde_json::from_slice(&std::fs::read(&backup).map_err(|_| unavailable())?)
        .map_err(|_| unavailable())?;
    if argv.exists() {
        let current = std::fs::read_to_string(argv).map_err(|_| unavailable())?;
        if saved["applied"].as_str() == Some(current.as_str()) {
            if let Some(original) = saved["original"].as_str() {
                crate::config::atomic_write_private(argv, original.as_bytes())?;
            } else {
                std::fs::remove_file(argv).map_err(|_| unavailable())?;
            }
        } else {
            let mut value: Value = json5::from_str(&current).map_err(|_| unavailable())?;
            let object = value.as_object_mut().ok_or_else(unavailable)?;
            if object.get("remote-debugging-port") == Some(&json!("0")) {
                object.remove("remote-debugging-port");
                let encoded = serde_json::to_vec_pretty(&value).map_err(|_| unavailable())?;
                crate::config::atomic_write_private(argv, &encoded)?;
            }
        }
    }
    std::fs::remove_file(backup).map_err(|_| unavailable())?;
    let _ = freshness::record(directory, argv);
    Ok(())
}
fn argv_path() -> Result<PathBuf, AppError> {
    Ok(dirs::home_dir()
        .ok_or_else(unavailable)?
        .join(".trae-cn/argv.json"))
}
fn ensure_ready() -> Result<(), AppError> {
    ensure_ready_for(shared::Edition::China)
}
fn ensure_ready_for(edition: shared::Edition) -> Result<(), AppError> {
    let starter = match edition {
        shared::Edition::China => &CHINA_HELPER_START,
        shared::Edition::International => &INTERNATIONAL_HELPER_START,
    };
    let _guard = starter.lock().map_err(|_| unavailable())?;
    let client = shared::Client(edition);
    let note = |stage, outcome, code| connection_log::record(edition, stage, outcome, code);
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    use connection_log::Outcome::Failed;
    use connection_log::Outcome::{Ready, Waiting};
    if let Ok(health) = client.request(&json!({"op":"health"})) {
        if health["revision"] == HELPER_REVISION
            && health["modelVerification"] == 1
            && health["startingModel"] == 1
        {
            return if health["ready"] == true && health["modelReplacement"] == true {
                note("helper_health", Ready, None);
                Ok(())
            } else {
                note("chat_window", Waiting, None);
                Err(unavailable())
            };
        }
        // Release the prior VaryAI hook before injecting the current helper.
        let _ = client.request_all(&json!({"op":"disable"}));
    }
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    {
        #[cfg(unix)]
        use std::os::unix::process::CommandExt;
        #[cfg(windows)]
        use std::os::windows::process::CommandExt;
        // Ordinary desktop launches write this edition's random loopback endpoint.
        let source = std::fs::read_to_string(client.port_path()?).map_err(|error| {
            note(
                "debug_port_file",
                if error.kind() == std::io::ErrorKind::NotFound {
                    Waiting
                } else {
                    Failed
                },
                error.raw_os_error(),
            );
            unavailable()
        })?;
        let mut lines = source.lines();
        let port = lines
            .next()
            .and_then(|line| line.parse::<u16>().ok())
            .filter(|port| *port > 0)
            .ok_or_else(|| {
                note("debug_port_format", Failed, None);
                unavailable()
            })?;
        let browser = lines
            .next()
            .filter(|line| {
                line.starts_with("/devtools/browser/")
                    && line[18..]
                        .chars()
                        .all(|c| c.is_ascii_alphanumeric() || c == '-')
            })
            .ok_or_else(|| {
                note("debug_endpoint_format", Failed, None);
                unavailable()
            })?;
        let executable = client
            .connection_executable()
            .inspect_err(|_| note("client_process", Waiting, None))?;
        let dir = client.directory()?;
        let script = install_runtime(&dir).inspect_err(|_| note("helper_runtime", Failed, None))?;
        let mut command = std::process::Command::new(executable);
        command
            .env_remove("NODE_OPTIONS")
            .env("ELECTRON_RUN_AS_NODE", "1")
            .arg(script)
            .arg(format!("ws://127.0.0.1:{port}{browser}"))
            .arg(dir)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::piped());
        #[cfg(unix)]
        command.process_group(0);
        #[cfg(windows)]
        command.creation_flags(0x08000000 | 0x00000200);
        let mut child = command.spawn().map_err(|error| {
            note("helper_spawn", Failed, error.raw_os_error());
            unavailable()
        })?;
        if let Some(stderr) = child.stderr.take() {
            std::thread::spawn(move || {
                // Discard unrecognized stderr and bound each line before allocation.
                use std::io::Read;
                let mut line = Vec::with_capacity(256);
                let mut overflow = false;
                for byte in std::io::BufReader::new(stderr).bytes() {
                    let Ok(byte) = byte else { break };
                    if byte == b'\n' {
                        if !overflow {
                            if let Ok(text) = std::str::from_utf8(&line) {
                                if let Some((stage, reason)) =
                                    connection_log::helper_diagnostic(text)
                                {
                                    log::warn!("[TraeBridge] app={} stage={stage} outcome=failed reason={reason}", edition.app());
                                }
                            }
                        }
                        line.clear();
                        overflow = false;
                    } else if line.len() < 256 && !overflow {
                        line.push(byte);
                    } else {
                        overflow = true;
                    }
                }
            });
        }
        std::thread::spawn(move || {
            if let Ok(status) = child.wait() {
                if !status.success() {
                    connection_log::record(
                        edition,
                        "helper_exit",
                        connection_log::Outcome::Failed,
                        status.code(),
                    );
                }
            }
        });
        for _ in 0..30 {
            std::thread::sleep(Duration::from_millis(200));
            if client
                .request(&json!({"op":"health"}))
                .ok()
                .is_some_and(|v| {
                    v["ready"] == true
                        && v["revision"] == HELPER_REVISION
                        && v["modelVerification"] == 1
                        && v["startingModel"] == 1
                        && v["modelReplacement"] == true
                })
            {
                note("helper_health", Ready, None);
                return Ok(());
            }
        }
        note("helper_startup", Waiting, None);
    }
    Err(unavailable())
}
pub fn enable(origin: &str) -> Result<(), AppError> {
    #[cfg(target_os = "macos")]
    let _ = installed_executable()?;
    prepare_connection(&directory()?, &argv_path()?)?;
    // Enabled is an intention. A closed or not-yet-restarted client remains pending.
    if ensure_ready().is_err() {
        return Ok(());
    }
    let token = audit_token()?;
    request(
        &json!({"op":"enable","url":format!("{origin}/private/trae/audit"),"token":token}),
        true,
    )?;
    Ok(())
}
/// Prepare only after explicit consent. Never launch the UI or enable audit hooks.
pub fn prepare_shared() -> Result<(), AppError> {
    #[cfg(target_os = "macos")]
    let _ = installed_executable()?;
    prepare_connection(&directory()?, &argv_path()?)
}
pub fn suspend_inspection() -> Result<(), AppError> {
    // Invalidate first; missed/closed windows release their hooks on the heartbeat.
    *AUDIT_TOKEN.lock().map_err(|_| unavailable())? = None;
    let _ = request(&json!({"op":"disable"}), true);
    Ok(())
}
pub fn finish_disconnect() -> Result<(), AppError> {
    restore_connection(&directory()?, &argv_path()?)
}
pub fn disable() -> Result<(), AppError> {
    suspend_inspection()?;
    finish_disconnect()
}
pub fn profile_models() -> Result<Value, AppError> {
    request(&json!({"op":"list"}), false)
}

pub fn rewards(input: Value) -> Result<Value, AppError> {
    ensure_ready()?;
    request(&json!({"op":"rewards", "input":input}), false)
}
/// Deliver configuration without preparing, starting or enabling the bridge.
pub fn apply_connected(provider: &Provider) -> Result<(), AppError> {
    super::agent_clients::validate(&provider.settings_config)?;
    request(
        &json!({"op":"apply","id":provider.id,"name":provider.name,"config":provider.settings_config}),
        false,
    )?;
    Ok(())
}
pub fn replace_connected(provider: &Provider) -> Result<(), AppError> {
    model_replacement_ready()?;
    let config = if provider.category.as_deref() == Some("official") {
        Value::Null
    } else {
        super::agent_clients::validate(&provider.settings_config)?;
        provider.settings_config.clone()
    };
    request(
        &json!({"op":"replace","id":provider.id,"name":provider.name,"config":config}),
        false,
    )?;
    Ok(())
}
pub fn model_replacement_ready() -> Result<(), AppError> {
    let mut health = request(&json!({"op":"health"}), false)?;
    if health["ready"] != true {
        return Err(unavailable());
    }
    if health["revision"] != HELPER_REVISION {
        ensure_ready()?;
        health = request(&json!({"op":"health"}), false)?;
    }
    require_model_replacement(&health)
}
/// Return false when delivery must wait for a connected client.
pub fn switch_provider(target: &Provider, previous: &[Provider]) -> Result<bool, AppError> {
    if target.category.as_deref() != Some("official") {
        super::agent_clients::validate(&target.settings_config)?;
    }
    for provider in previous {
        super::agent_clients::validate(&provider.settings_config)?;
    }
    let health = request(&json!({"op":"health"}), false);
    if !health.as_ref().is_ok_and(|health| health["ready"] == true) {
        return Ok(false);
    }
    model_replacement_ready()?;
    replace_with(
        target,
        previous,
        |provider| {
            if provider.id == target.id {
                replace_connected(provider)
            } else {
                apply_connected(provider)
            }
        },
        remove,
    )?;
    Ok(true)
}
fn require_model_replacement(health: &Value) -> Result<(), AppError> {
    if health["modelReplacement"] == true {
        return Ok(());
    }
    Err(AppError::localized(
        "agents.trae_bridge_update",
        "TRAE 仍在使用旧版连接脚本，请完全退出 TRAE CN（⌘Q）并重新打开后再切换，现有模型未修改",
        "TRAE is using an older connection script. Quit TRAE CN completely and reopen it before switching; existing models were not changed",
    ))
}
fn replace_with(
    target: &Provider,
    previous: &[Provider],
    mut apply: impl FnMut(&Provider) -> Result<(), AppError>,
    mut remove: impl FnMut(&str) -> Result<(), AppError>,
) -> Result<(), AppError> {
    let mut withdrawn = Vec::new();
    let operation = (|| {
        // TRAE rejects overlapping request model IDs even under different labels.
        for provider in previous {
            withdrawn.push(provider);
            remove(&provider.id)?;
        }
        apply(target)?;
        Ok(())
    })();
    if let Err(error) = operation {
        let mut restored = true;
        for provider in withdrawn {
            if apply(provider).is_err() {
                restored = false;
            }
        }
        if !restored {
            return Err(AppError::localized(
                "agents.trae_switch_restore",
                "TRAE 切换失败，原模型未能完整恢复，请重新应用原供应商",
                "TRAE switching failed and the original models could not be fully restored. Apply the original provider again",
            ));
        }
        return Err(error);
    }
    Ok(())
}
pub fn remove(id: &str) -> Result<(), AppError> {
    request(&json!({"op":"remove","id":id}), false)?;
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn direct_switch_releases_overlapping_models_before_adding_the_target() {
        use std::{cell::RefCell, collections::HashMap};
        let old = Provider::with_id("old".into(), "Old".into(), json!({}), None);
        let target = Provider::with_id("target".into(), "Target".into(), json!({}), None);
        let mut official = Provider::with_id("official".into(), "Official".into(), json!({}), None);
        official.category = Some("official".into());
        let models = RefCell::new(HashMap::from([
            ("old".to_string(), vec!["shared", "extra"]),
            ("user".to_string(), vec!["user-model"]),
        ]));
        let mut apply = |provider: &Provider| {
            if provider.category.as_deref() == Some("official") {
                return Ok(());
            }
            let mut models = models.borrow_mut();
            if models.values().any(|names| names.contains(&"shared")) {
                return Err(AppError::Message("synthetic duplicate model".into()));
            }
            models.insert(
                provider.id.clone(),
                if provider.id == "old" {
                    vec!["shared", "extra"]
                } else {
                    vec!["shared"]
                },
            );
            Ok(())
        };
        let mut remove = |id: &str| {
            models.borrow_mut().remove(id);
            Ok(())
        };
        replace_with(&target, std::slice::from_ref(&old), &mut apply, &mut remove).unwrap();
        assert_eq!(models.borrow()["target"], vec!["shared"]);
        replace_with(&old, std::slice::from_ref(&target), &mut apply, &mut remove).unwrap();
        assert_eq!(models.borrow()["old"], vec!["shared", "extra"]);
        replace_with(
            &official,
            std::slice::from_ref(&old),
            &mut apply,
            &mut remove,
        )
        .unwrap();
        assert_eq!(models.borrow().len(), 1);
        replace_with(&old, &[], &mut apply, &mut remove).unwrap();
        assert_eq!(models.borrow()["user"], vec!["user-model"]);
    }
    #[test]
    fn current_helper_is_preferred_but_shutdown_can_reach_all_owned_helpers() {
        let dir = tempfile::tempdir().expect("dir");
        for name in [
            "bridge-agent-123.sock",
            "bridge-legacy.sock",
            "unrelated.sock",
        ] {
            std::fs::write(dir.path().join(name), "").expect("fixture");
        }
        assert_eq!(socket_paths(dir.path(), false).len(), 1);
        let previous = dir.path().join("bridge-agent-v4-456.sock");
        std::fs::write(&previous, "").expect("previous helper");
        let current = dir
            .path()
            .join(format!("bridge-agent-v{HELPER_REVISION}-789.sock"));
        std::fs::write(&current, "").expect("current helper");
        assert_eq!(socket_paths(dir.path(), false), vec![current.clone()]);
        assert_eq!(socket_paths(dir.path(), true).len(), 4);
        let verified = dir.path().join("bridge-agent-v2-models-789.sock");
        std::fs::write(&verified, "").expect("current model verification helper");
        assert_eq!(socket_paths(dir.path(), false), vec![current.clone()]);
        let selection = dir.path().join("bridge-agent-v2-selection-987.sock");
        std::fs::write(&selection, "").expect("selection socket");
        assert_eq!(socket_paths(dir.path(), false), vec![current.clone()]);
        assert_eq!(socket_paths(dir.path(), true).len(), 6);
        std::fs::remove_file(current).expect("remove current helper fixture");
        assert_eq!(socket_paths(dir.path(), false), vec![selection.clone()]);
        std::fs::remove_file(selection).expect("remove selection helper fixture");
        assert_eq!(socket_paths(dir.path(), false), vec![verified]);
    }

    #[test]
    fn outdated_bridge_is_rejected_with_restart_instructions() {
        let error = require_model_replacement(&json!({"ready":true}))
            .expect_err("old bridge")
            .to_string();
        assert!(error.contains("older connection script"));
        assert!(error.contains("existing models were not changed"));
        assert!(require_model_replacement(&json!({"ready":true,"modelReplacement":true})).is_ok());
    }

    #[test]
    fn failed_direct_switch_restores_previous_models_including_partial_removals() {
        use std::cell::RefCell;
        let old = Provider::with_id("old".into(), "Old".into(), json!({}), None);
        let target = Provider::with_id("target".into(), "Target".into(), json!({}), None);
        for fail_remove in [false, true] {
            let events = RefCell::new(Vec::new());
            let result = replace_with(
                &target,
                std::slice::from_ref(&old),
                |provider| {
                    events.borrow_mut().push(format!("apply:{}", provider.id));
                    if provider.id == "target" {
                        Err(AppError::Message("synthetic add failure".into()))
                    } else {
                        Ok(())
                    }
                },
                |id| {
                    events.borrow_mut().push(format!("remove:{id}"));
                    if fail_remove {
                        Err(AppError::Message("synthetic partial removal".into()))
                    } else {
                        Ok(())
                    }
                },
            );
            assert!(result.is_err());
            assert_eq!(
                events.borrow().last().map(String::as_str),
                Some("apply:old")
            );
            assert_eq!(events.borrow()[0], "remove:old");
        }
    }
    #[cfg(unix)]
    #[test]
    fn history_socket_accepts_large_responses() {
        use std::os::unix::{fs::PermissionsExt, net::UnixListener};
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("bridge-agent-test.sock");
        let listener = UnixListener::bind(&path).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).unwrap();
        let size = CONTROL_RESPONSE_LIMIT + 1024;
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut line = String::new();
            BufReader::new(&stream).read_line(&mut line).unwrap();
            assert_eq!(
                serde_json::from_str::<Value>(&line).unwrap()["op"],
                "history_messages"
            );
            writeln!(
                stream,
                "{}",
                json!({"result": {"imageUrls": ["a".repeat(size)]}})
            )
            .unwrap();
        });
        let response = request_socket(&path, &json!({"op":"history_messages"})).unwrap();
        assert_eq!(response["imageUrls"][0].as_str().unwrap().len(), size);
        server.join().unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn model_operation_errors_do_not_claim_disconnection_or_echo_native_details() {
        use std::os::unix::{fs::PermissionsExt, net::UnixListener};
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("bridge-agent-test.sock");
        let listener = UnixListener::bind(&path).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).unwrap();
        let server = std::thread::spawn(move || {
            for index in 0..3 {
                let (mut stream, _) = listener.accept().unwrap();
                let mut line = String::new();
                BufReader::new(&stream).read_line(&mut line).unwrap();
                writeln!(
                    stream,
                    "{}",
                    json!({"error":if index == 0 {"model_add_failed:409"} else {"synthetic-private-native-detail"}})
                )
                .unwrap();
            }
        });
        for op in ["apply", "remove"] {
            let error = request_socket(&path, &json!({"op":op}))
                .unwrap_err()
                .to_string();
            assert!(error.contains("TRAE model configuration failed"), "{error}");
            assert!(!error.contains("synthetic-private-native-detail"));
            assert!(!error.contains("not connected"));
            if op == "apply" {
                assert!(error.contains("adding a model, code 409"), "{error}");
            }
        }
        let error = request_socket(&path, &json!({"op":"health"}))
            .unwrap_err()
            .to_string();
        assert!(error.contains("not connected"));
        server.join().unwrap();
    }
    #[test]
    fn prepares_passive_connection_and_restores_original_launch_config() {
        let dir = tempfile::tempdir().unwrap();
        let argv = dir.path().join("argv.json");
        let original = "{ // keep my preferences\n \"disable-hardware-acceleration\": true\n}";
        std::fs::write(&argv, original).unwrap();
        prepare_connection(dir.path(), &argv).unwrap();
        prepare_connection(dir.path(), &argv).unwrap();
        let value: Value = json5::from_str(&std::fs::read_to_string(&argv).unwrap()).unwrap();
        assert_eq!(value["remote-debugging-port"], "0");
        assert_eq!(value["disable-hardware-acceleration"], true);
        restore_connection(dir.path(), &argv).unwrap();
        assert_eq!(std::fs::read_to_string(&argv).unwrap(), original);
    }
    #[test]
    fn passive_connection_preserves_user_edits_and_never_overwrites_an_existing_debug_port() {
        let dir = tempfile::tempdir().unwrap();
        let argv = dir.path().join("argv.json");
        prepare_connection(dir.path(), &argv).unwrap();
        let mut value: Value = serde_json::from_slice(&std::fs::read(&argv).unwrap()).unwrap();
        value["force-color-profile"] = json!("srgb");
        std::fs::write(&argv, serde_json::to_vec(&value).unwrap()).unwrap();
        restore_connection(dir.path(), &argv).unwrap();
        let value: Value = serde_json::from_slice(&std::fs::read(&argv).unwrap()).unwrap();
        assert_eq!(value["force-color-profile"], "srgb");
        assert!(value.get("remote-debugging-port").is_none());
        std::fs::write(&argv, r#"{"remote-debugging-port":"9999"}"#).unwrap();
        assert!(prepare_connection(dir.path(), &argv).is_err());
        assert_eq!(
            std::fs::read_to_string(argv).unwrap(),
            r#"{"remote-debugging-port":"9999"}"#
        );
    }
    #[test]
    fn existing_random_debug_port_can_connect_without_claiming_launch_settings() {
        for port in [json!("0"), json!(0)] {
            let dir = tempfile::tempdir().unwrap();
            let argv = dir.path().join("argv.json");
            let original = serde_json::to_string(
                &json!({"remote-debugging-port":port,"force-color-profile":"srgb"}),
            )
            .unwrap();
            std::fs::write(&argv, &original).unwrap();
            prepare_connection(dir.path(), &argv).expect("reuse existing random endpoint");
            assert!(!dir.path().join("launch-backup.json").exists());
            restore_connection(dir.path(), &argv).expect("do not withdraw an unowned setting");
            assert_eq!(std::fs::read_to_string(&argv).unwrap(), original);
        }
    }
    #[test]
    fn numeric_random_port_remains_connectable_after_native_settings_reformat() {
        let dir = tempfile::tempdir().unwrap();
        let argv = dir.path().join("argv.json");
        prepare_connection(dir.path(), &argv).unwrap();
        let reformatted = r#"{"remote-debugging-port":0,"force-color-profile":"srgb"}"#;
        std::fs::write(&argv, reformatted).unwrap();
        prepare_connection(dir.path(), &argv).expect("reuse equivalent numeric setting");
        restore_connection(dir.path(), &argv).expect("retain externally changed setting");
        assert_eq!(std::fs::read_to_string(&argv).unwrap(), reformatted);
    }
    #[test]
    fn stale_launch_backup_recovers_each_edition_and_restores_latest_preferences() {
        let root = tempfile::tempdir().unwrap();
        for edition in shared::Edition::ALL {
            let dir = root.path().join(edition.app());
            let argv = dir.join("argv.json");
            prepare_connection(&dir, &argv).unwrap();
            let edited = "{ // user edit\n 'force-color-profile': 'srgb', }";
            std::fs::write(&argv, edited).unwrap();
            prepare_connection(&dir, &argv).unwrap();
            assert_eq!(freshness::launch_configured(&argv), Some(true));
            restore_connection(&dir, &argv).unwrap();
            assert_eq!(std::fs::read_to_string(&argv).unwrap(), edited);
            prepare_connection(&dir, &argv).unwrap();
            std::fs::remove_file(&argv).unwrap();
            prepare_connection(&dir, &argv).unwrap();
            restore_connection(&dir, &argv).unwrap();
            assert!(!argv.exists());
        }
    }

    #[test]
    fn stale_backup_never_overrides_a_private_port_or_malformed_settings() {
        let dir = tempfile::tempdir().unwrap();
        let argv = dir.path().join("argv.json");
        prepare_connection(dir.path(), &argv).unwrap();
        let backup = dir.path().join("launch-backup.json");
        let saved = std::fs::read(&backup).unwrap();
        for edited in [r#"{"remote-debugging-port":12345}"#, "{", "[]"] {
            std::fs::write(&argv, edited).unwrap();
            assert!(prepare_connection(dir.path(), &argv).is_err());
            assert_eq!(std::fs::read_to_string(&argv).unwrap(), edited);
            assert_eq!(std::fs::read(&backup).unwrap(), saved);
        }
    }

    #[test]
    fn missing_launch_backup_does_not_permanently_block_reconnection() {
        let dir = tempfile::tempdir().unwrap();
        let argv = dir.path().join("argv.json");
        prepare_connection(dir.path(), &argv).unwrap();
        let applied = std::fs::read_to_string(&argv).unwrap();
        std::fs::remove_file(dir.path().join("launch-backup.json")).unwrap();
        prepare_connection(dir.path(), &argv).expect("reconnect after lost local metadata");
        assert_eq!(std::fs::read_to_string(&argv).unwrap(), applied);
        assert!(!dir.path().join("launch-backup.json").exists());
    }
    #[test]
    fn legacy_ide_socket_does_not_claim_agent_protection() {
        let dir = tempfile::tempdir().unwrap();
        for name in ["bridge-legacy.sock", "bridge-agent-test.sock", "notes.json"] {
            std::fs::write(dir.path().join(name), "").unwrap();
        }
        assert_eq!(
            socket_paths(dir.path(), false),
            vec![dir.path().join("bridge-agent-test.sock")]
        );
        assert_eq!(socket_paths(dir.path(), true).len(), 2);
    }
    #[test]
    fn helper_runtime_is_private_and_contains_no_tests_or_probe() {
        let dir = tempfile::tempdir().unwrap();
        let script = install_runtime(dir.path()).unwrap();
        assert!(script.is_file());
        assert_eq!(
            std::fs::read_dir(script.parent().unwrap()).unwrap().count(),
            5
        );
        assert!(script.parent().unwrap().join("rewards.cjs").is_file());
        assert!(script.parent().unwrap().join("history.cjs").is_file());
        let source = std::fs::read_to_string(&script).unwrap();
        assert!(!source.contains("command.expression"));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(
                std::fs::metadata(script).unwrap().permissions().mode() & 0o777,
                0o600
            );
            assert_eq!(
                std::fs::metadata(dir.path()).unwrap().permissions().mode() & 0o777,
                0o700
            );
        }
    }
    #[cfg(windows)]
    #[test]
    fn private_bridge_directory_preserves_owner_and_restricts_inherited_access() {
        use std::os::windows::process::CommandExt;
        if std::env::var_os("VARYAI_TRAE_ACL_TEST_CHILD").is_none() {
            let modules = tempfile::tempdir().unwrap();
            let status = std::process::Command::new(std::env::current_exe().unwrap())
                .args([
                    "--exact",
                    "services::trae_bridge::tests::private_bridge_directory_preserves_owner_and_restricts_inherited_access",
                    "--nocapture",
                ])
                .env("VARYAI_TRAE_ACL_TEST_CHILD", "1")
                .env("PSModulePath", modules.path())
                .creation_flags(0x08000000)
                .status()
                .unwrap();
            assert!(status.success(), "isolated bridge ACL regression failed");
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("private [bridge] fixture");
        std::fs::create_dir(&path).unwrap();
        let inspect = |script: &str| {
            let output = std::process::Command::new("powershell.exe")
                .args(["-NoProfile", "-NonInteractive", "-Command", script])
                .env_remove("PSModulePath")
                .env("VARYAI_TRAE_PRIVATE_DIR", &path)
                .stdin(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .creation_flags(0x08000000)
                .output()
                .unwrap();
            assert!(output.status.success(), "bridge ACL inspection failed");
            output.stdout
        };
        let owner = inspect(
            "$ErrorActionPreference = 'Stop'; $acl = Get-Acl -LiteralPath $env:VARYAI_TRAE_PRIVATE_DIR; Write-Output $acl.Owner; Write-Output $acl.Group",
        );
        protect_directory(&path).unwrap();
        std::fs::write(path.join("credential-fixture"), b"synthetic").unwrap();
        let protected_owner = inspect(
            r#"
$ErrorActionPreference = 'Stop'
$sid = [System.Security.Principal.WindowsIdentity]::GetCurrent().User.Value
$acl = Get-Acl -LiteralPath $env:VARYAI_TRAE_PRIVATE_DIR
$rules = @($acl.GetAccessRules($true, $true, [System.Security.Principal.SecurityIdentifier]))
if (-not $acl.AreAccessRulesProtected -or $rules.Count -ne 1 -or $rules[0].IdentityReference.Value -ne $sid -or $rules[0].AccessControlType -ne 'Allow' -or $rules[0].FileSystemRights -ne 'FullControl' -or $rules[0].InheritanceFlags -ne 'ContainerInherit, ObjectInherit') { exit 1 }
$child = Get-Acl -LiteralPath (Join-Path $env:VARYAI_TRAE_PRIVATE_DIR 'credential-fixture')
$childRules = @($child.GetAccessRules($true, $true, [System.Security.Principal.SecurityIdentifier]))
if ($childRules.Count -ne 1 -or $childRules[0].IdentityReference.Value -ne $sid -or $childRules[0].FileSystemRights -ne 'FullControl' -or -not $childRules[0].IsInherited) { exit 1 }
Write-Output $acl.Owner
Write-Output $acl.Group
"#,
        );
        assert!(
            owner == protected_owner,
            "bridge directory ownership changed"
        );
    }
    #[cfg(unix)]
    #[test]
    fn reconnects_a_restarted_client_and_verifies_the_hook() {
        use std::os::unix::{fs::PermissionsExt, net::UnixListener};
        let dir = tempfile::tempdir().unwrap();
        assert!(!reconnect_in(
            dir.path(),
            "http://127.0.0.1:1",
            "test-token"
        ));
        let path = dir.path().join("bridge-agent-test.sock");
        let listener = UnixListener::bind(&path).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).unwrap();
        let server = std::thread::spawn(move || {
            for (index, op) in ["health", "enable", "health", "health"]
                .into_iter()
                .enumerate()
            {
                let (mut stream, _) = listener.accept().unwrap();
                let mut line = String::new();
                BufReader::new(&stream).read_line(&mut line).unwrap();
                let command: Value = serde_json::from_str(&line).unwrap();
                assert_eq!(command["op"], op);
                let result = if op == "enable" {
                    assert_eq!(command["token"], "test-token");
                    assert_eq!(command["url"], "http://127.0.0.1:1/private/trae/audit");
                    json!(true)
                } else {
                    json!({"ready":true,"enabled":index > 0})
                };
                writeln!(stream, "{}", json!({"result":result})).unwrap();
            }
        });
        assert!(reconnect_in(dir.path(), "http://127.0.0.1:1", "test-token"));
        assert!(reconnect_in(dir.path(), "http://127.0.0.1:1", "test-token"));
        server.join().unwrap();
        std::fs::remove_file(path).unwrap();
        assert!(!reconnect_in(
            dir.path(),
            "http://127.0.0.1:1",
            "test-token"
        ));
    }
    #[cfg(unix)]
    #[test]
    fn reconnect_does_not_report_protection_from_an_enable_acknowledgement_alone() {
        use std::os::unix::{fs::PermissionsExt, net::UnixListener};
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("bridge-agent-test.sock");
        let listener = UnixListener::bind(&path).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).unwrap();
        let server = std::thread::spawn(move || {
            for op in ["health", "enable", "health"] {
                let (mut stream, _) = listener.accept().unwrap();
                let mut line = String::new();
                BufReader::new(&stream).read_line(&mut line).unwrap();
                let command: Value = serde_json::from_str(&line).unwrap();
                assert_eq!(command["op"], op);
                let result = if op == "enable" {
                    json!(true)
                } else {
                    json!({"ready":true,"enabled":false})
                };
                writeln!(stream, "{}", json!({"result":result})).unwrap();
            }
        });
        assert!(!reconnect_in(
            dir.path(),
            "http://127.0.0.1:1",
            "test-token"
        ));
        server.join().unwrap();
    }
}

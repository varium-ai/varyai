//! Isolated binding to the supported, locally installed Qoder protocol codec.
use super::ProxyError;
use serde_json::{json, Value};
use std::{path::PathBuf, process::Stdio, sync::OnceLock, time::Duration};
use tokio::{io::AsyncWriteExt, sync::Semaphore};

fn installation() -> Result<(PathBuf, PathBuf), ProxyError> {
    let app = [
        PathBuf::from("/Applications/Qoder CN.app"),
        crate::config::get_home_dir().join("Applications/Qoder CN.app"),
    ]
    .into_iter()
    .find(|p| p.is_dir())
    .ok_or_else(unavailable)?;
    Ok((app.join("Contents/MacOS/Qoder CN"),app.join("Contents/Resources/app.asar.unpacked/node_modules/@qoder-ai/qoder-cn-agent-sdk/dist/_worker/qoder-worker-runtime.obf.mjs")))
}
fn unavailable() -> ProxyError {
    ProxyError::ConfigError("Qoder CN codec is unavailable or this client version is unsupported; the request was not forwarded".into())
}
static LIMIT: OnceLock<Semaphore> = OnceLock::new();

async fn run_codec(binary: PathBuf, worker: PathBuf, input: Value) -> Result<Value, ProxyError> {
    let _permit = LIMIT
        .get_or_init(|| Semaphore::new(4))
        .acquire()
        .await
        .map_err(|_| unavailable())?;
    let mut child = tokio::process::Command::new(binary)
        .args(["-e", include_str!("qoder_codec.cjs")])
        .env_clear()
        .env("ELECTRON_RUN_AS_NODE", "1")
        .env("VARYAI_QODER_WORKER", worker)
        .env("NODE_NO_WARNINGS", "1")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .spawn()
        .map_err(|_| unavailable())?;
    let data = serde_json::to_vec(&input).map_err(|_| unavailable())?;
    let mut stdin = child.stdin.take().ok_or_else(unavailable)?;
    stdin.write_all(&data).await.map_err(|_| unavailable())?;
    drop(stdin);
    let output = child.wait_with_output().await.map_err(|_| unavailable())?;
    if !output.status.success() {
        return Err(unavailable());
    }
    let value: Value = serde_json::from_slice(&output.stdout).map_err(|_| unavailable())?;
    if value.get("error").is_some() {
        return Err(unavailable());
    }
    Ok(value)
}

pub async fn call(input: Value) -> Result<Value, ProxyError> {
    let operation = async {
        let (binary, worker) = installation()?;
        run_codec(binary, worker, input).await
    };
    tokio::time::timeout(Duration::from_secs(20), operation)
        .await
        .map_err(|_| unavailable())?
}
pub async fn check() -> Result<(), ProxyError> {
    call(json!({"operation":"check"})).await.map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn missing_binary_fails_closed_with_sanitized_error() {
        let temp = tempfile::tempdir().expect("tempdir");
        let missing_bin = temp.path().join("missing-qoder-binary");
        let missing_worker = temp.path().join("missing-worker.mjs");
        let err = run_codec(
            missing_bin.clone(),
            missing_worker,
            json!({"operation": "check"}),
        )
        .await
        .expect_err("missing binary must fail closed");
        let message = err.to_string();
        assert!(message.contains("Qoder CN codec is unavailable"));
        assert!(!message.contains(&missing_bin.to_string_lossy().to_string()));
    }

    #[cfg(target_os = "macos")]
    #[tokio::test]
    #[ignore = "opt-in: requires a locally installed Qoder CN app on macOS"]
    async fn qoder_runtime_does_not_trust_an_uninstalled_synthetic_root() {
        installation().expect("installed Qoder CN.app");
        let temp = tempfile::tempdir().expect("directory");
        let certificate = crate::services::qoder_certificate::create_at(temp.path().join("cert"))
            .expect("synthetic certificate");
        let result = call(json!({"operation": "trust", "ca": certificate.pem}))
            .await
            .expect("runtime trust probe");
        assert_eq!(result, json!({"trusted": false}));
    }

    #[cfg(target_os = "macos")]
    #[tokio::test]
    #[ignore = "opt-in: requires a supported locally installed Qoder CN SDK on macOS"]
    async fn qoder_installed_runtime_decodes_redacts_and_resigns_large_native_payload() {
        installation().expect("installed Qoder CN.app");
        check().await.expect("supported installed SDK");
        let headers = json!({"authorization":format!("Bearer test.{}.test",base64::Engine::encode(&base64::engine::general_purpose::URL_SAFE_NO_PAD,br#"{"info":"synthetic-user-info"}"#)),"cosy-machineid":"synthetic-machine","cosy-version":"test","cosy-user":"synthetic-user","cosy-key":"synthetic-key"});
        let text = format!(
            "{}-----BEGIN RSA PRIVATE KEY-----\n1234556\n-----END RSA PRIVATE KEY-----",
            "SYNTHETIC ".repeat(20000)
        );
        let body = json!({"session_id":"synthetic-session","model_config":{"key":"test","source":"system"},"chat_context":{"text":text,"extra":{"originalContent":text}},"messages":[{"role":"user","contents":[{"type":"text","text":text}]}],"future":{"keep":true},"tools":[{"name":"synthetic_tool"}],"parameters":{"temperature":0.2}});
        let encoded = call(json!({"operation":"encode","body":body,"headers":headers}))
            .await
            .expect("encode");
        let decoded = call(json!({"operation":"decode","body":encoded["body"]}))
            .await
            .expect("decode");
        assert_eq!(decoded["body"], body);
        let mut changed = decoded["body"].clone();
        let result = crate::proxy::security::SecurityAuditEngine::inspect_and_redact_with_runtime(
            &mut changed,
            &Default::default(),
        );
        assert!(!result.blocked);
        assert!(!changed.to_string().contains("1234556"));
        assert_eq!(changed["tools"], body["tools"]);
        assert_eq!(changed["future"], body["future"]);
        let resigned = call(json!({"operation":"encode","body":changed,"headers":headers}))
            .await
            .expect("resign");
        let final_body = call(json!({"operation":"decode","body":resigned["body"]}))
            .await
            .expect("decode edited");
        assert_eq!(final_body["body"], changed);
    }
}

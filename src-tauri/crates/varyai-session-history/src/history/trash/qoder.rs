//! Qoder's native catalog and displayed messages outlive its execution journal.
//! Native deletion is currently disabled (VaryAI-only cleanup); this module is
//! retained so legacy recycle-bin manifests continue to deserialize cleanly.
#![allow(dead_code)]
use super::*;
use rusqlite::OptionalExtension;
use serde_json::{json, Value};
use std::time::Duration;

const UNAVAILABLE: &str = "sessionHistory.qoderNativeUnavailable";
const SCRIPT: &str = include_str!("../../../../../resources/qoder-history.js");

#[derive(Serialize, Deserialize)]
pub(crate) struct Native {
    id: String,
    cwd: String,
    data_dir: PathBuf,
}

fn profiles() -> Vec<PathBuf> {
    #[cfg(target_os = "macos")]
    let bases = vec![varyai_backend::config::get_home_dir().join("Library/Application Support")];
    #[cfg(windows)]
    let bases: Vec<_> = [dirs::data_dir(), dirs::data_local_dir()]
        .into_iter()
        .flatten()
        .collect();
    #[cfg(not(any(target_os = "macos", windows)))]
    let bases: Vec<PathBuf> = vec![];
    bases
        .into_iter()
        .map(|p| p.join("com.qodercn.app.stable"))
        .collect()
}

#[cfg(test)]
thread_local! { static FIXTURE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) }; }
#[cfg(test)]
pub(super) fn with_fixture<T>(f: impl FnOnce() -> T) -> T {
    struct Reset;
    impl Drop for Reset {
        fn drop(&mut self) {
            FIXTURE.with(|v| v.set(false));
        }
    }
    FIXTURE.with(|v| v.set(true));
    let _reset = Reset;
    f()
}

pub(super) fn capture(root: &Path, id: &str, cwd: &str) -> Result<Native> {
    #[cfg(test)]
    if FIXTURE.with(|v| v.get()) {
        return Ok(Native {
            id: id.into(),
            cwd: cwd.into(),
            data_dir: root.into(),
        });
    }
    // This inventory identity is domestic only. A custom or international root
    // must not accidentally invoke the installed domestic application's catalog.
    let expected = varyai_backend::config::get_home_dir()
        .join(".qoder-cn")
        .canonicalize()
        .map_err(|_| UNAVAILABLE)?;
    if !canonical_id(id)
        || !Path::new(cwd).is_absolute()
        || root.canonicalize().map_err(|_| UNAVAILABLE)? != expected
    {
        return Err(UNAVAILABLE);
    }
    let data_dir = profiles()
        .into_iter()
        .find(|p| p.join("main.sqlite").is_file())
        .ok_or(UNAVAILABLE)?;
    let db = metadata_db::Database::open(&data_dir.join("main.sqlite")).map_err(|_| UNAVAILABLE)?;
    let native_cwd = db.conn.query_row(
        "SELECT cwd FROM chat_sessions WHERE session_id=?1 AND execution_kind='local' AND deleted_at IS NULL",
        [id], |row| row.get::<_, String>(0),
    ).optional().map_err(|_| UNAVAILABLE)?.ok_or(UNAVAILABLE)?;
    if Path::new(&native_cwd) != Path::new(cwd) {
        return Err(STALE);
    }
    Ok(Native {
        id: id.into(),
        cwd: cwd.into(),
        data_dir,
    })
}

impl Native {
    pub(super) fn run(&self, operation: &str, allow_missing: bool) -> Result<()> {
        #[cfg(test)]
        if FIXTURE.with(|v| v.get()) {
            return Ok(());
        }
        tauri::async_runtime::block_on(async {
            tokio::time::timeout(
                Duration::from_secs(25),
                self.invoke(operation, allow_missing),
            )
            .await
            .map_err(|_| UNAVAILABLE)?
        })
    }
    async fn invoke(&self, operation: &str, allow_missing: bool) -> Result<()> {
        #[cfg(any(target_os = "macos", windows))]
        let pid = varyai_backend::services::agent_connections::desktop::running_pid("qoder")
            .map_err(|_| UNAVAILABLE)?
            .ok_or(UNAVAILABLE)?;
        #[cfg(not(any(target_os = "macos", windows)))]
        let pid = 0;
        if !profiles().contains(&self.data_dir) || !canonical_id(&self.id) {
            return Err(STALE);
        }
        let endpoint = workbuddy::discover_in(&[self.data_dir.join("DevToolsActivePort")], pid)
            .await
            .map_err(|_| UNAVAILABLE)?;
        let (mut socket, _) = tokio_tungstenite::connect_async(endpoint)
            .await
            .map_err(|_| UNAVAILABLE)?;
        let mut next = 0;
        let rpc = varyai_ops::services::doubao_checkin::rpc;
        let targets = rpc(&mut socket, &mut next, None, "Target.getTargets", json!({}))
            .await
            .map_err(|_| UNAVAILABLE)?;
        let input = json!({"id":self.id,"cwd":self.cwd,"dataDir":self.data_dir,"operation":operation,"allowMissing":allow_missing});
        for page in targets["targetInfos"]
            .as_array()
            .ok_or(UNAVAILABLE)?
            .iter()
            .filter(|p| {
                p["type"] == "page"
                    && p["url"]
                        .as_str()
                        .is_some_and(|u| u.starts_with("qoder-cn-app://"))
            })
            .take(16)
        {
            let id = page["targetId"].as_str().ok_or(UNAVAILABLE)?;
            let attached = rpc(
                &mut socket,
                &mut next,
                None,
                "Target.attachToTarget",
                json!({"targetId":id,"flatten":true}),
            )
            .await
            .map_err(|_| UNAVAILABLE)?;
            let session = attached["sessionId"].as_str().ok_or(UNAVAILABLE)?;
            let response = rpc(&mut socket, &mut next, Some(session), "Runtime.evaluate", json!({"expression":format!("({SCRIPT})({input})"),"returnByValue":true,"awaitPromise":true})).await;
            let _ = rpc(
                &mut socket,
                &mut next,
                None,
                "Target.detachFromTarget",
                json!({"sessionId":session}),
            )
            .await;
            let value: Value = response
                .map_err(|_| UNAVAILABLE)?
                .pointer("/result/value")
                .cloned()
                .ok_or(UNAVAILABLE)?;
            match value["outcome"].as_str() {
                Some("ok") => {
                    let _ = socket.close(None).await;
                    return Ok(());
                }
                Some("active") => return Err("sessionHistory.nativeActive"),
                _ => (),
            }
        }
        let _ = socket.close(None).await;
        Err(UNAVAILABLE)
    }
}

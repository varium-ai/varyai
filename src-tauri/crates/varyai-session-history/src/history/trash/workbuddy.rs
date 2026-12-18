//! Edition-bound native WorkBuddy archive/restore/delete; no direct lifecycle writes.
//! Native deletion is currently disabled (VaryAI-only cleanup); this module is
//! retained so legacy recycle-bin manifests continue to deserialize cleanly.
#![allow(dead_code)]
use super::*;
use rusqlite::OptionalExtension;
use serde_json::{json, Value};
use std::time::Duration;

const UNAVAILABLE: &str = "sessionHistory.workbuddyNativeUnavailable";
const SCRIPT: &str = include_str!("../../../../../resources/workbuddy-history.js");

#[derive(Serialize, Deserialize)]
pub(crate) struct Native {
    id: String,
    owner: String,
    created: i64,
    cwd: String,
    was_archived: bool,
    // Older receipts archived the conversation through the desktop bridge.
    #[serde(default)]
    pub(super) deferred: bool,
}

pub(super) fn capture(root: &Path, id: &str) -> Result<Native> {
    capture_session(root, id, false)
}

fn capture_session(root: &Path, id: &str, require_idle: bool) -> Result<Native> {
    let db = metadata_db::Database::open(&root.join("workbuddy.db"))?;
    let row = db
        .conn
        .query_row(
            "SELECT user_id,created_at,cwd,status,deleted_at,transport FROM sessions WHERE id=?1",
            [id],
            |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, i64>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, String>(3)?,
                    row.get::<_, Option<i64>>(4)?,
                    row.get::<_, String>(5)?,
                ))
            },
        )
        .optional()
        .map_err(|_| UNAVAILABLE)?
        .ok_or(STALE)?;
    if row.0.is_empty() || row.1 <= 0 || row.4.is_some_and(|v| v >= 0) || row.5 != "local" {
        return Err(UNAVAILABLE);
    }
    if require_idle
        && matches!(
            row.3.as_str(),
            "working" | "running" | "planning" | "pending" | "in_progress"
        )
    {
        return Err("sessionHistory.nativeActive");
    }
    Ok(Native {
        id: id.into(),
        owner: row.0,
        created: row.1,
        cwd: row.2,
        was_archived: row.3 == "archived",
        deferred: true,
    })
}

fn port_paths(agent: Agent, root: &Path) -> Result<Vec<PathBuf>> {
    let name = match agent {
        Agent::Workbuddy => "WorkBuddy",
        Agent::WorkbuddyAi => "WorkBuddy AI",
        _ => return Err(STALE),
    };
    #[cfg(target_os = "macos")]
    let bases = vec![varyai_backend::config::get_home_dir().join("Library/Application Support")];
    #[cfg(windows)]
    let bases: Vec<_> = [dirs::data_dir(), dirs::data_local_dir()]
        .into_iter()
        .flatten()
        .collect();
    #[cfg(not(any(target_os = "macos", windows)))]
    let bases: Vec<PathBuf> = Vec::new();
    // Current clients place Electron's session profile beneath the selected
    // edition's config root, including custom roots on macOS and Windows.
    let mut paths = vec![root.join("app/session/DevToolsActivePort")];
    paths.extend(bases.into_iter().flat_map(|base| {
        [
            base.join(name).join("DevToolsActivePort"),
            base.join(name).join("User Data/DevToolsActivePort"),
        ]
    }));
    Ok(paths)
}

fn parse_endpoint(text: &str) -> Option<String> {
    let mut lines = text.lines();
    let port: u16 = lines.next()?.parse().ok()?;
    let path = lines.next()?;
    (port > 0
        && path.starts_with("/devtools/browser/")
        && path.len() > 18
        && path
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"/-".contains(&c)))
    .then(|| format!("ws://127.0.0.1:{port}{path}"))
}

fn failed(agent: Agent, stage: &'static str) -> &'static str {
    log::warn!(
        "[WorkBuddyHistory] app={} stage={stage} outcome=failed",
        agent.gateway_id()
    );
    UNAVAILABLE
}

async fn endpoint(agent: Agent, root: &Path) -> Result<String> {
    #[cfg(any(target_os = "macos", windows))]
    let expected_pid =
        varyai_backend::services::agent_connections::desktop::running_pid(agent.gateway_id())
            .map_err(|_| failed(agent, "process_probe"))?
            .ok_or_else(|| failed(agent, "process_missing"))?;
    #[cfg(not(any(target_os = "macos", windows)))]
    let expected_pid: u32 = 0;
    discover_in(&port_paths(agent, root)?, expected_pid)
        .await
        .map_err(|_| failed(agent, "endpoint"))
}

pub(super) async fn discover_in(paths: &[PathBuf], expected_pid: u32) -> Result<String> {
    let client = reqwest::Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(2))
        .build()
        .map_err(|_| UNAVAILABLE)?;
    for path in paths {
        let Ok(meta) = tokio::fs::symlink_metadata(path).await else {
            continue;
        };
        if !meta.is_file() || meta.len() > 512 {
            continue;
        }
        let Ok(source) = tokio::fs::read_to_string(path).await else {
            continue;
        };
        let Some(endpoint) = parse_endpoint(&source) else {
            continue;
        };
        let port = url::Url::parse(&endpoint)
            .map_err(|_| UNAVAILABLE)?
            .port()
            .ok_or(UNAVAILABLE)?;
        let Ok(response) = client
            .get(format!("http://127.0.0.1:{port}/json/version"))
            .send()
            .await
        else {
            continue;
        };
        let Ok(response) = response.error_for_status() else {
            continue;
        };
        let Ok(value) = response.json::<Value>().await else {
            continue;
        };
        if value["webSocketDebuggerUrl"] == endpoint {
            let (mut socket, _) = tokio_tungstenite::connect_async(&endpoint)
                .await
                .map_err(|_| UNAVAILABLE)?;
            let mut next = 0;
            let info = varyai_ops::services::doubao_checkin::rpc(
                &mut socket,
                &mut next,
                None,
                "SystemInfo.getProcessInfo",
                json!({}),
            )
            .await;
            let _ = socket.close(None).await;
            let verified = info
                .ok()
                .and_then(|v| v["processInfo"].as_array().cloned())
                .is_some_and(|rows| {
                    rows.iter().any(|row| {
                        row["type"] == "browser"
                            && row["id"].as_u64() == Some(u64::from(expected_pid))
                    })
                });
            if verified {
                return Ok(endpoint);
            }
        }
    }
    Err(UNAVAILABLE)
}

async fn evaluate(endpoint: &str, input: &Value) -> Result<Value> {
    let (mut socket, _) = tokio_tungstenite::connect_async(endpoint)
        .await
        .map_err(|_| UNAVAILABLE)?;
    let mut next = 0;
    let rpc = varyai_ops::services::doubao_checkin::rpc;
    let targets = rpc(&mut socket, &mut next, None, "Target.getTargets", json!({}))
        .await
        .map_err(|_| UNAVAILABLE)?;
    // Probe only main app pages. The script independently binds the profile and account.
    let pages = targets["targetInfos"].as_array().ok_or(UNAVAILABLE)?;
    for page in pages.iter().filter(|p| p["type"] == "page").take(16) {
        let Some(id) = page["targetId"].as_str() else {
            continue;
        };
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
        let probe = rpc(&mut socket, &mut next, Some(session), "Runtime.evaluate", json!({"expression":"typeof globalThis.__wbInvoke === 'function' && globalThis.workbuddyDesktop?.configDir","returnByValue":true})).await;
        let same = probe
            .ok()
            .and_then(|v| {
                v.pointer("/result/value")
                    .and_then(Value::as_str)
                    .map(str::to_owned)
            })
            .is_some_and(|p| {
                Path::new(&p)
                    .canonicalize()
                    .ok()
                    .zip(
                        Path::new(input["root"].as_str().unwrap_or(""))
                            .canonicalize()
                            .ok(),
                    )
                    .is_some_and(|(a, b)| a == b)
            });
        let result = if same {
            Some(rpc(&mut socket, &mut next, Some(session), "Runtime.evaluate", json!({"expression":format!("({SCRIPT})({input})"),"returnByValue":true,"awaitPromise":true})).await)
        } else {
            None
        };
        let _ = rpc(
            &mut socket,
            &mut next,
            None,
            "Target.detachFromTarget",
            json!({"sessionId":session}),
        )
        .await;
        if let Some(value) = result {
            let _ = socket.close(None).await;
            return value
                .map_err(|_| UNAVAILABLE)?
                .pointer("/result/value")
                .cloned()
                .ok_or(UNAVAILABLE);
        }
    }
    let _ = socket.close(None).await;
    Err(UNAVAILABLE)
}

#[cfg(any(test, feature = "test-support"))]
thread_local! { static TEST_NATIVE: std::cell::RefCell<Option<Box<dyn Fn(&Value) -> Result<Value>>>> = const { std::cell::RefCell::new(None) }; }

#[cfg(any(test, feature = "test-support"))]
pub(in crate::history) fn with_native<T>(
    native: impl Fn(&Value) -> Result<Value> + 'static,
    f: impl FnOnce() -> T,
) -> T {
    struct Reset;
    impl Drop for Reset {
        fn drop(&mut self) {
            TEST_NATIVE.with(|v| *v.borrow_mut() = None);
        }
    }
    TEST_NATIVE.with(|v| *v.borrow_mut() = Some(Box::new(native)));
    let _reset = Reset;
    f()
}

impl Native {
    pub(super) fn legacy_token(&self, key: &str, deleted_at: u64) -> Result<String> {
        // Bind the confirmation to the identity shown in the bin, including the original move.
        if self.created / 1000 > deleted_at as i64 {
            return Err(STALE);
        }
        let bytes = serde_json::to_vec(&(key, self)).map_err(|_| FAILED)?;
        Ok(digest(&bytes))
    }

    fn verify(&self, root: &Path, operation: &str) -> Result<()> {
        let db = metadata_db::Database::open(&root.join("workbuddy.db"))?;
        let row = db.conn.query_row("SELECT user_id,created_at,cwd,status,deleted_at,transport FROM sessions WHERE id=?1", [&self.id], |r| Ok((r.get::<_,String>(0)?,r.get::<_,i64>(1)?,r.get::<_,String>(2)?,r.get::<_,String>(3)?,r.get::<_,Option<i64>>(4)?,r.get::<_,String>(5)?))).optional().map_err(|_| UNAVAILABLE)?;
        let Some(row) = row else {
            return if operation == "delete" {
                Ok(())
            } else {
                Err(STALE)
            };
        };
        if row.0 != self.owner || row.1 != self.created || row.2 != self.cwd || row.5 != "local" {
            return Err(STALE);
        }
        let deleted = row.4.is_some_and(|v| v >= 0);
        let valid = match operation {
            "delete" => deleted,
            "archive" => !deleted && row.3 == "archived",
            "restore" => !deleted && row.3 != "archived",
            "probe" => !deleted,
            _ => false,
        };
        if valid {
            Ok(())
        } else {
            Err(UNAVAILABLE)
        }
    }
    pub(super) fn run(
        &self,
        agent: Agent,
        root: &Path,
        operation: &str,
        allow_missing: bool,
    ) -> Result<()> {
        if self.deferred && operation == "delete" && !allow_missing {
            let current = capture_session(root, &self.id, true)?;
            if current.owner != self.owner
                || current.created != self.created
                || current.cwd != self.cwd
            {
                return Err(STALE);
            }
        }
        let input = json!({"edition":agent.gateway_id(),"root":root,"id":self.id,"owner":self.owner,
            "created":self.created,"cwd":self.cwd,"operation":operation,"allowMissing":allow_missing});
        #[cfg(any(test, feature = "test-support"))]
        if let Some(result) = TEST_NATIVE.with(|v| v.borrow().as_ref().map(|f| f(&input))) {
            return result.and_then(|v| {
                if v["outcome"] == "ok" {
                    self.verify(root, operation)
                } else {
                    Err(UNAVAILABLE)
                }
            });
        }
        tauri::async_runtime::block_on(async {
            tokio::time::timeout(Duration::from_secs(25), async {
                let endpoint = endpoint(agent, root).await?;
                let value = evaluate(&endpoint, &input)
                    .await
                    .map_err(|_| failed(agent, "bridge"))?;
                match value["outcome"].as_str() {
                    Some("ok") => Ok(()),
                    Some("active") => Err("sessionHistory.nativeActive"),
                    _ => Err(failed(agent, "native_operation")),
                }
            })
            .await
            .map_err(|_| failed(agent, "timeout"))?
        })?;
        self.verify(root, operation).inspect_err(|_| {
            failed(agent, "verify");
        })
    }
    pub(super) fn restore(&self, agent: Agent, root: &Path) -> Result<()> {
        if self.deferred {
            return Ok(());
        }
        self.run(
            agent,
            root,
            if self.was_archived {
                "archive"
            } else {
                "restore"
            },
            false,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use futures::{SinkExt, StreamExt};
    #[test]
    fn discovery_includes_the_selected_editions_native_session_profile() {
        for (agent, folder) in [
            (Agent::Workbuddy, ".workbuddy"),
            (Agent::WorkbuddyAi, ".workbuddy-ai"),
        ] {
            let root = PathBuf::from("/synthetic").join(folder);
            let paths = port_paths(agent, &root).unwrap();
            assert_eq!(paths[0], root.join("app/session/DevToolsActivePort"));
            assert!(paths.iter().all(|path| !path.to_string_lossy().contains(
                if agent == Agent::Workbuddy {
                    ".workbuddy-ai/"
                } else {
                    ".workbuddy/"
                }
            )));
        }
    }
    #[tokio::test]
    async fn discovery_requires_the_selected_native_process() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let endpoint = format!("ws://{address}/devtools/browser/synthetic");
        let url = endpoint.clone();
        let server = tokio::spawn(async move {
            for _ in 0..2 {
                let (mut stream, _) = listener.accept().await.unwrap();
                let mut request = Vec::new();
                loop {
                    let mut byte = [0];
                    tokio::io::AsyncReadExt::read_exact(&mut stream, &mut byte)
                        .await
                        .unwrap();
                    request.push(byte[0]);
                    if request.ends_with(b"\r\n\r\n") {
                        break;
                    }
                }
                let body = json!({"webSocketDebuggerUrl":url}).to_string();
                tokio::io::AsyncWriteExt::write_all(
                    &mut stream,
                    format!(
                        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    )
                    .as_bytes(),
                )
                .await
                .unwrap();
                drop(stream);
                let (stream, _) = listener.accept().await.unwrap();
                let mut socket = tokio_tungstenite::accept_async(stream).await.unwrap();
                let message = socket.next().await.unwrap().unwrap();
                let value: Value = serde_json::from_str(message.to_text().unwrap()).unwrap();
                assert_eq!(value["method"], "SystemInfo.getProcessInfo");
                socket.send(tokio_tungstenite::tungstenite::Message::Text(json!({"id":value["id"],"result":{"processInfo":[{"type":"browser","id":12345}]}}).to_string().into())).await.unwrap();
            }
        });
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("DevToolsActivePort");
        fs::write(
            &path,
            format!("{}\n/devtools/browser/synthetic\n", address.port()),
        )
        .unwrap();
        assert_eq!(
            discover_in(std::slice::from_ref(&path), 12345)
                .await
                .unwrap(),
            endpoint
        );
        assert!(discover_in(&[path], 54321).await.is_err());
        server.await.unwrap();
    }
    #[test]
    fn endpoint_parser_rejects_remote_and_malformed_discovery() {
        assert_eq!(
            parse_endpoint("12345\n/devtools/browser/synthetic\n"),
            Some("ws://127.0.0.1:12345/devtools/browser/synthetic".into())
        );
        for input in [
            "0\n/devtools/browser/a",
            "123\nws://remote/",
            "123\n/devtools/browser/../a",
            "123\n/devtools/browser/",
        ] {
            assert!(parse_endpoint(input).is_none());
        }
    }
    #[test]
    fn native_capture_requires_owned_local_schema_and_preserves_bytes() {
        for agent in [Agent::Workbuddy, Agent::WorkbuddyAi] {
            let tmp = tempfile::tempdir().unwrap();
            let root = tmp.path().canonicalize().unwrap();
            let path = root.join("workbuddy.db");
            let db = rusqlite::Connection::open(&path).unwrap();
            db.execute_batch("CREATE TABLE sessions(id TEXT PRIMARY KEY,user_id TEXT,created_at INTEGER,cwd TEXT,status TEXT,deleted_at INTEGER,transport TEXT); INSERT INTO sessions VALUES('one','owner',1000,'/synthetic','active',NULL,'local');").unwrap();
            assert!(capture(&root, "one").is_ok(), "{agent:?}");
            for sql in [
                "UPDATE sessions SET transport='cloud'",
                "UPDATE sessions SET transport='local',deleted_at=123",
                "UPDATE sessions SET deleted_at=NULL,user_id=''",
            ] {
                db.execute_batch(sql).unwrap();
                assert!(capture(&root, "one").is_err());
            }
            db.execute_batch("UPDATE sessions SET user_id='owner',status='working'")
                .unwrap();
            let pending = capture(&root, "one").unwrap();
            assert_eq!(
                pending.run(agent, &root, "delete", false),
                Err("sessionHistory.nativeActive")
            );
        }
    }
}

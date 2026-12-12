//! Doubao Work's native Chromium connection, independent of other clients.
mod report_transport;
mod restoration;
mod tool_reports;
mod tool_risk;
use base64::Engine;
use futures::{SinkExt, StreamExt};
use serde_json::{json, Value};
use std::{
    collections::{HashMap, HashSet},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    time::Duration,
};
use tokio::{
    sync::{watch, Mutex},
    task::JoinHandle,
};
use tokio_tungstenite::tungstenite::Message;

pub(crate) const ENABLED_KEY: &str = "doubaowork_audit_enabled";
pub(crate) const CONSENT_KEY: &str = "doubaowork_local_connection_consent";
const COMPLETION: &str = "https://www.doubao.com/chat/completion*";

#[derive(Default)]
pub(crate) struct Manager {
    worker: Mutex<Option<(watch::Sender<bool>, JoinHandle<()>)>>,
    connected: Arc<AtomicBool>,
}
impl Manager {
    pub fn active(&self) -> bool {
        self.connected.load(Ordering::Acquire)
    }
    pub async fn enable(&self) {
        let mut worker = self.worker.lock().await;
        if worker.as_ref().is_some_and(|(_, task)| !task.is_finished()) {
            return;
        }
        let (tx, mut stop) = watch::channel(false);
        let active = self.connected.clone();
        let task = tokio::spawn(async move {
            let legacy = Arc::new(AtomicBool::new(false));
            let mut tools = tokio::spawn(tool_risk::run(stop.clone(), legacy.clone()));
            let mut reports = tokio::spawn(report_transport::run(stop.clone(), legacy));
            loop {
                if *stop.borrow() {
                    break;
                }
                if let Some(endpoint) = discover().await {
                    let _ = connect(&endpoint, stop.clone(), &active).await;
                }
                active.store(false, Ordering::Release);
                tokio::select! {
                    _ = stop.changed() => break,
                    _ = tokio::time::sleep(Duration::from_secs(1)) => {}
                }
            }
            active.store(false, Ordering::Release);
            if tokio::time::timeout(Duration::from_secs(3), &mut tools)
                .await
                .is_err()
            {
                tools.abort();
            }
            if tokio::time::timeout(Duration::from_secs(3), &mut reports)
                .await
                .is_err()
            {
                reports.abort();
            }
        });
        *worker = Some((tx, task));
    }
    pub async fn disable(&self) {
        let mut worker = self.worker.lock().await;
        if let Some((stop, mut task)) = worker.take() {
            let _ = stop.send(true);
            if tokio::time::timeout(Duration::from_secs(4), &mut task)
                .await
                .is_err()
            {
                task.abort();
            }
        }
        self.connected.store(false, Ordering::Release);
    }
}

#[cfg(any(target_os = "windows", test))]
fn windows_port_files(
    local: Option<&std::path::Path>,
    roaming: Option<&std::path::Path>,
) -> Vec<std::path::PathBuf> {
    let mut paths = Vec::new();
    if let Some(local) = local {
        paths.push(
            local
                .join("DoubaoWork")
                .join("User Data")
                .join("DevToolsActivePort"),
        );
        paths.push(local.join("DoubaoWork").join("DevToolsActivePort"));
    }
    if let Some(roaming) = roaming {
        paths.push(roaming.join("DoubaoWork").join("DevToolsActivePort"));
        paths.push(
            roaming
                .join("DoubaoWork")
                .join("User Data")
                .join("DevToolsActivePort"),
        );
    }
    paths
}

fn port_files() -> Vec<std::path::PathBuf> {
    #[cfg(target_os = "macos")]
    {
        dirs::home_dir()
            .map(
                |home| vec![home.join("Library/Application Support/DoubaoWork/DevToolsActivePort")],
            )
            .unwrap_or_default()
    }
    #[cfg(target_os = "windows")]
    {
        windows_port_files(
            dirs::data_local_dir().as_deref(),
            dirs::data_dir().as_deref(),
        )
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        Vec::new()
    }
}
fn browser_endpoint(source: &str) -> Option<String> {
    let mut lines = source.lines();
    let port: u16 = lines.next()?.parse().ok()?;
    let path = lines.next()?;
    if port == 0
        || !path.starts_with("/devtools/browser/")
        || path[18..].is_empty()
        || path
            .chars()
            .any(|c| !(c.is_ascii_alphanumeric() || "/-".contains(c)))
    {
        return None;
    }
    Some(format!("ws://127.0.0.1:{port}{path}"))
}
async fn discover_in(paths: &[std::path::PathBuf]) -> Option<String> {
    let mut candidates = Vec::new();
    for (index, path) in paths.iter().enumerate() {
        let Ok(metadata) = tokio::fs::symlink_metadata(path).await else {
            continue;
        };
        if !metadata.is_file() {
            continue;
        }
        let Ok(source) = tokio::fs::read_to_string(path).await else {
            continue;
        };
        let Some(endpoint) = browser_endpoint(&source) else {
            continue;
        };
        let modified = metadata.modified().ok();
        candidates.push((modified, index, endpoint));
    }
    if candidates.is_empty() {
        return None;
    }
    // Prefer the newest DevToolsActivePort while preserving deterministic priority on ties.
    candidates.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    // Never follow redirects, environment proxies, or a debugger URL supplied by another host.
    let client = reqwest::Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(1))
        .build()
        .ok()?;
    let mut seen = HashSet::new();
    for (_, _, endpoint) in candidates {
        if !seen.insert(endpoint.clone()) {
            continue;
        }
        let Some(port) = url::Url::parse(&endpoint).ok().and_then(|u| u.port()) else {
            continue;
        };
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
        let Ok(version) = response.json::<Value>().await else {
            continue;
        };
        if version["webSocketDebuggerUrl"].as_str() == Some(endpoint.as_str()) {
            return Some(endpoint);
        }
    }
    None
}
pub(crate) async fn discover() -> Option<String> {
    discover_in(&port_files()).await
}

#[cfg(any(target_os = "macos", target_os = "windows", test))]
fn launch_with(
    installed: impl FnOnce() -> bool,
    restart: impl FnOnce() -> Result<(), String>,
) -> Result<(), String> {
    if !installed() {
        return Err("homeAudit.doubaoNotInstalled".into());
    }
    restart().map_err(|_| "homeAudit.doubaoLaunchFailed".into())
}

/// Explicit user action: open or restart the verified client in audit mode.
pub(crate) fn launch() -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        launch_with(
            || crate::commands::find_agent_desktop_bundle("doubaowork").is_some(),
            || crate::services::agent_connections::desktop::restart_manual("doubaowork"),
        )
    }
    #[cfg(target_os = "windows")]
    {
        launch_with(
            || crate::commands::is_windows_desktop_installed("doubaowork"),
            || crate::services::agent_connections::desktop::restart_manual("doubaowork"),
        )
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        Err("homeAudit.doubaoPlatform".into())
    }
}

fn text_envelope(native: &Value) -> (Value, Vec<String>) {
    let mut texts = Vec::new();
    let mut paths = Vec::new();
    if let Some(messages) = native["messages"].as_array() {
        for (i, message) in messages.iter().enumerate() {
            if let Some(blocks) = message["content_block"].as_array() {
                for (j, block) in blocks.iter().enumerate() {
                    if let Some(text) = block
                        .pointer("/content/text_block/text")
                        .and_then(Value::as_str)
                    {
                        texts.push(json!({"role":"user", "content":text}));
                        paths.push(format!(
                            "/messages/{i}/content_block/{j}/content/text_block/text"
                        ));
                    }
                }
            }
        }
    }
    let session = ["conversation_id", "local_conversation_id"]
        .iter()
        .filter_map(|key| native["client_meta"][key].as_str())
        .find(|id| {
            !id.is_empty()
                && *id != "0"
                && id.len() < 200
                && id
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || "_-".contains(c))
        })
        .map(|id| format!("doubaowork_{id}"));
    let mut envelope = json!({"messages": texts});
    if let Some(id) = session {
        envelope["metadata"] = json!({"session_id": id});
    }
    (envelope, paths)
}
fn apply_texts(native: &mut Value, envelope: &Value, paths: &[String]) {
    for (i, path) in paths.iter().enumerate() {
        if let (Some(target), Some(text)) = (
            native.pointer_mut(path),
            envelope["messages"][i]["content"].as_str(),
        ) {
            *target = Value::String(text.into());
        }
    }
}
fn audited_body(
    raw: &str,
) -> Result<
    (
        String,
        Option<crate::proxy::security::doubao_restoration::DoubaoTurn>,
    ),
    (),
> {
    let mut native: Value = serde_json::from_str(raw).map_err(|_| ())?;
    let (mut envelope, paths) = text_envelope(&native);
    if paths.is_empty() {
        return Ok((raw.into(), None));
    }
    let before = envelope.clone();
    let turn = crate::proxy::security::doubao_restoration::DoubaoTurn::prepare(&mut envelope)?;
    let body = if envelope == before {
        raw.to_owned()
    } else {
        apply_texts(&mut native, &envelope, &paths);
        serde_json::to_string(&native).map_err(|_| ())?
    };
    let turn = turn.reversible.then_some(turn);
    Ok((body, turn))
}

type Socket =
    tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>;
async fn command(
    socket: &mut Socket,
    next: &mut u64,
    session: Option<&str>,
    method: &str,
    params: Value,
) -> Result<u64, ()> {
    *next += 1;
    let mut value = json!({"id":*next,"method":method,"params":params});
    if let Some(session) = session {
        value["sessionId"] = session.into();
    }
    tokio::time::timeout(
        Duration::from_secs(2),
        socket.send(Message::Text(value.to_string().into())),
    )
    .await
    .map_err(|_| ())?
    .map_err(|_| ())?;
    Ok(*next)
}

struct RestoringResponse {
    session: String,
    request: String,
    turn: crate::proxy::security::doubao_restoration::DoubaoTurn,
    status: u64,
    headers: Value,
    stream: Option<String>,
    body: Vec<u8>,
    started: tokio::time::Instant,
}
async fn fail_restoration(socket: &mut Socket, next: &mut u64, response: &RestoringResponse) {
    if let Some(stream) = &response.stream {
        let _ = command(
            socket,
            next,
            Some(&response.session),
            "IO.close",
            json!({"handle":stream}),
        )
        .await;
    }
    let _ = command(
        socket,
        next,
        Some(&response.session),
        "Fetch.failRequest",
        json!({"requestId":response.request,"errorReason":"BlockedByClient"}),
    )
    .await;
}

async fn connect(
    endpoint: &str,
    mut stop: watch::Receiver<bool>,
    active: &AtomicBool,
) -> Result<(), ()> {
    let (mut socket, _) = tokio::time::timeout(
        Duration::from_secs(2),
        tokio_tungstenite::connect_async(endpoint),
    )
    .await
    .map_err(|_| ())?
    .map_err(|_| ())?;
    let mut next = 0;
    let mut turns: HashMap<
        (String, String),
        (
            crate::proxy::security::doubao_restoration::DoubaoTurn,
            tokio::time::Instant,
        ),
    > = HashMap::new();
    let mut responses = HashMap::<u64, RestoringResponse>::new();
    let mut sessions = HashSet::<String>::new();
    let mut ready = HashSet::<String>::new();
    let mut pending = HashMap::<u64, (String, tokio::time::Instant)>::new();
    let setup = command(&mut socket, &mut next, None, "Target.setAutoAttach", json!({"autoAttach":true,"waitForDebuggerOnStart":true,"flatten":true,"filter":[{"type":"page"},{"exclude":true}]})).await?;
    pending.insert(setup, (String::new(), tokio::time::Instant::now()));
    let mut watchdog = tokio::time::interval(Duration::from_secs(1));
    let result = loop {
        let item = tokio::select! {
            _ = stop.changed() => break Ok(()),
            _ = watchdog.tick() => {
                let expired_turns: Vec<_> = turns.iter().filter(|(_, (_, at))| at.elapsed() > Duration::from_secs(600)).map(|(key, _)| key.clone()).collect();
                for (session, request) in expired_turns { turns.remove(&(session.clone(), request.clone())); let _ = command(&mut socket, &mut next, Some(&session), "Fetch.failRequest", json!({"requestId":request,"errorReason":"BlockedByClient"})).await; }
                let expired: Vec<_> = responses.iter().filter(|(_, response)| response.started.elapsed() > Duration::from_secs(600)).map(|(id, _)| *id).collect();
                for id in expired { if let Some(response) = responses.remove(&id) { fail_restoration(&mut socket, &mut next, &response).await; } }
                if pending.values().any(|(_, at)| at.elapsed() > Duration::from_secs(5)) { break Err(()); }
                continue;
            }
            value = socket.next() => value,
        };
        let Some(Ok(message)) = item else {
            break Err(());
        };
        if let Message::Ping(data) = message {
            if socket.send(Message::Pong(data)).await.is_err() {
                break Err(());
            }
            continue;
        }
        let Message::Text(text) = message else {
            continue;
        };
        let Ok(value) = serde_json::from_str::<Value>(&text) else {
            continue;
        };
        if let Some(id) = value["id"].as_u64() {
            if let Some(mut response) = responses.remove(&id) {
                let result = &value["result"];
                if value.get("error").is_some() {
                    fail_restoration(&mut socket, &mut next, &response).await;
                    continue;
                }
                if response.stream.is_none() {
                    let Some(stream) = result["stream"].as_str() else {
                        fail_restoration(&mut socket, &mut next, &response).await;
                        continue;
                    };
                    response.stream = Some(stream.to_owned());
                } else {
                    let bytes = if result["base64Encoded"] == true {
                        result["data"]
                            .as_str()
                            .and_then(|s| base64::engine::general_purpose::STANDARD.decode(s).ok())
                    } else {
                        result["data"].as_str().map(|s| s.as_bytes().to_vec())
                    };
                    let Some(bytes) = bytes.filter(|bytes| {
                        response.body.len().saturating_add(bytes.len()) <= restoration::MAX_BODY
                    }) else {
                        fail_restoration(&mut socket, &mut next, &response).await;
                        continue;
                    };
                    response.body.extend_from_slice(&bytes);
                    if result["eof"] == true {
                        let restored = std::str::from_utf8(&response.body)
                            .map_err(|_| ())
                            .and_then(|body| restoration::restore_sse(body, &response.turn));
                        match restored {
                            Ok(body) => {
                                if let Some(stream) = &response.stream {
                                    let _ = command(
                                        &mut socket,
                                        &mut next,
                                        Some(&response.session),
                                        "IO.close",
                                        json!({"handle":stream}),
                                    )
                                    .await;
                                }
                                let headers: Vec<_> = response
                                    .headers
                                    .as_array()
                                    .into_iter()
                                    .flatten()
                                    .filter(|header| {
                                        !header["name"].as_str().is_some_and(|name| {
                                            [
                                                "content-length",
                                                "content-encoding",
                                                "transfer-encoding",
                                            ]
                                            .iter()
                                            .any(|removed| name.eq_ignore_ascii_case(removed))
                                        })
                                    })
                                    .cloned()
                                    .collect();
                                let id = command(&mut socket, &mut next, Some(&response.session), "Fetch.fulfillRequest", json!({"requestId":response.request,"responseCode":response.status,"responseHeaders":headers,"body":base64::engine::general_purpose::STANDARD.encode(body)})).await?;
                                pending.insert(id, (String::new(), tokio::time::Instant::now()));
                            }
                            Err(()) => fail_restoration(&mut socket, &mut next, &response).await,
                        }
                        continue;
                    }
                }
                let id = command(
                    &mut socket,
                    &mut next,
                    Some(&response.session),
                    "IO.read",
                    json!({"handle":response.stream,"size":65536}),
                )
                .await?;
                responses.insert(id, response);
                continue;
            }
            if let Some((session, _)) = pending.remove(&id) {
                if value.get("error").is_some() {
                    break Err(());
                }
                if !session.is_empty() {
                    ready.insert(session);
                    active.store(true, Ordering::Release);
                }
            }
            continue;
        }
        let params = &value["params"];
        match value["method"].as_str() {
            Some("Target.attachedToTarget") => {
                let Some(session) = params["sessionId"].as_str() else {
                    continue;
                };
                sessions.insert(session.into());
                let id = command(
                    &mut socket,
                    &mut next,
                    Some(session),
                    "Fetch.enable",
                    json!({"patterns":[{"urlPattern":COMPLETION,"requestStage":"Request"}]}),
                )
                .await?;
                pending.insert(id, (session.into(), tokio::time::Instant::now()));
                command(
                    &mut socket,
                    &mut next,
                    Some(session),
                    "Runtime.runIfWaitingForDebugger",
                    json!({}),
                )
                .await?;
            }
            Some("Target.detachedFromTarget") => {
                if let Some(session) = params["sessionId"].as_str() {
                    turns.retain(|(owner, _), _| owner != session);
                    sessions.remove(session);
                    ready.remove(session);
                    active.store(!ready.is_empty(), Ordering::Release);
                }
            }
            Some("Fetch.requestPaused") => {
                let Some(session) = value["sessionId"].as_str() else {
                    continue;
                };
                let Some(request) = params["requestId"].as_str() else {
                    continue;
                };
                let key = (session.to_owned(), request.to_owned());
                if params.get("responseStatusCode").is_some()
                    || params.get("responseErrorReason").is_some()
                {
                    if let Some((turn, _)) = turns.remove(&key) {
                        let status = params["responseStatusCode"].as_u64().unwrap_or(0);
                        let headers = params["responseHeaders"].clone();
                        let sse = headers.as_array().is_some_and(|headers| {
                            headers.iter().any(|h| {
                                h["name"]
                                    .as_str()
                                    .is_some_and(|name| name.eq_ignore_ascii_case("content-type"))
                                    && h["value"].as_str().is_some_and(|v| {
                                        v.split(';').next().is_some_and(|mime| {
                                            mime.trim().eq_ignore_ascii_case("text/event-stream")
                                        })
                                    })
                            })
                        });
                        let response = RestoringResponse {
                            session: session.into(),
                            request: request.into(),
                            turn,
                            status,
                            headers,
                            stream: None,
                            body: Vec::new(),
                            started: tokio::time::Instant::now(),
                        };
                        if status != 200 {
                            // Official quota/auth errors contain no successful answer to restore.
                            let id = command(
                                &mut socket,
                                &mut next,
                                Some(session),
                                "Fetch.continueRequest",
                                json!({"requestId":request}),
                            )
                            .await?;
                            pending.insert(id, (String::new(), tokio::time::Instant::now()));
                        } else if !sse {
                            fail_restoration(&mut socket, &mut next, &response).await;
                        } else {
                            let id = command(
                                &mut socket,
                                &mut next,
                                Some(session),
                                "Fetch.takeResponseBodyAsStream",
                                json!({"requestId":request}),
                            )
                            .await?;
                            responses.insert(id, response);
                        }
                    } else {
                        let id = command(
                            &mut socket,
                            &mut next,
                            Some(session),
                            "Fetch.continueRequest",
                            json!({"requestId":request}),
                        )
                        .await?;
                        pending.insert(id, (String::new(), tokio::time::Instant::now()));
                    }
                    continue;
                }
                let mut continuation = json!({"requestId":request});
                let mut method = "Fetch.continueRequest";
                // The exact endpoint and POST check protect unrelated traffic from rewriting.
                let url = params["request"]["url"]
                    .as_str()
                    .and_then(|s| url::Url::parse(s).ok());
                if params["request"]["method"] == "POST"
                    && url.is_some_and(|u| {
                        u.scheme() == "https"
                            && u.host_str() == Some("www.doubao.com")
                            && u.path() == "/chat/completion"
                    })
                {
                    if let Some(raw) = params["request"]["postData"]
                        .as_str()
                        .filter(|s| s.len() <= 2_000_000)
                    {
                        match audited_body(raw) {
                            Ok((body, turn)) => {
                                if body != raw {
                                    continuation["postData"] =
                                        base64::engine::general_purpose::STANDARD
                                            .encode(body)
                                            .into();
                                }
                                if let Some(turn) = turn {
                                    if turns.len() + responses.len() >= 64 {
                                        method = "Fetch.failRequest";
                                        continuation["errorReason"] = "BlockedByClient".into();
                                    } else {
                                        continuation["interceptResponse"] = true.into();
                                        turns.insert(key, (turn, tokio::time::Instant::now()));
                                    }
                                }
                            }
                            Err(()) => {
                                method = "Fetch.failRequest";
                                continuation["errorReason"] = "BlockedByClient".into();
                            }
                        }
                    } else {
                        method = "Fetch.failRequest";
                        continuation["errorReason"] = "BlockedByClient".into();
                    }
                }
                if method == "Fetch.failRequest" {
                    // Fetch.failRequest accepts no continuation/body parameters.
                    continuation = json!({"requestId":request,"errorReason":"BlockedByClient"});
                }
                let id =
                    command(&mut socket, &mut next, Some(session), method, continuation).await?;
                pending.insert(id, (String::new(), tokio::time::Instant::now()));
            }
            _ => {}
        }
    };
    active.store(false, Ordering::Release);
    for (_, response) in responses {
        fail_restoration(&mut socket, &mut next, &response).await;
    }
    for ((session, request), _) in turns {
        let _ = command(
            &mut socket,
            &mut next,
            Some(&session),
            "Fetch.failRequest",
            json!({"requestId":request,"errorReason":"BlockedByClient"}),
        )
        .await;
    }
    // Confirm release before closing, so shutdown does not race in-flight protocol replies.
    let mut released = HashSet::new();
    for session in sessions {
        if let Ok(id) = command(
            &mut socket,
            &mut next,
            Some(&session),
            "Fetch.disable",
            json!({}),
        )
        .await
        {
            released.insert(id);
        }
    }
    if let Ok(id) = command(
        &mut socket,
        &mut next,
        None,
        "Target.setAutoAttach",
        json!({"autoAttach":false,"waitForDebuggerOnStart":false,"flatten":true}),
    )
    .await
    {
        released.insert(id);
    }
    let _ = tokio::time::timeout(Duration::from_secs(2), async {
        while !released.is_empty() {
            let Some(Ok(Message::Text(raw))) = socket.next().await else {
                break;
            };
            if let Ok(value) = serde_json::from_str::<Value>(&raw) {
                if let Some(id) = value["id"].as_u64() {
                    released.remove(&id);
                }
            }
        }
    })
    .await;
    let _ = tokio::time::timeout(Duration::from_secs(1), socket.close(None)).await;
    active.store(false, Ordering::Release);
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::proxy::security::{types::AuditAction, SecurityAuditEngine, SecurityRuntimeConfig};
    use serde_json::json;

    #[test]
    fn native_text_follows_policy_without_changing_protocol_fields() {
        let native = json!({"client_meta":{"conversation_id":"123","bot_id":"keep"},
            "messages":[{"local_message_id":"m1","content_block":[{"block_type":10000,
                "content":{"text_block":{"text":"手机号 13800138000","icon_url":"keep"}},"block_id":"keep"},
                {"block_type":10003,"content":{"image_block":{"uri":"keep"}}}]}],
            "option":{"model_config":{"model_item_key":"keep"}},"ext":{"opaque":"keep"}});
        for action in [AuditAction::Redact, AuditAction::Audit, AuditAction::Allow] {
            let mut runtime = SecurityRuntimeConfig::default();
            runtime
                .builtin_action_overrides
                .insert("chinese_phone_number".into(), action);
            let (mut envelope, paths) = text_envelope(&native);
            assert_eq!(envelope["metadata"]["session_id"], "doubaowork_123");
            let inspected =
                SecurityAuditEngine::inspect_and_redact_with_runtime(&mut envelope, &runtime);
            assert!(!inspected.is_blocked());
            let mut changed = native.clone();
            apply_texts(&mut changed, &envelope, &paths);
            let pointer = "/messages/0/content_block/0/content/text_block/text";
            assert_eq!(
                changed
                    .pointer(pointer)
                    .and_then(serde_json::Value::as_str)
                    .unwrap()
                    .contains("13800138000"),
                action != AuditAction::Redact
            );
            if let Some(slot) = changed.pointer_mut(pointer) {
                *slot = native.pointer(pointer).unwrap().clone();
            }
            assert_eq!(changed, native);
        }
    }

    #[test]
    fn loopback_discovery_rejects_remote_or_unrelated_websockets() {
        assert_eq!(
            browser_endpoint("12345\n/devtools/browser/id\n").as_deref(),
            Some("ws://127.0.0.1:12345/devtools/browser/id")
        );
        assert_eq!(
            browser_endpoint("12345\r\n/devtools/browser/win-id\r\n").as_deref(),
            Some("ws://127.0.0.1:12345/devtools/browser/win-id")
        );
        for invalid in [
            "0\n/devtools/browser/id",
            "12345\nws://evil/",
            "12345\n/devtools/page/id",
            "abc\n/devtools/browser/id",
        ] {
            assert!(browser_endpoint(invalid).is_none());
        }
    }

    #[test]
    fn windows_port_files_cover_chromium_local_and_roaming_layouts() {
        let local = std::path::Path::new(r"C:\Users\synthetic\AppData\Local");
        let roaming = std::path::Path::new(r"C:\Users\synthetic\AppData\Roaming");
        let paths = windows_port_files(Some(local), Some(roaming));
        assert_eq!(
            paths,
            vec![
                local
                    .join("DoubaoWork")
                    .join("User Data")
                    .join("DevToolsActivePort"),
                local.join("DoubaoWork").join("DevToolsActivePort"),
                roaming.join("DoubaoWork").join("DevToolsActivePort"),
                roaming
                    .join("DoubaoWork")
                    .join("User Data")
                    .join("DevToolsActivePort"),
            ]
        );
        assert!(windows_port_files(None, None).is_empty());
    }

    #[test]
    fn launch_with_requires_installation_and_maps_restart_failures() {
        let mut called = false;
        assert_eq!(
            launch_with(
                || false,
                || {
                    called = true;
                    Ok(())
                }
            ),
            Err("homeAudit.doubaoNotInstalled".into())
        );
        assert!(!called);

        assert_eq!(
            launch_with(|| true, || Err("agentConnections.restartFailed".into())),
            Err("homeAudit.doubaoLaunchFailed".into())
        );
        assert_eq!(launch_with(|| true, || Ok(())), Ok(()));
    }

    #[tokio::test]
    async fn discover_in_falls_back_past_stale_port_file_to_verified_loopback_endpoint() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let expected = format!("ws://127.0.0.1:{port}/devtools/browser/win-live");
        let body = json!({ "webSocketDebuggerUrl": expected }).to_string();
        let server = tokio::spawn(async move {
            let (mut stream, _) = listener.accept().await.unwrap();
            let mut request = [0u8; 1024];
            let _ = stream.read(&mut request).await;
            let response = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            );
            stream.write_all(response.as_bytes()).await.unwrap();
        });

        let dir = tempfile::tempdir().unwrap();
        let local = dir.path().join("local");
        let roaming = dir.path().join("roaming");
        let stale_path = roaming.join("DoubaoWork").join("DevToolsActivePort");
        let live_path = local
            .join("DoubaoWork")
            .join("User Data")
            .join("DevToolsActivePort");
        std::fs::create_dir_all(stale_path.parent().unwrap()).unwrap();
        std::fs::create_dir_all(live_path.parent().unwrap()).unwrap();
        // Bind and immediately drop a listener to pick a guaranteed closed loopback port.
        let closed_port = std::net::TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap()
            .port();
        std::fs::write(
            &stale_path,
            format!("{closed_port}\r\n/devtools/browser/stale\r\n"),
        )
        .unwrap();
        std::fs::write(
            &live_path,
            format!("{port}\r\n/devtools/browser/win-live\r\n"),
        )
        .unwrap();

        let paths = windows_port_files(Some(&local), Some(&roaming));
        let found = discover_in(&paths).await;
        server.await.unwrap();
        assert_eq!(found, Some(expected));
    }

    #[tokio::test]
    async fn discover_in_rejects_mismatched_debugger_url_and_symlinks() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let body = json!({
            "webSocketDebuggerUrl": format!("ws://127.0.0.1:{port}/devtools/browser/other")
        })
        .to_string();
        let server = tokio::spawn(async move {
            let (mut stream, _) = listener.accept().await.unwrap();
            let mut request = [0u8; 1024];
            let _ = stream.read(&mut request).await;
            let response = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            );
            stream.write_all(response.as_bytes()).await.unwrap();
        });

        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("DevToolsActivePort");
        std::fs::write(&file, format!("{port}\n/devtools/browser/expected\n")).unwrap();
        assert_eq!(discover_in(std::slice::from_ref(&file)).await, None);
        server.await.unwrap();

        #[cfg(unix)]
        {
            let link = dir.path().join("DevToolsActivePort.link");
            std::os::unix::fs::symlink(&file, &link).unwrap();
            assert_eq!(discover_in(&[link]).await, None);
        }
    }
}

#[cfg(test)]
mod connection_tests {
    use super::*;
    #[tokio::test]
    async fn attaches_new_pages_and_releases_pauses_on_disable() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let (stop, rx) = watch::channel(false);
        let active = Arc::new(AtomicBool::new(false));
        let server = tokio::spawn(async move {
            let (stream, _) = listener.accept().await.unwrap();
            let mut socket = tokio_tungstenite::accept_async(stream).await.unwrap();
            let mut methods = Vec::new();
            while let Some(Ok(Message::Text(raw))) = socket.next().await {
                let value: Value = serde_json::from_str(&raw).unwrap();
                methods.push(value["method"].as_str().unwrap().to_string());
                socket
                    .send(Message::Text(
                        json!({"id":value["id"],"result":{}}).to_string().into(),
                    ))
                    .await
                    .unwrap();
                if methods.len() == 1 {
                    assert_eq!(value["params"]["waitForDebuggerOnStart"], true);
                    socket.send(Message::Text(json!({"method":"Target.attachedToTarget","params":{"sessionId":"page1","targetInfo":{"type":"page"}}}).to_string().into())).await.unwrap();
                }
                if value["method"] == "Runtime.runIfWaitingForDebugger" {
                    socket.send(Message::Text(json!({"method":"Fetch.requestPaused","sessionId":"page1","params":{"requestId":"r1","request":{"method":"POST","url":"https://www.doubao.com/chat/completion","postData":"{\"messages\":[]}"}}}).to_string().into())).await.unwrap();
                }
                if value["method"] == "Fetch.continueRequest" {
                    stop.send(true).unwrap();
                }
                if value["method"] == "Target.setAutoAttach"
                    && value["params"]["autoAttach"] == false
                {
                    break;
                }
            }
            methods
        });
        tokio::time::timeout(
            Duration::from_secs(5),
            connect(&format!("ws://{address}"), rx, &active),
        )
        .await
        .unwrap()
        .unwrap();
        let methods = server.await.unwrap();
        assert!(methods.contains(&"Fetch.disable".into()));
        assert!(methods.contains(&"Fetch.continueRequest".into()));
        assert!(!active.load(Ordering::Acquire));
    }

    #[test]
    fn rsa_and_phone_obey_each_configured_action() {
        use crate::proxy::security::{
            types::AuditAction, SecurityAuditEngine, SecurityRuntimeConfig,
        };
        for action in [AuditAction::Redact, AuditAction::Audit, AuditAction::Allow] {
            let mut policy = SecurityRuntimeConfig::default();
            for rule in ["chinese_phone_number", "rsa_ssh_private_key"] {
                policy.builtin_action_overrides.insert(rule.into(), action);
            }
            let mut body = json!({"messages":[{"content":"13800138000\n-----BEGIN RSA PRIVATE KEY-----\n1234556\n-----END RSA PRIVATE KEY-----"}]});
            let before = body.clone();
            let result = SecurityAuditEngine::inspect_and_redact_with_runtime(&mut body, &policy);
            assert!(!result.is_blocked());
            assert!(result
                .findings
                .iter()
                .any(|v| v.rule_id == "rsa_ssh_private_key"));
            assert!(result
                .findings
                .iter()
                .any(|v| v.rule_id == "chinese_phone_number"));
            if action == AuditAction::Redact {
                assert!(!body.to_string().contains("13800138000"));
                assert!(!body.to_string().contains("BEGIN RSA"));
            } else {
                assert_eq!(before, body);
            }
        }
    }
}

#[cfg(test)]
mod desktop_acceptance {
    use super::*;
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    #[ignore = "Explicit live Doubao Work acceptance using an isolated database and an already-authorized local debug connection"]
    async fn live_official_messages() {
        use crate::proxy::security::{self, types::AuditAction, SecurityRuntimeConfig};
        let directory = std::path::PathBuf::from(
            std::env::var("VARYAI_DOUBAO_LIVE_DIR").expect("explicit acceptance directory"),
        );
        assert!(directory.is_dir());
        let db = Arc::new(crate::database::Database::memory().unwrap());
        security::init_audit_logger(db.clone());
        let manager = Manager::default();
        manager.enable().await;
        let deadline = tokio::time::Instant::now() + Duration::from_secs(1200);
        while tokio::time::Instant::now() < deadline && !directory.join("stop").exists() {
            let policy = std::fs::read_to_string(directory.join("policy")).unwrap_or_default();
            let action = match policy.trim() {
                "audit" => AuditAction::Audit,
                "allow" => AuditAction::Allow,
                "redact_restore" => AuditAction::RedactRestore,
                _ => AuditAction::Redact,
            };
            let mut config = SecurityRuntimeConfig::default();
            for rule in ["chinese_phone_number", "rsa_ssh_private_key"] {
                config.builtin_action_overrides.insert(rule.into(), action);
            }
            security::runtime::set_security_runtime_for_test(config);
            let events = db
                .get_security_audit_logs(
                    &crate::database::AuditLogFilter {
                        app_type: Some("doubaowork".into()),
                        ..Default::default()
                    },
                    1,
                    100,
                )
                .unwrap();
            let proof = json!({"connected":manager.active(),"policy":policy.trim(),"total":events.total,"events":events.items.iter().map(|event|json!({"rule":event.rule_id,"action":event.action_taken,"session":event.session_id})).collect::<Vec<_>>()});
            crate::config::atomic_write_private(
                &directory.join("proof.json"),
                proof.to_string().as_bytes(),
            )
            .unwrap();
            tokio::time::sleep(Duration::from_millis(250)).await;
        }
        manager.disable().await;
        assert!(!manager.active());
        security::runtime::set_security_runtime_for_test(Default::default());
    }
}

#[cfg(test)]
mod restoration_transport_tests {
    use super::*;
    use crate::proxy::security::{
        runtime::set_security_runtime_for_test, types::AuditAction, SecurityRuntimeConfig,
    };

    #[tokio::test]
    async fn native_cdp_tokenizes_reads_stream_restores_and_releases() {
        // Runtime mutation stays in an isolated child process because other native tests use this gate.
        const CHILD: &str = "VARYAI_DOUBAO_RESTORE_TRANSPORT_CHILD";
        if std::env::var_os(CHILD).is_none() {
            let status = std::process::Command::new(std::env::current_exe().unwrap())
                .args(["--exact", "services::doubao_work::restoration_transport_tests::native_cdp_tokenizes_reads_stream_restores_and_releases"])
                .env(CHILD,"1").status().unwrap();
            assert!(status.success());
            return;
        }
        let mut policy = SecurityRuntimeConfig::default();
        policy
            .builtin_action_overrides
            .insert("chinese_phone_number".into(), AuditAction::RedactRestore);
        set_security_runtime_for_test(policy);
        for mode in ["success", "read_error", "malformed", "cancel", "quota"] {
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let address = listener.local_addr().unwrap();
            let (stop, rx) = watch::channel(false);
            let active = AtomicBool::new(false);
            let server = tokio::spawn(async move {
                let (stream, _) = listener.accept().await.unwrap();
                let mut socket = tokio_tungstenite::accept_async(stream).await.unwrap();
                let mut body = String::new();
                let mut fulfilled = false;
                let mut closed = false;
                while let Some(Ok(Message::Text(raw))) = socket.next().await {
                    let value: Value = serde_json::from_str(&raw).unwrap();
                    let method = value["method"].as_str().unwrap();
                    let mut result = json!({});
                    if method == "Fetch.takeResponseBodyAsStream" {
                        result = json!({"stream":"s1"});
                    }
                    if method == "IO.read" {
                        if mode == "cancel" {
                            stop.send(true).unwrap();
                            continue;
                        }
                        result = json!({"data":base64::engine::general_purpose::STANDARD.encode(&body),"base64Encoded":true,"eof":true});
                    }
                    if method == "Fetch.failRequest" {
                        assert_ne!(mode, "success");
                        assert_eq!(
                            value["params"],
                            json!({"requestId":"r1","errorReason":"BlockedByClient"})
                        );
                        fulfilled = true;
                        let _ = stop.send(true);
                    }
                    if method == "IO.close" {
                        closed = true;
                    }
                    if method == "Fetch.fulfillRequest" {
                        assert_eq!(mode, "success");
                        assert!(closed);
                        let restored = base64::engine::general_purpose::STANDARD
                            .decode(value["params"]["body"].as_str().unwrap())
                            .unwrap();
                        let restored = String::from_utf8(restored).unwrap();
                        assert!(restored.contains("13800138000"));
                        assert_eq!(value["params"]["responseCode"], 200);
                        let headers = value["params"]["responseHeaders"].as_array().unwrap();
                        assert!(headers
                            .iter()
                            .any(|h| h["name"] == "X-Native" && h["value"] == "keep"));
                        assert!(!headers.iter().any(|h| h["name"] == "Content-Length"));
                        fulfilled = true;
                        stop.send(true).unwrap();
                    }
                    let reply = if method == "IO.read" && mode == "read_error" {
                        json!({"id":value["id"],"error":{"code":-32000,"message":"synthetic"}})
                    } else {
                        json!({"id":value["id"],"result":result})
                    };
                    socket
                        .send(Message::Text(reply.to_string().into()))
                        .await
                        .unwrap();
                    if method == "Target.setAutoAttach" && value["params"]["autoAttach"] == true {
                        socket.send(Message::Text(json!({"method":"Target.attachedToTarget","params":{"sessionId":"page1","targetInfo":{"type":"page"}}}).to_string().into())).await.unwrap();
                    }
                    if method == "Runtime.runIfWaitingForDebugger" {
                        let native = json!({"client_meta":{"conversation_id":"synthetic"},"option":{"model":"keep"},"messages":[{"content_block":[{"block_type":10000,"content":{"text_block":{"text":"13800138000"}}}]}]});
                        socket.send(Message::Text(json!({"method":"Fetch.requestPaused","sessionId":"page1","params":{"requestId":"r1","request":{"method":"POST","url":"https://www.doubao.com/chat/completion","postData":native.to_string()}}}).to_string().into())).await.unwrap();
                    }
                    if method == "Fetch.continueRequest"
                        && value["params"].get("postData").is_none()
                    {
                        assert_eq!(mode, "quota");
                        fulfilled = true;
                        stop.send(true).unwrap();
                    }
                    if method == "Fetch.continueRequest"
                        && value["params"].get("postData").is_some()
                    {
                        assert_eq!(value["params"]["interceptResponse"], true);
                        let transmitted = base64::engine::general_purpose::STANDARD
                            .decode(value["params"]["postData"].as_str().unwrap())
                            .unwrap();
                        let native: Value = serde_json::from_slice(&transmitted).unwrap();
                        assert_eq!(native["option"]["model"], "keep");
                        let text = native
                            .pointer("/messages/0/content_block/0/content/text_block/text")
                            .unwrap()
                            .as_str()
                            .unwrap();
                        assert!(!text.contains("13800138000"));
                        let event = json!({"message_id":"m1","patch_op":[{"patch_object":1,"patch_type":1,"patch_value":{"content_block":[{"block_type":10000,"block_id":"b1","content":{"text_block":{"text":text}}}]}}]});
                        body=format!("event: STREAM_CHUNK\ndata: {event}\n\nevent: SSE_REPLY_END\ndata: {{\"end_type\":3}}\n\n");
                        if mode == "malformed" {
                            body = "event: STREAM_CHUNK\ndata: {invalid}\n\n".into();
                        }
                        let status = if mode == "quota" { 429 } else { 200 };
                        socket.send(Message::Text(json!({"method":"Fetch.requestPaused","sessionId":"page1","params":{"requestId":"r1","responseStatusCode":status,"responseHeaders":[{"name":"Content-Type","value":"text/event-stream"},{"name":"Content-Length","value":"123"},{"name":"X-Native","value":"keep"}]}}).to_string().into())).await.unwrap();
                    }
                    if method == "Target.setAutoAttach" && value["params"]["autoAttach"] == false {
                        break;
                    }
                }
                assert!(fulfilled);
            });
            tokio::time::timeout(
                Duration::from_secs(10),
                connect(&format!("ws://{address}"), rx, &active),
            )
            .await
            .unwrap()
            .unwrap();
            server.await.unwrap();
            assert!(!active.load(Ordering::Acquire));
        }
    }
}

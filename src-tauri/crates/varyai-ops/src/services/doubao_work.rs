//! Doubao Work's native Chromium connection, independent of other clients.
mod durable;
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

pub use varyai_backend::services::doubao_work::{DoubaoWorkController, CONSENT_KEY, ENABLED_KEY};
const COMPLETION: &str = "https://www.doubao.com/chat/completion*";
const HISTORY: &str = "https://www.doubao.com/im/chain/single*";
fn fetch_patterns() -> Value {
    json!([{"urlPattern":COMPLETION,"requestStage":"Request"},
        {"urlPattern":HISTORY,"requestStage":"Response"}])
}
const FORWARD_ACK_WAIT: Duration = Duration::from_secs(120);
const FORWARD_AUTHORITY_TTL: Duration = Duration::from_secs(600);

impl DoubaoWorkController for Manager {
    fn active(&self) -> bool {
        Manager::active(self)
    }

    fn enable(&self) -> std::pin::Pin<Box<dyn std::future::Future<Output = ()> + Send + '_>> {
        Box::pin(Manager::enable(self))
    }

    fn disable(&self) -> std::pin::Pin<Box<dyn std::future::Future<Output = ()> + Send + '_>> {
        Box::pin(Manager::disable(self))
    }
}

pub fn new_controller() -> Arc<dyn DoubaoWorkController> {
    Arc::new(Manager::default())
}

#[derive(Default)]
pub struct Manager {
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

#[cfg(any(target_os = "macos", test))]
fn macos_port_files(home: &std::path::Path) -> Vec<std::path::PathBuf> {
    let root = home.join("Library/Application Support/DoubaoWork");
    vec![
        root.join("DevToolsActivePort"),
        root.join("User Data/DevToolsActivePort"),
    ]
}

fn port_files() -> Vec<std::path::PathBuf> {
    #[cfg(target_os = "macos")]
    {
        dirs::home_dir()
            .map(|home| macos_port_files(&home))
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
        let metadata = match tokio::fs::symlink_metadata(path).await {
            Ok(metadata) => metadata,
            Err(_) => continue,
        };
        if !metadata.is_file() {
            log::warn!(
                "[DoubaoHistory] discover skipped non-file DevToolsActivePort index={index}"
            );
            continue;
        }
        let source = match tokio::fs::read_to_string(path).await {
            Ok(source) => source,
            Err(err) => {
                log::warn!(
                    "[DoubaoHistory] discover failed to read DevToolsActivePort index={index}: {err}"
                );
                continue;
            }
        };
        let Some(endpoint) = browser_endpoint(&source) else {
            log::warn!("[DoubaoHistory] discover ignored invalid DevToolsActivePort index={index}");
            continue;
        };
        let modified = metadata.modified().ok();
        candidates.push((modified, index, endpoint));
    }
    if candidates.is_empty() {
        log::warn!(
            "[DoubaoHistory] discover found no valid DevToolsActivePort among {} paths",
            paths.len()
        );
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
        .map_err(|err| {
            log::warn!("[DoubaoHistory] discover failed to build HTTP client: {err}");
        })
        .ok()?;
    let mut seen = HashSet::new();
    for (_, index, endpoint) in candidates {
        if !seen.insert(endpoint.clone()) {
            continue;
        }
        let Some(port) = url::Url::parse(&endpoint).ok().and_then(|u| u.port()) else {
            log::warn!("[DoubaoHistory] discover ignored endpoint without port index={index}");
            continue;
        };
        let response = match client
            .get(format!("http://127.0.0.1:{port}/json/version"))
            .send()
            .await
        {
            Ok(response) => response,
            Err(err) => {
                log::warn!(
                    "[DoubaoHistory] discover /json/version failed on port={port} index={index}: {err}"
                );
                continue;
            }
        };
        let response = match response.error_for_status() {
            Ok(response) => response,
            Err(err) => {
                log::warn!(
                    "[DoubaoHistory] discover /json/version bad status on port={port} index={index}: {err}"
                );
                continue;
            }
        };
        let version = match response.json::<Value>().await {
            Ok(version) => version,
            Err(err) => {
                log::warn!(
                    "[DoubaoHistory] discover /json/version invalid JSON on port={port} index={index}: {err}"
                );
                continue;
            }
        };
        if version["webSocketDebuggerUrl"].as_str() == Some(endpoint.as_str()) {
            log::info!("[DoubaoHistory] discover connected to port={port} index={index}");
            return Some(endpoint);
        }
        log::warn!(
            "[DoubaoHistory] discover webSocketDebuggerUrl mismatch on port={port} index={index}"
        );
    }
    log::warn!("[DoubaoHistory] discover exhausted all DevToolsActivePort candidates");
    None
}
pub async fn discover() -> Option<String> {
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
pub fn launch() -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        launch_with(
            || varyai_backend::commands::find_agent_desktop_bundle("doubaowork").is_some(),
            || varyai_backend::services::agent_connections::desktop::restart_manual("doubaowork"),
        )
    }
    #[cfg(target_os = "windows")]
    {
        launch_with(
            || varyai_backend::commands::is_windows_desktop_installed("doubaowork"),
            || varyai_backend::services::agent_connections::desktop::restart_manual("doubaowork"),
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
        Option<varyai_backend::proxy::security::doubao_restoration::DoubaoTurn>,
    ),
    (),
> {
    let mut native: Value = serde_json::from_str(raw).map_err(|_| ())?;
    let (mut envelope, paths) = text_envelope(&native);
    if paths.is_empty() {
        return Ok((raw.into(), None));
    }
    let before = envelope.clone();
    let turn =
        varyai_backend::proxy::security::doubao_restoration::DoubaoTurn::prepare(&mut envelope)?;
    let body = if envelope == before {
        raw.to_owned()
    } else {
        apply_texts(&mut native, &envelope, &paths);
        serde_json::to_string(&native).map_err(|_| ())?
    };
    let turn = (turn.reversible || turn.needs_session_bind).then_some(turn);
    Ok((body, turn))
}

type NativeTurn = Arc<varyai_backend::proxy::security::doubao_restoration::DoubaoTurn>;
struct ForwardedTurn {
    identity: varyai_backend::proxy::security::identity::ContentFingerprint,
    local: varyai_backend::proxy::security::identity::ContentFingerprint,
    messages: varyai_backend::proxy::security::identity::ContentFingerprint,
    server: Option<varyai_backend::proxy::security::identity::ContentFingerprint>,
    source: String,
    turn: NativeTurn,
    at: tokio::time::Instant,
}
#[derive(Default)]
struct ForwardedTurns(Vec<ForwardedTurn>);
fn forwarding_identity(
    native: &Value,
) -> Option<varyai_backend::proxy::security::identity::ContentFingerprint> {
    let messages = native["messages"].as_array()?;
    if messages.is_empty()
        || messages
            .iter()
            .any(|m| m["local_message_id"].as_str().is_none_or(str::is_empty))
    {
        return None;
    }
    let (envelope, _) = text_envelope(native);
    let ids: Vec<_> = messages.iter().map(|m| &m["local_message_id"]).collect();
    let projection =
        json!({"bot":native["client_meta"]["bot_id"],"messages":ids,"text":envelope["messages"]});
    varyai_backend::proxy::security::identity::fingerprint(&projection.to_string())
}
fn identity_of(
    value: &str,
) -> Option<varyai_backend::proxy::security::identity::ContentFingerprint> {
    (!value.is_empty() && value.len() <= 256)
        .then(|| varyai_backend::proxy::security::identity::fingerprint(value))
        .flatten()
}
impl ForwardedTurns {
    fn remember(&mut self, native: &Value, source: &str, turn: NativeTurn) {
        let Some(identity) = forwarding_identity(native) else {
            return;
        };
        let Some(local) = native["client_meta"]["local_conversation_id"]
            .as_str()
            .and_then(identity_of)
        else {
            return;
        };
        let ids: Vec<_> = native["messages"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|m| &m["local_message_id"])
            .collect();
        let Some(messages) =
            varyai_backend::proxy::security::identity::fingerprint(&json!(ids).to_string())
        else {
            return;
        };
        self.0
            .retain(|entry| entry.at.elapsed() <= FORWARD_AUTHORITY_TTL);
        if self.0.len() >= 64 {
            self.0.remove(0);
        }
        self.0.push(ForwardedTurn {
            identity,
            local,
            messages,
            server: None,
            source: source.into(),
            turn,
            at: tokio::time::Instant::now(),
        });
    }
    async fn observe_ack(
        &mut self,
        body: &str,
        turn: &NativeTurn,
        durable: Option<&Arc<durable::Store>>,
    ) {
        let normalized = body.replace("\r\n", "\n");
        for record in normalized.split("\n\n") {
            if !record
                .lines()
                .any(|line| line.trim_end() == "event: SSE_ACK")
            {
                continue;
            }
            let data = record
                .lines()
                .filter_map(|line| line.strip_prefix("data:"))
                .collect::<Vec<_>>()
                .join("\n");
            let Ok(ack) = serde_json::from_str::<Value>(&data) else {
                continue;
            };
            let Some(local) = ack["ack_client_meta"]["local_conversation_id"]
                .as_str()
                .and_then(identity_of)
            else {
                continue;
            };
            let Some(server) = ack["ack_client_meta"]["conversation_id"]
                .as_str()
                .and_then(identity_of)
            else {
                continue;
            };
            let ids: Vec<_> = ack["query_list"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|q| &q["local_message_id"])
                .collect();
            let Some(messages) =
                varyai_backend::proxy::security::identity::fingerprint(&json!(ids).to_string())
            else {
                continue;
            };
            for entry in &mut self.0 {
                if Arc::ptr_eq(&entry.turn, turn)
                    && entry.local == local
                    && entry.messages == messages
                    && entry.at.elapsed() <= FORWARD_AUTHORITY_TTL
                    && entry.server.is_none_or(|known| known == server)
                {
                    if entry.server.is_none() {
                        log::debug!("[DoubaoDlp] stage=ack durable={}", durable.is_some());
                        if let Some(id) = ack["ack_client_meta"]["conversation_id"].as_str() {
                            entry.turn.bind_session(id);
                            if let (Some(store), Ok(mappings)) =
                                (durable, entry.turn.durable_mappings())
                            {
                                let store = store.clone();
                                let id = id.to_owned();
                                if !matches!(tokio::task::spawn_blocking(move || store.merge(&id, &mappings)).await, Ok(Ok(()))) {
                                    log::warn!("[DoubaoDlp] stage=persist category=unavailable");
                                }
                            }
                        }
                    }
                    entry.server = Some(server);
                }
            }
        }
    }
    fn awaiting_ack(&self, native: &Value, source: &str) -> bool {
        let Some(identity) = forwarding_identity(native) else {
            return false;
        };
        self.0.iter().any(|entry| {
            entry.identity == identity
                && entry.source != source
                && entry.server.is_none()
                && entry.at.elapsed() <= FORWARD_AUTHORITY_TTL
        })
    }
    #[cfg(test)]
    fn history_authorities(
        &self,
    ) -> Vec<(
        varyai_backend::proxy::security::identity::ContentFingerprint,
        NativeTurn,
    )> {
        self.0
            .iter()
            .filter(|entry| entry.at.elapsed() <= FORWARD_AUTHORITY_TTL)
            .filter_map(|entry| Some((entry.server?, entry.turn.clone())))
            .collect()
    }
    fn find(&mut self, native: &Value, source: &str) -> Option<NativeTurn> {
        self.0
            .retain(|entry| entry.at.elapsed() <= FORWARD_AUTHORITY_TTL);
        let identity = forwarding_identity(native)?;
        let local = native["client_meta"]["local_conversation_id"]
            .as_str()
            .and_then(identity_of);
        let server = native["client_meta"]["conversation_id"]
            .as_str()
            .and_then(identity_of);
        let mut matches = self.0.iter().filter(|entry| {
            entry.identity == identity
                && entry.source != source
                && (local == Some(entry.local)
                    || (local.is_none() && server.is_some() && entry.server == server))
        });
        let entry = matches.next()?;
        if matches.next().is_some() {
            return None;
        }
        Some(entry.turn.clone())
    }
}

fn bind_ack_sessions(body: &str, turn: &NativeTurn) {
    let normalized = body.replace("\r\n", "\n");
    for record in normalized.split("\n\n") {
        if !record
            .lines()
            .any(|line| line.trim_end() == "event: SSE_ACK")
        {
            continue;
        }
        let data = record
            .lines()
            .filter_map(|line| line.strip_prefix("data:"))
            .collect::<Vec<_>>()
            .join("\n");
        let Ok(ack) = serde_json::from_str::<Value>(&data) else {
            continue;
        };
        let Some(server) = ack["ack_client_meta"]["conversation_id"].as_str() else {
            continue;
        };
        if turn.matches_ack_local(ack["ack_client_meta"]["local_conversation_id"].as_str()) {
            turn.bind_session(server);
        }
    }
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
    turn: Option<NativeTurn>,
    is_history: bool,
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
    #[cfg(not(any(test, feature = "test-support")))]
    let durable = {
        let mut account = None;
        for _ in 0..15 {
            account = tokio::time::timeout(
                Duration::from_secs(5),
                super::doubao_checkin::evaluate_script(
                    endpoint,
                    include_str!("../../../../resources/doubao-checkin.js"),
                    json!({"mode":"accounts"}),
                ),
            )
            .await
            .ok()
            .and_then(Result::ok)
            .and_then(|value| {
                value["currentAccountId"]
                    .as_str()
                    .filter(|id| !id.is_empty())
                    .map(str::to_owned)
            });
            if account.is_some() {
                break;
            }
            tokio::time::sleep(Duration::from_secs(1)).await;
        }
        if let Some(account) = account {
            use sha2::{Digest, Sha256};
            let scope = format!("{:x}", Sha256::digest(account.as_bytes()));
            let store = tokio::task::spawn_blocking(move || {
                durable::Store::open(
                    &varyai_backend::config::get_device_config_dir()
                        .join("native-restoration/doubaowork")
                        .join(scope),
                )
            })
            .await
            .ok()
            .and_then(Result::ok)
            .map(Arc::new);
            log::debug!("[DoubaoDlp] stage=durable ready={}", store.is_some());
            store
        } else {
            log::warn!("[DoubaoDlp] stage=durable category=account_unavailable");
            None
        }
    };
    #[cfg(any(test, feature = "test-support"))]
    let directory = tempfile::tempdir().map_err(|_| ())?;
    #[cfg(any(test, feature = "test-support"))]
    let durable = Some(Arc::new(durable::Store::open(directory.path())?));
    let mut next = 0;
    let mut turns: HashMap<(String, String), (NativeTurn, tokio::time::Instant)> = HashMap::new();
    let mut forwarded = ForwardedTurns::default();
    let mut waiting_forward = Vec::<(String, String, Value, tokio::time::Instant)>::new();
    let mut responses = HashMap::<u64, RestoringResponse>::new();
    let mut sessions = HashSet::<String>::new();
    let mut ready = HashSet::<String>::new();
    let mut targets = HashSet::<String>::new();
    let mut attaching = HashMap::<u64, String>::new();
    let mut listing = None;
    let mut last_inventory = tokio::time::Instant::now() - Duration::from_secs(5);
    let mut pending = HashMap::<u64, (String, tokio::time::Instant)>::new();
    let setup = command(&mut socket, &mut next, None, "Target.setAutoAttach", json!({"autoAttach":true,"waitForDebuggerOnStart":true,"flatten":true,"filter":[{"type":"page"},{"exclude":true}]})).await?;
    pending.insert(setup, (String::new(), tokio::time::Instant::now()));
    let mut watchdog = tokio::time::interval(Duration::from_secs(1));
    let result = loop {
        let item = tokio::select! {
            _ = stop.changed() => break Ok(()),
            _ = watchdog.tick() => {
                if listing.is_none() && last_inventory.elapsed() >= Duration::from_secs(5) {
                    let id = command(&mut socket, &mut next, None, "Target.getTargets", json!({})).await?;
                    listing = Some(id);
                    last_inventory = tokio::time::Instant::now();
                    pending.insert(id, (String::new(), tokio::time::Instant::now()));
                }
                for (session, request, native, at) in std::mem::take(&mut waiting_forward) {
                    if let Some(turn) = forwarded.find(&native, &session) {
                        let id = command(&mut socket, &mut next, Some(&session), "Fetch.continueRequest", json!({"requestId":request,"interceptResponse":true})).await?;
                        turns.insert((session, request), (turn, tokio::time::Instant::now()));
                        pending.insert(id, (String::new(), tokio::time::Instant::now()));
                    } else if at.elapsed() > FORWARD_ACK_WAIT {
                        let _ = command(&mut socket, &mut next, Some(&session), "Fetch.failRequest", json!({"requestId":request,"errorReason":"BlockedByClient"})).await;
                    } else { waiting_forward.push((session,request,native,at)); }
                }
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
            if listing == Some(id) {
                listing = None;
                pending.remove(&id);
                if let Some(inventory) = value
                    .pointer("/result/targetInfos")
                    .and_then(Value::as_array)
                {
                    for target in inventory {
                        if target["type"] != "page"
                            || !target["url"].as_str().is_some_and(|url| {
                                url.starts_with("doubaowork://")
                                    || url.starts_with("chrome://doubaowork-")
                            })
                        {
                            continue;
                        }
                        let Some(target_id) = target["targetId"].as_str() else {
                            continue;
                        };
                        if targets.contains(target_id)
                            || attaching.values().any(|id| id == target_id)
                        {
                            continue;
                        }
                        let id = command(
                            &mut socket,
                            &mut next,
                            None,
                            "Target.attachToTarget",
                            json!({"targetId":target_id,"flatten":true}),
                        )
                        .await?;
                        attaching.insert(id, target_id.into());
                    }
                }
                continue;
            }
            if let Some(target) = attaching.remove(&id) {
                if let Some(session) = value.pointer("/result/sessionId").and_then(Value::as_str) {
                    targets.insert(target);
                    if sessions.insert(session.into()) {
                        let id = command(
                            &mut socket,
                            &mut next,
                            Some(session),
                            "Fetch.enable",
                            json!({"patterns":fetch_patterns()}),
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
                }
                continue;
            }
            if let Some(mut response) = responses.remove(&id) {
                let result = &value["result"];
                if value.get("error").is_some() {
                    log::debug!("[DoubaoDlp] stage=read failed=true");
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
                    if let Ok(body) = std::str::from_utf8(&response.body) {
                        if let Some(turn) = &response.turn {
                            if turn.reversible {
                                forwarded.observe_ack(body, turn, durable.as_ref()).await;
                            }
                            bind_ack_sessions(body, turn);
                        }
                    }
                    if result["eof"] == true {
                        let restored = if response.is_history {
                            let store = durable.clone();
                            let raw = response.body.clone();
                            tokio::task::spawn_blocking(move || {
                                let body = std::str::from_utf8(&raw).map_err(|_| ())?;
                                restoration::restore_durable_history(body, store.as_deref())
                                    .map(String::into_bytes)
                            })
                            .await
                            .map_err(|_| ())
                            .and_then(|result| result)
                        } else {
                            match response.turn.as_ref() {
                                Some(turn) if turn.reversible => {
                                    std::str::from_utf8(&response.body)
                                        .map_err(|_| ())
                                        .and_then(|body| restoration::restore_sse(body, turn))
                                        .map(String::into_bytes)
                                }
                                Some(_) => Ok(response.body.clone()),
                                None => Err(()),
                            }
                        };
                        match restored {
                            Ok(body) => {
                                log::debug!(
                                    "[DoubaoDlp] stage=restore changed={} bytes={}",
                                    body.as_slice() != response.body.as_slice(),
                                    body.len()
                                );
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
                if let Some(target) = params
                    .pointer("/targetInfo/targetId")
                    .and_then(Value::as_str)
                {
                    targets.insert(target.into());
                }
                if !sessions.insert(session.into()) {
                    continue;
                }
                let id = command(
                    &mut socket,
                    &mut next,
                    Some(session),
                    "Fetch.enable",
                    json!({"patterns":fetch_patterns()}),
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
                    if let Some(target) = params["targetId"].as_str() {
                        targets.remove(target);
                    }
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
                    log::debug!(
                        "[DoubaoDlp] stage=response tracked={} status={}",
                        turns.contains_key(&key),
                        params["responseStatusCode"].as_u64().unwrap_or(0)
                    );
                    let is_history = params["request"]["url"]
                        .as_str()
                        .and_then(|url| url::Url::parse(url).ok())
                        .is_some_and(|url| {
                            url.scheme() == "https"
                                && url.host_str() == Some("www.doubao.com")
                                && url.path() == "/im/chain/single"
                        });
                    let authority = turns.remove(&key).map(|(turn, _)| turn);
                    if authority.is_some()
                        || (is_history && durable.is_some() && responses.len() < 64)
                    {
                        let status = params["responseStatusCode"].as_u64().unwrap_or(0);
                        let headers = params["responseHeaders"].clone();
                        let sse = headers.as_array().is_some_and(|headers| {
                            headers.iter().any(|h| {
                                h["name"]
                                    .as_str()
                                    .is_some_and(|name| name.eq_ignore_ascii_case("content-type"))
                                    && h["value"].as_str().is_some_and(|v| {
                                        v.split(';').next().is_some_and(|mime| {
                                            mime.trim().eq_ignore_ascii_case(if !is_history {
                                                "text/event-stream"
                                            } else {
                                                "application/json"
                                            })
                                        })
                                    })
                            })
                        });
                        let response = RestoringResponse {
                            session: session.into(),
                            request: request.into(),
                            turn: authority,
                            is_history,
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
                        let native = serde_json::from_str::<Value>(raw).map_err(|_| ());
                        let inherited = native
                            .as_ref()
                            .ok()
                            .and_then(|native| forwarded.find(native, session));
                        if inherited.is_none() {
                            if let Ok(native) = &native {
                                if forwarded.awaiting_ack(native, session)
                                    && waiting_forward.len() < 64
                                {
                                    log::debug!("[DoubaoDlp] stage=forward waiting_for_ack=true");
                                    waiting_forward.push((
                                        session.into(),
                                        request.into(),
                                        native.clone(),
                                        tokio::time::Instant::now(),
                                    ));
                                    continue;
                                }
                            }
                        }
                        let inspected = if let Some(turn) = inherited {
                            Ok((raw.to_owned(), Some(turn)))
                        } else {
                            audited_body(raw).map(|(body, turn)| {
                                let turn = turn.map(Arc::new);
                                if let Some(turn) = &turn {
                                    if turn.reversible {
                                        if let Ok(native) = serde_json::from_str::<Value>(&body) {
                                            forwarded.remember(&native, session, turn.clone());
                                        }
                                    }
                                }
                                (body, turn)
                            })
                        };
                        match inspected {
                            Ok((body, turn)) => {
                                log::debug!(
                                    "[DoubaoDlp] stage=request rewritten={} reversible={}",
                                    body != raw,
                                    turn.is_some()
                                );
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
    for (session, request, _, _) in waiting_forward {
        let _ = command(
            &mut socket,
            &mut next,
            Some(&session),
            "Fetch.failRequest",
            json!({"requestId":request,"errorReason":"BlockedByClient"}),
        )
        .await;
    }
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

#[cfg(all(test, not(feature = "slim-macos-pr-tests")))]
mod tests {
    use super::*;
    use serde_json::json;
    use varyai_backend::proxy::security::{
        types::AuditAction, SecurityAuditEngine, SecurityRuntimeConfig,
    };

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
    fn forwarded_native_request_reuses_only_exact_recent_message_authority() {
        use varyai_backend::proxy::security::doubao_restoration::DoubaoTurn;
        let mut policy = SecurityRuntimeConfig::default();
        policy
            .builtin_action_overrides
            .insert("chinese_phone_number".into(), AuditAction::RedactRestore);
        let mut envelope = json!({"messages":[{"content":"13800138000"}]});
        let turn = Arc::new(DoubaoTurn::prepare_fixture(&mut envelope, &policy).unwrap());
        let native = json!({"client_meta":{"local_conversation_id":"local_synthetic"},"messages":[{"local_message_id":"m1","content_block":[{"content":{"text_block":{"text":envelope["messages"][0]["content"]}}}]}]});
        let mut cache = ForwardedTurns::default();
        cache.remember(&native, "page1", turn.clone());
        assert!(cache.find(&native, "page2").is_some());
        assert!(cache.find(&native, "page1").is_none());
        let mut foreign = native.clone();
        foreign["client_meta"]["local_conversation_id"] = "other".into();
        assert!(cache.find(&foreign, "page2").is_none());
        let mut changed = native.clone();
        changed["messages"][0]["local_message_id"] = "other".into();
        assert!(cache.find(&changed, "page2").is_none());
        let mut changed_text = native.clone();
        changed_text["messages"][0]["content_block"][0]["content"]["text_block"]["text"] =
            "other".into();
        assert!(cache.find(&changed_text, "page2").is_none());
        cache.0[0].at = tokio::time::Instant::now() - Duration::from_secs(601);
        assert!(cache.find(&native, "page2").is_none());
    }

    #[tokio::test]
    async fn server_conversation_requires_matching_official_ack_before_restoring_forward() {
        use varyai_backend::proxy::security::doubao_restoration::DoubaoTurn;
        let mut policy = SecurityRuntimeConfig::default();
        policy
            .builtin_action_overrides
            .insert("chinese_phone_number".into(), AuditAction::RedactRestore);
        let mut envelope = json!({"messages":[{"content":"13800138000"}]});
        let turn = Arc::new(DoubaoTurn::prepare_fixture(&mut envelope, &policy).unwrap());
        let native = json!({"client_meta":{"local_conversation_id":"local_synthetic","bot_id":"bot"},"messages":[{"local_message_id":"m1","content_block":[{"content":{"text_block":{"text":envelope["messages"][0]["content"]}}}]}]});
        let mut forwarded = native.clone();
        forwarded["client_meta"]
            .as_object_mut()
            .unwrap()
            .remove("local_conversation_id");
        forwarded["client_meta"]["conversation_id"] = "123".into();
        let mut cache = ForwardedTurns::default();
        cache.remember(&native, "page1", turn.clone());
        assert!(cache.find(&forwarded, "page2").is_none());
        assert!(cache.awaiting_ack(&forwarded, "page2"));
        assert!(cache.history_authorities().is_empty());
        cache.0[0].at = tokio::time::Instant::now() - Duration::from_secs(90);
        assert!(cache.awaiting_ack(&forwarded, "page2"));
        let ack = json!({"ack_client_meta":{"local_conversation_id":"local_synthetic","conversation_id":"123"},"query_list":[{"local_message_id":"m1"}]});
        cache
            .observe_ack(&format!("event: SSE_HEARTBEAT\r\ndata: {{}}\r\n\r\nevent: SSE_ACK\r\ndata: {ack}\r\n\r\n"), &turn, None)
            .await;
        assert!(cache.find(&forwarded, "page2").is_some());
        assert!(!cache.awaiting_ack(&forwarded, "page2"));
        assert_eq!(cache.history_authorities().len(), 1);
        forwarded["client_meta"]["conversation_id"] = "456".into();
        assert!(cache.find(&forwarded, "page2").is_none());
        forwarded["client_meta"]["conversation_id"] = "123".into();
        forwarded["client_meta"]["bot_id"] = "foreign".into();
        assert!(cache.find(&forwarded, "page2").is_none());
        cache.0[0].at = tokio::time::Instant::now() - Duration::from_secs(601);
        assert!(cache.history_authorities().is_empty());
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
    fn macos_port_files_cover_chromium_profile_layouts() {
        let home = std::path::Path::new("/Users/synthetic");
        let root = home.join("Library/Application Support/DoubaoWork");
        assert_eq!(
            macos_port_files(home),
            [
                root.join("DevToolsActivePort"),
                root.join("User Data/DevToolsActivePort")
            ]
        );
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

#[cfg(all(test, not(feature = "slim-macos-pr-tests")))]
mod connection_tests {
    use super::*;
    #[tokio::test]
    async fn attaches_existing_launcher_pages_missing_from_auto_attach() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let (stop, rx) = watch::channel(false);
        let active = AtomicBool::new(false);
        let server = tokio::spawn(async move {
            let (stream, _) = listener.accept().await.unwrap();
            let mut socket = tokio_tungstenite::accept_async(stream).await.unwrap();
            let mut attached = false;
            while let Some(Ok(Message::Text(raw))) = socket.next().await {
                let value: Value = serde_json::from_str(&raw).unwrap();
                let mut result = json!({});
                if value["method"] == "Target.getTargets" {
                    result = json!({"targetInfos":[{"targetId":"launcher","type":"page","url":"doubaowork://doubaowork-launcher/chat"}]});
                }
                if value["method"] == "Target.attachToTarget" {
                    assert_eq!(value["params"]["targetId"], "launcher");
                    attached = true;
                    result = json!({"sessionId":"launcher-session"});
                }
                if value["method"] == "Fetch.enable" {
                    assert_eq!(value["sessionId"], "launcher-session");
                    stop.send(true).unwrap();
                }
                socket
                    .send(Message::Text(
                        json!({"id":value["id"],"result":result}).to_string().into(),
                    ))
                    .await
                    .unwrap();
                if value["method"] == "Target.setAutoAttach"
                    && value["params"]["autoAttach"] == false
                {
                    break;
                }
            }
            assert!(attached);
        });
        let result = tokio::time::timeout(
            Duration::from_secs(8),
            connect(&format!("ws://{address}"), rx, &active),
        )
        .await;
        server.abort();
        assert!(
            result.is_ok(),
            "existing native launcher was never attached"
        );
    }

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
        use varyai_backend::proxy::security::{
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

#[cfg(all(test, not(feature = "slim-macos-pr-tests")))]
mod restoration_transport_tests {
    use super::*;
    use varyai_backend::proxy::security::{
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
        for mode in [
            "success",
            "history",
            "read_error",
            "malformed",
            "cancel",
            "quota",
        ] {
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
                let mut history_delivered = false;
                let mut reference = String::new();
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
                        assert!(matches!(mode, "success" | "history"));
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
                        if mode == "history" && !history_delivered {
                            history_delivered = true;
                            body = json!({"downlink_body":{"pull_singe_chain_downlink_body":{"messages":[{"conversation_id":"123","content_block":[{"block_type":10000,"content":{"text_block":{"text":reference}}}]}]}}}).to_string();
                            socket.send(Message::Text(json!({"method":"Fetch.requestPaused","sessionId":"page1","params":{"requestId":"r2","request":{"url":"https://www.doubao.com/im/chain/single"},"responseStatusCode":200,"responseHeaders":[{"name":"Content-Type","value":"application/json"},{"name":"X-Native","value":"keep"}]}}).to_string().into())).await.unwrap();
                        } else {
                            if mode == "history" {
                                assert_eq!(value["params"]["requestId"], "r2");
                            }
                            fulfilled = true;
                            stop.send(true).unwrap();
                        }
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
                        let native = json!({"client_meta":{"local_conversation_id":"local_synthetic","conversation_id":"synthetic"},"option":{"model":"keep"},"messages":[{"local_message_id":"m1","content_block":[{"block_type":10000,"content":{"text_block":{"text":"13800138000"}}}]}]});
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
                        reference = text.to_owned();
                        let event = json!({"message_id":"m1","patch_op":[{"patch_object":1,"patch_type":1,"patch_value":{"content_block":[{"block_type":10000,"block_id":"b1","content":{"text_block":{"text":text}}}]}}]});
                        body=format!("event: STREAM_CHUNK\ndata: {event}\n\nevent: SSE_REPLY_END\ndata: {{\"end_type\":3}}\n\n");
                        if mode == "history" {
                            let ack = json!({"ack_client_meta":{"local_conversation_id":"local_synthetic","conversation_id":"123"},"query_list":[{"local_message_id":"m1"}]});
                            body = format!("event: SSE_ACK\ndata: {ack}\n\n{body}");
                        }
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

    #[tokio::test]
    async fn native_cdp_one_way_redact_new_conversation_binds_server_id_from_sse_ack() {
        const CHILD: &str = "VARYAI_DOUBAO_ONEWAY_ACK_CHILD";
        let Some(root) = std::env::var_os(CHILD) else {
            let temp = tempfile::tempdir().unwrap();
            let root = temp.path().canonicalize().unwrap();
            let status = std::process::Command::new(std::env::current_exe().unwrap())
                .args([
                    "--exact",
                    "services::doubao_work::restoration_transport_tests::native_cdp_one_way_redact_new_conversation_binds_server_id_from_sse_ack",
                ])
                .env(CHILD, &root)
                .env("CC_SWITCH_TEST_HOME", &root)
                .env("HOME", &root)
                .env("USERPROFILE", &root)
                .status()
                .unwrap();
            assert!(status.success());
            return;
        };
        let root = std::path::Path::new(&root);
        let db = Arc::new(
            varyai_backend::database::Database::init_native_at(&root.join("varyai.db")).unwrap(),
        );
        set_security_runtime_for_test(SecurityRuntimeConfig::default());
        varyai_backend::proxy::security::init_audit_logger(db.clone());

        for (case_idx, with_local_ids, server_conv_id) in
            [(0usize, true, "987654321"), (1usize, false, "987654322")]
        {
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let address = listener.local_addr().unwrap();
            let (stop, rx) = watch::channel(false);
            let active = AtomicBool::new(false);
            let server = tokio::spawn(async move {
                let (stream, _) = listener.accept().await.unwrap();
                let mut socket = tokio_tungstenite::accept_async(stream).await.unwrap();
                let mut sse_body = String::new();
                while let Some(Ok(Message::Text(raw))) = socket.next().await {
                    let value: Value = serde_json::from_str(&raw).unwrap();
                    let method = value["method"].as_str().unwrap();
                    let mut result = json!({});
                    if method == "Fetch.takeResponseBodyAsStream" {
                        result = json!({"stream": "s1"});
                    }
                    if method == "IO.read" {
                        result = json!({
                            "data": base64::engine::general_purpose::STANDARD.encode(&sse_body),
                            "base64Encoded": true,
                            "eof": true
                        });
                    }
                    if method == "Fetch.fulfillRequest" {
                        let delivered = base64::engine::general_purpose::STANDARD
                            .decode(value["params"]["body"].as_str().unwrap())
                            .unwrap();
                        assert_eq!(String::from_utf8(delivered).unwrap(), sse_body);
                        stop.send(true).unwrap();
                    }
                    socket
                        .send(Message::Text(
                            json!({"id": value["id"], "result": result})
                                .to_string()
                                .into(),
                        ))
                        .await
                        .unwrap();
                    if method == "Target.setAutoAttach" && value["params"]["autoAttach"] == true {
                        socket
                            .send(Message::Text(
                                json!({
                                    "method": "Target.attachedToTarget",
                                    "params": {"sessionId": "page1", "targetInfo": {"type": "page"}}
                                })
                                .to_string()
                                .into(),
                            ))
                            .await
                            .unwrap();
                    }
                    if method == "Runtime.runIfWaitingForDebugger" {
                        let mut msg = json!({
                            "content_block": [{
                                "block_type": 10000,
                                "content": {"text_block": {"text": format!("1380013800{case_idx}")}}
                            }]
                        });
                        if with_local_ids {
                            msg["local_message_id"] = json!("m1");
                        }
                        let mut client_meta = json!({"conversation_id": "0"});
                        if with_local_ids {
                            client_meta["local_conversation_id"] = json!("local_oneway");
                        }
                        let native = json!({
                            "client_meta": client_meta,
                            "messages": [msg]
                        });
                        socket
                            .send(Message::Text(
                                json!({
                                    "method": "Fetch.requestPaused",
                                    "sessionId": "page1",
                                    "params": {
                                        "requestId": "r1",
                                        "request": {
                                            "method": "POST",
                                            "url": "https://www.doubao.com/chat/completion",
                                            "postData": native.to_string()
                                        }
                                    }
                                })
                                .to_string()
                                .into(),
                            ))
                            .await
                            .unwrap();
                    }
                    if method == "Fetch.continueRequest"
                        && value["params"].get("postData").is_some()
                    {
                        let transmitted = base64::engine::general_purpose::STANDARD
                            .decode(value["params"]["postData"].as_str().unwrap())
                            .unwrap();
                        let native: Value = serde_json::from_slice(&transmitted).unwrap();
                        let text = native
                            .pointer("/messages/0/content_block/0/content/text_block/text")
                            .unwrap()
                            .as_str()
                            .unwrap();
                        assert!(!text.contains("1380013800"));
                        let mut ack = json!({
                            "ack_client_meta": {
                                "conversation_id": server_conv_id
                            }
                        });
                        if with_local_ids {
                            ack["ack_client_meta"]["local_conversation_id"] = json!("local_oneway");
                            ack["query_list"] = json!([{"local_message_id": "m1"}]);
                        }
                        sse_body = format!(
                            "event: SSE_ACK\ndata: not-json\n\nevent: SSE_ACK\ndata: {ack}\n\nevent: SSE_ACK\ndata: {ack}\n\nevent: SSE_REPLY_END\ndata: {{\"end_type\":3}}\n\n"
                        );
                        if with_local_ids {
                            let mut foreign_ack = ack.clone();
                            foreign_ack["ack_client_meta"]["local_conversation_id"] =
                                json!("foreign-local");
                            foreign_ack["ack_client_meta"]["conversation_id"] = json!("999999999");
                            sse_body = format!("event: SSE_ACK\ndata: {foreign_ack}\n\n{sse_body}");
                        }
                        socket
                            .send(Message::Text(
                                json!({
                                    "method": "Fetch.requestPaused",
                                    "sessionId": "page1",
                                    "params": {
                                        "requestId": "r1",
                                        "responseStatusCode": 200,
                                        "responseHeaders": [
                                            {"name": "Content-Type", "value": "text/event-stream"}
                                        ]
                                    }
                                })
                                .to_string()
                                .into(),
                            ))
                            .await
                            .unwrap();
                    }
                    if method == "Target.setAutoAttach" && value["params"]["autoAttach"] == false {
                        break;
                    }
                }
            });
            tokio::time::timeout(
                Duration::from_secs(10),
                connect(&format!("ws://{address}"), rx, &active),
            )
            .await
            .unwrap()
            .unwrap();
            server.await.unwrap();

            let expected_session = format!("doubaowork_{server_conv_id}");
            let deadline = tokio::time::Instant::now() + Duration::from_secs(10);
            loop {
                let count: i64 = db
                    .extension_connection()
                    .lock()
                    .unwrap()
                    .query_row(
                        "SELECT COUNT(DISTINCT id) FROM (
                            SELECT id,session_id FROM security_audit_logs WHERE app_type='doubaowork'
                              AND action_taken IN ('redact','redact_restore') AND session_id IS NOT NULL
                            UNION SELECT audit_id,session_id FROM security_history_redactions WHERE app_type='doubaowork'
                        ) WHERE session_id=?1",
                        [&expected_session],
                        |r| r.get(0),
                    )
                    .unwrap();
                if count == 1 {
                    break;
                }
                assert!(
                    tokio::time::Instant::now() < deadline,
                    "Doubao one-way redact new conversation case {case_idx} never bound {expected_session}"
                );
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
            let foreign_links: i64 = db
                .extension_connection()
                .lock()
                .unwrap()
                .query_row(
                    "SELECT COUNT(*) FROM security_history_redactions WHERE app_type='doubaowork' AND session_id='doubaowork_999999999'",
                    [],
                    |row| row.get(0),
                )
                .unwrap();
            assert_eq!(foreign_links, 0);
        }
    }
}

//! Read-only CDP Network observation; no Fetch interception or native permission changes.
use super::tool_reports::Reports;
use base64::Engine;
use futures::{SinkExt, StreamExt};
use serde_json::{json, Value};
use std::{
    collections::{HashMap, HashSet},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    time::{Duration, Instant},
};
use tokio::sync::watch;
use tokio_tungstenite::{
    tungstenite::{protocol::WebSocketConfig, Message},
    MaybeTlsStream, WebSocketStream,
};

type Socket = WebSocketStream<MaybeTlsStream<tokio::net::TcpStream>>;
type Key = (String, String);
const MAX_CHUNK: usize = 1024 * 1024;
struct Stream {
    parser: Reports,
    pending: Option<Vec<u8>>,
    finished: bool,
    started: Instant,
    bytes: usize,
}

fn completion(response: &Value) -> bool {
    response["status"] == 200
        && response["mimeType"] == "text/event-stream"
        && response["url"]
            .as_str()
            .and_then(|url| url::Url::parse(url).ok())
            .is_some_and(|url| {
                url.scheme() == "https"
                    && url.host_str() == Some("www.doubao.com")
                    && (url.path() == "/chat/completion"
                        || url.path().starts_with("/chat/completion/"))
            })
}

#[derive(Default)]
struct InvitationCompletions(HashMap<Key, InvitationRequest>);

struct InvitationRequest {
    started: Instant,
    successful_response: bool,
    received_body: bool,
}

impl InvitationCompletions {
    fn observe(&mut self, key: &Key, method: &str, params: &Value) -> bool {
        match method {
            "Network.requestWillBeSent" => {
                self.0.remove(key);
                let request = &params["request"];
                if self.0.len() < 32
                    && request["method"] == "POST"
                    && request["url"].as_str().is_some_and(|url| {
                        url::Url::parse(url).is_ok_and(|url| {
                            url.scheme() == "https"
                                && url.host_str() == Some("www.doubao.com")
                                && url.path() == "/chat/completion"
                        })
                    })
                {
                    self.0.insert(
                        key.clone(),
                        InvitationRequest {
                            started: Instant::now(),
                            successful_response: false,
                            received_body: false,
                        },
                    );
                }
            }
            "Network.responseReceived" => {
                if let Some(request) = self.0.get_mut(key) {
                    let response = &params["response"];
                    request.successful_response = completion(response)
                        && response["fromDiskCache"] != true
                        && response["fromServiceWorker"] != true;
                }
            }
            "Network.dataReceived" => {
                if let Some(request) = self.0.get_mut(key) {
                    request.received_body |= params["dataLength"].as_u64().is_some_and(|n| n > 0);
                }
            }
            "Network.loadingFinished" => {
                return self
                    .0
                    .remove(key)
                    .is_some_and(|request| request.successful_response && request.received_body)
            }
            "Network.loadingFailed" | "Network.requestServedFromCache" => {
                self.0.remove(key);
            }
            _ => {}
        }
        false
    }

    fn detach(&mut self, session: &str) {
        self.0.retain(|key, _| key.0 != session);
    }
}

fn tool_collection_enabled() -> bool {
    varyai_backend::services::tool_risk::runtime::collection_enabled()
}

fn page(target: &Value) -> bool {
    target["type"] == "page"
        && target["url"].as_str().is_some_and(|url| {
            url == "doubaowork://doubaowork-background/"
                || url.starts_with("doubaowork://doubaowork-chat/chat/")
        })
}
async fn send(
    socket: &mut Socket,
    next: &mut u64,
    session: Option<&str>,
    method: &str,
    params: Value,
) -> Result<u64, ()> {
    *next += 1;
    let mut value = json!({"id":next,"method":method,"params":params});
    if let Some(session) = session {
        value["sessionId"] = json!(session);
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

pub(super) async fn run(mut stop: watch::Receiver<bool>, legacy: Arc<AtomicBool>) {
    loop {
        if *stop.borrow() {
            return;
        }
        if tool_collection_enabled() || varyai_backend::star_invitation::needs_usage_days() {
            if let Some(endpoint) = super::discover().await {
                if connect(&endpoint, stop.clone(), &legacy).await.is_err() {
                    log::debug!("[ToolRisk] client=doubaowork report_observer=unavailable; native execution unchanged");
                }
            }
        }
        tokio::select! { _ = stop.changed() => return, _ = tokio::time::sleep(Duration::from_secs(1)) => {} }
    }
}

async fn connect(
    endpoint: &str,
    mut stop: watch::Receiver<bool>,
    legacy: &AtomicBool,
) -> Result<(), ()> {
    let config = WebSocketConfig::default()
        .max_message_size(Some(2 * MAX_CHUNK))
        .max_frame_size(Some(2 * MAX_CHUNK));
    let (mut socket, _) = tokio::time::timeout(
        Duration::from_secs(2),
        tokio_tungstenite::connect_async_with_config(endpoint, Some(config), false),
    )
    .await
    .map_err(|_| ())?
    .map_err(|_| ())?;
    let mut next = 0;
    send(&mut socket, &mut next, None, "Target.setAutoAttach", json!({"autoAttach":true,"waitForDebuggerOnStart":false,"flatten":true,"filter":[{"type":"page"},{"exclude":true}]})).await?;
    let mut sessions = HashSet::new();
    let mut streams: HashMap<Key, Stream> = HashMap::new();
    let mut pending: HashMap<u64, Key> = HashMap::new();
    let mut invitation = InvitationCompletions::default();
    let mut tool_generation = varyai_backend::services::tool_risk::runtime::collection_generation();
    let mut ticker = tokio::time::interval(Duration::from_secs(1));
    loop {
        if *stop.borrow()
            || (!tool_collection_enabled() && !varyai_backend::star_invitation::needs_usage_days())
        {
            break;
        }
        let item = tokio::select! {
            _ = stop.changed() => break,
            _ = ticker.tick() => {
                streams.retain(|_, s| s.started.elapsed() < Duration::from_secs(if s.pending.is_some() { 5 } else { 600 }));
                pending.retain(|_, key| streams.contains_key(key));
                invitation.0.retain(|_, request| request.started.elapsed() < Duration::from_secs(600));
                continue;
            }
            item = socket.next() => item,
        };
        let Some(Ok(message)) = item else {
            return Err(());
        };
        let raw = match message {
            Message::Text(raw) => raw,
            Message::Ping(data) => {
                socket.send(Message::Pong(data)).await.map_err(|_| ())?;
                continue;
            }
            Message::Pong(_) => continue,
            _ => return Err(()),
        };
        let event: Value = serde_json::from_str(&raw).map_err(|_| ())?;
        let collect_tools = tool_collection_enabled();
        let generation = varyai_backend::services::tool_risk::runtime::collection_generation();
        if !collect_tools || generation != tool_generation {
            streams.clear();
            pending.clear();
            tool_generation = generation;
        }
        if let Some(key) = event["id"].as_u64().and_then(|id| pending.remove(&id)) {
            let Some(stream) = streams.get_mut(&key) else {
                continue;
            };
            if event.get("error").is_some() {
                streams.remove(&key);
                continue;
            }
            let Some(bytes) = decode(event["result"]["bufferedData"].as_str().unwrap_or("")) else {
                streams.remove(&key);
                continue;
            };
            ingest(stream, &bytes, legacy);
            if let Some(bytes) = stream.pending.take() {
                ingest(stream, &bytes, legacy);
            }
            if stream.finished {
                streams.remove(&key);
            }
            continue;
        }
        let params = &event["params"];
        match event["method"].as_str() {
            Some("Target.attachedToTarget") => {
                let Some(session) = params["sessionId"].as_str() else {
                    continue;
                };
                if page(&params["targetInfo"]) && sessions.len() < 8 {
                    sessions.insert(session.to_owned());
                    send(&mut socket, &mut next, Some(session), "Network.enable", json!({"maxTotalBufferSize":MAX_CHUNK,"maxResourceBufferSize":MAX_CHUNK,"maxPostDataSize":0})).await?;
                } else {
                    send(
                        &mut socket,
                        &mut next,
                        None,
                        "Target.detachFromTarget",
                        json!({"sessionId":session}),
                    )
                    .await?;
                }
            }
            Some("Target.detachedFromTarget") => {
                if let Some(session) = params["sessionId"].as_str() {
                    sessions.remove(session);
                    streams.retain(|key, _| key.0 != session);
                    invitation.detach(session);
                }
            }
            Some(method) => {
                let (Some(session), Some(request)) =
                    (event["sessionId"].as_str(), params["requestId"].as_str())
                else {
                    continue;
                };
                if !sessions.contains(session) {
                    continue;
                }
                let key = (session.to_owned(), request.to_owned());
                if varyai_backend::star_invitation::needs_usage_days()
                    && invitation.observe(&key, method, params)
                {
                    varyai_backend::star_invitation::record_completed_model_request();
                }
                match method {
                    "Network.responseReceived"
                        if collect_tools
                            && completion(&params["response"])
                            && streams.len() < 8 =>
                    {
                        streams.insert(
                            key.clone(),
                            Stream {
                                parser: Reports::default(),
                                pending: Some(Vec::new()),
                                finished: false,
                                started: Instant::now(),
                                bytes: 0,
                            },
                        );
                        let id = send(
                            &mut socket,
                            &mut next,
                            Some(session),
                            "Network.streamResourceContent",
                            json!({"requestId":request}),
                        )
                        .await?;
                        pending.insert(id, key);
                    }
                    "Network.dataReceived" => {
                        let Some(data) = params["data"].as_str() else {
                            continue;
                        };
                        if let Some(stream) = streams.get_mut(&key) {
                            if let Some(bytes) = decode(data) {
                                if let Some(pending) = &mut stream.pending {
                                    if pending.len() + bytes.len() <= MAX_CHUNK {
                                        pending.extend(bytes);
                                    } else {
                                        streams.remove(&key);
                                    }
                                } else {
                                    ingest(stream, &bytes, legacy);
                                }
                            } else {
                                streams.remove(&key);
                            }
                        }
                    }
                    "Network.loadingFinished" => {
                        if let Some(stream) = streams.get_mut(&key) {
                            if stream.pending.is_some() {
                                stream.finished = true;
                            } else {
                                streams.remove(&key);
                            }
                        }
                    }
                    "Network.loadingFailed" => {
                        streams.remove(&key);
                    }
                    _ => {}
                }
            }
            _ => {}
        }
    }
    // Closing this observer's connection removes its Network subscriptions only.
    let _ = tokio::time::timeout(Duration::from_secs(1), socket.close(None)).await;
    Ok(())
}

fn decode(value: &str) -> Option<Vec<u8>> {
    if value.len() > MAX_CHUNK {
        return None;
    }
    base64::engine::general_purpose::STANDARD.decode(value).ok()
}
fn ingest(stream: &mut Stream, bytes: &[u8], legacy: &AtomicBool) {
    stream.bytes = stream.bytes.saturating_add(bytes.len());
    if stream.bytes > 16 * MAX_CHUNK {
        return;
    }
    for observation in stream.parser.feed(bytes) {
        // A working legacy pre-execution hook takes precedence over later reports.
        if !legacy.load(Ordering::Acquire)
            && varyai_backend::services::tool_risk::runtime::collection_enabled()
        {
            varyai_backend::proxy::tool_observation::channel::observe_native(observation);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn invitation_requires_a_completed_native_chat_post() {
        let mut tracker = InvitationCompletions::default();
        let key = ("page".to_owned(), "request".to_owned());
        let post =
            json!({"request":{"method":"POST","url":"https://www.doubao.com/chat/completion"}});
        let get =
            json!({"request":{"method":"GET","url":"https://www.doubao.com/chat/completion"}});
        let ok = json!({"response":{"status":200,"mimeType":"text/event-stream","url":"https://www.doubao.com/chat/completion"}});
        let failed = json!({"response":{"status":503,"mimeType":"text/event-stream","url":"https://www.doubao.com/chat/completion"}});
        let done = json!({"encodedDataLength":64});
        for (start, response, terminal, result) in [
            (&post, &ok, "Network.loadingFinished", true),
            (&post, &ok, "Network.loadingFailed", false),
            (&post, &failed, "Network.loadingFinished", false),
            (&get, &ok, "Network.loadingFinished", false),
        ] {
            assert!(!tracker.observe(&key, "Network.requestWillBeSent", start));
            assert!(!tracker.observe(&key, "Network.responseReceived", response));
            assert!(!tracker.observe(&key, "Network.dataReceived", &json!({"dataLength":32})));
            assert_eq!(tracker.observe(&key, terminal, &done), result);
            assert!(!tracker.observe(&key, terminal, &done));
        }
        tracker.observe(&key, "Network.requestWillBeSent", &post);
        tracker.observe(&key, "Network.responseReceived", &ok);
        tracker.detach("page");
        assert!(!tracker.observe(&key, "Network.loadingFinished", &done));
    }

    #[test]
    fn only_native_chat_pages_and_completion_streams_are_observed() {
        assert!(page(
            &json!({"type":"page","url":"doubaowork://doubaowork-chat/chat/synthetic"})
        ));
        assert!(!page(
            &json!({"type":"page","url":"https://www.doubao.com/"})
        ));
        for url in [
            "http://www.doubao.com/chat/completion",
            "https://other.invalid/chat/completion",
            "https://www.doubao.com/chat/completion-unknown",
        ] {
            assert!(!completion(
                &json!({"url":url,"status":200,"mimeType":"text/event-stream"})
            ));
        }
        assert!(completion(
            &json!({"url":"https://www.doubao.com/chat/completion","status":200,"mimeType":"text/event-stream"})
        ));
        assert!(decode("!").is_none());
        assert!(decode(&"a".repeat(MAX_CHUNK + 1)).is_none());
    }
}

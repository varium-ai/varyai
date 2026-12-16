use super::{
    gateway::{KeyPolicy, Period},
    intent::{Menu, Runtime, Session, Target},
    server::ProxyServer,
    ProxyConfig,
};
use crate::{
    database::Database,
    provider::Provider,
    services::{
        agent_clients::{self as native_clients, Backup},
        agent_connections::Receipt,
        intent_routing::RoutingGroup,
        pi_routing::catalog::Catalog,
    },
};
use axum::{
    extract::{DefaultBodyLimit, Request},
    http::{header, StatusCode},
    routing::post,
    Json, Router,
};
use http_body_util::BodyExt;
use serde_json::{json, Value};
use std::{
    collections::HashMap,
    sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    },
    time::Instant,
};

struct RoutingOnlySecurity(super::security::SecurityRuntimeConfig);

impl RoutingOnlySecurity {
    fn install() -> Self {
        let previous = Self((*super::security::get_security_runtime()).clone());
        super::security::runtime::set_security_runtime_for_test(Default::default());
        previous
    }
}

impl Drop for RoutingOnlySecurity {
    fn drop(&mut self) {
        super::security::runtime::set_security_runtime_for_test(self.0.clone());
    }
}

fn synthetic_menu(url: &str, token: &str) -> Menu {
    let group: RoutingGroup = serde_json::from_value(json!({
        "id": "large-body-group",
        "name": "Synthetic large body group",
        "revision": 0,
        "client": "codex",
        "enabled": true,
        "members": [{"id": "a", "providerId": "fixture", "modelId": "exact-model"}],
        "defaultMemberId": "a",
        "fallbackMemberIds": [],
        "intentRecognitionEnabled": false,
        "classifierTarget": null,
        "classificationBudgetMs": 2000,
        "rules": []
    }))
    .expect("valid synthetic group");
    Menu {
        token: token.into(),
        models: Default::default(),
        default_model: None,
        omitted_entries: 0,
        context_settings: Default::default(),
        groups: HashMap::from([(
            group.alias(),
            Arc::new(Session {
                group,
                targets: vec![Target {
                    fixed_effort: None,
                    provider_id: "fixture".into(),
                    model: "exact-model".into(),
                    upstream: None,
                    effort: Default::default(),
                    url: url.parse().expect("valid synthetic upstream url"),
                    headers: http::HeaderMap::from_iter([(
                        header::AUTHORIZATION,
                        http::HeaderValue::from_static("Bearer synthetic-upstream"),
                    )]),
                    official: false,
                    credentials: None,
                    scheduling: Arc::default(),
                }],
                classifier: None,
                client: reqwest::Client::builder()
                    .no_proxy()
                    .build()
                    .expect("client"),
                created: Instant::now(),
                bindings: Arc::default(),
            }),
        )]),
    }
}

async fn spawn_unlimited_upstream(
    received_bytes: Arc<AtomicUsize>,
    response_body: Value,
) -> Result<(std::net::SocketAddr, tokio::task::JoinHandle<()>), Box<dyn std::error::Error>> {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let addr = listener.local_addr()?;
    let task = tokio::spawn(async move {
        let app = Router::new()
            .fallback(post(move |request: Request| {
                let received_bytes = received_bytes.clone();
                let response_body = response_body.clone();
                async move {
                    let bytes = request
                        .into_body()
                        .collect()
                        .await
                        .expect("upstream body")
                        .to_bytes();
                    received_bytes.store(bytes.len(), Ordering::SeqCst);
                    Json(response_body)
                }
            }))
            .layer(DefaultBodyLimit::disable());
        let _ = axum::serve(listener, app).await;
    });
    Ok((addr, task))
}

#[tokio::test]
#[serial_test::serial]
async fn intent_responses_and_compact_accept_bodies_over_previous_8mib_limit(
) -> Result<(), Box<dyn std::error::Error>> {
    let _security = RoutingOnlySecurity::install();
    let received_bytes = Arc::new(AtomicUsize::new(0));
    let (upstream_addr, upstream_task) = spawn_unlimited_upstream(
        received_bytes.clone(),
        json!({
            "id": "resp_large",
            "object": "response",
            "status": "completed",
            "output": [{"type": "message", "role": "assistant", "content": [{"type": "output_text", "text": "synthetic-ok"}]}],
            "usage": {"input_tokens": 10, "output_tokens": 2, "total_tokens": 12}
        }),
    )
    .await?;

    let db = Arc::new(Database::memory()?);
    let runtime = Arc::new(Runtime::default());
    let menu = synthetic_menu(
        &format!("http://{upstream_addr}/v1/responses"),
        "synthetic-menu-token",
    );
    let alias = menu
        .groups
        .keys()
        .next()
        .cloned()
        .ok_or("missing synthetic alias")?;
    runtime.set_menu(Arc::new(menu.clone()))?;
    runtime.set_global(menu, db.routing_generation())?;

    let server = ProxyServer::new(
        ProxyConfig {
            listen_port: 0,
            ..Default::default()
        },
        db.clone(),
        None,
    )
    .with_intent_runtime(runtime);
    let info = server.start().await?;
    let client = reqwest::Client::builder().no_proxy().build()?;
    let base = format!("http://127.0.0.1:{}", info.port);

    // Strictly larger than the old 8 MiB limit on /intent/v1/responses.
    let large_text = "x".repeat(9 * 1024 * 1024);
    let payload = json!({
        "model": alias,
        "input": [{"role": "user", "content": [{"type": "input_text", "text": large_text}]}]
    })
    .to_string();
    assert!(payload.len() > 8 * 1024 * 1024);

    // 1. Uncompressed > 8 MiB request with gateway policy disabled.
    let response = client
        .post(format!("{base}/intent/v1/responses"))
        .bearer_auth("synthetic-menu-token")
        .header(header::CONTENT_TYPE, "application/json")
        .body(payload.clone())
        .send()
        .await?;
    assert_eq!(response.status(), StatusCode::OK);
    let body: Value = response.json().await?;
    assert_eq!(body["id"], "resp_large");
    assert!(received_bytes.load(Ordering::SeqCst) > 8 * 1024 * 1024);

    // 2. Zstd-compressed > 8 MiB request on /intent/v1/responses.
    received_bytes.store(0, Ordering::SeqCst);
    let compressed = zstd::stream::encode_all(payload.as_bytes(), 0)?;
    let response = client
        .post(format!("{base}/intent/v1/responses"))
        .bearer_auth("synthetic-menu-token")
        .header(header::CONTENT_TYPE, "application/json")
        .header(header::CONTENT_ENCODING, "zstd")
        .body(compressed)
        .send()
        .await?;
    assert_eq!(response.status(), StatusCode::OK);
    assert!(received_bytes.load(Ordering::SeqCst) > 8 * 1024 * 1024);

    // 3. > 8 MiB request on /intent/v1/responses/compact.
    received_bytes.store(0, Ordering::SeqCst);
    let response = client
        .post(format!("{base}/intent/v1/responses/compact"))
        .bearer_auth("synthetic-menu-token")
        .header(header::CONTENT_TYPE, "application/json")
        .body(payload.clone())
        .send()
        .await?;
    assert_eq!(response.status(), StatusCode::OK);
    assert!(received_bytes.load(Ordering::SeqCst) > 8 * 1024 * 1024);

    // 4. Malformed encoding & malformed JSON still return 400 (never 413).
    let bad_encoding = client
        .post(format!("{base}/intent/v1/responses"))
        .bearer_auth("synthetic-menu-token")
        .header(header::CONTENT_ENCODING, "zstd")
        .body("not-valid-zstd-stream")
        .send()
        .await?;
    assert_eq!(bad_encoding.status(), StatusCode::BAD_REQUEST);
    let err: Value = bad_encoding.json().await?;
    assert_eq!(err["error"]["code"], "routing_invalid_encoding");

    let bad_json = client
        .post(format!("{base}/intent/v1/responses"))
        .bearer_auth("synthetic-menu-token")
        .header(header::CONTENT_TYPE, "application/json")
        .body("{not-json")
        .send()
        .await?;
    assert_eq!(bad_json.status(), StatusCode::BAD_REQUEST);
    let err: Value = bad_json.json().await?;
    assert_eq!(err["error"]["code"], "routing_invalid_json");

    // 5. Gateway policy enabled: allowed large request succeeds; disallowed model is still rejected.
    let key = db.create_gateway_key(KeyPolicy {
        name: "Synthetic codex policy".into(),
        models: vec![alias],
        all_models: false,
        token_limit: None,
        period: Period::Never,
    })?;
    db.bind_gateway_agent("codex", Some(&key.key.id))?;
    received_bytes.store(0, Ordering::SeqCst);
    let allowed = client
        .post(format!("{base}/intent/v1/responses"))
        .bearer_auth("synthetic-menu-token")
        .header(header::CONTENT_TYPE, "application/json")
        .body(payload)
        .send()
        .await?;
    assert_eq!(allowed.status(), StatusCode::OK);
    assert!(received_bytes.load(Ordering::SeqCst) > 8 * 1024 * 1024);

    let denied = client
        .post(format!("{base}/intent/v1/responses"))
        .bearer_auth("synthetic-menu-token")
        .json(&json!({"model": "auto/other-group", "input": "synthetic"}))
        .send()
        .await?;
    assert_eq!(denied.status(), StatusCode::FORBIDDEN);

    server.stop().await?;
    upstream_task.abort();
    Ok(())
}

#[tokio::test]
#[serial_test::serial]
async fn connections_and_shared_intent_accept_bodies_over_previous_8mib_limit(
) -> Result<(), Box<dyn std::error::Error>> {
    let _security = RoutingOnlySecurity::install();
    let received_bytes = Arc::new(AtomicUsize::new(0));
    let (upstream_addr, upstream_task) = spawn_unlimited_upstream(
        received_bytes.clone(),
        json!({
            "id": "resp_conn",
            "object": "response",
            "status": "completed",
            "output": [{"type": "message", "role": "assistant", "content": [{"type": "output_text", "text": "synthetic-ok"}]}],
            "usage": {"input_tokens": 5, "output_tokens": 2, "total_tokens": 7}
        }),
    )
    .await?;

    let db = Arc::new(Database::memory()?);
    let runtime = Arc::new(Runtime::default());
    let menu = synthetic_menu(
        &format!("http://{upstream_addr}/v1/responses"),
        "synthetic-global-token",
    );
    let alias = menu
        .groups
        .keys()
        .next()
        .cloned()
        .ok_or("missing synthetic alias")?;
    runtime.set_global(menu, db.routing_generation())?;

    for app in ["claude", "claude-desktop", "trae", "kimi", "t3code"] {
        runtime.connections.install(&Receipt {
            app: app.into(),
            token: "synthetic-agent-token".into(),
            model: alias.clone(),
            model_map: Default::default(),
            visible_models: None,
            files: vec![],
            suspended: false,
            applied_at_ms: None,
        })?;
    }

    let server = ProxyServer::new(
        ProxyConfig {
            listen_port: 0,
            ..Default::default()
        },
        db.clone(),
        None,
    )
    .with_intent_runtime(runtime);
    let info = server.start().await?;
    let client = reqwest::Client::builder().no_proxy().build()?;
    let base = format!("http://127.0.0.1:{}", info.port);

    let large_text = "y".repeat(9 * 1024 * 1024);
    let payload = json!({
        "model": alias,
        "input": [{"role": "user", "content": [{"type": "input_text", "text": large_text}]}]
    })
    .to_string();

    for app in ["claude", "claude-desktop", "trae", "kimi", "t3code"] {
        received_bytes.store(0, Ordering::SeqCst);
        let response = client
            .post(format!("{base}/connections/{app}/v1/responses"))
            .bearer_auth("synthetic-agent-token")
            .header(header::CONTENT_TYPE, "application/json")
            .body(payload.clone())
            .send()
            .await?;
        assert_eq!(response.status(), StatusCode::OK, "app={app}");
        assert!(
            received_bytes.load(Ordering::SeqCst) > 8 * 1024 * 1024,
            "app={app}"
        );
    }

    // Compressed > 8 MiB request over /connections/claude/v1/responses.
    received_bytes.store(0, Ordering::SeqCst);
    let compressed = zstd::stream::encode_all(payload.as_bytes(), 0)?;
    let response = client
        .post(format!("{base}/connections/claude/v1/responses"))
        .bearer_auth("synthetic-agent-token")
        .header(header::CONTENT_TYPE, "application/json")
        .header(header::CONTENT_ENCODING, "zstd")
        .body(compressed)
        .send()
        .await?;
    assert_eq!(response.status(), StatusCode::OK);
    assert!(received_bytes.load(Ordering::SeqCst) > 8 * 1024 * 1024);

    // Invalid encoding on /connections/* returns 400 routing_invalid_encoding.
    let bad_encoding = client
        .post(format!("{base}/connections/claude/v1/responses"))
        .bearer_auth("synthetic-agent-token")
        .header(header::CONTENT_ENCODING, "zstd")
        .body("corrupt")
        .send()
        .await?;
    assert_eq!(bad_encoding.status(), StatusCode::BAD_REQUEST);
    let err: Value = bad_encoding.json().await?;
    assert_eq!(err["error"]["code"], "routing_invalid_encoding");

    server.stop().await?;
    upstream_task.abort();
    Ok(())
}

#[tokio::test]
#[serial_test::serial]
async fn pi_route_accepts_bodies_over_previous_32mib_limit(
) -> Result<(), Box<dyn std::error::Error>> {
    let _security = RoutingOnlySecurity::install();
    let received_bytes = Arc::new(AtomicUsize::new(0));
    let (upstream_addr, upstream_task) = spawn_unlimited_upstream(
        received_bytes.clone(),
        json!({
            "id": "chatcmpl_large",
            "object": "chat.completion",
            "model": "gpt-synthetic",
            "choices": [{"index": 0, "message": {"role": "assistant", "content": "ok"}, "finish_reason": "stop"}],
            "usage": {"prompt_tokens": 5, "completion_tokens": 1, "total_tokens": 6}
        }),
    )
    .await?;

    let pi_runtime = Arc::new(crate::services::pi_routing::Runtime::default());
    let provider = Provider::with_id(
        "source".into(),
        "Synthetic".into(),
        json!({
            "api": "openai-completions",
            "baseUrl": format!("http://{upstream_addr}/v1"),
            "apiKey": "synthetic-key",
            "models": [{"id": "gpt-synthetic"}]
        }),
        None,
    );
    let catalog = Catalog::build(
        &[provider],
        &["source".into()],
        "http://127.0.0.1:1",
        "synthetic-pi-token",
    )
    .map_err(|e| format!("pi catalog build failed: {e}"))?;
    let model_alias = catalog
        .targets
        .keys()
        .next()
        .cloned()
        .ok_or("missing pi target")?;
    *pi_runtime
        .catalog
        .write()
        .map_err(|_| "catalog write lock")? = Some(Arc::new(catalog));

    let server = ProxyServer::new(
        ProxyConfig {
            listen_port: 0,
            ..Default::default()
        },
        Arc::new(Database::memory()?),
        None,
    )
    .with_pi_runtime(pi_runtime);
    let info = server.start().await?;
    let client = reqwest::Client::builder().no_proxy().build()?;
    let base = format!("http://127.0.0.1:{}", info.port);

    // Strictly larger than the old 32 MiB Pi limit.
    let payload = format!(
        r#"{{"model":"{model_alias}","messages":[{{"role":"user","content":"{}"}}]}}"#,
        "p".repeat(33 * 1024 * 1024)
    );
    assert!(payload.len() > 32 * 1024 * 1024);

    let response = client
        .post(format!("{base}/pi/v1/chat/completions"))
        .bearer_auth("synthetic-pi-token")
        .header(header::CONTENT_TYPE, "application/json")
        .body(payload)
        .send()
        .await?;
    assert_eq!(response.status(), StatusCode::OK);
    assert!(received_bytes.load(Ordering::SeqCst) > 32 * 1024 * 1024);

    // Invalid encoding on /pi/* returns 400 pi_invalid_encoding.
    let bad_encoding = client
        .post(format!("{base}/pi/v1/chat/completions"))
        .bearer_auth("synthetic-pi-token")
        .header(header::CONTENT_ENCODING, "zstd")
        .body("corrupt")
        .send()
        .await?;
    assert_eq!(bad_encoding.status(), StatusCode::BAD_REQUEST);
    let err: Value = bad_encoding.json().await?;
    assert_eq!(err["error"]["code"], "pi_invalid_encoding");

    server.stop().await?;
    upstream_task.abort();
    Ok(())
}

#[tokio::test]
#[serial_test::serial]
async fn workbuddy_qoder_agent_clients_and_native_protocol_accept_bodies_over_100mib(
) -> Result<(), Box<dyn std::error::Error>> {
    let _security = RoutingOnlySecurity::install();
    let received_bytes = Arc::new(AtomicUsize::new(0));
    let (upstream_addr, upstream_task) = spawn_unlimited_upstream(
        received_bytes.clone(),
        json!({
            "id": "chatcmpl_101m",
            "object": "chat.completion",
            "model": "fixture",
            "choices": [{"index": 0, "message": {"role": "assistant", "content": "ok"}, "finish_reason": "stop"}],
            "usage": {"prompt_tokens": 5, "completion_tokens": 1, "total_tokens": 6}
        }),
    )
    .await?;

    let db = Arc::new(Database::memory()?);
    db.set_setting(crate::services::qoder_proxy::ENABLED_KEY, "true")?;
    db.set_setting(crate::services::trae_bridge::ENABLED_KEY, "false")?;

    // Qoder custom provider
    let qoder_provider = Provider::with_id(
        "qoder-api".into(),
        "Qoder API".into(),
        json!({
            "baseUrl": format!("http://{upstream_addr}/v1"),
            "apiKey": "synthetic-qoder-key",
            "protocol": "openai",
            "model": "fixture",
            "models": [{"model": "fixture"}]
        }),
        None,
    );
    db.save_provider("qoder", &qoder_provider)?;

    // Native protocol (Trae responses) provider
    let mut trae_provider = Provider::with_id(
        "trae-api".into(),
        "Trae API".into(),
        json!({
            "baseUrl": format!("http://{upstream_addr}/v1"),
            "apiKey": "synthetic-trae-key",
            "protocol": "openai-responses",
            "models": [{"model": "fixture"}]
        }),
        None,
    );
    trae_provider
        .meta
        .get_or_insert_with(Default::default)
        .live_config_managed = Some(true);
    db.save_provider("trae", &trae_provider)?;

    let server = ProxyServer::new(
        ProxyConfig {
            listen_port: 0,
            ..Default::default()
        },
        db.clone(),
        None,
    );
    server
        .set_workbuddy_upstream(Some(format!("http://{upstream_addr}/v2/chat/completions")))
        .await;
    let info = server.start().await?;
    let base = format!("http://127.0.0.1:{}", info.port);

    // Agent clients (Kimi) backup route
    let dir = tempfile::tempdir()?;
    let cfg_path = dir.path().join("config.toml");
    let mut doc = native_clients::Document::read("kimi", &cfg_path)?;
    doc.apply(
        "kimi",
        "kimi-api",
        "Kimi API",
        &json!({
            "baseUrl": format!("http://{upstream_addr}/v1"),
            "apiKey": "synthetic-kimi-key",
            "protocol": "openai",
            "models": [{"model": "fixture"}]
        }),
    )?;
    let routes = doc.route("kimi", &base)?;
    let kimi_local = routes
        .first()
        .ok_or("missing kimi route")?
        .local
        .trim_end_matches('/')
        .to_owned();
    db.save_live_backup(
        "kimi",
        &serde_json::to_string(&Backup {
            path: cfg_path,
            routes,
        })?,
    )
    .await?;
    db.set_setting(&native_clients::enabled_key("kimi"), "true")?;

    let client = reqwest::Client::builder().no_proxy().build()?;
    let filler = "a".repeat(101 * 1024 * 1024);
    let chat_payload =
        format!(r#"{{"model":"fixture","messages":[{{"role":"user","content":"{filler}"}}]}}"#);
    assert!(chat_payload.len() > 100 * 1024 * 1024);

    // 1. WorkBuddy (/workbuddy/v1/chat/completions)
    received_bytes.store(0, Ordering::SeqCst);
    let res = client
        .post(format!("{base}/workbuddy/v1/chat/completions"))
        .header(header::AUTHORIZATION, "Bearer synthetic-wb")
        .header(header::CONTENT_TYPE, "application/json")
        .body(chat_payload.clone())
        .send()
        .await?;
    assert_eq!(res.status(), StatusCode::OK, "workbuddy");
    assert!(received_bytes.load(Ordering::SeqCst) > 100 * 1024 * 1024);

    // 2. Qoder custom (/qoder/providers/:id/v1/chat/completions)
    received_bytes.store(0, Ordering::SeqCst);
    let res = client
        .post(format!(
            "{base}/qoder/providers/qoder-api/v1/chat/completions"
        ))
        .header(header::AUTHORIZATION, "Bearer varyai-local")
        .header(header::CONTENT_TYPE, "application/json")
        .body(chat_payload.clone())
        .send()
        .await?;
    assert_eq!(res.status(), StatusCode::OK, "qoder custom");
    assert!(received_bytes.load(Ordering::SeqCst) > 100 * 1024 * 1024);

    // 3. Agent clients (/agents/kimi/providers/:id/.../chat/completions)
    received_bytes.store(0, Ordering::SeqCst);
    let res = client
        .post(format!("{kimi_local}/chat/completions"))
        .header(header::AUTHORIZATION, "Bearer synthetic-kimi-key")
        .header(header::CONTENT_TYPE, "application/json")
        .body(chat_payload)
        .send()
        .await?;
    assert_eq!(res.status(), StatusCode::OK, "agent clients");
    assert!(received_bytes.load(Ordering::SeqCst) > 100 * 1024 * 1024);

    // 4. Native protocol (/upstream/trae/providers/trae-api/v1/responses)
    let responses_payload = format!(
        r#"{{"model":"fixture","input":[{{"role":"user","content":[{{"type":"input_text","text":"{filler}"}}]}}]}}"#
    );
    received_bytes.store(0, Ordering::SeqCst);
    let res = client
        .post(format!(
            "{base}/upstream/trae/providers/trae-api/v1/responses"
        ))
        .header(header::AUTHORIZATION, "Bearer varyai-local")
        .header(header::CONTENT_TYPE, "application/json")
        .body(responses_payload)
        .send()
        .await?;
    assert_eq!(res.status(), StatusCode::OK, "native protocol");
    assert!(received_bytes.load(Ordering::SeqCst) > 100 * 1024 * 1024);

    // 5. Qoder official passthrough (qoder::handle_official)
    let official_listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let official_addr = official_listener.local_addr()?;
    let official_state = super::qoder::OfficialState {
        traces: Arc::default(),
        db: db.clone(),
        upstream: format!("http://{upstream_addr}"),
    };
    let official_task = tokio::spawn(async move {
        let app = Router::new()
            .fallback(axum::routing::any(super::qoder::handle_official))
            .layer(DefaultBodyLimit::disable())
            .with_state(official_state);
        let _ = axum::serve(official_listener, app).await;
    });
    received_bytes.store(0, Ordering::SeqCst);
    let res = client
        .post(format!("http://{official_addr}/algo/api/v2/passthrough"))
        .body(filler)
        .send()
        .await?;
    assert_eq!(res.status(), StatusCode::OK, "qoder official");
    assert!(received_bytes.load(Ordering::SeqCst) > 100 * 1024 * 1024);

    official_task.abort();
    server.stop().await?;
    upstream_task.abort();
    Ok(())
}

#[tokio::test]
#[serial_test::serial]
async fn server_default_limit_and_gateway_routes_accept_bodies_over_previous_200mib_limit(
) -> Result<(), Box<dyn std::error::Error>> {
    use axum::body::Body;
    use futures::StreamExt;
    use tower::Service;

    let _security = RoutingOnlySecurity::install();
    let db = Arc::new(Database::memory()?);
    let key = db.create_gateway_key(KeyPolicy {
        name: "Synthetic gateway unlimited".into(),
        models: vec![],
        all_models: true,
        token_limit: None,
        period: Period::Never,
    })?;
    db.bind_gateway_agent("codex", Some(&key.key.id))?;

    let received_bytes = Arc::new(AtomicUsize::new(0));
    let (upstream_addr, upstream_task) = spawn_unlimited_upstream(
        received_bytes.clone(),
        json!({
            "id": "resp_gw_201m",
            "object": "response",
            "status": "completed",
            "output": [{"type": "message", "role": "assistant", "content": [{"type": "output_text", "text": "ok"}]}],
            "usage": {"input_tokens": 2, "output_tokens": 1, "total_tokens": 3}
        }),
    )
    .await?;

    let runtime = Arc::new(Runtime::default());
    let menu = synthetic_menu(
        &format!("http://{upstream_addr}/v1/responses"),
        "synthetic-gw-menu",
    );
    let alias = menu
        .groups
        .keys()
        .next()
        .cloned()
        .ok_or("missing synthetic alias")?;
    runtime.set_menu(Arc::new(menu.clone()))?;
    runtime.set_global(menu, db.routing_generation())?;

    let proxy = ProxyServer::new(
        ProxyConfig {
            listen_port: 0,
            ..Default::default()
        },
        db.clone(),
        None,
    )
    .with_intent_runtime(runtime);
    let mut router = proxy.build_router();

    const ABOVE_200_MIB: usize = 201 * 1024 * 1024;
    const CHUNK: &[u8] = &[b' '; 1024 * 1024];

    // 1. Bound agent through gateway::enforce_agent (bindings.rs) + /intent/v1/responses
    //    accepts > 200 MiB without <body_too_large> or 413.
    let intent_prefix = bytes::Bytes::from(json!({"model": alias, "input": "ok"}).to_string());
    let intent_stream = futures::stream::once(
        async move { Ok::<_, std::io::Error>(intent_prefix) },
    )
    .chain(futures::stream::iter(
        (0..201).map(|_| Ok::<_, std::io::Error>(bytes::Bytes::from_static(CHUNK))),
    ));
    let intent_response = router
        .call(
            Request::post("/intent/v1/responses")
                .header(header::AUTHORIZATION, "Bearer synthetic-gw-menu")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from_stream(intent_stream))?,
        )
        .await?;
    assert_eq!(intent_response.status(), StatusCode::OK);
    assert!(received_bytes.load(Ordering::SeqCst) > 0);

    // 2. /gateway/v1/responses (ingress.rs) + shared intent accept > 200 MiB without 413.
    received_bytes.store(0, Ordering::SeqCst);
    let gw_prefix = bytes::Bytes::from(json!({"model": alias, "input": "ok"}).to_string());
    let gw_stream = futures::stream::once(async move { Ok::<_, std::io::Error>(gw_prefix) }).chain(
        futures::stream::iter(
            (0..201).map(|_| Ok::<_, std::io::Error>(bytes::Bytes::from_static(CHUNK))),
        ),
    );
    let gw_response = router
        .call(
            Request::post("/gateway/v1/responses")
                .header(header::AUTHORIZATION, format!("Bearer {}", key.secret))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from_stream(gw_stream))?,
        )
        .await?;
    assert_eq!(gw_response.status(), StatusCode::OK);
    assert!(received_bytes.load(Ordering::SeqCst) > 0);

    // 3. Direct Json extractor route (/private/trae/audit) on ProxyServer does NOT reject > 200 MiB with 413.
    let audit_prefix = bytes::Bytes::from_static(br#"{"health":true}"#);
    let audit_stream = futures::stream::once(async move { Ok::<_, std::io::Error>(audit_prefix) })
        .chain(futures::stream::iter((0..201).map(|_| {
            Ok::<_, std::io::Error>(bytes::Bytes::from_static(CHUNK))
        })));
    let audit_response = router
        .call(
            Request::post("/private/trae/audit")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from_stream(audit_stream))?,
        )
        .await?;
    // Unauthorized (no TRAE bridge token), NOT 413 Payload Too Large!
    assert_ne!(audit_response.status(), StatusCode::PAYLOAD_TOO_LARGE);
    assert_eq!(audit_response.status(), StatusCode::UNAUTHORIZED);
    let _ = ABOVE_200_MIB;

    upstream_task.abort();
    Ok(())
}

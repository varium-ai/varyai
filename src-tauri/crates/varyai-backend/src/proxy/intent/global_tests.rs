use super::*;
use crate::{
    database::Database,
    proxy::{
        gateway::{KeyPolicy, Period},
        server::ProxyServer,
        ProxyConfig,
    },
};
use axum::{routing::post, Json, Router};

pub(super) struct RoutingOnlySecurity(crate::proxy::security::SecurityRuntimeConfig);

impl RoutingOnlySecurity {
    pub(super) fn install() -> Self {
        let previous = Self((*crate::proxy::security::get_security_runtime()).clone());
        crate::proxy::security::runtime::set_security_runtime_for_test(Default::default());
        previous
    }
}

impl Drop for RoutingOnlySecurity {
    fn drop(&mut self) {
        crate::proxy::security::runtime::set_security_runtime_for_test(self.0.clone());
    }
}

pub(super) fn group() -> RoutingGroup {
    serde_json::from_value(json!({"id":"global-fixture","name":"Synthetic global","revision":0,"client":"codex","enabled":true,
        "members":[{"id":"a","providerId":"fixture","modelId":"exact-model"}],"defaultMemberId":"a","fallbackMemberIds":[],
        "intentRecognitionEnabled":false,"classifierTarget":null,"classificationBudgetMs":2000,"rules":[],"levels":["low","max"]})).unwrap()
}
pub(super) fn menu(url: &str) -> Menu {
    let group = group();
    Menu {
        token: "synthetic-local-token".into(),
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
                    url: url.parse().unwrap(),
                    headers: http::HeaderMap::from_iter([(
                        header::AUTHORIZATION,
                        http::HeaderValue::from_static("Bearer synthetic-upstream"),
                    )]),
                    official: false,
                    credentials: None,
                    scheduling: Arc::default(),
                }],
                classifier: None,
                client: reqwest::Client::builder().no_proxy().build().unwrap(),
                created: Instant::now(),
                bindings: Arc::default(),
            }),
        )]),
    }
}

#[tokio::test]
#[serial_test::serial]
async fn deepseek_single_model_returns_final_protocol_rejection(
) -> Result<(), Box<dyn std::error::Error>> {
    assert_deepseek_protocol_rejection(false).await
}

#[tokio::test]
#[serial_test::serial]
async fn deepseek_single_model_keeps_rejection_after_protocol_disconnect(
) -> Result<(), Box<dyn std::error::Error>> {
    assert_deepseek_protocol_rejection(true).await
}

async fn assert_deepseek_protocol_rejection(
    disconnect: bool,
) -> Result<(), Box<dyn std::error::Error>> {
    use crate::services::{
        agent_connections::Receipt,
        intent_routing::menu::{direct_id, prepare},
        routing_upstreams::{resolve_provider, RoutingUpstream},
    };
    let _security = RoutingOnlySecurity::install();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let address = listener.local_addr()?;
    let disconnect_listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let alternate_address = if disconnect {
        disconnect_listener.local_addr()?
    } else {
        address
    };
    let (disconnect_sent, mut disconnect_seen) = tokio::sync::mpsc::unbounded_channel();
    let broken = tokio::spawn(async move {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        while let Ok((mut socket, _)) = disconnect_listener.accept().await {
            let mut buf = [0u8; 4096];
            if socket.read(&mut buf).await.is_ok_and(|size| size > 0) {
                let _ = disconnect_sent.send(());
            }
            let _ = socket.shutdown().await;
        }
    });
    let (sent, mut seen) = tokio::sync::mpsc::unbounded_channel();
    let upstream = tokio::spawn(async move {
        let app = Router::new().route(
            "/*path",
            post(move |uri: http::Uri, Json(body): Json<Value>| {
                let sent = sent.clone();
                async move {
                    let path = uri.path().to_owned();
                    let _ = sent.send((path.clone(), body["model"].clone()));
                    (
                        StatusCode::TOO_MANY_REQUESTS,
                        [
                            (header::CONTENT_TYPE, "text/plain"),
                            (header::RETRY_AFTER, "29"),
                        ],
                        format!("Capacity limit at {path}\n"),
                    )
                }
            }),
        );
        axum::serve(listener, app).await
    });
    let upstream_config: RoutingUpstream = serde_json::from_value(json!({
        "schemaVersion": 1, "id": "one-model", "name": "Fixture", "revision": 1, "hasApiKey": false,
        "source": {"kind": "api", "baseUrl": format!("http://{address}/v1"), "apiFormat": "openai_chat", "apiKey": "synthetic-key", "mode": "picked", "models": [{"model":"only-model"}], "catalog": [{"model":"only-model"}]},
        "transport": {"endpoints": {"openai_chat":format!("http://{address}/v1"), "openai_responses":format!("http://{alternate_address}/v1"), "anthropic":format!("http://{alternate_address}")}, "fullUrl":false}
    }))?;
    let dir = tempfile::tempdir()?;
    let manager = Arc::new(
        crate::proxy::providers::codex_oauth_auth::CodexOAuthManager::new(dir.path().to_owned()),
    );
    let menu = prepare(
        manager,
        vec![resolve_provider(&upstream_config)?],
        vec![],
        None,
    )
    .await?;
    let alias = format!("vary-provider/{}", direct_id("one-model", "only-model"));
    let runtime = Arc::new(Runtime::default());
    runtime.connections.install(&Receipt {
        app: "deepseek-harness".into(),
        token: "synthetic-harness".into(),
        model: alias.clone(),
        model_map: Default::default(),
        visible_models: None,
        files: vec![],
        suspended: false,
        applied_at_ms: None,
    })?;
    runtime.set_global(menu, 0)?;
    let server = ProxyServer::new(
        ProxyConfig {
            listen_port: 0,
            ..Default::default()
        },
        Arc::new(Database::memory()?),
        None,
    )
    .with_intent_runtime(runtime);
    let info = server.start().await?;
    let response = reqwest::Client::builder().no_proxy().build()?
        .post(format!("http://127.0.0.1:{}/connections/deepseek-harness/v1/chat/completions", info.port))
        .bearer_auth("synthetic-harness")
        .json(&json!({"model":alias,"messages":[{"role":"user","content":"Write a short reply"}],"stream":true}))
        .send().await?;
    if disconnect {
        disconnect_seen.try_recv()?;
    }
    assert_eq!(response.status(), StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(response.headers()[header::RETRY_AFTER], "29");
    let mut tried = Vec::new();
    while let Ok((path, model)) = seen.try_recv() {
        assert_eq!(model, "only-model");
        tried.push(path);
    }
    assert_eq!(tried.len(), if disconnect { 1 } else { 3 });
    assert_eq!(tried[0], "/v1/chat/completions");
    if !disconnect {
        assert!(tried.iter().any(|path| path == "/v1/responses"));
        assert!(tried.iter().any(|path| path == "/v1/messages"));
    }
    let last = tried.last().ok_or("missing upstream request")?;
    assert_eq!(
        response.text().await?,
        format!("Capacity limit at {last}\n")
    );
    server.stop().await?;
    upstream.abort();
    broken.abort();
    Ok(())
}

#[tokio::test]
#[serial_test::serial]
async fn agent_bound_model_allowlist_supports_groups_and_direct_members(
) -> Result<(), Box<dyn std::error::Error>> {
    use crate::services::{agent_connections::Receipt, intent_routing::menu::direct_id};
    use std::sync::atomic::{AtomicBool, AtomicU16, AtomicUsize, Ordering};

    let _security = RoutingOnlySecurity::install();

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let address = listener.local_addr()?;
    let denied_requests = Arc::new(AtomicUsize::new(0));
    let permitted_requests = Arc::new(AtomicUsize::new(0));
    let fail_permitted = Arc::new(AtomicBool::new(false));
    let primary_rejection = Arc::new(AtomicU16::new(200));
    let denied = denied_requests.clone();
    let permitted = permitted_requests.clone();
    let fail = fail_permitted.clone();
    let reject = primary_rejection.clone();
    let task = tokio::spawn(async move {
        let app = Router::new().route("/*path", post(move |uri: http::Uri| {
            let denied = denied.clone();
            let permitted = permitted.clone();
            let fail = fail.clone();
            let reject = reject.clone();
            async move {
                if uri.path() == "/permitted/responses" {
                    permitted.fetch_add(1, Ordering::SeqCst);
                    if fail.load(Ordering::SeqCst) {
                        return (StatusCode::BAD_GATEWAY, Json(json!({"error":{"message":"Synthetic failure"}})));
                    }
                } else {
                    denied.fetch_add(1, Ordering::SeqCst);
                    let status = reject.load(Ordering::SeqCst);
                    if status != 200 {
                        return (StatusCode::from_u16(status).expect("synthetic status"), Json(json!({"error":{"message":"Synthetic upstream failure"}})));
                    }
                }
                (StatusCode::OK, Json(json!({"id":"synthetic-response","object":"response","status":"completed","model":"exact-model","output":[{"type":"message","role":"assistant","content":[{"type":"output_text","text":"Synthetic response"}]}],"usage":{"input_tokens":1,"output_tokens":1,"total_tokens":2}})))
            }
        }));
        axum::serve(listener, app).await
    });
    let mut resource = menu(&format!("http://{address}/permitted/responses"));
    let alias = group().alias();
    let permitted_alias = format!("vary-provider/{}", direct_id("fixture", "exact-model"));
    let session = Arc::make_mut(resource.groups.get_mut(&alias).ok_or("missing group")?);
    let mut direct = session.clone();
    direct.group.id = direct_id("fixture", "exact-model");
    direct.group.enabled = false;
    direct.group.model_alias = Some(permitted_alias.clone());
    direct.bindings = Arc::default();
    let mut forbidden_member = session.group.members[0].clone();
    forbidden_member.id = "unlisted".into();
    forbidden_member.provider_id = "other-supplier".into();
    session.group.members.insert(0, forbidden_member);
    session.group.default_member_id = "unlisted".into();
    session.group.fallback_member_ids = vec!["a".into()];
    let mut forbidden = session.targets[0].clone();
    forbidden.provider_id = "other-supplier".into();
    forbidden.url = format!("http://{address}/unlisted/responses").parse()?;
    let primary_scheduling = forbidden.scheduling.clone();
    session.targets.insert(0, forbidden);
    let outside_alias = format!("vary-provider/{}", direct_id("outside", "exact-model"));
    let mut outside = direct.clone();
    outside.group.id = direct_id("outside", "exact-model");
    outside.group.model_alias = Some(outside_alias.clone());
    outside.bindings = Arc::default();
    outside.group.members[0].provider_id = "outside".into();
    outside.targets[0].provider_id = "outside".into();
    outside.targets[0].url = format!("http://{address}/outside/responses").parse()?;
    let mut overlapping = session.clone();
    overlapping.group.id = "overlapping-fixture".into();
    overlapping.bindings = Arc::default();
    overlapping.group.fallback_member_ids.clear();
    overlapping.group.members[0].provider_id = "outside".into();
    overlapping.targets[0] = outside.targets[0].clone();
    let overlapping_alias = overlapping.group.alias();
    let mut published_outside = outside.clone();
    published_outside.group.id = "published-outside-fixture".into();
    published_outside.group.enabled = true;
    published_outside.group.model_alias = None;
    let published_outside_alias = published_outside.group.alias();
    let mut unpublished = direct.clone();
    unpublished.group.id = "unpublished-fixture".into();
    unpublished.group.enabled = false;
    unpublished.group.model_alias = None;
    let unpublished_alias = unpublished.group.alias();
    resource
        .groups
        .insert(permitted_alias.clone(), Arc::new(direct));
    resource
        .groups
        .insert(outside_alias.clone(), Arc::new(outside));
    resource
        .groups
        .insert(overlapping_alias.clone(), Arc::new(overlapping));
    resource
        .groups
        .insert(published_outside_alias.clone(), Arc::new(published_outside));
    resource
        .groups
        .insert(unpublished_alias.clone(), Arc::new(unpublished));

    for session in resource.groups.values_mut() {
        for target in &mut Arc::make_mut(session).targets {
            let root = target.url.as_str().trim_end_matches("/responses");
            let mut provider = super::template_agent_matrix_tests::static_provider(
                &target.provider_id,
                root,
                "openai_responses",
            );
            provider.settings_config["base_url"] = json!(root);
            provider.settings_config["config"] = json!(format!(
                "model_provider = 'p'\n[model_providers.p]\nbase_url = '{root}'\nwire_api = 'responses'\n"
            ));
            target.upstream = Some(provider);
        }
    }

    let db = Arc::new(Database::memory()?);
    let mut policy = KeyPolicy {
        name: "Synthetic member policy".into(),
        models: vec![permitted_alias.clone()],
        all_models: false,
        token_limit: None,
        period: Period::Never,
    };
    let key = db.create_gateway_key(policy.clone())?;
    let runtime = Arc::new(Runtime::default());
    let apps = [
        "claude",
        "claude-desktop",
        "gemini",
        "grokbuild",
        "opencode",
        "hermes",
        "pi",
        "workbuddy",
        "workbuddy-ai",
        "qoder",
        "trae",
        "trae-intl",
        "kimi",
        "qwen",
        "zcode",
        "deepseek-harness",
        "t3code",
        "bosagent",
    ];
    for app in apps {
        db.bind_gateway_agent(app, Some(&key.key.id))?;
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
    db.bind_gateway_agent("codex", Some(&key.key.id))?;
    let native_home = tempfile::tempdir()?;
    runtime
        .native
        .prepare_checkpoints(&native_home.path().join("checkpoint.key"))?;
    let codex_menu = Arc::new(resource.clone());
    runtime.set_menu(codex_menu.clone())?;
    runtime.native.publish_menu(
        codex_menu,
        json!({"models":[]}),
        [
            ("synthetic-wire-group".to_owned(), alias.clone()),
            ("synthetic-wire-direct".to_owned(), permitted_alias.clone()),
            ("synthetic-wire-outside".to_owned(), outside_alias.clone()),
        ]
        .into_iter()
        .collect(),
    )?;
    runtime.set_global(resource, db.routing_generation())?;
    let proxy = ProxyServer::new(
        ProxyConfig {
            listen_port: 0,
            ..Default::default()
        },
        db.clone(),
        None,
    )
    .with_intent_runtime(runtime.clone());
    let info = proxy.start().await?;
    let client = reqwest::Client::builder().no_proxy().build()?;
    let local = format!("http://127.0.0.1:{}", info.port);
    let send = |app: &str, model: &str| {
        let (endpoint, body) = if app == "bosagent" {
            (
                "chat/completions",
                json!({"model":model,"messages":[{"role":"user","content":"Synthetic request"}]}),
            )
        } else {
            (
                "responses",
                json!({"model":model,"input":"Synthetic request"}),
            )
        };
        client
            .post(format!("{local}/connections/{app}/v1/{endpoint}"))
            .bearer_auth("synthetic-agent-token")
            .json(&body)
            .send()
    };
    let direct_response = send("deepseek-harness", &permitted_alias).await?;
    let direct_status = direct_response.status();
    let direct_reply: Value = direct_response.json().await?;
    assert_eq!(
        direct_status,
        StatusCode::OK,
        "direct error code: {}",
        direct_reply["error"]["code"]
    );
    for app in apps {
        let response = send(app, &alias).await?;
        let status = response.status();
        let reply: Value = response.json().await?;
        assert_eq!(
            status,
            StatusCode::OK,
            "{app} policy error code: {}",
            reply["error"]["code"]
        );
        if app == "bosagent" {
            assert_eq!(
                reply["choices"][0]["message"]["content"],
                "Synthetic response"
            );
        }
    }
    let codex_ingress = [
        ("/intent/v1/responses", "synthetic-local-token"),
        ("/backend-api/codex/responses", "synthetic-codex-token"),
    ];
    let send_codex = |path: &str, token: &str, model: &str| {
        client
            .post(format!("{local}{path}"))
            .bearer_auth(token)
            .json(&json!({"model":model,"input":"Synthetic request"}))
            .send()
    };
    for (path, token) in codex_ingress {
        let response = send_codex(path, token, "synthetic-wire-group").await?;
        let status = response.status();
        let reply: Value = response.json().await?;
        assert_eq!(
            status,
            StatusCode::OK,
            "{path} policy error code: {}",
            reply["error"]["code"]
        );
    }
    let v1_models: Value = client
        .get(format!("http://127.0.0.1:{}/gateway/v1/models", info.port))
        .bearer_auth(&key.secret)
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;
    let v1_ids = v1_models["data"]
        .as_array()
        .ok_or("missing /gateway/v1/models data")?
        .iter()
        .filter_map(|entry| entry["id"].as_str())
        .collect::<Vec<_>>();
    assert!(v1_ids.contains(&alias.as_str()));
    assert!(v1_ids.contains(&overlapping_alias.as_str()));
    assert!(v1_ids.contains(&permitted_alias.as_str()));
    assert!(!v1_ids.contains(&published_outside_alias.as_str()));
    assert!(!v1_ids.contains(&outside_alias.as_str()));
    assert!(!v1_ids.contains(&unpublished_alias.as_str()));
    let v1beta_models: Value = client
        .get(format!(
            "http://127.0.0.1:{}/gateway/v1beta/models",
            info.port
        ))
        .bearer_auth(&key.secret)
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;
    let v1beta_entries = v1beta_models["models"]
        .as_array()
        .ok_or("missing /gateway/v1beta/models")?;
    let v1beta_ids = v1beta_entries
        .iter()
        .filter_map(|entry| {
            entry["name"]
                .as_str()
                .and_then(|n| n.strip_prefix("models/"))
        })
        .collect::<Vec<_>>();
    assert!(v1beta_ids.contains(&alias.as_str()));
    assert!(v1beta_ids.contains(&overlapping_alias.as_str()));
    assert!(v1beta_ids.contains(&permitted_alias.as_str()));
    assert!(!v1beta_ids.contains(&published_outside_alias.as_str()));
    assert!(!v1beta_ids.contains(&outside_alias.as_str()));
    assert!(!v1beta_ids.contains(&unpublished_alias.as_str()));
    assert!(v1beta_entries
        .iter()
        .all(|entry| entry["displayName"].as_str().is_some_and(|s| !s.is_empty())));

    let external_ok = client
        .post(format!(
            "http://127.0.0.1:{}/gateway/v1/responses",
            info.port
        ))
        .bearer_auth(&key.secret)
        .json(&json!({"model":&alias,"input":"Synthetic request"}))
        .send()
        .await?;
    assert_eq!(external_ok.status(), StatusCode::OK);
    assert_eq!(denied_requests.load(Ordering::SeqCst), 0);

    fail_permitted.store(true, Ordering::SeqCst);
    let agent_fail = send("deepseek-harness", &alias).await?;
    assert_eq!(agent_fail.status(), StatusCode::BAD_GATEWAY);
    assert_eq!(
        agent_fail.bytes().await?.as_ref(),
        br#"{"error":{"message":"Synthetic failure"}}"#
    );
    assert_eq!(denied_requests.load(Ordering::SeqCst), 0);
    assert!(permitted_requests.load(Ordering::SeqCst) >= 3);

    let external_fail = client
        .post(format!(
            "http://127.0.0.1:{}/gateway/v1/responses",
            info.port
        ))
        .bearer_auth(&key.secret)
        .json(&json!({"model":&alias,"input":"Synthetic request"}))
        .send()
        .await?;
    assert_eq!(external_fail.status(), StatusCode::BAD_GATEWAY);
    assert_eq!(
        external_fail.bytes().await?.as_ref(),
        br#"{"error":{"message":"Synthetic failure"}}"#
    );
    assert_eq!(denied_requests.load(Ordering::SeqCst), 0);
    policy.token_limit = Some(0);
    db.update_gateway_key(&key.key.id, policy.clone())?;
    let used = permitted_requests.load(Ordering::SeqCst);
    let exhausted = send("deepseek-harness", &alias).await?;
    assert_eq!(exhausted.status(), StatusCode::PAYMENT_REQUIRED);
    assert_eq!(
        exhausted.json::<Value>().await?["error"]["code"],
        "gateway_budget_exhausted"
    );
    assert_eq!(permitted_requests.load(Ordering::SeqCst), used);

    policy.token_limit = None;
    policy.models = vec!["unrelated-model".into()];
    db.update_gateway_key(&key.key.id, policy)?;
    let denied = send("deepseek-harness", &alias).await?;
    assert_eq!(denied.status(), StatusCode::FORBIDDEN);
    assert_eq!(
        denied.json::<Value>().await?["error"]["code"],
        "model_not_allowed"
    );
    assert_eq!(denied_requests.load(Ordering::SeqCst), 0);

    fail_permitted.store(false, Ordering::SeqCst);
    let mut policy = key.key.policy.clone();
    policy.models = vec![alias.clone()];
    db.update_gateway_key(&key.key.id, policy.clone())?;
    for app in apps {
        let response = send(app, &permitted_alias).await?;
        let status = response.status();
        let reply: Value = response.json().await?;
        assert_eq!(
            status,
            StatusCode::OK,
            "{app} should be able to select a member model directly: {}",
            reply["error"]["code"]
        );
        let denied = send(app, &outside_alias).await?;
        assert_eq!(denied.status(), StatusCode::FORBIDDEN, "{app}");
        assert_eq!(
            denied.json::<Value>().await?["error"]["code"],
            "model_not_allowed",
            "{app}"
        );
    }
    for (path, token) in codex_ingress {
        assert_eq!(
            send_codex(path, token, "synthetic-wire-direct")
                .await?
                .status(),
            StatusCode::OK,
            "{path} should accept a direct member selected by its client alias"
        );
        let denied = send_codex(path, token, "synthetic-wire-outside").await?;
        assert_eq!(denied.status(), StatusCode::FORBIDDEN, "{path}");
        assert_eq!(
            denied.json::<Value>().await?["error"]["code"],
            "model_not_allowed",
            "{path}"
        );
    }
    assert_eq!(
        send("deepseek-harness", &alias).await?.status(),
        StatusCode::OK
    );
    let counts = || {
        (
            denied_requests.load(Ordering::SeqCst),
            permitted_requests.load(Ordering::SeqCst),
        )
    };
    let (primary_before, fallback_before) = counts();
    let routes: Vec<_> = apps
        .into_iter()
        .map(|app| {
            let endpoint = if app == "bosagent" {
                "chat/completions"
            } else {
                "responses"
            };
            (
                format!("/connections/{app}/v1/{endpoint}"),
                "synthetic-agent-token",
                alias.as_str(),
            )
        })
        .chain(
            codex_ingress
                .into_iter()
                .map(|(path, token)| (path.to_owned(), token, "synthetic-wire-group")),
        )
        .chain(std::iter::once((
            "/gateway/v1/responses".to_owned(),
            key.secret.as_str(),
            alias.as_str(),
        )))
        .collect();
    for status in [402, 520] {
        primary_rejection.store(status, Ordering::SeqCst);
        for (path, token, model) in &routes {
            let prompt = format!("Synthetic fallback for {status} at {path}");
            let body = if path.ends_with("/chat/completions") {
                json!({"model":model,"messages":[{"role":"user","content":prompt}]})
            } else {
                json!({"model":model,"input":prompt})
            };
            assert_eq!(
                client
                    .post(format!("{local}{path}"))
                    .bearer_auth(token)
                    .json(&body)
                    .send()
                    .await?
                    .status(),
                StatusCode::OK,
                "{path} after upstream HTTP {status}"
            );
            // Check each ingress against an independently available primary.
            primary_scheduling.succeeded();
        }
    }
    let expected_attempts = routes.len() * 2;
    let after_failover = counts();
    assert_eq!(
        after_failover,
        (
            primary_before + expected_attempts,
            fallback_before + expected_attempts
        )
    );
    assert_eq!(
        client
            .post(format!("{local}/connections/trae/v1/responses"))
            .bearer_auth("synthetic-agent-token")
            .header(header::CONTENT_TYPE, "application/json")
            .body("{")
            .send()
            .await?
            .status(),
        StatusCode::BAD_REQUEST
    );
    assert_eq!(counts(), after_failover);
    primary_rejection.store(200, Ordering::SeqCst);
    let forbidden_count = denied_requests.load(Ordering::SeqCst);
    assert_eq!(
        send("deepseek-harness", &overlapping_alias).await?.status(),
        StatusCode::OK
    );
    let external_overlapping = client
        .post(format!(
            "http://127.0.0.1:{}/gateway/v1/responses",
            info.port
        ))
        .bearer_auth(&key.secret)
        .json(&json!({"model":&overlapping_alias,"input":"Synthetic request"}))
        .send()
        .await?;
    assert_eq!(external_overlapping.status(), StatusCode::OK);
    let external_unrelated = client
        .post(format!(
            "http://127.0.0.1:{}/gateway/v1/responses",
            info.port
        ))
        .bearer_auth(&key.secret)
        .json(&json!({"model":&published_outside_alias,"input":"Synthetic request"}))
        .send()
        .await?;
    assert_eq!(external_unrelated.status(), StatusCode::FORBIDDEN);
    assert_eq!(
        external_unrelated.json::<Value>().await?["error"]["code"],
        "model_not_allowed"
    );
    let mut with_unpublished = key.key.policy.clone();
    with_unpublished.models = vec![alias.clone(), unpublished_alias.clone()];
    db.update_gateway_key(&key.key.id, with_unpublished)?;
    let external_unpublished = client
        .post(format!(
            "http://127.0.0.1:{}/gateway/v1/responses",
            info.port
        ))
        .bearer_auth(&key.secret)
        .json(&json!({"model":&unpublished_alias,"input":"Synthetic request"}))
        .send()
        .await?;
    assert_eq!(external_unpublished.status(), StatusCode::NOT_FOUND);
    assert_eq!(
        external_unpublished.json::<Value>().await?["error"]["code"],
        "routing_model_unavailable"
    );
    let mut restored_policy = key.key.policy.clone();
    restored_policy.models = vec![alias.clone()];
    db.update_gateway_key(&key.key.id, restored_policy)?;
    assert_eq!(denied_requests.load(Ordering::SeqCst), forbidden_count);
    assert_eq!(
        send("deepseek-harness", &outside_alias).await?.status(),
        StatusCode::FORBIDDEN
    );
    policy.token_limit = Some(0);
    db.update_gateway_key(&key.key.id, policy.clone())?;
    assert_eq!(
        send("deepseek-harness", &permitted_alias).await?.status(),
        StatusCode::PAYMENT_REQUIRED
    );
    assert_eq!(denied_requests.load(Ordering::SeqCst), forbidden_count);

    policy.token_limit = None;
    db.update_gateway_key(&key.key.id, policy)?;
    let mut edited = (*runtime.global_snapshot()?.ok_or("missing published menu")?).clone();
    let selected = Arc::make_mut(
        edited
            .groups
            .get_mut(&alias)
            .ok_or("missing selected group")?,
    );
    selected.group.members.retain(|member| member.id != "a");
    selected.group.fallback_member_ids.clear();
    selected
        .targets
        .retain(|target| target.provider_id != "fixture");
    db.invalidate_routing_resources();
    runtime.set_global(edited, db.routing_generation())?;
    assert_eq!(
        send("deepseek-harness", &permitted_alias).await?.status(),
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        send("deepseek-harness", &overlapping_alias).await?.status(),
        StatusCode::FORBIDDEN
    );
    proxy.stop().await?;
    task.abort();
    Ok(())
}

#[tokio::test]
#[serial_test::serial]
async fn readable_connection_catalogs_publish_names_and_forward_legacy_ids(
) -> Result<(), Box<dyn std::error::Error>> {
    crate::proxy::security::runtime::ensure_security_runtime_for_test();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let address = listener.local_addr()?;
    let (tx, mut rx) = tokio::sync::mpsc::channel(2);
    let task = tokio::spawn(async move {
        axum::serve(listener, Router::new().route("/*path", post(move |Json(body): Json<Value>| {
            let tx = tx.clone();
            async move {
                let _ = tx.send(body).await;
                Json(json!({"id":"synthetic","object":"response","status":"completed","model":"exact-model","output":[{"type":"message","role":"assistant","content":[{"type":"output_text","text":"Synthetic answer"}]}],"usage":{"input_tokens":1,"output_tokens":1,"total_tokens":2}}))
            }
        }))).await
    });
    let runtime = Arc::new(Runtime::default());
    let mut published = menu(&format!("http://{address}/responses"));
    let session = Arc::make_mut(
        published
            .groups
            .values_mut()
            .next()
            .ok_or("missing session")?,
    );
    let mut upstream = crate::provider::Provider::with_id(
        "fixture".into(),
        "Synthetic".into(),
        json!({"base_url":format!("http://{address}"),"auth":{"OPENAI_API_KEY":"synthetic-upstream"}}),
        None,
    );
    upstream.meta = Some(crate::provider::ProviderMeta {
        api_format: Some("openai_responses".into()),
        ..Default::default()
    });
    session.group.levels.clear();
    session.targets[0].upstream = Some(upstream);
    let alias = group().alias();
    published.models.insert(
        "fixture".into(),
        MenuModel {
            alias: alias.clone(),
            label: "Zeta Model · Synthetic".into(),
            description: "VaryAI routing group",
            order: 0,
        },
    );
    runtime.set_global(published, 0)?;
    let apps = [
        "gemini",
        "opencode",
        "openclaw",
        "qoder",
        "deepseek-harness",
        "t3code",
        "bosagent",
        "claude",
        "pi",
        "workbuddy",
        "workbuddy-ai",
        "grokbuild",
        "hermes",
        "kimi",
        "qwen",
        "zcode",
        "trae",
        "trae-intl",
    ];
    let name = "zeta-model";
    use sha2::{Digest, Sha256};
    let legacy = format!("vary-{:x}", Sha256::digest(alias.as_bytes()));
    for app in apps {
        runtime
            .connections
            .install(&crate::services::agent_connections::Receipt {
                app: app.into(),
                token: format!("synthetic-{app}"),
                model: alias.clone(),
                model_map: std::collections::BTreeMap::from([
                    (legacy.clone(), alias.clone()),
                    ("a-previous-readable-name".into(), alias.clone()),
                    (name.into(), alias.clone()),
                ]),
                visible_models: Some(vec![name.into()]),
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
        Arc::new(Database::memory()?),
        None,
    )
    .with_intent_runtime(runtime);
    let info = server.start().await?;
    let client = reqwest::Client::builder().no_proxy().build()?;
    for app in apps {
        let base = format!("http://127.0.0.1:{}/connections/{app}", info.port);
        let models: Value = client
            .get(format!("{base}/v1/models"))
            .bearer_auth(format!("synthetic-{app}"))
            .send()
            .await?
            .error_for_status()?
            .json()
            .await?;
        assert_eq!(models["data"][0]["id"], name, "{app}");
        assert_eq!(models["data"][0]["display_name"], "Zeta Model · Synthetic");
        if app == "gemini" {
            let models: Value = client
                .get(format!("{base}/v1beta/models"))
                .bearer_auth(format!("synthetic-{app}"))
                .send()
                .await?
                .error_for_status()?
                .json()
                .await?;
            assert_eq!(models["models"][0]["name"], format!("models/{name}"));
            assert_eq!(models["models"][0]["displayName"], "Zeta Model · Synthetic");
        }
        for wire in [name, "a-previous-readable-name", &legacy, &alias] {
            let (endpoint, body) = if app == "gemini" {
                (
                    format!("{base}/v1beta/models/{wire}:generateContent"),
                    json!({"contents":[{"role":"user","parts":[{"text":"Synthetic request"}]}]}),
                )
            } else {
                (
                    format!("{base}/v1/responses"),
                    json!({"model":wire,"input":"Synthetic request"}),
                )
            };
            let response = client
                .post(endpoint)
                .bearer_auth(format!("synthetic-{app}"))
                .json(&body)
                .send()
                .await?;
            let status = response.status();
            let bytes = response.bytes().await?;
            let error = serde_json::from_slice::<Value>(&bytes).ok();
            assert_eq!(
                status,
                StatusCode::OK,
                "{app}: {:?}",
                error
                    .as_ref()
                    .and_then(|value| value.pointer("/error/code"))
            );
            let sent = tokio::time::timeout(Duration::from_secs(2), rx.recv())
                .await?
                .ok_or("missing request")?;
            assert_eq!(sent["model"], "exact-model");
        }
    }
    server.stop().await?;
    task.abort();
    Ok(())
}

#[tokio::test]
#[serial_test::serial]
async fn claude_code_gateway_discovery_uses_the_authenticated_catalog(
) -> Result<(), Box<dyn std::error::Error>> {
    let runtime = Arc::new(Runtime::default());
    let mut published = menu("http://127.0.0.1:0/responses");
    let alias = group().alias();
    let model = "synthetic-claude-model";
    published.models.insert(
        alias.clone(),
        MenuModel {
            alias: alias.clone(),
            label: "Synthetic Claude model".into(),
            description: "Synthetic catalog",
            order: 0,
        },
    );
    runtime.set_global(published, 0)?;
    let agents = crate::services::agent_connections::APPS
        .iter()
        .copied()
        .filter(|app| *app != "codex")
        .chain(["trae", "trae-intl"]);
    for app in agents.clone() {
        runtime
            .connections
            .install(&crate::services::agent_connections::Receipt {
                app: app.into(),
                token: format!("synthetic-{app}"),
                model: alias.clone(),
                model_map: std::collections::BTreeMap::from([(model.into(), alias.clone())]),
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
        Arc::new(Database::memory()?),
        None,
    )
    .with_intent_runtime(runtime);
    let info = server.start().await?;
    let client = reqwest::Client::builder().no_proxy().build()?;
    let origin = format!("http://127.0.0.1:{}", info.port);
    for app in agents {
        let url = format!("{origin}/connections/{app}/v1/models");
        let discovery = client
            .get(format!("{url}?limit=1000"))
            .bearer_auth(format!("synthetic-{app}"))
            .send()
            .await?;
        if app != "claude" {
            assert_eq!(discovery.status(), StatusCode::BAD_REQUEST, "{app}");
            continue;
        }
        assert_eq!(discovery.status(), StatusCode::OK);
        let regular: Value = client
            .get(&url)
            .bearer_auth("synthetic-claude")
            .send()
            .await?
            .error_for_status()?
            .json()
            .await?;
        assert_eq!(regular["data"][0]["id"], model);
        assert_eq!(discovery.json::<Value>().await?, regular);
        for query in ["limit=0", "limit=1000&key=synthetic", "limit=1000&limit=1"] {
            let response = client
                .get(format!("{url}?{query}"))
                .bearer_auth("synthetic-claude")
                .send()
                .await?;
            assert_eq!(response.status(), StatusCode::BAD_REQUEST);
            assert_eq!(
                response.json::<Value>().await?["error"]["code"],
                "routing_query_unsupported"
            );
        }
        assert_eq!(
            client
                .get(format!("{url}?limit=1000"))
                .send()
                .await?
                .status(),
            StatusCode::UNAUTHORIZED
        );
    }
    server.stop().await?;
    Ok(())
}

#[tokio::test]
#[serial_test::serial]
async fn workbuddy_readable_picker_ids_and_legacy_ids_reach_the_same_upstream(
) -> Result<(), Box<dyn std::error::Error>> {
    struct RestoreSecurity(crate::proxy::security::SecurityRuntimeConfig);
    impl Drop for RestoreSecurity {
        fn drop(&mut self) {
            crate::proxy::security::runtime::set_security_runtime_for_test(self.0.clone());
        }
    }
    let _security = RestoreSecurity((*crate::proxy::security::get_security_runtime()).clone());
    crate::proxy::security::runtime::set_security_runtime_for_test(
        crate::proxy::security::SecurityRuntimeConfig {
            enabled: true,
            ..Default::default()
        },
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let address = listener.local_addr()?;
    let (tx, mut rx) = tokio::sync::mpsc::channel(2);
    let task = tokio::spawn(async move {
        axum::serve(listener, Router::new().route("/*path", post(move |Json(body): Json<Value>| {
            let tx = tx.clone();
            async move {
                let _ = tx.send(body).await;
                Json(json!({"responseId":"synthetic-response","modelVersion":"gemini-3.6-flash","candidates":[{"content":{"role":"model","parts":[{"text":"Synthetic answer"}]},"finishReason":"STOP"}],"usageMetadata":{"promptTokenCount":1,"candidatesTokenCount":1}}))
            }
        }))).await
    });
    let runtime = Arc::new(Runtime::default());
    let mut published = menu(&format!("http://{address}/responses"));
    let session = Arc::make_mut(
        published
            .groups
            .values_mut()
            .next()
            .ok_or("missing session")?,
    );
    let mut upstream = crate::provider::Provider::with_id(
        "fixture".into(),
        "Synthetic".into(),
        json!({"base_url":format!("http://{address}"),"api_key":"synthetic-upstream"}),
        None,
    );
    upstream.meta = Some(crate::provider::ProviderMeta {
        api_format: Some("gemini_native".into()),
        ..Default::default()
    });
    session.group.levels.clear();
    session.group.members[0].model_id = "gemini-3.6-flash".into();
    session.targets[0].model = "gemini-3.6-flash".into();
    session.targets[0].effort = crate::services::intent_routing::effort::Capability::parse(
        &json!({"reasoningLevels":["minimal","low","medium","high"]}),
    );
    session.targets[0].upstream = Some(upstream);
    runtime.set_global(published, 0)?;
    let name = "Synthetic model · Synthetic supplier · VaryAI";
    for app in ["workbuddy", "workbuddy-ai"] {
        runtime
            .connections
            .install(&crate::services::agent_connections::Receipt {
                app: app.into(),
                token: format!("synthetic-local-{app}"),
                model: group().alias(),
                model_map: std::collections::BTreeMap::from([(name.into(), group().alias())]),
                visible_models: None,
                files: vec![],
                suspended: false,
                applied_at_ms: None,
            })?;
    }
    let db = Arc::new(Database::memory()?);
    let server = ProxyServer::new(
        ProxyConfig {
            listen_port: 0,
            ..Default::default()
        },
        db.clone(),
        None,
    )
    .with_intent_runtime(runtime.clone());
    let info = server.start().await?;
    let client = reqwest::Client::builder().no_proxy().build()?;
    for app in ["workbuddy", "workbuddy-ai"] {
        let rejected = client
            .post(format!(
                "http://127.0.0.1:{}/connections/{app}/v1/chat/completions",
                info.port
            ))
            .bearer_auth(if app == "workbuddy" {
                "synthetic-local-workbuddy-ai"
            } else {
                "synthetic-local-workbuddy"
            })
            .json(&json!({"model":name,"messages":[{"role":"user","content":"Synthetic request"}]}))
            .send()
            .await?;
        assert_eq!(rejected.status(), StatusCode::UNAUTHORIZED);
        for (id, stream, assistant_history) in [
            (name.to_owned(), false, None),
            (name.to_owned(), true, None),
            (group().alias(), false, None),
            (group().alias(), true, None),
            (
                name.to_owned(),
                false,
                Some(
                    json!({"role":"assistant","content":[{"type":"text","text":"Synthetic prior answer","annotations":[]}],"agent":"synthetic-agent","conversationRequestId":"synthetic-conversation","messageId":"synthetic-message","model":"synthetic-model","rawUsage":{},"requestModelId":"synthetic-model","requestModelName":"Synthetic model","stepSeq":1,"traceId":"synthetic-trace","usage":{}}),
                ),
            ),
        ] {
            let mut payload = json!({"model":id,"stream":stream,"stream_options":{"include_usage":true},"reasoning_effort":"high",
            "messages":[{"role":"system","content":[{"type":"text","text":"Synthetic system prompt"}]},{"role":"user","content":[{"type":"text","text":"Synthetic request"}],"agent":"synthetic-agent","conversationRequestId":"synthetic-conversation","rootRequestId":"synthetic-root","startsNewUserRequest":true}],
            "tools":[{"type":"function","function":{"name":"synthetic_tool","description":"Synthetic tool","parameters":{"type":"object","properties":{"agent":{"type":"string"}}},"strict":false}}]});
            if let Some(history) = assistant_history {
                payload["messages"]
                    .as_array_mut()
                    .ok_or("missing messages")?
                    .insert(1, history);
            }
            let response = client
                .post(format!(
                    "http://127.0.0.1:{}/connections/{app}/v1/chat/completions",
                    info.port
                ))
                .bearer_auth(format!("synthetic-local-{app}"))
                .header("x-conversation-id", "synthetic-workbuddy-history")
                .json(&payload)
                .send()
                .await?;
            let status = response.status();
            let body = response.text().await?;
            assert_eq!(status, StatusCode::OK, "synthetic response: {body}");
            assert!(body.contains("Synthetic answer"));
            if stream {
                assert!(body.contains("[DONE]"));
            }
            let sent = tokio::time::timeout(Duration::from_secs(2), rx.recv())
                .await?
                .ok_or("missing request")?;
            let last = sent["contents"]
                .as_array()
                .and_then(|items| items.last())
                .ok_or("missing upstream content")?;
            assert_eq!(last["parts"][0]["text"], "Synthetic request");
            assert_eq!(
                sent["generationConfig"]["thinkingConfig"]["thinkingLevel"],
                "HIGH"
            );
            assert_eq!(
                sent["tools"][0]["functionDeclarations"][0]["name"],
                "synthetic_tool"
            );
        }
    }
    for app in ["workbuddy", "workbuddy-ai"] {
        tokio::time::timeout(Duration::from_secs(10), async {
            loop {
                let summary = db.get_usage_summary(None, None, Some(app), None, None)?;
                if summary.total_requests == 5 {
                    break Ok::<(), crate::error::AppError>(());
                }
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        })
        .await??;
    }
    runtime.connections.revoke("workbuddy", "test");
    assert!(runtime.connections.active("workbuddy-ai"));
    server.stop().await?;
    task.abort();
    Ok(())
}

#[tokio::test]
#[serial_test::serial]
async fn desktop_effort_picker_publication_and_old_conversations_reach_exact_upstream(
) -> Result<(), Box<dyn std::error::Error>> {
    struct RestoreSecurity(crate::proxy::security::SecurityRuntimeConfig);
    impl Drop for RestoreSecurity {
        fn drop(&mut self) {
            crate::proxy::security::runtime::set_security_runtime_for_test(self.0.clone());
        }
    }
    let _security = RestoreSecurity((*crate::proxy::security::get_security_runtime()).clone());
    crate::proxy::security::runtime::set_security_runtime_for_test(Default::default());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let address = listener.local_addr()?;
    let (tx, mut rx) = tokio::sync::mpsc::channel(32);
    let task = tokio::spawn(async move {
        axum::serve(listener, Router::new().route("/v1/messages", post(move |Json(body): Json<Value>| {
            let tx = tx.clone();
            async move {
                let _ = tx.send(body).await;
                Json(json!({"id":"synthetic-message","type":"message","role":"assistant","model":"exact-model","content":[{"type":"text","text":"synthetic answer"}],"stop_reason":"end_turn","usage":{"input_tokens":1,"output_tokens":1}}))
            }
        }))).await
    });
    let mut published = menu(&format!("http://{address}/v1/messages"));
    let alias = group().alias();
    let session = Arc::make_mut(published.groups.get_mut(&alias).ok_or("missing session")?);
    session.group.levels.clear();
    session.targets[0].effort = crate::services::intent_routing::effort::Capability::parse(
        &json!({"reasoningLevels":["low","high"]}),
    );
    let mut provider = crate::provider::Provider::with_id(
        "fixture".into(),
        "Synthetic".into(),
        json!({"env":{"ANTHROPIC_BASE_URL":format!("http://{address}"),"ANTHROPIC_AUTH_TOKEN":concat!("synthetic", "-upstream")}}),
        None,
    );
    provider.meta = Some(crate::provider::ProviderMeta {
        api_format: Some("anthropic".into()),
        ..Default::default()
    });
    session.targets[0].upstream = Some(provider);
    published.models.insert(
        alias.clone(),
        MenuModel {
            alias: alias.clone(),
            label: "Synthetic reasoning model".into(),
            description: "VaryAI routing group",
            order: 0,
        },
    );
    published.default_model = Some(alias.clone());
    let runtime = Arc::new(Runtime::default());
    runtime.set_global(published, 0)?;
    let current = crate::claude_desktop_config::shared_reasoning_model_name(&alias);
    let previous = crate::claude_desktop_config::shared_model_name(&alias);
    let oldest = crate::claude_desktop_config::legacy_shared_model_name(&alias);
    runtime
        .connections
        .install(&crate::services::agent_connections::Receipt {
            app: "claude-desktop".into(),
            token: concat!("synthetic", "-local").into(),
            model: alias.clone(),
            model_map: std::collections::BTreeMap::from([(previous.clone(), alias)]),
            visible_models: None,
            files: vec![],
            suspended: false,
            applied_at_ms: None,
        })?;
    let server = ProxyServer::new(
        ProxyConfig {
            listen_port: 0,
            ..Default::default()
        },
        Arc::new(Database::memory()?),
        None,
    )
    .with_intent_runtime(runtime);
    let info = server.start().await?;
    let root = format!(
        "http://127.0.0.1:{}/connections/claude-desktop/v1",
        info.port
    );
    let client = reqwest::Client::builder().no_proxy().build()?;
    let catalog: Value = client
        .get(format!("{root}/models"))
        .bearer_auth("synthetic-local")
        .send()
        .await?
        .json()
        .await?;
    assert_eq!(catalog["data"][0]["id"], current);
    assert_eq!(catalog["data"][0]["max_effort_level"], "high");
    for wire in [current, previous, oldest] {
        for suffix in ["", "[1m]"] {
            for (chosen, expected) in [("low", "low"), ("high", "high"), ("max", "high")] {
                let response = client.post(format!("{root}/messages"))
                    .bearer_auth("synthetic-local")
                    .json(&json!({"model":format!("{wire}{suffix}"),"max_tokens":64,"thinking":{"type":"adaptive"},"output_config":{"effort":chosen},"messages":[{"role":"user","content":"synthetic"}]}))
                    .send().await?;
                let status = response.status();
                let result: Value = response.json().await?;
                assert_eq!(status, StatusCode::OK, "synthetic response: {result}");
                let sent = tokio::time::timeout(Duration::from_secs(2), rx.recv())
                    .await?
                    .ok_or("missing request")?;
                assert_eq!(sent["model"], "exact-model");
                assert_eq!(sent["output_config"]["effort"], expected);
            }
        }
    }
    server.stop().await?;
    task.abort();
    Ok(())
}

#[test]
fn global_catalog_is_independent_and_preserves_only_unchanged_continuity() {
    let runtime = Runtime::default();
    runtime
        .set_global(menu("http://synthetic.invalid/responses"), 0)
        .unwrap();
    assert!(!runtime.menu_active());
    let old = runtime.global_snapshot().unwrap().unwrap();
    runtime
        .set_global(menu("http://synthetic.invalid/responses"), 0)
        .unwrap();
    let next = runtime.global_snapshot().unwrap().unwrap();
    let alias = group().alias();
    assert!(Arc::ptr_eq(
        &old.groups[&alias].bindings,
        &next.groups[&alias].bindings
    ));
    assert!(Arc::ptr_eq(
        &old.groups[&alias].targets[0].scheduling,
        &next.groups[&alias].targets[0].scheduling
    ));
    runtime
        .set_global(menu("http://changed.invalid/responses"), 0)
        .unwrap();
    let changed = runtime.global_snapshot().unwrap().unwrap();
    assert!(!Arc::ptr_eq(
        &old.groups[&alias].bindings,
        &changed.groups[&alias].bindings
    ));
    runtime.clear_menu();
    assert!(runtime.global_snapshot().unwrap().is_some());
    runtime.clear_global();
    assert!(runtime.global_snapshot().unwrap().is_none());
}

#[tokio::test]
#[serial_test::serial]
async fn authenticated_global_models_and_generation_use_alias_policy_and_external_usage(
) -> Result<(), Box<dyn std::error::Error>> {
    crate::proxy::security::runtime::ensure_security_runtime_for_test();
    let (tx, mut rx) = tokio::sync::mpsc::channel(8);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let address = listener.local_addr()?;
    let task = tokio::spawn(async move {
        axum::serve(listener, Router::new().route("/responses", post(move |headers: http::HeaderMap, Json(body): Json<Value>| {
            let tx = tx.clone();
            async move { tx.send((headers, body)).await.unwrap(); Json(json!({"id":"synthetic-response","usage":{"input_tokens":7,"output_tokens":3}})) }
        }))).await.unwrap();
    });
    let runtime = Arc::new(Runtime::default());
    runtime.set_global(menu(&format!("http://{address}/responses")), 0)?;
    runtime.reserve_global_aliases(["custom-disabled".into()])?;
    let db = Arc::new(Database::memory()?);
    let alias = group().alias();
    let key = db.create_gateway_key(KeyPolicy {
        name: "Synthetic external".into(),
        models: vec![alias.clone(), "custom-disabled".into()],
        all_models: false,
        token_limit: None,
        period: Period::Never,
    })?;
    let other = db.create_gateway_key(KeyPolicy {
        name: "Synthetic other".into(),
        models: vec!["not-a-group".into()],
        all_models: false,
        token_limit: Some(0),
        period: Period::Never,
    })?;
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
    let root = format!("http://127.0.0.1:{}/gateway/v1", info.port);
    let client = reqwest::Client::builder().no_proxy().build()?;
    assert_eq!(
        client.get(format!("{root}/models")).send().await?.status(),
        StatusCode::UNAUTHORIZED
    );
    let list: Value = client
        .get(format!("{root}/models"))
        .bearer_auth(&key.secret)
        .send()
        .await?
        .json()
        .await?;
    assert_eq!(list["data"].as_array().unwrap().len(), 1);
    assert_eq!(list["data"][0]["id"], alias);
    assert_eq!(
        list["data"][0]["supported_reasoning_levels"],
        json!([
            {"effort":"low","description":"low"},
            {"effort":"max","description":"max"}
        ])
    );
    // Listing authenticates and filters policy, but does not consume or require token budget.
    let list: Value = client
        .get(format!("{root}/models"))
        .bearer_auth(&other.secret)
        .send()
        .await?
        .json()
        .await?;
    assert_eq!(list["data"], json!([]));
    assert!(db.list_gateway_usage(Some(&key.key.id))?.is_empty());
    let response = client
        .post(format!("{root}/responses"))
        .bearer_auth(&other.secret)
        .json(&json!({"model":alias,"input":"synthetic"}))
        .send()
        .await?;
    assert_eq!(response.status(), StatusCode::FORBIDDEN);
    let response = client
        .post(format!("{root}/responses"))
        .bearer_auth(&key.secret)
        .json(&json!({"model":"custom-disabled","input":"synthetic"}))
        .send()
        .await?;
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
    let response = client
        .post(format!("{root}/responses"))
        .bearer_auth(&key.secret)
        .header("cookie", "synthetic-caller-cookie")
        .header("chatgpt-account-id", "synthetic-caller-account")
        .json(&json!({"model":alias,"input":"synthetic","vendor_extension":{"keep":true}}))
        .send()
        .await?;
    assert_eq!(response.status(), StatusCode::OK);
    let _: Value = response.json().await?;
    let (headers, body) = rx.recv().await.ok_or("missing request")?;
    assert_eq!(headers[header::AUTHORIZATION], "Bearer synthetic-upstream");
    assert!(!headers.contains_key("cookie"));
    assert!(!headers.contains_key("chatgpt-account-id"));
    assert_eq!(body["model"], "exact-model");
    assert_eq!(body["vendor_extension"]["keep"], true);
    tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            let rows = db.list_gateway_usage(Some(&key.key.id)).unwrap();
            if !rows.is_empty() {
                assert_eq!(rows.len(), 1);
                assert_eq!(rows[0].agent, "external");
                assert_eq!(rows[0].requests, 1);
                assert_eq!(rows[0].tokens, 10);
                assert_eq!(rows[0].model, alias);
                assert_eq!(rows[0].upstream_model.as_deref(), Some("exact-model"));
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await?;
    assert!(rx.try_recv().is_err());
    server.stop().await?;
    task.abort();
    Ok(())
}

#[tokio::test]
#[serial_test::serial]
async fn unrouted_gateway_model_records_a_failed_trace() -> Result<(), Box<dyn std::error::Error>> {
    let runtime = Arc::new(Runtime::default());
    runtime.set_global(menu("http://127.0.0.1:9/responses"), 0)?;
    let db = Arc::new(Database::memory()?);
    let key = db.create_gateway_key(KeyPolicy {
        name: "Synthetic unrouted".into(),
        models: vec!["vary-provider/unrouted-model".into()],
        all_models: false,
        token_limit: None,
        period: Period::Never,
    })?;
    let server = ProxyServer::new(
        ProxyConfig {
            listen_port: 0,
            ..Default::default()
        },
        db,
        None,
    )
    .with_intent_runtime(runtime.clone());
    let info = server.start().await?;
    let client = reqwest::Client::builder().no_proxy().build()?;
    let response = client
        .post(format!(
            "http://127.0.0.1:{}/gateway/v1/responses",
            info.port
        ))
        .bearer_auth(&key.secret)
        .json(&json!({"model":"vary-provider/unrouted-model","input":"synthetic"}))
        .send()
        .await?;
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
    let error: Value = response.json().await?;
    assert_eq!(error["error"]["code"], "routing_model_unavailable");
    let rows = runtime.traces.snapshot();
    assert_eq!(rows.len(), 1, "unrouted requests must still be traced");
    assert_eq!(rows[0].agent, "external");
    assert_eq!(rows[0].model, "vary-provider/unrouted-model");
    assert_eq!(rows[0].state, trace::State::Failed);
    assert_eq!(rows[0].status, Some(404));
    assert!(rows[0].candidates.is_empty());
    assert!(rows[0]
        .steps
        .iter()
        .any(|step| step.kind == trace::Kind::Rejected));
    server.stop().await?;
    Ok(())
}

#[tokio::test]
#[serial_test::serial]
async fn unrouted_intent_menu_model_records_a_failed_trace(
) -> Result<(), Box<dyn std::error::Error>> {
    let runtime = Arc::new(Runtime::default());
    runtime.set_menu(Arc::new(menu("http://127.0.0.1:9/responses")))?;
    let server = ProxyServer::new(
        ProxyConfig {
            listen_port: 0,
            ..Default::default()
        },
        Arc::new(Database::memory()?),
        None,
    )
    .with_intent_runtime(runtime.clone());
    let info = server.start().await?;
    let client = reqwest::Client::builder().no_proxy().build()?;
    let response = client
        .post(format!(
            "http://127.0.0.1:{}/intent/v1/responses",
            info.port
        ))
        .bearer_auth("synthetic-local-token")
        .json(&json!({"model":"deepseek-ai/DeepSeek-V4.1-Flash","input":"synthetic"}))
        .send()
        .await?;
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
    let error: Value = response.json().await?;
    assert_eq!(error["error"]["code"], "routing_model_unavailable");
    let rows = runtime.traces.snapshot();
    assert_eq!(rows.len(), 1, "unrouted requests must still be traced");
    assert_eq!(rows[0].agent, "codex");
    assert_eq!(rows[0].model, "deepseek-ai/DeepSeek-V4.1-Flash");
    assert_eq!(rows[0].state, trace::State::Failed);
    assert_eq!(rows[0].status, Some(404));
    assert!(rows[0].candidates.is_empty());
    assert!(rows[0]
        .steps
        .iter()
        .any(|step| step.kind == trace::Kind::Rejected));
    server.stop().await?;
    Ok(())
}

#[test]
fn conversation_scopes_isolate_consumers_lanes_and_active_leases() {
    let conversations = scopes::Conversations::default();
    let identity = Arc::default();
    let first = conversations
        .acquire(
            "consumer-a",
            &identity,
            Some("same"),
            &json!({"input":"synthetic"}),
        )
        .unwrap();
    first
        .bindings
        .try_lock()
        .unwrap()
        .observe(&json!({"id":"resp-one"}), 0);
    assert!(Arc::ptr_eq(
        &first,
        &conversations
            .acquire("consumer-a", &identity, Some("same"), &json!({}))
            .unwrap()
    ));
    let unrelated = conversations
        .acquire("consumer-a", &identity, Some("unrelated"), &json!({}))
        .unwrap();
    assert!(unrelated.bindings.try_lock().is_ok());
    assert!(Arc::ptr_eq(
        &first,
        &conversations
            .acquire(
                "consumer-a",
                &identity,
                None,
                &json!({"previous_response_id":"resp-one"})
            )
            .unwrap()
    ));
    assert!(conversations
        .acquire(
            "consumer-b",
            &identity,
            None,
            &json!({"previous_response_id":"resp-one"})
        )
        .is_err());
    let other = conversations
        .acquire("consumer-b", &identity, Some("same"), &json!({}))
        .unwrap();
    assert!(!Arc::ptr_eq(&first, &other));
    let changed = Arc::default();
    assert!(conversations
        .acquire(
            "consumer-a",
            &changed,
            None,
            &json!({"previous_response_id":"resp-one"})
        )
        .is_err());
}

#[tokio::test]
#[serial_test::serial]
async fn native_gateway_formats_preserve_wire_extensions_and_gemini_stream_url(
) -> Result<(), Box<dyn std::error::Error>> {
    use crate::provider::{Provider, ProviderMeta};
    let _security = RoutingOnlySecurity::install();
    let (tx, mut rx) = tokio::sync::mpsc::channel(16);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let address = listener.local_addr()?;
    let task = tokio::spawn(async move {
        axum::serve(listener,Router::new().route("/*path",post(move |uri: http::Uri, headers: http::HeaderMap, bytes: bytes::Bytes| {
            let tx=tx.clone();
            async move {
                tx.send((uri.clone(), headers, bytes)).await.unwrap();
                if uri.path().starts_with("/reject/") {
                    (StatusCode::BAD_REQUEST, Json(json!({"error":{"message":"Synthetic upstream detail"}}))).into_response()
                } else if uri.path().ends_with(":streamGenerateContent") {
                    ([(header::CONTENT_TYPE,"text/event-stream")],"data: {\"candidates\":[{\"content\":{\"parts\":[{\"text\":\"synthetic\"}]}}],\"usageMetadata\":{\"promptTokenCount\":1,\"candidatesTokenCount\":1}}\n\n").into_response()
                } else { Json(json!({"id":"native-fixture","content":[],"choices":[],"candidates":[],"usage":{"input_tokens":1,"output_tokens":1},"usageMetadata":{"promptTokenCount":1,"candidatesTokenCount":1}})).into_response() }
            }
        }))).await.unwrap();
    });
    use axum::response::IntoResponse;
    let runtime = Arc::new(Runtime::default());
    let mut published = menu(&format!("http://{address}/responses"));
    published.groups.clear();
    let fixtures = [
        (
            Protocol::Responses,
            "/v1/responses",
            json!({"input":"synthetic"}),
        ),
        (
            Protocol::Chat,
            "/v1/chat/completions",
            json!({"messages":[{"role":"user","content":"synthetic"}]}),
        ),
        (
            Protocol::Anthropic,
            "/v1/messages",
            json!({"messages":[{"role":"user","content":[{"type":"text","text":"synthetic"},{"type":"image","source":{"type":"base64","media_type":"image/png","data":"c3ludGhldGlj"}},{"type":"future_native","opaque":{"preserve":true}}]}],"max_tokens":16}),
        ),
        (
            Protocol::Gemini,
            "/v1beta/models/exact-model:generateContent",
            json!({"contents":[{"role":"user","parts":[{"text":"synthetic"}]}]}),
        ),
    ];
    for (index, (protocol, path, _)) in fixtures.iter().enumerate() {
        let mut resource = menu(&format!("http://{address}{path}"));
        let session = resource.groups.values_mut().next().unwrap();
        let session = Arc::make_mut(session);
        session.group.id = format!("native-{index}");
        let mut provider =
            Provider::with_id("fixture".into(), "Synthetic native".into(), json!({}), None);
        provider.meta = Some(ProviderMeta {
            api_format: Some(protocol.format().into()),
            ..Default::default()
        });
        session.targets[0].upstream = Some(provider);
        let mut primary = session.targets[0].clone();
        primary.model = "rejected-model".into();
        primary.url = format!(
            "http://{address}/reject{}",
            path.replace("exact-model", "rejected-model")
        )
        .parse()?;
        let mut primary_member = session.group.members[0].clone();
        primary_member.id = "primary".into();
        primary_member.model_id = primary.model.clone();
        session.group.members.insert(0, primary_member);
        session.group.default_member_id = "primary".into();
        session.group.fallback_member_ids = vec!["a".into()];
        session.targets.insert(0, primary);
        published
            .groups
            .insert(session.group.alias(), Arc::new(session.clone()));
    }
    runtime.set_global(published, 0)?;
    let db = Arc::new(Database::memory()?);
    let key = db.create_gateway_key(KeyPolicy {
        name: "Synthetic formats".into(),
        models: vec![],
        all_models: true,
        token_limit: None,
        period: Period::Never,
    })?;
    let server = ProxyServer::new(
        ProxyConfig {
            listen_port: 0,
            ..Default::default()
        },
        db,
        None,
    )
    .with_intent_runtime(runtime);
    let info = server.start().await?;
    let client = reqwest::Client::builder().no_proxy().build()?;
    for (index, (protocol, path, fixture)) in fixtures.iter().enumerate() {
        let mut body = fixture.clone();
        body["vendor_extension"] = json!({"retain":true});
        if *protocol != Protocol::Gemini {
            body["model"] = json!(format!("vary-auto/native-{index}"));
        }
        let client_path = if *protocol == Protocol::Gemini {
            format!("/v1beta/models/vary-auto/native-{index}:generateContent")
        } else {
            path.to_string()
        };
        let response = client
            .post(format!(
                "http://127.0.0.1:{}/gateway{client_path}",
                info.port
            ))
            .bearer_auth(&key.secret)
            .json(&body)
            .send()
            .await?;
        assert_eq!(response.status(), StatusCode::OK, "{protocol:?}");
        let _: Value = response.json().await?;
        let (rejected_uri, _, _) = rx.recv().await.ok_or("primary request missing")?;
        assert!(rejected_uri.path().starts_with("/reject/"));
        let (uri, _, bytes) = rx.recv().await.ok_or("native request missing")?;
        let upstream: Value = serde_json::from_slice(&bytes)?;
        assert_eq!(upstream["vendor_extension"], body["vendor_extension"]);
        for key in ["input", "messages", "contents", "max_tokens"] {
            assert_eq!(upstream.get(key), body.get(key));
        }
        if *protocol == Protocol::Gemini {
            assert_eq!(uri.path(), "/v1beta/models/exact-model:generateContent");
            assert!(upstream.get("model").is_none());
        } else {
            assert_eq!(upstream["model"], "exact-model");
        }
    }
    let mut streaming = fixtures[3].2.clone();
    streaming["contents"][0]["parts"][0]["text"] = json!("synthetic stream");
    let response=client.post(format!("http://127.0.0.1:{}/gateway/v1beta/models/vary-auto/native-3:streamGenerateContent?alt=sse",info.port)).bearer_auth(&key.secret).json(&streaming).send().await?;
    assert_eq!(response.status(), StatusCode::OK);
    let _ = response.text().await?;
    let (rejected_uri, _, _) = rx.recv().await.ok_or("primary stream request missing")?;
    assert_eq!(
        rejected_uri.path(),
        "/reject/v1beta/models/rejected-model:streamGenerateContent"
    );
    let (uri, _, _) = rx.recv().await.ok_or("stream request missing")?;
    assert_eq!(
        uri.path(),
        "/v1beta/models/exact-model:streamGenerateContent"
    );
    assert_eq!(uri.query(), Some("alt=sse"));
    server.stop().await?;
    task.abort();
    Ok(())
}

#[test]
fn reserved_aliases_and_native_opaque_continuity_fail_closed() {
    let runtime = Runtime::default();
    for alias in ["vary-auto/deleted", "auto/deleted", "vary-provider/deleted"] {
        assert!(runtime.global_alias_reserved(alias).unwrap());
    }
    runtime
        .reserve_global_aliases(["custom-tombstone".into()])
        .unwrap();
    runtime.clear_global();
    assert!(runtime.global_alias_reserved("custom-tombstone").unwrap());
    assert!(!opaque_continuation(
        Protocol::Gemini,
        &json!({"contents":[{"parts":[{"inlineData":{"mimeType":"image/png","data":"c3ludGhldGlj"}}]}]})
    ));
    assert!(opaque_continuation(
        Protocol::Gemini,
        &json!({"contents":[{"parts":[{"thoughtSignature":"opaque"}]}]})
    ));
}

#[test]
fn chat_visible_reasoning_is_portable_but_signed_or_encrypted_state_is_not() {
    for reasoning in [Value::Null, json!(""), json!("Synthetic visible thought")] {
        assert!(!opaque_continuation(
            Protocol::Chat,
            &json!({"messages":[{
                "role":"assistant", "content":"Synthetic answer", "reasoning_content":reasoning
            }]})
        ));
    }
    for detail in [
        json!({"type":"reasoning.encrypted","data":"synthetic-opaque"}),
        json!({"type":"reasoning.text","signature":"synthetic-signature","text":"Synthetic thought"}),
    ] {
        assert!(opaque_continuation(
            Protocol::Chat,
            &json!({"messages":[{
                "role":"assistant", "content":"Synthetic answer", "reasoning_details":[detail]
            }]})
        ));
    }
}

#[tokio::test]
#[serial_test::serial]
async fn agent_model_switch_keeps_unsigned_reasoning_history_portable(
) -> Result<(), Box<dyn std::error::Error>> {
    struct RestoreSecurity(crate::proxy::security::SecurityRuntimeConfig);
    impl Drop for RestoreSecurity {
        fn drop(&mut self) {
            crate::proxy::security::runtime::set_security_runtime_for_test(self.0.clone());
        }
    }
    let _security = RestoreSecurity((*crate::proxy::security::get_security_runtime()).clone());
    crate::proxy::security::runtime::set_security_runtime_for_test(Default::default());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let address = listener.local_addr()?;
    let (tx, mut rx) = tokio::sync::mpsc::channel(8);
    let task = tokio::spawn(async move {
        let _=axum::serve(listener,Router::new().route("/responses",post(move |Json(body):Json<Value>|{
            let tx=tx.clone();async move {let _=tx.send(body).await;Json(json!({"id":"synthetic","object":"response","model":"grok-4.5","output":[{"type":"message","role":"assistant","content":[{"type":"output_text","text":"Synthetic Grok reply"}]}],"usage":{"input_tokens":1,"output_tokens":1}}))}
        }))).await;
    });
    let runtime = Arc::new(Runtime::default());
    let mut shared = menu(&format!("http://{address}/responses"));
    let session = Arc::make_mut(shared.groups.values_mut().next().ok_or("missing session")?);
    let mut upstream = crate::provider::Provider::with_id(
        "fixture".into(),
        "Synthetic Grok".into(),
        json!({"base_url":format!("http://{address}"),"auth":{"OPENAI_API_KEY":"synthetic-upstream"}}),
        None,
    );
    upstream.meta = Some(crate::provider::ProviderMeta {
        api_format: Some("openai_responses".into()),
        ..Default::default()
    });
    session.group.members[0].model_id = "grok-4.5".into();
    session.targets[0].model = "grok-4.5".into();
    session.targets[0].upstream = Some(upstream);
    runtime.set_global(shared, 0)?;
    for app in crate::services::agent_connections::APPS
        .iter()
        .copied()
        .filter(|app| *app != "codex")
        .chain(std::iter::once("trae"))
    {
        runtime
            .connections
            .install(&crate::services::agent_connections::Receipt {
                app: app.into(),
                token: format!("synthetic-{app}"),
                model: group().alias(),
                model_map: Default::default(),
                visible_models: None,
                files: vec![],
                suspended: false,
                applied_at_ms: None,
            })?;
    }
    let proxy = ProxyServer::new(
        ProxyConfig {
            listen_port: 0,
            ..Default::default()
        },
        Arc::new(Database::memory()?),
        None,
    )
    .with_intent_runtime(runtime);
    let info = proxy.start().await?;
    let client = reqwest::Client::builder().no_proxy().build()?;
    for app in crate::services::agent_connections::APPS
        .iter()
        .copied()
        .filter(|app| *app != "codex")
        .chain(std::iter::once("trae"))
    {
        for protocol in [Protocol::Chat, Protocol::Anthropic, Protocol::Responses] {
            let endpoint = match protocol {
                Protocol::Chat => "chat/completions",
                Protocol::Anthropic => "messages",
                _ => "responses",
            };
            let url = format!(
                "http://127.0.0.1:{}/connections/{app}/v1/{endpoint}",
                info.port
            );
            for (stream, reasoning) in [false, true].into_iter().flat_map(|stream| {
                [Value::Null, json!(""), json!("Synthetic visible thought")]
                    .into_iter()
                    .map(move |reasoning| (stream, reasoning))
            }) {
                let mut payload = json!({
                    "model":group().alias(),"stream":stream,"messages":[{"role":"user","content":"Synthetic greeting"},{"role":"assistant","content":"Synthetic previous answer","reasoning_content":reasoning,"model":"gemini-synthetic","usage":{"tokens":1}},{"role":"user","content":"Synthetic next question"}]
                });
                if protocol == Protocol::Anthropic {
                    let mut thought =
                        json!({"type":"thinking","thinking":"Synthetic visible thought"});
                    if !reasoning.is_null() {
                        thought["signature"] = if reasoning == "" {
                            Value::Null
                        } else {
                            json!("")
                        };
                    }
                    payload["max_tokens"] = json!(32);
                    payload["messages"][1] = json!({"role":"assistant","content":[thought,{"type":"text","text":"Synthetic previous answer"}]});
                } else if protocol == Protocol::Responses {
                    payload = json!({"model":group().alias(),"stream":stream,"input":[
                        {"role":"user","content":"Synthetic greeting"},
                        {"type":"reasoning","id":"rs_0","status":"completed","summary":[{"type":"summary_text","text":"Synthetic visible thought"}]},
                        {"role":"assistant","content":"Synthetic previous answer"},
                        {"role":"user","content":"Synthetic next question"}
                    ]});
                }
                let response = client
                    .post(&url)
                    .bearer_auth(format!("synthetic-{app}"))
                    .header("user-agent", "claude-cli/2.1.0 (external, cli)")
                    .header("x-claude-code-session-id", "synthetic-desktop-session")
                    .json(&payload)
                    .send()
                    .await?;
                assert_eq!(
                    response.status(),
                    StatusCode::OK,
                    "visible reasoning cannot require an opaque binding: {app}, {protocol:?}"
                );
                let text = response.text().await?;
                assert!(text.contains("Synthetic Grok reply"));
                if stream && protocol == Protocol::Chat {
                    assert!(text.contains("[DONE]"));
                }
                let body = tokio::time::timeout(Duration::from_secs(2), rx.recv())
                    .await?
                    .ok_or("missing request")?;
                assert_eq!(body["model"], "grok-4.5");
                if protocol == Protocol::Responses {
                    assert_eq!(body["input"], payload["input"]);
                }
                assert!(body["input"]
                    .to_string()
                    .contains("Synthetic previous answer"));
            }
            let opaque = if protocol == Protocol::Chat {
                vec![
                    json!({"role":"assistant","content":"Synthetic answer","reasoning_details":[{"type":"reasoning.encrypted","data":"synthetic-opaque"}]}),
                ]
            } else if protocol == Protocol::Anthropic {
                vec![
                    json!({"role":"assistant","content":[{"type":"thinking","thinking":"Synthetic thought","signature":"synthetic-seal"},{"type":"text","text":"Synthetic answer"}]}),
                    json!({"role":"assistant","content":[{"type":"redacted_thinking","data":"synthetic-opaque"},{"type":"text","text":"Synthetic answer"}]}),
                ]
            } else {
                vec![
                    json!({"type":"reasoning","id":"synthetic-unknown","summary":[{"type":"summary_text","text":"Synthetic thought"}],"encrypted_content":"synthetic-seal"}),
                    json!({"type":"reasoning","id":"synthetic-unknown","summary":[]}),
                    json!({"type":"item_reference","id":"synthetic-unknown"}),
                ]
            };
            for assistant in opaque {
                let payload = if protocol == Protocol::Responses {
                    json!({"model":group().alias(),"input":[assistant,{"role":"user","content":"Synthetic next question"}]})
                } else {
                    json!({"model":group().alias(),"max_tokens":32,"messages":[assistant,{"role":"user","content":"Synthetic next question"}]})
                };
                let forwarded = client
                    .post(&url)
                    .bearer_auth(format!("synthetic-{app}"))
                    .json(&payload)
                    .send()
                    .await?;
                assert_eq!(forwarded.status(), StatusCode::OK);
                let _ = tokio::time::timeout(Duration::from_secs(2), rx.recv())
                    .await?
                    .ok_or("missing forwarded opaque request")?;
            }
        }
    }
    proxy.stop().await?;
    task.abort();
    Ok(())
}

#[test]
fn forwarding_response_headers_are_bounded_and_never_include_credentials() {
    let source = http::HeaderMap::from_iter([
        (
            header::CONTENT_TYPE,
            http::HeaderValue::from_static("application/json"),
        ),
        (header::RETRY_AFTER, http::HeaderValue::from_static("5")),
        (
            http::HeaderName::from_static("x-request-id"),
            http::HeaderValue::from_static("synthetic-request"),
        ),
        (
            header::SET_COOKIE,
            http::HeaderValue::from_static("synthetic=value"),
        ),
        (
            header::AUTHORIZATION,
            http::HeaderValue::from_static("Bearer synthetic-opaque"),
        ),
        (
            header::CONTENT_LENGTH,
            http::HeaderValue::from_static("400"),
        ),
    ]);
    let filtered = public_response_headers(&source);
    assert_eq!(filtered.len(), 3);
    assert_eq!(filtered[header::RETRY_AFTER], "5");
    assert_eq!(filtered["x-request-id"], "synthetic-request");
    assert!(!filtered.contains_key(header::SET_COOKIE));
    assert!(!filtered.contains_key(header::AUTHORIZATION));
    assert!(!filtered.contains_key(header::CONTENT_LENGTH));
}

#[tokio::test]
#[serial_test::serial]
async fn gateway_streams_in_same_and_independent_conversations_run_concurrently(
) -> Result<(), Box<dyn std::error::Error>> {
    use axum::response::IntoResponse;
    let _security = RoutingOnlySecurity::install();
    let gate = Arc::new(tokio::sync::Semaphore::new(0));
    let upstream_gate = gate.clone();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let address = listener.local_addr()?;
    let task = tokio::spawn(async move {
        axum::serve(listener,Router::new().route("/responses",post(move || {
            let gate=upstream_gate.clone();
            async move {
                let stream=async_stream::stream! {
                    yield Ok::<_,std::io::Error>(bytes::Bytes::from_static(b"data: {\"type\":\"response.created\",\"response\":{\"id\":\"stream-response\"}}\n\n"));
                    let _permit=gate.acquire().await;
                    yield Ok(bytes::Bytes::from_static(b"data: {\"type\":\"response.completed\",\"response\":{\"id\":\"stream-response\",\"usage\":{\"input_tokens\":1,\"output_tokens\":1}}}\n\n"));
                };
                ([(header::CONTENT_TYPE,"text/event-stream")],Body::from_stream(stream)).into_response()
            }
        }))).await.unwrap();
    });
    let runtime = Arc::new(Runtime::default());
    runtime.set_global(menu(&format!("http://{address}/responses")), 0)?;
    let db = Arc::new(Database::memory()?);
    let policy = |name: &str| KeyPolicy {
        name: name.into(),
        models: vec![group().alias()],
        all_models: false,
        token_limit: None,
        period: Period::Never,
    };
    let key = db.create_gateway_key(policy("Synthetic stream A"))?;
    let other = db.create_gateway_key(policy("Synthetic stream B"))?;
    let server = ProxyServer::new(
        ProxyConfig {
            listen_port: 0,
            ..Default::default()
        },
        db,
        None,
    )
    .with_intent_runtime(runtime);
    let info = server.start().await?;
    let client = reqwest::Client::builder().no_proxy().build()?;
    let url = format!("http://127.0.0.1:{}/gateway/v1/responses", info.port);
    let send = |secret: &str, conversation: &str| {
        client
            .post(&url)
            .bearer_auth(secret)
            .header("session-id", conversation)
            .json(&json!({"model":group().alias(),"input":"synthetic","stream":true}))
            .send()
    };
    let first = tokio::time::timeout(Duration::from_secs(3), send(&key.secret, "same")).await??;
    assert_eq!(first.status(), StatusCode::OK);
    let concurrent =
        tokio::time::timeout(Duration::from_secs(3), send(&key.secret, "same")).await??;
    assert_eq!(concurrent.status(), StatusCode::OK);
    let unrelated =
        tokio::time::timeout(Duration::from_secs(3), send(&key.secret, "other")).await??;
    assert_eq!(unrelated.status(), StatusCode::OK);
    let isolated =
        tokio::time::timeout(Duration::from_secs(3), send(&other.secret, "same")).await??;
    assert_eq!(isolated.status(), StatusCode::OK);
    gate.add_permits(4);
    for response in [first, concurrent, unrelated, isolated] {
        tokio::time::timeout(Duration::from_secs(3), response.text()).await??;
    }
    server.stop().await?;
    task.abort();
    Ok(())
}

#[test]
fn gemini_accounts_share_quota_across_models_without_sharing_destinations() {
    use crate::provider::{Provider, ProviderMeta};
    let mut first = menu("http://synthetic.invalid/v1beta/models/one:generateContent")
        .groups
        .values()
        .next()
        .unwrap()
        .targets[0]
        .clone();
    let mut provider = Provider::with_id(
        "fixture".into(),
        "Synthetic Gemini".into(),
        json!({"base_url":"http://synthetic.invalid/v1beta"}),
        None,
    );
    provider.meta = Some(ProviderMeta {
        api_format: Some("gemini_native".into()),
        ..Default::default()
    });
    first.upstream = Some(provider);
    let mut second = first.clone();
    second.model = "two".into();
    second.url = "http://synthetic.invalid/v1beta/models/two:generateContent"
        .parse()
        .unwrap();
    assert!(first.same_account(&second));
    assert!(!first.same_destination(&second));
    second.headers.insert(
        header::AUTHORIZATION,
        http::HeaderValue::from_static("Bearer synthetic-rotated"),
    );
    assert!(!first.same_account(&second));
}

#[tokio::test]
#[serial_test::serial]
async fn gateway_selected_static_targets_convert_all_client_protocols(
) -> Result<(), Box<dyn std::error::Error>> {
    use crate::provider::{Provider, ProviderMeta};
    let _security = RoutingOnlySecurity::install();
    let _ = rustls::crypto::ring::default_provider().install_default();
    let (tx, mut rx) = tokio::sync::mpsc::channel(16);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let address = listener.local_addr()?;
    let task = tokio::spawn(async move {
        axum::serve(listener,Router::new().route("/*path",post(move |Json(body):Json<Value>| {
            let tx=tx.clone();
            async move {
                tx.send(body.clone()).await.unwrap();
                if body.get("messages").is_some() {
                    Json(json!({"id":"msg_fixture","type":"message","role":"assistant","model":"exact-model","content":[{"type":"text","text":"synthetic answer"}],"stop_reason":"end_turn","usage":{"input_tokens":1,"output_tokens":1}}))
                } else {
                    Json(json!({"id":"resp_fixture","object":"response","status":"completed","model":"exact-model","output":[{"type":"message","role":"assistant","content":[{"type":"output_text","text":"synthetic answer"}]}],"usage":{"input_tokens":1,"output_tokens":1}}))
                }
            }
        }))).await.unwrap();
    });
    let runtime = Arc::new(Runtime::default());
    let mut published = menu(&format!("http://{address}/responses"));
    published.groups.clear();
    for (id, output, path) in [
        ("responses", Protocol::Responses, "/v1/responses"),
        ("anthropic", Protocol::Anthropic, "/v1/messages"),
    ] {
        let mut resource = menu(&format!("http://{address}{path}"));
        let session = Arc::make_mut(resource.groups.values_mut().next().unwrap());
        session.group.id = id.into();
        let mut provider = Provider::with_id(
            "fixture".into(),
            "Synthetic cross".into(),
            json!({"env":{"ANTHROPIC_BASE_URL":format!("http://{address}"),"ANTHROPIC_API_KEY":concat!("synthetic","-source")}}),
            None,
        );
        provider.meta = Some(ProviderMeta {
            api_format: Some(output.format().into()),
            ..Default::default()
        });
        session.targets[0].upstream = Some(provider);
        published
            .groups
            .insert(session.group.alias(), Arc::new(session.clone()));
    }
    runtime.set_global(published, 0)?;
    let db = Arc::new(Database::memory()?);
    let key = db.create_gateway_key(KeyPolicy {
        name: "Synthetic cross".into(),
        models: vec![],
        all_models: true,
        token_limit: None,
        period: Period::Never,
    })?;
    let server = ProxyServer::new(
        ProxyConfig {
            listen_port: 0,
            ..Default::default()
        },
        db,
        None,
    )
    .with_intent_runtime(runtime);
    let info = server.start().await?;
    let client = reqwest::Client::builder().no_proxy().build()?;
    for (path, body) in [
        (
            "/v1/responses",
            json!({"model":"vary-auto/anthropic","input":"synthetic"}),
        ),
        (
            "/v1/chat/completions",
            json!({"model":"vary-auto/anthropic","messages":[{"role":"user","content":"synthetic"}]}),
        ),
        (
            "/v1/messages",
            json!({"model":"vary-auto/responses","max_tokens":16,"messages":[{"role":"user","content":"synthetic"}]}),
        ),
        (
            "/v1beta/models/vary-auto/responses:generateContent",
            json!({"contents":[{"role":"user","parts":[{"text":"synthetic"}]}]}),
        ),
    ] {
        let response = client
            .post(format!("http://127.0.0.1:{}/gateway{path}", info.port))
            .bearer_auth(&key.secret)
            .json(&body)
            .send()
            .await?;
        assert_eq!(response.status(), StatusCode::OK, "{path}");
        let _: Value = response.json().await?;
        let body = rx.recv().await.ok_or("cross request missing")?;
        assert_eq!(body["model"], "exact-model");
    }
    server.stop().await?;
    task.abort();
    Ok(())
}

#[tokio::test]
#[serial_test::serial]
async fn all_agent_connections_accept_anthropic_sdk_beta_without_leaking_it_across_protocols(
) -> Result<(), Box<dyn std::error::Error>> {
    use crate::provider::{Provider, ProviderMeta};
    use axum::response::IntoResponse;
    struct RestoreSecurity(crate::proxy::security::SecurityRuntimeConfig);
    impl Drop for RestoreSecurity {
        fn drop(&mut self) {
            crate::proxy::security::runtime::set_security_runtime_for_test(self.0.clone());
        }
    }
    let _security = RestoreSecurity((*crate::proxy::security::get_security_runtime()).clone());
    crate::proxy::security::runtime::set_security_runtime_for_test(Default::default());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let address = listener.local_addr()?;
    let (tx, mut rx) = tokio::sync::mpsc::channel(128);
    let task = tokio::spawn(async move {
        axum::serve(listener, Router::new().fallback(post(move |uri: http::Uri, headers: http::HeaderMap, Json(body): Json<Value>| {
            let tx = tx.clone();
            async move {
                let _ = tx.send((uri.clone(), headers, body.clone())).await;
                let (value, frames) = match uri.path() {
                    path if path.ends_with("/messages/count_tokens") => (json!({"input_tokens":19}), vec![]),
                    path if path.ends_with("/messages") => (
                        json!({"id":"msg_sdk","type":"message","role":"assistant","model":"exact-model","content":[{"type":"text","text":"synthetic answer"}],"stop_reason":"end_turn","usage":{"input_tokens":1,"output_tokens":1}}),
                        vec![json!({"type":"message_start","message":{"id":"msg_sdk","type":"message","role":"assistant","model":"exact-model","content":[],"usage":{"input_tokens":1,"output_tokens":0}}}),json!({"type":"content_block_start","index":0,"content_block":{"type":"text","text":""}}),json!({"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"synthetic answer"}}),json!({"type":"content_block_stop","index":0}),json!({"type":"message_delta","delta":{"stop_reason":"end_turn"},"usage":{"output_tokens":1}}),json!({"type":"message_stop"})],
                    ),
                    path if path.ends_with("/chat/completions") => (
                        json!({"id":"chat_sdk","object":"chat.completion","model":"exact-model","choices":[{"index":0,"message":{"role":"assistant","content":"synthetic answer"},"finish_reason":"stop"}],"usage":{"prompt_tokens":1,"completion_tokens":1}}),
                        vec![json!({"id":"chat_sdk","object":"chat.completion.chunk","model":"exact-model","choices":[{"index":0,"delta":{"role":"assistant","content":"synthetic answer"},"finish_reason":null}]}),json!({"id":"chat_sdk","object":"chat.completion.chunk","choices":[{"index":0,"delta":{},"finish_reason":"stop"}],"usage":{"prompt_tokens":1,"completion_tokens":1}})],
                    ),
                    path if path.ends_with("/responses") => (
                        json!({"id":"resp_sdk","object":"response","status":"completed","model":"exact-model","output":[{"type":"message","role":"assistant","content":[{"type":"output_text","text":"synthetic answer"}]}],"usage":{"input_tokens":1,"output_tokens":1}}),
                        vec![json!({"type":"response.created","response":{"id":"resp_sdk","model":"exact-model","status":"in_progress","output":[]}}),json!({"type":"response.output_text.delta","output_index":0,"content_index":0,"delta":"synthetic answer"}),json!({"type":"response.completed","response":{"id":"resp_sdk","status":"completed","output":[{"type":"message","role":"assistant","content":[{"type":"output_text","text":"synthetic answer"}]}],"usage":{"input_tokens":1,"output_tokens":1}}})],
                    ),
                    _ => (
                        json!({"candidates":[{"content":{"role":"model","parts":[{"text":"synthetic answer"}]},"finishReason":"STOP"}],"usageMetadata":{"promptTokenCount":1,"candidatesTokenCount":1}}),
                        vec![json!({"candidates":[{"content":{"role":"model","parts":[{"text":"synthetic answer"}]},"finishReason":"STOP"}],"usageMetadata":{"promptTokenCount":1,"candidatesTokenCount":1}})],
                    ),
                };
                if body["stream"] != true && !uri.path().ends_with(":streamGenerateContent") {
                    return Json(value).into_response();
                }
                let frames = frames.iter().map(|value| {
                    let event = value["type"].as_str().map(|kind| format!("event: {kind}\n")).unwrap_or_default();
                    format!("{event}data: {value}\n\n")
                }).collect::<String>();
                ([(header::CONTENT_TYPE, "text/event-stream")], frames).into_response()
            }
        }))).await
    });
    let runtime = Arc::new(Runtime::default());
    let mut published = menu(&format!("http://{address}/v1/messages"));
    published.groups.clear();
    for (id, format, path) in [
        ("sdk-anthropic", "anthropic", "/v1/messages"),
        ("sdk-chat", "openai_chat", "/v1/chat/completions"),
        ("sdk-responses", "openai_responses", "/v1/responses"),
        (
            "sdk-gemini",
            "gemini_native",
            "/v1beta/models/exact-model:generateContent",
        ),
    ] {
        let mut resource = menu(&format!("http://{address}{path}"));
        let session = Arc::make_mut(
            resource
                .groups
                .values_mut()
                .next()
                .ok_or("missing session")?,
        );
        session.group.id = id.into();
        let mut provider = Provider::with_id(
            "fixture".into(),
            "Synthetic SDK".into(),
            json!({"env":{"ANTHROPIC_BASE_URL":format!("http://{address}"),"ANTHROPIC_API_KEY":concat!("synthetic", "-upstream")}}),
            None,
        );
        provider.meta = Some(ProviderMeta {
            api_format: Some(format.into()),
            ..Default::default()
        });
        session.targets[0].upstream = Some(provider);
        published
            .groups
            .insert(session.group.alias(), Arc::new(session.clone()));
    }
    runtime.set_global(published, 0)?;
    for app in crate::services::agent_connections::APPS
        .iter()
        .copied()
        .filter(|app| *app != "codex")
        .chain(std::iter::once("trae"))
    {
        runtime
            .connections
            .install(&crate::services::agent_connections::Receipt {
                app: app.into(),
                token: format!("synthetic-{app}"),
                model: "vary-auto/sdk-anthropic".into(),
                model_map: ["anthropic", "chat", "responses", "gemini"]
                    .into_iter()
                    .map(|protocol| {
                        (
                            format!("wire-{protocol}"),
                            format!("vary-auto/sdk-{protocol}"),
                        )
                    })
                    .collect(),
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
        Arc::new(Database::memory()?),
        None,
    )
    .with_intent_runtime(runtime);
    let info = server.start().await?;
    let client = reqwest::Client::builder().no_proxy().build()?;
    for app in crate::services::agent_connections::APPS
        .iter()
        .copied()
        .filter(|app| *app != "codex")
        .chain(std::iter::once("trae"))
    {
        let root = format!("http://127.0.0.1:{}/connections/{app}/v1", info.port);
        for protocol in ["anthropic", "chat", "responses", "gemini"] {
            for stream in [false, true] {
                let response = client.post(format!("{root}/messages?beta=true"))
                    .bearer_auth(format!("synthetic-{app}"))
                    .header("user-agent", "claude-cli/2.1.0 (external, cli)")
                    .header("anthropic-version", "2023-06-01")
                    .header("anthropic-beta", "synthetic-beta")
                    .header("x-stainless-lang", "js")
                    .header("x-claude-code-session-id", "synthetic-session")
                    .header("cookie", "synthetic-caller-cookie")
                    .json(&json!({"model":format!("wire-{protocol}"),"max_tokens":32,"stream":stream,"messages":[{"role":"user","content":"synthetic request"}]})).send().await?;
                let status = response.status();
                let reply = response.text().await?;
                let code = serde_json::from_str::<Value>(&reply)
                    .ok()
                    .and_then(|body| body["error"]["code"].as_str().map(str::to_owned));
                assert_eq!(
                    status,
                    StatusCode::OK,
                    "{app} -> {protocol}, stream={stream}, code={code:?}"
                );
                assert!(
                    reply.contains("synthetic answer"),
                    "reply missing for {app} -> {protocol}"
                );
                let (uri, headers, body) = tokio::time::timeout(Duration::from_secs(5), rx.recv())
                    .await?
                    .ok_or("missing SDK request")?;
                assert_eq!(
                    uri.query(),
                    if protocol == "anthropic" {
                        Some("beta=true")
                    } else if protocol == "gemini" && stream {
                        Some("alt=sse")
                    } else {
                        None
                    },
                    "wrong SDK query for {app} -> {protocol}"
                );
                if protocol != "gemini" {
                    assert_eq!(body["model"], "exact-model");
                }
                assert!(!headers.contains_key("cookie"));
                assert_ne!(
                    headers
                        .get(header::AUTHORIZATION)
                        .and_then(|value| value.to_str().ok()),
                    Some(format!("Bearer synthetic-{app}").as_str())
                );
                if protocol == "anthropic" {
                    assert_eq!(
                        headers[header::USER_AGENT],
                        "claude-cli/2.1.0 (external, cli)"
                    );
                    assert_eq!(headers["x-stainless-lang"], "js");
                    assert_eq!(headers["x-claude-code-session-id"], "synthetic-session");
                    assert_eq!(headers["anthropic-beta"], "synthetic-beta");
                }
            }
        }
        let count = client.post(format!("{root}/messages/count_tokens?beta=true"))
            .bearer_auth(format!("synthetic-{app}"))
            .header("user-agent", "claude-cli/2.1.0 (external, cli)")
            .json(&json!({"model":"wire-anthropic","messages":[{"role":"user","content":"synthetic count"},{"role":"assistant","content":[{"type":"tool_use","id":"synthetic-call","name":"synthetic_tool","input":{}}]},{"role":"user","content":[{"type":"tool_result","tool_use_id":"synthetic-call","content":"synthetic result"}]}],"tools":[{"name":"synthetic_tool","input_schema":{"type":"object"}}],"vendor":{"preserved":true}})).send().await?;
        assert_eq!(
            count.status(),
            StatusCode::OK,
            "token count unavailable for {app}"
        );
        assert_eq!(count.json::<Value>().await?["input_tokens"], 19);
        let (uri, _, body) = tokio::time::timeout(Duration::from_secs(5), rx.recv())
            .await?
            .ok_or("missing count request")?;
        assert!(uri.path().ends_with("/messages/count_tokens"));
        assert_eq!(uri.query(), None);
        assert_eq!(body["model"], "exact-model");
        assert_eq!(body["tools"][0]["name"], "synthetic_tool");
        assert_eq!(
            body["messages"][2]["content"][0]["tool_use_id"],
            "synthetic-call"
        );
        assert_eq!(body["vendor"]["preserved"], true);
        assert!(body.get("max_tokens").is_none());
        assert!(body.get("thinking").is_none());
        assert!(body.get("output_config").is_none());
        for protocol in ["chat", "responses", "gemini"] {
            let count = client.post(format!("{root}/messages/count_tokens?beta=true"))
                .bearer_auth(format!("synthetic-{app}"))
                .json(&json!({"model":format!("wire-{protocol}"),"messages":[{"role":"user","content":"synthetic estimate"}]})).send().await?;
            assert_eq!(
                count.status(),
                StatusCode::OK,
                "local estimate unavailable for {app}"
            );
            assert!(count.json::<Value>().await?["input_tokens"]
                .as_u64()
                .is_some());
        }
        assert!(
            rx.try_recv().is_err(),
            "local estimate made a generation request"
        );
        for (endpoint, query) in [
            ("messages", "beta=false"),
            ("messages", "beta=true&key=synthetic-query"),
            ("messages", "unknown=1"),
            ("messages/count_tokens", "beta=false"),
            ("messages/count_tokens", "beta=true&unknown=1"),
            ("responses", "beta=true"),
            ("chat/completions", "beta=true"),
            ("models", "beta=true"),
        ] {
            let url = format!("{root}/{endpoint}?{query}");
            let request = if endpoint == "models" {
                client.get(url)
            } else {
                client.post(url).json(&json!({"model":"wire-anthropic","input":"synthetic","messages":[{"role":"user","content":"synthetic"}]}))
            };
            let response = request
                .bearer_auth(format!("synthetic-{app}"))
                .send()
                .await?;
            assert_eq!(
                response.status(),
                StatusCode::BAD_REQUEST,
                "unexpected query accepted for {app}"
            );
            let error: Value = response.json().await?;
            assert_eq!(error["error"]["code"], "routing_query_unsupported");
        }
        assert!(rx.try_recv().is_err(), "rejected query reached upstream");
    }
    for protocol in ["chat", "responses", "gemini"] {
        let unavailable = client
            .post(format!("http://127.0.0.1:{}/connections/claude/v1/messages/count_tokens", info.port))
            .bearer_auth("synthetic-claude")
            .json(&json!({"model":format!("wire-{protocol}"),"messages":[{"role":"user","content":[{"type":"document","source":{"type":"text","data":"synthetic document"}}]}]}))
            .send().await?;
        assert_eq!(unavailable.status(), StatusCode::BAD_REQUEST);
        assert_eq!(
            unavailable.json::<Value>().await?["error"]["code"],
            "routing_token_estimate_unavailable"
        );
    }
    assert!(
        rx.try_recv().is_err(),
        "unsupported estimate reached upstream"
    );
    let mut security = crate::proxy::security::SecurityRuntimeConfig::default();
    security.builtin_action_overrides.insert(
        "rsa_ssh_private_key".into(),
        crate::proxy::security::types::AuditAction::Block,
    );
    crate::proxy::security::runtime::set_security_runtime_for_test(security);
    for protocol in ["anthropic", "responses"] {
        let blocked = client
            .post(format!("http://127.0.0.1:{}/connections/claude/v1/messages/count_tokens", info.port))
            .bearer_auth("synthetic-claude")
            .json(&json!({"model":format!("wire-{protocol}"),"messages":[{"role":"user","content":format!("-----BEGIN {}-----\nsynthetic-only\n-----END {}-----", "RSA PRIVATE KEY", "RSA PRIVATE KEY")}]}))
            .send().await?;
        assert_eq!(blocked.status(), StatusCode::BAD_REQUEST);
        let blocked = blocked.json::<Value>().await?;
        assert_eq!(blocked["type"], "error");
        assert_eq!(blocked["error"]["type"], "invalid_request_error");
    }
    assert!(rx.try_recv().is_err(), "blocked count reached upstream");
    server.stop().await?;
    task.abort();
    Ok(())
}

#[tokio::test]
#[serial_test::serial]
async fn trae_native_origin_chat_preserves_authentication_and_browser_rejection(
) -> Result<(), Box<dyn std::error::Error>> {
    use axum::response::IntoResponse;
    struct RestoreSecurity(crate::proxy::security::SecurityRuntimeConfig);
    impl Drop for RestoreSecurity {
        fn drop(&mut self) {
            crate::proxy::security::runtime::set_security_runtime_for_test(self.0.clone());
        }
    }
    let _security = RestoreSecurity((*crate::proxy::security::get_security_runtime()).clone());
    crate::proxy::security::runtime::set_security_runtime_for_test(Default::default());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let address = listener.local_addr()?;
    let (tx, mut rx) = tokio::sync::mpsc::channel(8);
    let task = tokio::spawn(async move {
        axum::serve(listener, Router::new().route("/v1/chat/completions", post(move |headers: http::HeaderMap, Json(body): Json<Value>| {
            let tx = tx.clone();
            async move {
                let _ = tx.send((headers, body.clone())).await;
                if body["stream"] == true {
                    return ([(header::CONTENT_TYPE, "text/event-stream")], concat!(
                        "data: {\"id\":\"synthetic-chat\",\"object\":\"chat.completion.chunk\",\"choices\":[{\"index\":0,\"delta\":{\"role\":\"assistant\",\"content\":\"synthetic answer\"},\"finish_reason\":null}]}\n\n",
                        "data: {\"id\":\"synthetic-chat\",\"object\":\"chat.completion.chunk\",\"choices\":[{\"index\":0,\"delta\":{},\"finish_reason\":\"stop\"}]}\n\n",
                        "data: [DONE]\n\n"
                    )).into_response();
                }
                Json(json!({"id":"synthetic-chat","object":"chat.completion","model":"exact-model","choices":[{"index":0,"message":{"role":"assistant","content":"synthetic answer"},"finish_reason":"stop"}],"usage":{"prompt_tokens":1,"completion_tokens":1}})).into_response()
            }
        }))).await
    });
    let runtime = Arc::new(Runtime::default());
    let mut published = menu(&format!("http://{address}/v1/chat/completions"));
    let session = Arc::make_mut(
        published
            .groups
            .values_mut()
            .next()
            .ok_or("missing fixture")?,
    );
    let mut provider = crate::provider::Provider::with_id(
        "fixture".into(),
        "Synthetic TRAE upstream".into(),
        json!({"env":{"ANTHROPIC_BASE_URL":format!("http://{address}"),"ANTHROPIC_API_KEY":concat!("synthetic", "-upstream")}}),
        None,
    );
    provider.meta = Some(crate::provider::ProviderMeta {
        api_format: Some("openai_chat".into()),
        ..Default::default()
    });
    session.targets[0].upstream = Some(provider);
    runtime.set_global(published, 0)?;
    for app in ["trae", "claude"] {
        runtime
            .connections
            .install(&crate::services::agent_connections::Receipt {
                app: app.into(),
                token: format!("synthetic-{app}"),
                model: group().alias(),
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
        Arc::new(Database::memory()?),
        None,
    )
    .with_intent_runtime(runtime.clone());
    let info = server.start().await?;
    let client = reqwest::Client::builder().no_proxy().build()?;
    let root = format!("http://127.0.0.1:{}/connections", info.port);
    let payload = json!({"model":group().alias(),"messages":[{"role":"user","content":"synthetic request"}],"temperature":0.25,"max_tokens":32});
    for (origin, stream) in [
        (None, false),
        (None, true),
        (Some("vscode-file://vscode-app"), false),
        (Some("vscode-file://vscode-app"), true),
    ] {
        let mut body = payload.clone();
        body["stream"] = json!(stream);
        let mut request = client
            .post(format!("{root}/trae/v1/chat/completions"))
            .bearer_auth("synthetic-trae")
            .header("sec-fetch-site", "cross-site")
            .header("sec-fetch-mode", "cors");
        if let Some(origin) = origin {
            request = request.header("origin", origin);
        }
        let response = request.json(&body).send().await?;
        let status = response.status();
        assert!(!response
            .headers()
            .contains_key("access-control-allow-origin"));
        assert!(!response
            .headers()
            .contains_key("access-control-allow-credentials"));
        let reply = response.text().await?;
        let code = serde_json::from_str::<Value>(&reply)
            .ok()
            .and_then(|body| body["error"]["code"].as_str().map(str::to_owned));
        assert_eq!(
            status,
            StatusCode::OK,
            "native TRAE origin={}, stream={stream}, code={code:?}",
            origin.is_some()
        );
        assert!(reply.contains("synthetic answer"));
        let (headers, forwarded) = tokio::time::timeout(Duration::from_secs(5), rx.recv())
            .await?
            .ok_or("missing synthetic request")?;
        assert_eq!(forwarded["model"], "exact-model");
        assert_eq!(forwarded["messages"], body["messages"]);
        assert_eq!(forwarded["temperature"], body["temperature"]);
        assert_eq!(forwarded["stream"], stream);
        assert!(!headers.contains_key("origin"));
        assert!(!headers.contains_key("sec-fetch-site"));
        assert!(!headers.contains_key("sec-fetch-mode"));
        assert_eq!(
            headers
                .get(header::AUTHORIZATION)
                .and_then(|value| value.to_str().ok()),
            Some("Bearer synthetic-upstream")
        );
    }
    for (origin, token) in [None, Some("vscode-file://vscode-app")]
        .into_iter()
        .flat_map(|origin| {
            [None, Some("synthetic-wrong"), Some("synthetic-claude")]
                .into_iter()
                .map(move |token| (origin, token))
        })
    {
        let mut request = client
            .post(format!("{root}/trae/v1/chat/completions"))
            .header("sec-fetch-site", "cross-site");
        if let Some(origin) = origin {
            request = request.header("origin", origin);
        }
        if let Some(token) = token {
            request = request.bearer_auth(token);
        }
        let response = request.json(&payload).send().await?;
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
        assert_eq!(
            response.json::<Value>().await?["error"]["code"],
            "agent_connection_unavailable"
        );
    }
    for (method, app, endpoint, origin, fetch_site) in [
        (
            http::Method::POST,
            "trae",
            "chat/completions",
            Some("https://fixture.invalid"),
            None,
        ),
        (
            http::Method::POST,
            "trae",
            "chat/completions",
            Some("null"),
            Some("cross-site"),
        ),
        (
            http::Method::POST,
            "claude",
            "chat/completions",
            None,
            Some("cross-site"),
        ),
        (
            http::Method::GET,
            "trae",
            "models",
            None,
            Some("cross-site"),
        ),
        (
            http::Method::OPTIONS,
            "trae",
            "chat/completions",
            None,
            Some("cross-site"),
        ),
        (
            http::Method::POST,
            "claude",
            "chat/completions",
            Some("vscode-file://vscode-app"),
            Some("cross-site"),
        ),
        (
            http::Method::GET,
            "trae",
            "models",
            Some("vscode-file://vscode-app"),
            Some("cross-site"),
        ),
        (
            http::Method::OPTIONS,
            "trae",
            "chat/completions",
            Some("vscode-file://vscode-app"),
            Some("cross-site"),
        ),
    ] {
        let mut request = client
            .request(method.clone(), format!("{root}/{app}/v1/{endpoint}"))
            .bearer_auth(format!("synthetic-{app}"));
        if let Some(origin) = origin {
            request = request.header("origin", origin);
        }
        if let Some(fetch_site) = fetch_site {
            request = request.header("sec-fetch-site", fetch_site);
        }
        if method == http::Method::OPTIONS {
            request = request
                .header("access-control-request-method", "POST")
                .header(
                    "access-control-request-headers",
                    "authorization,content-type",
                );
        }
        let response = request.json(&payload).send().await?;
        assert_eq!(
            response.status(),
            StatusCode::FORBIDDEN,
            "{method} {app}/{endpoint}"
        );
        assert!(!response
            .headers()
            .contains_key("access-control-allow-origin"));
        assert!(!response
            .headers()
            .contains_key("access-control-allow-credentials"));
        assert!(!response
            .headers()
            .contains_key("access-control-allow-methods"));
        assert_eq!(
            response.json::<Value>().await?["error"]["code"],
            "routing_local_clients_only"
        );
    }
    let response = client
        .post(format!("{root}/trae/v1/chat/completions?unsupported=1"))
        .bearer_auth("synthetic-trae")
        .header("origin", "vscode-file://vscode-app")
        .header("sec-fetch-site", "cross-site")
        .json(&payload)
        .send()
        .await?;
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    assert_eq!(
        response.json::<Value>().await?["error"]["code"],
        "routing_query_unsupported"
    );
    let mut security = crate::proxy::security::SecurityRuntimeConfig::default();
    security.builtin_action_overrides.insert(
        "rsa_ssh_private_key".into(),
        crate::proxy::security::types::AuditAction::Block,
    );
    crate::proxy::security::runtime::set_security_runtime_for_test(security);
    let response = client
        .post(format!("{root}/trae/v1/chat/completions"))
        .bearer_auth("synthetic-trae")
        .header("sec-fetch-site", "cross-site")
        .json(&json!({"model":group().alias(),"messages":[{"role":"user","content":format!("-----BEGIN {}-----\nsynthetic-only\n-----END {}-----", "RSA PRIVATE KEY", "RSA PRIVATE KEY")}]}))
        .send()
        .await?;
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    assert_eq!(
        response.json::<Value>().await?["error"]["code"],
        "sensitive_data_blocked"
    );
    runtime.connections.revoke("trae", "test");
    let response = client
        .post(format!("{root}/trae/v1/chat/completions"))
        .bearer_auth("synthetic-trae")
        .header("sec-fetch-site", "cross-site")
        .json(&payload)
        .send()
        .await?;
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    assert!(rx.try_recv().is_err(), "rejected request reached upstream");
    server.stop().await?;
    task.abort();
    Ok(())
}

#[tokio::test]
#[serial_test::serial]
async fn agent_connections_share_global_routes_without_agent_owned_providers(
) -> Result<(), Box<dyn std::error::Error>> {
    struct RestoreSecurity(crate::proxy::security::SecurityRuntimeConfig);
    impl Drop for RestoreSecurity {
        fn drop(&mut self) {
            crate::proxy::security::runtime::set_security_runtime_for_test(self.0.clone());
        }
    }
    let restore_security =
        RestoreSecurity((*crate::proxy::security::get_security_runtime()).clone());
    crate::proxy::security::runtime::set_security_runtime_for_test(
        crate::proxy::security::SecurityRuntimeConfig {
            enabled: false,
            ..Default::default()
        },
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let address = listener.local_addr()?;
    let (tx, mut rx) = tokio::sync::mpsc::channel(8);
    let task = tokio::spawn(async move {
        let _ = axum::serve(listener, Router::new().route("/responses", post(move |headers: http::HeaderMap, Json(body): Json<Value>| {
            let tx = tx.clone(); async move { let _ = tx.send((headers, body)).await; Json(json!({"id":"synthetic-response", "object":"response", "output":[
                {"type":"reasoning","id":"synthetic-reasoning-one","summary":[]},
                {"type":"reasoning","id":"synthetic-reasoning-two","summary":[],"encrypted_content":"synthetic-opaque-state"},
                {"type":"reasoning","id":"synthetic-reasoning-three","summary":[{"type":"summary_text","text":"Synthetic summary"}]}
            ], "usage":{"input_tokens":1,"output_tokens":1}})) }
        }))).await;
    });
    let runtime = Arc::new(Runtime::default());
    let mut shared = menu(&format!("http://{address}/responses"));
    let session = Arc::make_mut(shared.groups.values_mut().next().ok_or("missing fixture")?);
    // Cross-protocol consumers require an explicit static source, not inferred credentials.
    let mut upstream = crate::provider::Provider::with_id(
        "fixture".into(),
        "Synthetic Responses source".into(),
        json!({"env":{"ANTHROPIC_BASE_URL":format!("http://{address}"),"ANTHROPIC_API_KEY":"synthetic-upstream"}}),
        None,
    );
    upstream.meta = Some(crate::provider::ProviderMeta {
        api_format: Some("openai_responses".into()),
        ..Default::default()
    });
    session.targets[0].upstream = Some(upstream);
    session.targets[0].effort = crate::services::intent_routing::effort::Capability::parse(
        &json!({"reasoningLevels":["low","high"]}),
    );
    runtime.set_global(shared, 0)?;
    for app in crate::services::agent_connections::APPS
        .iter()
        .copied()
        .chain(std::iter::once("trae"))
        .filter(|app| *app != "codex")
    {
        runtime
            .connections
            .install(&crate::services::agent_connections::Receipt {
                app: app.into(),
                token: format!("synthetic-{app}"),
                model: group().alias(),
                model_map: if app == "claude-desktop" {
                    std::collections::BTreeMap::from([(
                        "desktop-hidden-wire".into(),
                        group().alias(),
                    )])
                } else {
                    Default::default()
                },
                visible_models: (app == "claude-desktop").then(Vec::new),
                files: vec![],
                suspended: false,
                applied_at_ms: None,
            })?;
    }
    let db = Arc::new(Database::memory()?);
    assert!(db.get_all_providers("claude")?.is_empty());
    assert!(db.get_all_providers("pi")?.is_empty());
    let server = ProxyServer::new(
        ProxyConfig {
            listen_port: 0,
            ..Default::default()
        },
        db.clone(),
        None,
    )
    .with_intent_runtime(runtime.clone());
    let info = server.start().await?;
    let client = reqwest::Client::builder().no_proxy().build()?;
    for app in crate::services::agent_connections::APPS
        .iter()
        .copied()
        .chain(std::iter::once("trae"))
        .filter(|app| *app != "codex")
    {
        let root = format!("http://127.0.0.1:{}/connections/{app}/v1", info.port);
        assert_eq!(
            client
                .get(format!("{root}/models"))
                .bearer_auth("synthetic-wrong")
                .send()
                .await?
                .status(),
            StatusCode::UNAUTHORIZED
        );
        let wire = if app == "claude-desktop" {
            "desktop-hidden-wire".to_owned()
        } else {
            group().alias()
        };
        let first = client
            .post(format!("{root}/responses"))
            .bearer_auth(format!("synthetic-{app}"))
            .json(&json!({"model":wire,"input":"Synthetic first turn"}));
        // Native Fetch Metadata is allowed only on TRAE's Chat endpoint.
        // This common Responses fixture uses the plain local consumer contract.
        let first = first.send().await?;
        assert_eq!(first.status(), StatusCode::OK, "{app}");
        let _ = first.bytes().await?;
        let _ = rx.recv().await.ok_or("missing first request")?;
        let history = json!([
            {"role":"user","content":"Synthetic first turn"},
            {"type":"reasoning","id":"synthetic-reasoning-one","content":[{"type":"reasoning_text","text":"Synthetic retained thought"}],"custom":"kept"},
            {"type":"reasoning","id":"synthetic-reasoning-two","summary":null,"encrypted_content":"synthetic-opaque-state"},
            {"type":"reasoning","id":"synthetic-reasoning-three","summary":[{"type":"summary_text","text":"Synthetic summary"}]},
            {"role":"assistant","content":"Synthetic first answer"},
            {"role":"user","content":"Synthetic second turn"}
        ]);
        let response = client
            .post(format!("{root}/responses"))
            .bearer_auth(format!("synthetic-{app}"))
            .json(&json!({"model":wire, "input":history, "reasoning":{"effort":"max","summary":"auto"}}));
        let response = response.send().await?;
        assert_eq!(response.status(), StatusCode::OK, "{app}");
        let (headers, body) = rx.recv().await.ok_or("missing request")?;
        assert_eq!(body["model"], "exact-model");
        assert_eq!(body["reasoning"]["effort"], "high", "{app}");
        assert_eq!(body["reasoning"]["summary"], "auto", "{app}");
        let mut expected = history;
        if app == "trae" {
            expected[1]["summary"] = json!([]);
        }
        assert_eq!(body["input"], expected, "{app}");
        assert_ne!(
            headers.get("authorization").and_then(|h| h.to_str().ok()),
            Some(format!("Bearer synthetic-{app}").as_str())
        );
    }
    for (app, site, mode, origin, credential, expected) in [
        (
            "trae",
            "cross-site",
            "no-cors",
            None,
            "synthetic-trae",
            StatusCode::FORBIDDEN,
        ),
        (
            "trae",
            "same-origin",
            "cors",
            None,
            "synthetic-trae",
            StatusCode::FORBIDDEN,
        ),
        (
            "trae",
            "none",
            "navigate",
            None,
            "synthetic-trae",
            StatusCode::FORBIDDEN,
        ),
        (
            "trae",
            "none",
            "",
            None,
            "synthetic-trae",
            StatusCode::FORBIDDEN,
        ),
        (
            "trae",
            "none",
            "no-cors",
            Some("null"),
            "synthetic-trae",
            StatusCode::FORBIDDEN,
        ),
        (
            "trae",
            "none",
            "no-cors",
            Some("https://synthetic.example"),
            "synthetic-trae",
            StatusCode::FORBIDDEN,
        ),
        (
            "trae",
            "none",
            "no-cors",
            None,
            "synthetic-wrong",
            StatusCode::UNAUTHORIZED,
        ),
        (
            "claude",
            "none",
            "no-cors",
            None,
            "synthetic-claude",
            StatusCode::FORBIDDEN,
        ),
    ] {
        let mut request = client
            .post(format!(
                "http://127.0.0.1:{}/connections/{app}/v1/responses",
                info.port
            ))
            .bearer_auth(credential)
            .json(&json!({"model":group().alias(),"input":"Synthetic rejected request"}));
        if credential != "synthetic-wrong" {
            request = request
                .header("sec-fetch-site", site)
                .header("sec-fetch-mode", mode);
        }
        if let Some(origin) = origin {
            request = request.header("origin", origin);
        }
        assert_eq!(
            request.send().await?.status(),
            expected,
            "{app} {site} {mode}"
        );
    }
    for peer in [
        None,
        Some("192.0.2.1:12345".parse::<std::net::SocketAddr>()?),
    ] {
        use tower::Service;
        let mut request = http::Request::builder()
            .method("POST")
            .uri("/connections/trae/v1/responses")
            .header("authorization", "Bearer synthetic-trae")
            .header("sec-fetch-site", "none")
            .header("sec-fetch-mode", "no-cors")
            .header("content-type", "application/json")
            .body(axum::body::Body::from("{}"))?;
        if let Some(peer) = peer {
            request.extensions_mut().insert(peer);
        }
        assert_eq!(
            server.build_router().call(request).await?.status(),
            StatusCode::FORBIDDEN
        );
    }
    assert!(rx.try_recv().is_err(), "rejected request reached upstream");
    crate::proxy::security::runtime::set_security_runtime_for_test(Default::default());
    let synthetic_phone = ["138", "0000", "1234"].concat();
    let redacted = client
        .post(format!(
            "http://127.0.0.1:{}/connections/qoder/v1/chat/completions",
            info.port
        ))
        .bearer_auth("synthetic-qoder")
        .json(&json!({
            "model":group().alias(),
            "messages":[{"role":"user","content":format!("Synthetic contact: {synthetic_phone}")}]
        }))
        .send()
        .await?;
    assert_eq!(redacted.status(), StatusCode::OK);
    let _ = redacted.bytes().await?;
    let (_, forwarded) = rx.recv().await.ok_or("missing redacted request")?;
    assert!(forwarded["input"].is_array());
    assert!(forwarded.get("messages").is_none());
    let forwarded = forwarded.to_string();
    assert!(
        !forwarded.contains(&synthetic_phone),
        "unredacted synthetic phone reached upstream"
    );
    assert!(forwarded.contains("[REDACTED]"));
    let mut security = crate::proxy::security::SecurityRuntimeConfig::default();
    security.builtin_action_overrides.insert(
        "rsa_ssh_private_key".into(),
        crate::proxy::security::types::AuditAction::Block,
    );
    crate::proxy::security::runtime::set_security_runtime_for_test(security);
    let blocked = client
        .post(format!("http://127.0.0.1:{}/connections/claude/v1/responses", info.port))
        .bearer_auth("synthetic-claude")
        .json(&json!({"model":group().alias(), "input":format!("-----BEGIN {}-----\nsynthetic-only\n-----END {}-----", "RSA PRIVATE KEY", "RSA PRIVATE KEY")}))
        .send().await?;
    drop(restore_security);
    assert_eq!(blocked.status(), StatusCode::BAD_REQUEST);
    let blocked: Value = blocked.json().await?;
    assert_eq!(blocked["error"]["code"], "sensitive_data_blocked");
    assert!(blocked.get("type").is_none());
    runtime.connections.revoke("claude", "test");
    let response = client
        .post(format!(
            "http://127.0.0.1:{}/connections/claude/v1/responses",
            info.port
        ))
        .bearer_auth("synthetic-claude")
        .json(&json!({"model":group().alias(),"input":"synthetic"}))
        .send()
        .await?;
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    server.stop().await?;
    task.abort();
    Ok(())
}

#[tokio::test]
#[serial_test::serial]
async fn gemini_agent_connection_maps_url_alias_and_strips_local_credentials(
) -> Result<(), Box<dyn std::error::Error>> {
    use crate::provider::{Provider, ProviderMeta};
    use crate::proxy::gateway::{self, KeyPolicy, Period};
    use crate::proxy::security::{
        get_security_runtime, runtime::set_security_runtime_for_test, SecurityRuntimeConfig,
    };
    struct RestoreSecurity(SecurityRuntimeConfig);
    impl Drop for RestoreSecurity {
        fn drop(&mut self) {
            set_security_runtime_for_test(self.0.clone());
        }
    }
    let _restore = RestoreSecurity((*get_security_runtime()).clone());
    set_security_runtime_for_test(SecurityRuntimeConfig::default());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let address = listener.local_addr()?;
    let (tx, mut rx) = tokio::sync::mpsc::channel(8);
    let task = tokio::spawn(async move {
        axum::serve(listener, Router::new().route("/*path", post(move |uri: http::Uri, headers: http::HeaderMap, Json(body): Json<Value>| {
            let tx = tx.clone();
            async move {
                let _ = tx.send((uri,headers,body)).await;
                Json(json!({"candidates":[{"content":{"role":"model","parts":[{"text":"synthetic"}]}}],"usageMetadata":{"promptTokenCount":1,"candidatesTokenCount":1}}))
            }
        }))).await
    });
    let runtime = Arc::new(Runtime::default());
    let mut resource = menu(&format!(
        "http://{address}/v1beta/models/exact-model:generateContent"
    ));
    let session = Arc::make_mut(
        resource
            .groups
            .values_mut()
            .next()
            .ok_or("missing session")?,
    );
    let mut provider = Provider::with_id("fixture".into(), "Fixture".into(), json!({}), None);
    provider.meta = Some(ProviderMeta {
        api_format: Some("gemini_native".into()),
        ..Default::default()
    });
    session.targets[0].upstream = Some(provider);
    let alias = group().alias();
    resource.models.insert(
        alias.clone(),
        MenuModel {
            alias,
            label: "Synthetic group".into(),
            description: "VaryAI routing group",
            order: 0,
        },
    );
    let catalog = gateway::catalog(Some(&resource));
    let picked = catalog.models.first().ok_or("missing model choice")?;
    let db = Arc::new(Database::memory()?);
    let mut policy = KeyPolicy {
        name: "Synthetic Gemini policy".into(),
        models: vec!["exact-model".into()],
        all_models: false,
        token_limit: None,
        period: Period::Never,
    };
    let key = db.create_gateway_key(policy.clone())?;
    runtime.set_global(resource, 0)?;
    runtime
        .connections
        .install(&crate::services::agent_connections::Receipt {
            app: "gemini".into(),
            token: concat!("synthetic", "-local").into(),
            model: group().alias(),
            model_map: std::collections::BTreeMap::from([
                ("wire-safe".into(), group().alias()),
                ("Zhong-Wen-Lu-You-Zu".into(), group().alias()),
                ("vendor/model · 合成供应商".into(), group().alias()),
            ]),
            visible_models: None,
            files: vec![],
            suspended: false,
            applied_at_ms: None,
        })?;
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
    let root = format!(
        "http://127.0.0.1:{}/connections/gemini/v1beta/models",
        info.port
    );
    let fixture = json!({"contents":[{"role":"user","parts":[{"text":"synthetic"}]}],"vendor_extension":{"preserve":true}});
    let models: Value = client
        .get(format!(
            "http://127.0.0.1:{}/connections/gemini/v1beta/models",
            info.port
        ))
        .header("x-goog-api-key", concat!("synthetic", "-local"))
        .send()
        .await?
        .json()
        .await?;
    assert!(models["models"].is_array());
    db.bind_gateway_agent("gemini", Some(&key.key.id))?;
    let denied = client
        .post(format!("{root}/wire-safe:generateContent"))
        .header("x-goog-api-key", "synthetic-local")
        .json(&fixture)
        .send()
        .await?;
    assert_eq!(denied.status(), StatusCode::FORBIDDEN);
    let denied: Value = denied.json().await?;
    assert_eq!(denied["error"]["code"], "model_not_allowed");
    assert!(rx.try_recv().is_err());

    policy.models = vec![picked.model.clone()];
    db.update_gateway_key(&key.key.id, policy)?;
    for wire in [
        "wire-safe",
        "Zhong-Wen-Lu-You-Zu",
        "vendor/model%20%C2%B7%20%E5%90%88%E6%88%90%E4%BE%9B%E5%BA%94%E5%95%86",
    ] {
        let count = client
            .post(format!("{root}/{wire}:countTokens"))
            .header("x-goog-api-key", concat!("synthetic", "-local"))
            .json(&fixture)
            .send()
            .await?;
        assert_eq!(count.status(), StatusCode::OK);
        let count: Value = count.json().await?;
        assert!(count["totalTokens"].as_u64().is_some());
        let response = client
            .post(format!("{root}/{wire}:generateContent"))
            .header("x-goog-api-key", "synthetic-local")
            .json(&fixture)
            .send()
            .await?;
        assert_eq!(
            response.status(),
            StatusCode::OK,
            "Gemini wire alias: {wire}"
        );
        let _: Value = response.json().await?;
        let (uri, headers, body) = rx.recv().await.ok_or("missing request")?;
        assert_eq!(uri.path(), "/v1beta/models/exact-model:generateContent");
        assert_eq!(body, fixture);
        assert!(headers.get("x-goog-api-key").is_none());
        assert_ne!(
            headers.get("authorization").and_then(|h| h.to_str().ok()),
            Some("Bearer synthetic-local")
        );
    }
    let response = client
        .post(format!(
            "{root}/vendor/model%20%C2%B7%20%E5%90%88%E6%88%90%E4%BE%9B%E5%BA%94%E5%95%86:streamGenerateContent?alt=sse"
        ))
        .header("x-goog-api-key", concat!("synthetic", "-local"))
        .json(&fixture)
        .send()
        .await?;
    assert_eq!(response.status(), StatusCode::OK);
    let _ = response.bytes().await?;
    let (uri, _, _) = rx.recv().await.ok_or("missing stream request")?;
    assert_eq!(
        uri.path(),
        "/v1beta/models/exact-model:streamGenerateContent"
    );
    assert_eq!(uri.query(), Some("alt=sse"));
    for query in ["key=synthetic", "alt=sse", "unknown=true"] {
        assert_eq!(
            client
                .post(format!("{root}/wire-safe:generateContent?{query}"))
                .header("x-goog-api-key", "synthetic-local")
                .json(&fixture)
                .send()
                .await?
                .status(),
            StatusCode::BAD_REQUEST
        );
    }
    assert_eq!(
        client
            .post(format!("{root}/wire-safe:generateContent"))
            .json(&fixture)
            .send()
            .await?
            .status(),
        StatusCode::UNAUTHORIZED
    );
    server.stop().await?;
    task.abort();
    Ok(())
}

#[tokio::test]
#[serial_test::serial]
async fn readable_native_catalog_ids_and_legacy_routes_remain_compatible(
) -> Result<(), Box<dyn std::error::Error>> {
    crate::proxy::security::runtime::ensure_security_runtime_for_test();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let address = listener.local_addr()?;
    let task = tokio::spawn(async move {
        let _ = axum::serve(listener, Router::new().route("/responses", post(|Json(body): Json<Value>| async move { Json(json!({"id":"synthetic-reply","model":body["model"],"status":"completed","output":[]})) }))).await;
    });
    let runtime = Arc::new(Runtime::default());
    let label = "Synthetic readable · Supplier · VaryAI";
    let mut published = menu(&format!("http://{address}/responses"));
    published.models.insert(
        group().alias(),
        MenuModel {
            alias: group().alias(),
            label: label.into(),
            description: "Synthetic model",
            order: 0,
        },
    );
    runtime.set_global(published, 0)?;
    for app in [
        "claude",
        "pi",
        "hermes",
        "grokbuild",
        "kimi",
        "qwen",
        "zcode",
    ] {
        runtime
            .connections
            .install(&crate::services::agent_connections::Receipt {
                app: app.into(),
                token: "synthetic-readable-token".into(),
                model: group().alias(),
                model_map: std::collections::BTreeMap::from([(label.into(), group().alias())]),
                visible_models: None,
                files: vec![],
                suspended: false,
                applied_at_ms: None,
            })?;
    }
    let proxy = ProxyServer::new(
        ProxyConfig {
            listen_port: 0,
            ..Default::default()
        },
        Arc::new(Database::memory()?),
        None,
    )
    .with_intent_runtime(runtime);
    let info = proxy.start().await?;
    let client = reqwest::Client::builder().no_proxy().build()?;
    for app in [
        "claude",
        "pi",
        "hermes",
        "grokbuild",
        "kimi",
        "qwen",
        "zcode",
    ] {
        let url = format!("http://127.0.0.1:{}/connections/{app}/v1", info.port);
        let catalog: Value = client
            .get(format!("{url}/models"))
            .bearer_auth("synthetic-readable-token")
            .send()
            .await?
            .json()
            .await?;
        assert_eq!(catalog["data"][0]["id"], label, "{app}");
        let mut models = vec![label.to_owned(), group().alias()];
        if app == "claude" {
            models.push(format!("{label}[1m]"));
        }
        for model in models {
            let response = client
                .post(format!("{url}/responses"))
                .bearer_auth("synthetic-readable-token")
                .json(&json!({"model":model,"input":"Synthetic request"}))
                .send()
                .await?;
            assert_eq!(response.status(), StatusCode::OK, "{app}");
            assert_eq!(response.json::<Value>().await?["model"], "exact-model");
        }
    }
    proxy.stop().await?;
    task.abort();
    Ok(())
}

#[tokio::test]
#[serial_test::serial]
async fn codex_grok_chat_normalizes_tool_schema_patterns() -> Result<(), Box<dyn std::error::Error>>
{
    codex_grok_chat_fixture(false, false).await
}

#[tokio::test]
#[serial_test::serial]
async fn codex_grok_chat_preserves_rejection_status_and_checks_private_body(
) -> Result<(), Box<dyn std::error::Error>> {
    codex_grok_chat_fixture(true, false).await
}

#[tokio::test]
#[serial_test::serial]
async fn codex_converted_chat_bad_request_advances_to_next_model(
) -> Result<(), Box<dyn std::error::Error>> {
    codex_grok_chat_fixture(false, true).await
}

async fn codex_grok_chat_fixture(
    reject: bool,
    failover: bool,
) -> Result<(), Box<dyn std::error::Error>> {
    use crate::provider::{Provider, ProviderMeta};
    struct RestoreSecurity(crate::proxy::security::SecurityRuntimeConfig);
    impl Drop for RestoreSecurity {
        fn drop(&mut self) {
            crate::proxy::security::runtime::set_security_runtime_for_test(self.0.clone());
        }
    }
    let _security = RestoreSecurity((*crate::proxy::security::get_security_runtime()).clone());
    crate::proxy::security::runtime::set_security_runtime_for_test(Default::default());
    let _ = rustls::crypto::ring::default_provider().install_default();
    let (tx, mut rx) = tokio::sync::mpsc::channel(4);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let address = listener.local_addr()?;
    let task = tokio::spawn(async move {
        axum::serve(listener, Router::new().route("/*path", post(move |uri: http::Uri, Json(body): Json<Value>| {
            let tx = tx.clone();
            async move {
                if failover && uri.path().ends_with("/responses") {
                    return (StatusCode::NOT_FOUND, Json(json!({"error":{"message":"Synthetic format unavailable"}})));
                }
                let _ = tx.send(body.clone()).await;
                if reject {
                    return (StatusCode::UNPROCESSABLE_ENTITY, Json(json!({"error":{"message":"echoed fixture key synthetic-private-upstream-echo"}})));
                }
                if failover && body["model"] == "synthetic-rejected" {
                    return (StatusCode::BAD_REQUEST, Json(json!({"error":{"message":"synthetic-private-upstream-echo"}})));
                }
                (StatusCode::OK, Json(json!({"id":"synthetic-reply","object":"chat.completion","model":"grok-4.5","choices":[{"index":0,"message":{"role":"assistant","content":"Synthetic answer"},"finish_reason":"stop"}]})))
            }
        }))).await
    });
    let runtime = Arc::new(Runtime::default());
    let mut published = menu(&format!("http://{address}/v1/chat/completions"));
    let session = Arc::make_mut(
        published
            .groups
            .values_mut()
            .next()
            .ok_or("missing session")?,
    );
    session.group.levels.clear();
    session.group.members[0].model_id = "grok-4.5".into();
    session.targets[0].model = "grok-4.5".into();
    let mut provider = Provider::with_id(
        "fixture".into(),
        "Synthetic Grok".into(),
        json!({"env":{"ANTHROPIC_BASE_URL":format!("http://{address}"),"ANTHROPIC_API_KEY":"synthetic-private-upstream-echo"}}),
        None,
    );
    provider.meta = Some(ProviderMeta {
        api_format: Some("openai_chat".into()),
        ..Default::default()
    });
    session.targets[0].upstream = Some(provider);
    if failover {
        let mut primary = session.targets[0].clone();
        primary.model = "synthetic-rejected".into();
        let mut member = session.group.members[0].clone();
        member.id = "primary".into();
        member.model_id = primary.model.clone();
        session.targets.insert(0, primary);
        session.group.members.insert(0, member);
        session.group.default_member_id = "primary".into();
        session.group.fallback_member_ids = vec!["a".into()];
    }
    runtime.set_menu(Arc::new(published))?;
    let server = ProxyServer::new(
        ProxyConfig {
            listen_port: 0,
            ..Default::default()
        },
        Arc::new(Database::memory()?),
        None,
    )
    .with_intent_runtime(runtime);
    let info = server.start().await?;
    let client = reqwest::Client::builder().no_proxy().build()?;
    for stream in [false, true] {
        let response = client.post(format!("http://127.0.0.1:{}/intent/v1/responses", info.port))
            .bearer_auth("synthetic-local-token")
            .json(&json!({"model":group().alias(),"stream":stream,"input":format!("Synthetic [a&&b] prompt, stream={stream}"),
                "tools":[{"type":"function","name":"synthetic_tool","parameters":{"type":"object","properties":{
                    "selector":{"allOf":[{"type":"string"},{"pattern":r"^[^\s[\]]+$"}],"required":null},
                    "pattern":{"type":"string","description":"Synthetic unchanged property"},
                    "record":{"anyOf":[{"$ref":"#/$defs/SyntheticRecord"},{"type":"null"}]}
                },"$defs":{"SyntheticRecord":{"type":"object","properties":{"id":{"type":"string"}},"required":["id"],"additionalProperties":false}},
                "required":["selector"],"examples":[{"pattern":"[a&&b]"}]}}]}))
            .send().await?;
        let status = response.status();
        let text = response.text().await?;
        assert_eq!(
            status,
            if reject {
                StatusCode::UNPROCESSABLE_ENTITY
            } else {
                StatusCode::OK
            },
            "synthetic response: {text}"
        );
        if failover {
            let primary = tokio::time::timeout(Duration::from_secs(2), rx.recv())
                .await?
                .ok_or("missing rejected request")?;
            assert_eq!(primary["model"], "synthetic-rejected");
            assert!(!text.contains("synthetic-private-upstream-echo"));
        }
        let sent = tokio::time::timeout(Duration::from_secs(2), rx.recv())
            .await?
            .ok_or("missing upstream request")?;
        if reject {
            assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
            assert!(text.contains("upstream_error_body_unavailable"));
            assert!(!text.contains("synthetic-private-upstream-echo"));
            assert!(!text.contains("routing_upstream_connection_failed"));
        } else {
            assert_eq!(status, StatusCode::OK);
            assert!(text.contains("Synthetic answer"));
            assert_eq!(sent["model"], "grok-4.5");
            let schema = &sent["tools"][0]["function"]["parameters"];
            assert_eq!(
                schema["properties"]["selector"]["allOf"][1]["pattern"],
                r"^[^\s\[\]]+$"
            );
            assert!(schema["properties"]["selector"].get("required").is_none());
            assert_eq!(
                schema["properties"]["record"]["anyOf"][0],
                schema["$defs"]["SyntheticRecord"]
            );
            assert_eq!(schema["examples"][0]["pattern"], "[a&&b]");
            assert_eq!(schema["properties"]["pattern"]["type"], "string");
            assert!(sent["messages"]
                .to_string()
                .contains("Synthetic [a&&b] prompt"));
        }
    }
    server.stop().await?;
    task.abort();
    Ok(())
}

#[tokio::test]
#[serial_test::serial]
async fn codex_grok_chat_optional_search_does_not_reach_retired_live_search(
) -> Result<(), Box<dyn std::error::Error>> {
    check_codex_chat_optional_search("grok-4.5", StatusCode::GONE, None).await
}

#[tokio::test]
#[serial_test::serial]
async fn codex_chat_optional_search_is_not_a_generic_provider_capability(
) -> Result<(), Box<dyn std::error::Error>> {
    check_codex_chat_optional_search("gpt-6.1-sol", StatusCode::BAD_REQUEST, None).await
}

#[tokio::test]
#[serial_test::serial]
async fn codex_chat_unsupported_ultrafast_uses_the_supported_priority_tier(
) -> Result<(), Box<dyn std::error::Error>> {
    check_codex_chat_optional_search("gpt-6.1-sol", StatusCode::BAD_REQUEST, Some("ultrafast"))
        .await
}

async fn check_codex_chat_optional_search(
    model: &str,
    rejected: StatusCode,
    tier: Option<&str>,
) -> Result<(), Box<dyn std::error::Error>> {
    use crate::provider::{Provider, ProviderMeta};
    struct RestoreSecurity(crate::proxy::security::SecurityRuntimeConfig);
    impl Drop for RestoreSecurity {
        fn drop(&mut self) {
            crate::proxy::security::runtime::set_security_runtime_for_test(self.0.clone());
        }
    }
    let _security = RestoreSecurity((*crate::proxy::security::get_security_runtime()).clone());
    crate::proxy::security::runtime::set_security_runtime_for_test(Default::default());
    let _ = rustls::crypto::ring::default_provider().install_default();
    let (tx, mut rx) = tokio::sync::mpsc::channel(4);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let address = listener.local_addr()?;
    let upstream_model = model.to_owned();
    let task = tokio::spawn(async move {
        axum::serve(listener, Router::new().route("/v1/chat/completions", post(move |Json(body): Json<Value>| {
            let tx = tx.clone();
            let upstream_model = upstream_model.clone();
            async move {
                let _ = tx.send(body.clone()).await;
                if body.get("web_search_options").is_some() {
                    return (rejected, Json(json!({"error":{"message":"Synthetic unsupported Chat search option"}}))).into_response();
                }
                if body["tools"].as_array().is_some_and(|tools| tools.iter().any(|tool| tool["function"].get("strict").is_some())) {
                    return (StatusCode::BAD_REQUEST, Json(json!({"error":{"message":"Synthetic unsupported Chat strict flag"}}))).into_response();
                }
                if body["service_tier"] == "ultrafast" {
                    return (StatusCode::BAD_REQUEST, Json(json!({"error":{"message":"Synthetic unsupported service_tier"}}))).into_response();
                }
                if body["stream"] == true {
                    let events = [
                        json!({"id":"synthetic-chat-reply","model":upstream_model,"choices":[{"index":0,"delta":{"role":"assistant","content":"Synthetic answer"},"finish_reason":null}]}),
                        json!({"id":"synthetic-chat-reply","model":upstream_model,"choices":[{"index":0,"delta":{},"finish_reason":"stop"}]}),
                    ];
                    let sse = events.iter().map(|event| format!("data: {event}\n\n")).collect::<String>() + "data: [DONE]\n\n";
                    return ([("content-type", "text/event-stream")], sse).into_response();
                }
                Json(json!({"id":"synthetic-chat-reply","object":"chat.completion","model":upstream_model,"choices":[{"index":0,"message":{"role":"assistant","content":"Synthetic answer"},"finish_reason":"stop"}]})).into_response()
            }
        }))).await
    });
    let runtime = Arc::new(Runtime::default());
    let mut published = menu(&format!("http://{address}/v1/chat/completions"));
    let session = Arc::make_mut(
        published
            .groups
            .values_mut()
            .next()
            .ok_or("missing session")?,
    );
    session.group.levels.clear();
    session.group.members[0].model_id = model.into();
    session.targets[0].model = model.into();
    let mut provider = Provider::with_id(
        "fixture".into(),
        "Synthetic Chat".into(),
        json!({"env":{"ANTHROPIC_BASE_URL":format!("http://{address}/v1"),"ANTHROPIC_API_KEY":"synthetic-upstream"}}),
        None,
    );
    provider.meta = Some(ProviderMeta {
        api_format: Some("openai_chat".into()),
        ..Default::default()
    });
    session.targets[0].upstream = Some(provider);
    runtime.set_menu(Arc::new(published))?;
    let server = ProxyServer::new(
        ProxyConfig {
            listen_port: 0,
            ..Default::default()
        },
        Arc::new(Database::memory()?),
        None,
    )
    .with_intent_runtime(runtime);
    let info = server.start().await?;
    let client = reqwest::Client::builder().no_proxy().build()?;
    for stream in [false, true] {
        let mut request = json!({"model":group().alias(),"stream":stream,"store":false,
            "input":[{"role":"developer","content":"Synthetic developer instruction"},{"role":"user","content":"Synthetic prompt"}],
            "tools":[{"type":"web_search"},{"type":"namespace","name":"synthetic_namespace","tools":[{"type":"function","name":"lookup","parameters":{"type":"object","properties":{"text":{"type":"string"}},"required":["text"]},"strict":true}]}],
            "tool_choice":"auto","parallel_tool_calls":true,"reasoning":{"effort":"high"}});
        if let Some(tier) = tier {
            request["service_tier"] = json!(tier);
        }
        let response = client
            .post(format!(
                "http://127.0.0.1:{}/intent/v1/responses",
                info.port
            ))
            .bearer_auth("synthetic-local-token")
            .json(&request)
            .send()
            .await?;
        assert_eq!(response.status(), StatusCode::OK);
        let text = response.text().await?;
        assert!(text.contains("Synthetic answer"));
        if stream {
            assert!(text.contains("event: response.completed"));
            assert!(!text.contains("event: response.failed"));
            let events: Vec<Value> = text
                .lines()
                .filter_map(|line| line.strip_prefix("data: "))
                .filter_map(|data| serde_json::from_str(data).ok())
                .collect();
            assert!(!events.is_empty());
            for (index, event) in events.iter().enumerate() {
                assert_eq!(event["sequence_number"], index as u64);
            }
        }
        let sent = tokio::time::timeout(Duration::from_secs(2), rx.recv())
            .await?
            .ok_or("missing request")?;
        assert!(sent.get("web_search_options").is_none());
        assert_eq!(sent["model"], model);
        assert_eq!(sent["stream"], stream);
        if tier.is_some() {
            assert_eq!(sent["service_tier"], "priority");
        }
        assert_eq!(sent["tools"].as_array().map(Vec::len), Some(1));
        assert_eq!(
            sent["tools"][0]["function"]["name"],
            "synthetic_namespace__lookup"
        );
        assert_eq!(
            sent["tools"][0]["function"]["parameters"]["required"],
            json!(["text"])
        );
        assert!(sent["tools"][0]["function"].get("strict").is_none());
        assert_eq!(
            sent["messages"][0]["content"],
            "Synthetic developer instruction"
        );
        assert_eq!(sent["messages"][1]["content"], "Synthetic prompt");
        assert_eq!(sent["reasoning_effort"], "high");
        assert_eq!(sent["tool_choice"], "auto");
        assert_eq!(sent["parallel_tool_calls"], true);
    }
    assert!(rx.try_recv().is_err());
    server.stop().await?;
    task.abort();
    Ok(())
}

#[tokio::test]
#[serial_test::serial]
async fn shared_chat_keeps_supported_shell_semantics_and_request_sessions(
) -> Result<(), Box<dyn std::error::Error>> {
    use crate::proxy::tool_observation::channel::test_channel;
    use crate::services::tool_risk::{
        response_parser::ResponseProcessor,
        runtime::{get_tool_risk_runtime, publish_tool_risk_runtime, ToolRiskRuntime},
        worker::project_event,
    };
    struct RestoreRuntimes {
        tool: ToolRiskRuntime,
        security: crate::proxy::security::SecurityRuntimeConfig,
    }
    impl Drop for RestoreRuntimes {
        fn drop(&mut self) {
            publish_tool_risk_runtime(self.tool.clone());
            crate::proxy::security::runtime::set_security_runtime_for_test(self.security.clone());
        }
    }
    let _restore = RestoreRuntimes {
        tool: (*get_tool_risk_runtime()).clone(),
        security: (*crate::proxy::security::get_security_runtime()).clone(),
    };
    crate::proxy::security::runtime::set_security_runtime_for_test(Default::default());
    publish_tool_risk_runtime(ToolRiskRuntime::build(true, 7, Vec::new(), &HashMap::new()));
    let (_, mut receiver) = test_channel().await;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let address = listener.local_addr()?;
    let upstream = tokio::spawn(async move {
        axum::serve(listener, Router::new().route("/v1/chat/completions", post(|headers: http::HeaderMap, Json(body): Json<Value>| async move {
            assert!(!headers.contains_key("x-vary-pi-session-id"));
            assert!(!headers.contains_key("x-deepseek-harness-session-id"));
            assert!(!headers.contains_key("x-opencode-session-id"));
            assert!(!headers.contains_key("x-vary-hermes-session-id"));
            let name = body["tools"][0]["function"]["name"].as_str().unwrap_or_default();
            let field = if name == "exec_command" { "cmd" } else { "command" };
            let arguments = json!({field:body["messages"][0]["content"]}).to_string();
            Json(json!({"id":"synthetic-response","object":"chat.completion","model":"exact-model","choices":[{"index":0,"message":{"role":"assistant","tool_calls":[{"id":"synthetic-call","type":"function","function":{"name":name,"arguments":arguments}}]},"finish_reason":"tool_calls"}]}))
        }))).await
    });
    let runtime = Arc::new(Runtime::default());
    let mut published = menu(&format!("http://{address}/v1/chat/completions"));
    let session = Arc::make_mut(
        published
            .groups
            .values_mut()
            .next()
            .ok_or("missing fixture")?,
    );
    session.group.levels.clear();
    let mut provider = crate::provider::Provider::with_id(
        "fixture".into(),
        "Synthetic".into(),
        json!({"env":{"ANTHROPIC_BASE_URL":format!("http://{address}/v1"),"ANTHROPIC_API_KEY":"synthetic-key"}}),
        None,
    );
    provider.meta = Some(crate::provider::ProviderMeta {
        api_format: Some("openai_chat".into()),
        ..Default::default()
    });
    session.targets[0].upstream = Some(provider);
    runtime.set_menu(Arc::new(published.clone()))?;
    runtime.set_global(published, 0)?;
    for app in [
        "pi",
        "workbuddy",
        "workbuddy-ai",
        "qoder",
        "kimi",
        "qwen",
        "zcode",
        "deepseek-harness",
        "t3code",
        "opencode",
        "openclaw",
        "hermes",
        "grokbuild",
    ] {
        runtime
            .connections
            .install(&crate::services::agent_connections::Receipt {
                app: app.into(),
                token: format!("synthetic-{app}"),
                model: group().alias(),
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
        Arc::new(Database::memory()?),
        None,
    )
    .with_intent_runtime(runtime);
    let info = server.start().await?;
    let client = reqwest::Client::builder().no_proxy().build()?;
    for (app, name, field, expected_session) in [
        ("pi", "bash", "command", "synthetic-client-session"),
        ("kimi", "Shell", "command", "kimi_synthetic-client-session"),
        (
            "qwen",
            "run_shell_command",
            "command",
            "qwen_synthetic-client-session",
        ),
        ("qoder", "Bash", "command", "qoder_synthetic-client-session"),
        ("zcode", "Bash", "command", "zcode_synthetic-client-session"),
        (
            "deepseek-harness",
            "bash",
            "command",
            "deepseek-harness_synthetic-client-session",
        ),
        (
            "t3code",
            "exec_command",
            "cmd",
            "t3code_synthetic-client-session",
        ),
        (
            "t3code",
            "shell_command",
            "command",
            "t3code_synthetic-client-session",
        ),
        (
            "opencode",
            "shell",
            "command",
            "opencode_synthetic-client-session",
        ),
        (
            "opencode",
            "bash",
            "command",
            "opencode_synthetic-client-session",
        ),
        ("openclaw", "exec", "command", "synthetic-client-session"),
        (
            "hermes",
            "terminal",
            "command",
            "hermes_synthetic-client-session",
        ),
        (
            "grokbuild",
            "run_terminal_command",
            "command",
            "grokbuild_synthetic-client-session",
        ),
        (
            "grokbuild",
            "run_terminal_cmd",
            "command",
            "grokbuild_synthetic-client-session",
        ),
        (
            "grokbuild",
            "Shell",
            "command",
            "grokbuild_synthetic-client-session",
        ),
        (
            "workbuddy",
            "Bash",
            "command",
            "workbuddy_synthetic-client-session",
        ),
        (
            "workbuddy-ai",
            "Bash",
            "command",
            "workbuddy-ai_synthetic-client-session",
        ),
        (
            "codex",
            "exec_command",
            "cmd",
            "codex_synthetic-client-session",
        ),
        (
            "codex",
            "shell_command",
            "command",
            "codex_synthetic-client-session",
        ),
    ] {
        for (command, verdict, client_session) in [
            (
                "chmod u+s /synthetic/fixture",
                "risky",
                Some("synthetic-client-session"),
            ),
            (
                "chmod 4755 /synthetic/fixture",
                "risky",
                Some("synthetic-client-session"),
            ),
            (
                "chmod 777 /synthetic/fixture",
                "uncertain",
                Some("synthetic-client-session"),
            ),
            ("chmod 4755 /synthetic/fixture", "risky", None),
        ] {
            let parameters =
                json!({"type":"object","properties":{field:{"type":"string"}},"required":[field]});
            let (endpoint, token, mut request) = if !matches!(app, "codex" | "t3code" | "grokbuild")
            {
                (
                    format!("/connections/{app}/v1/chat/completions"),
                    format!("synthetic-{app}"),
                    json!({
                        "model":group().alias(),"metadata":{"session_id":client_session},"messages":[{"role":"user","content":command}],
                        "tools":[{"type":"function","function":{"name":name,"parameters":parameters}}]
                    }),
                )
            } else {
                (
                    if app == "codex" {
                        "/intent/v1/responses".into()
                    } else {
                        format!("/connections/{app}/v1/responses")
                    },
                    if app == "codex" {
                        "synthetic-local-token".into()
                    } else {
                        format!("synthetic-{app}")
                    },
                    json!({
                        "model":group().alias(),"metadata":{"session_id":client_session},"input":[{"role":"user","content":command}],
                        "tools":[{"type":"function","name":name,"parameters":parameters}]
                    }),
                )
            };
            if client_session.is_none() {
                request
                    .as_object_mut()
                    .ok_or("invalid synthetic request")?
                    .remove("metadata");
            }
            let mut call = client
                .post(format!("http://127.0.0.1:{}{endpoint}", info.port))
                .bearer_auth(token);
            if matches!(
                app,
                "pi" | "deepseek-harness" | "t3code" | "opencode" | "hermes"
            ) {
                request
                    .as_object_mut()
                    .ok_or("invalid synthetic request")?
                    .remove("metadata");
                if let Some(id) = client_session {
                    call = call.header(
                        match app {
                            "pi" => "x-vary-pi-session-id",
                            "t3code" => "thread-id",
                            "opencode" => "x-opencode-session-id",
                            "hermes" => "x-vary-hermes-session-id",
                            _ => "x-deepseek-harness-session-id",
                        },
                        id,
                    );
                }
            }
            let response = call.json(&request).send().await?;
            let status = response.status();
            let body = response.bytes().await?;
            assert_eq!(
                status,
                StatusCode::OK,
                "{app}: missing successful synthetic reply"
            );
            let reply: Value = serde_json::from_slice(&body)?;
            assert!(if !matches!(app, "codex" | "t3code" | "grokbuild") {
                reply["choices"][0]["message"]["tool_calls"].is_array()
            } else {
                reply["output"].is_array()
            });
            let piece = tokio::time::timeout(Duration::from_secs(3), receiver.recv())
                .await?
                .ok_or("missing synthetic observation")?;
            let mut processor = ResponseProcessor::default();
            let mut observations = processor.ingest(&piece);
            while let Ok(Some(piece)) =
                tokio::time::timeout(Duration::from_millis(50), receiver.recv()).await
            {
                observations.extend(processor.ingest(&piece));
            }
            let event = observations
                .iter()
                .filter_map(project_event)
                .find(|event| event.verdict.as_deref() == Some(verdict))
                .ok_or("Missing applicable shell risk event")?;
            assert_eq!(event.client_category.as_deref(), Some(app));
            assert_eq!(event.verdict.as_deref(), Some(verdict), "{app}: {name}");
            assert_eq!(
                event.session_id.as_deref(),
                client_session.map(|_| expected_session)
            );
        }
    }
    server.stop().await?;
    upstream.abort();
    Ok(())
}

#[tokio::test]
#[serial_test::serial]
async fn gateway_key_expiry_group_permits_overlapping_smart_group_across_all_ingresses(
) -> Result<(), Box<dyn std::error::Error>> {
    let _security = RoutingOnlySecurity::install();
    use crate::services::{
        agent_connections::Receipt,
        intent_routing::{Member, QuotaOrder, RoutingTemplate, Rule, Target as ClassifierTarget},
    };
    use std::sync::atomic::{AtomicUsize, Ordering};

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let address = listener.local_addr()?;
    let m1_calls = Arc::new(AtomicUsize::new(0));
    let m2_calls = Arc::new(AtomicUsize::new(0));
    let forbidden_calls = Arc::new(AtomicUsize::new(0));
    let m1 = m1_calls.clone();
    let m2 = m2_calls.clone();
    let forbidden = forbidden_calls.clone();
    let upstream = tokio::spawn(async move {
        let app = Router::new().route(
            "/*path",
            post(move |uri: http::Uri| {
                let m1 = m1.clone();
                let m2 = m2.clone();
                let forbidden = forbidden.clone();
                async move {
                    if uri.path().starts_with("/m1") {
                        m1.fetch_add(1, Ordering::SeqCst);
                    } else if uri.path().starts_with("/m2") {
                        m2.fetch_add(1, Ordering::SeqCst);
                    } else {
                        forbidden.fetch_add(1, Ordering::SeqCst);
                    }
                    if uri.path().ends_with("/messages") {
                        Json(json!({
                            "id": "synthetic-msg",
                            "type": "message",
                            "role": "assistant",
                            "model": "m1",
                            "content": [{"type": "text", "text": "synthetic ok"}],
                            "stop_reason": "end_turn",
                            "usage": {"input_tokens": 2, "output_tokens": 2}
                        }))
                    } else {
                        Json(json!({
                            "id": "synthetic-resp",
                            "object": "response",
                            "status": "completed",
                            "model": "m1",
                            "output": [{"type": "message", "role": "assistant", "content": [{"type": "output_text", "text": "synthetic ok"}]}],
                            "usage": {"input_tokens": 2, "output_tokens": 2, "total_tokens": 4}
                        }))
                    }
                }
            }),
        );
        axum::serve(listener, app).await
    });

    let make_target = |provider_id: &str, model: &str, path: &str, format: &str| -> Target {
        let mut upstream = crate::provider::Provider::with_id(
            provider_id.into(),
            provider_id.into(),
            json!({"base_url": format!("http://{address}{path}"), "auth": {"OPENAI_API_KEY": "synthetic"}}),
            None,
        );
        upstream.meta = Some(crate::provider::ProviderMeta {
            api_format: Some(format.into()),
            ..Default::default()
        });
        Target {
            fixed_effort: None,
            provider_id: provider_id.into(),
            model: model.into(),
            upstream: Some(upstream),
            effort: Default::default(),
            url: format!("http://{address}{path}").parse().unwrap(),
            headers: http::HeaderMap::from_iter([(
                header::AUTHORIZATION,
                http::HeaderValue::from_static("Bearer synthetic"),
            )]),
            official: false,
            credentials: None,
            scheduling: Arc::default(),
        }
    };

    let mut expiry = group();
    expiry.id = "expiry-template-group".into();
    expiry.name = "Expiring allowance".into();
    expiry.template = Some(RoutingTemplate::Expiry);
    expiry.quota_order = Some(QuotaOrder::EarliestExpiry);
    expiry.members = vec![
        Member {
            id: "m1".into(),
            provider_id: "p1".into(),
            model_id: "model-shared".into(),
            retired_weight: None,
            free: None,
            effort: None,
        },
        Member {
            id: "m2".into(),
            provider_id: "p2".into(),
            model_id: "model-two".into(),
            retired_weight: None,
            free: None,
            effort: None,
        },
    ];
    expiry.default_member_id = "m1".into();
    expiry.fallback_member_ids = vec!["m2".into()];

    let mut smart_overlap = group();
    smart_overlap.id = "smart-overlap-group".into();
    smart_overlap.name = "Hard & Easy overlap".into();
    smart_overlap.template = Some(RoutingTemplate::Smart);
    smart_overlap.intent_recognition_enabled = true;
    smart_overlap.classifier_target = Some(ClassifierTarget {
        provider_id: "p3".into(),
        model_id: "model-hard".into(),
    });
    smart_overlap.members = vec![
        Member {
            id: "hard".into(),
            provider_id: "p3".into(),
            model_id: "model-hard".into(),
            retired_weight: None,
            free: None,
            effort: None,
        },
        Member {
            id: "easy".into(),
            provider_id: "p1".into(),
            model_id: "model-shared".into(),
            retired_weight: None,
            free: None,
            effort: None,
        },
    ];
    smart_overlap.default_member_id = "hard".into();
    smart_overlap.fallback_member_ids = vec!["easy".into()];
    smart_overlap.rules = vec![Rule {
        id: "hard-rule".into(),
        name: "Hard".into(),
        description: "Hard task".into(),
        target_member_id: "hard".into(),
        fallback_member_ids: vec![],
        use_effort: String::new(),
        conditions: None,
        pause: false,
        enabled: true,
    }];

    let mut smart_disjoint = smart_overlap.clone();
    smart_disjoint.id = "smart-disjoint-group".into();
    smart_disjoint.name = "Hard & Easy disjoint".into();
    smart_disjoint.members[1] = Member {
        id: "other".into(),
        provider_id: "p4".into(),
        model_id: "model-other".into(),
        retired_weight: None,
        free: None,
        effort: None,
    };

    let client_http = reqwest::Client::builder().no_proxy().build()?;
    let expiry_alias = expiry.alias();
    let overlap_alias = smart_overlap.alias();
    let disjoint_alias = smart_disjoint.alias();
    let classifier_provider = crate::provider::Provider::with_id(
        "p3".into(),
        "Classifier".into(),
        json!({"base_url": format!("http://{address}/classifier"), "auth": {"OPENAI_API_KEY": "synthetic"}, "apiFormat": "openai_responses"}),
        None,
    );
    let overlap_session = Session {
        group: smart_overlap,
        targets: vec![
            make_target("p3", "model-hard", "/m3/responses", "openai_responses"),
            make_target("p1", "model-shared", "/m1/responses", "openai_responses"),
        ],
        classifier: Some(classifier_provider.clone()),
        client: client_http.clone(),
        created: Instant::now(),
        bindings: Arc::default(),
    };
    let expiry_session = Session {
        group: expiry,
        targets: vec![
            make_target("p1", "model-shared", "/m1/responses", "openai_responses"),
            make_target("p2", "model-two", "/m2/responses", "openai_responses"),
        ],
        classifier: None,
        client: client_http.clone(),
        created: Instant::now(),
        bindings: Arc::default(),
    };
    let disjoint_session = Session {
        group: smart_disjoint,
        targets: vec![
            make_target("p3", "model-hard", "/m3/responses", "openai_responses"),
            make_target("p4", "model-other", "/m4/responses", "openai_responses"),
        ],
        classifier: Some(classifier_provider),
        client: client_http.clone(),
        created: Instant::now(),
        bindings: Arc::default(),
    };
    let resource = Menu {
        token: "synthetic-menu-token".into(),
        models: Default::default(),
        default_model: None,
        omitted_entries: 0,
        context_settings: Default::default(),
        groups: HashMap::from([
            (expiry_alias.clone(), Arc::new(expiry_session)),
            (overlap_alias.clone(), Arc::new(overlap_session.clone())),
            (disjoint_alias.clone(), Arc::new(disjoint_session)),
        ]),
    };

    let db = Arc::new(Database::memory()?);
    let key = db.create_gateway_key(KeyPolicy {
        name: "Expiry only".into(),
        models: vec![expiry_alias.clone()],
        all_models: false,
        token_limit: None,
        period: Period::Never,
    })?;
    db.bind_gateway_agent("claude", Some(&key.key.id))?;
    db.bind_gateway_agent("codex", Some(&key.key.id))?;

    let runtime = Arc::new(Runtime::default());
    runtime.connections.install(&Receipt {
        app: "claude".into(),
        token: "synthetic-claude-token".into(),
        model: overlap_alias.clone(),
        model_map: Default::default(),
        visible_models: None,
        files: vec![],
        suspended: false,
        applied_at_ms: None,
    })?;
    let temp_token = runtime.install(overlap_session, None)?;
    let native_home = tempfile::tempdir()?;
    runtime
        .native
        .prepare_checkpoints(&native_home.path().join("checkpoint.key"))?;
    let codex_menu = Arc::new(resource.clone());
    runtime.set_menu(codex_menu.clone())?;
    runtime.native.publish_menu(
        codex_menu,
        json!({"models": []}),
        [
            ("wire-overlap".to_owned(), overlap_alias.clone()),
            ("wire-disjoint".to_owned(), disjoint_alias.clone()),
        ]
        .into_iter()
        .collect(),
    )?;
    runtime.set_global(resource, db.routing_generation())?;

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
    let base = format!("http://127.0.0.1:{}", info.port);

    let claude_ok = client_http
        .post(format!("{base}/connections/claude/v1/messages"))
        .bearer_auth("synthetic-claude-token")
        .json(&json!({"model": &overlap_alias, "max_tokens": 16, "messages": [{"role": "user", "content": "hard question"}]}))
        .send()
        .await?;
    let status = claude_ok.status();
    if status != StatusCode::OK {
        assert_eq!(
            status,
            StatusCode::OK,
            "{}",
            claude_ok.json::<Value>().await?["error"]["code"]
        );
    }

    for (path, token, model) in [
        (
            "/intent/v1/responses",
            "synthetic-menu-token",
            overlap_alias.as_str(),
        ),
        (
            "/intent/v1/responses",
            temp_token.as_str(),
            overlap_alias.as_str(),
        ),
        (
            "/backend-api/codex/responses",
            "synthetic-codex",
            "wire-overlap",
        ),
    ] {
        let ok = client_http
            .post(format!("{base}{path}"))
            .bearer_auth(token)
            .json(&json!({"model": model, "input": "hard question"}))
            .send()
            .await?;
        assert_eq!(ok.status(), StatusCode::OK, "{path}");
    }

    let gateway_ok = client_http
        .post(format!("{base}/gateway/v1/responses"))
        .bearer_auth(&key.secret)
        .json(&json!({"model": &overlap_alias, "input": "hard question"}))
        .send()
        .await?;
    assert_eq!(gateway_ok.status(), StatusCode::OK);
    assert_eq!(m1_calls.load(Ordering::SeqCst), 5);
    assert_eq!(m2_calls.load(Ordering::SeqCst), 0);
    assert_eq!(forbidden_calls.load(Ordering::SeqCst), 0);

    for (path, token, model) in [
        (
            "/connections/claude/v1/messages",
            "synthetic-claude-token",
            disjoint_alias.as_str(),
        ),
        (
            "/intent/v1/responses",
            "synthetic-menu-token",
            disjoint_alias.as_str(),
        ),
        (
            "/backend-api/codex/responses",
            "synthetic-codex",
            "wire-disjoint",
        ),
        (
            "/gateway/v1/responses",
            key.secret.as_str(),
            disjoint_alias.as_str(),
        ),
    ] {
        let body = if path.ends_with("/messages") {
            json!({"model": model, "max_tokens": 16, "messages": [{"role": "user", "content": "hard question"}]})
        } else {
            json!({"model": model, "input": "hard question"})
        };
        let denied = client_http
            .post(format!("{base}{path}"))
            .bearer_auth(token)
            .json(&body)
            .send()
            .await?;
        assert_eq!(denied.status(), StatusCode::FORBIDDEN, "{path}");
        assert_eq!(
            denied.json::<Value>().await?["error"]["code"],
            "model_not_allowed",
            "{path}"
        );
    }
    assert_eq!(forbidden_calls.load(Ordering::SeqCst), 0);

    server.stop().await?;
    upstream.abort();
    Ok(())
}

#[tokio::test]
#[serial_test::serial]
async fn gateway_key_side_requests_authorize_active_session_group(
) -> Result<(), Box<dyn std::error::Error>> {
    use crate::provider::{Provider, ProviderMeta};
    use crate::services::{agent_connections::Receipt, intent_routing::menu::direct_id};
    use std::sync::atomic::{AtomicUsize, Ordering};

    let _security = RoutingOnlySecurity::install();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let address = listener.local_addr()?;
    let permitted_calls = Arc::new(AtomicUsize::new(0));
    let denied_calls = Arc::new(AtomicUsize::new(0));
    let permitted = permitted_calls.clone();
    let denied = denied_calls.clone();
    let upstream = tokio::spawn(async move {
        let app = Router::new().route(
            "/*path",
            post(move |uri: http::Uri| {
                let permitted = permitted.clone();
                let denied = denied.clone();
                async move {
                    if uri.path().starts_with("/permitted/") {
                        permitted.fetch_add(1, Ordering::SeqCst);
                    } else {
                        denied.fetch_add(1, Ordering::SeqCst);
                    }
                    Json(json!({
                        "id": "synthetic-resp",
                        "object": "response",
                        "status": "completed",
                        "model": "exact-model",
                        "output": [{"type": "message", "role": "assistant", "content": [{"type": "output_text", "text": "ok"}]}],
                        "usage": {"input_tokens": 1, "output_tokens": 1, "total_tokens": 2}
                    }))
                }
            }),
        );
        axum::serve(listener, app).await
    });

    let mut resource = menu(&format!("http://{address}/permitted/responses"));
    let alias = group().alias();
    let mut provider = Provider::with_id(
        "fixture".into(),
        "Synthetic responses".into(),
        json!({"env":{"ANTHROPIC_BASE_URL":format!("http://{address}/permitted"),"ANTHROPIC_API_KEY":"synthetic-source"}}),
        None,
    );
    provider.meta = Some(ProviderMeta {
        api_format: Some("openai_responses".into()),
        ..Default::default()
    });
    let permitted_route = Arc::make_mut(resource.groups.get_mut(&alias).ok_or("missing group")?);
    permitted_route.targets[0].upstream = Some(provider);
    let permitted_direct = format!("vary-provider/{}", direct_id("fixture", "exact-model"));
    let mut outside = group();
    outside.id = "outside-side-group".into();
    let outside_alias = outside.alias();
    let mut outside_session = resource
        .groups
        .get(&alias)
        .ok_or("missing group")?
        .as_ref()
        .clone();
    outside_session.group = outside;
    outside_session.group.members[0].provider_id = "outside".into();
    outside_session.targets[0].provider_id = "outside".into();
    outside_session.targets[0].url = format!("http://{address}/outside/responses").parse()?;
    resource
        .groups
        .insert(outside_alias.clone(), Arc::new(outside_session));

    let db = Arc::new(Database::memory()?);
    let mut policy = KeyPolicy {
        name: "Side request policy".into(),
        models: vec![permitted_direct],
        all_models: false,
        token_limit: None,
        period: Period::Never,
    };
    let key = db.create_gateway_key(policy.clone())?;
    db.bind_gateway_agent("claude", Some(&key.key.id))?;
    db.bind_gateway_agent("codex", Some(&key.key.id))?;

    let runtime = Arc::new(Runtime::default());
    runtime.connections.install(&Receipt {
        app: "claude".into(),
        token: "synthetic-claude".into(),
        model: alias.clone(),
        model_map: Default::default(),
        visible_models: None,
        files: vec![],
        suspended: false,
        applied_at_ms: None,
    })?;
    let codex_menu = Arc::new(resource.clone());
    runtime.set_menu(codex_menu.clone())?;
    runtime.native.publish_menu(
        codex_menu,
        json!({"models": []}),
        [("wire-outside".to_owned(), outside_alias.clone())]
            .into_iter()
            .collect(),
    )?;
    runtime.set_global(resource, db.routing_generation())?;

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

    let claude_main = client
            .post(format!("{base}/connections/claude/v1/messages"))
            .bearer_auth("synthetic-claude")
            .header("x-session-id", "conv-claude")
            .json(&json!({"model": &alias, "max_tokens": 16, "metadata": {"session_id": "conv-claude"}, "messages": [{"role": "user", "content": "main"}]}))
            .send()
            .await?;
    let status = claude_main.status();
    if status != StatusCode::OK {
        assert_eq!(
            status,
            StatusCode::OK,
            "{}",
            claude_main.json::<Value>().await?["error"]["code"]
        );
    }
    let claude_side = client
        .post(format!("{base}/connections/claude/v1/messages"))
        .bearer_auth("synthetic-claude")
        .header("x-session-id", "conv-claude")
        .header("x-openai-subagent", "title_generation")
        .json(&json!({"model": &outside_alias, "max_tokens": 16, "metadata": {"session_id": "conv-claude"}, "messages": [{"role": "user", "content": "title"}]}))
        .send()
        .await?;
    assert_eq!(claude_side.status(), StatusCode::OK);

    assert_eq!(
        client
            .post(format!("{base}/intent/v1/responses"))
            .bearer_auth("synthetic-local-token")
            .header("x-session-id", "conv-codex")
            .json(&json!({"model": &alias, "prompt_cache_key": "conv-codex", "input": "main"}))
            .send()
            .await?
            .status(),
        StatusCode::OK
    );
    let codex_side = client
        .post(format!("{base}/intent/v1/responses"))
        .bearer_auth("synthetic-local-token")
        .header("x-session-id", "conv-codex")
        .header("x-openai-subagent", "title_generation")
        .json(&json!({"model": "wire-outside", "prompt_cache_key": "conv-codex", "input": "title"}))
        .send()
        .await?;
    assert_eq!(codex_side.status(), StatusCode::OK);
    policy.models = vec![outside_alias.clone()];
    db.update_gateway_key(&key.key.id, policy)?;
    let denied_side = client
        .post(format!("{base}/intent/v1/responses"))
        .bearer_auth("synthetic-local-token")
        .header("x-session-id", "conv-codex")
        .header("x-openai-subagent", "title_generation")
        .json(&json!({"model": &outside_alias, "input": "title"}))
        .send()
        .await?;
    assert_eq!(denied_side.status(), StatusCode::FORBIDDEN);
    assert_eq!(
        denied_side.json::<Value>().await?["error"]["code"],
        "model_not_allowed"
    );
    assert_eq!(permitted_calls.load(Ordering::SeqCst), 4);
    assert_eq!(denied_calls.load(Ordering::SeqCst), 0);

    server.stop().await?;
    upstream.abort();
    Ok(())
}

#[tokio::test]
#[serial_test::serial]
async fn codex_enforce_agent_refreshes_stale_menu_before_policy_check(
) -> Result<(), Box<dyn std::error::Error>> {
    crate::proxy::security::runtime::ensure_security_runtime_for_test();
    use crate::services::intent_routing::menu::direct_id;

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let address = listener.local_addr()?;
    let upstream = tokio::spawn(async move {
        let app = Router::new().route(
            "/responses",
            post(|| async {
                Json(json!({
                    "id": "synthetic-resp",
                    "object": "response",
                    "status": "completed",
                    "model": "exact-model",
                    "output": [{"type": "message", "role": "assistant", "content": [{"type": "output_text", "text": "ok"}]}],
                    "usage": {"input_tokens": 1, "output_tokens": 1, "total_tokens": 2}
                }))
            }),
        );
        axum::serve(listener, app).await
    });

    let db = Arc::new(Database::memory()?);
    let direct_alias = format!("vary-provider/{}", direct_id("fixture", "exact-model"));
    let key = db.create_gateway_key(KeyPolicy {
        name: "Stale refresh policy".into(),
        models: vec![direct_alias],
        all_models: false,
        token_limit: None,
        period: Period::Never,
    })?;
    db.bind_gateway_agent("codex", Some(&key.key.id))?;

    let runtime = Arc::new(Runtime::default());
    let native_home = tempfile::tempdir()?;
    runtime
        .native
        .prepare_checkpoints(&native_home.path().join("checkpoint.key"))?;
    let initial = menu(&format!("http://{address}/responses"));
    let mut updated = initial.clone();
    let mut added_group = group();
    added_group.id = "newly-added-group".into();
    let added_alias = added_group.alias();
    let mut added_session = updated
        .groups
        .values()
        .next()
        .ok_or("missing session")?
        .as_ref()
        .clone();
    added_session.group = added_group;
    updated
        .groups
        .insert(added_alias.clone(), Arc::new(added_session));

    let initial_arc = Arc::new(initial);
    runtime.set_global((*initial_arc).clone(), db.routing_generation())?;
    runtime.set_menu(PublishedMenu::new(
        initial_arc.clone(),
        db.routing_generation(),
    ))?;
    runtime
        .native
        .publish_menu(initial_arc, json!({"models": []}), Default::default())?;

    db.invalidate_routing_resources();
    let gen_after = db.routing_generation();
    let rt_menu = runtime.clone();
    let updated_arc = Arc::new(updated);
    let added_alias_for_refresh = added_alias.clone();
    runtime.set_menu_refresher(Some(Arc::new(move || {
        let rt = rt_menu.clone();
        let menu_arc = updated_arc.clone();
        let added = added_alias_for_refresh.clone();
        Box::pin(async move {
            let published = PublishedMenu::new(menu_arc.clone(), gen_after);
            rt.native.refresh_published_menu(published.clone());
            rt.native.publish_menu(
                published.clone(),
                json!({"models": []}),
                [("wire-new".to_owned(), added)].into_iter().collect(),
            )?;
            rt.set_menu(published)?;
            Ok(())
        })
    })));
    let rt_global = runtime.clone();
    let updated_global = menu(&format!("http://{address}/responses"));
    let mut updated_global_full = updated_global;
    let mut added_global_group = group();
    added_global_group.id = "newly-added-group".into();
    let mut added_global_session = updated_global_full
        .groups
        .values()
        .next()
        .ok_or("missing session")?
        .as_ref()
        .clone();
    added_global_session.group = added_global_group;
    updated_global_full
        .groups
        .insert(added_alias.clone(), Arc::new(added_global_session));
    runtime.set_global_refresher(Arc::new(move || {
        let rt = rt_global.clone();
        let g = updated_global_full.clone();
        Box::pin(async move { rt.set_global(g, gen_after) })
    }));

    let server = ProxyServer::new(
        ProxyConfig {
            listen_port: 0,
            ..Default::default()
        },
        db,
        None,
    )
    .with_intent_runtime(runtime);
    let info = server.start().await?;
    let client = reqwest::Client::builder().no_proxy().build()?;
    let base = format!("http://127.0.0.1:{}", info.port);

    let intent_resp = client
        .post(format!("{base}/intent/v1/responses"))
        .bearer_auth("synthetic-local-token")
        .json(&json!({"model": "wire-new", "input": "hello"}))
        .send()
        .await?;
    assert_eq!(intent_resp.status(), StatusCode::OK);

    let native_resp = client
        .post(format!("{base}/backend-api/codex/responses"))
        .bearer_auth("synthetic-codex-token")
        .json(&json!({"model": "wire-new", "input": "hello"}))
        .send()
        .await?;
    assert_eq!(native_resp.status(), StatusCode::OK);

    server.stop().await?;
    upstream.abort();
    Ok(())
}

#[tokio::test]
#[serial_test::serial]
async fn gateway_key_portable_pinned_continuation_reroutes_while_opaque_fails_closed(
) -> Result<(), Box<dyn std::error::Error>> {
    use crate::services::{
        agent_connections::Receipt,
        intent_routing::{menu::direct_id, Member},
    };
    use std::sync::atomic::{AtomicUsize, Ordering};

    let _security = RoutingOnlySecurity::install();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let address = listener.local_addr()?;
    let m1_calls = Arc::new(AtomicUsize::new(0));
    let m2_calls = Arc::new(AtomicUsize::new(0));
    let m1 = m1_calls.clone();
    let m2 = m2_calls.clone();
    let upstream = tokio::spawn(async move {
        let app = Router::new().route(
            "/*path",
            post(move |uri: http::Uri| {
                let m1 = m1.clone();
                let m2 = m2.clone();
                async move {
                    if uri.path().starts_with("/m1") {
                        m1.fetch_add(1, Ordering::SeqCst);
                    } else {
                        m2.fetch_add(1, Ordering::SeqCst);
                    }
                    Json(json!({
                        "id": "resp-m2",
                        "object": "response",
                        "status": "completed",
                        "model": "exact-model",
                        "output": [
                            {"type": "function_call", "call_id": "call-m2", "name": "read_file", "arguments": "{}"}
                        ],
                        "usage": {"input_tokens": 1, "output_tokens": 1, "total_tokens": 2}
                    }))
                }
            }),
        );
        axum::serve(listener, app).await
    });

    let mut two_member = group();
    two_member.id = "two-member-reroute".into();
    two_member.members = vec![
        Member {
            id: "m2".into(),
            provider_id: "p2".into(),
            model_id: "model-two".into(),
            retired_weight: None,
            free: None,
            effort: None,
        },
        Member {
            id: "m1".into(),
            provider_id: "p1".into(),
            model_id: "model-one".into(),
            retired_weight: None,
            free: None,
            effort: None,
        },
    ];
    two_member.default_member_id = "m2".into();
    two_member.fallback_member_ids = vec!["m1".into()];

    let make_target = |provider_id: &str, model: &str, path: &str| -> Target {
        let mut upstream = crate::provider::Provider::with_id(
            provider_id.into(),
            provider_id.into(),
            json!({"base_url": format!("http://{address}{path}"), "auth": {"OPENAI_API_KEY": "synthetic"}}),
            None,
        );
        upstream.meta = Some(crate::provider::ProviderMeta {
            api_format: Some("openai_responses".into()),
            ..Default::default()
        });
        Target {
            fixed_effort: None,
            provider_id: provider_id.into(),
            model: model.into(),
            upstream: Some(upstream),
            effort: Default::default(),
            url: format!("http://{address}{path}").parse().unwrap(),
            headers: http::HeaderMap::from_iter([(
                header::AUTHORIZATION,
                http::HeaderValue::from_static("Bearer synthetic"),
            )]),
            official: false,
            credentials: None,
            scheduling: Arc::default(),
        }
    };

    let alias = two_member.alias();
    let session = Session {
        group: two_member,
        targets: vec![
            make_target("p2", "model-two", "/m2/responses"),
            make_target("p1", "model-one", "/m1/responses"),
        ],
        classifier: None,
        client: reqwest::Client::builder().no_proxy().build()?,
        created: Instant::now(),
        bindings: Arc::default(),
    };
    let resource = Menu {
        token: "synthetic-token".into(),
        models: Default::default(),
        default_model: None,
        omitted_entries: 0,
        context_settings: Default::default(),
        groups: HashMap::from([(alias.clone(), Arc::new(session))]),
    };

    let db = Arc::new(Database::memory()?);
    let key = db.create_gateway_key(KeyPolicy {
        name: "Reroute policy".into(),
        models: vec![alias.clone()],
        all_models: false,
        token_limit: None,
        period: Period::Never,
    })?;
    db.bind_gateway_agent("claude", Some(&key.key.id))?;
    db.bind_gateway_agent("deepseek-harness", Some(&key.key.id))?;

    let runtime = Arc::new(Runtime::default());
    for app in ["claude", "deepseek-harness"] {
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
    runtime.set_global(resource, db.routing_generation())?;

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

    // Turn 1 pins portable Claude conversation and opaque Harness tool-call conversation to M2.
    assert_eq!(
        client
            .post(format!("{base}/connections/claude/v1/messages"))
            .bearer_auth("synthetic-agent-token")
            .json(&json!({"model": &alias, "max_tokens": 16, "metadata": {"session_id": "portable-conv"}, "messages": [{"role": "user", "content": "turn 1"}]}))
            .send()
            .await?
            .status(),
        StatusCode::OK
    );
    assert_eq!(
        client
            .post(format!("{base}/connections/deepseek-harness/v1/responses"))
            .bearer_auth("synthetic-agent-token")
            .json(&json!({"model": &alias, "prompt_cache_key": "opaque-conv", "input": "turn 1"}))
            .send()
            .await?
            .status(),
        StatusCode::OK
    );
    assert_eq!(m2_calls.load(Ordering::SeqCst), 2);

    // Restrict gateway key to M1 only.
    let m1_only = format!("vary-provider/{}", direct_id("p1", "model-one"));
    db.update_gateway_key(
        &key.key.id,
        KeyPolicy {
            name: "Reroute policy".into(),
            models: vec![m1_only],
            all_models: false,
            token_limit: None,
            period: Period::Never,
        },
    )?;

    // Portable continuation reroutes cleanly to M1.
    let portable_follow_up = client
        .post(format!("{base}/connections/claude/v1/messages"))
        .bearer_auth("synthetic-agent-token")
        .json(&json!({
            "model": &alias,
            "max_tokens": 16,
            "metadata": {"session_id": "portable-conv"},
            "messages": [
                {"role": "user", "content": "turn 1"},
                {"role": "assistant", "content": "ok"},
                {"role": "user", "content": "turn 2"}
            ]
        }))
        .send()
        .await?;
    assert_eq!(portable_follow_up.status(), StatusCode::OK);
    assert_eq!(m1_calls.load(Ordering::SeqCst), 1);
    assert_eq!(m2_calls.load(Ordering::SeqCst), 2);

    // Opaque / tool-owned continuation on M2 fails closed with 403 model_not_allowed.
    let opaque_follow_up = client
        .post(format!("{base}/connections/deepseek-harness/v1/responses"))
        .bearer_auth("synthetic-agent-token")
        .json(&json!({
            "model": &alias,
            "prompt_cache_key": "opaque-conv",
            "previous_response_id": "resp-m2",
            "input": [{"type": "function_call_output", "call_id": "call-m2", "output": "ok"}]
        }))
        .send()
        .await?;
    assert_eq!(opaque_follow_up.status(), StatusCode::FORBIDDEN);
    assert_eq!(
        opaque_follow_up.json::<Value>().await?["error"]["code"],
        "model_not_allowed"
    );
    assert_eq!(m1_calls.load(Ordering::SeqCst), 1);
    assert_eq!(m2_calls.load(Ordering::SeqCst), 2);

    server.stop().await?;
    upstream.abort();
    Ok(())
}

#[tokio::test]
#[serial_test::serial]
async fn direct_multi_protocol_gemini_falls_back_on_400_and_demotes_per_model(
) -> Result<(), Box<dyn std::error::Error>> {
    use crate::services::{
        agent_connections::Receipt,
        intent_routing::menu::{direct_id, prepare},
        routing_upstreams::{resolve_provider, RoutingUpstream},
    };
    use std::sync::atomic::{AtomicUsize, Ordering};

    let _security = RoutingOnlySecurity::install();

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let address = listener.local_addr()?;
    let gemini_deepseek_hits = Arc::new(AtomicUsize::new(0));
    let chat_deepseek_hits = Arc::new(AtomicUsize::new(0));
    let gemini_native_hits = Arc::new(AtomicUsize::new(0));
    let g_ds = gemini_deepseek_hits.clone();
    let c_ds = chat_deepseek_hits.clone();
    let g_native = gemini_native_hits.clone();

    let upstream = tokio::spawn(async move {
        let app = Router::new().route(
            "/*path",
            post(move |uri: http::Uri, Json(body): Json<Value>| {
                let g_ds = g_ds.clone();
                let c_ds = c_ds.clone();
                let g_native = g_native.clone();
                async move {
                    let path = uri.path();
                    if path.contains("/v1beta/models/") {
                        if path.contains("DeepSeek") {
                            g_ds.fetch_add(1, Ordering::SeqCst);
                            return (
                                StatusCode::BAD_REQUEST,
                                Json(json!({"error":{"message":"unsupported role"}})),
                            )
                                .into_response();
                        }
                        g_native.fetch_add(1, Ordering::SeqCst);
                        let event = json!({"candidates":[{"content":{"role":"model","parts":[{"text":"NATIVE_GEMINI_OK"}]},"finishReason":"STOP"}],"usageMetadata":{"promptTokenCount":1,"candidatesTokenCount":1}});
                        return (
                            [(header::CONTENT_TYPE, "text/event-stream")],
                            format!("data: {event}\n\n"),
                        )
                            .into_response();
                    }
                    if path == "/v1/chat/completions" {
                        c_ds.fetch_add(1, Ordering::SeqCst);
                        assert_eq!(body["model"], "vendor/DeepSeek-V4-Flash");
                        let chunk = json!({"id":"chatcmpl-1","object":"chat.completion.chunk","model":"vendor/DeepSeek-V4-Flash","choices":[{"index":0,"delta":{"role":"assistant","content":"CHAT_FALLBACK_OK"},"finish_reason":null}]});
                        let end = json!({"id":"chatcmpl-1","object":"chat.completion.chunk","model":"vendor/DeepSeek-V4-Flash","choices":[{"index":0,"delta":{},"finish_reason":"stop"}]});
                        return (
                            [(header::CONTENT_TYPE, "text/event-stream")],
                            format!("data: {chunk}\n\ndata: {end}\n\ndata: [DONE]\n\n"),
                        )
                            .into_response();
                    }
                    (StatusCode::NOT_FOUND, Json(json!({"error":"unexpected"}))).into_response()
                }
            }),
        );
        axum::serve(listener, app).await
    });

    let record: RoutingUpstream = serde_json::from_value(json!({
        "schemaVersion": 1,
        "id": "multi-proto-provider",
        "name": "Multi Proto",
        "revision": 1,
        "hasApiKey": false,
        "source": {
            "kind": "api",
            "baseUrl": format!("http://{address}/v1"),
            "apiFormat": "openai_chat",
            "apiKey": "synthetic-key",
            "mode": "picked",
            "models": [{"model": "vendor/DeepSeek-V4-Flash"}, {"model": "gemini-3.6-flash"}],
            "catalog": [{"model": "vendor/DeepSeek-V4-Flash"}, {"model": "gemini-3.6-flash"}]
        },
        "transport": {
            "endpoints": {
                "openai_chat": format!("http://{address}/v1"),
                "gemini_native": format!("http://{address}/v1beta")
            },
            "fullUrl": false
        }
    }))?;
    let resolved = resolve_provider(&record)?;
    let dir = tempfile::tempdir()?;
    let manager = Arc::new(
        crate::proxy::providers::codex_oauth_auth::CodexOAuthManager::new(dir.path().to_owned()),
    );
    let menu_gen0 = prepare(manager.clone(), vec![resolved.clone()], vec![], None).await?;
    let deepseek_alias = format!(
        "vary-provider/{}",
        direct_id("multi-proto-provider", "vendor/DeepSeek-V4-Flash")
    );
    let gemini_alias = format!(
        "vary-provider/{}",
        direct_id("multi-proto-provider", "gemini-3.6-flash")
    );
    assert!(menu_gen0.groups.contains_key(&deepseek_alias));
    assert!(menu_gen0.groups.contains_key(&gemini_alias));

    let db = Arc::new(Database::memory()?);
    let runtime = Arc::new(Runtime::default());
    runtime.connections.install(&Receipt {
        app: "gemini".into(),
        token: "synthetic-gemini-token".into(),
        model: deepseek_alias.clone(),
        model_map: std::collections::BTreeMap::from([
            ("deepseek-wire".into(), deepseek_alias.clone()),
            ("gemini-wire".into(), gemini_alias.clone()),
        ]),
        visible_models: None,
        files: vec![],
        suspended: false,
        applied_at_ms: None,
    })?;
    runtime.set_global(menu_gen0, 0)?;

    let server = ProxyServer::new(
        ProxyConfig {
            listen_port: 0,
            ..Default::default()
        },
        db.clone(),
        None,
    )
    .with_intent_runtime(runtime.clone());
    let info = server.start().await?;
    let client = reqwest::Client::builder().no_proxy().build()?;
    let base = format!("http://127.0.0.1:{}", info.port);

    let gemini_body = json!({
        "contents": [
            {"role": "user", "parts": [{"text": "call tool"}]},
            {"role": "model", "parts": [{"functionCall": {"name": "lookup", "args": {"n": 1}}}]},
            {"role": "function", "parts": [{"functionResponse": {"name": "lookup", "response": {"text": "ok"}}}]}
        ]
    });

    // Request 1 for DeepSeek: hits /v1beta (400), falls back to /v1/chat/completions (200).
    let resp1 = client
        .post(format!(
            "{base}/connections/gemini/v1beta/models/deepseek-wire:streamGenerateContent?alt=sse"
        ))
        .header("x-goog-api-key", "synthetic-gemini-token")
        .json(&gemini_body)
        .send()
        .await?;
    assert_eq!(resp1.status(), StatusCode::OK);
    let text1 = resp1.text().await?;
    assert!(text1.contains("CHAT_FALLBACK_OK"), "body={text1}");
    assert_eq!(gemini_deepseek_hits.load(Ordering::SeqCst), 1);
    assert_eq!(chat_deepseek_hits.load(Ordering::SeqCst), 1);

    // Request 2 for DeepSeek: demoted gemini_native is skipped, hits /v1/chat/completions directly.
    let resp2 = client
        .post(format!(
            "{base}/connections/gemini/v1beta/models/deepseek-wire:streamGenerateContent?alt=sse"
        ))
        .header("x-goog-api-key", "synthetic-gemini-token")
        .json(&gemini_body)
        .send()
        .await?;
    assert_eq!(resp2.status(), StatusCode::OK);
    let text2 = resp2.text().await?;
    assert!(text2.contains("CHAT_FALLBACK_OK"), "body={text2}");
    assert_eq!(gemini_deepseek_hits.load(Ordering::SeqCst), 1);
    assert_eq!(chat_deepseek_hits.load(Ordering::SeqCst), 2);

    // Same provider, different model (gemini-3.6-flash): still uses native /v1beta.
    let resp3 = client
        .post(format!(
            "{base}/connections/gemini/v1beta/models/gemini-wire:streamGenerateContent?alt=sse"
        ))
        .header("x-goog-api-key", "synthetic-gemini-token")
        .json(&json!({"contents":[{"role":"user","parts":[{"text":"hi"}]}]}))
        .send()
        .await?;
    assert_eq!(resp3.status(), StatusCode::OK);
    let text3 = resp3.text().await?;
    assert!(text3.contains("NATIVE_GEMINI_OK"), "body={text3}");
    assert_eq!(gemini_native_hits.load(Ordering::SeqCst), 1);

    // Updating global catalog generation clears demotion so /v1beta is tried once again.
    let menu_gen1 = prepare(manager, vec![resolved], vec![], None).await?;
    db.invalidate_routing_resources();
    runtime.set_global(menu_gen1, db.routing_generation())?;
    let resp4 = client
        .post(format!(
            "{base}/connections/gemini/v1beta/models/deepseek-wire:streamGenerateContent?alt=sse"
        ))
        .header("x-goog-api-key", "synthetic-gemini-token")
        .json(&gemini_body)
        .send()
        .await?;
    assert_eq!(resp4.status(), StatusCode::OK);
    assert_eq!(gemini_deepseek_hits.load(Ordering::SeqCst), 2);
    assert_eq!(chat_deepseek_hits.load(Ordering::SeqCst), 3);

    server.stop().await?;
    upstream.abort();
    Ok(())
}

#[tokio::test]
#[serial_test::serial]
async fn direct_multi_protocol_falls_back_on_404_and_422_for_claude_messages(
) -> Result<(), Box<dyn std::error::Error>> {
    use crate::services::{
        agent_connections::Receipt,
        intent_routing::menu::{direct_id, prepare},
        routing_upstreams::{resolve_provider, RoutingUpstream},
    };
    use std::sync::atomic::{AtomicU16, AtomicUsize, Ordering};

    let _security = RoutingOnlySecurity::install();

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let address = listener.local_addr()?;
    let anthropic_status = Arc::new(AtomicU16::new(404));
    let anthropic_hits = Arc::new(AtomicUsize::new(0));
    let chat_hits = Arc::new(AtomicUsize::new(0));
    let a_status = anthropic_status.clone();
    let a_hits = anthropic_hits.clone();
    let c_hits = chat_hits.clone();

    let upstream = tokio::spawn(async move {
        let app = Router::new().route(
            "/*path",
            post(move |uri: http::Uri| {
                let a_status = a_status.clone();
                let a_hits = a_hits.clone();
                let c_hits = c_hits.clone();
                async move {
                    if uri.path() == "/v1/messages" {
                        a_hits.fetch_add(1, Ordering::SeqCst);
                        let code =
                            StatusCode::from_u16(a_status.load(Ordering::SeqCst)).unwrap();
                        return (
                            code,
                            Json(json!({"error":{"message":"endpoint unsupported"}})),
                        )
                            .into_response();
                    }
                    if uri.path() == "/v1/chat/completions" {
                        c_hits.fetch_add(1, Ordering::SeqCst);
                        return Json(json!({
                            "id": "chatcmpl-claude-fb",
                            "object": "chat.completion",
                            "model": "synthetic-model",
                            "choices": [{"index": 0, "message": {"role": "assistant", "content": "CLAUDE_TO_CHAT_OK"}, "finish_reason": "stop"}],
                            "usage": {"prompt_tokens": 1, "completion_tokens": 1, "total_tokens": 2}
                        }))
                        .into_response();
                    }
                    (StatusCode::NOT_FOUND, Json(json!({"error":"unexpected"}))).into_response()
                }
            }),
        );
        axum::serve(listener, app).await
    });

    let record: RoutingUpstream = serde_json::from_value(json!({
        "schemaVersion": 1,
        "id": "claude-multi",
        "name": "Claude Multi",
        "revision": 1,
        "hasApiKey": false,
        "source": {
            "kind": "api",
            "baseUrl": format!("http://{address}/v1"),
            "apiFormat": "openai_chat",
            "apiKey": "synthetic-key",
            "mode": "picked",
            "models": [{"model": "synthetic-model"}],
            "catalog": [{"model": "synthetic-model"}]
        },
        "transport": {
            "endpoints": {
                "openai_chat": format!("http://{address}/v1"),
                "anthropic": format!("http://{address}")
            },
            "fullUrl": false
        }
    }))?;
    let resolved = resolve_provider(&record)?;
    let dir = tempfile::tempdir()?;
    let manager = Arc::new(
        crate::proxy::providers::codex_oauth_auth::CodexOAuthManager::new(dir.path().to_owned()),
    );
    let alias = format!(
        "vary-provider/{}",
        direct_id("claude-multi", "synthetic-model")
    );
    let db = Arc::new(Database::memory()?);
    let runtime = Arc::new(Runtime::default());
    runtime.connections.install(&Receipt {
        app: "claude".into(),
        token: "synthetic-claude-token".into(),
        model: alias.clone(),
        model_map: Default::default(),
        visible_models: None,
        files: vec![],
        suspended: false,
        applied_at_ms: None,
    })?;
    let server = ProxyServer::new(
        ProxyConfig {
            listen_port: 0,
            ..Default::default()
        },
        db.clone(),
        None,
    )
    .with_intent_runtime(runtime.clone());
    let info = server.start().await?;
    let client = reqwest::Client::builder().no_proxy().build()?;
    let base = format!("http://127.0.0.1:{}", info.port);

    for (idx, status_code) in [404u16, 422u16].into_iter().enumerate() {
        anthropic_status.store(status_code, Ordering::SeqCst);
        let menu = prepare(manager.clone(), vec![resolved.clone()], vec![], None).await?;
        if idx > 0 {
            db.invalidate_routing_resources();
        }
        runtime.set_global(menu, db.routing_generation())?;
        let resp = client
            .post(format!("{base}/connections/claude/v1/messages"))
            .bearer_auth("synthetic-claude-token")
            .json(&json!({"model": &alias, "max_tokens": 16, "messages": [{"role": "user", "content": "hi"}]}))
            .send()
            .await?;
        assert_eq!(resp.status(), StatusCode::OK, "status_code={status_code}");
        let body = resp.text().await?;
        assert!(body.contains("CLAUDE_TO_CHAT_OK"), "body={body}");
    }
    assert_eq!(anthropic_hits.load(Ordering::SeqCst), 2);
    assert_eq!(chat_hits.load(Ordering::SeqCst), 2);

    server.stop().await?;
    upstream.abort();
    Ok(())
}

#[tokio::test]
#[serial_test::serial]
async fn dlp_multi_protocol_gemini_falls_back_when_slash_model_fails_gemini_target_validation(
) -> Result<(), Box<dyn std::error::Error>> {
    use crate::services::{
        agent_connections::Receipt,
        intent_routing::menu::{direct_id, prepare},
        routing_upstreams::{resolve_provider, RoutingUpstream},
    };
    use std::sync::atomic::{AtomicUsize, Ordering};

    struct RestoreSecurity(crate::proxy::security::SecurityRuntimeConfig);
    impl Drop for RestoreSecurity {
        fn drop(&mut self) {
            crate::proxy::security::runtime::set_security_runtime_for_test(self.0.clone());
        }
    }
    let _security = RestoreSecurity((*crate::proxy::security::get_security_runtime()).clone());
    let mut policy = crate::proxy::security::SecurityRuntimeConfig::default();
    policy.builtin_action_overrides.insert(
        "chinese_id_card".into(),
        crate::proxy::security::AuditAction::RedactRestore,
    );
    crate::proxy::security::runtime::set_security_runtime_for_test(policy);

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let address = listener.local_addr()?;
    let chat_hits = Arc::new(AtomicUsize::new(0));
    let c_hits = chat_hits.clone();
    let (tx, mut rx) = tokio::sync::mpsc::channel(4);

    let upstream = tokio::spawn(async move {
        let app = Router::new().route(
            "/v1/chat/completions",
            post(move |Json(body): Json<Value>| {
                let c_hits = c_hits.clone();
                let tx = tx.clone();
                async move {
                    c_hits.fetch_add(1, Ordering::SeqCst);
                    let content = body["messages"][0]["content"]
                        .as_str()
                        .unwrap_or_default()
                        .to_owned();
                    let _ = tx.send(content.clone()).await;
                    Json(json!({
                        "id": "chatcmpl-dlp",
                        "object": "chat.completion",
                        "model": "vendor/DeepSeek-V4-Flash",
                        "choices": [{"index": 0, "message": {"role": "assistant", "content": content}, "finish_reason": "stop"}],
                        "usage": {"prompt_tokens": 1, "completion_tokens": 1, "total_tokens": 2}
                    }))
                }
            }),
        );
        axum::serve(listener, app).await
    });

    let record: RoutingUpstream = serde_json::from_value(json!({
        "schemaVersion": 1,
        "id": "dlp-multi",
        "name": "DLP Multi",
        "revision": 1,
        "hasApiKey": false,
        "source": {
            "kind": "api",
            "baseUrl": format!("http://{address}/v1"),
            "apiFormat": "openai_chat",
            "apiKey": "synthetic-key",
            "mode": "picked",
            "models": [{"model": "vendor/DeepSeek-V4-Flash"}],
            "catalog": [{"model": "vendor/DeepSeek-V4-Flash"}]
        },
        "transport": {
            "endpoints": {
                "openai_chat": format!("http://{address}/v1"),
                "gemini_native": format!("http://{address}/v1beta")
            },
            "fullUrl": false
        }
    }))?;
    let resolved = resolve_provider(&record)?;
    let dir = tempfile::tempdir()?;
    let manager = Arc::new(
        crate::proxy::providers::codex_oauth_auth::CodexOAuthManager::new(dir.path().to_owned()),
    );
    let menu = prepare(manager, vec![resolved], vec![], None).await?;
    let alias = format!(
        "vary-provider/{}",
        direct_id("dlp-multi", "vendor/DeepSeek-V4-Flash")
    );
    let db = Arc::new(Database::memory()?);
    let runtime = Arc::new(Runtime::default());
    runtime.connections.install(&Receipt {
        app: "gemini".into(),
        token: "synthetic-gemini-dlp-token".into(),
        model: alias.clone(),
        model_map: std::collections::BTreeMap::from([("deepseek-wire".into(), alias)]),
        visible_models: None,
        files: vec![],
        suspended: false,
        applied_at_ms: None,
    })?;
    runtime.set_global(menu, 0)?;

    let server = ProxyServer::new(
        ProxyConfig {
            listen_port: 0,
            ..Default::default()
        },
        db,
        None,
    )
    .with_intent_runtime(runtime);
    let info = server.start().await?;
    let client = reqwest::Client::builder().no_proxy().build()?;
    let identity = "110101199001010015";

    let resp = client
        .post(format!(
            "http://127.0.0.1:{}/connections/gemini/v1beta/models/deepseek-wire:generateContent",
            info.port
        ))
        .header("x-goog-api-key", "synthetic-gemini-dlp-token")
        .json(&json!({"contents":[{"role":"user","parts":[{"text":format!("ID is {identity}")}]}]}))
        .send()
        .await?;
    assert_eq!(resp.status(), StatusCode::OK);
    let body = resp.text().await?;
    assert!(body.contains(identity), "expected DLP restoration: {body}");
    let seen_upstream = tokio::time::timeout(Duration::from_secs(2), rx.recv())
        .await?
        .ok_or("missing upstream chat request")?;
    assert!(
        !seen_upstream.contains(identity),
        "raw secret leaked upstream: {seen_upstream}"
    );
    assert_eq!(chat_hits.load(Ordering::SeqCst), 1);

    server.stop().await?;
    upstream.abort();
    Ok(())
}

#[tokio::test]
#[serial_test::serial]
async fn direct_multi_protocol_does_not_fallback_on_context_length_overflow_400(
) -> Result<(), Box<dyn std::error::Error>> {
    use crate::services::{
        agent_connections::Receipt,
        intent_routing::menu::{direct_id, prepare},
        routing_upstreams::{resolve_provider, RoutingUpstream},
    };
    use std::sync::atomic::{AtomicUsize, Ordering};

    let _security = RoutingOnlySecurity::install();

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let address = listener.local_addr()?;
    let gemini_hits = Arc::new(AtomicUsize::new(0));
    let chat_hits = Arc::new(AtomicUsize::new(0));
    let g_hits = gemini_hits.clone();
    let c_hits = chat_hits.clone();

    let upstream = tokio::spawn(async move {
        let app = Router::new().route(
            "/*path",
            post(move |uri: http::Uri| {
                let g_hits = g_hits.clone();
                let c_hits = c_hits.clone();
                async move {
                    if uri.path().contains("/v1beta/") {
                        g_hits.fetch_add(1, Ordering::SeqCst);
                        return (
                            StatusCode::BAD_REQUEST,
                            Json(json!({"error":{"code":"context_length_exceeded","message":"Maximum context length exceeded"}})),
                        )
                            .into_response();
                    }
                    c_hits.fetch_add(1, Ordering::SeqCst);
                    Json(json!({"unexpected": true})).into_response()
                }
            }),
        );
        axum::serve(listener, app).await
    });

    let record: RoutingUpstream = serde_json::from_value(json!({
        "schemaVersion": 1,
        "id": "overflow-multi",
        "name": "Overflow Multi",
        "revision": 1,
        "hasApiKey": false,
        "source": {
            "kind": "api",
            "baseUrl": format!("http://{address}/v1"),
            "apiFormat": "openai_chat",
            "apiKey": "synthetic-key",
            "mode": "picked",
            "models": [{"model": "synthetic-model"}],
            "catalog": [{"model": "synthetic-model"}]
        },
        "transport": {
            "endpoints": {
                "openai_chat": format!("http://{address}/v1"),
                "gemini_native": format!("http://{address}/v1beta")
            },
            "fullUrl": false
        }
    }))?;
    let resolved = resolve_provider(&record)?;
    let dir = tempfile::tempdir()?;
    let manager = Arc::new(
        crate::proxy::providers::codex_oauth_auth::CodexOAuthManager::new(dir.path().to_owned()),
    );
    let menu = prepare(manager, vec![resolved], vec![], None).await?;
    let alias = format!(
        "vary-provider/{}",
        direct_id("overflow-multi", "synthetic-model")
    );
    let db = Arc::new(Database::memory()?);
    let runtime = Arc::new(Runtime::default());
    runtime.connections.install(&Receipt {
        app: "gemini".into(),
        token: "synthetic-gemini-overflow-token".into(),
        model: alias.clone(),
        model_map: std::collections::BTreeMap::from([("overflow-wire".into(), alias)]),
        visible_models: None,
        files: vec![],
        suspended: false,
        applied_at_ms: None,
    })?;
    runtime.set_global(menu, 0)?;

    let server = ProxyServer::new(
        ProxyConfig {
            listen_port: 0,
            ..Default::default()
        },
        db,
        None,
    )
    .with_intent_runtime(runtime);
    let info = server.start().await?;
    let client = reqwest::Client::builder().no_proxy().build()?;

    let resp = client
        .post(format!(
            "http://127.0.0.1:{}/connections/gemini/v1beta/models/overflow-wire:generateContent",
            info.port
        ))
        .header("x-goog-api-key", "synthetic-gemini-overflow-token")
        .json(&json!({"contents":[{"role":"user","parts":[{"text":"too long"}]}]}))
        .send()
        .await?;
    assert_eq!(resp.status(), StatusCode::BAD_REQUEST);
    let text = resp.text().await?;
    assert!(text.contains("context_length_exceeded"), "body={text}");
    assert_eq!(gemini_hits.load(Ordering::SeqCst), 1);
    assert_eq!(chat_hits.load(Ordering::SeqCst), 0);

    server.stop().await?;
    upstream.abort();
    Ok(())
}

#[tokio::test]
async fn unreachable_converted_and_native_candidates_fail_over_in_order_without_pinning(
) -> Result<(), Box<dyn std::error::Error>> {
    crate::proxy::security::runtime::ensure_security_runtime_for_test();
    use crate::services::{
        agent_connections::Receipt,
        intent_routing::menu::prepare,
        routing_upstreams::{resolve_provider, RoutingUpstream},
    };
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let dead_port = listener.local_addr()?.port();
    drop(listener);
    let dead_base = format!("http://127.0.0.1:{dead_port}/v1");

    let record: RoutingUpstream = serde_json::from_value(json!({
        "schemaVersion": 1,
        "id": "dead-provider",
        "name": "Dead provider",
        "revision": 1,
        "hasApiKey": false,
        "source": {
            "kind": "api",
            "baseUrl": dead_base,
            "apiFormat": "openai_responses",
            "apiKey": "synthetic-dead-key",
            "mode": "picked",
            "models": [
                {"model": "routing-fail-a"},
                {"model": "routing-fail-b"}
            ],
            "catalog": [
                {"model": "routing-fail-a"},
                {"model": "routing-fail-b"}
            ]
        },
        "transport": {
            "endpoints": {
                "openai_responses": dead_base,
                "openai_chat": dead_base
            },
            "fullUrl": false
        }
    }))?;
    let resolved = resolve_provider(&record)?;
    let mut group = group();
    group.id = "unreachable-failover-group".into();
    group.name = "Unreachable failover".into();
    group.enabled = true;
    group.default_member_id = "fail-a".into();
    group.members = vec![
        crate::services::intent_routing::Member {
            id: "fail-a".into(),
            provider_id: "dead-provider".into(),
            model_id: "routing-fail-a".into(),
            effort: None,
            retired_weight: None,
            free: None,
        },
        crate::services::intent_routing::Member {
            id: "fail-b".into(),
            provider_id: "dead-provider".into(),
            model_id: "routing-fail-b".into(),
            effort: None,
            retired_weight: None,
            free: None,
        },
    ];
    let alias = group.alias();

    let dir = tempfile::tempdir()?;
    let manager = Arc::new(
        crate::proxy::providers::codex_oauth_auth::CodexOAuthManager::new(dir.path().to_owned()),
    );
    let menu = prepare(manager, vec![resolved], vec![group], None).await?;
    let db = Arc::new(Database::memory()?);
    let runtime = Arc::new(Runtime::default());
    runtime.connections.install(&Receipt {
        app: "opencode".into(),
        token: "synthetic-opencode-token".into(),
        model: alias.clone(),
        model_map: std::collections::BTreeMap::from([(alias.clone(), alias.clone())]),
        visible_models: None,
        files: vec![],
        suspended: false,
        applied_at_ms: None,
    })?;
    runtime.set_global(menu, 0)?;

    let server = ProxyServer::new(
        ProxyConfig {
            listen_port: 0,
            ..Default::default()
        },
        db,
        None,
    )
    .with_intent_runtime(runtime.clone());
    let info = server.start().await?;
    let client = reqwest::Client::builder().no_proxy().build()?;

    for turn in 0..2 {
        let resp = client
            .post(format!(
                "http://127.0.0.1:{}/connections/opencode/v1/responses",
                info.port
            ))
            .bearer_auth("synthetic-opencode-token")
            .json(&json!({
                "model": alias,
                "stream": false,
                "prompt_cache_key": "synthetic-opencode-conv",
                "input": format!("turn-{turn}"),
            }))
            .send()
            .await?;
        let status = resp.status();
        let text = resp.text().await?;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "body={text}");
        let body: Value = serde_json::from_str(&text)?;
        assert_eq!(body["error"]["code"], "routing_upstream_connection_failed");
    }

    let rows = runtime.traces.snapshot();
    assert_eq!(rows.len(), 2);
    for row in &rows {
        assert!(
            row.candidates.len() >= 2,
            "expected candidates for both members: {}",
            row.candidates.len()
        );
        assert!(
            !row.steps.iter().any(|s| s.kind == trace::Kind::Pinned),
            "unreachable candidates must not pin the session"
        );
        let attempted: Vec<usize> = row
            .steps
            .iter()
            .filter(|s| s.kind == trace::Kind::Attempt)
            .filter_map(|s| s.candidate)
            .collect();
        let rejected: Vec<usize> = row
            .steps
            .iter()
            .filter(|s| s.kind == trace::Kind::Rejected)
            .filter_map(|s| s.candidate)
            .collect();
        let expected: Vec<usize> = (0..row.candidates.len()).collect();
        assert_eq!(attempted, expected);
        assert_eq!(rejected, expected);
    }

    server.stop().await?;
    Ok(())
}

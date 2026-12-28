use super::*;

#[tokio::test]
async fn routed_stream_failure_keeps_category_and_usage_on_eof_and_drop(
) -> Result<(), Box<dyn std::error::Error>> {
    use crate::database::Database;
    use crate::proxy::pi::usage::{Collector, Job};
    use crate::services::pi_routing::catalog::Protocol;
    use rusqlite::OptionalExtension;

    let db = Arc::new(Database::memory()?);
    let store = Arc::new(trace::Store::default());
    let cases = [
        (
            Protocol::Responses,
            json!({"type":"response.failed","response":{"error":{"code":"context_length_exceeded","message":"synthetic-private"}}}),
            400,
            "context_length_exceeded",
        ),
        (
            Protocol::Responses,
            json!({"type":"error","code":"rate_limit_exceeded"}),
            429,
            "rate_limit_exceeded",
        ),
        (
            Protocol::Responses,
            json!({"type":"response.incomplete","response":{"incomplete_details":{"reason":"max_output_tokens"}}}),
            422,
            "max_output_tokens",
        ),
        (
            Protocol::Chat,
            json!({"error":{"code":"synthetic-private","type":"insufficient_quota"}}),
            429,
            "insufficient_quota",
        ),
        (
            Protocol::Anthropic,
            json!({"type":"error","error":{"type":"overloaded_error"}}),
            503,
            "overloaded",
        ),
        (
            Protocol::Gemini,
            json!({"error":{"code":429,"status":"RESOURCE_EXHAUSTED"}}),
            429,
            "rate_limit_exceeded",
        ),
        (
            Protocol::Responses,
            json!({"type":"error","code":"proxy_processing_failed","message":"synthetic-private"}),
            502,
            "upstream_error",
        ),
        (
            Protocol::Responses,
            json!({"type":"error","code":{"bad":"synthetic-private"}}),
            502,
            "upstream_error",
        ),
        (
            Protocol::Responses,
            json!({"type":"response.failed","response":{"error":{"code":"proxy_processing_failed","type":"server_error"}}}),
            500,
            "dlp_restore_failed",
        ),
    ];
    for app in crate::app_config::AppType::all() {
        let actor = app.agent_id().as_str();
        for (index, (protocol, event, status, category)) in cases.iter().enumerate() {
            let started = Instant::now();
            let trace = store.begin(actor, "group", "Synthetic", "ordered", started);
            let id = trace.id.clone();
            let mut observation = StreamObservation {
                observer: Observer::default(),
                trace,
                collector: Collector::new(*protocol),
                job: Some(Job {
                    scope: None,
                    classification: None,
                    app_type: actor,
                    db: db.clone(),
                    request_id: id.clone(),
                    provider_id: "synthetic".into(),
                    request_model: "synthetic".into(),
                    session_id: None,
                    usage: Default::default(),
                    latency_ms: 0,
                    status: 200,
                    streaming: true,
                    error_message: None,
                }),
                started,
                upstream_status: 200,
                finished: false,
            };
            observation.observer.started = Some(started);
            if *category == "dlp_restore_failed" {
                use crate::proxy::security::restore_diagnostics::RestoreStage;
                let signal = LocalFailure::default();
                assert!(signal
                    .set(StreamFailure::local(RestoreStage::TokenRestore))
                    .is_ok());
                observation.observer.local_failure = Some(signal);
            }
            let has_usage = index % 2 == 0;
            if has_usage {
                observation
                    .collector
                    .push(b"data: {\"usage\":{\"input_tokens\":10,\"output_tokens\":3}}\n\n");
            }
            let mut bindings = Bindings::default();
            observation.observer.push(
                b"data: {\"type\":\"response.output_text.delta\",\"delta\":\"rate_limit_exceeded\",\"code\":\"rate_limit_exceeded\"}\n\n",
                &mut bindings,
                0,
            );
            assert!(!observation.observer.failed);
            let frame = format!("data: {event}\n\n");
            for chunk in frame.as_bytes().chunks(7) {
                observation.observer.push(chunk, &mut bindings, 0);
                observation.collector.push(chunk);
            }
            if has_usage {
                observation.finish(502, trace::State::Failed);
            }
            drop(observation);
            let route = store
                .snapshot()
                .into_iter()
                .find(|r| r.id == id)
                .ok_or("missing route")?;
            assert_eq!(route.status, Some(*status), "{actor} {category}");
            let row = tokio::time::timeout(Duration::from_secs(3), async {
                loop {
                    let row = db.conn.lock().map_err(|_| "database busy")?.query_row(
                        "SELECT status_code, error_message, output_tokens FROM proxy_request_logs
                         WHERE request_id=?1 AND app_type=?2",
                        [&id, actor],
                        |r| Ok((r.get::<_, u16>(0)?, r.get::<_, Option<String>>(1)?, r.get::<_, u32>(2)?)),
                    ).optional()?;
                    if let Some(row) = row {
                        return Ok::<_, Box<dyn std::error::Error>>(row);
                    }
                    tokio::time::sleep(Duration::from_millis(2)).await;
                }
            }).await??;
            assert_eq!(row.0, *status);
            assert!(
                row.1 == Some(format!("stream:{category}:http=200")),
                "unexpected failure category for {actor} {category}"
            );
            assert_eq!(row.2, if has_usage { 3 } else { 0 });
        }
    }
    Ok(())
}

#[test]
fn page_context_does_not_claim_a_tool_continuation() {
    let bindings = Bindings::default();
    let open_page = json!({"type":"function_call_output","namespace":"agent","name":"codex_apps_open_page","output":"Synthetic page"});
    let browser_tabs = json!({"type":"function_call_output","namespace":"agent","name":"browser_tabs","output":"<in-app-browser-context>Synthetic tabs</in-app-browser-context>"});
    assert_eq!(
        bindings.resolve(&json!({"input":[open_page.clone()]}), None),
        Ok(None)
    );
    assert_eq!(
        bindings.resolve(&json!({"input":[browser_tabs.clone()]}), None),
        Ok(None)
    );
    assert!(!completed_tool_history(&json!({
        "input": [open_page.clone(), browser_tabs.clone()]
    })));
    assert!(completed_tool_history(&json!({
        "input": [
            {"type":"function_call","call_id":"synthetic-call","name":"lookup","arguments":"{}"},
            {"type":"function_call_output","call_id":"synthetic-call","output":"Synthetic result"},
            open_page,
            browser_tabs
        ]
    })));
    for item in [
        json!({"type":"function_call_output","output":"Synthetic result"}),
        json!({"type":"function_call_output","namespace":"other","name":"codex_apps_open_page","output":"Synthetic result"}),
        json!({"type":"function_call_output","namespace":"other","name":"browser_tabs","output":"Synthetic result"}),
        json!({"type":"function_call_output","namespace":"agent","name":"browser_tabs","call_id":"unknown-call","output":"Synthetic result"}),
        json!({"type":"function_call_output","namespace":"agent","name":"codex_apps_open_page","call_id":"unknown-call","output":"Synthetic result"}),
    ] {
        assert!(bindings.resolve(&json!({"input":[item]}), None).is_err());
    }
}
use serde_json::json;

#[tokio::test]
#[serial_test::serial]
async fn unavailable_historical_models_require_reselection_without_bypassing_authentication(
) -> Result<(), Box<dyn std::error::Error>> {
    use crate::{
        database::Database,
        proxy::{server::ProxyServer, ProxyConfig},
    };
    let group: RoutingGroup = serde_json::from_value(json!({
        "id":"current", "name":"Synthetic current model", "revision":0, "enabled":false,
        "members":[{"id":"one","providerId":"current-provider","modelId":"current-model"}],
        "defaultMemberId":"one", "fallbackMemberIds":[], "intentRecognitionEnabled":false,
        "classifierTarget":null,"classificationBudgetMs":2000,"rules":[]
    }))?;
    let client = reqwest::Client::builder()
        .use_rustls_tls()
        .no_proxy()
        .build()?;
    let runtime = Arc::new(Runtime::default());
    runtime
        .set_menu(Arc::new(Menu {
            token: "synthetic-menu-token".into(),
            groups: HashMap::from([(
                "vary-provider/current".into(),
                Arc::new(Session {
                    group,
                    targets: vec![],
                    classifier: None,
                    client: client.clone(),
                    created: Instant::now(),
                    bindings: Arc::default(),
                }),
            )]),
            models: Default::default(),
            default_model: None,
            omitted_entries: 0,
            context_settings: Default::default(),
        }))
        .map_err(|_| "synthetic menu publication failed")?;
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
    let base = format!("http://127.0.0.1:{}/intent/v1", info.port);
    let catalog: Value = client
        .get(format!("{base}/models"))
        .bearer_auth("synthetic-menu-token")
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;
    assert_eq!(catalog["data"][0]["id"], "vary-provider/current");
    for (token, status, code) in [
        (
            "wrong-token",
            StatusCode::UNAUTHORIZED,
            "routing_session_expired",
        ),
        (
            "synthetic-menu-token",
            StatusCode::NOT_FOUND,
            "routing_model_unavailable",
        ),
    ] {
        let response = client
            .post(format!("{base}/responses"))
            .bearer_auth(token)
            .json(
                &json!({"model":"legacy-provider/legacy-model","input":"synthetic-private-input"}),
            )
            .send()
            .await?;
        assert_eq!(response.status(), status);
        let failure: Value = response.json().await?;
        assert_eq!(failure["error"]["code"], code);
        if status == StatusCode::NOT_FOUND {
            let message = failure["error"]["message"]
                .as_str()
                .ok_or("missing guidance")?;
            assert!(message.contains("Select a model"));
            assert!(message.contains("in this conversation"));
            assert!(message.contains("retry"));
            assert!(!message.contains("new conversation"));
        }
        let text = failure.to_string();
        assert!(!text.contains("legacy-provider/legacy-model"));
        assert!(!text.contains("synthetic-private-input"));
    }
    server.stop().await?;
    Ok(())
}

#[tokio::test]
#[serial_test::serial]
async fn codex_account_pool_falls_back_within_one_member_and_pins_the_answering_account(
) -> Result<(), Box<dyn std::error::Error>> {
    crate::proxy::security::runtime::ensure_security_runtime_for_test();
    use crate::{
        database::Database,
        proxy::{server::ProxyServer, ProxyConfig},
    };
    use axum::{response::IntoResponse, routing::post, Json, Router};
    use http::HeaderMap;
    use std::sync::atomic::{AtomicUsize, Ordering};
    let first = Arc::new(AtomicUsize::new(0));
    let second = Arc::new(AtomicUsize::new(0));
    let (a, b) = (first.clone(), second.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let address = listener.local_addr()?;
    let task = tokio::spawn(async move {
        let _ = axum::serve(listener, Router::new().route("/responses", post(move |headers: HeaderMap, Json(body): Json<Value>| {
            let (a, b) = (a.clone(), b.clone());
            async move {
                assert_eq!(body["model"], "exact-model");
                if headers.get("x-synthetic-account").and_then(|v| v.to_str().ok()) == Some("first") {
                    a.fetch_add(1, Ordering::SeqCst);
                    return (StatusCode::TOO_MANY_REQUESTS, "synthetic quota exhausted").into_response();
                }
                b.fetch_add(1, Ordering::SeqCst);
                Json(json!({"id":"synthetic-response","model":"exact-model","status":"completed","output":[{"type":"message","role":"assistant","content":[{"type":"output_text","text":"synthetic answer"}]}]})).into_response()
            }
        }))).await;
    });
    let group: RoutingGroup = serde_json::from_value(json!({
        "id":"account-pool", "name":"Synthetic pool", "revision":0, "enabled":false,
        "members":[{"id":"one-member","providerId":"fixture","modelId":"exact-model"}],
        "defaultMemberId":"one-member", "fallbackMemberIds":[], "intentRecognitionEnabled":false,
        "classifierTarget":null,"classificationBudgetMs":2000,"rules":[],"patience":-1
    }))?;
    let targets = ["first", "second"]
        .into_iter()
        .map(|account| Target {
            fixed_effort: None,
            provider_id: "fixture".into(),
            model: "exact-model".into(),
            upstream: None,
            effort: Default::default(),
            url: format!("http://{address}/responses")
                .parse()
                .expect("fixture URL"),
            headers: HeaderMap::from_iter([(
                http::header::HeaderName::from_static("x-synthetic-account"),
                http::HeaderValue::from_static(account),
            )]),
            official: false,
            credentials: None,
            scheduling: Arc::new(scheduling::Scheduling::new(false)),
        })
        .collect();
    let runtime = Arc::new(Runtime::default());
    let token = runtime.install(
        Session {
            group: group.clone(),
            targets,
            classifier: None,
            client: reqwest::Client::builder().no_proxy().build()?,
            created: Instant::now(),
            bindings: Arc::default(),
        },
        None,
    )?;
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
    for previous in [None, Some("synthetic-response")] {
        let mut body = json!({"model":group.alias(),"input":"synthetic"});
        if let Some(previous) = previous {
            body["previous_response_id"] = json!(previous);
        }
        let response = client
            .post(format!(
                "http://127.0.0.1:{}/intent/v1/responses",
                info.port
            ))
            .bearer_auth(&token)
            .json(&body)
            .send()
            .await?;
        assert_eq!(response.status(), StatusCode::OK);
        let _: Value = response.json().await?;
    }
    assert_eq!(first.load(Ordering::SeqCst), 1);
    assert_eq!(second.load(Ordering::SeqCst), 2);
    server.stop().await?;
    task.abort();
    Ok(())
}

#[tokio::test]
#[serial_test::serial]
async fn codex_group_and_temporary_routes_preserve_bound_gateway_policies(
) -> Result<(), Box<dyn std::error::Error>> {
    struct SecurityRuntimeRestore(crate::proxy::security::SecurityRuntimeConfig);
    impl Drop for SecurityRuntimeRestore {
        fn drop(&mut self) {
            crate::proxy::security::runtime::set_security_runtime_for_test(self.0.clone());
        }
    }
    let _security =
        SecurityRuntimeRestore((*crate::proxy::security::get_security_runtime()).clone());
    crate::proxy::security::runtime::set_security_runtime_for_test(Default::default());
    use crate::{
        database::Database,
        proxy::{
            gateway::{KeyPolicy, Period},
            server::ProxyServer,
            ProxyConfig,
        },
    };
    use axum::{routing::post, Json, Router};
    use std::sync::atomic::{AtomicUsize, Ordering};

    let calls = Arc::new(AtomicUsize::new(0));
    let observed = calls.clone();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let address = listener.local_addr()?;
    let task = tokio::spawn(async move {
        let _ = axum::serve(listener, Router::new().route("/responses", post(move |Json(body): Json<Value>| {
            observed.fetch_add(1, Ordering::SeqCst);
            assert_eq!(body["model"], "synthetic-upstream-model");
            std::future::ready(Json(json!({"model":"supplier-echo", "usage":{"input_tokens":7,"output_tokens":3}})))
        }))).await;
    });
    let group: RoutingGroup = serde_json::from_value(json!({
        "id":"policy-group", "name":"Synthetic group", "revision":0,
        "client":"codex", "enabled":false,
        "members":[{"id":"a","providerId":"synthetic-provider","modelId":"synthetic-upstream-model"}],
        "defaultMemberId":"a", "fallbackMemberIds":[], "intentRecognitionEnabled":false,
        "classifierTarget":null, "classificationBudgetMs":2000, "rules":[]
    }))?;
    let alias = group.alias();
    let session = || Session {
        group: group.clone(),
        targets: vec![Target {
            fixed_effort: None,
            provider_id: "synthetic-provider".into(),
            model: "synthetic-upstream-model".into(),
            upstream: None,
            effort: Default::default(),
            url: format!("http://{address}/responses")
                .parse()
                .expect("fixture URL"),
            headers: Default::default(),
            official: false,
            credentials: None,
            scheduling: Arc::new(scheduling::Scheduling::new(false)),
        }],
        classifier: None,
        client: reqwest::Client::builder()
            .no_proxy()
            .build()
            .expect("fixture client"),
        created: Instant::now(),
        bindings: Arc::default(),
    };
    let runtime = Arc::new(Runtime::default());
    let temporary = runtime.install(session(), None).expect("temporary session");
    let mut draft = session();
    draft.group.enabled = true;
    draft.group.members[0].provider_id = "synthetic-unlisted-provider".into();
    draft.targets[0].provider_id = "synthetic-unlisted-provider".into();
    let draft_token = runtime.install(draft, None)?;
    let mut published = session();
    published.group.enabled = true;
    let published = Arc::new(published);
    runtime
        .set_menu(Arc::new(Menu {
            token: concat!("synthetic", "-menu-token").into(),
            models: Default::default(),
            default_model: None,
            omitted_entries: 0,
            context_settings: Default::default(),
            groups: HashMap::from([(alias.clone(), published.clone())]),
        }))
        .expect("menu");
    let db = Arc::new(Database::memory()?);
    runtime.set_global(
        Menu {
            token: String::new(),
            models: Default::default(),
            default_model: None,
            omitted_entries: 0,
            context_settings: Default::default(),
            groups: HashMap::from([(alias.clone(), published)]),
        },
        db.routing_generation(),
    )?;
    let key = db.create_gateway_key(KeyPolicy {
        name: "Synthetic Codex policy".into(),
        models: vec![alias.clone()],
        all_models: false,
        token_limit: None,
        period: Period::Never,
    })?;
    db.bind_gateway_agent("codex", Some(&key.key.id))?;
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
    let url = format!("http://127.0.0.1:{}/intent/v1/responses", info.port);
    let client = reqwest::Client::builder().no_proxy().build()?;
    let tokens = [temporary.as_str(), concat!("synthetic", "-menu-token")];
    for token in tokens {
        let response = client
            .post(&url)
            .bearer_auth(token)
            .json(&json!({"model":"not-allowed", "input":"synthetic"}))
            .send()
            .await?;
        assert_eq!(response.status(), StatusCode::FORBIDDEN);
        let error: Value = response.json().await?;
        assert_eq!(error["error"]["code"], "model_not_allowed");
    }
    let denied_draft = client
        .post(&url)
        .bearer_auth(draft_token)
        .json(&json!({"model":alias, "input":"synthetic"}))
        .send()
        .await?;
    assert_eq!(denied_draft.status(), StatusCode::FORBIDDEN);
    assert_eq!(
        denied_draft.json::<Value>().await?["error"]["code"],
        "model_not_allowed"
    );
    assert_eq!(calls.load(Ordering::SeqCst), 0);
    for token in tokens {
        let response = client
            .post(&url)
            .bearer_auth(token)
            .json(&json!({"model":alias, "input":"synthetic"}))
            .send()
            .await?;
        assert_eq!(response.status(), StatusCode::OK);
        let reply: Value = response.json().await?;
        assert_eq!(reply["model"], "supplier-echo");
    }
    tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            let rows = db.list_gateway_usage(Some(&key.key.id)).expect("usage");
            if rows.iter().any(|row| row.requests == 2 && row.tokens == 20) {
                assert_eq!(rows.len(), 1);
                assert_eq!(rows[0].agent, "codex");
                assert_eq!(rows[0].model, alias);
                assert_eq!(
                    rows[0].upstream_model.as_deref(),
                    Some("synthetic-upstream-model")
                );
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await?;
    let mut policy = key.key.policy;
    policy.token_limit = Some(0);
    db.update_gateway_key(&key.key.id, policy)?;
    for token in tokens {
        let response = client
            .post(&url)
            .bearer_auth(token)
            .json(&json!({"model":alias, "input":"synthetic"}))
            .send()
            .await?;
        assert_eq!(response.status(), StatusCode::PAYMENT_REQUIRED);
    }
    assert_eq!(calls.load(Ordering::SeqCst), 2);
    server.stop().await?;
    task.abort();
    Ok(())
}

#[test]
fn codex_magpie_replay_uses_observed_affinity_not_a_local_id_allowlist() {
    let mut bindings = Bindings::default();
    let body = json!({"previous_response_id":"synthetic-unobserved", "input":[
        {"type":"message","role":"user","content":"hello","encrypted_content":null},
        {"type":"reasoning","id":"synthetic-item","summary":[],"encrypted_content":"synthetic-seal"},
        {"type":"function_call_output","call_id":"synthetic-call","output":"synthetic"}
    ]});
    let original = body.clone();
    assert_eq!(bindings.resolve_replay(&body, None), Ok(None));
    bindings.bind_session("synthetic-session", 2);
    assert_eq!(
        bindings.resolve_replay(&body, Some("synthetic-session")),
        Ok(Some(2))
    );
    remember(
        &mut bindings.responses,
        "response",
        "synthetic-unobserved",
        1,
    );
    assert!(bindings
        .resolve_replay(&body, Some("synthetic-session"))
        .is_err());
    assert_eq!(bindings.resolve_replay(&body, None), Ok(Some(1)));
    remember(&mut bindings.calls, "call", "synthetic-call", 3);
    assert!(bindings.resolve_replay(&body, None).is_err());
    assert_eq!(
        body, original,
        "Replay must preserve the caller's protocol fields"
    );
}

#[test]
fn codex_replays_legacy_inline_message_id_collisions_with_the_tool_owner() {
    let mut bindings = Bindings::default();
    bindings.bind_session("synthetic-session", 1);
    remember(&mut bindings.calls, "call", "synthetic-call", 1);
    remember(&mut bindings.items, "item", "msg_1", 0);
    remember(&mut bindings.items, "item", "msg_1", 1);
    let mut body = json!({"input":[
        {"type":"message","id":"msg_1","role":"assistant","status":"completed",
         "content":[{"type":"output_text","text":"Synthetic commentary","annotations":[]}]},
        {"type":"function_call_output","call_id":"synthetic-call","output":"Synthetic result"}
    ]});
    assert_eq!(
        bindings.resolve_replay(&body, Some("synthetic-session")),
        Ok(Some(1))
    );

    body["input"][0] = json!({"type":"item_reference","id":"msg_1"});
    assert!(bindings
        .resolve_replay(&body, Some("synthetic-session"))
        .is_err());

    body["input"][0] =
        json!({"type":"message","id":"msg_1","role":"assistant","content":"Synthetic text"});
    remember(&mut bindings.calls, "call", "synthetic-call", 0);
    assert!(bindings
        .resolve_replay(&body, Some("synthetic-session"))
        .is_err());
}

#[test]
fn unknown_or_conflicting_continuations_fail_closed() {
    let mut bindings = Bindings::default();
    assert!(bindings
        .resolve(&json!({"previous_response_id":"unknown"}), None)
        .is_err());
    assert!(bindings
        .resolve(
            &json!({"input":[{"type":"function_call_output","call_id":"unknown","output":"ok"}]}),
            None
        )
        .is_err());
    remember(&mut bindings.responses, "response", "r1", 0);
    remember(&mut bindings.calls, "call", "c1", 1);
    assert!(bindings.resolve(&json!({"previous_response_id":"r1","input":[{"type":"function_call_output","call_id":"c1"}]}), None).is_err());
    assert_eq!(
        bindings.resolve(&json!({"previous_response_id":"r1"}), None),
        Ok(Some(0))
    );
}

#[test]
fn response_and_tool_ids_pin_exact_candidate() {
    let mut bindings = Bindings::default();
    bindings.observe(&json!({"type":"response.completed","response":{"id":"resp","output":[{"type":"function_call","call_id":"call"}]}}), 2);
    assert_eq!(
        bindings.resolve(&json!({"previous_response_id":"resp"}), None),
        Ok(Some(2))
    );
    assert_eq!(bindings.resolve(&json!({"input":[{"type":"function_call_output","call_id":"call","output":"synthetic"}]}), None), Ok(Some(2)));
    assert!(bindings
        .resolve(
            &json!({"input":[{"type":"reasoning","encrypted_content":"opaque"}]}),
            None
        )
        .is_err());
    bindings.bind_session("session", 2);
    assert_eq!(
        bindings.resolve(
            &json!({"input":[{"type":"reasoning","encrypted_content":"opaque"}]}),
            Some("session")
        ),
        Ok(Some(2))
    );
}

#[test]
fn visible_reasoning_ids_do_not_claim_opaque_continuation_ownership() {
    let summary = json!({"type":"reasoning","id":"rs_0","status":"completed","summary":[{"type":"summary_text","text":"Synthetic visible thought"}]});
    let mut bindings = Bindings::default();
    remember(&mut bindings.items, "item", "rs_0", usize::MAX);
    let body = json!({"input":[summary]});
    assert_eq!(bindings.resolve(&body, None), Ok(None));
    assert!(bindings.known_opaque(&body));
    assert!(length::portable(&body));
    for item in [
        json!({"encrypted_content":"synthetic-seal"}),
        json!({"summary":[]}),
        json!({"summary":[{"type":"summary_text","text":"Synthetic text","signature":"synthetic-seal"}]}),
        json!({"status":"in_progress"}),
    ] {
        let mut invalid = body.clone();
        for (key, value) in item.as_object().unwrap() {
            invalid["input"][0][key] = value.clone();
        }
        assert!(bindings.resolve(&invalid, None).is_err());
        assert!(!bindings.known_opaque(&invalid));
        assert!(!length::portable(&invalid));
    }
    let mut reference = body;
    reference["previous_response_id"] = json!("synthetic-unknown");
    assert!(bindings.resolve(&reference, None).is_err());
}

#[test]
fn complete_stream_without_done_allows_a_new_plain_turn_but_keeps_tool_and_error_state() {
    for (wire, complete, pending, failed) in [
        (
            json!({"choices":[{"finish_reason":"stop"}]}),
            true,
            false,
            false,
        ),
        (
            json!({"choices":[{"finish_reason":"tool_calls"}]}),
            false,
            true,
            false,
        ),
        (
            json!({"choices":[{"finish_reason":"error"}]}),
            false,
            false,
            true,
        ),
        (
            json!({"candidates":[{"finishReason":"STOP"}]}),
            true,
            false,
            false,
        ),
        (
            json!({"candidates":[{"finishReason":"MALFORMED_FUNCTION_CALL"}]}),
            false,
            false,
            true,
        ),
    ] {
        let mut observer = Observer::default();
        let mut bindings = Bindings::default();
        observer.push(format!("data: {wire}\n\n").as_bytes(), &mut bindings, 0);
        observer.finish(&mut bindings, 0);
        assert_eq!(
            (observer.completed, observer.pending_tools, observer.failed),
            (complete, pending, failed)
        );
    }
}

#[test]
fn codex_visible_reasoning_with_null_fields_and_metadata_is_portable() {
    let summary = json!({
        "type":"reasoning","id":"synthetic-prior-model-item",
        "summary":[{"type":"summary_text","text":"Synthetic visible thought"}],
        "content":null,"encrypted_content":null,
        "internal_chat_message_metadata_passthrough":{"turn_id":"synthetic-prior-turn"}
    });
    let bindings = Bindings::default();
    let body = json!({"input":[summary]});
    assert!(length::visible_reasoning(&body["input"][0]));
    assert_eq!(bindings.resolve(&body, None), Ok(None));
    assert!(bindings.known_opaque(&body));
    assert!(length::portable(&body));
    let conversations = scopes::Conversations::default();
    assert!(conversations
        .acquire("synthetic-codex", &Arc::default(), None, &body)
        .is_ok());
    for patch in [
        json!({"encrypted_content":"synthetic-sealed-state"}),
        json!({"encrypted_content":{}}),
        json!({"content":[{"type":"unknown_state","data":"synthetic"}]}),
        json!({"internal_chat_message_metadata_passthrough":"synthetic-invalid"}),
        json!({"summary":[]}),
        json!({"signature":"synthetic-seal"}),
    ] {
        let mut invalid = body.clone();
        for (key, value) in patch.as_object().unwrap() {
            invalid["input"][0][key] = value.clone();
        }
        assert!(!length::visible_reasoning(&invalid["input"][0]));
        assert!(bindings.resolve(&invalid, None).is_err());
        assert!(!bindings.known_opaque(&invalid));
        assert!(!length::portable(&invalid));
    }
    for dependency in [
        json!({"previous_response_id":"synthetic-unknown-response"}),
        json!({"input":[body["input"][0],{"type":"item_reference","id":"synthetic-unknown-item"}]}),
        json!({"input":[body["input"][0],{"type":"function_call_output","call_id":"synthetic-unknown-call","output":"synthetic"}]}),
    ] {
        let mut dependent = body.clone();
        for (key, value) in dependency.as_object().unwrap() {
            dependent[key] = value.clone();
        }
        assert!(bindings.resolve(&dependent, None).is_err());
    }
}

#[test]
fn fragmented_sse_records_ids_without_rewriting_frames() {
    let mut bindings = Bindings::default();
    let mut observer = Observer::default();
    for bytes in b"data: {\"type\":\"response.created\",\"response\":{\"id\":\"r\"}}\r\n\r\ndata: {\"type\":\"response.output_item.added\",\"item\":{\"type\":\"function_call\",\"call_id\":\"c\"}}\n\n".chunks(3) {
        observer.push(bytes, &mut bindings, 1);
    }
    assert_eq!(
        bindings.responses.get(&continuation::hash("response", "r")),
        Some(&1)
    );
    assert_eq!(
        bindings.calls.get(&continuation::hash("call", "c")),
        Some(&1)
    );
}

#[test]
fn scheduling_observer_ignores_headers_and_hidden_reasoning_and_counts_usage_on_drop() {
    let scheduling = Arc::new(scheduling::Scheduling::new(false));
    let start = Instant::now() - Duration::from_secs(2);
    let mut observer = Observer::default();
    observer.scheduling = Some(scheduling.clone());
    observer.started = Some(start);
    let mut bindings = Bindings::default();
    observer.observe_at(
        &json!({"type":"response.created","response":{"id":"r"}}),
        &mut bindings,
        0,
        start + Duration::from_millis(100),
    );
    assert!(observer.first_content.is_none());
    observer.observe_at(
        &json!({"type":"response.reasoning_summary_text.delta","delta":"synthetic"}),
        &mut bindings,
        0,
        start + Duration::from_millis(300),
    );
    observer.observe_at(
        &json!({"type":"response.output_text.delta","delta":"synthetic"}),
        &mut bindings,
        0,
        start + Duration::from_millis(1000),
    );
    observer.observe_at(
        &json!({"type":"response.output_text.delta","delta":" reply"}),
        &mut bindings,
        0,
        start + Duration::from_millis(2000),
    );
    observer.observe_at(&json!({"type":"response.completed","response":{"usage":{"input_tokens":20,"output_tokens":120,"output_tokens_details":{"reasoning_tokens":100}}}}), &mut bindings, 0, start + Duration::from_millis(2100));
    let sample = observer.sample();
    assert_eq!(sample, (140, 300.0, 1100.0, 20));
    drop(observer);
    let other = scheduling::Scheduling::new(false);
    other.served(10, 100.0, 1000.0, 20, chrono::Utc::now().timestamp());
    assert_eq!(
        scheduling::arrange(
            crate::services::intent_routing::RoutingStrategy::Fastest,
            &[0, 1],
            &[scheduling.snapshot(), other.snapshot()],
            &mut Default::default(),
            chrono::Utc::now().timestamp()
        ),
        [1, 0]
    );
}

#[tokio::test]
async fn dropped_route_stream_keeps_observed_usage_from_the_actual_model(
) -> Result<(), Box<dyn std::error::Error>> {
    use crate::database::Database;
    use crate::proxy::pi::usage::{Collector, Job};
    use crate::services::pi_routing::catalog::Protocol;
    use rusqlite::OptionalExtension;

    let db = Arc::new(Database::memory()?);
    let store = Arc::new(trace::Store::default());
    let usage_frame = "data: {\"model\":\"synthetic-answer-model\",\"choices\":[],\"usage\":{\"prompt_tokens\":11,\"completion_tokens\":3}}\n\n";
    for (frame, terminal, observed, status) in [
        (usage_frame, true, true, 200u16),
        (usage_frame, false, true, 499u16),
        (
            "data: {\"choices\":[{\"delta\":{\"content\":\"Synthetic answer\"}}]}\n\n",
            false,
            false,
            499u16,
        ),
    ] {
        let started = Instant::now();
        let request_trace = store.begin(
            "deepseek-harness",
            "synthetic-group",
            "Synthetic group",
            "ordered",
            started,
        );
        let id = request_trace.id.clone();
        let mut observation = StreamObservation {
            observer: Observer::default(),
            trace: request_trace,
            collector: Collector::new(Protocol::Chat),
            job: Some(Job {
                scope: None,
                classification: None,
                app_type: "deepseek-harness",
                db: db.clone(),
                request_id: id.clone(),
                provider_id: "synthetic-provider".into(),
                request_model: "synthetic-target-model".into(),
                session_id: None,
                usage: Default::default(),
                latency_ms: 0,
                status: 200,
                streaming: true,
                error_message: None,
            }),
            started,
            upstream_status: 200,
            finished: false,
        };
        if terminal {
            observation.observer.push(
                b"data: {\"choices\":[{\"finish_reason\":\"stop\"}]}\n\n",
                &mut Bindings::default(),
                0,
            );
        }
        observation.collector.push(frame.as_bytes());
        drop(observation);

        let route = store
            .snapshot()
            .into_iter()
            .find(|route| route.id == id)
            .ok_or("missing route")?;
        assert_eq!(route.status, Some(status));
        assert_eq!(route.output_tokens, observed.then_some(3));
        let read_usage = || {
            db.conn
                .lock()
                .unwrap()
                .query_row(
                    "SELECT model, request_model, input_tokens, output_tokens, status_code
                 FROM proxy_request_logs WHERE request_id = ?1",
                    [&id],
                    |row| {
                        Ok((
                            row.get::<_, String>(0)?,
                            row.get::<_, String>(1)?,
                            row.get::<_, u32>(2)?,
                            row.get::<_, u32>(3)?,
                            row.get::<_, u16>(4)?,
                        ))
                    },
                )
                .optional()
        };
        if observed {
            let row = tokio::time::timeout(Duration::from_secs(3), async {
                loop {
                    if let Some(row) = read_usage()? {
                        return Ok::<_, rusqlite::Error>(row);
                    }
                    tokio::time::sleep(Duration::from_millis(10)).await;
                }
            })
            .await??;
            assert_eq!(
                row,
                (
                    "synthetic-answer-model".into(),
                    "synthetic-target-model".into(),
                    11,
                    3,
                    status
                )
            );
        } else {
            assert!(read_usage()?.is_none());
        }
    }
    Ok(())
}

#[test]
fn live_decode_rate_requires_usage_and_observed_stream_flow() {
    let start = Instant::now();
    let mut bindings = Bindings::default();
    for (first, next) in [
        (
            json!({"type":"content_block_delta","delta":{"text":"first"}}),
            json!({"type":"content_block_delta","delta":{"text":"second"},"usage":{"output_tokens":20}}),
        ),
        (
            json!({"choices":[{"delta":{"content":"first"}}]}),
            json!({"choices":[{"delta":{"content":"second"}}],"usage":{"completion_tokens":20}}),
        ),
        (
            json!({"type":"response.output_text.delta","delta":"first"}),
            json!({"type":"response.output_text.delta","delta":"second","usage":{"output_tokens":20}}),
        ),
        (
            json!({"candidates":[{"content":{"parts":[{"text":"first"}]}}]}),
            json!({"candidates":[{"content":{"parts":[{"text":"second"}]}}],"usageMetadata":{"candidatesTokenCount":20}}),
        ),
    ] {
        let mut observer = Observer::default();
        observer.started = Some(start);
        let mut last_sample = None;
        observer.observe_at(&first, &mut bindings, 0, start);
        assert_eq!(observer.live_sample(0, &mut last_sample), None);
        observer.observe_at(&next, &mut bindings, 0, start + Duration::from_millis(500));
        assert_eq!(observer.live_sample(0, &mut last_sample), Some((500.0, 20)));
        assert_eq!(observer.live_sample(20, &mut last_sample), None);
        observer.observe_at(&next, &mut bindings, 0, start + Duration::from_millis(550));
        assert_eq!(observer.live_sample(0, &mut last_sample), None);
    }
}

#[test]
fn non_streaming_or_burst_responses_never_produce_a_decode_rate() {
    let start = Instant::now();
    let mut observer = Observer::default();
    let mut bindings = Bindings::default();
    observer.observe_at(
        &json!({"usage":{"input_tokens":10,"output_tokens":100}}),
        &mut bindings,
        0,
        start,
    );
    assert_eq!(observer.sample(), (110, 0.0, 0.0, 100));
    observer.started = Some(start);
    for at in [1000, 1010] {
        observer.observe_at(
            &json!({"type":"response.output_text.delta","delta":"synthetic"}),
            &mut bindings,
            0,
            start + Duration::from_millis(at),
        );
    }
    observer.observe_at(
        &json!({"type":"response.completed","response":{"usage":{"output_tokens":100}}}),
        &mut bindings,
        0,
        start + Duration::from_millis(2000),
    );
    assert_eq!(observer.sample().2, 0.0);

    let mut held = Observer::default();
    held.started = Some(start);
    for (at, delta) in [
        (100, "x".to_owned()),
        (1000, "x".repeat(1000)),
        (1200, "x".to_owned()),
    ] {
        held.observe_at(
            &json!({"type":"response.output_text.delta","delta":delta}),
            &mut bindings,
            0,
            start + Duration::from_millis(at),
        );
    }
    held.observe_at(
        &json!({"type":"response.completed","response":{"usage":{"output_tokens":200}}}),
        &mut bindings,
        0,
        start + Duration::from_millis(1250),
    );
    assert_eq!(held.sample().2, 0.0);
}

#[test]
fn refreshed_groups_share_account_telemetry_and_keep_only_exact_model_latency() {
    let group: RoutingGroup = serde_json::from_value(json!({
        "id":"shared","name":"Shared","revision":0,"client":"codex","enabled":false,
        "members":[{"id":"a","providerId":"provider","modelId":"model-a"}],"defaultMemberId":"a",
        "fallbackMemberIds":[],"intentRecognitionEnabled":false,"classifierTarget":null,
        "classificationBudgetMs":2000,"rules":[]
    }))
    .expect("group");
    let target = Target {
        fixed_effort: None,
        provider_id: "provider".into(),
        model: "model-a".into(),
        upstream: None,
        effort: Default::default(),
        url: "http://synthetic.invalid/responses".parse().expect("url"),
        headers: Default::default(),
        official: false,
        credentials: None,
        scheduling: Arc::new(scheduling::Scheduling::new(false)),
    };
    let now = chrono::Utc::now().timestamp();
    target.scheduling.served(100, 100.0, 1000.0, 20, now);
    let make = |alias: &str, target: Target| {
        (
            alias.to_owned(),
            Arc::new(Session {
                group: group.clone(),
                targets: vec![target],
                classifier: None,
                client: reqwest::Client::builder()
                    .no_proxy()
                    .build()
                    .expect("client"),
                created: Instant::now(),
                bindings: Arc::default(),
            }),
        )
    };
    let previous = Menu {
        token: "original".into(),
        models: Default::default(),
        default_model: None,
        omitted_entries: 0,
        context_settings: Default::default(),
        groups: HashMap::from([make("direct", target.clone())]),
    };
    let mut other = target.clone();
    other.model = "model-b".into();
    other.scheduling = Arc::new(scheduling::Scheduling::new(false));
    let mut rotated = target.clone();
    rotated.headers.insert(
        header::AUTHORIZATION,
        http::HeaderValue::from_static("Bearer synthetic-new-account"),
    );
    rotated.scheduling = Arc::new(scheduling::Scheduling::new(false));
    let mut fresh = target.clone();
    fresh.scheduling = Arc::new(scheduling::Scheduling::new(false));
    let mut next = Menu {
        token: "new".into(),
        models: Default::default(),
        default_model: None,
        omitted_entries: 0,
        context_settings: Default::default(),
        groups: HashMap::from([
            make("direct", fresh.clone()),
            make("added-group", fresh),
            make("other-model", other),
            make("rotated", rotated),
        ]),
    };
    next.preserve_from(&previous);
    assert_eq!(next.token, "original");
    assert!(Arc::ptr_eq(
        &next.groups["direct"].bindings,
        &previous.groups["direct"].bindings
    ));
    assert!(!Arc::ptr_eq(
        &next.groups["added-group"].bindings,
        &previous.groups["direct"].bindings
    ));
    assert!(Arc::ptr_eq(
        &next.groups["added-group"].targets[0].scheduling,
        &previous.groups["direct"].targets[0].scheduling
    ));
    let a = &next.groups["added-group"].targets[0].scheduling;
    let b = &next.groups["other-model"].targets[0].scheduling;
    assert!(!Arc::ptr_eq(a, b));
    b.rate_limited(now);
    let empty = scheduling::Scheduling::default();
    // Both models share account rate-limit telemetry; rotated credentials do not.
    let states = [
        a.snapshot(),
        b.snapshot(),
        next.groups["rotated"].targets[0].scheduling.snapshot(),
        empty.snapshot(),
    ];
    let mut order = [0, 1, 2, 3];
    scheduling::sink_last(&mut order, &states, now);
    assert_eq!(&order[..2], &[2, 3]);
    // Only the exact original model retains its latency measurement.
    assert!(a.trace_account().and_then(|t| t.first_token_ms).is_some());
    assert!(b.trace_account().and_then(|t| t.first_token_ms).is_none());
    assert_eq!(
        scheduling::arrange(
            crate::services::intent_routing::RoutingStrategy::Fastest,
            &[0, 1],
            &states,
            &mut Default::default(),
            now
        ),
        [0, 1]
    );
}

#[tokio::test]
#[serial_test::serial]
async fn all_automatic_strategies_reach_their_selected_exact_upstream() {
    crate::proxy::security::runtime::ensure_security_runtime_for_test();
    use crate::{
        database::Database,
        proxy::{server::ProxyServer, ProxyConfig},
        services::intent_routing::RoutingStrategy,
    };
    use axum::{routing::post, Json, Router};
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("listener");
    let address = listener.local_addr().expect("address");
    let task = tokio::spawn(async move {
        axum::serve(
            listener,
            Router::new().route(
                "/responses",
                post(|Json(body): Json<Value>| async move {
                    Json(
                        json!({"model":body["model"],"usage":{"input_tokens":5,"output_tokens":5}}),
                    )
                }),
            ),
        )
        .await
        .expect("fixture");
    });
    let runtime = Arc::new(Runtime::default());
    let now = chrono::Utc::now().timestamp();
    let strategies = [
        (RoutingStrategy::Ordered, None, &["a"][..]),
        (RoutingStrategy::Fastest, Some(328), &["b"][..]),
        (RoutingStrategy::Fastest, None, &["a"][..]),
        (
            RoutingStrategy::Fastest,
            Some(0),
            &["a", "a", "a", "a", "b"][..],
        ),
    ];
    let mut groups = HashMap::new();
    for (k, (routing, second_rate, _)) in strategies.iter().enumerate() {
        let mut group: RoutingGroup = serde_json::from_value(json!({
            "id":format!("strategy-{k}"),"name":"Synthetic strategy","revision":0,"client":"codex","enabled":false,
            "members":[{"id":"a","providerId":"a","modelId":"shared-model"},{"id":"b","providerId":"b","modelId":"shared-model"},{"id":"c","providerId":"c","modelId":"alternate-model"}],
            "defaultMemberId":"a","fallbackMemberIds":["b","c"],"intentRecognitionEnabled":false,
            "classifierTarget":null,"classificationBudgetMs":2000,"rules":[]
        })).expect("group");
        group.routing = *routing;
        let targets = group
            .members
            .iter()
            .enumerate()
            .map(|(i, m)| {
                let scheduling = Arc::new(scheduling::Scheduling::new(false));
                if let Some(second_rate) = second_rate.filter(|_| i < 2) {
                    scheduling.served(
                        1,
                        if i == 0 { 150.0 } else { 650.0 },
                        1000.0,
                        if i == 0 { 100 } else { second_rate },
                        now,
                    );
                }
                if i == 2 && *second_rate == Some(0) {
                    scheduling.failed(&http::HeaderMap::new(), now);
                }
                Target {
                    fixed_effort: None,
                    provider_id: m.provider_id.clone(),
                    upstream: None,
                    model: m.model_id.clone(),
                    effort: Default::default(),
                    url: format!("http://{address}/responses").parse().expect("url"),
                    headers: Default::default(),
                    official: false,
                    credentials: None,
                    scheduling,
                }
            })
            .collect();
        groups.insert(
            group.alias(),
            Arc::new(Session {
                group,
                targets,
                classifier: None,
                client: reqwest::Client::builder()
                    .no_proxy()
                    .build()
                    .expect("client"),
                created: Instant::now(),
                bindings: Arc::default(),
            }),
        );
    }
    runtime
        .set_menu(Arc::new(Menu {
            token: concat!("synthetic", "-strategies").into(),
            models: Default::default(),
            default_model: None,
            omitted_entries: 0,
            context_settings: Default::default(),
            groups,
        }))
        .expect("menu");
    let server = ProxyServer::new(
        ProxyConfig {
            listen_port: 0,
            ..Default::default()
        },
        Arc::new(Database::memory().expect("db")),
        None,
    )
    .with_intent_runtime(runtime.clone());
    let info = server.start().await.expect("start");
    let client = reqwest::Client::builder()
        .no_proxy()
        .build()
        .expect("client");
    for (k, (_, _, expected)) in strategies.iter().enumerate() {
        for (turn, provider) in expected.iter().enumerate() {
            let value = client
                .post(format!(
                    "http://127.0.0.1:{}/intent/v1/responses",
                    info.port
                ))
                .bearer_auth(concat!("synthetic", "-strategies"))
                .header("session-id", format!("synthetic-strategy-{k}-{turn}"))
                .json(&json!({"model":format!("vary-auto/strategy-{k}"),"input":"synthetic"}))
                .send()
                .await
                .expect("send")
                .json::<Value>()
                .await
                .expect("json");
            assert_eq!(value["model"], "shared-model");
            let rows = runtime.traces.snapshot();
            assert_eq!(rows[0].candidates.len(), 3);
            let attempted = rows[0]
                .steps
                .iter()
                .find(|step| step.kind == trace::Kind::Attempt)
                .and_then(|step| step.candidate)
                .expect("attempted upstream");
            assert_eq!(&rows[0].candidates[attempted].provider_id, provider);
        }
    }
    server.stop().await.expect("stop");
    task.abort();
}

pub(super) struct SecurityRuntimeRestore(crate::proxy::security::SecurityRuntimeConfig);

impl Drop for SecurityRuntimeRestore {
    fn drop(&mut self) {
        crate::proxy::security::runtime::set_security_runtime_for_test(self.0.clone());
    }
}

pub(super) fn synthetic_security_runtime() -> SecurityRuntimeRestore {
    let restore = SecurityRuntimeRestore((*crate::proxy::security::get_security_runtime()).clone());
    crate::proxy::security::runtime::set_security_runtime_for_test(Default::default());
    restore
}

#[tokio::test]
#[serial_test::serial]
async fn readable_auto_alias_uses_ordered_routing_but_continuations_ignore_cooldown() {
    let _security = synthetic_security_runtime();
    use crate::{
        database::Database,
        proxy::{server::ProxyServer, ProxyConfig},
    };
    use axum::{routing::post, Json, Router};
    let upstream = Router::new().route("/responses", post(|Json(body): Json<Value>| async move {
        Json(json!({"id":format!("response-{}", body["model"].as_str().unwrap_or("unknown")), "model":body["model"]}))
    }));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("listener");
    let address = listener.local_addr().expect("address");
    let task = tokio::spawn(async move {
        axum::serve(listener, upstream).await.expect("server");
    });
    let mut group: RoutingGroup = serde_json::from_value(json!({
        "id":"ordered","name":"Ordered fixture","revision":0,"client":"codex","enabled":false,
        "members":[{"id":"balanced","providerId":"fixture","modelId":"balanced-model"},{"id":"strong","providerId":"fixture","modelId":"strong-model"}],
        "defaultMemberId":"strong","fallbackMemberIds":["balanced"],"intentRecognitionEnabled":false,
        "classifierTarget":null,"classificationBudgetMs":2000,"rules":[]
    })).expect("group");
    group.routing = crate::services::intent_routing::RoutingStrategy::Ordered;
    group.model_alias = Some("auto/synthetic-model".into());
    let now = chrono::Utc::now().timestamp();
    let targets: Vec<_> = group
        .members
        .iter()
        .map(|member| Target {
            fixed_effort: None,
            provider_id: member.provider_id.clone(),
            model: member.model_id.clone(),
            upstream: None,
            effort: Default::default(),
            url: format!("http://{address}/responses").parse().expect("url"),
            headers: http::HeaderMap::new(),
            official: false,
            credentials: None,
            scheduling: Arc::new(scheduling::Scheduling::default()),
        })
        .collect();
    let preferred_health = targets[1].scheduling.clone();
    let runtime = Arc::new(Runtime::default());
    let token = runtime
        .install(
            Session {
                group,
                targets,
                classifier: None,
                client: reqwest::Client::builder()
                    .no_proxy()
                    .build()
                    .expect("client"),
                created: Instant::now(),
                bindings: Arc::default(),
            },
            None,
        )
        .expect("install");
    let server = ProxyServer::new(
        ProxyConfig {
            listen_port: 0,
            ..Default::default()
        },
        Arc::new(Database::memory().expect("db")),
        None,
    )
    .with_intent_runtime(runtime);
    let info = server.start().await.expect("proxy");
    let client = reqwest::Client::builder()
        .no_proxy()
        .build()
        .expect("client");
    let url = format!("http://127.0.0.1:{}/intent/v1/responses", info.port);
    let send = |body: Value| client.post(&url).bearer_auth(&token).json(&body).send();
    let first = send(json!({"model":"auto/synthetic-model","input":"synthetic"}))
        .await
        .expect("first")
        .error_for_status()
        .expect("initial request accepted")
        .json::<Value>()
        .await
        .expect("json");
    assert_eq!(first["model"], "strong-model");
    preferred_health.failed(&http::HeaderMap::new(), now);
    let continuation = send(json!({
        "model":"auto/synthetic-model",
        "previous_response_id":"response-strong-model",
        "input":"synthetic"
    }))
    .await
    .expect("continuation")
    .error_for_status()
    .expect("continuation accepted")
    .json::<Value>()
    .await
    .expect("json");
    assert_eq!(continuation["model"], "strong-model");
    preferred_health.failed(&http::HeaderMap::new(), now);
    let next = send(json!({"model":"auto/synthetic-model","input":"new synthetic"}))
        .await
        .expect("next")
        .error_for_status()
        .expect("new request accepted")
        .json::<Value>()
        .await
        .expect("json");
    assert_eq!(next["model"], "balanced-model");
    server.stop().await.expect("stop");
    task.abort();
}

#[tokio::test]
#[serial_test::serial]
async fn live_session_forwards_exact_models_and_pins_tools_without_current_provider() {
    let _security = synthetic_security_runtime();
    use crate::{
        database::Database,
        proxy::{server::ProxyServer, ProxyConfig},
    };
    use axum::{routing::post, Json, Router};
    use std::sync::Mutex;
    let seen = Arc::new(Mutex::new(Vec::new()));
    let captured = seen.clone();
    let upstream = Router::new().route("/responses", post(move |headers: http::HeaderMap, Json(body): Json<Value>| {
        let captured = captured.clone();
        async move {
            captured.lock().expect("fixture lock").push((headers, body.clone()));
            if body["model"] == "balanced-model" {
                (StatusCode::SERVICE_UNAVAILABLE, "retry synthetic").into_response()
            } else if body["stream"] == true {
                ([(header::CONTENT_TYPE, "text/event-stream")], "data: {\"type\":\"response.completed\",\"response\":{\"id\":\"response-stream\",\"output\":[{\"type\":\"function_call\",\"call_id\":\"tool-stream\"}]}}\n\n").into_response()
            } else {
                Json(json!({"id":"response-json","model":"strong-model","output":[{"type":"function_call","call_id":"tool-json"}]})).into_response()
            }
        }
    }));
    use axum::response::IntoResponse;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("fixture listener");
    let address = listener.local_addr().expect("fixture address");
    let task = tokio::spawn(async move {
        axum::serve(listener, upstream)
            .await
            .expect("fixture server");
    });
    let runtime = Arc::new(Runtime::default());
    let mut group: RoutingGroup = serde_json::from_value(json!({
        "id":"development","name":"Fixture","revision":0,"client":"codex","enabled":false,
        "members":[{"id":"balanced","providerId":"fixture","modelId":"balanced-model"},{"id":"strong","providerId":"fixture","modelId":"strong-model"}],
        "defaultMemberId":"balanced","fallbackMemberIds":[],"intentRecognitionEnabled":false,
        "classifierTarget":null,"classificationBudgetMs":2000,"rules":[]
    })).expect("fixture group");
    group.fallback_member_ids = vec!["strong".into()];
    let targets = group
        .members
        .iter()
        .enumerate()
        .map(|(i, member)| {
            let mut headers = http::HeaderMap::new();
            headers.insert(
                header::AUTHORIZATION,
                http::HeaderValue::from_static(if i == 0 {
                    "Bearer synthetic-a"
                } else {
                    "Bearer synthetic-b"
                }),
            );
            Target { fixed_effort: None,
                provider_id: member.provider_id.clone(),
                upstream: None, model: member.model_id.clone(),
                effort: crate::services::intent_routing::effort::Capability::parse(&json!({"reasoningLevels": if i == 0 { vec!["low", "high"] } else { vec!["low", "medium", "high"] }})),
                url: format!("http://{address}/responses").parse().expect("url"),
                headers,
                official: false,
                credentials: None,
                scheduling: Arc::default(),
            }
        })
        .collect();
    let token = runtime
        .install(
            Session {
                group,
                targets,
                classifier: None,
                client: reqwest::Client::builder()
                    .no_proxy()
                    .build()
                    .expect("client"),
                created: Instant::now(),
                bindings: Arc::default(),
            },
            None,
        )
        .expect("session");
    let db = Arc::new(Database::memory().expect("fixture db"));
    let server = ProxyServer::new(
        ProxyConfig {
            listen_port: 0,
            ..Default::default()
        },
        db,
        None,
    )
    .with_intent_runtime(runtime.clone());
    let info = server.start().await.expect("proxy");
    let client = reqwest::Client::builder()
        .no_proxy()
        .build()
        .expect("client");
    let url = format!("http://127.0.0.1:{}/intent/v1/responses", info.port);
    let send = |body: Value| {
        client
            .post(&url)
            .bearer_auth(&token)
            .header("chatgpt-account-id", "caller-workspace")
            .header("cookie", "caller-cookie")
            .json(&body)
            .send()
    };
    let response = send(json!({"model":"vary-auto/development","input":"synthetic task","stream":false,"reasoning":{"effort":"medium","summary":"auto"},"vendor_extension":{"retain":true}})).await.expect("request");
    assert_eq!(response.status(), StatusCode::OK);
    let value: Value = response.json().await.expect("response");
    assert_eq!(value["id"], "response-json");
    let response = send(json!({"model":"vary-auto/development","previous_response_id":"response-json","input":[{"type":"function_call_output","call_id":"tool-json","output":"synthetic"}],"stream":true})).await.expect("continuation");
    assert_eq!(response.status(), StatusCode::OK);
    assert!(response
        .text()
        .await
        .expect("sse")
        .contains("response-stream"));
    let response = send(json!({"model":"vary-auto/development","previous_response_id":"unknown"}))
        .await
        .expect("unknown continuation");
    assert_eq!(response.status(), StatusCode::OK);
    {
        let seen = seen.lock().expect("fixture lock");
        // The first candidate is cooling down after its earlier 503, so
        // unobserved state goes directly to the still-available candidate.
        assert_eq!(seen.len(), 4);
        assert_eq!(seen[3].1["previous_response_id"], "unknown");
        assert_eq!(seen[3].1["model"], "strong-model");
        assert_eq!(seen[0].1["model"], "balanced-model");
        assert_eq!(seen[1].1["model"], "strong-model");
        assert_eq!(seen[2].1["model"], "strong-model");
        assert_eq!(seen[1].0[header::AUTHORIZATION], "Bearer synthetic-b");
        assert!(!seen[1].0.contains_key("chatgpt-account-id"));
        assert!(!seen[1].0.contains_key("cookie"));
        assert_eq!(seen[0].1["reasoning"]["effort"], "high");
        assert_eq!(seen[1].1["reasoning"]["effort"], "medium");
        assert_eq!(seen[1].1["reasoning"]["summary"], "auto");
        assert_eq!(seen[1].1["vendor_extension"]["retain"], true);
    }
    let original_session = runtime
        .sessions
        .read()
        .expect("runtime")
        .get(&token)
        .map(|entry| entry.snapshot.clone())
        .expect("session");
    runtime.revoke(&token);
    assert_eq!(
        send(json!({"model":"vary-auto/development","input":"test"}))
            .await
            .expect("revoked")
            .status(),
        StatusCode::UNAUTHORIZED
    );
    let mut second_group = original_session.group.clone();
    second_group.id = "second".into();
    second_group.members.truncate(1);
    second_group.members[0].provider_id = "second-provider".into();
    second_group.members[0].model_id = "second-exact-model".into();
    second_group.fallback_member_ids.clear();
    let mut second_headers = http::HeaderMap::new();
    second_headers.insert(
        header::AUTHORIZATION,
        http::HeaderValue::from_static("Bearer synthetic-second"),
    );
    let second = Arc::new(Session {
        group: second_group,
        classifier: None,
        targets: vec![Target {
            fixed_effort: None,
            provider_id: "second-provider".into(),
            upstream: None,
            model: "second-exact-model".into(),
            effort: crate::services::intent_routing::effort::Capability::parse(
                &json!({"input_modalities":["text"]}),
            ),
            url: format!("http://{address}/responses").parse().expect("url"),
            headers: second_headers,
            official: false,
            credentials: None,
            scheduling: Arc::default(),
        }],
        client: client.clone(),
        created: Instant::now() - Duration::from_secs(7200),
        bindings: Arc::default(),
    });
    let direct = Arc::new(Session {
        group: second.group.clone(),
        targets: second.targets.clone(),
        classifier: None,
        client: client.clone(),
        created: Instant::now(),
        bindings: Arc::default(),
    });
    runtime
        .set_menu(Arc::new(Menu {
            models: Default::default(),
            default_model: None,
            omitted_entries: 0,
            context_settings: Default::default(),
            token: "menu-token".into(),
            groups: HashMap::from([
                ("vary-auto/development".into(), original_session),
                ("vary-auto/second".into(), second.clone()),
                ("vary-provider/direct".into(), direct),
            ]),
        }))
        .expect("menu");
    assert_eq!(
        runtime.menu_efforts("menu-token").expect("capabilities")["development"],
        ["low", "high"]
    );
    assert!(runtime
        .menu_efforts("wrong-token")
        .expect("scoped")
        .is_empty());
    assert!(runtime.menu_images("menu-token").expect("images")["development"]);
    assert!(!runtime.menu_images("menu-token").expect("images")["second"]);
    let before_images = seen.lock().expect("records").len();
    let image_input = json!([{"role":"user","content":[{"type":"input_image","image_url":"data:image/png;base64,c3ludGhldGlj","detail":"high"}]}]);
    let rejected = client
        .post(&url)
        .bearer_auth("menu-token")
        .json(&json!({"model":"vary-auto/second","input":image_input}))
        .send()
        .await
        .expect("image rejection");
    assert_eq!(rejected.status(), StatusCode::BAD_REQUEST);
    assert_eq!(seen.lock().expect("records").len(), before_images);
    let accepted = client
        .post(&url)
        .bearer_auth("menu-token")
        .json(&json!({"model":"vary-auto/development","input":image_input}))
        .send()
        .await
        .expect("image passthrough");
    assert_eq!(accepted.status(), StatusCode::OK);
    let _: Value = accepted.json().await.expect("complete stream");
    assert_eq!(
        seen.lock().expect("records").last().expect("last").1["input"],
        image_input
    );
    let list: Value = client
        .get(format!("http://127.0.0.1:{}/intent/v1/models", info.port))
        .bearer_auth("menu-token")
        .send()
        .await
        .expect("models")
        .json()
        .await
        .expect("models json");
    assert_eq!(list["data"].as_array().expect("models").len(), 3);
    assert!(list["data"]
        .as_array()
        .unwrap()
        .iter()
        .any(|m| m["id"] == "vary-provider/direct"));
    let result = client
        .post(&url)
        .bearer_auth("menu-token")
        .json(&json!({"model":"vary-auto/second","input":"synthetic"}))
        .send()
        .await
        .expect("second group");
    assert_eq!(result.status(), StatusCode::OK);
    let _: Value = result.json().await.expect("response");
    {
        let records = seen.lock().expect("records");
        assert_eq!(
            records.last().expect("last").1["model"],
            "second-exact-model"
        );
        assert_eq!(
            records.last().expect("last").0[header::AUTHORIZATION],
            "Bearer synthetic-second"
        );
    }
    let direct = client
        .post(&url)
        .bearer_auth("menu-token")
        .json(&json!({"model":"vary-provider/direct","input":"synthetic direct"}))
        .send()
        .await
        .expect("direct request");
    assert_eq!(direct.status(), StatusCode::OK);
    let _: Value = direct.json().await.expect("response");
    {
        let records = seen.lock().expect("records");
        assert_eq!(
            records.last().expect("last").1["model"],
            "second-exact-model"
        );
        assert_eq!(
            records.last().expect("last").0[header::AUTHORIZATION],
            "Bearer synthetic-second"
        );
    }
    let calls_before_unavailable = seen.lock().expect("records").len();
    for unavailable in [
        "vary-provider/unknown",
        "legacy-provider/legacy-model",
        "second-exact-model",
    ] {
        let result = client
            .post(&url)
            .bearer_auth("menu-token")
            .json(&json!({"model":unavailable,"input":"synthetic-private-message"}))
            .send()
            .await
            .expect("unavailable saved model");
        assert_eq!(result.status(), StatusCode::NOT_FOUND);
        let failure: Value = result.json().await.expect("model selection guidance");
        assert_eq!(failure["error"]["code"], "routing_model_unavailable");
        let message = failure["error"]["message"].as_str().expect("error message");
        assert!(message.contains("Select a model"));
        assert!(message.contains("in this conversation"));
        assert!(message.contains("retry"));
        assert!(!message.contains("new conversation"));
        assert!(!message.contains(unavailable));
        assert!(!failure.to_string().contains("synthetic-private-message"));
        assert_eq!(
            seen.lock().expect("records").len(),
            calls_before_unavailable
        );
    }
    let rejected = client
        .post(&url)
        .bearer_auth("wrong-menu-token")
        .json(&json!({"model":"legacy-provider/legacy-model","input":"synthetic-private-message"}))
        .send()
        .await
        .expect("unavailable model with invalid authorization");
    assert_eq!(rejected.status(), StatusCode::UNAUTHORIZED);
    let failure: Value = rejected.json().await.expect("authorization failure");
    assert_eq!(failure["error"]["code"], "routing_session_expired");
    assert_eq!(
        seen.lock().expect("records").len(),
        calls_before_unavailable
    );
    let result = client
        .post(&url)
        .bearer_auth("menu-token")
        .json(&json!({"model":"vary-auto/second","previous_response_id":"response-stream"}))
        .send()
        .await
        .expect("unobserved continuation at the selected alias");
    assert_eq!(result.status(), StatusCode::OK);
    let _: Value = result.json().await.expect("upstream validation response");
    {
        let records = seen.lock().expect("records");
        assert_eq!(records.len(), calls_before_unavailable + 1);
        let forwarded = records.last().expect("forwarded reference");
        assert_eq!(forwarded.1["previous_response_id"], "response-stream");
        assert_eq!(forwarded.1["model"], "second-exact-model");
        assert_eq!(
            forwarded.0[header::AUTHORIZATION],
            "Bearer synthetic-second"
        );
    }
    runtime.clear_menu();
    assert_eq!(
        client
            .get(format!("http://127.0.0.1:{}/intent/v1/models", info.port))
            .bearer_auth("menu-token")
            .send()
            .await
            .expect("revoked menu")
            .status(),
        StatusCode::UNAUTHORIZED
    );
    server.stop().await.expect("stop proxy");
    task.abort();
}

#[test]
fn colliding_upstream_ids_and_unknown_tool_types_are_not_rerouted() {
    let mut bindings = Bindings::default();
    bindings.observe(&json!({"id":"collision"}), 0);
    bindings.observe(&json!({"id":"collision"}), 1);
    assert!(bindings
        .resolve(&json!({"previous_response_id":"collision"}), None)
        .is_err());
    assert!(bindings
        .resolve(
            &json!({"input":[{"type":"custom_tool_call_output","call_id":"unknown"}]}),
            None
        )
        .is_err());
    assert!(bindings
        .resolve(
            &json!({"input":[{"type":"function_call","call_id":"unknown"}]}),
            None
        )
        .is_err());
}

#[test]
fn workbuddy_account_or_model_unavailability_allows_only_an_unpinned_fallback() {
    for service in ["workbuddy", "workbuddy-ai", "github_copilot"] {
        let provider = crate::provider::Provider::with_id(
            "fixture".into(),
            "Synthetic".into(),
            json!({"routingSubscription":{"provider":service,"accountId":"fixture"}}),
            None,
        );
        for rejection in [
            br#"{"error":{"code":"11158"}}"#.as_slice(),
            br#"{"error":{"code":"11140"}}"#,
            br#"{"error":{"code":"14018"}}"#,
        ] {
            assert_eq!(
                retry_converted_rejection(&provider, 400, rejection, None, true),
                service != "github_copilot"
            );
            assert!(!retry_converted_rejection(
                &provider,
                400,
                rejection,
                Some(0),
                true
            ));
            assert!(!retry_converted_rejection(
                &provider, 400, rejection, None, false
            ));
        }
        assert!(!retry_converted_rejection(
            &provider,
            400,
            br#"{"code":11133}"#,
            None,
            true
        ));
        assert!(!retry_converted_rejection(
            &provider,
            404,
            br#"{"error":{"code":"11158"}}"#,
            None,
            true
        ));
        assert!(retry_converted_rejection(&provider, 429, b"", None, false));
    }
}

#[tokio::test]
#[serial_test::serial]
async fn definite_upstream_rejection_rolls_back_speculative_session_binding_while_ambiguous_failure_pins(
) -> Result<(), Box<dyn std::error::Error>> {
    use crate::{
        database::Database,
        proxy::{
            security::{
                get_security_runtime, runtime::set_security_runtime_for_test, SecurityRuntimeConfig,
            },
            server::ProxyServer,
            ProxyConfig,
        },
    };
    use axum::{routing::post, Json, Router};
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    struct RestoreSecurity(SecurityRuntimeConfig);
    impl Drop for RestoreSecurity {
        fn drop(&mut self) {
            set_security_runtime_for_test(self.0.clone());
        }
    }
    let _restore_security = RestoreSecurity((*get_security_runtime()).clone());
    set_security_runtime_for_test(SecurityRuntimeConfig::default());

    let reject_first = Arc::new(AtomicBool::new(true));
    let reject_second = Arc::new(AtomicBool::new(true));
    let first_calls = Arc::new(AtomicUsize::new(0));
    let second_calls = Arc::new(AtomicUsize::new(0));

    let l1 = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let a1 = l1.local_addr()?;
    let t1 = tokio::spawn({
        let reject_first = reject_first.clone();
        let first_calls = first_calls.clone();
        async move {
            let app = Router::new().route(
                "/v1/responses",
                post(move || {
                    let reject_first = reject_first.clone();
                    let first_calls = first_calls.clone();
                    async move {
                        first_calls.fetch_add(1, Ordering::SeqCst);
                        if reject_first.load(Ordering::SeqCst) {
                            (
                                StatusCode::UNAUTHORIZED,
                                Json(json!({"error":{"message":"Synthetic 401 on 0"}})),
                            )
                        } else {
                            (
                                StatusCode::OK,
                                Json(json!({"id":"resp-0","object":"response","status":"completed","output":[]})),
                            )
                        }
                    }
                }),
            );
            let _ = axum::serve(l1, app).await;
        }
    });

    let l2 = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let a2 = l2.local_addr()?;
    let t2 = tokio::spawn({
        let reject_second = reject_second.clone();
        let second_calls = second_calls.clone();
        async move {
            let app = Router::new().route(
                "/v1/responses",
                post(move || {
                    let reject_second = reject_second.clone();
                    let second_calls = second_calls.clone();
                    async move {
                        second_calls.fetch_add(1, Ordering::SeqCst);
                        if reject_second.load(Ordering::SeqCst) {
                            (
                                StatusCode::UNAUTHORIZED,
                                [(header::CONTENT_TYPE, "text/plain"), (header::RETRY_AFTER, "17")],
                                "Synthetic rejection from final candidate\n",
                            )
                        } else {
                            (
                                StatusCode::OK,
                                [(header::CONTENT_TYPE, "application/json"), (header::RETRY_AFTER, "17")],
                                r#"{"id":"resp-1","object":"response","status":"completed","output":[]}"#,
                            )
                        }
                    }
                }),
            );
            let _ = axum::serve(l2, app).await;
        }
    });

    // Ambiguous listener: accepts TCP connection, reads request bytes, drops without HTTP reply.
    let l_ambig = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let a_ambig = l_ambig.local_addr()?;
    let ambig_calls = Arc::new(AtomicUsize::new(0));
    let t_ambig = tokio::spawn({
        let ambig_calls = ambig_calls.clone();
        async move {
            while let Ok((mut socket, _)) = l_ambig.accept().await {
                ambig_calls.fetch_add(1, Ordering::SeqCst);
                let mut buf = [0u8; 4096];
                let _ = socket.read(&mut buf).await;
                let _ = socket.shutdown().await;
                drop(socket);
            }
        }
    });

    let client = reqwest::Client::builder().no_proxy().build()?;
    let target_from = |id: &str, url: String| -> Result<Target, Box<dyn std::error::Error>> {
        Ok(Target {
            provider_id: id.into(),
            model: "synthetic-model".into(),
            fixed_effort: None,
            upstream: None,
            effort: Default::default(),
            url: url.parse()?,
            headers: http::HeaderMap::from_iter([(
                header::AUTHORIZATION,
                http::HeaderValue::from_static("Bearer synthetic-key"),
            )]),
            official: false,
            credentials: None,
            scheduling: Arc::default(),
        })
    };

    let group_two: RoutingGroup = serde_json::from_value(json!({
        "id":"two-seats","name":"Two Seats","revision":0,"client":"codex","enabled":true,
        "members":[
            {"id":"m0","providerId":"p0","modelId":"synthetic-model"},
            {"id":"m1","providerId":"p1","modelId":"synthetic-model"}
        ],
        "defaultMemberId":"m0","fallbackMemberIds":["m1"],
        "intentRecognitionEnabled":false,"classifierTarget":null,"classificationBudgetMs":2000,"rules":[]
    }))?;
    let session_two = Arc::new(Session {
        group: group_two.clone(),
        targets: vec![
            target_from("p0", format!("http://{a1}/v1/responses"))?,
            target_from("p1", format!("http://{a2}/v1/responses"))?,
        ],
        classifier: None,
        client: client.clone(),
        created: Instant::now(),
        bindings: Arc::default(),
    });

    let group_ambig: RoutingGroup = serde_json::from_value(json!({
        "id":"ambig-seats","name":"Ambiguous Seats","revision":0,"client":"codex","enabled":true,
        "members":[
            {"id":"ma","providerId":"pa","modelId":"synthetic-model"},
            {"id":"mb","providerId":"pb","modelId":"synthetic-model"}
        ],
        "defaultMemberId":"ma","fallbackMemberIds":["mb"],
        "intentRecognitionEnabled":false,"classifierTarget":null,"classificationBudgetMs":2000,"rules":[]
    }))?;
    let session_ambig = Arc::new(Session {
        group: group_ambig,
        targets: vec![
            target_from("pa", format!("http://{a_ambig}/v1/responses"))?,
            target_from("pb", format!("http://{a2}/v1/responses"))?,
        ],
        classifier: None,
        client: client.clone(),
        created: Instant::now(),
        bindings: Arc::default(),
    });

    let mut mixed = group_two;
    mixed.id = "rejection-then-disconnect".into();
    let session_mixed = Arc::new(Session {
        group: mixed,
        targets: vec![
            target_from("p0", format!("http://{a2}/v1/responses"))?,
            target_from("p1", format!("http://{a_ambig}/v1/responses"))?,
        ],
        classifier: None,
        client: client.clone(),
        created: Instant::now(),
        bindings: Arc::default(),
    });

    let menu = Arc::new(Menu {
        token: "synthetic-menu-token".into(),
        models: Default::default(),
        default_model: None,
        omitted_entries: 0,
        context_settings: Default::default(),
        groups: HashMap::from([
            ("vary-auto/two-seats".into(), session_two.clone()),
            ("vary-auto/ambig-seats".into(), session_ambig.clone()),
            ("vary-auto/rejection-then-disconnect".into(), session_mixed),
        ]),
    });

    let db = Arc::new(Database::memory()?);
    let runtime = Arc::new(Runtime::default());
    runtime.set_menu(menu.clone())?;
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
    let url = format!("http://127.0.0.1:{}/intent/v1/responses", info.port);

    // Exhausted candidates retain the last upstream HTTP response.
    let resp1 = client
        .post(&url)
        .bearer_auth(&menu.token)
        .header("session_id", "named-401-session")
        .json(&json!({"model":"vary-auto/two-seats","input":"hello"}))
        .send()
        .await?;
    assert_eq!(resp1.status(), StatusCode::UNAUTHORIZED);
    assert_eq!(resp1.headers()[header::CONTENT_TYPE], "text/plain");
    assert_eq!(resp1.headers()[header::RETRY_AFTER], "17");
    assert_eq!(
        resp1.bytes().await?.as_ref(),
        b"Synthetic rejection from final candidate\n"
    );
    assert_eq!(first_calls.load(Ordering::SeqCst), 1);
    assert_eq!(second_calls.load(Ordering::SeqCst), 1);

    // Now candidate 0 recovers (200), while candidate 1 still returns 401.
    // Request 2 on the SAME session_id must NOT be pinned to candidate 1!
    reject_first.store(false, Ordering::SeqCst);
    let resp2 = client
        .post(&url)
        .bearer_auth(&menu.token)
        .header("session_id", "named-401-session")
        .json(&json!({"model":"vary-auto/two-seats","input":"retry"}))
        .send()
        .await?;
    assert_eq!(
        resp2.status(),
        StatusCode::OK,
        "retry after 401 failover exhaustion must not stay pinned to the last failing candidate"
    );
    assert_eq!(first_calls.load(Ordering::SeqCst), 2);
    assert_eq!(second_calls.load(Ordering::SeqCst), 1);

    // Ambiguous mid-flight failure: candidate 0 accepts connection and drops without HTTP response -> 503.
    // Session MUST remain pinned to candidate 0 (not rolled back), so even if candidate 1 is healthy,
    // a subsequent request on the same session_id stays pinned to candidate 0.
    reject_second.store(false, Ordering::SeqCst);
    let resp_ambig = client
        .post(&url)
        .bearer_auth(&menu.token)
        .header("session_id", "named-ambig-session")
        .json(&json!({"model":"vary-auto/ambig-seats","input":"hello"}))
        .send()
        .await?;
    assert_eq!(resp_ambig.status(), StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(ambig_calls.load(Ordering::SeqCst), 1);

    let resp_ambig_retry = client
        .post(&url)
        .bearer_auth(&menu.token)
        .header("session_id", "named-ambig-session")
        .json(&json!({"model":"vary-auto/ambig-seats","input":"retry"}))
        .send()
        .await?;
    assert_eq!(resp_ambig_retry.status(), StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(
        ambig_calls.load(Ordering::SeqCst),
        2,
        "ambiguous mid-flight failure must keep the session pinned to candidate 0"
    );
    assert_eq!(
        second_calls.load(Ordering::SeqCst),
        1,
        "pinned ambiguous session must not move to candidate 1"
    );

    reject_second.store(true, Ordering::SeqCst);
    let mixed = client
        .post(&url)
        .bearer_auth(&menu.token)
        .header("session_id", "named-mixed-session")
        .json(&json!({"model":"vary-auto/rejection-then-disconnect","input":"hello"}))
        .send()
        .await?;
    assert_eq!(ambig_calls.load(Ordering::SeqCst), 3);
    assert_eq!(mixed.status(), StatusCode::UNAUTHORIZED);
    assert_eq!(mixed.headers()[header::RETRY_AFTER], "17");
    assert_eq!(
        mixed.bytes().await?.as_ref(),
        b"Synthetic rejection from final candidate\n"
    );

    server.stop().await?;
    t1.abort();
    t2.abort();
    t_ambig.abort();
    Ok(())
}

#[test]
fn bindings_rollback_session_restores_prior_state_without_clobbering_concurrent_updates() {
    let mut bindings = Bindings::default();
    assert_eq!(bindings.session_snapshot("sess-a"), None);

    // Roll back from None removes the speculative binding.
    bindings.bind_session("sess-a", 1);
    assert_eq!(bindings.session("sess-a"), Some(1));
    bindings.rollback_session("sess-a", 1, None);
    assert_eq!(bindings.session("sess-a"), None);

    // Roll back restores prior (target, completed=true) snapshot.
    bindings.bind_session("sess-b", 0);
    bindings.complete_session("sess-b");
    let prev = bindings.session_snapshot("sess-b");
    assert_eq!(prev, Some((0, true)));
    bindings.bind_session("sess-b", 2);
    assert_eq!(bindings.session_snapshot("sess-b"), Some((2, false)));
    bindings.rollback_session("sess-b", 2, prev);
    assert_eq!(bindings.session_snapshot("sess-b"), Some((0, true)));

    // Guard: do not clobber if another request changed target or completed the session.
    bindings.bind_session("sess-c", 0);
    bindings.bind_session("sess-c", 3);
    bindings.rollback_session("sess-c", 0, None);
    assert_eq!(bindings.session("sess-c"), Some(3));
    bindings.complete_session("sess-c");
    bindings.rollback_session("sess-c", 3, None);
    assert_eq!(bindings.session_snapshot("sess-c"), Some((3, true)));
}

#[tokio::test]
async fn stream_observation_normalizes_cache_inclusive_storage_and_logs_stream_failures_only(
) -> Result<(), Box<dyn std::error::Error>> {
    use crate::database::Database;
    use crate::proxy::pi::usage::{Collector, Job};
    use crate::services::pi_routing::catalog::Protocol;
    use crate::services::usage_stats::{should_skip_session_insert, DedupKey};
    use rusqlite::OptionalExtension;

    let db = Arc::new(Database::memory()?);
    {
        let conn = db.conn.lock().unwrap();
        conn.execute(
            "INSERT OR REPLACE INTO model_pricing
             (model_id, display_name, input_cost_per_million, output_cost_per_million, cache_read_cost_per_million, cache_creation_cost_per_million)
             VALUES ('gpt-6.2-sol', 'GPT-6.2 Sol', '2', '10', '0.1', '2.5')",
            [],
        )?;
    }
    let store = Arc::new(trace::Store::default());

    for (app_type, protocol, frame, expected_stored_input, expected_sem, expected_input_cost) in [
        (
            "codex",
            Protocol::Responses,
            "data: {\"type\":\"response.completed\",\"response\":{\"model\":\"gpt-6.2-sol\",\"usage\":{\"input_tokens\":58571,\"output_tokens\":304,\"input_tokens_details\":{\"cached_tokens\":52480}}}}\n\n",
            58571u32,
            1i64,
            "0.012182",
        ),
        (
            "gemini",
            Protocol::Gemini,
            "data: {\"modelVersion\":\"gpt-6.2-sol\",\"usageMetadata\":{\"promptTokenCount\":150,\"totalTokenCount\":170,\"cachedContentTokenCount\":100}}\n\n",
            150u32,
            1i64,
            "0.0001",
        ),
        (
            "grokbuild",
            Protocol::Responses,
            "data: {\"type\":\"response.completed\",\"response\":{\"model\":\"gpt-6.2-sol\",\"usage\":{\"input_tokens\":150,\"output_tokens\":20,\"input_tokens_details\":{\"cached_tokens\":100}}}}\n\n",
            150u32,
            1i64,
            "0.0001",
        ),
        (
            "codex",
            Protocol::Anthropic,
            "data: {\"type\":\"message_delta\",\"message\":{\"model\":\"gpt-6.2-sol\",\"usage\":{\"input_tokens\":50,\"cache_read_input_tokens\":100,\"cache_creation_input_tokens\":10,\"output_tokens\":20}}}\n\n",
            160u32,
            1i64,
            "0.0001",
        ),
        (
            "claude",
            Protocol::Anthropic,
            "data: {\"type\":\"message_delta\",\"message\":{\"model\":\"gpt-6.2-sol\",\"usage\":{\"input_tokens\":50,\"cache_read_input_tokens\":100,\"output_tokens\":20}}}\n\n",
            50u32,
            2i64,
            "0.0001",
        ),
        (
            "deepseek-harness",
            Protocol::Chat,
            "data: {\"model\":\"gpt-6.2-sol\",\"choices\":[],\"usage\":{\"prompt_tokens\":150,\"completion_tokens\":20,\"prompt_tokens_details\":{\"cached_tokens\":100}}}\n\n",
            50u32,
            2i64,
            "0.0001",
        ),
    ] {
        let started = Instant::now();
        let request_trace = store.begin(app_type, "grp", "Grp", "ordered", started);
        let id = request_trace.id.clone();
        let mut observation = StreamObservation {
            observer: Observer::default(),
            trace: request_trace,
            collector: Collector::new(protocol),
            job: Some(Job {
            scope: None,
                classification: None,
                app_type,
                db: db.clone(),
                request_id: id.clone(),
                provider_id: "synthetic-provider".into(),
                request_model: "gpt-6.2-sol".into(),
                session_id: None,
                usage: Default::default(),
                latency_ms: 0,
                status: 200,
                streaming: true,
                error_message: None,
            }),
            started,
            upstream_status: 200,
            finished: false,
        };
        observation.collector.push(frame.as_bytes());
        observation.finish(200, trace::State::Completed);

        let row = tokio::time::timeout(Duration::from_secs(3), async {
            loop {
                let row = db
                    .conn
                    .lock()
                    .unwrap()
                    .query_row(
                        "SELECT input_tokens, input_token_semantics, input_cost_usd
                         FROM proxy_request_logs WHERE request_id = ?1",
                        [&id],
                        |row| {
                            Ok((
                                row.get::<_, u32>(0)?,
                                row.get::<_, i64>(1)?,
                                row.get::<_, String>(2)?,
                            ))
                        },
                    )
                    .optional()?;
                if let Some(row) = row {
                    return Ok::<_, rusqlite::Error>(row);
                }
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await??;
        assert_eq!(row.0, expected_stored_input, "{app_type} {protocol:?}");
        assert_eq!(row.1, expected_sem, "{app_type} {protocol:?}");
        assert_eq!(row.2, expected_input_cost, "{app_type} {protocol:?}");
    }

    // Verify codex_session dedup skips inserting duplicate when proxy row has total input.
    {
        let conn = db.conn.lock().unwrap();
        let now = chrono::Utc::now().timestamp();
        let codex_dedup = DedupKey {
            app_type: "codex",
            model: "gpt-6.2-sol",
            input_tokens: 58571,
            output_tokens: 304,
            cache_read_tokens: 52480,
            cache_creation_tokens: 0,
            created_at: now,
        };
        assert!(should_skip_session_insert(
            &conn,
            "codex_session:test-1",
            &codex_dedup
        )?);
        let converted_dedup = DedupKey {
            app_type: "codex",
            model: "gpt-6.2-sol",
            input_tokens: 150,
            output_tokens: 20,
            cache_read_tokens: 100,
            cache_creation_tokens: 0,
            created_at: now,
        };
        assert!(should_skip_session_insert(
            &conn,
            "codex_session:test-2",
            &converted_dedup
        )?);
    }

    // Unobserved stream failure (502 Failed) writes a failed error row; unobserved Cancelled (499) does not.
    let failed_trace = store.begin("codex", "grp", "Grp", "ordered", Instant::now());
    let failed_id = failed_trace.id.clone();
    let mut failed_obs = StreamObservation {
        observer: Observer::default(),
        trace: failed_trace,
        collector: Collector::new(Protocol::Responses),
        job: Some(Job {
            scope: None,
            classification: None,
            app_type: "codex",
            db: db.clone(),
            request_id: failed_id.clone(),
            provider_id: "synthetic-provider".into(),
            request_model: "gpt-6.2-sol".into(),
            session_id: None,
            usage: Default::default(),
            latency_ms: 0,
            status: 200,
            streaming: true,
            error_message: None,
        }),
        started: Instant::now(),
        upstream_status: 200,
        finished: false,
    };
    failed_obs.finish(502, trace::State::Failed);

    let failed_row = tokio::time::timeout(Duration::from_secs(3), async {
        loop {
            let row = db
                .conn
                .lock()
                .unwrap()
                .query_row(
                    "SELECT status_code, error_message FROM proxy_request_logs WHERE request_id = ?1",
                    [&failed_id],
                    |row| Ok((row.get::<_, u16>(0)?, row.get::<_, Option<String>>(1)?)),
                )
                .optional()?;
            if let Some(row) = row {
                return Ok::<_, rusqlite::Error>(row);
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await??;
    assert_eq!(failed_row.0, 502);
    assert_eq!(
        failed_row.1.as_deref(),
        Some("routing_upstream_stream_failed (502)")
    );

    let cancelled_trace = store.begin("codex", "grp", "Grp", "ordered", Instant::now());
    let cancelled_id = cancelled_trace.id.clone();
    let mut cancelled_obs = StreamObservation {
        observer: Observer::default(),
        trace: cancelled_trace,
        collector: Collector::new(Protocol::Responses),
        job: Some(Job {
            scope: None,
            classification: None,
            app_type: "codex",
            db: db.clone(),
            request_id: cancelled_id.clone(),
            provider_id: "synthetic-provider".into(),
            request_model: "gpt-6.2-sol".into(),
            session_id: None,
            usage: Default::default(),
            latency_ms: 0,
            status: 200,
            streaming: true,
            error_message: None,
        }),
        started: Instant::now(),
        upstream_status: 200,
        finished: false,
    };
    cancelled_obs.finish(499, trace::State::Cancelled);
    tokio::time::sleep(Duration::from_millis(50)).await;
    let cancelled_row: Option<u16> = db
        .conn
        .lock()
        .unwrap()
        .query_row(
            "SELECT status_code FROM proxy_request_logs WHERE request_id = ?1",
            [&cancelled_id],
            |row| row.get(0),
        )
        .optional()?;
    assert_eq!(cancelled_row, None);

    Ok(())
}

#[test]
fn compaction_opaque_reasoning_stripper_covers_all_four_protocols_and_keeps_non_reasoning_opaque() {
    // 1. Anthropic: strips signed thinking & redacted_thinking, keeps text/tool_use
    let anthropic = json!({
        "model": "compact-model",
        "messages": [
            {"role": "user", "content": "Work on task"},
            {"role": "assistant", "content": [
                {"type": "thinking", "thinking": "secret", "signature": "sig-123"},
                {"type": "redacted_thinking", "data": "opaque"},
                {"type": "text", "text": "Done"}
            ]},
            {"role": "assistant", "content": [
                {"type": "redacted_thinking", "data": "only-redacted"}
            ]}
        ]
    });
    assert!(opaque_continuation(Protocol::Anthropic, &anthropic));
    assert!(opaque_is_strippable_reasoning(
        Protocol::Anthropic,
        &anthropic
    ));
    let stripped: Value = serde_json::from_slice(
        &strip_foreign_opaque_reasoning(
            Protocol::Anthropic,
            &serde_json::to_vec(&anthropic).unwrap(),
        )
        .expect("anthropic stripped"),
    )
    .unwrap();
    assert!(!opaque_continuation(Protocol::Anthropic, &stripped));
    assert_eq!(
        stripped["messages"][1]["content"].as_array().unwrap().len(),
        1
    );
    assert_eq!(stripped["messages"][1]["content"][0]["text"], "Done");
    assert_eq!(
        stripped["messages"][2]["content"].as_array().unwrap().len(),
        1
    );

    // 2. Chat: strips sealed reasoning_details, thoughtSignature, and google.thought_signature
    let chat = json!({
        "model": "compact-model",
        "messages": [
            {"role": "user", "content": "Work on task"},
            {
                "role": "assistant",
                "content": [{"type": "text", "text": "Answer", "thoughtSignature": "sig-part"}],
                "reasoning_details": [{"type": "reasoning.encrypted", "data": "enc"}],
                "tool_calls": [{
                    "id": "call_1",
                    "type": "function",
                    "function": {"name": "read", "arguments": "{}"},
                    "extra_content": {"google": {"thought_signature": "sig-tool"}}
                }]
            }
        ]
    });
    assert!(opaque_continuation(Protocol::Chat, &chat));
    assert!(opaque_is_strippable_reasoning(Protocol::Chat, &chat));
    let stripped: Value = serde_json::from_slice(
        &strip_foreign_opaque_reasoning(Protocol::Chat, &serde_json::to_vec(&chat).unwrap())
            .expect("chat stripped"),
    )
    .unwrap();
    assert!(!opaque_continuation(Protocol::Chat, &stripped));
    assert!(stripped["messages"][1].get("reasoning_details").is_none());
    assert!(stripped["messages"][1]["content"][0]
        .get("thoughtSignature")
        .is_none());
    assert!(
        stripped["messages"][1]["tool_calls"][0]["extra_content"]["google"]
            .get("thought_signature")
            .is_none()
    );

    // 3. Gemini: strips thought parts & thoughtSignature, rejects cachedContent / id-less functionResponse
    let gemini = json!({
        "contents": [
            {"role": "user", "parts": [{"text": "Work on task"}]},
            {"role": "model", "parts": [
                {"thought": true, "text": "internal", "thoughtSignature": "sig-1"},
                {"text": "Final answer", "thoughtSignature": "sig-2"}
            ]}
        ]
    });
    assert!(opaque_continuation(Protocol::Gemini, &gemini));
    assert!(opaque_is_strippable_reasoning(Protocol::Gemini, &gemini));
    let stripped: Value = serde_json::from_slice(
        &strip_foreign_opaque_reasoning(Protocol::Gemini, &serde_json::to_vec(&gemini).unwrap())
            .expect("gemini stripped"),
    )
    .unwrap();
    assert!(!opaque_continuation(Protocol::Gemini, &stripped));
    assert_eq!(
        stripped["contents"][1]["parts"].as_array().unwrap().len(),
        1
    );
    assert_eq!(stripped["contents"][1]["parts"][0]["text"], "Final answer");

    let cached_gemini = json!({"cachedContent": "cachedContents/123", "contents": []});
    assert!(!opaque_is_strippable_reasoning(
        Protocol::Gemini,
        &cached_gemini
    ));
    let idless_gemini = json!({"contents": [{"role": "user", "parts": [{"functionResponse": {"name": "f", "response": {}}}]}]});
    assert!(!opaque_is_strippable_reasoning(
        Protocol::Gemini,
        &idless_gemini
    ));
}

#[test]
fn conversion_failure_reason_reports_static_missing_protocol_string_paths() {
    use super::super::ProxyError;
    assert_eq!(
        conversion_failure_reason(&ProxyError::InvalidRequest(
            "Missing protocol string".into()
        )),
        "missing_protocol_string"
    );
    for (message, expected) in [
        (
            "Missing protocol string: tools.type",
            "missing_protocol_string:tools.type",
        ),
        (
            "Missing protocol string: tools.function.name",
            "missing_protocol_string:tools.function.name",
        ),
        (
            "Missing protocol string: input.tool_search_output.call_id",
            "missing_protocol_string:input.tool_search_output.call_id",
        ),
        (
            "Missing protocol string: tool_choice.function.name",
            "missing_protocol_string:tool_choice.function.name",
        ),
        (
            "Missing protocol string: format.type",
            "missing_protocol_string:format.type",
        ),
        ("Missing protocol string: synthetic-private-value", "other"),
    ] {
        assert_eq!(
            conversion_failure_reason(&ProxyError::InvalidRequest(message.into())),
            expected
        );
    }
}

#[tokio::test]
#[serial_test::serial]
async fn pinned_fallback_chat_recovers_native_responses_after_cooldown_and_keeps_fallback_on_502(
) -> Result<(), Box<dyn std::error::Error>> {
    struct SecurityRuntimeRestore(crate::proxy::security::SecurityRuntimeConfig);
    impl Drop for SecurityRuntimeRestore {
        fn drop(&mut self) {
            crate::proxy::security::runtime::set_security_runtime_for_test(self.0.clone());
        }
    }
    let _security =
        SecurityRuntimeRestore((*crate::proxy::security::get_security_runtime()).clone());
    crate::proxy::security::runtime::set_security_runtime_for_test(Default::default());
    use crate::{
        database::Database,
        proxy::{server::ProxyServer, ProxyConfig},
    };
    use axum::{response::IntoResponse, routing::post, Json, Router};
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

    let responses_calls = Arc::new(AtomicUsize::new(0));
    let chat_calls = Arc::new(AtomicUsize::new(0));
    let responses_fail = Arc::new(AtomicBool::new(true));
    let (rc, cc, rf) = (
        responses_calls.clone(),
        chat_calls.clone(),
        responses_fail.clone(),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let address = listener.local_addr()?;
    let task = tokio::spawn(async move {
        let app = Router::new()
            .route(
                "/v1/responses",
                post(move |Json(_body): Json<Value>| {
                    rc.fetch_add(1, Ordering::SeqCst);
                    let fail = rf.load(Ordering::SeqCst);
                    async move {
                        if fail {
                            return (
                                StatusCode::BAD_GATEWAY,
                                Json(json!({"error":{"message":"synthetic upstream 502"}})),
                            )
                                .into_response();
                        }
                        Json(json!({
                            "id": "resp-native",
                            "model": "exact-model",
                            "status": "completed",
                            "output": [{
                                "type": "message",
                                "role": "assistant",
                                "content": [{"type": "output_text", "text": "native-ok"}]
                            }]
                        }))
                        .into_response()
                    }
                }),
            )
            .route(
                "/v1/chat/completions",
                post(move |Json(_body): Json<Value>| {
                    cc.fetch_add(1, Ordering::SeqCst);
                    async move {
                        Json(json!({
                            "id": "chat-fallback",
                            "object": "chat.completion",
                            "model": "exact-model",
                            "choices": [{
                                "index": 0,
                                "message": {"role": "assistant", "content": "chat-ok"},
                                "finish_reason": "stop"
                            }]
                        }))
                        .into_response()
                    }
                }),
            );
        let _ = axum::serve(listener, app).await;
    });

    let group: RoutingGroup = serde_json::from_value(json!({
        "id": "recover-proto", "name": "Synthetic recover", "revision": 0, "enabled": false,
        "affinity": "strict",
        "members": [{"id": "one", "providerId": "fixture", "modelId": "exact-model"}],
        "defaultMemberId": "one", "fallbackMemberIds": [],
        "intentRecognitionEnabled": false, "classifierTarget": null,
        "classificationBudgetMs": 2000, "rules": []
    }))?;
    let make_upstream = |format: &str| {
        let mut provider = crate::provider::Provider::with_id(
            "fixture".into(),
            "Synthetic upstream".into(),
            json!({
                "base_url": format!("http://{address}/v1"),
                "api_key": "synthetic-key"
            }),
            None,
        );
        provider.meta = Some(crate::provider::ProviderMeta {
            api_format: Some(format.into()),
            ..Default::default()
        });
        provider
    };
    let native_scheduling = Arc::new(scheduling::Scheduling::new(false));
    let chat_scheduling = Arc::new(scheduling::Scheduling::new(false));
    let targets = vec![
        Target {
            fixed_effort: None,
            provider_id: "fixture".into(),
            model: "exact-model".into(),
            upstream: Some(make_upstream("openai_responses")),
            effort: Default::default(),
            url: format!("http://{address}/v1/responses")
                .parse()
                .expect("fixture URL"),
            headers: Default::default(),
            official: false,
            credentials: None,
            scheduling: native_scheduling.clone(),
        },
        Target {
            fixed_effort: None,
            provider_id: "fixture".into(),
            model: "exact-model".into(),
            upstream: Some(make_upstream("openai_chat")),
            effort: Default::default(),
            url: format!("http://{address}/v1/chat/completions")
                .parse()
                .expect("fixture URL"),
            headers: Default::default(),
            official: false,
            credentials: None,
            scheduling: chat_scheduling,
        },
    ];
    let runtime = Arc::new(Runtime::default());
    let token = runtime.install(
        Session {
            group: group.clone(),
            targets,
            classifier: None,
            client: reqwest::Client::builder().no_proxy().build()?,
            created: Instant::now(),
            bindings: Arc::default(),
        },
        None,
    )?;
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
    let url = format!("http://127.0.0.1:{}/intent/v1/responses", info.port);
    let client = reqwest::Client::builder().no_proxy().build()?;
    let send = |body: Value| {
        let client = client.clone();
        let url = url.clone();
        let token = token.clone();
        async move {
            client
                .post(&url)
                .bearer_auth(&token)
                .header("session_id", "synthetic-session-recover")
                .json(&body)
                .send()
                .await
        }
    };

    // 1. Native Responses 502 -> falls back to Chat (200) and pins session to Chat.
    let r1 = send(json!({"model": group.alias(), "input": [{"type":"message","role":"user","content":"turn 1"}]})).await?;
    assert_eq!(r1.status(), StatusCode::OK);
    assert_eq!(responses_calls.load(Ordering::SeqCst), 1);
    assert_eq!(chat_calls.load(Ordering::SeqCst), 1);

    // 2. While Responses is still cooling, stays on Chat without retrying Responses.
    let r2 = send(json!({"model": group.alias(), "input": [{"type":"message","role":"user","content":"turn 2"}]})).await?;
    assert_eq!(r2.status(), StatusCode::OK);
    assert_eq!(responses_calls.load(Ordering::SeqCst), 1);
    assert_eq!(chat_calls.load(Ordering::SeqCst), 2);

    // 3. Cooldown expires, Responses still returns 502 -> retries Responses once, falls back to Chat (200).
    native_scheduling.succeeded();
    let r3 = send(json!({"model": group.alias(), "input": [{"type":"message","role":"user","content":"turn 3"}]})).await?;
    assert_eq!(r3.status(), StatusCode::OK);
    assert_eq!(responses_calls.load(Ordering::SeqCst), 2);
    assert_eq!(chat_calls.load(Ordering::SeqCst), 3);

    // 4. Mid-tool-loop (ends with function_call_output): stays on Chat even when Responses is not cooling.
    native_scheduling.succeeded();
    let r4 = send(json!({
        "model": group.alias(),
        "input": [
            {"type":"message","role":"user","content":"turn 3"},
            {"type":"function_call","call_id":"call-1","name":"echo","arguments":"{}"},
            {"type":"function_call_output","call_id":"call-1","output":"ok"}
        ]
    }))
    .await?;
    assert_eq!(r4.status(), StatusCode::OK);
    assert_eq!(responses_calls.load(Ordering::SeqCst), 2);
    assert_eq!(chat_calls.load(Ordering::SeqCst), 4);

    // 5. Cooldown expires and Responses is healthy again -> recovers to native Responses on a new user turn.
    responses_fail.store(false, Ordering::SeqCst);
    let r5 = send(json!({"model": group.alias(), "input": [{"type":"message","role":"user","content":"turn 5"}]})).await?;
    assert_eq!(r5.status(), StatusCode::OK);
    assert_eq!(responses_calls.load(Ordering::SeqCst), 3);
    assert_eq!(chat_calls.load(Ordering::SeqCst), 4);

    // 6. Next turn remains on native Responses (no more Chat fallback).
    let r6 = send(json!({"model": group.alias(), "input": [{"type":"message","role":"user","content":"turn 6"}]})).await?;
    assert_eq!(r6.status(), StatusCode::OK);
    assert_eq!(responses_calls.load(Ordering::SeqCst), 4);
    assert_eq!(chat_calls.load(Ordering::SeqCst), 4);

    server.stop().await?;
    task.abort();
    Ok(())
}

//! Codex Responses replay follows Magpie's upstream validation and affinity.
use super::*;
use crate::{
    database::Database,
    proxy::{server::ProxyServer, ProxyConfig},
};
use axum::{response::IntoResponse, routing::post, Json, Router};
use std::sync::Mutex;

#[tokio::test]
#[serial_test::serial]
async fn codex_rule_groups_classify_new_turns_and_keep_opaque_continuations_bound(
) -> Result<(), Box<dyn std::error::Error>> {
    use crate::proxy::security;
    struct RestoreSecurity(security::SecurityRuntimeConfig);
    impl Drop for RestoreSecurity {
        fn drop(&mut self) {
            security::runtime::set_security_runtime_for_test(self.0.clone());
        }
    }
    let _security = RestoreSecurity((*security::get_security_runtime()).clone());
    security::runtime::set_security_runtime_for_test(Default::default());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let address = listener.local_addr()?;
    let seen = Arc::new(Mutex::new(Vec::new()));
    let classified = seen.clone();
    let task = tokio::spawn(async move {
        let _ = axum::serve(
            listener,
            Router::new()
                .route(
                    "/v1/chat/completions",
                    post(move |Json(body): Json<Value>| {
                        let classified = classified.clone();
                        async move {
                            let request: Value = serde_json::from_str(
                                body["messages"][1]["content"]
                                    .as_str()
                                    .expect("classifier payload"),
                            )
                            .expect("classifier JSON");
                            let intent = match request["text"].as_str().expect("user text") {
                                "Synthetic translation" => "translate",
                                "Synthetic arithmetic" => "calculate",
                                "Synthetic lookup" => "lookup",
                                _ => panic!("classifier should see only the new user turn"),
                            };
                            classified
                                .lock()
                                .expect("fixture observations")
                                .push(intent);
                            Json(json!({"choices":[{"finish_reason":"stop","message":{
                                "content":json!({"intentId":intent}).to_string(),
                                "tool_calls":null,"function_call":null
                            }}]}))
                        }
                    }),
                )
                .route(
                    "/responses",
                    post(|Json(body): Json<Value>| async move {
                        let model = &body["model"];
                        if body["previous_response_id"].is_null() && model == "arithmetic-model" {
                            let items = body["input"]
                                .as_array()
                                .expect("forwarded Responses history");
                            assert_eq!(
                                items.get(3).and_then(|item| item["output"].as_str()),
                                Some("Synthetic browser URL")
                            );
                            assert_eq!(
                                items.get(4).and_then(|item| item["output"].as_str()),
                                Some("Synthetic page text")
                            );
                        }
                        Json(json!({
                            "id":format!("synthetic-{}",model.as_str().expect("model")),
                            "model":model,"status":"completed","output":[]
                        }))
                    }),
                ),
        )
        .await;
    });
    let group: RoutingGroup = serde_json::from_value(json!({
        "id":"synthetic-intents","name":"Synthetic intents","revision":0,"client":"codex","enabled":false,
        "members":[
            {"id":"primary","providerId":"fixture","modelId":"default-model"},
            {"id":"translate","providerId":"fixture","modelId":"translation-model"},
            {"id":"calculate","providerId":"fixture","modelId":"arithmetic-model"}
        ],
        "defaultMemberId":"primary","fallbackMemberIds":["translate","calculate"],
        "intentRecognitionEnabled":true,
        "classifierTarget":{"providerId":"classifier","modelId":"synthetic-classifier"},"classificationBudgetMs":5000,
        "rules":[
            {"id":"translate","name":"Translation","description":"Translation requests","enabled":true,"targetMemberId":"translate"},
            {"id":"calculate","name":"Arithmetic","description":"Arithmetic requests","enabled":true,"targetMemberId":"calculate"},
            {"id":"lookup","name":"Lookup","description":"Lookup requests","enabled":true,"targetMemberId":"primary"}
        ],
        "affinity":"session"
    }))?;
    let classifier = crate::provider::Provider::with_id(
        "classifier".into(),
        "Synthetic classifier".into(),
        json!({
            "apiFormat":"openai_chat","auth":{"OPENAI_API_KEY":"synthetic-key"},
            "config":format!("model_provider = \"fixture\"\n[model_providers.fixture]\nbase_url = \"http://{address}/v1\"\nwire_api = \"chat\"")
        }),
        None,
    );
    let url: reqwest::Url = format!("http://{address}/responses").parse()?;
    let targets = group
        .members
        .iter()
        .map(|member| Target {
            provider_id: member.provider_id.clone(),
            model: member.model_id.clone(),
            fixed_effort: None,
            upstream: None,
            effort: Default::default(),
            url: url.clone(),
            headers: Default::default(),
            official: false,
            credentials: None,
            scheduling: Arc::default(),
        })
        .collect();
    let runtime = Arc::new(Runtime::default());
    let client = reqwest::Client::builder().no_proxy().build()?;
    let token = runtime.install(
        Session {
            group,
            targets,
            classifier: Some(classifier),
            client: client.clone(),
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
    .with_intent_runtime(runtime.clone());
    let info = server.start().await?;
    let url = format!("http://127.0.0.1:{}/intent/v1/responses", info.port);
    let history = [
        json!({"role":"user","content":"Synthetic translation"}),
        json!({"type":"reasoning","id":"synthetic-summary","status":"completed","summary":[{"type":"summary_text","text":"Synthetic historical summary"}],"encrypted_content":null}),
        json!({"role":"assistant","content":[{"type":"output_text","text":"Synthetic historical reply"}]}),
    ];
    let mut arithmetic = history.to_vec();
    arithmetic.extend([
        json!({"type":"function_call_output","namespace":"agent","name":"codex_apps_open_page","output":"Synthetic browser URL"}),
        json!({"type":"function_call_output","namespace":"agent","name":"codex_apps_selected_page_part_1_of_1","output":"Synthetic page text"}),
        json!({"role":"user","content":[{"type":"input_text","text":"Synthetic arithmetic"}]}),
    ]);
    for (mut body, expected, step) in [
        (
            json!({"input":"Synthetic translation"}),
            "translation-model",
            trace::Kind::Rule,
        ),
        (
            json!({"input":arithmetic}),
            "arithmetic-model",
            trace::Kind::Rule,
        ),
        (
            json!({"input":"Synthetic lookup","previous_response_id":"synthetic-arithmetic-model"}),
            "arithmetic-model",
            trace::Kind::Pinned,
        ),
    ] {
        body["model"] = json!("vary-auto/synthetic-intents");
        let response = client
            .post(&url)
            .bearer_auth(&token)
            .header("session-id", "synthetic-classifier-session")
            .json(&body)
            .send()
            .await?;
        let status = response.status();
        let reply: Value = response.json().await?;
        assert_eq!(status, StatusCode::OK, "expected {expected}: {reply}");
        assert_eq!(reply["model"], expected);
        assert!(runtime.traces.snapshot()[0]
            .steps
            .iter()
            .any(|entry| entry.kind == step));
    }
    assert_eq!(
        *seen.lock().map_err(|_| "fixture observations")?,
        ["translate", "calculate"]
    );
    server.stop().await?;
    task.abort();
    Ok(())
}

#[tokio::test]
#[serial_test::serial]
async fn codex_new_conversations_forward_optional_and_unobserved_state_intact(
) -> Result<(), Box<dyn std::error::Error>> {
    crate::proxy::security::runtime::ensure_security_runtime_for_test();
    let seen = Arc::new(Mutex::new(Vec::<Value>::new()));
    let captured = seen.clone();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let address = listener.local_addr()?;
    let task = tokio::spawn(async move {
        let _ = axum::serve(listener, Router::new().route("/responses", post(move |Json(body): Json<Value>| {
            let captured = captured.clone();
            async move {
                if let Ok(mut seen) = captured.lock() { seen.push(body.clone()); }
                let sealed = body["input"].as_array().is_some_and(|items| items.iter().any(|item| matches!(item["type"].as_str(), Some("reasoning" | "compaction"))));
                if body["synthetic_recovery"] == true && sealed {
                    return (StatusCode::BAD_REQUEST, Json(json!({"error":{"code":"invalid_encrypted_content"}}))).into_response();
                }
                if body["synthetic_unrelated_error"] == true {
                    return (StatusCode::CONFLICT, Json(json!({"error":{"code":"synthetic_conflict"}}))).into_response();
                }
                Json(json!({"id":"synthetic-response","model":"synthetic-model","status":"completed","output":[]})).into_response()
            }
        }))).await;
    });
    let runtime = Arc::new(Runtime::default());
    let client = reqwest::Client::builder().no_proxy().build()?;
    let group: RoutingGroup = serde_json::from_value(json!({
        "id":"synthetic-replay","name":"Synthetic replay","revision":0,"client":"codex","enabled":false,
        "members":[{"id":"one","providerId":"synthetic-provider","modelId":"synthetic-model"}],
        "defaultMemberId":"one","fallbackMemberIds":[],"intentRecognitionEnabled":false,
        "classifierTarget":null,"classificationBudgetMs":2000,"rules":[]
    }))?;
    let session = Session {
        group,
        targets: vec![Target {
            provider_id: "synthetic-provider".into(),
            model: "synthetic-model".into(),
            url: format!("http://{address}/responses").parse()?,
            headers: Default::default(),
            upstream: None,
            official: false,
            credentials: None,
            effort: Default::default(),
            fixed_effort: None,
            scheduling: Arc::default(),
        }],
        classifier: None,
        client: client.clone(),
        created: Instant::now(),
        bindings: Arc::default(),
    };
    let token = runtime
        .install(session, None)
        .map_err(|_| "synthetic session failed")?;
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
    let cases = [
        json!({"input":[{"type":"message","role":"user","content":"hello","encrypted_content":null}]}),
        json!({"input":[{"type":"reasoning","id":"synthetic-empty-reasoning","summary":[],"content":null,"encrypted_content":null},{"role":"user","content":"hello"}]}),
        json!({"previous_response_id":"synthetic-unobserved-response","input":"hello"}),
        json!({"input":[{"type":"function_call","id":"synthetic-call-item","call_id":"synthetic-call","name":"synthetic","arguments":"{}"},{"type":"function_call_output","call_id":"synthetic-call","output":"synthetic"},{"role":"user","content":"hello"}]}),
        json!({"input":[{"type":"reasoning","encrypted_content":"synthetic-unobserved-seal","summary":[]},{"type":"item_reference","id":"synthetic-unobserved-item"},{"role":"user","content":"hello"}]}),
    ];
    for (index, mut body) in cases.into_iter().enumerate() {
        body["model"] = json!("vary-auto/synthetic-replay");
        // Exercise both a completely new named session and clients without headers.
        for named in [false, true] {
            let mut request = client.post(&url).bearer_auth(&token).json(&body);
            if named {
                request = request.header("session-id", format!("synthetic-fresh-{index}"));
            }
            let response = request.send().await?;
            assert_eq!(
                response.status(),
                StatusCode::OK,
                "case {index}, named={named}"
            );
            let _: Value = response.json().await?;
            let mut expected = body.clone();
            expected["model"] = json!("synthetic-model");
            let observed = seen
                .lock()
                .map_err(|_| "synthetic capture poisoned")?
                .last()
                .cloned()
                .ok_or("synthetic capture missing")?;
            assert!(
                observed
                    .get("prompt_cache_key")
                    .and_then(Value::as_str)
                    .is_some_and(|key| key.len() == 36),
                "case {index}, named={named}"
            );
            let mut observed_without_cache_key = observed;
            observed_without_cache_key
                .as_object_mut()
                .ok_or("synthetic captured body must be an object")?
                .remove("prompt_cache_key");
            assert_eq!(
                observed_without_cache_key, expected,
                "case {index}, named={named}"
            );
        }
    }
    let before = seen.lock().map_err(|_| "synthetic capture poisoned")?.len();
    let recovery_body = json!({"model":"vary-auto/synthetic-replay","synthetic_recovery":true,"vendor_extension":{"keep":true},"input":[
        {"type":"reasoning","encrypted_content":"synthetic-reasoning-seal"},
        {"type":"compaction","encrypted_content":"synthetic-compaction-seal"},
        {"type":"message","role":"user","content":"hello","encrypted_content":"synthetic-message-seal"}
    ]});
    let response = client
        .post(&url)
        .bearer_auth(&token)
        .header("session-id", "synthetic-recovery-session")
        .json(&recovery_body)
        .send()
        .await?;
    assert_eq!(response.status(), StatusCode::OK);
    let _: Value = response.json().await?;
    {
        let seen = seen.lock().map_err(|_| "synthetic capture poisoned")?;
        assert_eq!(
            seen.len(),
            before + 3,
            "two bounded retries at the same upstream"
        );
        assert_eq!(seen[before]["input"], recovery_body["input"]);
        assert_eq!(seen[before + 1]["input"].as_array().map(Vec::len), Some(2));
        assert_eq!(seen[before + 1]["input"][0]["type"], "compaction");
        assert_eq!(
            seen[before + 2]["input"],
            json!([{"type":"message","role":"user","content":"hello"}])
        );
        for body in &seen[before..] {
            assert_eq!(body["model"], "synthetic-model");
            assert_eq!(body["vendor_extension"], recovery_body["vendor_extension"]);
        }
    }
    let unrelated = client.post(&url).bearer_auth(&token).json(&json!({"model":"vary-auto/synthetic-replay","synthetic_unrelated_error":true,"input":[{"type":"reasoning","encrypted_content":"synthetic-other-seal"}]})).send().await?;
    assert_eq!(unrelated.status(), StatusCode::CONFLICT);
    assert_eq!(
        seen.lock().map_err(|_| "synthetic capture poisoned")?.len(),
        before + 4,
        "unrelated conflicts must not trigger replay"
    );
    let count = seen.lock().map_err(|_| "synthetic capture poisoned")?.len();
    let unauthorized = client
        .post(&url)
        .bearer_auth("synthetic-wrong-token")
        .json(&json!({"model":"vary-auto/synthetic-replay","input":"hello"}))
        .send()
        .await?;
    assert_eq!(unauthorized.status(), StatusCode::UNAUTHORIZED);
    assert_eq!(
        seen.lock().map_err(|_| "synthetic capture poisoned")?.len(),
        count
    );
    server.stop().await?;
    task.abort();
    Ok(())
}

#[test]
fn codex_replay_scope_discovers_known_owner_among_unobserved_items(
) -> Result<(), Box<dyn std::error::Error>> {
    let scopes = scopes::Conversations::default();
    let session = replay_scope_session()?;
    let initial = json!({"input":[{"type":"reasoning","summary":[]}]});
    let first = scopes.acquire_durable_with_policy(
        "local-codex",
        &session,
        None,
        &initial,
        None,
        scopes::HistoryPolicy::ResponsesReplay,
    )?;
    {
        let mut bindings = first
            .bindings
            .lock()
            .map_err(|_| "synthetic state poisoned")?;
        bindings.observe(&json!({"id":"synthetic-owned-response","output":[{"type":"message","id":"synthetic-owned-message","encrypted_content":"synthetic-owned-seal"}]}), 1);
    }
    let replay = json!({"previous_response_id":"synthetic-owned-response","input":[{"type":"function_call_output","call_id":"synthetic-new-call","output":"synthetic"}]});
    let restored = scopes.acquire_durable_with_policy(
        "local-codex",
        &session,
        None,
        &replay,
        None,
        scopes::HistoryPolicy::ResponsesReplay,
    )?;
    assert!(Arc::ptr_eq(&first, &restored));
    assert_eq!(
        restored
            .bindings
            .lock()
            .map_err(|_| "synthetic state poisoned")?
            .resolve_replay(&replay, None),
        Ok(Some(1))
    );
    let ordinary = json!({"input":[{"type":"message","id":"synthetic-owned-message","encrypted_content":"synthetic-owned-seal","role":"assistant","content":"synthetic"}]});
    let ordinary_scope = scopes.acquire_durable_with_policy(
        "local-codex",
        &session,
        None,
        &ordinary,
        None,
        scopes::HistoryPolicy::ResponsesReplay,
    )?;
    assert!(Arc::ptr_eq(&first, &ordinary_scope));
    assert_eq!(
        ordinary_scope
            .bindings
            .lock()
            .map_err(|_| "synthetic state poisoned")?
            .resolve_replay(&ordinary, None),
        Ok(Some(1))
    );
    Ok(())
}

#[tokio::test]
async fn codex_replay_restores_remaining_affinity_after_destination_set_changes(
) -> Result<(), Box<dyn std::error::Error>> {
    let dir = tempfile::tempdir()?;
    let store =
        continuation::Store::load(dir.path().join("state.json"), dir.path().join("state.key"))
            .await?;
    let session = replay_scope_session()?;
    let scopes = scopes::Conversations::default();
    let first = scopes.acquire_durable_with_policy(
        "local-codex",
        &session,
        Some("synthetic-thread"),
        &json!({"input":"hello"}),
        Some(store.clone()),
        scopes::HistoryPolicy::ResponsesReplay,
    )?;
    {
        let mut bindings = first.bindings.lock().unwrap();
        bindings.bind_session("synthetic-thread", 0);
        bindings.observe(&json!({"id":"synthetic-owned-response"}), 0);
    }
    store.flush().await?;
    let mut next = replay_scope_session()?;
    let mut added = next.targets[0].clone();
    added.provider_id = "synthetic-added-provider".into();
    next.targets.insert(0, added);
    let body = json!({"previous_response_id":"synthetic-owned-response","input":[{"type":"reasoning","summary":[]}]});
    let restored = scopes::Conversations::default().acquire_durable_with_policy(
        "local-codex",
        &next,
        Some("synthetic-thread"),
        &body,
        Some(store.clone()),
        scopes::HistoryPolicy::ResponsesReplay,
    )?;
    assert_eq!(
        restored
            .bindings
            .lock()
            .unwrap()
            .resolve_replay(&body, Some("synthetic-thread")),
        Ok(Some(1))
    );
    next.targets.pop();
    let removed = scopes::Conversations::default().acquire_durable_with_policy(
        "local-codex",
        &next,
        Some("synthetic-thread"),
        &body,
        Some(store),
        scopes::HistoryPolicy::ResponsesReplay,
    )?;
    assert_eq!(
        removed
            .bindings
            .lock()
            .unwrap()
            .resolve_replay(&body, Some("synthetic-thread")),
        Ok(None)
    );
    Ok(())
}

fn replay_scope_session() -> Result<Session, Box<dyn std::error::Error>> {
    Ok(Session {
        group: serde_json::from_value(json!({
            "id":"synthetic-replay","name":"Synthetic replay","revision":0,"client":"codex","enabled":false,
            "members":[],"defaultMemberId":"one","fallbackMemberIds":[],"intentRecognitionEnabled":false,
            "classifierTarget":null,"classificationBudgetMs":2000,"rules":[]
        }))?,
        targets: vec![Target {
            provider_id: "synthetic-provider".into(),
            model: "synthetic-model".into(),
            url: "https://synthetic.invalid/responses".parse()?,
            headers: Default::default(),
            upstream: None,
            official: false,
            credentials: None,
            effort: Default::default(),
            fixed_effort: None,
            scheduling: Arc::default(),
        }],
        classifier: None,
        client: reqwest::Client::new(),
        created: Instant::now(),
        bindings: Arc::default(),
    })
}

async fn setup_smart_group_harness(
    address: std::net::SocketAddr,
) -> Result<
    (
        Arc<Runtime>,
        ProxyServer,
        String,
        crate::proxy::types::ProxyServerInfo,
        Arc<Database>,
    ),
    Box<dyn std::error::Error>,
> {
    use crate::services::agent_connections::Receipt;

    let group: RoutingGroup = serde_json::from_value(json!({
        "id": "smart-pinned",
        "name": "Smart pinned",
        "revision": 0,
        "client": "codex",
        "enabled": true,
        "template": "templateSmart",
        "members": [
            {"id": "hard", "providerId": "p-hard", "modelId": "hard-model"},
            {"id": "easy", "providerId": "p-easy", "modelId": "easy-model"},
            {"id": "fallback", "providerId": "p-fallback", "modelId": "fallback-model"}
        ],
        "defaultMemberId": "hard",
        "fallbackMemberIds": ["easy", "fallback"],
        "intentRecognitionEnabled": true,
        "classifierTarget": {"providerId": "classifier", "modelId": "synthetic-classifier"},
        "classificationBudgetMs": 5000,
        "rules": [
            {
                "id": "compact",
                "name": "Compaction",
                "description": "",
                "enabled": true,
                "targetMemberId": "hard",
                "conditions": {"compact": true}
            },
            {
                "id": "hard",
                "name": "Hard task",
                "description": "Hard tasks",
                "enabled": true,
                "targetMemberId": "hard",
                "fallbackMemberIds": ["fallback"]
            },
            {
                "id": "easy",
                "name": "Easy task",
                "description": "Easy tasks",
                "enabled": true,
                "targetMemberId": "easy",
                "fallbackMemberIds": ["fallback"]
            }
        ],
        "affinity": "turn"
    }))?;
    let classifier = crate::provider::Provider::with_id(
        "classifier".into(),
        "Synthetic classifier".into(),
        json!({
            "apiFormat": "openai_chat",
            "auth": {"OPENAI_API_KEY": "synthetic-key"},
            "config": format!("model_provider = \"fixture\"\n[model_providers.fixture]\nbase_url = \"http://{address}/classifier/v1\"\nwire_api = \"chat\"")
        }),
        None,
    );
    let target = |provider_id: &str,
                  model: &str,
                  path: &str,
                  format: &str|
     -> Result<Target, Box<dyn std::error::Error>> {
        let mut upstream = crate::provider::Provider::with_id(
            provider_id.into(),
            provider_id.into(),
            json!({
                "apiFormat": format,
                "auth": {"OPENAI_API_KEY": "synthetic-upstream"},
                "env": {
                    "ANTHROPIC_BASE_URL": format!("http://{address}/{path}"),
                    "ANTHROPIC_AUTH_TOKEN": "synthetic-upstream"
                },
                "config": format!("model_provider = \"fixture\"\n[model_providers.fixture]\nbase_url = \"http://{address}/{path}\"\nwire_api = \"responses\"")
            }),
            None,
        );
        upstream.meta = Some(crate::provider::ProviderMeta {
            api_format: Some(format.into()),
            ..Default::default()
        });
        Ok(Target {
            provider_id: provider_id.into(),
            model: model.into(),
            fixed_effort: None,
            upstream: Some(upstream),
            effort: Default::default(),
            url: format!("http://{address}/{path}/responses").parse()?,
            headers: http::HeaderMap::from_iter([(
                http::header::AUTHORIZATION,
                http::HeaderValue::from_static("Bearer synthetic-upstream"),
            )]),
            official: false,
            credentials: None,
            scheduling: Arc::default(),
        })
    };
    let targets = vec![
        target("p-hard", "hard-model", "hard", "openai_responses")?,
        target("p-easy", "easy-model", "easy", "openai_responses")?,
        target(
            "p-fallback",
            "fallback-model",
            "fallback",
            "openai_responses",
        )?,
    ];
    let alias = group.alias();
    let session = Session {
        group,
        targets,
        classifier: Some(classifier),
        client: reqwest::Client::builder().no_proxy().build()?,
        created: Instant::now(),
        bindings: Arc::default(),
    };
    let db = Arc::new(Database::memory()?);
    let runtime = Arc::new(Runtime::default());
    for app in ["claude", "workbuddy"] {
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
    let menu = Menu {
        token: "synthetic-menu-token".into(),
        models: Default::default(),
        default_model: Some(alias.clone()),
        omitted_entries: 0,
        context_settings: Default::default(),
        groups: HashMap::from([(alias.clone(), Arc::new(session))]),
    };
    runtime.set_menu(PublishedMenu::new(
        Arc::new(menu.clone()),
        db.routing_generation(),
    ))?;
    runtime.set_global(menu, db.routing_generation())?;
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
    Ok((runtime, server, alias, info, db))
}

#[tokio::test]
#[serial_test::serial]
async fn smart_group_pinned_continuations_keep_all_candidates_and_classification_for_codex_claude_workbuddy(
) -> Result<(), Box<dyn std::error::Error>> {
    use crate::proxy::security;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

    struct RestoreSecurity(security::SecurityRuntimeConfig);
    impl Drop for RestoreSecurity {
        fn drop(&mut self) {
            security::runtime::set_security_runtime_for_test(self.0.clone());
        }
    }
    let _security = RestoreSecurity((*security::get_security_runtime()).clone());
    security::runtime::set_security_runtime_for_test(Default::default());

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let address = listener.local_addr()?;
    let hard_hits = Arc::new(AtomicUsize::new(0));
    let easy_hits = Arc::new(AtomicUsize::new(0));
    let fallback_hits = Arc::new(AtomicUsize::new(0));
    let fail_hard = Arc::new(AtomicBool::new(false));
    let h_hits = hard_hits.clone();
    let e_hits = easy_hits.clone();
    let f_hits = fallback_hits.clone();
    let f_hard = fail_hard.clone();

    let task = tokio::spawn(async move {
        let app = Router::new()
            .route(
                "/classifier/v1/chat/completions",
                post(|| async move {
                    Json(json!({"choices":[{"finish_reason":"stop","message":{
                        "content": json!({"intentId":"hard"}).to_string(),
                        "tool_calls": null,
                        "function_call": null
                    }}]}))
                }),
            )
            .route(
                "/:seat/responses",
                post(
                    move |axum::extract::Path(seat): axum::extract::Path<String>,
                          Json(body): Json<Value>| {
                        let h_hits = h_hits.clone();
                        let e_hits = e_hits.clone();
                        let f_hits = f_hits.clone();
                        let f_hard = f_hard.clone();
                        async move {
                            match seat.as_str() {
                                "hard" => {
                                    h_hits.fetch_add(1, Ordering::SeqCst);
                                    if f_hard.load(Ordering::SeqCst) {
                                        return (
                                            StatusCode::INTERNAL_SERVER_ERROR,
                                            Json(json!({"error":{"message":"synthetic pinned failure"}})),
                                        )
                                            .into_response();
                                    }
                                    let is_tool_turn = body["input"]
                                        .as_array()
                                        .is_some_and(|items| {
                                            items.iter().any(|item| {
                                                item["role"] == "user"
                                                    && item.to_string().contains("CALL_TOOL")
                                            }) && !items.iter().any(|item| {
                                                item["type"] == "function_call_output"
                                            })
                                        });
                                    let output = if is_tool_turn {
                                        vec![json!({
                                            "type": "function_call",
                                            "id": "fc_synthetic",
                                            "call_id": "call_synthetic_1",
                                            "name": "lookup",
                                            "arguments": "{\"q\":\"x\"}"
                                        })]
                                    } else {
                                        vec![json!({
                                            "type": "message",
                                            "role": "assistant",
                                            "content": [{"type": "output_text", "text": "HARD_OK"}]
                                        })]
                                    };
                                    Json(json!({
                                        "id": "resp-hard-1",
                                        "object": "response",
                                        "model": body["model"],
                                        "status": "completed",
                                        "output": output
                                    }))
                                    .into_response()
                                }
                                "easy" => {
                                    e_hits.fetch_add(1, Ordering::SeqCst);
                                    Json(json!({
                                        "id": "resp-easy-1",
                                        "object": "response",
                                        "model": body["model"],
                                        "status": "completed",
                                        "output": []
                                    }))
                                    .into_response()
                                }
                                _ => {
                                    f_hits.fetch_add(1, Ordering::SeqCst);
                                    Json(json!({
                                        "id": "resp-fb-1",
                                        "object": "response",
                                        "model": body["model"],
                                        "status": "completed",
                                        "output": []
                                    }))
                                    .into_response()
                                }
                            }
                        }
                    },
                ),
            );
        let _ = axum::serve(listener, app).await;
    });

    let (runtime, server, alias, info, db) = setup_smart_group_harness(address).await?;
    let client = reqwest::Client::builder().no_proxy().build()?;
    let base = format!("http://127.0.0.1:{}", info.port);

    // 1. Codex: turn 1 classified hard, turn 2 pinned via previous_response_id.
    let codex_t1 = client
        .post(format!("{base}/intent/v1/responses"))
        .bearer_auth("synthetic-menu-token")
        .header("session-id", "codex-smart-conv")
        .json(&json!({"model": &alias, "input": "Design distributed lock"}))
        .send()
        .await?;
    assert_eq!(codex_t1.status(), StatusCode::OK);
    let t1_trace = runtime.traces.snapshot()[0].clone();
    assert_eq!(t1_trace.candidates.len(), 3);
    assert_eq!(t1_trace.classification_outcome.as_deref(), Some("matched"));
    assert_eq!(t1_trace.classification_result.as_deref(), Some("hard"));

    let codex_t2 = client
        .post(format!("{base}/intent/v1/responses"))
        .bearer_auth("synthetic-menu-token")
        .header("session-id", "codex-smart-conv")
        .json(&json!({
            "model": &alias,
            "previous_response_id": "resp-hard-1",
            "input": "Continue"
        }))
        .send()
        .await?;
    assert_eq!(codex_t2.status(), StatusCode::OK);
    let t2_trace = runtime.traces.snapshot()[0].clone();
    assert!(t2_trace.steps.iter().any(|s| s.kind == trace::Kind::Pinned));
    assert_eq!(t2_trace.candidates.len(), 3);
    assert_eq!(t2_trace.candidates[0].model, "hard-model");
    assert_eq!(t2_trace.classification_outcome.as_deref(), Some("matched"));
    assert_eq!(t2_trace.classification_result.as_deref(), Some("hard"));

    // 2. Claude: turn 1 returns tool_use, turn 2 sends tool_result (pinned).
    let claude_t1 = client
        .post(format!("{base}/connections/claude/v1/messages"))
        .bearer_auth("synthetic-agent-token")
        .json(&json!({
            "model": &alias,
            "max_tokens": 64,
            "metadata": {"session_id": "claude-smart-conv"},
            "tools": [{"name": "lookup", "input_schema": {"type": "object", "properties": {"q": {"type": "string"}}}}],
            "messages": [{"role": "user", "content": "CALL_TOOL"}]
        }))
        .send()
        .await?;
    assert_eq!(claude_t1.status(), StatusCode::OK);
    let claude_t1_body: Value = claude_t1.json().await?;
    assert_eq!(claude_t1_body["content"][0]["id"], "call_synthetic_1");

    let claude_t2 = client
        .post(format!("{base}/connections/claude/v1/messages"))
        .bearer_auth("synthetic-agent-token")
        .json(&json!({
            "model": &alias,
            "max_tokens": 64,
            "metadata": {"session_id": "claude-smart-conv"},
            "tools": [{"name": "lookup", "input_schema": {"type": "object", "properties": {"q": {"type": "string"}}}}],
            "messages": [
                {"role": "user", "content": "CALL_TOOL"},
                {"role": "assistant", "content": [{"type": "tool_use", "id": "call_synthetic_1", "name": "lookup", "input": {"q": "x"}}]},
                {"role": "user", "content": [{"type": "tool_result", "tool_use_id": "call_synthetic_1", "content": "done"}]}
            ]
        }))
        .send()
        .await?;
    assert_eq!(claude_t2.status(), StatusCode::OK);
    let claude_trace = runtime.traces.snapshot()[0].clone();
    assert!(claude_trace
        .steps
        .iter()
        .any(|s| s.kind == trace::Kind::Pinned));
    assert_eq!(claude_trace.candidates.len(), 3);
    assert_eq!(claude_trace.candidates[0].model, "hard-model");
    assert_eq!(
        claude_trace.classification_outcome.as_deref(),
        Some("matched")
    );
    assert_eq!(claude_trace.classification_result.as_deref(), Some("hard"));

    // 3. WorkBuddy: turn 1 returns tool_calls, turn 2 sends tool result (pinned).
    let wb_t1 = client
        .post(format!("{base}/connections/workbuddy/v1/chat/completions"))
        .bearer_auth("synthetic-agent-token")
        .header("session-id", "wb-smart-conv")
        .json(&json!({
            "model": &alias,
            "tools": [{"type": "function", "function": {"name": "lookup", "parameters": {"type": "object", "properties": {"q": {"type": "string"}}}}}],
            "messages": [{"role": "user", "content": "CALL_TOOL"}]
        }))
        .send()
        .await?;
    assert_eq!(wb_t1.status(), StatusCode::OK);

    let wb_t2 = client
        .post(format!("{base}/connections/workbuddy/v1/chat/completions"))
        .bearer_auth("synthetic-agent-token")
        .header("session-id", "wb-smart-conv")
        .json(&json!({
            "model": &alias,
            "tools": [{"type": "function", "function": {"name": "lookup", "parameters": {"type": "object", "properties": {"q": {"type": "string"}}}}}],
            "messages": [
                {"role": "user", "content": "CALL_TOOL"},
                {"role": "assistant", "content": null, "tool_calls": [{"id": "call_synthetic_1", "type": "function", "function": {"name": "lookup", "arguments": "{\"q\":\"x\"}"}}]},
                {"role": "tool", "tool_call_id": "call_synthetic_1", "content": "done"}
            ]
        }))
        .send()
        .await?;
    assert_eq!(wb_t2.status(), StatusCode::OK);
    let wb_trace = runtime.traces.snapshot()[0].clone();
    assert!(wb_trace.steps.iter().any(|s| s.kind == trace::Kind::Pinned));
    assert_eq!(wb_trace.candidates.len(), 3);
    assert_eq!(wb_trace.candidates[0].model, "hard-model");
    assert_eq!(wb_trace.classification_outcome.as_deref(), Some("matched"));
    assert_eq!(wb_trace.classification_result.as_deref(), Some("hard"));

    // Verify pinned continuation never fails over to standby candidates when hard errors.
    fail_hard.store(true, Ordering::SeqCst);
    let codex_t3 = client
        .post(format!("{base}/intent/v1/responses"))
        .bearer_auth("synthetic-menu-token")
        .header("session-id", "codex-smart-conv")
        .json(&json!({
            "model": &alias,
            "previous_response_id": "resp-hard-1",
            "input": "Should stay pinned"
        }))
        .send()
        .await?;
    assert_eq!(codex_t3.status(), StatusCode::INTERNAL_SERVER_ERROR);
    assert_eq!(easy_hits.load(Ordering::SeqCst), 0);
    assert_eq!(fallback_hits.load(Ordering::SeqCst), 0);
    assert!(hard_hits.load(Ordering::SeqCst) >= 7);

    // count_tokens must not increment the routing group's cumulative count.
    let count_resp = client
        .post(format!(
            "{base}/connections/claude/v1/messages/count_tokens"
        ))
        .bearer_auth("synthetic-agent-token")
        .json(&json!({
            "model": &alias,
            "messages": [{"role": "user", "content": "hello"}]
        }))
        .send()
        .await?;
    assert_eq!(count_resp.status(), StatusCode::OK);

    // Direct provider model sessions (`model-<64 hex>`) must not increment group stats.
    let direct_id = format!("model-{}", "a".repeat(64));
    let mut direct_group: RoutingGroup = serde_json::from_value(json!({
        "id": direct_id,
        "name": "Direct model",
        "revision": 0,
        "client": "codex",
        "enabled": false,
        "members": [{"id": "direct", "providerId": "p-hard", "modelId": "hard-model"}],
        "defaultMemberId": "direct",
        "fallbackMemberIds": [],
        "intentRecognitionEnabled": false,
        "classifierTarget": null,
        "classificationBudgetMs": 2000,
        "rules": []
    }))?;
    direct_group.auto_generated = false;
    assert!(direct_group.is_direct_model());
    assert!(!super::should_count_group_request(
        &direct_group,
        false,
        false
    ));

    super::flush_group_stats_for_test();
    assert_eq!(
        db.routing_group_request_counts()?.get("smart-pinned"),
        Some(&7)
    );
    assert_eq!(
        db.routing_group_request_counts()?.get(&direct_group.id),
        None
    );

    server.stop().await?;
    task.abort();
    Ok(())
}

#[tokio::test]
#[serial_test::serial]
async fn smart_group_pinned_continuation_does_not_borrow_classifier_failure_and_skips_compaction(
) -> Result<(), Box<dyn std::error::Error>> {
    use crate::proxy::security;
    use std::sync::atomic::{AtomicBool, Ordering};

    struct RestoreSecurity(security::SecurityRuntimeConfig);
    impl Drop for RestoreSecurity {
        fn drop(&mut self) {
            security::runtime::set_security_runtime_for_test(self.0.clone());
        }
    }
    let _security = RestoreSecurity((*security::get_security_runtime()).clone());
    security::runtime::set_security_runtime_for_test(Default::default());

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let address = listener.local_addr()?;
    let fail_classifier = Arc::new(AtomicBool::new(true));
    let f_cls = fail_classifier.clone();

    let task = tokio::spawn(async move {
        let app = Router::new()
            .route(
                "/classifier/v1/chat/completions",
                post(move || {
                    let f_cls = f_cls.clone();
                    async move {
                        if f_cls.load(Ordering::SeqCst) {
                            return (
                                StatusCode::INTERNAL_SERVER_ERROR,
                                Json(json!({"error":{"message":"classifier down"}})),
                            )
                                .into_response();
                        }
                        Json(json!({"choices":[{"finish_reason":"stop","message":{
                            "content": json!({"intentId":"hard"}).to_string(),
                            "tool_calls": null,
                            "function_call": null
                        }}]}))
                        .into_response()
                    }
                }),
            )
            .route(
                "/:seat/responses",
                post(|Json(body): Json<Value>| async move {
                    Json(json!({
                        "id": "resp-synth-1",
                        "object": "response",
                        "model": body["model"],
                        "status": "completed",
                        "output": [{"type": "message", "role": "assistant", "content": [{"type": "output_text", "text": "OK"}]}]
                    }))
                }),
            )
            .route(
                "/:seat/responses/compact",
                post(|Json(body): Json<Value>| async move {
                    Json(json!({
                        "id": "cmp-synth-1",
                        "object": "response.compaction",
                        "model": body["model"],
                        "output": []
                    }))
                }),
            );
        let _ = axum::serve(listener, app).await;
    });

    let (runtime, server, alias, info, _db) = setup_smart_group_harness(address).await?;
    let client = reqwest::Client::builder().no_proxy().build()?;
    let base = format!("http://127.0.0.1:{}", info.port);

    // Part A: classifier failure on turn 1 is not borrowed onto pinned turn 2.
    let resp1 = client
        .post(format!("{base}/intent/v1/responses"))
        .bearer_auth("synthetic-menu-token")
        .header("session-id", "fail-cls-conv")
        .json(&json!({"model": &alias, "input": "Hello"}))
        .send()
        .await?;
    assert_eq!(resp1.status(), StatusCode::OK);
    let trace1 = runtime.traces.snapshot()[0].clone();
    assert_eq!(
        trace1.classification_outcome.as_deref(),
        Some("request_failed")
    );
    assert_eq!(trace1.classification_result, None);

    let resp2 = client
        .post(format!("{base}/intent/v1/responses"))
        .bearer_auth("synthetic-menu-token")
        .header("session-id", "fail-cls-conv")
        .json(&json!({
            "model": &alias,
            "previous_response_id": "resp-synth-1",
            "input": "Follow up"
        }))
        .send()
        .await?;
    assert_eq!(resp2.status(), StatusCode::OK);
    let trace2 = runtime.traces.snapshot()[0].clone();
    assert!(trace2.steps.iter().any(|s| s.kind == trace::Kind::Pinned));
    assert_eq!(trace2.candidates.len(), 3);
    assert_eq!(trace2.classification_outcome, None);
    assert_eq!(trace2.classification_result, None);

    // Part B: compaction does not carry prior matched classification.
    fail_classifier.store(false, Ordering::SeqCst);
    let matched_resp = client
        .post(format!("{base}/intent/v1/responses"))
        .bearer_auth("synthetic-menu-token")
        .header("session-id", "compact-cls-conv")
        .json(&json!({"model": &alias, "input": "Hard request"}))
        .send()
        .await?;
    assert_eq!(matched_resp.status(), StatusCode::OK);
    assert_eq!(
        runtime.traces.snapshot()[0]
            .classification_result
            .as_deref(),
        Some("hard")
    );

    let compact_resp = client
        .post(format!("{base}/intent/v1/responses/compact"))
        .bearer_auth("synthetic-menu-token")
        .header("session-id", "compact-cls-conv")
        .json(&json!({"model": &alias, "input": [{"role": "user", "content": "Hard request"}]}))
        .send()
        .await?;
    assert_eq!(compact_resp.status(), StatusCode::OK);
    let compact_trace = runtime.traces.snapshot()[0].clone();
    assert_eq!(compact_trace.classification_outcome, None);
    assert_eq!(compact_trace.classification_result, None);

    server.stop().await?;
    task.abort();
    Ok(())
}

#[tokio::test]
#[serial_test::serial]
async fn smart_group_pinned_continuations_preserve_classification_across_restart(
) -> Result<(), Box<dyn std::error::Error>> {
    use crate::proxy::security;
    use std::sync::atomic::{AtomicUsize, Ordering};

    struct RestoreSecurity(security::SecurityRuntimeConfig);
    impl Drop for RestoreSecurity {
        fn drop(&mut self) {
            security::runtime::set_security_runtime_for_test(self.0.clone());
        }
    }
    let _security = RestoreSecurity((*security::get_security_runtime()).clone());
    security::runtime::set_security_runtime_for_test(Default::default());

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let address = listener.local_addr()?;
    let classifier_calls = Arc::new(AtomicUsize::new(0));
    let cls_calls = classifier_calls.clone();

    let task = tokio::spawn(async move {
        let app = Router::new()
            .route(
                "/classifier/v1/chat/completions",
                post(move || {
                    let cls_calls = cls_calls.clone();
                    async move {
                        cls_calls.fetch_add(1, Ordering::SeqCst);
                        Json(json!({"choices":[{"finish_reason":"stop","message":{
                            "content": json!({"intentId":"hard"}).to_string(),
                            "tool_calls": null,
                            "function_call": null
                        }}]}))
                    }
                }),
            )
            .route(
                "/:seat/responses",
                post(|Json(body): Json<Value>| async move {
                    Json(json!({
                        "id": "resp-restart-1",
                        "object": "response",
                        "model": body["model"],
                        "status": "completed",
                        "output": [{"type": "message", "role": "assistant", "content": [{"type": "output_text", "text": "HARD_OK"}]}]
                    }))
                }),
            );
        let _ = axum::serve(listener, app).await;
    });

    let dir = tempfile::tempdir()?;
    let continuations_path = dir.path().join("continuations.json");
    let client = reqwest::Client::builder().no_proxy().build()?;

    // Run 1: classify turn 1 as hard and persist continuation state to disk.
    {
        let (runtime, server, alias, info, _db) = setup_smart_group_harness(address).await?;
        runtime
            .prepare_continuations(continuations_path.clone())
            .await;
        let base = format!("http://127.0.0.1:{}", info.port);
        let resp1 = client
            .post(format!("{base}/intent/v1/responses"))
            .bearer_auth("synthetic-menu-token")
            .header("session-id", "restart-hard-conv")
            .json(&json!({"model": &alias, "input": "Design a fault-tolerant Raft engine"}))
            .send()
            .await?;
        assert_eq!(resp1.status(), StatusCode::OK);
        let trace1 = runtime.traces.snapshot()[0].clone();
        assert_eq!(trace1.classification_outcome.as_deref(), Some("matched"));
        assert_eq!(trace1.classification_result.as_deref(), Some("hard"));
        runtime.flush_continuations().await;
        server.stop().await?;
    }
    assert_eq!(classifier_calls.load(Ordering::SeqCst), 1);

    // Run 2: fresh runtime/server loads durable continuations; pinned turn 2 keeps the hard badge.
    {
        let (runtime, server, alias, info, _db) = setup_smart_group_harness(address).await?;
        runtime.prepare_continuations(continuations_path).await;
        let base = format!("http://127.0.0.1:{}", info.port);
        let resp2 = client
            .post(format!("{base}/intent/v1/responses"))
            .bearer_auth("synthetic-menu-token")
            .header("session-id", "restart-hard-conv")
            .json(&json!({
                "model": &alias,
                "previous_response_id": "resp-restart-1",
                "input": "Continue"
            }))
            .send()
            .await?;
        assert_eq!(resp2.status(), StatusCode::OK);
        let trace2 = runtime.traces.snapshot()[0].clone();
        assert!(trace2.steps.iter().any(|s| s.kind == trace::Kind::Pinned));
        assert_eq!(trace2.candidates.len(), 3);
        assert_eq!(trace2.candidates[0].model, "hard-model");
        assert_eq!(trace2.classification_outcome.as_deref(), Some("matched"));
        assert_eq!(trace2.classification_result.as_deref(), Some("hard"));
        server.stop().await?;
    }
    assert_eq!(
        classifier_calls.load(Ordering::SeqCst),
        1,
        "pinned continuation after restart should reuse persisted classification without re-classifying"
    );

    task.abort();
    Ok(())
}

#[tokio::test]
#[serial_test::serial]
async fn unnamed_derived_conversations_do_not_poison_binding_on_ambiguous_failure(
) -> Result<(), Box<dyn std::error::Error>> {
    use crate::proxy::security;
    use crate::services::agent_connections::Receipt;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    struct RestoreSecurity(security::SecurityRuntimeConfig);
    impl Drop for RestoreSecurity {
        fn drop(&mut self) {
            security::runtime::set_security_runtime_for_test(self.0.clone());
        }
    }
    let _security = RestoreSecurity((*security::get_security_runtime()).clone());
    security::runtime::set_security_runtime_for_test(Default::default());

    // Target 0: drops the first TCP connection ambiguously without an HTTP response, then
    // returns HTTP 400 HTML on subsequent requests (matching a misconfigured /v1/messages seat).
    let bad_listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let bad_addr = bad_listener.local_addr()?;
    let bad_calls = Arc::new(AtomicUsize::new(0));
    let bad_task = tokio::spawn({
        let bad_calls = bad_calls.clone();
        async move {
            while let Ok((mut socket, _)) = bad_listener.accept().await {
                let call = bad_calls.fetch_add(1, Ordering::SeqCst);
                let mut buf = [0u8; 4096];
                let _ = socket.read(&mut buf).await;
                if call == 0 {
                    let _ = socket.shutdown().await;
                    drop(socket);
                } else {
                    let body = "<html>400 Bad Request</html>";
                    let response = format!(
                        "HTTP/1.1 400 Bad Request\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                        body.len(),
                        body
                    );
                    let _ = socket.write_all(response.as_bytes()).await;
                    let _ = socket.shutdown().await;
                }
            }
        }
    });

    // Target 1: healthy mock server supporting both OpenAI Chat and Anthropic Messages.
    let good_listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let good_addr = good_listener.local_addr()?;
    let good_calls = Arc::new(AtomicUsize::new(0));
    let good_task = tokio::spawn({
        let good_calls = good_calls.clone();
        async move {
            let app = Router::new()
                .route(
                    "/v1/chat/completions",
                    post({
                        let good_calls = good_calls.clone();
                        move || {
                            let good_calls = good_calls.clone();
                            async move {
                                good_calls.fetch_add(1, Ordering::SeqCst);
                                Json(json!({
                                    "id": "chatcmpl-healthy-1",
                                    "object": "chat.completion",
                                    "model": "healthy-model",
                                    "choices": [{
                                        "index": 0,
                                        "message": {"role": "assistant", "content": "OK"},
                                        "finish_reason": "stop"
                                    }]
                                }))
                            }
                        }
                    }),
                )
                .route(
                    "/v1/messages",
                    post({
                        let good_calls = good_calls.clone();
                        move || {
                            let good_calls = good_calls.clone();
                            async move {
                                good_calls.fetch_add(1, Ordering::SeqCst);
                                Json(json!({
                                    "id": "msg-healthy-1",
                                    "type": "message",
                                    "role": "assistant",
                                    "model": "healthy-model",
                                    "content": [{"type": "text", "text": "OK"}],
                                    "stop_reason": "end_turn",
                                    "usage": {"input_tokens": 1, "output_tokens": 1}
                                }))
                            }
                        }
                    }),
                );
            let _ = axum::serve(good_listener, app).await;
        }
    });

    let dir = tempfile::tempdir()?;
    let continuations_path = dir.path().join("continuations.json");
    let client = reqwest::Client::builder().no_proxy().build()?;

    let target =
        |id: &str, url: String, format: &str| -> Result<Target, Box<dyn std::error::Error>> {
            let mut upstream = crate::provider::Provider::with_id(
                id.into(),
                id.into(),
                json!({"apiFormat": format, "auth": {"OPENAI_API_KEY": "synthetic-key"}}),
                None,
            );
            upstream.meta = Some(crate::provider::ProviderMeta {
                api_format: Some(format.into()),
                ..Default::default()
            });
            Ok(Target {
                provider_id: id.into(),
                model: if id == "p-bad" {
                    "bad-model".into()
                } else {
                    "healthy-model".into()
                },
                fixed_effort: None,
                upstream: Some(upstream),
                effort: Default::default(),
                url: url.parse()?,
                headers: http::HeaderMap::from_iter([(
                    http::header::AUTHORIZATION,
                    http::HeaderValue::from_static("Bearer synthetic-key"),
                )]),
                official: false,
                credentials: None,
                scheduling: Arc::default(),
            })
        };

    let kimi_group: RoutingGroup = serde_json::from_value(json!({
        "id": "kimi-custom",
        "name": "Kimi Custom",
        "revision": 0,
        "client": "kimi",
        "enabled": true,
        "members": [
            {"id": "bad", "providerId": "p-bad", "modelId": "bad-model"},
            {"id": "good", "providerId": "p-good", "modelId": "healthy-model"}
        ],
        "defaultMemberId": "bad",
        "fallbackMemberIds": ["good"],
        "intentRecognitionEnabled": false,
        "classifierTarget": null,
        "classificationBudgetMs": 2000,
        "rules": [],
        "affinity": "session"
    }))?;
    let claude_group: RoutingGroup = serde_json::from_value(json!({
        "id": "claude-custom",
        "name": "Claude Custom",
        "revision": 0,
        "client": "claude",
        "enabled": true,
        "members": [
            {"id": "bad", "providerId": "p-bad", "modelId": "bad-model"},
            {"id": "good", "providerId": "p-good", "modelId": "healthy-model"}
        ],
        "defaultMemberId": "bad",
        "fallbackMemberIds": ["good"],
        "intentRecognitionEnabled": false,
        "classifierTarget": null,
        "classificationBudgetMs": 2000,
        "rules": [],
        "affinity": "session"
    }))?;

    let kimi_alias = kimi_group.alias();
    let claude_alias = claude_group.alias();
    let kimi_session = Session {
        group: kimi_group,
        targets: vec![
            target(
                "p-bad",
                format!("http://{bad_addr}/v1/chat/completions"),
                "openai_chat",
            )?,
            target(
                "p-good",
                format!("http://{good_addr}/v1/chat/completions"),
                "openai_chat",
            )?,
        ],
        classifier: None,
        client: client.clone(),
        created: Instant::now(),
        bindings: Arc::default(),
    };
    let claude_session = Session {
        group: claude_group,
        targets: vec![
            target(
                "p-bad",
                format!("http://{bad_addr}/v1/messages"),
                "anthropic",
            )?,
            target(
                "p-good",
                format!("http://{good_addr}/v1/messages"),
                "anthropic",
            )?,
        ],
        classifier: None,
        client: client.clone(),
        created: Instant::now(),
        bindings: Arc::default(),
    };

    let db = Arc::new(Database::memory()?);
    let runtime = Arc::new(Runtime::default());
    runtime.prepare_continuations(continuations_path).await;
    for (app, alias) in [("kimi", &kimi_alias), ("claude", &claude_alias)] {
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
    let menu = Menu {
        token: "synthetic-menu-token".into(),
        models: Default::default(),
        default_model: Some(kimi_alias.clone()),
        omitted_entries: 0,
        context_settings: Default::default(),
        groups: HashMap::from([
            (kimi_alias.clone(), Arc::new(kimi_session)),
            (claude_alias.clone(), Arc::new(claude_session)),
        ]),
    };
    runtime.set_menu(PublishedMenu::new(
        Arc::new(menu.clone()),
        db.routing_generation(),
    ))?;
    runtime.set_global(menu, db.routing_generation())?;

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
    let base = format!("http://127.0.0.1:{}", info.port);

    // 1. Kimi (unnamed derived conversation): first request hits ambiguous TCP drop -> 503.
    let kimi_r1 = client
        .post(format!("{base}/connections/kimi/v1/chat/completions"))
        .bearer_auth("synthetic-agent-token")
        .json(&json!({
            "model": &kimi_alias,
            "messages": [{"role": "user", "content": "Hello"}]
        }))
        .send()
        .await?;
    assert_eq!(kimi_r1.status(), StatusCode::SERVICE_UNAVAILABLE);
    runtime.flush_continuations().await;

    // Second Kimi request with the identical opening message must NOT be pinned to Target 0;
    // Target 0 now returns 400 and failover succeeds against healthy Target 1.
    let kimi_r2 = client
        .post(format!("{base}/connections/kimi/v1/chat/completions"))
        .bearer_auth("synthetic-agent-token")
        .json(&json!({
            "model": &kimi_alias,
            "messages": [{"role": "user", "content": "Hello"}]
        }))
        .send()
        .await?;
    assert_eq!(
        kimi_r2.status(),
        StatusCode::OK,
        "unnamed derived Kimi chat must not stay poisoned after an ambiguous failure"
    );
    let kimi_body: Value = kimi_r2.json().await?;
    assert_eq!(kimi_body["model"], "healthy-model");
    let kimi_trace = runtime.traces.snapshot()[0].clone();
    assert!(!kimi_trace
        .steps
        .iter()
        .any(|s| s.kind == trace::Kind::Pinned));

    // 2. Claude (unnamed derived conversation): reset ambiguous drop counter so
    // Request 1 hits an ambiguous TCP drop (-> 503), then Request 2 with the same
    // opening prompt is NOT pinned and fails over cleanly to Target 1 (-> 200 OK).
    bad_calls.store(0, Ordering::SeqCst);
    let claude_r1 = client
        .post(format!("{base}/connections/claude/v1/messages"))
        .bearer_auth("synthetic-agent-token")
        .json(&json!({
            "model": &claude_alias,
            "max_tokens": 64,
            "messages": [{"role": "user", "content": "Hello Anthropic"}]
        }))
        .send()
        .await?;
    assert_eq!(claude_r1.status(), StatusCode::SERVICE_UNAVAILABLE);
    runtime.flush_continuations().await;

    let claude_r2 = client
        .post(format!("{base}/connections/claude/v1/messages"))
        .bearer_auth("synthetic-agent-token")
        .json(&json!({
            "model": &claude_alias,
            "max_tokens": 64,
            "messages": [{"role": "user", "content": "Hello Anthropic"}]
        }))
        .send()
        .await?;
    assert_eq!(
        claude_r2.status(),
        StatusCode::OK,
        "unnamed derived Anthropic chat must not stay poisoned after an ambiguous failure"
    );
    let claude_body: Value = claude_r2.json().await?;
    assert_eq!(claude_body["model"], "healthy-model");
    let claude_trace = runtime.traces.snapshot()[0].clone();
    assert!(!claude_trace
        .steps
        .iter()
        .any(|s| s.kind == trace::Kind::Pinned));
    assert_eq!(good_calls.load(Ordering::SeqCst), 2);

    server.stop().await?;
    bad_task.abort();
    good_task.abort();
    Ok(())
}

#[tokio::test]
#[serial_test::serial]
async fn uncompleted_persisted_derived_binding_self_heals_without_breaking_stateful_continuations(
) -> Result<(), Box<dyn std::error::Error>> {
    use crate::proxy::security;
    use crate::services::agent_connections::Receipt;

    struct RestoreSecurity(security::SecurityRuntimeConfig);
    impl Drop for RestoreSecurity {
        fn drop(&mut self) {
            security::runtime::set_security_runtime_for_test(self.0.clone());
        }
    }
    let _security = RestoreSecurity((*security::get_security_runtime()).clone());
    security::runtime::set_security_runtime_for_test(Default::default());

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let address = listener.local_addr()?;
    let task = tokio::spawn(async move {
        let app = Router::new()
            .route(
                "/bad/v1/chat/completions",
                post(|| async move {
                    (StatusCode::BAD_REQUEST, "<html>400 Bad Request</html>").into_response()
                }),
            )
            .route(
                "/good/v1/chat/completions",
                post(|| async move {
                    Json(json!({
                        "id": "chatcmpl-healed-1",
                        "object": "chat.completion",
                        "model": "healthy-model",
                        "choices": [{
                            "index": 0,
                            "message": {"role": "assistant", "content": "HEALED_OK"},
                            "finish_reason": "stop"
                        }]
                    }))
                    .into_response()
                }),
            );
        let _ = axum::serve(listener, app).await;
    });

    let dir = tempfile::tempdir()?;
    let continuations_path = dir.path().join("continuations.json");
    let client = reqwest::Client::builder().no_proxy().build()?;

    let build_harness = |address: std::net::SocketAddr| -> Result<
        (Arc<Session>, String, Menu, Arc<Database>),
        Box<dyn std::error::Error>,
    > {
        let group: RoutingGroup = serde_json::from_value(json!({
            "id": "kimi-self-heal",
            "name": "Kimi Self Heal",
            "revision": 0,
            "client": "kimi",
            "enabled": true,
            "members": [
                {"id": "bad", "providerId": "p-bad", "modelId": "bad-model"},
                {"id": "good", "providerId": "p-good", "modelId": "healthy-model"}
            ],
            "defaultMemberId": "bad",
            "fallbackMemberIds": ["good"],
            "intentRecognitionEnabled": false,
            "classifierTarget": null,
            "classificationBudgetMs": 2000,
            "rules": [],
            "affinity": "session"
        }))?;
        let alias = group.alias();
        let target = |id: &str,
                      model: &str,
                      prefix: &str|
         -> Result<Target, Box<dyn std::error::Error>> {
            let mut upstream = crate::provider::Provider::with_id(
                id.into(),
                id.into(),
                json!({"apiFormat": "openai_chat", "auth": {"OPENAI_API_KEY": "synthetic-key"}}),
                None,
            );
            upstream.meta = Some(crate::provider::ProviderMeta {
                api_format: Some("openai_chat".into()),
                ..Default::default()
            });
            Ok(Target {
                provider_id: id.into(),
                model: model.into(),
                fixed_effort: None,
                upstream: Some(upstream),
                effort: Default::default(),
                url: format!("http://{address}/{prefix}/v1/chat/completions").parse()?,
                headers: http::HeaderMap::from_iter([(
                    http::header::AUTHORIZATION,
                    http::HeaderValue::from_static("Bearer synthetic-key"),
                )]),
                official: false,
                credentials: None,
                scheduling: Arc::default(),
            })
        };
        let session = Arc::new(Session {
            group,
            targets: vec![
                target("p-bad", "bad-model", "bad")?,
                target("p-good", "healthy-model", "good")?,
            ],
            classifier: None,
            client: client.clone(),
            created: Instant::now(),
            bindings: Arc::default(),
        });
        let menu = Menu {
            token: "synthetic-menu-token".into(),
            models: Default::default(),
            default_model: Some(alias.clone()),
            omitted_entries: 0,
            context_settings: Default::default(),
            groups: HashMap::from([(alias.clone(), session.clone())]),
        };
        let db = Arc::new(Database::memory()?);
        Ok((session, alias, menu, db))
    };

    // Pre-seed poisoned uncompleted derived bindings on disk (simulating prior build's state).
    let hello_payload = json!({"model": "vary-auto/kimi-self-heal", "messages": [{"role": "user", "content": "Hello"}]});
    let stateful_payload = json!({"model": "vary-auto/kimi-self-heal", "messages": [{"role": "user", "content": "Stateful"}]});
    {
        let (session, _alias, _menu, _db) = build_harness(address)?;
        let runtime = Arc::new(Runtime::default());
        runtime
            .prepare_continuations(continuations_path.clone())
            .await;
        let durable = runtime
            .continuations
            .read()
            .map_err(|_| "continuations poisoned")?
            .clone();
        for payload in [&hello_payload, &stateful_payload] {
            let bytes = serde_json::to_vec(payload)?;
            let derived_key = identity::affinity(&http::HeaderMap::new(), &bytes);
            let scoped = runtime.conversations.acquire_named(
                "agent:kimi",
                &session,
                scopes::Name {
                    key: Some(&derived_key),
                    derived: true,
                },
                payload,
                durable.clone(),
                scopes::HistoryPolicy::Strict,
            )?;
            scoped.update(|bindings| bindings.bind_session(&derived_key, 0))?;
        }
        runtime.flush_continuations().await;
    }

    // Restart with fresh runtime loading the poisoned continuations.json from disk.
    let (_session, alias, menu, db) = build_harness(address)?;
    let runtime = Arc::new(Runtime::default());
    runtime.prepare_continuations(continuations_path).await;
    runtime.connections.install(&Receipt {
        app: "kimi".into(),
        token: "synthetic-agent-token".into(),
        model: alias.clone(),
        model_map: Default::default(),
        visible_models: None,
        files: vec![],
        suspended: false,
        applied_at_ms: None,
    })?;
    runtime.set_menu(PublishedMenu::new(
        Arc::new(menu.clone()),
        db.routing_generation(),
    ))?;
    runtime.set_global(menu, db.routing_generation())?;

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
    let base = format!("http://127.0.0.1:{}", info.port);

    // 1. Fresh opening message with poisoned uncompleted binding self-heals and routes to Target 1.
    let healed = client
        .post(format!("{base}/connections/kimi/v1/chat/completions"))
        .bearer_auth("synthetic-agent-token")
        .json(&hello_payload)
        .send()
        .await?;
    assert_eq!(healed.status(), StatusCode::OK);
    let healed_body: Value = healed.json().await?;
    assert_eq!(healed_body["choices"][0]["message"]["content"], "HEALED_OK");
    assert!(!runtime.traces.snapshot()[0]
        .steps
        .iter()
        .any(|s| s.kind == trace::Kind::Pinned));

    // 2. Follow-up turn on the healed binding stays on healthy Target 1.
    let followup = client
        .post(format!("{base}/connections/kimi/v1/chat/completions"))
        .bearer_auth("synthetic-agent-token")
        .json(&json!({
            "model": &alias,
            "messages": [
                {"role": "user", "content": "Hello"},
                {"role": "assistant", "content": "HEALED_OK"},
                {"role": "user", "content": "Next turn"}
            ]
        }))
        .send()
        .await?;
    assert_eq!(followup.status(), StatusCode::OK);

    // 3. Stateful continuation carrying opaque reasoning MUST stay pinned to Target 0 (do not unpin).
    let stateful = client
        .post(format!("{base}/connections/kimi/v1/chat/completions"))
        .bearer_auth("synthetic-agent-token")
        .json(&json!({
            "model": &alias,
            "messages": [
                {"role": "user", "content": "Stateful"},
                {
                    "role": "assistant",
                    "content": "Thinking",
                    "reasoning_details": [{"type": "reasoning.encrypted", "data": "synthetic-seal"}]
                },
                {"role": "user", "content": "Continue"}
            ]
        }))
        .send()
        .await?;
    assert_eq!(
        stateful.status(),
        StatusCode::BAD_REQUEST,
        "stateful continuation with opaque reasoning must remain pinned to Target 0"
    );
    assert!(runtime.traces.snapshot()[0]
        .steps
        .iter()
        .any(|s| s.kind == trace::Kind::Pinned));

    server.stop().await?;
    task.abort();
    Ok(())
}

#[tokio::test]
#[serial_test::serial]
async fn codex_smart_group_reclassifies_new_turns_and_strips_foreign_encrypted_reasoning(
) -> Result<(), Box<dyn std::error::Error>> {
    use crate::proxy::security;

    struct RestoreSecurity(security::SecurityRuntimeConfig);
    impl Drop for RestoreSecurity {
        fn drop(&mut self) {
            security::runtime::set_security_runtime_for_test(self.0.clone());
        }
    }
    let _security = RestoreSecurity((*security::get_security_runtime()).clone());
    security::runtime::set_security_runtime_for_test(Default::default());

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let address = listener.local_addr()?;
    let recorded: Arc<Mutex<Vec<(String, Value)>>> = Arc::new(Mutex::new(Vec::new()));
    let recorded_req = recorded.clone();

    let task = tokio::spawn(async move {
        let app = Router::new()
            .route(
                "/classifier/v1/chat/completions",
                post(|Json(body): Json<Value>| async move {
                    let payload: Value = serde_json::from_str(
                        body["messages"][1]["content"]
                            .as_str()
                            .unwrap_or("{}"),
                    )
                    .unwrap_or_default();
                    let intent = match payload["text"].as_str().unwrap_or("") {
                        "1+1=几?" => "easy",
                        _ => "hard",
                    };
                    Json(json!({"choices":[{"finish_reason":"stop","message":{
                        "content": json!({"intentId": intent}).to_string(),
                        "tool_calls": null,
                        "function_call": null
                    }}]}))
                }),
            )
            .route(
                "/:seat/responses",
                post(
                    move |axum::extract::Path(seat): axum::extract::Path<String>,
                          Json(body): Json<Value>| {
                        let recorded_req = recorded_req.clone();
                        async move {
                            recorded_req
                                .lock()
                                .expect("recorded requests")
                                .push((seat.clone(), body.clone()));
                            let items = body["input"].as_array().cloned().unwrap_or_default();
                            let has_tool_output =
                                items.iter().any(|item| item["type"] == "function_call_output");
                            let has_turn3_call = items
                                .iter()
                                .any(|item| item["call_id"] == "call-hard-3");
                            let (id, output) = match seat.as_str() {
                                "hard" if !has_tool_output => (
                                    "resp-hard-1",
                                    vec![
                                        json!({
                                            "type": "reasoning",
                                            "id": "rs-hard-1",
                                            "summary": [],
                                            "encrypted_content": "seal-hard-1"
                                        }),
                                        json!({
                                            "type": "function_call",
                                            "id": "fc-hard-1",
                                            "call_id": "call-hard-1",
                                            "name": "view_image",
                                            "arguments": "{\"path\":\"/tmp/x.png\"}"
                                        }),
                                    ],
                                ),
                                "hard" if has_turn3_call => (
                                    "resp-hard-3b",
                                    vec![json!({
                                        "type": "message",
                                        "role": "assistant",
                                        "content": [{"type": "output_text", "text": "RAFT_DONE"}]
                                    })],
                                ),
                                "hard" => {
                                    let is_turn3 = items.iter().any(|item| {
                                        item["role"] == "user"
                                            && item["content"] == "Design Raft"
                                    });
                                    if is_turn3 {
                                        (
                                            "resp-hard-3",
                                            vec![
                                                json!({
                                                    "type": "reasoning",
                                                    "id": "rs-hard-3",
                                                    "summary": [],
                                                    "encrypted_content": "seal-hard-3"
                                                }),
                                                json!({
                                                    "type": "function_call",
                                                    "id": "fc-hard-3",
                                                    "call_id": "call-hard-3",
                                                    "name": "lookup",
                                                    "arguments": "{\"q\":\"raft\"}"
                                                }),
                                            ],
                                        )
                                    } else {
                                        (
                                            "resp-hard-1b",
                                            vec![json!({
                                                "type": "message",
                                                "role": "assistant",
                                                "content": [{"type": "output_text", "text": "HARD_DONE"}]
                                            })],
                                        )
                                    }
                                }
                                "easy" => (
                                    "resp-easy-2",
                                    vec![
                                        json!({
                                            "type": "reasoning",
                                            "id": "rs-easy-2",
                                            "summary": [],
                                            "encrypted_content": "seal-easy-2"
                                        }),
                                        json!({
                                            "type": "message",
                                            "role": "assistant",
                                            "content": [{"type": "output_text", "text": "2"}]
                                        }),
                                    ],
                                ),
                                _ => (
                                    "resp-other",
                                    vec![json!({
                                        "type": "message",
                                        "role": "assistant",
                                        "content": [{"type": "output_text", "text": "OTHER"}]
                                    })],
                                ),
                            };
                            Json(json!({
                                "id": id,
                                "object": "response",
                                "model": body["model"],
                                "status": "completed",
                                "output": output
                            }))
                        }
                    },
                ),
            );
        let _ = axum::serve(listener, app).await;
    });

    let (runtime, server, alias, info, _db) = setup_smart_group_harness(address).await?;
    let client = reqwest::Client::builder().no_proxy().build()?;
    let base = format!("http://127.0.0.1:{}", info.port);
    let post_codex = |input: Value| {
        client
            .post(format!("{base}/intent/v1/responses"))
            .bearer_auth("synthetic-menu-token")
            .header("session-id", "codex-per-turn-conv")
            .json(&input)
            .send()
    };

    // Turn 1: hard question -> hard-model returns seal-hard-1 + function_call.
    assert_eq!(
        post_codex(json!({"model": &alias, "input": "Design distributed lock"}))
            .await?
            .status(),
        StatusCode::OK
    );

    // Turn 1b: mid-turn function_call_output with inline input_image -> pinned to hard-model, keeps seal-hard-1.
    assert_eq!(
        post_codex(json!({
            "model": &alias,
            "input": [
                {"role": "user", "content": "Design distributed lock"},
                {"type": "reasoning", "id": "rs-hard-1", "summary": [], "encrypted_content": "seal-hard-1"},
                {"type": "function_call", "call_id": "call-hard-1", "name": "view_image", "arguments": "{\"path\":\"/tmp/x.png\"}"},
                {"type": "function_call_output", "call_id": "call-hard-1", "output": [
                    {"type": "input_image", "image_url": "data:image/png;base64,c3ludGhldGlj", "detail": "original"}
                ]}
            ]
        }))
        .await?
        .status(),
        StatusCode::OK
    );
    let t1b_trace = runtime.traces.snapshot()[0].clone();
    assert!(t1b_trace
        .steps
        .iter()
        .any(|s| s.kind == trace::Kind::Pinned));
    {
        let log = recorded.lock().expect("recorded");
        let (seat, sent) = log.last().expect("t1b request");
        assert_eq!(seat, "hard");
        assert!(sent["input"]
            .as_array()
            .unwrap()
            .iter()
            .any(|i| i["encrypted_content"] == "seal-hard-1"));
    }

    // Turn 2: "1+1=几?" after seal-hard-1 + inline image tool output + assistant reply -> reclassifies to easy-model & strips seal-hard-1.
    let turn2_resp = post_codex(json!({
        "model": &alias,
        "input": [
            {"role": "user", "content": "Design distributed lock"},
            {"type": "reasoning", "id": "rs-hard-1", "summary": [], "encrypted_content": "seal-hard-1"},
            {"type": "function_call", "call_id": "call-hard-1", "name": "view_image", "arguments": "{\"path\":\"/tmp/x.png\"}"},
            {"type": "function_call_output", "call_id": "call-hard-1", "output": [
                {"type": "input_image", "image_url": "data:image/png;base64,c3ludGhldGlj", "detail": "original"}
            ]},
            {"type": "message", "role": "assistant", "phase": "final_answer", "status": "completed", "content": [{"type": "output_text", "text": "HARD_DONE"}]},
            {"role": "user", "content": "1+1=几?"}
        ]
    }))
    .await?;
    assert_eq!(turn2_resp.status(), StatusCode::OK);
    let t2_trace = runtime.traces.snapshot()[0].clone();
    assert!(
        t2_trace.steps.iter().all(|s| s.kind != trace::Kind::Pinned),
        "new user question after sealed history must unpin and reclassify"
    );
    assert_eq!(t2_trace.classification_outcome.as_deref(), Some("matched"));
    assert_eq!(t2_trace.classification_result.as_deref(), Some("easy"));
    {
        let log = recorded.lock().expect("recorded");
        let (seat, sent) = log.last().expect("t2 request");
        assert_eq!(seat, "easy");
        assert!(
            sent["input"]
                .as_array()
                .unwrap()
                .iter()
                .all(|i| i["encrypted_content"].is_null()),
            "foreign seal-hard-1 must be stripped when switching to easy-model: {sent}"
        );
    }

    // Turn 3: "Design Raft" with BOTH seal-hard-1 and seal-easy-2 -> reclassifies to hard-model, keeps seal-hard-1, strips seal-easy-2.
    assert_eq!(
        post_codex(json!({
            "model": &alias,
            "input": [
                {"role": "user", "content": "Design distributed lock"},
                {"type": "reasoning", "id": "rs-hard-1", "summary": [], "encrypted_content": "seal-hard-1"},
                {"type": "function_call", "call_id": "call-hard-1", "name": "view_image", "arguments": "{\"path\":\"/tmp/x.png\"}"},
                {"type": "function_call_output", "call_id": "call-hard-1", "output": [
                    {"type": "input_image", "image_url": "data:image/png;base64,c3ludGhldGlj", "detail": "original"}
                ]},
                {"type": "message", "role": "assistant", "phase": "final_answer", "status": "completed", "content": [{"type": "output_text", "text": "HARD_DONE"}]},
                {"role": "user", "content": "1+1=几?"},
                {"type": "reasoning", "id": "rs-easy-2", "summary": [], "encrypted_content": "seal-easy-2"},
                {"type": "message", "role": "assistant", "phase": "final_answer", "status": "completed", "content": [{"type": "output_text", "text": "2"}]},
                {"role": "user", "content": "Design Raft"}
            ]
        }))
        .await?
        .status(),
        StatusCode::OK
    );
    let t3_trace = runtime.traces.snapshot()[0].clone();
    assert_eq!(t3_trace.classification_result.as_deref(), Some("hard"));
    {
        let log = recorded.lock().expect("recorded");
        let (seat, sent) = log.last().expect("t3 request");
        assert_eq!(seat, "hard");
        let seals: Vec<_> = sent["input"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|i| i["encrypted_content"].as_str())
            .collect();
        assert_eq!(seals, vec!["seal-hard-1"]);
    }

    // Turn 3b: mid-turn function_call_output on hard-model -> stays Pinned on hard-model, keeps seal-hard-1/seal-hard-3, strips seal-easy-2.
    assert_eq!(
        post_codex(json!({
            "model": &alias,
            "input": [
                {"role": "user", "content": "Design distributed lock"},
                {"type": "reasoning", "id": "rs-hard-1", "summary": [], "encrypted_content": "seal-hard-1"},
                {"type": "function_call", "call_id": "call-hard-1", "name": "view_image", "arguments": "{\"path\":\"/tmp/x.png\"}"},
                {"type": "function_call_output", "call_id": "call-hard-1", "output": [
                    {"type": "input_image", "image_url": "data:image/png;base64,c3ludGhldGlj", "detail": "original"}
                ]},
                {"type": "message", "role": "assistant", "phase": "final_answer", "status": "completed", "content": [{"type": "output_text", "text": "HARD_DONE"}]},
                {"role": "user", "content": "1+1=几?"},
                {"type": "reasoning", "id": "rs-easy-2", "summary": [], "encrypted_content": "seal-easy-2"},
                {"type": "message", "role": "assistant", "phase": "final_answer", "status": "completed", "content": [{"type": "output_text", "text": "2"}]},
                {"role": "user", "content": "Design Raft"},
                {"type": "reasoning", "id": "rs-hard-3", "summary": [], "encrypted_content": "seal-hard-3"},
                {"type": "function_call", "call_id": "call-hard-3", "name": "lookup", "arguments": "{\"q\":\"raft\"}"},
                {"type": "function_call_output", "call_id": "call-hard-3", "output": "quorum"}
            ]
        }))
        .await?
        .status(),
        StatusCode::OK
    );
    let t3b_trace = runtime.traces.snapshot()[0].clone();
    assert!(t3b_trace
        .steps
        .iter()
        .any(|s| s.kind == trace::Kind::Pinned));
    {
        let log = recorded.lock().expect("recorded");
        let (seat, sent) = log.last().expect("t3b request");
        assert_eq!(seat, "hard");
        let seals: Vec<_> = sent["input"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|i| i["encrypted_content"].as_str())
            .collect();
        assert_eq!(seals, vec!["seal-hard-1", "seal-hard-3"]);
    }

    // previous_response_id continuation remains strictly Pinned.
    assert_eq!(
        post_codex(json!({
            "model": &alias,
            "previous_response_id": "resp-hard-3b",
            "input": "Continue same server response"
        }))
        .await?
        .status(),
        StatusCode::OK
    );
    assert!(runtime.traces.snapshot()[0]
        .steps
        .iter()
        .any(|s| s.kind == trace::Kind::Pinned));

    server.stop().await?;
    task.abort();
    Ok(())
}

#[tokio::test]
#[serial_test::serial]
async fn claude_smart_group_reclassifies_new_turns_and_strips_foreign_signed_thinking(
) -> Result<(), Box<dyn std::error::Error>> {
    use crate::proxy::security;
    use crate::services::agent_connections::Receipt;
    use crate::services::intent_routing::RoutingTemplate;

    struct RestoreSecurity(security::SecurityRuntimeConfig);
    impl Drop for RestoreSecurity {
        fn drop(&mut self) {
            security::runtime::set_security_runtime_for_test(self.0.clone());
        }
    }
    let _security = RestoreSecurity((*security::get_security_runtime()).clone());
    security::runtime::set_security_runtime_for_test(Default::default());

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let address = listener.local_addr()?;
    let recorded: Arc<Mutex<Vec<(String, Value)>>> = Arc::new(Mutex::new(Vec::new()));
    let recorded_req = recorded.clone();

    let task = tokio::spawn(async move {
        let app = Router::new()
            .route(
                "/classifier/v1/chat/completions",
                post(|Json(body): Json<Value>| async move {
                    let payload: Value = serde_json::from_str(
                        body["messages"][1]["content"]
                            .as_str()
                            .unwrap_or("{}"),
                    )
                    .unwrap_or_default();
                    let intent = match payload["text"].as_str().unwrap_or("") {
                        "1+1=几?" => "easy",
                        _ => "hard",
                    };
                    Json(json!({"choices":[{"finish_reason":"stop","message":{
                        "content": json!({"intentId": intent}).to_string(),
                        "tool_calls": null,
                        "function_call": null
                    }}]}))
                }),
            )
            .route(
                "/:seat/v1/messages",
                post(
                    move |axum::extract::Path(seat): axum::extract::Path<String>,
                          Json(body): Json<Value>| {
                        let recorded_req = recorded_req.clone();
                        async move {
                            recorded_req
                                .lock()
                                .expect("recorded anthropic")
                                .push((seat.clone(), body.clone()));
                            let msgs = body["messages"].as_array().cloned().unwrap_or_default();
                            let has_tool_result = msgs.iter().any(|msg| {
                                msg["content"]
                                    .as_array()
                                    .is_some_and(|blocks| blocks.iter().any(|b| b["type"] == "tool_result"))
                            });
                            let needs_tool_turn3 = seat == "hard"
                                && !has_tool_result
                                && msgs.iter().any(|msg| {
                                    msg["content"].as_str() == Some("Analyze race condition")
                                });
                            let content = if seat == "hard" && needs_tool_turn3 {
                                vec![
                                    json!({"type": "thinking", "thinking": "trace lock", "signature": "sig-hard-3"}),
                                    json!({"type": "tool_use", "id": "toolu-hard-3", "name": "lookup", "input": {"q": "lock"}}),
                                ]
                            } else if seat == "hard" {
                                vec![
                                    json!({"type": "thinking", "thinking": "deep", "signature": "sig-hard-1"}),
                                    json!({"type": "redacted_thinking", "data": "enc-hard-1"}),
                                    json!({"type": "text", "text": "HARD_MSG"}),
                                ]
                            } else {
                                vec![
                                    json!({"type": "thinking", "thinking": "quick math", "signature": "sig-easy-2"}),
                                    json!({"type": "text", "text": "2"}),
                                ]
                            };
                            Json(json!({
                                "id": format!("msg-{seat}"),
                                "type": "message",
                                "role": "assistant",
                                "model": body["model"],
                                "content": content,
                                "stop_reason": "end_turn",
                                "usage": {"input_tokens": 10, "output_tokens": 5}
                            }))
                        }
                    },
                ),
            );
        let _ = axum::serve(listener, app).await;
    });

    let mut group: RoutingGroup = serde_json::from_value(json!({
        "id": "claude-smart",
        "name": "Claude smart",
        "revision": 0,
        "client": "claude",
        "enabled": true,
        "members": [
            {"id": "hard", "providerId": "p-hard", "modelId": "hard-claude"},
            {"id": "easy", "providerId": "p-easy", "modelId": "easy-claude"}
        ],
        "defaultMemberId": "hard",
        "fallbackMemberIds": ["easy"],
        "intentRecognitionEnabled": true,
        "classifierTarget": {"providerId": "classifier", "modelId": "synthetic-classifier"},
        "classificationBudgetMs": 5000,
        "rules": [
            {"id": "hard", "name": "Hard", "description": "Hard tasks", "enabled": true, "targetMemberId": "hard"},
            {"id": "easy", "name": "Easy", "description": "Easy tasks", "enabled": true, "targetMemberId": "easy"}
        ],
        "affinity": "turn"
    }))?;
    group.template = Some(RoutingTemplate::Smart);
    let classifier = crate::provider::Provider::with_id(
        "classifier".into(),
        "Synthetic classifier".into(),
        json!({
            "apiFormat": "openai_chat",
            "auth": {"OPENAI_API_KEY": "synthetic-key"},
            "config": format!("model_provider = \"fixture\"\n[model_providers.fixture]\nbase_url = \"http://{address}/classifier/v1\"\nwire_api = \"chat\"")
        }),
        None,
    );
    let mk_target = |provider_id: &str,
                     model: &str,
                     seat: &str|
     -> Result<Target, Box<dyn std::error::Error>> {
        let mut upstream = crate::provider::Provider::with_id(
            provider_id.into(),
            provider_id.into(),
            json!({
                "apiFormat": "anthropic",
                "env": {
                    "ANTHROPIC_BASE_URL": format!("http://{address}/{seat}"),
                    "ANTHROPIC_AUTH_TOKEN": "synthetic-upstream"
                }
            }),
            None,
        );
        upstream.meta = Some(crate::provider::ProviderMeta {
            api_format: Some("anthropic".into()),
            ..Default::default()
        });
        Ok(Target {
            provider_id: provider_id.into(),
            model: model.into(),
            fixed_effort: None,
            upstream: Some(upstream),
            effort: Default::default(),
            url: format!("http://{address}/{seat}/v1/messages").parse()?,
            headers: Default::default(),
            official: false,
            credentials: None,
            scheduling: Arc::default(),
        })
    };
    let alias = group.alias();
    let session = Session {
        group,
        targets: vec![
            mk_target("p-hard", "hard-claude", "hard")?,
            mk_target("p-easy", "easy-claude", "easy")?,
        ],
        classifier: Some(classifier),
        client: reqwest::Client::builder().no_proxy().build()?,
        created: Instant::now(),
        bindings: Arc::default(),
    };
    let db = Arc::new(Database::memory()?);
    let runtime = Arc::new(Runtime::default());
    runtime.connections.install(&Receipt {
        app: "claude".into(),
        token: "synthetic-agent-token".into(),
        model: alias.clone(),
        model_map: Default::default(),
        visible_models: None,
        files: vec![],
        suspended: false,
        applied_at_ms: None,
    })?;
    let menu = Menu {
        token: "synthetic-menu-token".into(),
        models: Default::default(),
        default_model: Some(alias.clone()),
        omitted_entries: 0,
        context_settings: Default::default(),
        groups: HashMap::from([(alias.clone(), Arc::new(session))]),
    };
    runtime.set_menu(PublishedMenu::new(
        Arc::new(menu.clone()),
        db.routing_generation(),
    ))?;
    runtime.set_global(menu, db.routing_generation())?;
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
    let url = format!(
        "http://127.0.0.1:{}/connections/claude/v1/messages",
        info.port
    );

    // Turn 1: hard prompt -> routes to hard-claude
    let t1 = client
        .post(&url)
        .bearer_auth("synthetic-agent-token")
        .json(&json!({
            "model": &alias,
            "max_tokens": 64,
            "metadata": {"session_id": "claude-reclassify-conv"},
            "messages": [{"role": "user", "content": "Design distributed lock"}]
        }))
        .send()
        .await?;
    assert_eq!(t1.status(), StatusCode::OK);

    // Turn 2: easy prompt replaying signed thinking & redacted_thinking -> unpins, reclassifies easy, strips foreign blocks.
    let t2 = client
        .post(&url)
        .bearer_auth("synthetic-agent-token")
        .json(&json!({
            "model": &alias,
            "max_tokens": 64,
            "metadata": {"session_id": "claude-reclassify-conv"},
            "messages": [
                {"role": "user", "content": "Design distributed lock"},
                {"role": "assistant", "content": [
                    {"type": "thinking", "thinking": "deep", "signature": "sig-hard-1"},
                    {"type": "redacted_thinking", "data": "enc-hard-1"},
                    {"type": "text", "text": "HARD_MSG"}
                ]},
                {"role": "user", "content": "1+1=几?"}
            ]
        }))
        .send()
        .await?;
    assert_eq!(t2.status(), StatusCode::OK);
    let t2_trace = runtime.traces.snapshot()[0].clone();
    assert!(t2_trace.steps.iter().all(|s| s.kind != trace::Kind::Pinned));
    assert_eq!(t2_trace.classification_outcome.as_deref(), Some("matched"));
    assert_eq!(t2_trace.classification_result.as_deref(), Some("easy"));
    {
        let log = recorded.lock().expect("recorded");
        let (seat, sent) = log.last().expect("claude turn 2");
        assert_eq!(seat, "easy");
        let blocks = sent["messages"][1]["content"].as_array().unwrap();
        assert_eq!(blocks.len(), 1);
        assert_eq!(blocks[0]["type"], "text");
        assert_eq!(blocks[0]["text"], "HARD_MSG");
    }

    // Turn 3: hard follow-up -> switches back to hard, keeps hard's own signatures, strips easy's sig-easy-2.
    let t3 = client
        .post(&url)
        .bearer_auth("synthetic-agent-token")
        .json(&json!({
            "model": &alias,
            "max_tokens": 64,
            "metadata": {"session_id": "claude-reclassify-conv"},
            "messages": [
                {"role": "user", "content": "Design distributed lock"},
                {"role": "assistant", "content": [
                    {"type": "thinking", "thinking": "deep", "signature": "sig-hard-1"},
                    {"type": "redacted_thinking", "data": "enc-hard-1"},
                    {"type": "text", "text": "HARD_MSG"}
                ]},
                {"role": "user", "content": "1+1=几?"},
                {"role": "assistant", "content": [
                    {"type": "thinking", "thinking": "quick math", "signature": "sig-easy-2"},
                    {"type": "text", "text": "2"}
                ]},
                {"role": "user", "content": "Analyze race condition"}
            ]
        }))
        .send()
        .await?;
    assert_eq!(t3.status(), StatusCode::OK);
    let t3_trace = runtime.traces.snapshot()[0].clone();
    assert!(t3_trace.steps.iter().all(|s| s.kind != trace::Kind::Pinned));
    assert_eq!(t3_trace.classification_result.as_deref(), Some("hard"));
    {
        let log = recorded.lock().expect("recorded");
        let (seat, sent) = log.last().expect("claude turn 3");
        assert_eq!(seat, "hard");
        let t1_blocks = sent["messages"][1]["content"].as_array().unwrap();
        assert!(t1_blocks.iter().any(|b| b["signature"] == "sig-hard-1"));
        assert!(t1_blocks.iter().any(|b| b["data"] == "enc-hard-1"));
        let t2_blocks = sent["messages"][3]["content"].as_array().unwrap();
        assert!(!t2_blocks.iter().any(|b| b["signature"] == "sig-easy-2"));
        assert!(t2_blocks.iter().any(|b| b["text"] == "2"));
    }

    // Turn 4: active tool_result stays pinned on hard and keeps hard's own signatures (including sig-hard-3).
    let t4 = client
        .post(&url)
        .bearer_auth("synthetic-agent-token")
        .json(&json!({
            "model": &alias,
            "max_tokens": 64,
            "metadata": {"session_id": "claude-reclassify-conv"},
            "messages": [
                {"role": "user", "content": "Design distributed lock"},
                {"role": "assistant", "content": [
                    {"type": "thinking", "thinking": "deep", "signature": "sig-hard-1"},
                    {"type": "redacted_thinking", "data": "enc-hard-1"},
                    {"type": "text", "text": "HARD_MSG"}
                ]},
                {"role": "user", "content": "1+1=几?"},
                {"role": "assistant", "content": [
                    {"type": "thinking", "thinking": "quick math", "signature": "sig-easy-2"},
                    {"type": "text", "text": "2"}
                ]},
                {"role": "user", "content": "Analyze race condition"},
                {"role": "assistant", "content": [
                    {"type": "thinking", "thinking": "trace lock", "signature": "sig-hard-3"},
                    {"type": "tool_use", "id": "toolu-hard-3", "name": "lookup", "input": {"q": "lock"}}
                ]},
                {"role": "user", "content": [
                    {"type": "tool_result", "tool_use_id": "toolu-hard-3", "content": "ok"}
                ]}
            ]
        }))
        .send()
        .await?;
    assert_eq!(t4.status(), StatusCode::OK);
    let t4_trace = runtime.traces.snapshot()[0].clone();
    assert!(t4_trace.steps.iter().any(|s| s.kind == trace::Kind::Pinned));
    {
        let log = recorded.lock().expect("recorded");
        let (seat, sent) = log.last().expect("claude turn 4");
        assert_eq!(seat, "hard");
        assert!(sent["messages"][1]["content"]
            .as_array()
            .unwrap()
            .iter()
            .any(|b| b["signature"] == "sig-hard-1"));
        assert!(!sent["messages"][3]["content"]
            .as_array()
            .unwrap()
            .iter()
            .any(|b| b["signature"] == "sig-easy-2"));
        assert!(sent["messages"][5]["content"]
            .as_array()
            .unwrap()
            .iter()
            .any(|b| b["signature"] == "sig-hard-3"));
    }

    server.stop().await?;
    task.abort();
    Ok(())
}

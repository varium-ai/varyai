use super::*;

#[tokio::test]
#[serial_test::serial]
async fn withdrawing_gateway_publication_removes_the_group_from_both_gateway_catalogs(
) -> Result<(), Box<dyn std::error::Error>> {
    use crate::{
        database::Database,
        proxy::{
            gateway::{KeyPolicy, Period},
            security::{
                get_security_runtime, runtime::set_security_runtime_for_test, SecurityRuntimeConfig,
            },
            server::ProxyServer,
            ProxyConfig,
        },
    };
    use axum::{routing::post, Json, Router};
    use std::sync::atomic::{AtomicUsize, Ordering};

    struct RestoreSecurity(SecurityRuntimeConfig);
    impl Drop for RestoreSecurity {
        fn drop(&mut self) {
            set_security_runtime_for_test(self.0.clone());
        }
    }
    let _restore = RestoreSecurity((*get_security_runtime()).clone());
    set_security_runtime_for_test(SecurityRuntimeConfig::default());
    let calls = Arc::new(AtomicUsize::new(0));
    let observed = calls.clone();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let address = listener.local_addr()?;
    let fixture = tokio::spawn(async move {
        let _ = axum::serve(listener, Router::new().route("/responses", post(move || {
            observed.fetch_add(1, Ordering::SeqCst);
            std::future::ready(Json(json!({"id":"synthetic-response","object":"response","status":"completed","output":[]})))
        }))).await;
    });
    let db = Arc::new(Database::memory()?);
    let key = db.create_gateway_key(KeyPolicy {
        name: "Synthetic publication".into(),
        models: vec![],
        all_models: true,
        token_limit: None,
        period: Period::Never,
    })?;
    let runtime = Arc::new(Runtime::default());
    let mut menu = global_tests::menu(&format!("http://{address}/responses"));
    let alias = global_tests::group().alias();
    runtime.set_global(menu.clone(), db.routing_generation())?;
    runtime
        .connections
        .install(&crate::services::agent_connections::Receipt {
            app: "grokbuild".into(),
            token: "synthetic-agent-token".into(),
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
    let origin = format!("http://127.0.0.1:{}", info.port);
    let generation = json!({"model":alias,"input":"Synthetic request"});
    client
        .post(format!("{origin}/gateway/v1/responses"))
        .bearer_auth(&key.secret)
        .json(&generation)
        .send()
        .await?
        .error_for_status()?;
    for (path, key_name) in [
        ("/gateway/v1/models", "data"),
        ("/gateway/v1beta/models", "models"),
    ] {
        let catalog = client
            .get(format!("{origin}{path}"))
            .bearer_auth(&key.secret)
            .send()
            .await?
            .error_for_status()?
            .json::<Value>()
            .await?;
        assert_eq!(catalog[key_name].as_array().map(Vec::len), Some(1));
    }
    let session = menu
        .groups
        .get_mut(&alias)
        .ok_or("synthetic group missing")?;
    Arc::make_mut(session).group.enabled = false;
    db.invalidate_routing_resources();
    runtime.set_global(menu, db.routing_generation())?;
    for (path, key_name) in [
        ("/gateway/v1/models", "data"),
        ("/gateway/v1beta/models", "models"),
    ] {
        let catalog = client
            .get(format!("{origin}{path}"))
            .bearer_auth(&key.secret)
            .send()
            .await?
            .error_for_status()?
            .json::<Value>()
            .await?;
        assert_eq!(catalog[key_name], json!([]));
    }
    for path in [
        "/gateway/v1/responses".into(),
        "/gateway/v1/chat/completions".into(),
        "/gateway/v1/messages".into(),
        format!("/gateway/v1beta/models/{alias}:generateContent"),
    ] {
        let response = client
            .post(format!("{origin}{path}"))
            .bearer_auth(&key.secret)
            .json(&generation)
            .send()
            .await?;
        assert_eq!(response.status(), StatusCode::NOT_FOUND);
        assert_eq!(
            response.json::<Value>().await?["error"]["code"],
            "routing_model_unavailable"
        );
    }
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    client
        .post(format!("{origin}/connections/grokbuild/v1/responses"))
        .bearer_auth("synthetic-agent-token")
        .json(&generation)
        .send()
        .await?
        .error_for_status()?;
    assert_eq!(calls.load(Ordering::SeqCst), 2);
    server.stop().await?;
    fixture.abort();
    Ok(())
}

#[tokio::test]
#[serial_test::serial]
async fn gateway_catalog_and_inference_expose_direct_provider_models_without_exposing_unpublished_groups(
) -> Result<(), Box<dyn std::error::Error>> {
    use crate::{
        database::Database,
        proxy::{
            gateway::{KeyPolicy, Period},
            security::{
                get_security_runtime, runtime::set_security_runtime_for_test, SecurityRuntimeConfig,
            },
            server::ProxyServer,
            ProxyConfig,
        },
        services::intent_routing::menu::direct_id,
    };
    use axum::{routing::post, Json, Router};
    use std::sync::atomic::{AtomicUsize, Ordering};

    struct RestoreSecurity(SecurityRuntimeConfig);
    impl Drop for RestoreSecurity {
        fn drop(&mut self) {
            set_security_runtime_for_test(self.0.clone());
        }
    }
    let _restore = RestoreSecurity((*get_security_runtime()).clone());
    set_security_runtime_for_test(SecurityRuntimeConfig::default());

    let calls = Arc::new(AtomicUsize::new(0));
    let observed = calls.clone();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let address = listener.local_addr()?;
    let fixture = tokio::spawn(async move {
        let _ = axum::serve(
            listener,
            Router::new().route(
                "/responses",
                post(move || {
                    observed.fetch_add(1, Ordering::SeqCst);
                    std::future::ready(Json(json!({
                        "id": "synthetic-direct-response",
                        "object": "response",
                        "status": "completed",
                        "model": "exact-model",
                        "output": []
                    })))
                }),
            ),
        )
        .await;
    });

    let db = Arc::new(Database::memory()?);
    let all_key = db.create_gateway_key(KeyPolicy {
        name: "Synthetic all models".into(),
        models: vec![],
        all_models: true,
        token_limit: None,
        period: Period::Never,
    })?;
    let restricted_key = db.create_gateway_key(KeyPolicy {
        name: "Synthetic restricted".into(),
        models: vec!["vary-provider/unrelated".into()],
        all_models: false,
        token_limit: None,
        period: Period::Never,
    })?;

    let mut menu = global_tests::menu(&format!("http://{address}/responses"));
    let published_alias = global_tests::group().alias();
    let template = menu
        .groups
        .get(&published_alias)
        .ok_or("synthetic group missing")?
        .as_ref()
        .clone();

    let direct_key_id = direct_id("fixture", "exact-model");
    let direct_alias = format!("vary-provider/{direct_key_id}");
    let mut direct = template.clone();
    direct.group.id = direct_key_id.clone();
    direct.group.name = "Direct model".into();
    direct.group.enabled = false;
    direct.group.default_member_id = "direct".into();
    direct.group.members[0].id = "direct".into();
    direct.group.model_alias = None;
    direct.bindings = Arc::default();

    let unlisted_key_id = direct_id("fixture", "unlisted-model");
    let unlisted_alias = format!("vary-provider/{unlisted_key_id}");
    let mut unlisted = direct.clone();
    unlisted.group.id = unlisted_key_id.clone();
    unlisted.group.members[0].model_id = "unlisted-model".into();
    unlisted.targets[0].model = "unlisted-model".into();
    unlisted.bindings = Arc::default();

    let unpublished_id = "unpublished-direct-check";
    let unpublished_alias = format!("vary-auto/{unpublished_id}");
    let unpublished_spoof = format!("vary-provider/{unpublished_id}");
    let mut unpublished = template;
    unpublished.group.id = unpublished_id.into();
    unpublished.group.enabled = false;
    unpublished.group.model_alias = None;
    unpublished.bindings = Arc::default();

    menu.groups.insert(direct_alias.clone(), Arc::new(direct));
    menu.groups
        .insert(unlisted_alias.clone(), Arc::new(unlisted));
    menu.groups
        .insert(unpublished_alias.clone(), Arc::new(unpublished));
    menu.models.insert(
        global_tests::group().id,
        MenuModel {
            alias: published_alias.clone(),
            label: "Synthetic group".into(),
            description: "VaryAI routing group",
            order: 0,
        },
    );
    menu.models.insert(
        direct_key_id,
        MenuModel {
            alias: direct_alias.clone(),
            label: "exact-model".into(),
            description: "VaryAI direct provider model",
            order: 1,
        },
    );

    let runtime = Arc::new(Runtime::default());
    runtime.set_global(menu, db.routing_generation())?;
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
    let origin = format!("http://127.0.0.1:{}", info.port);

    let v1: Value = client
        .get(format!("{origin}/gateway/v1/models"))
        .bearer_auth(&all_key.secret)
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;
    let v1_rows = v1["data"].as_array().ok_or("missing data")?;
    let v1_ids: Vec<_> = v1_rows
        .iter()
        .filter_map(|row| row["id"].as_str())
        .collect();
    assert!(v1_ids.contains(&published_alias.as_str()));
    assert!(v1_ids.contains(&direct_alias.as_str()));
    assert!(!v1_ids.contains(&unlisted_alias.as_str()));
    assert!(!v1_ids.contains(&unpublished_alias.as_str()));
    let v1_name = |id: &str| {
        v1_rows
            .iter()
            .find(|row| row["id"].as_str() == Some(id))
            .and_then(|row| row["display_name"].as_str())
    };
    assert_eq!(v1_name(&published_alias), Some("Synthetic global"));
    assert_eq!(v1_name(&direct_alias), Some("exact-model"));

    let v1beta: Value = client
        .get(format!("{origin}/gateway/v1beta/models"))
        .bearer_auth(&all_key.secret)
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;
    let v1beta_rows = v1beta["models"].as_array().ok_or("missing models")?;
    let v1beta_ids: Vec<_> = v1beta_rows
        .iter()
        .filter_map(|row| row["name"].as_str().and_then(|n| n.strip_prefix("models/")))
        .collect();
    assert!(v1beta_ids.contains(&published_alias.as_str()));
    assert!(v1beta_ids.contains(&direct_alias.as_str()));
    assert!(!v1beta_ids.contains(&unlisted_alias.as_str()));
    assert!(!v1beta_ids.contains(&unpublished_alias.as_str()));
    let v1beta_name = |id: &str| {
        let name = format!("models/{id}");
        v1beta_rows
            .iter()
            .find(|row| row["name"].as_str() == Some(name.as_str()))
            .and_then(|row| row["displayName"].as_str())
    };
    assert_eq!(v1beta_name(&published_alias), Some("Synthetic global"));
    assert_eq!(v1beta_name(&direct_alias), Some("exact-model"));

    // All-models key can call the direct provider model.
    client
        .post(format!("{origin}/gateway/v1/responses"))
        .bearer_auth(&all_key.secret)
        .json(&json!({"model": direct_alias, "input": "Synthetic direct"}))
        .send()
        .await?
        .error_for_status()?;
    assert_eq!(calls.load(Ordering::SeqCst), 1);

    // Restricted key that does not allow the direct model is rejected.
    let forbidden = client
        .post(format!("{origin}/gateway/v1/responses"))
        .bearer_auth(&restricted_key.secret)
        .json(&json!({"model": direct_alias, "input": "Synthetic direct"}))
        .send()
        .await?;
    assert_eq!(forbidden.status(), StatusCode::FORBIDDEN);
    assert_eq!(calls.load(Ordering::SeqCst), 1);

    // Spoofing a vary-provider prefix for an unpublished routing group must fail closed.
    let spoof = client
        .post(format!("{origin}/gateway/v1/responses"))
        .bearer_auth(&all_key.secret)
        .json(&json!({"model": unpublished_spoof, "input": "Synthetic spoof"}))
        .send()
        .await?;
    assert_eq!(spoof.status(), StatusCode::NOT_FOUND);
    assert_eq!(calls.load(Ordering::SeqCst), 1);

    server.stop().await?;
    fixture.abort();
    Ok(())
}

#[tokio::test]
#[serial_test::serial]
async fn stale_codex_publications_reject_before_forwarding_and_recover_with_the_current_version(
) -> Result<(), Box<dyn std::error::Error>> {
    crate::proxy::security::runtime::ensure_security_runtime_for_test();
    use crate::{
        database::Database,
        provider::Provider,
        proxy::{server::ProxyServer, ProxyConfig},
    };
    use axum::{routing::post, Json, Router};
    use std::sync::atomic::{AtomicUsize, Ordering};

    let calls = Arc::new(AtomicUsize::new(0));
    let observed = calls.clone();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let address = listener.local_addr()?;
    let upstream = tokio::spawn(async move {
        let _ = axum::serve(listener, Router::new().route("/v1/responses", post(move || {
            observed.fetch_add(1, Ordering::SeqCst);
            std::future::ready(Json(json!({"id":"synthetic-response","object":"response","status":"completed","output":[]})))
        }))).await;
    });
    let directory = tempfile::tempdir()?;
    let manager = Arc::new(
        crate::proxy::providers::codex_oauth_auth::CodexOAuthManager::new(
            directory.path().to_owned(),
        ),
    );
    let provider = Provider::with_id(
        "synthetic".into(),
        "Synthetic".into(),
        json!({
            "auth":{"OPENAI_API_KEY":"synthetic-key"},"apiFormat":"openai_responses",
            "config":format!("model='synthetic-model'\nmodel_provider='synthetic'\n[model_providers.synthetic]\nbase_url='http://{address}/v1'\nwire_api='responses'")
        }),
        None,
    );
    let menu = Arc::new(
        crate::services::intent_routing::menu::prepare(manager, vec![provider], vec![], None)
            .await?,
    );
    let alias = menu.default_model.clone().ok_or("missing model")?;
    let db = Arc::new(Database::memory()?);
    let runtime = Arc::new(Runtime::default());
    runtime
        .native
        .prepare_checkpoints(&directory.path().join("checkpoint.key"))?;
    let publish = |generation| -> Result<(), String> {
        let published = PublishedMenu::new(menu.clone(), generation);
        runtime.set_menu(published.clone())?;
        runtime
            .native
            .publish_menu(
                published,
                json!({"models":[]}),
                std::collections::BTreeMap::from([(
                    "Synthetic readable model".into(),
                    alias.clone(),
                )]),
            )
            .map_err(str::to_owned)
    };
    publish(db.routing_generation())?;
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
    let request = |path: &str, token: &str| {
        client
            .post(format!("http://127.0.0.1:{}{path}", info.port))
            .bearer_auth(token)
            .json(&json!({"model":"Synthetic readable model","input":"Synthetic request"}))
    };
    for path in ["/intent/v1/responses", "/backend-api/codex/responses"] {
        assert_eq!(
            request(path, &menu.token).send().await?.status(),
            StatusCode::OK
        );
    }
    assert_eq!(calls.load(Ordering::SeqCst), 2);
    db.invalidate_routing_resources();
    for path in ["/intent/v1/responses", "/backend-api/codex/responses"] {
        let response = request(path, &menu.token).send().await?;
        assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(
            response.json::<Value>().await?["error"]["code"],
            "routing_catalog_stale"
        );
    }
    for path in ["/intent/v1/models", "/backend-api/codex/models"] {
        let response = client
            .get(format!("http://127.0.0.1:{}{path}", info.port))
            .bearer_auth(&menu.token)
            .send()
            .await?;
        assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
    }
    assert_eq!(
        request("/intent/v1/responses", "wrong-token")
            .send()
            .await?
            .status(),
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        calls.load(Ordering::SeqCst),
        2,
        "stale resources must not reach the upstream"
    );
    let previous = runtime.set_menu(PublishedMenu::new(menu.clone(), db.routing_generation()))?;
    runtime.restore_menu(previous);
    assert_eq!(
        request("/intent/v1/responses", &menu.token)
            .send()
            .await?
            .status(),
        StatusCode::SERVICE_UNAVAILABLE
    );
    publish(db.routing_generation())?;
    for path in ["/intent/v1/responses", "/backend-api/codex/responses"] {
        assert_eq!(
            request(path, &menu.token).send().await?.status(),
            StatusCode::OK
        );
    }
    assert_eq!(calls.load(Ordering::SeqCst), 4);
    server.stop().await?;
    upstream.abort();
    Ok(())
}

#[tokio::test]
async fn on_demand_refresher_recovers_stale_catalog_without_503(
) -> Result<(), Box<dyn std::error::Error>> {
    use crate::Database;
    use std::sync::atomic::Ordering;
    let db = Arc::new(Database::memory()?);
    let runtime = Arc::new(Runtime::default());
    let menu = Arc::new(Menu {
        token: "test-token".into(),
        models: HashMap::new(),
        default_model: None,
        omitted_entries: 0,
        context_settings: crate::services::intent_routing::context::Settings::default(),
        groups: HashMap::new(),
    });
    let (global_calls, menu_calls) = (
        Arc::new(std::sync::atomic::AtomicUsize::new(0)),
        Arc::new(std::sync::atomic::AtomicUsize::new(0)),
    );
    {
        let db = db.clone();
        let runtime_weak = Arc::downgrade(&runtime);
        let menu = menu.clone();
        let calls = global_calls.clone();
        runtime.set_global_refresher(Arc::new(move || {
            let db = db.clone();
            let runtime_weak = runtime_weak.clone();
            let menu = menu.clone();
            let calls = calls.clone();
            Box::pin(async move {
                calls.fetch_add(1, Ordering::SeqCst);
                let rt = runtime_weak.upgrade().ok_or("dropped")?;
                rt.set_global((*menu).clone(), db.routing_generation())
            })
        }));
    }
    {
        let db = db.clone();
        let runtime_weak = Arc::downgrade(&runtime);
        let menu = menu.clone();
        let calls = menu_calls.clone();
        runtime.set_menu_refresher(Some(Arc::new(move || {
            let db = db.clone();
            let runtime_weak = runtime_weak.clone();
            let menu = menu.clone();
            let calls = calls.clone();
            Box::pin(async move {
                calls.fetch_add(1, Ordering::SeqCst);
                let rt = runtime_weak.upgrade().ok_or("dropped")?;
                rt.set_menu(PublishedMenu::new(menu, db.routing_generation()))?;
                Ok(())
            })
        })));
    }
    runtime.set_global((*menu).clone(), db.routing_generation())?;
    runtime.set_menu(PublishedMenu::new(menu.clone(), db.routing_generation()))?;
    db.invalidate_routing_resources();
    assert!(!runtime.global_current(db.routing_generation()));
    assert!(runtime.ensure_global_current(&db).await);
    assert!(runtime.ensure_menu_current(&db).await);
    assert_eq!(global_calls.load(Ordering::SeqCst), 1);
    assert_eq!(menu_calls.load(Ordering::SeqCst), 1);
    assert!(runtime.global_current(db.routing_generation()));
    Ok(())
}

#[test]
fn side_request_follows_active_session_model() {
    let mut headers = http::HeaderMap::new();
    headers.insert(
        "x-codex-turn-metadata",
        http::HeaderValue::from_static(r#"{"thread_source":"thread_title"}"#),
    );
    assert!(trace::is_side_request(&headers));

    let runtime = Runtime::default();
    runtime.record_session_model("agent:codex", Some("conv-1"), "vary-auto/active-group");
    assert_eq!(
        runtime
            .side_session_alias("agent:codex", Some("conv-1"))
            .as_deref(),
        Some("vary-auto/active-group")
    );
    // Falls back to the consumer's most recent model when the side request omits session id.
    assert_eq!(
        runtime.side_session_alias("agent:codex", None).as_deref(),
        Some("vary-auto/active-group")
    );
}

#[tokio::test]
#[serial_test::serial]
async fn direct_model_side_request_follows_active_session_and_codex_config_across_entry_points(
) -> Result<(), Box<dyn std::error::Error>> {
    use crate::{
        database::Database,
        provider::Provider,
        proxy::{
            security::{
                get_security_runtime, runtime::set_security_runtime_for_test, SecurityRuntimeConfig,
            },
            server::ProxyServer,
            ProxyConfig,
        },
        services::agent_connections::Receipt,
    };
    use axum::{extract::Request, routing::post, Json, Router};
    use std::sync::{
        atomic::{AtomicUsize, Ordering},
        Mutex,
    };

    struct RestoreSecurity(SecurityRuntimeConfig);
    impl Drop for RestoreSecurity {
        fn drop(&mut self) {
            set_security_runtime_for_test(self.0.clone());
        }
    }
    let _restore_security = RestoreSecurity((*get_security_runtime()).clone());
    set_security_runtime_for_test(SecurityRuntimeConfig::default());

    let seen = Arc::new(Mutex::new(Vec::<(String, Value)>::new()));
    let observed = seen.clone();
    let official_calls = Arc::new(AtomicUsize::new(0));
    let observed_official = official_calls.clone();

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let address = listener.local_addr()?;
    let upstream = tokio::spawn(async move {
        let app = Router::new()
            .route(
                "/provider-a/v1/responses",
                post({
                    let observed = observed.clone();
                    move |request: Request| {
                        let observed = observed.clone();
                        async move {
                            let bytes = axum::body::to_bytes(request.into_body(), 1024 * 1024)
                                .await
                                .unwrap_or_default();
                            let body: Value = serde_json::from_slice(&bytes).unwrap_or_default();
                            if let Ok(mut guard) = observed.lock() {
                                guard.push(("provider-a".into(), body));
                            }
                            (
                                StatusCode::UNAUTHORIZED,
                                Json(json!({"error":{"message":"Synthetic 401"}})),
                            )
                        }
                    }
                }),
            )
            .route(
                "/provider-b/v1/responses",
                post({
                    let observed = observed.clone();
                    move |request: Request| {
                        let observed = observed.clone();
                        async move {
                            let bytes = axum::body::to_bytes(request.into_body(), 1024 * 1024)
                                .await
                                .unwrap_or_default();
                            let body: Value = serde_json::from_slice(&bytes).unwrap_or_default();
                            if let Ok(mut guard) = observed.lock() {
                                guard.push(("provider-b".into(), body));
                            }
                            (
                                StatusCode::OK,
                                Json(json!({"id":"resp-b","object":"response","status":"completed","output":[]})),
                            )
                        }
                    }
                }),
            )
            .route(
                "/backend-api/codex/responses",
                post(move |request: Request| {
                    let observed_official = observed_official.clone();
                    async move {
                        observed_official.fetch_add(1, Ordering::SeqCst);
                        let bytes = axum::body::to_bytes(request.into_body(), 1024 * 1024)
                            .await
                            .unwrap_or_default();
                        let _ = bytes;
                        (
                            StatusCode::OK,
                            Json(json!({"id":"resp-official","object":"response","status":"completed","output":[]})),
                        )
                    }
                }),
            );
        let _ = axum::serve(listener, app).await;
    });

    let _origin =
        super::native_gateway::set_test_origin(format!("http://{address}/backend-api/codex"));

    let directory = tempfile::tempdir()?;
    let manager = Arc::new(
        crate::proxy::providers::codex_oauth_auth::CodexOAuthManager::new(
            directory.path().to_owned(),
        ),
    );
    let provider_a = Provider::with_id(
        "provider-a".into(),
        "Provider A".into(),
        json!({
            "auth":{"OPENAI_API_KEY":"synthetic-key-a"},"apiFormat":"openai_responses",
            "config":format!("model='model-a'\nmodel_provider='provider_a'\n[model_providers.provider_a]\nbase_url='http://{address}/provider-a/v1'\nwire_api='responses'")
        }),
        None,
    );
    let provider_b = Provider::with_id(
        "provider-b".into(),
        "Provider B".into(),
        json!({
            "auth":{"OPENAI_API_KEY":"synthetic-key-b"},"apiFormat":"openai_responses",
            "config":format!("model='model-b'\nmodel_provider='provider_b'\n[model_providers.provider_b]\nbase_url='http://{address}/provider-b/v1'\nwire_api='responses'")
        }),
        None,
    );
    let menu = Arc::new(
        crate::services::intent_routing::menu::prepare(
            manager,
            vec![provider_a, provider_b],
            vec![],
            None,
        )
        .await?,
    );
    let alias_a = format!(
        "vary-provider/{}",
        crate::services::intent_routing::menu::direct_id("provider-a", "model-a")
    );
    let alias_b = format!(
        "vary-provider/{}",
        crate::services::intent_routing::menu::direct_id("provider-b", "model-b")
    );
    assert!(menu.groups.contains_key(&alias_a));
    assert!(menu.groups.contains_key(&alias_b));

    let db = Arc::new(Database::memory()?);
    let runtime = Arc::new(Runtime::default());
    runtime
        .native
        .prepare_checkpoints(&directory.path().join("checkpoint.key"))?;
    let published = PublishedMenu::new(menu.clone(), db.routing_generation());
    runtime.set_menu(published.clone())?;
    runtime.set_global((*menu).clone(), db.routing_generation())?;
    runtime
        .native
        .publish_menu(
            published,
            json!({"models":[]}),
            std::collections::BTreeMap::from([
                ("provider-a/model-a".into(), alias_a.clone()),
                ("provider-b/model-b".into(), alias_b.clone()),
            ]),
        )
        .map_err(|_| "publish_menu failed")?;
    runtime.connections.install(&Receipt {
        app: "grokbuild".into(),
        token: "synthetic-agent-token".into(),
        model: alias_b.clone(),
        model_map: Default::default(),
        visible_models: None,
        files: vec![],
        suspended: false,
        applied_at_ms: None,
    })?;

    let codex_config = directory.path().join("config.toml");
    std::fs::write(&codex_config, "model = \"provider-b/model-b\"\n")?;
    runtime.native.set_codex_config_path(&codex_config);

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
    let origin = format!("http://127.0.0.1:{}", info.port);

    // 1. Cold-start thread_title on /intent/v1/responses before any main turn uses config.toml model (provider-b).
    let resp = client
        .post(format!("{origin}/intent/v1/responses"))
        .bearer_auth(&menu.token)
        .header(
            "x-codex-turn-metadata",
            r#"{"thread_source":"thread_title"}"#,
        )
        .json(&json!({"model":"provider-a/model-a","input":"Generate title"}))
        .send()
        .await?;
    assert_eq!(
        resp.status(),
        StatusCode::OK,
        "cold-start /intent thread_title must use configured model B"
    );

    // 2. Cold-start thread_title on /backend-api/codex/responses before any main turn uses config.toml model (provider-b).
    let resp = client
        .post(format!("{origin}/backend-api/codex/responses"))
        .bearer_auth("synthetic-native-token")
        .header(
            "x-codex-turn-metadata",
            r#"{"thread_source":"thread_title"}"#,
        )
        .json(&json!({"model":"gpt-5.6-luna","input":"Generate title"}))
        .send()
        .await?;
    assert_eq!(
        resp.status(),
        StatusCode::OK,
        "cold-start /backend-api/codex thread_title must use configured model B"
    );

    // 3. When config.toml points to a native official model (or is malformed), cold-start /backend-api/codex must NOT hijack.
    std::fs::write(&codex_config, "model = \"gpt-6.2-native\"\n")?;
    let resp = client
        .post(format!("{origin}/backend-api/codex/responses"))
        .bearer_auth("synthetic-native-token")
        .header(
            "x-codex-turn-metadata",
            r#"{"thread_source":"thread_title"}"#,
        )
        .json(&json!({"model":"gpt-5.6-luna","input":"Generate title"}))
        .send()
        .await?;
    assert_eq!(resp.status(), StatusCode::OK);
    assert_eq!(official_calls.load(Ordering::SeqCst), 1);

    // Malformed config.toml gracefully falls back without error.
    std::fs::write(&codex_config, "model = [invalid\n")?;
    let resp = client
        .post(format!("{origin}/intent/v1/responses"))
        .bearer_auth(&menu.token)
        .header(
            "x-codex-turn-metadata",
            r#"{"thread_source":"thread_title"}"#,
        )
        .json(&json!({"model":"provider-b/model-b","input":"Generate title"}))
        .send()
        .await?;
    assert_eq!(resp.status(), StatusCode::OK);

    // 4. Main turn on /intent/v1/responses with direct model B -> subsequent thread_title asking for model A routes to B.
    let resp = client
        .post(format!("{origin}/intent/v1/responses"))
        .bearer_auth(&menu.token)
        .header("session_id", "intent-sess-1")
        .json(&json!({"model":"provider-b/model-b","input":"Main turn"}))
        .send()
        .await?;
    assert_eq!(resp.status(), StatusCode::OK);
    let resp = client
        .post(format!("{origin}/intent/v1/responses"))
        .bearer_auth(&menu.token)
        .header("session_id", "intent-sess-1")
        .header(
            "x-codex-turn-metadata",
            r#"{"thread_source":"thread_title"}"#,
        )
        .json(&json!({"model":"provider-a/model-a","input":"Generate title"}))
        .send()
        .await?;
    assert_eq!(
        resp.status(),
        StatusCode::OK,
        "thread_title after direct-model main turn on /intent must route to B"
    );

    // 5. Main turn on /backend-api/codex/responses with direct model B -> thread_title routes to B;
    //    then main turn on native official model -> subsequent thread_title passes through to official.
    let resp = client
        .post(format!("{origin}/backend-api/codex/responses"))
        .bearer_auth("synthetic-native-token")
        .header("session_id", "native-sess-1")
        .json(&json!({"model":"provider-b/model-b","input":"Main turn on Vary"}))
        .send()
        .await?;
    assert_eq!(resp.status(), StatusCode::OK);
    let resp = client
        .post(format!("{origin}/backend-api/codex/responses"))
        .bearer_auth("synthetic-native-token")
        .header("session_id", "native-sess-1")
        .header(
            "x-codex-turn-metadata",
            r#"{"thread_source":"thread_title"}"#,
        )
        .json(&json!({"model":"gpt-5.6-luna","input":"Generate title"}))
        .send()
        .await?;
    assert_eq!(resp.status(), StatusCode::OK);

    let resp = client
        .post(format!("{origin}/backend-api/codex/responses"))
        .bearer_auth("synthetic-native-token")
        .header("session_id", "native-sess-2")
        .json(&json!({"model":"gpt-6.2-native","input":"Main turn on official"}))
        .send()
        .await?;
    assert_eq!(resp.status(), StatusCode::OK);
    assert_eq!(official_calls.load(Ordering::SeqCst), 2);
    let resp = client
        .post(format!("{origin}/backend-api/codex/responses"))
        .bearer_auth("synthetic-native-token")
        .header("session_id", "native-sess-2")
        .header(
            "x-codex-turn-metadata",
            r#"{"thread_source":"thread_title"}"#,
        )
        .json(&json!({"model":"gpt-5.6-luna","input":"Generate title"}))
        .send()
        .await?;
    assert_eq!(resp.status(), StatusCode::OK);
    assert_eq!(
        official_calls.load(Ordering::SeqCst),
        3,
        "thread_title after native official main turn must not be hijacked to previous Vary model"
    );

    // 6. Shared Agent connection (/connections/grokbuild/v1/responses) with direct model B -> side request asking for model A routes to B.
    let resp = client
        .post(format!("{origin}/connections/grokbuild/v1/responses"))
        .bearer_auth("synthetic-agent-token")
        .header("session_id", "agent-sess-1")
        .json(&json!({"model":alias_b,"input":"Agent main turn"}))
        .send()
        .await?;
    assert_eq!(resp.status(), StatusCode::OK);
    let resp = client
        .post(format!("{origin}/connections/grokbuild/v1/responses"))
        .bearer_auth("synthetic-agent-token")
        .header("session_id", "agent-sess-1")
        .header(
            "x-codex-turn-metadata",
            r#"{"thread_source":"thread_title"}"#,
        )
        .json(&json!({"model":alias_a,"input":"Generate title"}))
        .send()
        .await?;
    assert_eq!(
        resp.status(),
        StatusCode::OK,
        "shared connection side request must follow direct model B"
    );

    {
        let guard = seen.lock().map_err(|_| "lock poisoned")?;
        assert!(
            guard.iter().all(|(provider, _)| provider == "provider-b"),
            "all managed requests must land on provider-b, got: {guard:?}"
        );
    }

    server.stop().await?;
    upstream.abort();
    Ok(())
}

#[test]
fn menu_resolve_group_and_side_session_route_handle_direct_and_native_transitions(
) -> Result<(), Box<dyn std::error::Error>> {
    let mut headers = http::HeaderMap::new();
    headers.insert(
        "x-codex-turn-metadata",
        http::HeaderValue::from_static(r#"{"thread_source":"thread_summary"}"#),
    );
    assert!(trace::is_side_request(&headers));

    let client = reqwest::Client::builder().no_proxy().build()?;
    let make_session = |id: &str| -> Result<Arc<Session>, Box<dyn std::error::Error>> {
        let group: RoutingGroup = serde_json::from_value(json!({
            "id":id,"name":id,"revision":0,"client":"codex","enabled":false,
            "members":[{"id":"m","providerId":"p","modelId":"m"}],
            "defaultMemberId":"m","fallbackMemberIds":[],
            "intentRecognitionEnabled":false,"classifierTarget":null,"classificationBudgetMs":2000,"rules":[]
        }))?;
        Ok(Arc::new(Session {
            group,
            targets: vec![],
            classifier: None,
            client: client.clone(),
            created: Instant::now(),
            bindings: Arc::default(),
        }))
    };

    let direct_only = make_session("direct-only")?;
    let auto_only = make_session("auto-only")?;
    let exact_provider = make_session("both-provider")?;
    let exact_auto = make_session("both-auto")?;
    let menu = Menu {
        token: "tok".into(),
        models: HashMap::new(),
        default_model: None,
        omitted_entries: 0,
        context_settings: Default::default(),
        groups: HashMap::from([
            ("vary-provider/direct-only".into(), direct_only),
            ("vary-auto/auto-only".into(), auto_only),
            ("vary-provider/both".into(), exact_provider),
            ("vary-auto/both".into(), exact_auto),
        ]),
    };

    assert_eq!(
        menu.resolve_group("vary-auto/direct-only")
            .map(|s| s.group.id.clone()),
        Some("direct-only".into())
    );
    assert_eq!(
        menu.resolve_group("vary-provider/auto-only")
            .map(|s| s.group.id.clone()),
        Some("auto-only".into())
    );
    assert_eq!(
        menu.resolve_group("vary-auto/both")
            .map(|s| s.group.id.clone()),
        Some("both-auto".into())
    );
    assert_eq!(
        menu.resolve_group("vary-provider/both")
            .map(|s| s.group.id.clone()),
        Some("both-provider".into())
    );

    let runtime = Runtime::default();
    assert_eq!(
        runtime.side_session_route("native-codex:w1", Some("s1")),
        SideSessionRoute::Unknown
    );
    runtime.record_session_model("native-codex:w1", Some("s1"), "vary-provider/direct-only");
    assert_eq!(
        runtime.side_session_route("native-codex:w1", Some("s1")),
        SideSessionRoute::Managed("vary-provider/direct-only".into())
    );
    runtime.record_native_session("native-codex:w1", Some("s1"));
    assert_eq!(
        runtime.side_session_route("native-codex:w1", Some("s1")),
        SideSessionRoute::Native
    );
    assert_eq!(
        runtime.side_session_alias("native-codex:w1", Some("s1")),
        None
    );
    Ok(())
}

#[tokio::test]
#[serial_test::serial]
async fn side_request_redirection_respects_group_member_policy(
) -> Result<(), Box<dyn std::error::Error>> {
    use crate::{
        database::Database,
        provider::Provider,
        proxy::{
            gateway::{KeyPolicy, Period},
            security::{
                get_security_runtime, runtime::set_security_runtime_for_test, SecurityRuntimeConfig,
            },
            server::ProxyServer,
            ProxyConfig,
        },
        services::agent_connections::Receipt,
    };
    use axum::{routing::post, Json, Router};
    use std::sync::atomic::{AtomicUsize, Ordering};

    struct RestoreSecurity(SecurityRuntimeConfig);
    impl Drop for RestoreSecurity {
        fn drop(&mut self) {
            set_security_runtime_for_test(self.0.clone());
        }
    }
    let _restore_security = RestoreSecurity((*get_security_runtime()).clone());
    set_security_runtime_for_test(SecurityRuntimeConfig::default());

    let a_calls = Arc::new(AtomicUsize::new(0));
    let b_calls = Arc::new(AtomicUsize::new(0));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let address = listener.local_addr()?;
    let upstream = tokio::spawn({
        let a_calls = a_calls.clone();
        let b_calls = b_calls.clone();
        async move {
            let app = Router::new()
                .route(
                    "/a/v1/responses",
                    post(move || {
                        a_calls.fetch_add(1, Ordering::SeqCst);
                        std::future::ready(Json(json!({"id":"resp-a","object":"response","status":"completed","output":[]})))
                    }),
                )
                .route(
                    "/b/v1/responses",
                    post(move || {
                        b_calls.fetch_add(1, Ordering::SeqCst);
                        std::future::ready(Json(json!({"id":"resp-b","object":"response","status":"completed","output":[]})))
                    }),
                );
            let _ = axum::serve(listener, app).await;
        }
    });

    let directory = tempfile::tempdir()?;
    let manager = Arc::new(
        crate::proxy::providers::codex_oauth_auth::CodexOAuthManager::new(
            directory.path().to_owned(),
        ),
    );
    let provider_a = Provider::with_id(
        "pa".into(),
        "PA".into(),
        json!({
            "auth":{"OPENAI_API_KEY":"k-a"},"apiFormat":"openai_responses",
            "config":format!("model='ma'\nmodel_provider='pa'\n[model_providers.pa]\nbase_url='http://{address}/a/v1'\nwire_api='responses'")
        }),
        None,
    );
    let provider_b = Provider::with_id(
        "pb".into(),
        "PB".into(),
        json!({
            "auth":{"OPENAI_API_KEY":"k-b"},"apiFormat":"openai_responses",
            "config":format!("model='mb'\nmodel_provider='pb'\n[model_providers.pb]\nbase_url='http://{address}/b/v1'\nwire_api='responses'")
        }),
        None,
    );
    let menu = crate::services::intent_routing::menu::prepare(
        manager,
        vec![provider_a, provider_b],
        vec![],
        None,
    )
    .await?;
    let alias_a = format!(
        "vary-provider/{}",
        crate::services::intent_routing::menu::direct_id("pa", "ma")
    );
    let alias_b = format!(
        "vary-provider/{}",
        crate::services::intent_routing::menu::direct_id("pb", "mb")
    );

    let db = Arc::new(Database::memory()?);
    let key = db.create_gateway_key(KeyPolicy {
        name: "Allow only A".into(),
        models: vec![alias_a.clone()],
        all_models: false,
        token_limit: None,
        period: Period::Never,
    })?;
    db.bind_gateway_agent("grokbuild", Some(&key.key.id))?;

    let runtime = Arc::new(Runtime::default());
    runtime.set_global(menu, db.routing_generation())?;
    runtime.connections.install(&Receipt {
        app: "grokbuild".into(),
        token: "synthetic-policy-token".into(),
        model: alias_a.clone(),
        model_map: Default::default(),
        visible_models: None,
        files: vec![],
        suspended: false,
        applied_at_ms: None,
    })?;
    // 1. Active session on forbidden B -> fail closed with 403 (never reach B).
    runtime.record_session_model("agent:grokbuild", Some("sess-policy"), &alias_b);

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
    let denied = client
        .post(format!(
            "http://127.0.0.1:{}/connections/grokbuild/v1/responses",
            info.port
        ))
        .bearer_auth("synthetic-policy-token")
        .header("session_id", "sess-policy")
        .header(
            "x-codex-turn-metadata",
            r#"{"thread_source":"thread_title"}"#,
        )
        .json(&json!({"model":alias_a,"input":"Generate title"}))
        .send()
        .await?;
    assert_eq!(denied.status(), StatusCode::FORBIDDEN);
    assert_eq!(
        denied.json::<Value>().await?["error"]["code"],
        "model_not_allowed"
    );
    assert_eq!(a_calls.load(Ordering::SeqCst), 0);
    assert_eq!(
        b_calls.load(Ordering::SeqCst),
        0,
        "side-request redirection must not bypass GroupMemberPolicy"
    );

    // 2. Active session on permitted A (even recorded as vary-auto/{id}) -> authorizes via resolve_group
    //    and succeeds even when the side request asked for forbidden wire model alias_b.
    let auto_alias_a = alias_a.replacen("vary-provider/", "vary-auto/", 1);
    runtime.record_session_model("agent:grokbuild", Some("sess-policy"), &auto_alias_a);
    let allowed = client
        .post(format!(
            "http://127.0.0.1:{}/connections/grokbuild/v1/responses",
            info.port
        ))
        .bearer_auth("synthetic-policy-token")
        .header("session_id", "sess-policy")
        .header(
            "x-codex-turn-metadata",
            r#"{"thread_source":"thread_title"}"#,
        )
        .json(&json!({"model":alias_b,"input":"Generate title"}))
        .send()
        .await?;
    assert_eq!(allowed.status(), StatusCode::OK);
    assert_eq!(a_calls.load(Ordering::SeqCst), 1);
    assert_eq!(b_calls.load(Ordering::SeqCst), 0);

    server.stop().await?;
    upstream.abort();
    Ok(())
}

#[tokio::test]
#[serial_test::serial]
async fn intent_routing_and_native_passthrough_record_sanitized_failures_in_proxy_request_logs(
) -> Result<(), Box<dyn std::error::Error>> {
    use crate::{
        database::Database,
        proxy::{
            gateway::{KeyPolicy, Period},
            security::{
                get_security_runtime, runtime::set_security_runtime_for_test, SecurityRuntimeConfig,
            },
            server::ProxyServer,
            ProxyConfig,
        },
        services::agent_connections::Receipt,
        services::usage_stats::LogFilters,
    };
    use axum::{routing::post, Json, Router};
    use std::sync::atomic::{AtomicBool, Ordering};

    struct RestoreSecurity(SecurityRuntimeConfig);
    impl Drop for RestoreSecurity {
        fn drop(&mut self) {
            set_security_runtime_for_test(self.0.clone());
        }
    }
    let _restore = RestoreSecurity((*get_security_runtime()).clone());
    set_security_runtime_for_test(SecurityRuntimeConfig::default());

    let first_rejects = Arc::new(AtomicBool::new(true));
    let second_rejects = Arc::new(AtomicBool::new(true));
    let official_rejects = Arc::new(AtomicBool::new(true));

    let r1 = first_rejects.clone();
    let r2 = second_rejects.clone();
    let ro = official_rejects.clone();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let addr = listener.local_addr()?;
    let upstream = tokio::spawn(async move {
        let _ = axum::serve(
            listener,
            Router::new()
                .route(
                    "/first/responses",
                    post(move || {
                        let r1 = r1.clone();
                        async move {
                            if r1.load(Ordering::SeqCst) {
                                (
                                    StatusCode::UNAUTHORIZED,
                                    Json(json!({"error":{"message":"sk-live-secret-do-not-leak"}})),
                                )
                                    .into_response()
                            } else {
                                Json(json!({
                                    "id":"resp-first",
                                    "model":"first-model",
                                    "status":"completed",
                                    "output":[],
                                    "usage":{"input_tokens":10,"output_tokens":2}
                                }))
                                .into_response()
                            }
                        }
                    }),
                )
                .route(
                    "/second/responses",
                    post(move || {
                        let r2 = r2.clone();
                        async move {
                            if r2.load(Ordering::SeqCst) {
                                (
                                    StatusCode::UNAUTHORIZED,
                                    Json(json!({"error":{"message":"sk-live-secret-do-not-leak"}})),
                                )
                                    .into_response()
                            } else {
                                Json(json!({
                                    "id":"resp-second",
                                    "model":"second-model",
                                    "status":"completed",
                                    "output":[],
                                    "usage":{"input_tokens":12,"output_tokens":3}
                                }))
                                .into_response()
                            }
                        }
                    }),
                )
                .route(
                    "/backend-api/codex/responses",
                    post(move || {
                        let ro = ro.clone();
                        async move {
                            if ro.load(Ordering::SeqCst) {
                                (
                                    StatusCode::TOO_MANY_REQUESTS,
                                    Json(
                                        json!({"error":{"message":"official-secret-do-not-leak"}}),
                                    ),
                                )
                                    .into_response()
                            } else {
                                Json(json!({"id":"resp-official","status":"completed","output":[]}))
                                    .into_response()
                            }
                        }
                    }),
                ),
        )
        .await;
    });
    let _official_origin =
        native_gateway::set_test_origin(format!("http://{addr}/backend-api/codex"));

    let db = Arc::new(Database::memory()?);
    let failover_group: RoutingGroup = serde_json::from_value(json!({
        "id": "failover-group",
        "name": "Failover Group",
        "revision": 1,
        "client": "codex",
        "enabled": true,
        "routing": "ordered",
        "members": [
            {"id":"m1","providerId":"prov-1","modelId":"first-model"},
            {"id":"m2","providerId":"prov-2","modelId":"second-model"}
        ],
        "defaultMemberId": "m1",
        "fallbackMemberIds": ["m2"],
        "intentRecognitionEnabled": false,
        "classifierTarget": null,
        "classificationBudgetMs": 2000,
        "rules": []
    }))?;
    let policy_group: RoutingGroup = serde_json::from_value(json!({
        "id": "forbidden-group",
        "name": "Forbidden Group",
        "revision": 1,
        "client": "codex",
        "enabled": true,
        "routing": "ordered",
        "members": [{"id":"m3","providerId":"prov-3","modelId":"forbidden-model"}],
        "defaultMemberId": "m3",
        "fallbackMemberIds": [],
        "intentRecognitionEnabled": false,
        "classifierTarget": null,
        "classificationBudgetMs": 2000,
        "rules": []
    }))?;
    let failover_alias = failover_group.alias();
    let policy_alias = policy_group.alias();
    let make_target = |provider_id: &str, model: &str, suffix: &str| Target {
        fixed_effort: None,
        provider_id: provider_id.into(),
        model: model.into(),
        upstream: None,
        effort: Default::default(),
        url: format!("http://{addr}{suffix}")
            .parse()
            .expect("target url"),
        headers: Default::default(),
        official: false,
        credentials: None,
        scheduling: Arc::new(scheduling::Scheduling::new(false)),
    };
    let mut menu = Menu {
        token: "synthetic-fail-menu".into(),
        models: HashMap::new(),
        default_model: None,
        omitted_entries: 0,
        context_settings: Default::default(),
        groups: HashMap::new(),
    };
    menu.groups.insert(
        failover_alias.clone(),
        Arc::new(Session {
            group: failover_group,
            targets: vec![
                make_target("prov-1", "first-model", "/first/responses"),
                make_target("prov-2", "second-model", "/second/responses"),
            ],
            classifier: None,
            client: reqwest::Client::builder().no_proxy().build()?,
            created: Instant::now(),
            bindings: Arc::default(),
        }),
    );
    menu.groups.insert(
        policy_alias.clone(),
        Arc::new(Session {
            group: policy_group,
            targets: vec![make_target("prov-3", "forbidden-model", "/first/responses")],
            classifier: None,
            client: reqwest::Client::builder().no_proxy().build()?,
            created: Instant::now(),
            bindings: Arc::default(),
        }),
    );

    let key = db.create_gateway_key(KeyPolicy {
        name: "Allow failover only".into(),
        models: vec![failover_alias.clone()],
        all_models: false,
        token_limit: None,
        period: Period::Never,
    })?;
    db.bind_gateway_agent("grokbuild", Some(&key.key.id))?;

    let runtime = Arc::new(Runtime::default());
    let published = PublishedMenu::new(Arc::new(menu.clone()), db.routing_generation());
    runtime.set_global(menu, db.routing_generation())?;
    runtime.set_menu(published)?;
    runtime.connections.install(&Receipt {
        app: "grokbuild".into(),
        token: "synthetic-grokbuild-token".into(),
        model: failover_alias.clone(),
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
    let origin = format!("http://127.0.0.1:{}", info.port);

    // 1. Failover exhaustion: both candidates return 401 -> 1 sanitized 401 row logged for prov-2.
    let resp_401 = client
        .post(format!("{origin}/intent/v1/responses"))
        .bearer_auth("synthetic-fail-menu")
        .json(&json!({"model":failover_alias,"input":"hi","stream":false}))
        .send()
        .await?;
    assert_eq!(resp_401.status(), StatusCode::UNAUTHORIZED);

    // 2. Failover-then-succeed: candidate 1 returns 401, candidate 2 returns 200 -> only 1 200 row logged.
    second_rejects.store(false, Ordering::SeqCst);
    let resp_ok = client
        .post(format!("{origin}/intent/v1/responses"))
        .bearer_auth("synthetic-fail-menu")
        .json(&json!({"model":failover_alias,"input":"hi 2","stream":false}))
        .send()
        .await?;
    assert_eq!(resp_ok.status(), StatusCode::OK);
    let _ = resp_ok.bytes().await?;

    // 3. Local policy 403 -> 1 403 row logged via /connections/grokbuild.
    let resp_403 = client
        .post(format!("{origin}/connections/grokbuild/v1/responses"))
        .bearer_auth("synthetic-grokbuild-token")
        .json(&json!({"model":policy_alias,"input":"blocked","stream":false}))
        .send()
        .await?;
    assert_eq!(resp_403.status(), StatusCode::FORBIDDEN);

    // 4. Unrouted 404 -> 1 404 row logged with provider_id=_routing and readable provider_name.
    let resp_404 = client
        .post(format!("{origin}/intent/v1/responses"))
        .bearer_auth("synthetic-fail-menu")
        .json(&json!({"model":"vary-auto/nonexistent-group","input":"missing"}))
        .send()
        .await?;
    assert_eq!(resp_404.status(), StatusCode::NOT_FOUND);

    // 5. Native Codex official passthrough 429 -> 1 429 row logged with native-codex-official.
    let resp_native = client
        .post(format!("{origin}/backend-api/codex/responses"))
        .bearer_auth("synthetic-codex-token")
        .json(&json!({"model":"gpt-5.6-luna","input":"title","stream":false}))
        .send()
        .await?;
    assert_eq!(resp_native.status(), StatusCode::TOO_MANY_REQUESTS);

    let logs = match tokio::time::timeout(Duration::from_secs(3), async {
        loop {
            let page = db.get_request_logs(&LogFilters::default(), 0, 50)?;
            if page.total == 5 {
                return Ok::<_, crate::error::AppError>(page.data);
            }
            tokio::time::sleep(Duration::from_millis(15)).await;
        }
    })
    .await
    {
        Ok(res) => res?,
        Err(_) => {
            let page = db.get_request_logs(&LogFilters::default(), 0, 50)?;
            let summary = page
                .data
                .iter()
                .map(|r| {
                    format!(
                        "{}:{} status={} err={:?}",
                        r.app_type, r.provider_id, r.status_code, r.error_message
                    )
                })
                .collect::<Vec<_>>();
            return Err(format!("expected 5 logs, got {}: {summary:?}", page.total).into());
        }
    };

    assert_eq!(logs.len(), 5);
    for row in &logs {
        if let Some(msg) = &row.error_message {
            assert!(
                !msg.contains("sk-live-secret-do-not-leak")
                    && !msg.contains("official-secret-do-not-leak"),
                "upstream secrets/bodies must never be stored in error_message: {msg}"
            );
        }
    }
    assert!(logs.iter().any(|r| {
        r.app_type == "codex"
            && r.provider_id == "prov-2"
            && r.model == "second-model"
            && r.status_code == 401
    }));
    assert!(logs
        .iter()
        .any(|r| r.app_type == "codex" && r.provider_id == "prov-2" && r.status_code == 200));
    assert!(
        !logs
            .iter()
            .any(|r| r.provider_id == "prov-1" && r.status_code != 200),
        "recovered failover must not log intermediate 401 failure row"
    );
    assert!(logs
        .iter()
        .any(|r| r.app_type == "grokbuild" && r.status_code == 403));
    assert!(logs.iter().any(|r| {
        r.app_type == "codex"
            && r.provider_id == "_routing"
            && r.provider_name.as_deref() == Some("VaryAI Routing")
            && r.status_code == 404
    }));
    assert!(logs.iter().any(|r| {
        r.app_type == "codex"
            && r.provider_id == "native-codex-official"
            && r.provider_name.as_deref() == Some("Codex (Official)")
            && r.status_code == 429
    }));

    server.stop().await?;
    upstream.abort();
    Ok(())
}

use super::*;
use crate::{
    app_config::AppType,
    database::Database,
    proxy::{
        intent::{Menu, Session, Target},
        server::ProxyServer,
        ProxyConfig,
    },
    services::{agent_connections::Receipt, intent_routing::RoutingGroup},
};
use axum::{
    http::{header, StatusCode},
    response::IntoResponse,
    routing::post,
    Json, Router,
};
use futures::StreamExt;
use serde_json::json;
use std::{
    collections::{BTreeMap, HashMap},
    sync::Arc,
    time::{Duration, Instant},
};

fn synthetic_group() -> RoutingGroup {
    serde_json::from_value(json!({
        "id": "diag-fixture",
        "name": "Synthetic diagnostics",
        "revision": 0,
        "client": "codex",
        "enabled": true,
        "members": [{"id": "a", "providerId": "fixture-provider", "modelId": "exact-model"}],
        "defaultMemberId": "a",
        "fallbackMemberIds": [],
        "intentRecognitionEnabled": false,
        "classifierTarget": null,
        "classificationBudgetMs": 2000,
        "patience": -1,
        "rules": [],
        "levels": ["low", "max"]
    }))
    .unwrap()
}

fn synthetic_menu(url: &str, api_format: &str) -> Menu {
    let group = synthetic_group();
    let mut provider = crate::provider::Provider::with_id(
        "fixture-provider".into(),
        "Synthetic upstream".into(),
        json!({"env": {"ANTHROPIC_BASE_URL": url, "ANTHROPIC_API_KEY": "sk-synthetic-upstream"}}),
        None,
    );
    provider.meta = Some(crate::provider::ProviderMeta {
        api_format: Some(api_format.into()),
        ..Default::default()
    });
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
                    provider_id: "fixture-provider".into(),
                    model: "exact-model".into(),
                    upstream: Some(provider),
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

fn connection_receipt(app: &str, model: &str) -> Receipt {
    Receipt {
        app: app.into(),
        token: format!("synthetic-{app}"),
        model: model.into(),
        model_map: if app == "claude-desktop" {
            BTreeMap::from([(model.into(), model.into())])
        } else {
            BTreeMap::new()
        },
        visible_models: (app == "claude-desktop").then(|| vec![model.into()]),
        files: vec![],
        suspended: false,
        applied_at_ms: None,
    }
}

#[test]
fn agent_inventory_matches_app_config_and_infers_every_agent_route() {
    let frontend = include_str!("../../../../../src/config/appConfig.tsx");
    let inventory = frontend
        .split("export const APP_IDS: AppId[] = [")
        .nth(1)
        .unwrap()
        .split("];")
        .next()
        .unwrap();
    let mut frontend_ids: Vec<_> = inventory
        .lines()
        .filter_map(|line| {
            line.trim()
                .strip_prefix('"')
                .and_then(|line| line.strip_suffix("\","))
        })
        .collect();
    frontend_ids.sort_unstable();

    let all_types: Vec<_> = AppType::all().collect();
    let mut backend_ids: Vec<_> = all_types.iter().map(AppType::as_str).collect();
    backend_ids.sort_unstable();
    assert_eq!(frontend_ids, backend_ids);

    for id in &frontend_ids {
        for endpoint in [
            "chat/completions",
            "messages",
            "responses",
            "models/test:streamGenerateContent",
        ] {
            let path = format!("/connections/{id}/v1/{endpoint}");
            assert_eq!(
                tracks_model_activity("POST", &path),
                !matches!(*id, "glm" | "doubaowork")
            );
            assert!(!tracks_model_activity("GET", &path));
        }
        assert_eq!(canonical_agent_id(id), Some(*id));
        assert_eq!(
            infer_agent_from_path(&format!("/connections/{id}/v1/chat/completions")),
            *id
        );
        assert_eq!(
            infer_agent_from_path(&format!("/agents/{id}/providers/p1/chat/completions")),
            *id
        );
        assert_eq!(
            infer_agent_from_path(&format!("/upstream/{id}/providers/p1/v1/responses")),
            *id
        );
    }
    assert_eq!(infer_agent_from_path("/intent/v1/responses"), "codex");
    assert_eq!(
        infer_agent_from_path("/backend-api/codex/responses"),
        "codex"
    );
    assert_eq!(
        infer_agent_from_path("/claude-desktop/v1/messages"),
        "claude-desktop"
    );
    assert_eq!(infer_agent_from_path("/v1/messages"), "claude");
    assert_eq!(
        infer_agent_from_path("/grokbuild/v1/responses"),
        "grokbuild"
    );
    assert_eq!(
        infer_agent_from_path("/v1beta/models/gemini-2.5-pro:generateContent"),
        "gemini"
    );
    assert_eq!(infer_agent_from_path("/pi/v1/chat/completions"), "pi");
    assert_eq!(
        infer_agent_from_path("/workbuddy/v1/chat/completions"),
        "workbuddy"
    );
    assert_eq!(
        infer_agent_from_path("/qoder/providers/p1/v1/chat/completions"),
        "qoder"
    );
    assert_eq!(infer_agent_from_path("/private/trae/audit"), "trae");
    assert_eq!(infer_agent_from_path("/private/tool-risk/trae"), "trae");
    assert_eq!(
        infer_agent_from_path("/private/tool-risk/trae-intl"),
        "trae-intl"
    );
    assert_eq!(
        infer_agent_from_path("/private/tool-risk/doubaowork"),
        "doubaowork"
    );
    assert_eq!(infer_agent_from_path("/gateway/v1/messages"), "gateway");
}

#[test]
fn route_sanitizer_strips_queries_provider_ids_and_model_names() {
    assert_eq!(
        sanitize_route_path("/v1beta/models/secret-model?key=sk-secret"),
        "/v1beta/models/:model"
    );
    assert_eq!(
        sanitize_route_path(
            "/connections/gemini/v1beta/models/my-model:generateContent?key=secret"
        ),
        "/connections/gemini/v1beta/models/:model:generateContent"
    );
    assert_eq!(
        sanitize_route_path("/agents/kimi/providers/prov-secret-123/v1/chat/completions"),
        "/agents/kimi/providers/:id/v1/chat/completions"
    );
    assert_eq!(
        sanitize_route_path("/upstream/trae-intl/providers/prov-secret-456/v1/responses"),
        "/upstream/trae-intl/providers/:id/v1/responses"
    );
    assert_eq!(
        sanitize_route_path("/qoder/providers/prov-789/v1/messages"),
        "/qoder/providers/:id/v1/messages"
    );
    assert_eq!(
        sanitize_route_path("/workbuddy/providers/prov-abc/chat/completions"),
        "/workbuddy/providers/:id/chat/completions"
    );
    assert_eq!(
        sanitize_route_path("/pi/p/private-scope/v1/chat/completions"),
        "/pi/p/:scope/v1/chat/completions"
    );
}

#[tokio::test]
#[serial_test::serial]
async fn every_agent_4xx_and_5xx_produces_pinpointed_diagnostics_without_leaking_secrets(
) -> Result<(), Box<dyn std::error::Error>> {
    struct RestoreSecurity(crate::proxy::security::SecurityRuntimeConfig);
    impl Drop for RestoreSecurity {
        fn drop(&mut self) {
            crate::proxy::security::runtime::set_security_runtime_for_test(self.0.clone());
        }
    }
    let _security = RestoreSecurity((*crate::proxy::security::get_security_runtime()).clone());
    crate::proxy::security::runtime::set_security_runtime_for_test(Default::default());

    let upstream_listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let upstream_addr = upstream_listener.local_addr()?;
    let upstream_task = tokio::spawn(async move {
        axum::serve(
            upstream_listener,
            Router::new()
                .route(
                    "/reject-400/*rest",
                    post(|| async {
                        (
                            StatusCode::BAD_REQUEST,
                            Json(json!({
                                "error": {
                                    "type": "invalid_request_error",
                                    "message": "Unsupported strict parameter in tools; synthetic-upstream-echo sk-upstream-999",
                                    "param": "tools[0].function.strict"
                                }
                            })),
                        )
                    }),
                )
                .route(
                    "/reject-500/*rest",
                    post(|| async {
                        (
                            StatusCode::INTERNAL_SERVER_ERROR,
                            Json(json!({
                                "error": {
                                    "type": "server_error",
                                    "code": "upstream_timeout",
                                    "message": "Internal failure; synthetic-upstream-echo Bearer secret-999"
                                }
                            })),
                        )
                    }),
                ),
        )
        .await
    });

    let capture = TestLogCapture::start();

    let runtime = Arc::new(crate::proxy::intent::Runtime::default());
    let group_alias = synthetic_group().alias();
    let menu_400 = synthetic_menu(
        &format!("http://{upstream_addr}/reject-400/v1/responses"),
        "openai_responses",
    );
    runtime.set_global(menu_400, 0)?;
    runtime.set_menu(Arc::new(synthetic_menu(
        &format!("http://{upstream_addr}/reject-500/v1/responses"),
        "openai_responses",
    )))?;

    let connected_apps: Vec<&'static str> = crate::services::agent_connections::APPS
        .iter()
        .copied()
        .chain(["trae", "trae-intl"])
        .filter(|id| *id != "codex")
        .collect();
    for app in &connected_apps {
        runtime
            .connections
            .install(&connection_receipt(app, &group_alias))?;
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

    // 1. Test every connected Agent on /connections/:app/* (401, 400, 403, 404, and upstream 400)
    for app in &connected_apps {
        let endpoint = match *app {
            "claude" | "claude-desktop" => "v1/messages",
            "gemini" => "v1beta/models/unknown-model:generateContent",
            "grokbuild" | "t3code" => "v1/responses",
            _ => "v1/chat/completions",
        };
        let url = format!(
            "http://127.0.0.1:{}/connections/{app}/{endpoint}",
            info.port
        );

        // 401 wrong token
        let res = client
            .post(&url)
            .bearer_auth("wrong-synthetic-token-88888")
            .json(&json!({"model": group_alias}))
            .send()
            .await?;
        assert_eq!(res.status(), StatusCode::UNAUTHORIZED, "{app} 401");
        let denied = res.bytes().await?;
        let missing = client.post(&url).send().await?;
        assert_eq!(
            missing.status(),
            StatusCode::UNAUTHORIZED,
            "{app} missing credential"
        );
        assert!(
            missing.bytes().await? == denied,
            "{app} changed the public error"
        );
        runtime.connections.revoke(app, "test");
        let unregistered = client
            .post(&url)
            .bearer_auth(format!("synthetic-{app}"))
            .send()
            .await?;
        assert_eq!(
            unregistered.status(),
            StatusCode::UNAUTHORIZED,
            "{app} unregistered"
        );
        assert!(
            unregistered.bytes().await? == denied,
            "{app} changed the public error"
        );
        runtime
            .connections
            .install(&connection_receipt(app, &group_alias))?;

        // 400 invalid JSON
        let res = client
            .post(&url)
            .bearer_auth(format!("synthetic-{app}"))
            .body("{invalid-json")
            .send()
            .await?;
        assert_eq!(res.status(), StatusCode::BAD_REQUEST, "{app} 400");

        // 403 untrusted origin
        let res = client
            .post(&url)
            .header(header::ORIGIN, "https://untrusted.invalid")
            .bearer_auth(format!("synthetic-{app}"))
            .json(&json!({"model": group_alias}))
            .send()
            .await?;
        assert_eq!(res.status(), StatusCode::FORBIDDEN, "{app} 403");

        // 404 unknown model
        let res = client
            .post(&url)
            .bearer_auth(format!("synthetic-{app}"))
            .json(&json!({"model": "unknown-model-id", "messages": [{"role": "user", "content": "synthetic-private-prompt-body"}]}))
            .send()
            .await?;
        assert_eq!(res.status(), StatusCode::NOT_FOUND, "{app} 404");

        // Upstream 400 rejection (for non-Gemini paths; Gemini uses model in URL)
        let upstream_url = if *app == "gemini" {
            format!(
                "http://127.0.0.1:{}/connections/{app}/v1beta/models/{}:generateContent",
                info.port, group_alias
            )
        } else {
            url.clone()
        };
        let body = if *app == "gemini" {
            json!({"contents":[{"role":"user","parts":[{"text":"synthetic-private-prompt-body"}]}]})
        } else if matches!(*app, "claude" | "claude-desktop") {
            json!({"model": group_alias, "max_tokens": 16, "messages": [{"role": "user", "content": "synthetic-private-prompt-body"}]})
        } else if matches!(*app, "grokbuild" | "t3code") {
            json!({"model": group_alias, "input": "synthetic-private-prompt-body"})
        } else {
            json!({"model": group_alias, "messages": [{"role": "user", "content": "synthetic-private-prompt-body"}]})
        };
        let res = client
            .post(&upstream_url)
            .bearer_auth(format!("synthetic-{app}"))
            .json(&body)
            .send()
            .await?;
        assert_eq!(
            res.status(),
            StatusCode::BAD_REQUEST,
            "{app} upstream 400: {:?}",
            capture.take()
        );

        let lines = capture.take();
        for detail in [
            "credential_missing",
            "credential_mismatch",
            "registration_missing",
        ] {
            assert!(
                lines.iter().any(|l| l.contains("[AgentDiag] HTTP_ERROR")
                    && l.contains(&format!("agent={app} "))
                    && l.contains("status=401")
                    && l.contains("code=agent_connection_unavailable")
                    && l.contains("origin=local_auth")
                    && l.contains(&format!("detail={detail} "))),
                "missing 401 diagnostic detail {detail} for {app}"
            );
        }
        assert!(
            lines.iter().any(|l| l.contains("[AgentDiag] HTTP_ERROR")
                && l.contains(&format!("agent={app} "))
                && l.contains("status=400")
                && l.contains("code=routing_invalid_json")),
            "missing 400 diag for {app}: {lines:?}"
        );
        assert!(
            lines.iter().any(|l| l.contains("[AgentDiag] HTTP_ERROR")
                && l.contains(&format!("agent={app} "))
                && l.contains("status=403")
                && l.contains("code=routing_local_clients_only")),
            "missing 403 diag for {app}: {lines:?}"
        );
        assert!(
            lines.iter().any(|l| l.contains("[AgentDiag] HTTP_ERROR")
                && l.contains(&format!("agent={app} "))
                && l.contains("status=404")
                && l.contains("code=routing_model_unavailable")),
            "missing 404 diag for {app}: {lines:?}"
        );
        assert!(
            lines.iter().any(|l| l.contains("[AgentDiag] HTTP_ERROR")
                && l.contains(&format!("agent={app} "))
                && l.contains(&format!("status={}", StatusCode::BAD_REQUEST.as_u16()))
                && l.contains("upstream_status=400")
                && l.contains("origin=upstream")
                && l.contains("provider=fixture-provider")
                && l.contains("hints=[")
                && l.contains("tools")
                && l.contains("strict")),
            "missing upstream 400 diag for {app}: {lines:?}"
        );
        for line in &lines {
            assert!(
                !line.contains("synthetic-private-prompt-body"),
                "leaked prompt: {line}"
            );
            assert!(
                !line.contains("synthetic-upstream-echo"),
                "leaked upstream echo: {line}"
            );
            assert!(
                !line.contains("sk-upstream-999"),
                "leaked upstream secret: {line}"
            );
            assert!(
                !line.contains("wrong-synthetic-token"),
                "leaked token: {line}"
            );
        }
    }

    // 2. Codex /intent/v1/responses (401, upstream 500) & /backend-api/codex/responses (400, 404)
    let res = client
        .post(format!(
            "http://127.0.0.1:{}/intent/v1/responses",
            info.port
        ))
        .bearer_auth("wrong-codex-token")
        .json(&json!({"model": group_alias}))
        .send()
        .await?;
    assert_eq!(res.status(), StatusCode::UNAUTHORIZED);

    let res = client
        .post(format!(
            "http://127.0.0.1:{}/intent/v1/responses",
            info.port
        ))
        .bearer_auth("synthetic-local-token")
        .json(&json!({"model": group_alias, "input": "synthetic-private-prompt-body"}))
        .send()
        .await?;
    assert_eq!(res.status(), StatusCode::INTERNAL_SERVER_ERROR);

    let res = client
        .post(format!(
            "http://127.0.0.1:{}/backend-api/codex/responses",
            info.port
        ))
        .header(header::CONTENT_ENCODING, "zstd")
        .body("synthetic-private-corrupt-body")
        .send()
        .await?;
    assert_eq!(res.status(), StatusCode::BAD_REQUEST);

    let res = client
        .post(format!(
            "http://127.0.0.1:{}/backend-api/codex/responses",
            info.port
        ))
        .json(&json!({"model": "vary-auto/missing-group"}))
        .send()
        .await?;
    assert_eq!(res.status(), StatusCode::NOT_FOUND);

    let codex_lines = capture.take();
    assert!(codex_lines.iter().any(|l| l.contains("agent=codex")
        && l.contains("status=401")
        && l.contains("code=routing_session_expired")));
    assert!(
        codex_lines.iter().any(|l| l.contains("[AgentDiag] RETRY")
            && l.contains("agent=codex")
            && l.contains("reason=upstream_failover")
            && l.contains("upstream_status=500")),
        "missing codex RETRY diag: {codex_lines:?}"
    );
    assert!(
        codex_lines
            .iter()
            .any(|l| l.contains("[AgentDiag] HTTP_ERROR")
                && l.contains("agent=codex")
                && l.contains("status=500")
                && l.contains("upstream_status=500")
                && l.contains("code=upstream_error")),
        "missing upstream HTTP 500 diagnostic: {codex_lines:?}"
    );
    assert!(codex_lines.iter().any(|l| l.contains("agent=codex")
        && l.contains("status=400")
        && l.contains("stage=native_request_decompress")
        && l.contains("detail=decode_failed")));
    assert!(codex_lines.iter().any(|l| l.contains("agent=codex")
        && l.contains("status=404")
        && l.contains("code=routing_native_select_published_model")));

    // 3. Dedicated Agent routes & /gateway
    for (method, path, expected_status, expected_agent, expected_code) in [
        (
            "POST",
            "/gateway/v1/messages",
            401,
            "gateway",
            "invalid_gateway_key",
        ),
        (
            "POST",
            "/pi/v1/chat/completions",
            503,
            "pi",
            "pi_routing_unavailable",
        ),
        (
            "POST",
            "/workbuddy/v1/chat/completions",
            400,
            "workbuddy",
            "config_error",
        ),
        (
            "POST",
            "/qoder/providers/missing/v1/chat/completions",
            400,
            "qoder",
            "config_error",
        ),
        (
            "POST",
            "/agents/kimi/providers/missing/chat/completions",
            400,
            "kimi",
            "invalid_request",
        ),
        (
            "POST",
            "/upstream/trae/providers/missing/v1/responses",
            401,
            "trae",
            "auth_error",
        ),
        ("POST", "/private/trae/audit", 401, "trae", "auth_invalid"),
        (
            "POST",
            "/private/tool-risk/trae",
            401,
            "trae",
            "auth_missing",
        ),
        (
            "POST",
            "/private/tool-risk/trae-intl",
            401,
            "trae-intl",
            "auth_missing",
        ),
        (
            "POST",
            "/private/tool-risk/doubaowork",
            404,
            "doubaowork",
            "edition_unknown",
        ),
        (
            "POST",
            "/v1/messages",
            503,
            "claude",
            "no_providers_configured",
        ),
        (
            "POST",
            "/v1/chat/completions",
            503,
            "codex",
            "no_providers_configured",
        ),
        (
            "POST",
            "/v1/responses",
            503,
            "codex",
            "no_providers_configured",
        ),
        (
            "POST",
            "/v1beta/models/synthetic:generateContent?key=sk-synthetic-query",
            503,
            "gemini",
            "no_providers_configured",
        ),
    ] {
        let _ = method;
        let res = client
            .post(format!("http://127.0.0.1:{}{path}", info.port))
            .json(&json!({"model": "synthetic-model", "messages": [{"role": "user", "content": "synthetic-private-prompt"}]}))
            .send()
            .await?;
        assert_eq!(res.status().as_u16(), expected_status, "{path}");
        let lines = capture.take();
        assert!(
            lines.iter().any(|l| l.contains("[AgentDiag] HTTP_ERROR")
                && l.contains(&format!("agent={expected_agent} "))
                && l.contains(&format!("status={expected_status} "))
                && l.contains(&format!("code={expected_code}"))),
            "missing diag for {path}: {lines:?}"
        );
        for line in &lines {
            assert!(
                !line.contains("sk-synthetic-query"),
                "leaked query key: {line}"
            );
            assert!(
                !line.contains("synthetic-private-prompt"),
                "leaked prompt: {line}"
            );
        }
    }

    server.stop().await?;
    upstream_task.abort();
    Ok(())
}

#[test]
#[serial_test::serial]
fn stall_watchdog_detects_pre_header_and_stream_stalls_without_duplicate_spam() {
    let capture = TestLogCapture::start();
    let registry = RequestDiagnosticsRegistry::new();
    let (id, state) = registry.register("codex", "POST", "/intent/v1/responses".into());
    let handle = RequestDiagnosticHandle {
        state: state.clone(),
    };
    handle.set_route_target(Some("provider-1"), Some("gpt-5"), Some("Responses->Chat"));
    handle.record_attempt();
    handle.set_stage("upstream_send");

    let stage_at = state.lock().unwrap().stage_changed_at;
    assert!(registry
        .scan_stalled_at(stage_at + Duration::from_secs(9))
        .is_empty());

    // Tier 1 at 10s
    registry.scan_stalled(stage_at + Duration::from_secs(10));
    let lines = capture.take();
    assert_eq!(lines.len(), 1);
    assert!(lines[0].contains("[AgentDiag] STALLED"));
    assert!(lines[0].contains("tier=1"));
    assert!(lines[0].contains("stage=upstream_send"));
    assert!(lines[0].contains("provider=provider-1"));

    // No duplicate fire at same tier
    registry.scan_stalled(stage_at + Duration::from_secs(20));
    assert!(capture.take().is_empty());

    // Tier 2 at 30s, Tier 3 at 90s
    registry.scan_stalled(stage_at + Duration::from_secs(30));
    registry.scan_stalled(stage_at + Duration::from_secs(90));
    let lines = capture.take();
    assert_eq!(lines.len(), 2);
    assert!(lines[0].contains("tier=2"));
    assert!(lines[1].contains("tier=3"));

    // Transition into streaming and verify stream idle stall detection
    {
        let mut s = state.lock().unwrap();
        s.streaming = true;
        s.stage = "streaming";
        s.stall_tier = 0;
        s.chunks = 3;
        s.last_chunk_at = Some(stage_at + Duration::from_secs(100));
    }
    registry.scan_stalled(stage_at + Duration::from_secs(129));
    assert!(capture.take().is_empty());

    registry.scan_stalled(stage_at + Duration::from_secs(130));
    registry.scan_stalled(stage_at + Duration::from_secs(190));
    let lines = capture.take();
    assert_eq!(lines.len(), 2);
    assert!(lines[0].contains("[AgentDiag] STREAM_STALLED"));
    assert!(lines[0].contains("tier=1"));
    assert!(lines[0].contains("chunks=3"));
    assert!(lines[1].contains("tier=2"));

    // Active snapshot includes stalled/long-running request and clears on removal
    let active = registry
        .snapshot_active_requests(stage_at + Duration::from_secs(2), Duration::from_secs(1));
    assert_eq!(active.len(), 1);
    assert_eq!(active[0].agent, "codex");
    assert_eq!(active[0].stage, "streaming");

    let guard = ActiveGuard {
        registry: registry.clone(),
        id,
        state,
        resolved: false,
    };
    drop(guard);
    let resolved = capture.take();
    assert!(resolved
        .iter()
        .any(|l| l.contains("[AgentDiag] STALL_RESOLVED") && l.contains("outcome=cancelled")));
    assert!(registry
        .snapshot_active_requests(stage_at + Duration::from_secs(200), Duration::ZERO)
        .is_empty());
}

#[test]
fn activity_tracks_model_calls_only() {
    for path in [
        QODER_OFFICIAL_MODEL_PATH,
        "/gateway/v1/messages",
        "/pi/v1/chat/completions",
        "/v1/responses/compact",
        "/v1/images/edits",
        "/v1/images/generations",
        "/v1/alpha/search",
        "/v1beta/models/test:generateContent",
    ] {
        assert!(tracks_model_activity("POST", path), "{path}");
    }
    for path in [
        "/connections/unknown/v1/responses",
        "/status",
        "/private/trae/audit",
        "/v1/messages/count_tokens",
        "/v1beta/models/test:countTokens",
        "/v1/models",
        "/private/tool-risk/trae",
    ] {
        assert!(!tracks_model_activity("POST", path), "{path}");
    }
}

#[tokio::test]
async fn expressions_wait_for_successful_body_completion_and_reject_failed_streams() {
    use crate::pixel_cat::{Expression, Request as ModelRequest};
    let registry = RequestDiagnosticsRegistry::new();
    for app in AppType::all() {
        for (status, interrupted, expected) in [
            (200, false, Expression::Happy),
            (200, true, Expression::Normal),
            (429, false, Expression::Normal),
        ] {
            let diag = registry.test_handle(canonical_agent_id(app.as_str()).unwrap());
            if interrupted {
                diag.mark_stream_failed();
            }
            let (activity, expression) = ModelRequest::isolated();
            let stream = DiagBody {
                body: Body::from("synthetic"),
                activity: Some(activity),
                state: diag.state,
                guard: None,
                status,
                finished: false,
                invitation_recorded: false,
            };
            assert_eq!(expression(), Expression::Working);
            let bytes = axum::body::to_bytes(Body::new(stream), 64).await.unwrap();
            assert_eq!(bytes, "synthetic");
            assert_eq!(expression(), expected, "{}", app.as_str());
        }
    }
}

#[tokio::test]
#[serial_test::serial]
async fn diagnostics_middleware_preserves_response_headers_status_and_streaming_bytes(
) -> Result<(), Box<dyn std::error::Error>> {
    let capture = TestLogCapture::start();
    let registry = RequestDiagnosticsRegistry::new();
    let app = Router::new()
        .route(
            "/connections/claude/v1/messages",
            post(|| async {
                let stream = futures::stream::iter([
                    Ok::<_, std::io::Error>(axum::body::Bytes::from_static(b"data: one\n\n")),
                    Ok(axum::body::Bytes::from_static(b"data: two\n\n")),
                ]);
                let mut res = Response::new(Body::from_stream(stream));
                *res.status_mut() = StatusCode::CREATED;
                res.headers_mut().insert(
                    "x-preserved-header",
                    http::HeaderValue::from_static("exact-value"),
                );
                res
            }),
        )
        .route(
            "/connections/codex/v1/responses",
            post(|| async {
                (
                    StatusCode::BAD_REQUEST,
                    [("x-error-preserved", "yes")],
                    r#"{"error":{"code":"preserved","value":1.0000000000000000001}}"#,
                )
                    .into_response()
            }),
        )
        .layer(axum::middleware::from_fn_with_state(
            registry.clone(),
            observe,
        ));

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let addr = listener.local_addr()?;
    let task = tokio::spawn(async move { axum::serve(listener, app).await });
    let client = reqwest::Client::builder().no_proxy().build()?;

    let ok_res = client
        .post(format!("http://{addr}/connections/claude/v1/messages"))
        .send()
        .await?;
    assert_eq!(ok_res.status(), StatusCode::CREATED);
    assert_eq!(ok_res.headers()["x-preserved-header"], "exact-value");
    let mut chunks = ok_res.bytes_stream();
    let mut combined = Vec::new();
    while let Some(chunk) = chunks.next().await {
        combined.extend_from_slice(&chunk?);
    }
    assert_eq!(combined, b"data: one\n\ndata: two\n\n");

    let err_res = client
        .post(format!("http://{addr}/connections/codex/v1/responses"))
        .send()
        .await?;
    assert_eq!(err_res.status(), StatusCode::BAD_REQUEST);
    assert_eq!(err_res.headers()["x-error-preserved"], "yes");
    assert_eq!(
        err_res.text().await?,
        r#"{"error":{"code":"preserved","value":1.0000000000000000001}}"#
    );

    let lines = capture.take();
    assert!(lines
        .iter()
        .any(|l| l.contains("[AgentDiag] HTTP_OK") && l.contains("agent=claude")));
    assert!(lines.iter().any(|l| l.contains("[AgentDiag] HTTP_ERROR")
        && l.contains("agent=codex")
        && l.contains("status=400")));
    assert!(registry
        .snapshot_active_requests(Instant::now() + Duration::from_secs(5), Duration::ZERO)
        .is_empty());

    task.abort();
    Ok(())
}

#[test]
#[serial_test::serial]
fn recent_agent_diag_ring_buffer_and_active_collection_work() {
    for i in 0..210 {
        record_recent_agent_diag(&format!("[AgentDiag] HTTP_ERROR sentinel-recent-{i:03}"));
    }
    record_recent_agent_diag("[Diagnostics] NonAgentDiagEvent should_not_enter_recent_ring");
    let recent = snapshot_recent_agent_diagnostics();
    assert!(recent.len() <= RECENT_AGENT_DIAG_CAP);
    assert!(recent.iter().any(|l| l.contains("sentinel-recent-209")));
    assert!(!recent.iter().any(|l| l.contains("sentinel-recent-000")));
    assert!(!recent.iter().any(|l| l.contains("NonAgentDiagEvent")));

    let registry = RequestDiagnosticsRegistry::new();
    let (id, state) = registry.register("codex", "POST", "/intent/v1/responses".to_string());
    if let Ok(mut guard) = state.lock() {
        guard.model = Some("synthetic-collect-model".to_string());
    }
    let active = collect_active_requests_snapshot();
    assert!(active
        .iter()
        .any(|s| s.agent == "codex" && s.model.as_deref() == Some("synthetic-collect-model")));
    registry.remove(id);
    let after = collect_active_requests_snapshot();
    assert!(!after
        .iter()
        .any(|s| s.model.as_deref() == Some("synthetic-collect-model")));
}

#[test]
fn star_invitation_qualifies_known_agent_model_completions_only(
) -> Result<(), Box<dyn std::error::Error>> {
    let registry = RequestDiagnosticsRegistry::new();
    for app in AppType::all() {
        let id = canonical_agent_id(app.as_str()).ok_or("missing diagnostic agent")?;
        let handle = registry.test_handle(id);
        let mut state = handle
            .state
            .lock()
            .map_err(|_| "diagnostics lock poisoned")?;
        assert!(
            !qualifies_for_invitation(&state, 200),
            "{id} lacks a model attempt"
        );
        state.attempts = 1;
        assert!(
            !qualifies_for_invitation(&state, 200),
            "{id} lacks response content"
        );
        state.chunks = 1;
        assert_eq!(qualifies_for_invitation(&state, 200), id != "glm", "{id}");
        assert!(!qualifies_for_invitation(&state, 429), "{id}");
        state.invitation_excluded = true;
        assert!(!qualifies_for_invitation(&state, 200), "{id} is auxiliary");
        state.invitation_excluded = false;
        state.error_code = Some("synthetic_error");
        assert!(
            !qualifies_for_invitation(&state, 200),
            "{id} reported an error"
        );
    }
    for path in [
        "/v1/messages",
        "/intent/v1/responses",
        "/v1beta/models/model:generateContent",
        "/connections/gemini/v1beta/models/model:streamGenerateContent",
        "/agents/qwen/providers/fixture/chat/completions",
        QODER_OFFICIAL_MODEL_PATH,
    ] {
        assert!(is_invitation_model_path(path), "{path}");
    }
    for path in [
        "/health",
        "/v1/models",
        "/intent/v1/responses/compact",
        "/v1/messages/count_tokens",
        "/v1beta/models/model:countTokens",
        "/private/trae/audit",
    ] {
        assert!(!is_invitation_model_path(path), "{path}");
    }
    Ok(())
}

#[test]
fn ambiguous_http_status_has_a_stable_failure_origin() {
    for (stage, code, status, expected) in [
        (
            "connection_auth",
            "agent_connection_unavailable",
            None,
            "local_auth",
        ),
        ("catalog_check", "routing_catalog_stale", None, "catalog"),
        (
            "policy_auth",
            "gateway_policy_unavailable",
            None,
            "gateway_policy",
        ),
        ("intent_execute", "dlp_unavailable", None, "security"),
        (
            "intent_execute",
            "routing_upstream_rejected",
            Some(503),
            "upstream",
        ),
        (
            "upstream_send",
            "routing_upstream_connection_failed",
            None,
            "upstream",
        ),
        ("route_select", "routing_all_members_paused", None, "local"),
    ] {
        assert_eq!(failure_origin(stage, code, status), expected);
    }
}

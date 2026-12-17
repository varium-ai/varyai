//! Transparent model requests for native agents; credentials remain client-owned.
use super::{qoder_usage::Job, server::ProxyState, ProxyError};
use crate::{
    app_config::AppType,
    services::agent_clients::{self as native, Backup},
};
use axum::{
    extract::{Path, Request, State},
    http::{header, HeaderMap},
    response::Response,
};
use serde_json::Value;
use std::str::FromStr;

fn invalid() -> ProxyError {
    ProxyError::InvalidRequest("Invalid or inactive agent route; nothing was forwarded".into())
}
pub async fn handle(
    State(state): State<ProxyState>,
    Path((app, id, path)): Path<(String, String, String)>,
    request: Request,
) -> Result<Response, ProxyError> {
    let diag = super::request_diagnostics::from_request(&request);
    let fail_detail = |stage: &'static str, detail: &'static str| {
        if let Some(diag) = &diag {
            diag.record_error(stage, "invalid_request", Some(detail), None, Vec::new());
        }
        invalid()
    };
    if let Some(diag) = &diag {
        diag.set_route_target(Some(&id), None, None);
        diag.set_stage("route_parse");
    }
    if !native::supported(&app) && app != "trae" {
        return Err(fail_detail("route_parse", "unsupported_app"));
    }
    let app_type =
        AppType::from_str(&app).map_err(|_| fail_detail("route_parse", "unsupported_app"))?;
    if let Some(diag) = &diag {
        diag.set_agent(
            super::request_diagnostics::canonical_agent_id(app_type.as_str()).unwrap_or("unknown"),
        );
        diag.set_stage("backup_lookup");
    }
    let db = state.db.clone();
    let lookup = app.clone();
    let backup = tokio::task::spawn_blocking(move || {
        if !db.get_bool_flag(&native::enabled_key(&lookup))? {
            return Err(crate::error::AppError::InvalidInput(
                "Agent route disabled".into(),
            ));
        }
        futures::executor::block_on(db.get_live_backup(&lookup))
    })
    .await
    .map_err(|_| fail_detail("backup_lookup", "route_disabled"))?
    .map_err(|_| fail_detail("backup_lookup", "route_disabled"))?
    .ok_or_else(|| fail_detail("backup_lookup", "backup_missing"))?;
    let backup: Backup = serde_json::from_str(&backup.original_config)
        .map_err(|_| fail_detail("backup_lookup", "backup_invalid"))?;
    let route = backup
        .routes
        .iter()
        .find(|r| r.id == id)
        .ok_or_else(|| fail_detail("backup_lookup", "route_not_found"))?;
    if let Some(diag) = &diag {
        diag.set_route_target(Some(&route.provider_id), None, None);
        diag.set_stage("route_parse");
    }
    let local = url::Url::parse(&route.local)
        .map_err(|_| fail_detail("route_parse", "invalid_local_url"))?;
    let prefix = format!("/agents/{app}/providers/{id}");
    let base_path = local
        .path()
        .strip_prefix(&prefix)
        .ok_or_else(|| fail_detail("route_parse", "path_mismatch"))?
        .trim_matches('/');
    let suffix = if base_path.is_empty() {
        path.as_str()
    } else {
        path.strip_prefix(base_path)
            .and_then(|p| p.strip_prefix('/'))
            .ok_or_else(|| fail_detail("route_parse", "path_mismatch"))?
    };
    let is_model = (matches!(
        suffix,
        "chat/completions" | "responses" | "messages" | "beta/messages" | "v1/messages"
    ) || (app == "qwen" && suffix == "v1/responses"))
        && request.method() == http::Method::POST;
    if !is_model && !(suffix == "models" && request.method() == http::Method::GET) {
        return Err(fail_detail("route_parse", "method_or_endpoint_not_allowed"));
    }
    #[cfg(test)]
    if let Ok(dir) = std::env::var("VARYAI_LIVE_TEST_DIR") {
        let _ = std::fs::write(std::path::Path::new(&dir).join("endpoint-suffix"), suffix);
    }
    if let Some(diag) = &diag {
        diag.set_stage("body_read");
    }
    let (mut parts, body) = request.into_parts();
    let bytes = super::read_request_body(body)
        .await
        .map_err(|_| fail_detail("body_read", "body_read"))?;
    let bytes = super::handlers::decode_codex_request_body(&mut parts.headers, bytes).inspect_err(
        |err| {
            if let Some(diag) = &diag {
                diag.record_proxy_error("body_read", err);
            }
        },
    )?;
    if let Some(diag) = &diag {
        diag.set_stage("json_parse");
    }
    let mut payload = if is_model {
        serde_json::from_slice::<Value>(&bytes)
            .map_err(|_| fail_detail("json_parse", "json_parse"))?
    } else {
        Value::Null
    };
    let model = payload["model"].as_str().unwrap_or_default().to_string();
    let protocol = if is_model {
        match suffix {
            "chat/completions" => Some(super::protocol_bridge::Protocol::Chat),
            "responses" | "v1/responses" => Some(super::protocol_bridge::Protocol::Responses),
            "messages" | "beta/messages" | "v1/messages" => {
                Some(super::protocol_bridge::Protocol::Anthropic)
            }
            _ => None,
        }
    } else {
        None
    };
    if let Some(diag) = &diag {
        diag.set_route_target(
            Some(&route.provider_id),
            (!model.is_empty()).then_some(model.as_str()),
            protocol.map(|p| p.format()),
        );
    }
    let mut target = url::Url::parse(&route.upstream)
        .map_err(|_| fail_detail("route_parse", "invalid_upstream_url"))?;
    target.set_path(&format!("{}/{suffix}", target.path().trim_end_matches('/')));
    target.set_query(parts.uri.query());
    let mut dlp_request = None;
    if is_model {
        if !route.models.is_empty() && !route.models.contains(&model) {
            return Err(fail_detail("model_validate", "model_not_allowed"));
        }
        if let Some(diag) = &diag {
            diag.set_stage("dlp_inspect");
        }
        if let Some(protocol) = protocol {
            let endpoint_path = match target.query() {
                Some(q) if !q.is_empty() => format!("{}?{q}", target.path()),
                _ => target.path().to_owned(),
            };
            match super::security::http_restoration::admit_routed_http_request(
                &state.restoration_gateway,
                &app_type,
                protocol,
                &endpoint_path,
                &mut payload,
                &parts.headers,
            )
            .inspect_err(|err| {
                if let Some(diag) = &diag {
                    diag.record_proxy_error("dlp_inspect", err);
                }
            })? {
                super::security::http_restoration::RestorationAdmission::Admitted(request) => {
                    dlp_request = Some(std::sync::Arc::new(*request));
                }
                super::security::http_restoration::RestorationAdmission::Intercepted(blocked) => {
                    return Ok(blocked);
                }
                super::security::http_restoration::RestorationAdmission::Passthrough => {}
            }
        }
        if dlp_request.is_none() {
            #[cfg(test)]
            let before = payload.to_string();
            let blocked = super::security::inspect_and_intercept_mut_with_headers(
                &app_type,
                &mut payload,
                &parts.headers,
            )
            .inspect_err(|err| {
                if let Some(diag) = &diag {
                    diag.record_proxy_error("dlp_inspect", err);
                }
            })?;
            #[cfg(test)]
            if let Ok(dir) = std::env::var("VARYAI_LIVE_TEST_DIR") {
                let after = payload.to_string();
                let flags = serde_json::json!({"phone_before":before.contains("13800138000"),"phone_after":after.contains("13800138000"),"private_marker_before":before.contains("-----BEGIN RSA PRIVATE KEY-----"),"private_marker_after":after.contains("-----BEGIN RSA PRIVATE KEY-----"),"blocked":blocked.is_some()});
                let _ = crate::config::atomic_write_private(
                    &std::path::Path::new(&dir).join("dlp-outcome.json"),
                    flags.to_string().as_bytes(),
                );
            }
            if let Some(blocked) = blocked {
                return Ok(blocked);
            }
        }
        state.intent_runtime.traces.observe_direct_history(
            app_type.as_str(),
            &parts.headers,
            &payload,
        );
    }
    let session = super::security::audit_session_id(&app_type, &parts.headers, &payload);
    if let Some(metadata) = protocol.and_then(|protocol| {
        super::tool_observation::mount::native_metadata(
            &app_type,
            protocol,
            &parts.headers,
            &payload,
        )
    }) {
        parts.extensions.insert(metadata);
    }
    let mut headers = HeaderMap::new();
    for (name, value) in parts.headers.iter() {
        if matches!(
            name.as_str(),
            "host"
                | "content-length"
                | "content-encoding"
                | "connection"
                | "proxy-authorization"
                | "proxy-connection"
                | "transfer-encoding"
                | "cookie"
                | "accept-encoding"
        ) {
            continue;
        }
        headers.append(name.clone(), value.clone());
    }
    crate::agent_plugin::strip_private_headers(app_type.agent_id(), &mut headers);
    headers.insert(
        header::ACCEPT_ENCODING,
        http::HeaderValue::from_static("identity"),
    );
    parts.headers = headers;
    let job = is_model.then(|| Job {
        scope: crate::services::usage_scope::UsageScope::request(
            app_type.as_str(),
            &parts.headers,
            &payload,
        ),
        app_type: app.clone(),
        db: state.db.clone(),
        provider_id: route.provider_id.clone(),
        request_model: model,
        session_id: session,
        usage: Default::default(),
        latency_ms: 0,
        status: 0,
        streaming: payload["stream"].as_bool().unwrap_or(false),
    });
    if is_model {
        let db = state.db.clone();
        let provider_id = route.provider_id.clone();
        let lookup = app_type.as_str().to_owned();
        let provider =
            tokio::task::spawn_blocking(move || db.get_provider_by_id(&provider_id, &lookup))
                .await
                .map_err(|_| invalid())?
                .map_err(|_| invalid())?;
        if let Some(mut provider) = provider {
            if super::native_protocol::needs_conversion(&provider, &parts.uri)? {
                if dlp_request.is_some() {
                    return Err(ProxyError::DlpForward(
                        super::security::http_restoration::DlpForwardError::RestoreUnsupported,
                    ));
                }
                provider.settings_config["baseUrl"] = Value::String(route.upstream.clone());
                return super::native_protocol::forward(
                    &state, app_type, &provider, parts, payload, job,
                )
                .await;
            }
        }
    }
    let bytes = if is_model && dlp_request.is_none() {
        serde_json::to_vec(&payload).map_err(|_| invalid())?
    } else if is_model {
        Vec::new()
    } else {
        bytes.to_vec()
    };
    super::qoder::send_with_dlp(
        target.into(),
        parts,
        bytes,
        job,
        dlp_request,
        protocol,
        Some(&route.provider_id),
        is_model.then_some(payload),
    )
    .await
}

#[cfg(test)]
mod tool_risk_tests;
#[cfg(all(test, not(feature = "slim-macos-pr-tests")))]
mod tests {
    use super::*;
    use axum::{body::to_bytes, routing::post, Router};
    use serde_json::json;
    use std::{
        sync::{
            atomic::{AtomicUsize, Ordering},
            Arc,
        },
        time::Duration,
    };

    #[tokio::test]
    #[serial_test::serial]
    async fn qwen_responses_accepts_native_v1_suffix_with_root_and_prefixed_base_urls() {
        struct Restore(super::super::security::SecurityRuntimeConfig);
        impl Drop for Restore {
            fn drop(&mut self) {
                super::super::security::runtime::set_security_runtime_for_test(self.0.clone());
            }
        }
        let _policy = Restore((*super::super::security::get_security_runtime()).clone());
        let mut policy = super::super::security::SecurityRuntimeConfig::default();
        policy.builtin_action_overrides.insert(
            "rsa_ssh_private_key".into(),
            super::super::security::AuditAction::Redact,
        );
        super::super::security::runtime::set_security_runtime_for_test(policy);
        let _ = rustls::crypto::ring::default_provider().install_default();
        let upstream = Router::new().fallback(post(|request: Request| async move {
            assert!(matches!(request.uri().path(), "/v1/responses" | "/api/v1/responses"));
            assert_eq!(request.headers()["authorization"], "Bearer synthetic-key");
            let body: Value = serde_json::from_slice(
                &to_bytes(request.into_body(), 1024 * 1024).await.expect("body"),
            ).expect("payload");
            assert_eq!(body["input"], "[REDACTED_PRIVATE_KEY]");
            assert_eq!(body["future"], json!({"preserve":true}));
            axum::Json(json!({"id":"synthetic-response","output":[],"usage":{"input_tokens":3,"output_tokens":2}}))
        }));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("port");
        let addr = listener.local_addr().expect("address");
        let task =
            tokio::spawn(async move { axum::serve(listener, upstream).await.expect("serve") });
        let db = Arc::new(crate::database::Database::memory().expect("database"));
        let temp = tempfile::tempdir().expect("temporary history root");
        let file = temp.path().join("regular-file");
        std::fs::write(&file, b"fixture").expect("fixture");
        let traces =
            Arc::new(super::super::intent::trace::Store::default().with_gateway_index(&file));
        let mut runtime = super::super::intent::Runtime::default();
        runtime.traces = traces.clone();
        let gateway = super::super::server::ProxyServer::new(
            crate::proxy::ProxyConfig {
                listen_port: 0,
                ..Default::default()
            },
            db.clone(),
            None,
        )
        .with_intent_runtime(Arc::new(runtime));
        let info = gateway.start().await.expect("gateway");
        let origin = format!("http://127.0.0.1:{}", info.port);
        let client = reqwest::Client::new();
        for base in ["", "/api", "/v1", "/api/v1"] {
            let mut doc = native::Document::parse("qwen", "{}").expect("document");
            doc.apply(
                "qwen",
                "saved",
                "Synthetic",
                &json!({
                    "protocol":"openai-responses","baseUrl":format!("http://{addr}{base}"),
                    "apiKey":"synthetic-key","models":[{"model":"alpha"}]
                }),
            )
            .expect("apply");
            let routes = doc.route("qwen", &origin).expect("route");
            let local = routes[0].local.trim_end_matches('/').to_string();
            let backup = Backup {
                path: "unused-synthetic-config".into(),
                routes,
            };
            db.save_live_backup("qwen", &serde_json::to_string(&backup).expect("backup"))
                .await
                .expect("save");
            db.set_setting(&native::enabled_key("qwen"), "true")
                .expect("enable");
            // Qwen normalizes away a final /v1, then appends /v1/responses.
            let url = format!("{}/v1/responses", local.trim_end_matches("/v1"));
            let payload = json!({"model":"alpha","input":format!("{} RSA PRIVATE KEY{} SYNTHETIC_ONLY", "-----BEGIN", "-----"),"future":{"preserve":true}});
            let response = client
                .post(&url)
                .header("x-session-id", "synthetic-qwen-history")
                .bearer_auth("synthetic-key")
                .json(&payload)
                .send()
                .await
                .expect("request");
            assert_eq!(response.status(), 200, "Qwen Responses base {base}");
            assert_eq!(
                response.json::<Value>().await.expect("response")["id"],
                "synthetic-response"
            );
            let invalid_model = client
                .post(&url)
                .json(&json!({"model":"unconfigured","input":"synthetic"}))
                .send()
                .await
                .expect("request");
            assert_eq!(invalid_model.status(), 400);
            let unknown_path = client
                .post(format!("{local}/v1/embeddings"))
                .json(&payload)
                .send()
                .await
                .expect("request");
            assert_eq!(unknown_path.status(), 400);
            db.set_setting(&native::enabled_key("qwen"), "false")
                .expect("disable");
            let disabled = client
                .post(&url)
                .json(&payload)
                .send()
                .await
                .expect("request");
            assert_eq!(disabled.status(), 400);
        }
        assert!(traces.history_observations().is_err());
        gateway.stop().await.expect("stop");
        task.abort();
    }

    #[tokio::test]
    #[serial_test::serial]
    async fn native_agents_redact_before_forwarding_preserve_parameters_and_record_independent_usage(
    ) {
        struct Restore(super::super::security::SecurityRuntimeConfig);
        impl Drop for Restore {
            fn drop(&mut self) {
                super::super::security::runtime::set_security_runtime_for_test(self.0.clone());
            }
        }
        let _restore = Restore((*super::super::security::get_security_runtime()).clone());
        let mut policy = super::super::security::SecurityRuntimeConfig::default();
        policy.builtin_action_overrides.insert(
            "rsa_ssh_private_key".into(),
            super::super::security::types::AuditAction::Redact,
        );
        super::super::security::runtime::set_security_runtime_for_test(policy);
        let _ = rustls::crypto::ring::default_provider().install_default();
        for app in ["kimi", "qwen", "zcode", "glm", "trae"] {
            let calls = Arc::new(AtomicUsize::new(0));
            let counted = calls.clone();
            let upstream=Router::new().route("/v1/chat/completions",post(move |request:Request| {let counted=counted.clone();async move {
                assert_eq!(request.headers()["authorization"],"Bearer synthetic-native-key");
                assert!(!request.headers().contains_key("cookie"));
                let value:Value=serde_json::from_slice(&to_bytes(request.into_body(),1024*1024).await.expect("body")).expect("json");
                assert_eq!(value["messages"][0]["content"],"[REDACTED_PRIVATE_KEY]");
                assert_eq!(value["future"],json!({"preserve":true}));
                counted.fetch_add(1,Ordering::SeqCst);
                axum::Json(json!({"model":"alpha","choices":[],"usage":{"prompt_tokens":11,"completion_tokens":4}}))
            }}));
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
                .await
                .expect("port");
            let addr = listener.local_addr().expect("address");
            let task = tokio::spawn(async move {
                axum::serve(listener, upstream).await.expect("serve");
            });
            let db = Arc::new(crate::database::Database::memory().expect("database"));
            let runtime = Arc::new(super::super::intent::Runtime::default());
            let gateway = super::super::server::ProxyServer::new(
                crate::proxy::ProxyConfig {
                    listen_port: 0,
                    ..Default::default()
                },
                db.clone(),
                None,
            )
            .with_intent_runtime(runtime.clone());
            let info = gateway.start().await.expect("gateway");
            let origin = format!("http://127.0.0.1:{}", info.port);
            let local = format!("{origin}/agents/{app}/providers/test/v1");
            let backup = Backup {
                path: std::path::PathBuf::from("unused-test-config"),
                routes: vec![native::Route {
                    id: "test".into(),
                    pointer: "/unused".into(),
                    upstream: format!("http://{addr}/v1"),
                    local: local.clone(),
                    models: vec!["alpha".into()],
                    provider_id: "native-test".into(),
                    created_provider: None,
                }],
            };
            db.save_live_backup(app, &serde_json::to_string(&backup).expect("backup"))
                .await
                .expect("persist");
            db.set_setting(&native::enabled_key(app), "true")
                .expect("enabled");
            let client = reqwest::Client::new();
            let content = format!("{} RSA PRIVATE KEY{} SYNTHETIC_ONLY", "-----BEGIN", "-----");
            let response=client.post(format!("{local}/chat/completions")).bearer_auth("synthetic-native-key").header("cookie","synthetic-cookie").header("x-session-id","synthetic-observed-id").json(&json!({"model":"alpha","messages":[{"role":"user","content":content}],"future":{"preserve":true}})).send().await.expect("request");
            assert_eq!(response.status(), 200);
            response.bytes().await.expect("read response");
            let rows =
                serde_json::to_value(runtime.traces.history_observations().expect("history"))
                    .expect("rows");
            if app == "glm" {
                assert_eq!(rows, json!([]));
            } else {
                assert_eq!(rows[0]["agent"], app);
                assert_eq!(
                    rows[0]["key"],
                    runtime
                        .traces
                        .history_match_key(app, "synthetic-observed-id")
                );
            }
            tokio::time::timeout(Duration::from_secs(3), async {
                loop {
                    let summary = db
                        .get_usage_summary(None, None, Some(app), None, None)
                        .expect("summary");
                    if summary.total_requests == 1 {
                        assert_eq!(summary.total_input_tokens, 11);
                        assert_eq!(summary.total_output_tokens, 4);
                        break;
                    }
                    tokio::time::sleep(Duration::from_millis(20)).await;
                }
            })
            .await
            .expect("asynchronous usage");
            db.set_setting(&native::enabled_key(app), "false")
                .expect("disable");
            assert!(!client
                .post(format!("{local}/chat/completions"))
                .json(&json!({"model":"alpha"}))
                .send()
                .await
                .expect("disabled response")
                .status()
                .is_success());
            assert_eq!(calls.load(Ordering::SeqCst), 1);
            gateway.stop().await.expect("stop");
            task.abort();
        }
    }

    #[tokio::test]
    #[serial_test::serial]
    async fn kimi_agent_client_restores_sensitive_tokens_in_chat_and_anthropic() {
        use crate::proxy::security::{
            runtime::{get_security_runtime, set_security_runtime_for_test, SecurityRuntimeConfig},
            types::AuditAction,
        };
        use axum::{extract::Json, response::IntoResponse};
        struct Restore(SecurityRuntimeConfig);
        impl Drop for Restore {
            fn drop(&mut self) {
                set_security_runtime_for_test(self.0.clone());
            }
        }
        let _restore = Restore((*get_security_runtime()).clone());
        let mut security = SecurityRuntimeConfig::default();
        security
            .builtin_action_overrides
            .insert("chinese_phone_number".into(), AuditAction::RedactRestore);
        set_security_runtime_for_test(security);
        let _ = rustls::crypto::ring::default_provider().install_default();

        let (tx, mut rx) = tokio::sync::mpsc::channel::<Value>(4);
        let app = Router::new().fallback(move |Json(body): Json<Value>| {
            let tx = tx.clone();
            async move {
                let _ = tx.send(body.clone()).await;
                let stream = body["stream"].as_bool() == Some(true);
                let text = body["messages"][0]["content"]
                    .as_str()
                    .unwrap_or_default()
                    .to_owned();
                if body.get("max_tokens").is_some() {
                    if stream {
                        let frames = [
                            format!(
                                "event: message_start\ndata: {}\n\n",
                                json!({"type":"message_start","message":{"id":"msg_kimi","type":"message","role":"assistant","model":"kimi-k2","content":[],"stop_reason":null,"usage":{"input_tokens":1,"output_tokens":0}}})
                            ),
                            format!(
                                "event: content_block_start\ndata: {}\n\n",
                                json!({"type":"content_block_start","index":0,"content_block":{"type":"text","text":""}})
                            ),
                            format!(
                                "event: content_block_delta\ndata: {}\n\n",
                                json!({"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":text}})
                            ),
                            format!(
                                "event: content_block_stop\ndata: {}\n\n",
                                json!({"type":"content_block_stop","index":0})
                            ),
                            format!(
                                "event: message_delta\ndata: {}\n\n",
                                json!({"type":"message_delta","delta":{"stop_reason":"end_turn","stop_sequence":null},"usage":{"output_tokens":1}})
                            ),
                            format!(
                                "event: message_stop\ndata: {}\n\n",
                                json!({"type":"message_stop"})
                            ),
                        ]
                        .concat();
                        axum::response::Response::builder()
                            .header("content-type", "text/event-stream")
                            .body(axum::body::Body::from(frames))
                            .unwrap()
                    } else {
                        axum::Json(json!({
                            "id": "msg_kimi",
                            "type": "message",
                            "role": "assistant",
                            "model": "kimi-k2",
                            "content": [{"type": "text", "text": text}],
                            "stop_reason": "end_turn",
                            "stop_sequence": null,
                            "usage": {"input_tokens": 1, "output_tokens": 1}
                        }))
                        .into_response()
                    }
                } else if stream {
                    let frames = format!(
                        "data: {}\n\ndata: {}\n\ndata: [DONE]\n\n",
                        json!({"id":"chat_kimi","object":"chat.completion.chunk","model":"kimi-k2","choices":[{"index":0,"delta":{"role":"assistant","content":text},"finish_reason":null}]}),
                        json!({"id":"chat_kimi","object":"chat.completion.chunk","model":"kimi-k2","choices":[{"index":0,"delta":{},"finish_reason":"stop"}]})
                    );
                    axum::response::Response::builder()
                        .header("content-type", "text/event-stream")
                        .body(axum::body::Body::from(frames))
                        .unwrap()
                } else {
                    axum::Json(json!({
                        "id": "chat_kimi",
                        "object": "chat.completion",
                        "model": "kimi-k2",
                        "choices": [{"index": 0, "message": {"role": "assistant", "content": text}, "finish_reason": "stop"}],
                        "usage": {"prompt_tokens": 1, "completion_tokens": 1, "total_tokens": 2}
                    }))
                    .into_response()
                }
            }
        });
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("listener");
        let addr = listener.local_addr().expect("addr");
        let task = tokio::spawn(async move {
            axum::serve(listener, app).await.expect("serve");
        });

        let db = Arc::new(crate::database::Database::memory().expect("db"));
        let gateway = crate::proxy::server::ProxyServer::new(
            crate::proxy::ProxyConfig {
                listen_port: 0,
                ..Default::default()
            },
            db.clone(),
            None,
        );
        let info = gateway.start().await.expect("start");
        let local = format!(
            "http://127.0.0.1:{}/agents/kimi/providers/fixture/v1",
            info.port
        );
        let backup = Backup {
            path: std::path::PathBuf::from("unused-test-config"),
            routes: vec![native::Route {
                id: "fixture".into(),
                pointer: "/unused".into(),
                provider_id: "fixture".into(),
                models: vec!["kimi-k2".into()],
                upstream: format!("http://{addr}/v1"),
                local: local.clone(),
                created_provider: None,
            }],
        };
        db.save_live_backup("kimi", &serde_json::to_string(&backup).expect("backup"))
            .await
            .expect("persist");
        db.set_setting(&native::enabled_key("kimi"), "true")
            .expect("enabled");

        let client = reqwest::Client::builder()
            .no_proxy()
            .build()
            .expect("client");
        for stream in [false, true] {
            for (suffix, body) in [
                (
                    "chat/completions",
                    json!({"model":"kimi-k2","messages":[{"role":"user","content":"13800001234"}],"stream":stream}),
                ),
                (
                    "messages",
                    json!({"model":"kimi-k2","max_tokens":64,"messages":[{"role":"user","content":"13800001234"}],"stream":stream}),
                ),
            ] {
                let response = client
                    .post(format!("{local}/{suffix}"))
                    .bearer_auth("synthetic-kimi-key")
                    .header("x-api-key", "synthetic-kimi-key")
                    .json(&body)
                    .send()
                    .await
                    .expect("request");
                assert_eq!(response.status(), 200, "suffix={suffix} stream={stream}");
                let text = response.text().await.expect("body");
                assert!(
                    text.contains("13800001234"),
                    "suffix={suffix} stream={stream} text={text}"
                );
                assert!(
                    !text.contains("rredact-"),
                    "suffix={suffix} stream={stream} text={text}"
                );
                let sent = rx.recv().await.expect("upstream");
                let sent_str = sent.to_string();
                assert!(!sent_str.contains("13800001234"));
                assert!(sent_str.contains("rredact-cn_phone-"));
            }
        }

        gateway.stop().await.expect("stop");
        task.abort();
    }
}

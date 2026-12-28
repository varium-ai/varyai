//! Explicit upstream overrides for clients with dedicated native routes.
use super::{
    forwarder::RequestForwarder, intent::trace, protocol_bridge::Protocol, qoder_usage::Job,
    server::ProxyState, ProxyError,
};
use crate::{app_config::AppType, provider::Provider};
use axum::{
    http::{header, request::Parts, Uri},
    response::Response,
};
use serde_json::{json, Value};
use std::sync::Arc;
use std::time::Instant;

#[derive(Clone)]
pub(super) struct ProviderTrace(pub Arc<trace::Request>);

fn invalid() -> ProxyError {
    ProxyError::ConfigError("Invalid native upstream protocol configuration".into())
}

pub(super) async fn handle(
    axum::extract::State(state): axum::extract::State<ProxyState>,
    axum::extract::Path((app, id, path)): axum::extract::Path<(String, String, String)>,
    request: axum::extract::Request,
) -> Result<Response, ProxyError> {
    let diag = super::request_diagnostics::from_request(&request);
    let fail_detail = |stage: &'static str, detail: &'static str| {
        if let Some(diag) = &diag {
            diag.record_error(stage, "config_error", Some(detail), None, Vec::new());
        }
        invalid()
    };
    if let Some(diag) = &diag {
        diag.set_route_target(Some(&id), None, None);
        diag.set_stage("route_parse");
    }
    let app_type = match app.as_str() {
        "hermes" => AppType::Hermes,
        "trae" => AppType::Trae,
        "trae-intl" => AppType::TraeIntl,
        _ => return Err(fail_detail("route_parse", "unsupported_app")),
    };
    if let Some(diag) = &diag {
        diag.set_agent(
            super::request_diagnostics::canonical_agent_id(app_type.as_str()).unwrap_or("unknown"),
        );
        diag.set_stage("auth");
    }
    let supplied = request
        .headers()
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        == Some("Bearer varyai-local")
        || request
            .headers()
            .get("x-api-key")
            .and_then(|v| v.to_str().ok())
            == Some("varyai-local");
    if !supplied {
        if let Some(diag) = &diag {
            diag.record_error("auth", "auth_error", Some("auth_failed"), None, Vec::new());
        }
        return Err(ProxyError::AuthError(
            "Invalid local routing credential".into(),
        ));
    }
    if let Some(diag) = &diag {
        diag.set_stage("provider_lookup");
    }
    let started = Instant::now();
    let db = state.db.clone();
    let provider = tokio::task::spawn_blocking(move || db.get_provider_by_id(&id, &app))
        .await
        .map_err(|_| fail_detail("provider_lookup", "provider_lookup_join_failed"))?
        .map_err(|_| fail_detail("provider_lookup", "provider_lookup_failed"))?;
    let provider = provider
        .filter(|p| p.category.as_deref() != Some("official"))
        .ok_or_else(|| fail_detail("provider_lookup", "provider_not_found"))?;
    let responses_route = matches!(app_type, AppType::Trae | AppType::TraeIntl)
        && path == "v1/responses"
        && crate::services::upstream_protocol::trae_native_responses(&provider);
    if responses_route
        && (!super::connections::local_client(&request)
            || provider
                .meta
                .as_ref()
                .and_then(|meta| meta.live_config_managed)
                != Some(true))
    {
        return Err(fail_detail("admission", "responses_admission_failed"));
    }
    if !responses_route
        && !needs_conversion(&provider, request.uri())
            .map_err(|_| fail_detail("route_parse", "conversion_check_failed"))?
    {
        return Err(fail_detail("route_parse", "conversion_not_needed"));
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
    let mut payload: Value =
        serde_json::from_slice(&bytes).map_err(|_| fail_detail("json_parse", "json_parse"))?;
    let model = payload["model"]
        .as_str()
        .ok_or_else(|| fail_detail("model_validate", "missing_model"))?
        .to_owned();
    if let Some(diag) = &diag {
        diag.set_route_target(Some(&provider.id), Some(&model), None);
    }
    if !provider.settings_config["models"]
        .as_array()
        .is_some_and(|models| {
            models
                .iter()
                .any(|m| m["model"] == model || m["id"] == model)
        })
    {
        return Err(fail_detail("model_validate", "model_not_allowed"));
    }
    if responses_route {
        let trace = state.intent_runtime.traces.begin(
            app_type.as_str(),
            &model,
            &provider.name,
            "ordered",
            started,
        );
        trace.observe_history(app_type.as_str(), &parts.headers, &payload);
        if let Some(id) = super::intent::identity::title_session(
            app_type.as_str(),
            &parts.headers,
            &payload,
            true,
        ) {
            trace.native_session(&id);
        } else if let Some(digest) =
            super::intent::identity::trae_title_turn(app_type.as_str(), &parts.headers, &payload)
        {
            trace.trae_title_turn(digest);
        }
        trace.plan(vec![trace::Candidate::direct(&provider, &model)], None);
        match super::security::inspect_with_context(
            &app_type,
            &app_type,
            &provider.id,
            Some(&trace.id),
            &mut payload,
            &parts.headers,
        ) {
            Ok(Some(blocked)) => {
                trace.finish(blocked.status().as_u16(), trace::State::Failed);
                return Ok(blocked);
            }
            Ok(None) => {}
            Err(error) => {
                trace.finish(502, trace::State::Failed);
                return Err(error);
            }
        }
        trace.step(trace::Kind::Attempt, Some(0), None);
        let trace = Arc::new(trace);
        parts.extensions.insert(ProviderTrace(trace.clone()));
        return match forward_trae_responses(&provider, parts, payload).await {
            Ok(response) => Ok(response),
            Err(error) => {
                trace.finish(502, trace::State::Failed);
                Err(error)
            }
        };
    }
    if let Some(blocked) = super::security::inspect_and_intercept_mut_with_headers(
        &app_type,
        &mut payload,
        &parts.headers,
    )? {
        return Ok(blocked);
    }
    state
        .intent_runtime
        .traces
        .observe_direct_history(app_type.as_str(), &parts.headers, &payload);
    let job = Job {
        scope: crate::services::usage_scope::UsageScope::request(
            app_type.as_str(),
            &parts.headers,
            &payload,
        ),
        app_type: app_type.as_str().into(),
        db: state.db.clone(),
        provider_id: provider.id.clone(),
        request_model: model,
        session_id: super::security::audit_session_id(&app_type, &parts.headers, &payload),
        usage: Default::default(),
        latency_ms: 0,
        status: 0,
        streaming: payload["stream"].as_bool().unwrap_or(false),
    };
    forward(&state, app_type, &provider, parts, payload, Some(job)).await
}

pub(super) fn normalize_trae_responses(payload: &mut Value) -> bool {
    // TRAE can replay reasoning content without the Responses summary field.
    // Retain the original history and fill only the missing required array.
    let mut changed = false;
    if let Some(input) = payload["input"].as_array_mut() {
        for item in input {
            if item["type"] == "reasoning" {
                if let Some(object) = item.as_object_mut() {
                    object.entry("summary").or_insert_with(|| {
                        changed = true;
                        json!([])
                    });
                }
            }
        }
    }
    changed
}

/// Add TRAE's required reasoning summary without re-encoding native values.
pub(super) fn normalize_trae_responses_raw(raw: &[u8]) -> Result<Option<Vec<u8>>, &'static str> {
    use serde_json::value::{to_raw_value, RawValue};
    type Fields = std::collections::BTreeMap<String, Box<RawValue>>;
    const INVALID: &str = "routing_invalid_json";
    let mut fields: Fields = serde_json::from_slice(raw).map_err(|_| INVALID)?;
    let Some(input) = fields.get("input") else {
        return Ok(None);
    };
    let Ok(mut items) = serde_json::from_str::<Vec<Box<RawValue>>>(input.get()) else {
        return Ok(None);
    };
    let mut changed = false;
    for item in &mut items {
        let Ok(mut object) = serde_json::from_str::<Fields>(item.get()) else {
            continue;
        };
        let reasoning = object.get("type").is_some_and(|kind| {
            serde_json::from_str::<String>(kind.get()).ok().as_deref() == Some("reasoning")
        });
        if reasoning && !object.contains_key("summary") {
            object.insert(
                "summary".into(),
                to_raw_value(&json!([])).map_err(|_| INVALID)?,
            );
            *item = to_raw_value(&object).map_err(|_| INVALID)?;
            changed = true;
        }
    }
    if !changed {
        return Ok(None);
    }
    fields.insert("input".into(), to_raw_value(&items).map_err(|_| INVALID)?);
    serde_json::to_vec(&fields).map(Some).map_err(|_| INVALID)
}

async fn forward_trae_responses(
    provider: &Provider,
    mut parts: Parts,
    mut payload: Value,
) -> Result<Response, ProxyError> {
    normalize_trae_responses(&mut payload);
    let config = &provider.settings_config;
    let mut target =
        url::Url::parse(config["baseUrl"].as_str().ok_or_else(invalid)?).map_err(|_| invalid())?;
    let path = target.path().trim_end_matches('/');
    let path = if path.ends_with("/responses") {
        path.to_owned()
    } else {
        format!("{path}/responses")
    };
    let query = [target.query(), parts.uri.query()]
        .into_iter()
        .flatten()
        .filter(|value| !value.is_empty())
        .collect::<Vec<_>>()
        .join("&");
    target.set_path(&path);
    target.set_query((!query.is_empty()).then_some(query.as_str()));
    target.set_fragment(None);
    for name in [
        "authorization",
        "x-api-key",
        "proxy-authorization",
        "cookie",
    ] {
        parts.headers.remove(name);
    }
    let key = config["apiKey"].as_str().ok_or_else(invalid)?;
    parts.headers.insert(
        header::AUTHORIZATION,
        http::HeaderValue::from_str(&format!("Bearer {key}")).map_err(|_| invalid())?,
    );
    parts.headers.insert(
        header::ACCEPT_ENCODING,
        http::HeaderValue::from_static("identity"),
    );
    let bytes = serde_json::to_vec(&payload).map_err(|_| invalid())?;
    // Native bridge observations already account for TRAE usage.
    super::qoder::send(target.into(), parts, bytes, None, Some(payload)).await
}

pub(super) fn needs_conversion(provider: &Provider, uri: &Uri) -> Result<bool, ProxyError> {
    let Some(format) = provider.meta.as_ref().and_then(|m| m.api_format.as_deref()) else {
        return Ok(false);
    };
    let output = Protocol::from_format(format).ok_or_else(invalid)?;
    let input = if uri.path().ends_with("/chat/completions") {
        Protocol::Chat
    } else if uri.path().ends_with("/responses") {
        Protocol::Responses
    } else if uri.path().ends_with("/messages") {
        Protocol::Anthropic
    } else {
        return Err(invalid());
    };
    Ok(input != output)
}

pub(super) async fn forward(
    state: &ProxyState,
    app: AppType,
    provider: &Provider,
    mut parts: Parts,
    payload: Value,
    job: Option<Job>,
) -> Result<Response, ProxyError> {
    let start = Instant::now();
    let config = &provider.settings_config;
    let base = config["baseUrl"]
        .as_str()
        .or(config["base_url"].as_str())
        .or(config["url"].as_str())
        .ok_or_else(invalid)?;
    let key = config["apiKey"]
        .as_str()
        .or(config["api_key"].as_str())
        .ok_or_else(invalid)?;
    let mut base = url::Url::parse(base).map_err(|_| invalid())?;
    let query = [base.query(), parts.uri.query()]
        .into_iter()
        .flatten()
        .filter(|value| !value.is_empty())
        .collect::<Vec<_>>()
        .join("&");
    base.set_query(None);
    base.set_fragment(None);
    let path = base.path().trim_end_matches('/');
    let path = path
        .strip_suffix("/chat/completions")
        .unwrap_or(path)
        .to_string();
    base.set_path(&path);
    let mut upstream = provider.clone();
    if parts
        .extensions
        .get::<super::tool_observation::channel::ResponseMetadata>()
        .is_none()
    {
        let protocol = if parts.uri.path().ends_with("/chat/completions") {
            Protocol::Chat
        } else if parts.uri.path().ends_with("/responses") {
            Protocol::Responses
        } else {
            Protocol::Anthropic
        };
        if let Some(metadata) = super::tool_observation::mount::native_metadata(
            &app,
            protocol,
            &parts.headers,
            &payload,
        ) {
            parts.extensions.insert(metadata);
        }
    }
    let auth_field = if config["authType"] == "api-key" {
        "ANTHROPIC_API_KEY"
    } else {
        "ANTHROPIC_AUTH_TOKEN"
    };
    upstream.settings_config = json!({"env":{"ANTHROPIC_BASE_URL":base.as_str(),(auth_field):key}});
    // Client login credentials and vendor headers do not belong to another protocol.
    let mut headers = http::HeaderMap::new();
    for name in [
        "content-type",
        "accept",
        "user-agent",
        "x-session-id",
        "session_id",
    ] {
        if let Some(value) = parts.headers.get(name) {
            headers.insert(http::HeaderName::from_static(name), value.clone());
        }
    }
    headers.insert(
        header::ACCEPT_ENCODING,
        http::HeaderValue::from_static("identity"),
    );
    parts.headers = headers;
    let session = job.as_ref().and_then(|j| j.session_id.clone());
    // Prefer metadata captured before native credentials/session headers were filtered.
    let observation = parts
        .extensions
        .get::<super::tool_observation::channel::ResponseMetadata>()
        .cloned();
    if let Some(metadata) = observation {
        parts
            .extensions
            .insert(super::tool_observation::mount::ClientToolObservation(
                metadata.client,
            ));
        parts
            .extensions
            .insert(super::tool_observation::mount::ClientToolSession(
                metadata.session_id,
            ));
    }
    let forwarder = RequestForwarder::new(
        state.provider_router.clone(),
        600,
        state.status.clone(),
        state.current_providers.clone(),
        state.gemini_shadow.clone(),
        state.codex_chat_history.clone(),
        state.failover_manager.clone(),
        state.app_handle.clone(),
        provider.id.clone(),
        session.clone().unwrap_or_default(),
        session.is_some(),
        600,
        600,
        Default::default(),
        Default::default(),
        Default::default(),
        0,
    );
    let endpoint = if parts.uri.path().ends_with("/chat/completions") {
        "/v1/chat/completions"
    } else if parts.uri.path().ends_with("/responses") {
        "/v1/responses"
    } else {
        "/v1/messages"
    };
    let endpoint = if query.is_empty() {
        endpoint.to_owned()
    } else {
        format!("{endpoint}?{query}")
    };
    let diag = super::request_diagnostics::from_extensions(&parts.extensions);
    if let Some(diag) = &diag {
        diag.record_attempt();
        diag.set_stage("upstream_send");
    }
    let (response, _, model, _, _) = forwarder
        .forward(
            &app,
            &parts.method,
            &upstream,
            &endpoint,
            &payload,
            &parts.headers,
            &parts.extensions,
            &super::providers::ClaudeAdapter::new(),
        )
        .await
        .inspect_err(|err| {
            if let Some(diag) = &diag {
                diag.record_proxy_error("upstream_send", err);
            }
        })?;
    let trace = parts
        .extensions
        .get::<super::gateway::GatewayUpstreamModel>()
        .cloned();
    if response.status().is_success() {
        if let Some(trace) = &trace {
            trace.record(model.as_deref());
        }
    }
    // Collect usage from the converted client response, using the original agent attribution.
    super::qoder::relay_response(response, job, start, None, None, None).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        database::Database,
        proxy::{server::ProxyServer, ProxyConfig},
        services::agent_clients::{Backup, Route},
    };
    use axum::{body::Body, http::StatusCode, response::IntoResponse, routing::post, Router};
    use std::sync::{
        atomic::{AtomicU16, AtomicUsize, Ordering},
        Arc,
    };

    #[test]
    fn trae_raw_normalization_only_fills_missing_reasoning_summary(
    ) -> Result<(), Box<dyn std::error::Error>> {
        let raw = br#"{"input":[{"type":"reasoning","id":"synthetic-missing","encrypted_content":"synthetic-opaque"},{"type":"reasoning","summary":null},{"type":"reasoning","summary":[{"type":"summary_text","text":"Synthetic summary"}]},{"type":"message","content":[]}]}"#;
        let normalized = normalize_trae_responses_raw(raw)?.ok_or("missing normalization")?;
        let body: Value = serde_json::from_slice(&normalized)?;
        assert_eq!(body["input"][0]["summary"], json!([]));
        assert_eq!(body["input"][0]["encrypted_content"], "synthetic-opaque");
        assert!(body["input"][1]["summary"].is_null());
        assert_eq!(body["input"][2]["summary"][0]["text"], "Synthetic summary");
        assert!(body["input"][3].get("summary").is_none());
        assert!(normalize_trae_responses_raw(&normalized)?.is_none());
        for unchanged in [
            br#"{"input":"Synthetic question"}"#.as_slice(),
            br#"{"input":[null,{"type":"message","content":[]}]}"#.as_slice(),
        ] {
            assert!(normalize_trae_responses_raw(unchanged)?.is_none());
        }
        Ok(())
    }

    #[tokio::test]
    #[serial_test::serial]
    async fn trae_responses_preserves_multi_turn_history_with_auditing_disabled(
    ) -> Result<(), Box<dyn std::error::Error>> {
        for edition in crate::services::trae_bridge::shared::Edition::ALL {
            assert_trae_responses_after_restart(edition.app()).await?;
        }
        Ok(())
    }

    async fn latest_finished_trace(
        store: &trace::Store,
    ) -> Result<trace::Route, tokio::time::error::Elapsed> {
        tokio::time::timeout(std::time::Duration::from_secs(1), async {
            loop {
                if let Some(row) = store
                    .snapshot()
                    .into_iter()
                    .next()
                    .filter(|r| r.status.is_some())
                {
                    return row;
                }
                tokio::time::sleep(std::time::Duration::from_millis(5)).await;
            }
        })
        .await
    }

    async fn assert_trae_responses_after_restart(
        app: &str,
    ) -> Result<(), Box<dyn std::error::Error>> {
        use super::super::security::{
            runtime::set_security_runtime_for_test, SecurityRuntimeConfig,
        };
        struct ResetSecurity;
        impl Drop for ResetSecurity {
            fn drop(&mut self) {
                set_security_runtime_for_test(SecurityRuntimeConfig::default());
            }
        }
        let _reset = ResetSecurity;
        set_security_runtime_for_test(SecurityRuntimeConfig {
            enabled: false,
            ..Default::default()
        });
        let observed = Arc::new(std::sync::Mutex::new(Vec::new()));
        let received = observed.clone();
        let status = Arc::new(AtomicU16::new(200));
        let upstream_status = status.clone();
        let response_bytes = "event: response.completed\ndata: {\"type\":\"response.completed\",\"response\":{\"output\":[{\"type\":\"message\",\"role\":\"assistant\",\"content\":[{\"type\":\"output_text\",\"text\":\"fixture reply\"}]}]}}\n\n";
        let upstream = Router::new().fallback(post(move |request: axum::extract::Request| {
            let received = received.clone();
            let status = upstream_status.clone();
            async move {
                let (parts, body) = request.into_parts();
                let bytes = axum::body::to_bytes(body, 1024 * 1024).await.unwrap();
                let payload: Value = serde_json::from_slice(&bytes).unwrap();
                let valid = payload["input"][2]["summary"] == json!([]);
                received
                    .lock()
                    .unwrap()
                    .push((parts.uri, parts.headers, payload));
                let code = if valid {
                    status.load(Ordering::Relaxed)
                } else {
                    502
                };
                (
                    StatusCode::from_u16(code).unwrap(),
                    [
                        ("content-type", "text/event-stream"),
                        ("x-fixture-response", "kept"),
                    ],
                    response_bytes,
                )
            }
        }));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
        let address = listener.local_addr()?;
        let task = tokio::spawn(async move {
            let _ = axum::serve(listener, upstream).await;
        });
        let db = Arc::new(Database::memory()?);
        db.set_setting(crate::services::trae_bridge::ENABLED_KEY, "false")?;
        let runtime = Arc::new(super::super::intent::Runtime::default());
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
        let endpoint = |port| {
            format!(
                "http://127.0.0.1:{port}/upstream/{app}/providers/fixture/v1/responses?client=kept"
            )
        };
        let url = endpoint(info.port);
        let client = reqwest::Client::builder().no_proxy().build()?;
        let payload = json!({
            "model":"fixture", "stream":true, "store":false, "max_output_tokens":8192,
            "tools":[{"type":"function","name":"fixture_tool","parameters":{"type":"object"}}],
            "input":[
                {"role":"system","content":[{"type":"input_text","text":"Synthetic system text"}]},
                {"role":"user","content":[{"type":"input_text","text":"Synthetic first turn"}]},
                {"type":"reasoning","content":[{"type":"reasoning_text","text":"Synthetic retained thought"}],"extra":"preserved"},
                {"type":"message","role":"assistant","status":"completed","content":[{"type":"output_text","text":"Synthetic first answer"}]},
                {"type":"reasoning","id":"rs_fixture","summary":[{"type":"summary_text","text":"Synthetic summary"}],"encrypted_content":"synthetic-encrypted-state"},
                {"type":"reasoning","summary":null,"extra":"retain explicit values"},
                {"role":"user","content":[{"type":"input_text","text":"Synthetic second turn"}]}
            ], "custom_parameter":{"keep":true}
        });
        let mut expected = payload.clone();
        expected["input"][2]["summary"] = json!([]);
        for (base_path, code, streaming) in [
            ("/api/v1", 200, true),
            ("/api/v1/responses", 429, false),
            ("", 502, true),
        ] {
            let mut provider = Provider::with_id(
                "fixture".into(),
                "Fixture".into(),
                json!({
                    "baseUrl":format!("http://{address}{base_path}?base=kept"), "apiKey":"synthetic-upstream",
                    "protocol":"openai-responses", "models":[{"model":"fixture"}]
                }),
                None,
            );
            provider
                .meta
                .get_or_insert_with(Default::default)
                .live_config_managed = Some(true);
            db.save_provider(app, &provider)?;
            status.store(code, Ordering::Relaxed);
            let mut request = payload.clone();
            request["stream"] = json!(streaming);
            let response = client
                .post(&url)
                .bearer_auth("varyai-local")
                .header("openai-beta", "fixture-feature")
                .header("x-fixture-client", "preserved")
                .header("cookie", "synthetic-private-cookie")
                .header("x-api-key", "varyai-local")
                .json(&request)
                .send()
                .await?;
            assert_eq!(response.status().as_u16(), code);
            assert_eq!(response.headers()["x-fixture-response"], "kept");
            assert_eq!(response.text().await?, response_bytes);
            let row = latest_finished_trace(&runtime.traces).await?;
            assert_eq!(row.status, Some(code));
            assert_eq!(row.candidates[0].provider_id, "fixture");
            assert_eq!(row.agent, app);
            let rows = observed.lock().unwrap();
            let (uri, headers, actual) = rows.last().unwrap();
            assert_eq!(
                uri.path(),
                if base_path.is_empty() {
                    "/responses"
                } else {
                    "/api/v1/responses"
                }
            );
            assert_eq!(uri.query(), Some("base=kept&client=kept"));
            assert_eq!(headers["authorization"], "Bearer synthetic-upstream");
            assert_eq!(headers["openai-beta"], "fixture-feature");
            assert_eq!(headers["x-fixture-client"], "preserved");
            assert!(!headers.contains_key("x-api-key"));
            assert!(!headers.contains_key("cookie"));
            expected["stream"] = json!(streaming);
            assert_eq!(actual, &expected);
        }
        let count = observed.lock().unwrap().len();
        assert_eq!(count, 3, "upstream failures must not be retried implicitly");
        assert!(!client
            .post(&url)
            .bearer_auth("synthetic-wrong-key")
            .json(&payload)
            .send()
            .await?
            .status()
            .is_success());
        let mut unconfigured = payload.clone();
        unconfigured["model"] = json!("unconfigured");
        assert!(!client
            .post(&url)
            .bearer_auth("varyai-local")
            .json(&unconfigured)
            .send()
            .await?
            .status()
            .is_success());
        assert!(!client
            .post(url.replace(&format!("/{app}/"), "/hermes/"))
            .bearer_auth("varyai-local")
            .json(&payload)
            .send()
            .await?
            .status()
            .is_success());
        assert!(!client
            .post(url.replace("/v1/responses", "/v1/unknown/responses"))
            .bearer_auth("varyai-local")
            .json(&payload)
            .send()
            .await?
            .status()
            .is_success());
        assert_eq!(observed.lock().unwrap().len(), count);
        drop(client);
        server.stop().await?;

        let runtime = Arc::new(super::super::intent::Runtime::default());
        let restarted = ProxyServer::new(
            ProxyConfig {
                listen_port: 0,
                ..Default::default()
            },
            db.clone(),
            None,
        )
        .with_intent_runtime(runtime.clone());
        let url = endpoint(restarted.start().await?.port);
        let client = reqwest::Client::builder().no_proxy().build()?;
        status.store(200, Ordering::Relaxed);
        let response = client
            .post(&url)
            .bearer_auth("varyai-local")
            .json(&payload)
            .send()
            .await?;
        assert_eq!(response.status(), StatusCode::OK);
        response.bytes().await?;
        assert_eq!(observed.lock().unwrap().len(), count + 1);
        assert_eq!(
            latest_finished_trace(&runtime.traces).await?.state,
            trace::State::Completed
        );
        assert!(!db.get_bool_flag(crate::services::trae_bridge::ENABLED_KEY)?);

        let mut policy = SecurityRuntimeConfig::default();
        policy.builtin_action_overrides.insert(
            "chinese_phone_number".into(),
            super::super::security::AuditAction::Block,
        );
        set_security_runtime_for_test(policy);
        let response = client
            .post(&url)
            .bearer_auth("varyai-local")
            .json(&json!({"model":"fixture","input":"Synthetic test phone 13800138000"}))
            .send()
            .await?;
        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
        assert!(!client
            .post(&url)
            .bearer_auth("varyai-local")
            .header("origin", "https://fixture.invalid")
            .json(&payload)
            .send()
            .await?
            .status()
            .is_success());
        assert_eq!(observed.lock().unwrap().len(), count + 1);
        assert_eq!(
            latest_finished_trace(&runtime.traces).await?.state,
            trace::State::Failed
        );
        restarted.stop().await?;
        task.abort();
        Ok(())
    }

    #[tokio::test]
    #[serial_test::serial]
    async fn native_routes_convert_gemini_requests_and_json_or_streamed_tool_responses(
    ) -> Result<(), Box<dyn std::error::Error>> {
        crate::proxy::security::runtime::ensure_security_runtime_for_test();
        let calls = Arc::new(AtomicUsize::new(0));
        let status = Arc::new(AtomicU16::new(200));
        let observed = calls.clone();
        let control = status.clone();
        let upstream = Router::new().fallback(post(move |request: axum::extract::Request| {
            let calls = observed.clone();
            let status = control.clone();
            async move {
                let (parts, body) = request.into_parts();
                assert!(parts.uri.path().starts_with("/v1beta/models/fixture:"));
                let query = parts.uri.query().unwrap_or_default();
                assert!(query.contains("fixture-client="));
                if query.contains("fixture-client=workbuddy") {
                    assert!(query.contains("fixture-base=kept"));
                }
                assert_eq!(parts.headers.get("x-goog-api-key").and_then(|v| v.to_str().ok()), Some("synthetic-upstream"));
                for name in ["authorization", "cookie", "cosy-key", "x-codebuddy-token", "x-api-key"] {
                    assert!(!parts.headers.contains_key(name), "native credential header leaked: {name}");
                }
                let bytes = axum::body::to_bytes(body, 1024 * 1024).await.map_err(|_| StatusCode::BAD_REQUEST)?;
                let body: Value = serde_json::from_slice(&bytes).map_err(|_| StatusCode::BAD_REQUEST)?;
                assert!(body["contents"].to_string().contains("fixture-question"));
                assert!(body["tools"].to_string().contains("read_file"));
                calls.fetch_add(1, Ordering::SeqCst);
                if status.load(Ordering::SeqCst) == 503 {
                    return Ok::<_, StatusCode>((StatusCode::SERVICE_UNAVAILABLE, axum::Json(json!({"error":{"message":"synthetic failure"}}))).into_response());
                }
                let response = json!({"candidates":[{"content":{"role":"model","parts":[{"text":"fixture-reply"},{"functionCall":{"id":"fixture-call","name":"read_file","args":{"path":"fixture.txt"}}}]},"finishReason":"STOP"}],"usageMetadata":{"promptTokenCount":7,"candidatesTokenCount":3,"totalTokenCount":10}});
                Ok(if parts.uri.path().ends_with(":streamGenerateContent") {
                    ([(header::CONTENT_TYPE, "text/event-stream")], Body::from(format!("data: {response}\n\n"))).into_response()
                } else {
                    axum::Json(response).into_response()
                })
            }
        }));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
        let address = listener.local_addr()?;
        let task = tokio::spawn(async move {
            let _ = axum::serve(listener, upstream).await;
        });
        let db = Arc::new(Database::memory()?);
        db.set_setting(crate::services::qoder_proxy::ENABLED_KEY, "true")?;
        let server = ProxyServer::new(
            ProxyConfig {
                listen_port: 0,
                ..Default::default()
            },
            db.clone(),
            None,
        );
        server
            .set_workbuddy_upstream(Some("https://official.example/v2".into()))
            .await;
        let info = server.start().await?;
        let client = reqwest::Client::new();
        let dir = tempfile::tempdir()?;
        for app in [
            "qoder",
            "workbuddy",
            "kimi",
            "qwen",
            "zcode",
            "trae",
            "hermes",
        ] {
            for (protocol, suffix) in [
                ("openai", "chat/completions"),
                ("openai-responses", "responses"),
                ("anthropic", "messages"),
            ] {
                if app == "workbuddy" && protocol != "openai" {
                    continue;
                }
                let base = format!("http://{address}/v1beta");
                let mut provider = Provider::with_id(
                    "fixture".into(),
                    "Fixture".into(),
                    json!({"baseUrl":base,"base_url":base,"url":format!("{base}/chat/completions"),"apiKey":"synthetic-upstream","api_key":"synthetic-upstream","protocol":protocol,"authType":"bearer","model":"fixture","id":"fixture","name":"Fixture","models":[{"model":"fixture","id":"fixture"}]}),
                    None,
                );
                provider.meta = Some(serde_json::from_value(
                    json!({"apiFormat":"gemini_native"}),
                )?);
                if app == "workbuddy" {
                    provider.settings_config["baseUrl"] = json!("http://127.0.0.1:1/unused");
                    provider.settings_config["url"] =
                        json!(format!("{base}/chat/completions?fixture-base=kept"));
                }
                db.save_provider(app, &provider)?;
                let prefix = match app {
                    "qoder" => "/qoder/providers/fixture/v1".to_owned(),
                    "workbuddy" => "/workbuddy/providers/fixture".to_owned(),
                    "hermes" | "trae" => format!("/upstream/{app}/providers/fixture/v1"),
                    _ => {
                        db.set_setting(&crate::services::agent_clients::enabled_key(app), "true")?;
                        let prefix = format!("/agents/{app}/providers/fixture/v1");
                        db.save_live_backup(
                            app,
                            &serde_json::to_string(&Backup {
                                path: dir.path().join(app),
                                routes: vec![Route {
                                    id: "fixture".into(),
                                    pointer: String::new(),
                                    upstream: base,
                                    local: format!("http://127.0.0.1:{}{prefix}", info.port),
                                    models: vec!["fixture".into()],
                                    provider_id: "fixture".into(),
                                    created_provider: None,
                                }],
                            })?,
                        )
                        .await?;
                        prefix
                    }
                };
                let url = format!(
                    "http://127.0.0.1:{}{prefix}/{suffix}?fixture-client={app}",
                    info.port
                );
                for (stream, failure) in [(false, false), (true, false), (false, true)] {
                    status.store(if failure { 503 } else { 200 }, Ordering::SeqCst);
                    let schema = json!({"type":"object","properties":{"path":{"type":"string"}},"required":["path"]});
                    let mut body = match protocol {
                        "anthropic" => {
                            json!({"model":"fixture","max_tokens":128,"stream":stream,"messages":[{"role":"user","content":"fixture-question"}],"tools":[{"name":"read_file","input_schema":schema}]})
                        }
                        "openai-responses" => {
                            json!({"model":"fixture","stream":stream,"input":"fixture-question","tools":[{"type":"function","name":"read_file","parameters":schema}]})
                        }
                        _ => {
                            json!({"model":"fixture","stream":stream,"messages":[{"role":"user","content":"fixture-question"}],"tools":[{"type":"function","function":{"name":"read_file","parameters":schema}}]})
                        }
                    };
                    if app == "workbuddy" {
                        body["messages"][0]["agent"] = json!("synthetic-agent");
                        body["messages"][0]["conversationRequestId"] =
                            json!("synthetic-conversation");
                        body["messages"][0]["startsNewUserRequest"] = json!(true);
                        body["reasoning_effort"] = json!("none");
                        body["reasoning_summary"] = json!("auto");
                    }
                    let response = client
                        .post(&url)
                        .header("authorization", "Bearer varyai-local")
                        .header("cookie", "synthetic-native-session")
                        .header("cosy-key", "synthetic-native-key")
                        .header("x-codebuddy-token", "synthetic-native-token")
                        .json(&body)
                        .send()
                        .await?;
                    assert_eq!(
                        response.status().as_u16(),
                        if failure { 503 } else { 200 },
                        "{app}/{protocol}"
                    );
                    let response = response.text().await?;
                    if failure {
                        assert!(response.contains("synthetic failure"));
                        continue;
                    }
                    assert!(
                        response.contains("fixture-reply")
                            && response.contains("read_file")
                            && response.contains("fixture.txt"),
                        "{app}/{protocol}: response content lost"
                    );
                    if stream {
                        assert!(
                            response.contains(match protocol {
                                "anthropic" => "message_stop",
                                "openai-responses" => "response.completed",
                                _ => "[DONE]",
                            }),
                            "{app}/{protocol}: missing terminal event"
                        );
                    } else {
                        let response: Value = serde_json::from_str(&response)?;
                        assert_eq!(
                            response["usage"][if protocol == "openai" {
                                "completion_tokens"
                            } else {
                                "output_tokens"
                            }],
                            3,
                            "{app}/{protocol}: usage lost"
                        );
                    }
                }
            }
        }
        assert_eq!(calls.load(Ordering::SeqCst), 57);
        server.stop().await?;
        task.abort();
        Ok(())
    }
}

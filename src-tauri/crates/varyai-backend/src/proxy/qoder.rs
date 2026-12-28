//! Native Qoder official and third-party model routing.
use super::{
    qoder_usage::{Collector, Job},
    server::ProxyState,
    ProxyError,
};
use crate::{app_config::AppType, database::Database};
use axum::{
    body::Body,
    extract::{Path, Request, State},
    http::{header, HeaderMap},
    response::Response,
};
use base64::{engine::general_purpose::STANDARD, Engine};
use serde_json::{json, Value};
use std::{
    sync::Arc,
    time::{Duration, Instant},
};
#[derive(Clone)]
pub struct OfficialState {
    pub traces: Arc<super::intent::trace::Store>,
    pub db: Arc<Database>,
    pub upstream: String,
}
fn invalid() -> ProxyError {
    ProxyError::InvalidRequest("Invalid Qoder model request; nothing was forwarded".into())
}
async fn enabled(db: Arc<Database>) -> Result<(), ProxyError> {
    let enabled = tokio::task::spawn_blocking(move || {
        db.get_bool_flag(crate::services::qoder_proxy::ENABLED_KEY)
    })
    .await
    .map_err(|_| invalid())?
    .map_err(|_| invalid())?;
    if enabled {
        Ok(())
    } else {
        Err(ProxyError::ConfigError("Qoder routing is disabled".into()))
    }
}
pub async fn handle_custom(
    State(state): State<ProxyState>,
    Path((id, path)): Path<(String, String)>,
    request: Request,
) -> Result<Response, ProxyError> {
    let diag = super::request_diagnostics::from_request(&request);
    if let Some(diag) = &diag {
        diag.set_agent("qoder");
        diag.set_route_target(Some(&id), None, None);
        diag.set_stage("routing_check");
    }
    enabled(state.db.clone()).await.inspect_err(|err| {
        if let Some(diag) = &diag {
            diag.record_proxy_error("routing_check", err);
        }
    })?;
    let suffix = path.strip_prefix("v1/").ok_or_else(|| {
        if let Some(diag) = &diag {
            diag.record_error(
                "route_parse",
                "invalid_request",
                Some("invalid_path"),
                None,
                Vec::new(),
            );
        }
        invalid()
    })?;
    let is_model = matches!(suffix, "chat/completions" | "responses" | "messages")
        && request.method() == http::Method::POST;
    if !is_model && !(suffix == "models" && request.method() == http::Method::GET) {
        if let Some(diag) = &diag {
            diag.record_error(
                "route_parse",
                "invalid_request",
                Some("unsupported_endpoint"),
                None,
                Vec::new(),
            );
        }
        return Err(invalid());
    }
    if let Some(diag) = &diag {
        diag.set_stage("provider_lookup");
    }
    let db = state.db.clone();
    let key = id.clone();
    let provider = tokio::task::spawn_blocking(move || db.get_provider_by_id(&key, "qoder"))
        .await
        .map_err(|_| {
            if let Some(diag) = &diag {
                diag.record_error(
                    "provider_lookup",
                    "invalid_request",
                    Some("provider_lookup_join_failed"),
                    None,
                    Vec::new(),
                );
            }
            invalid()
        })?
        .map_err(|_| {
            if let Some(diag) = &diag {
                diag.record_error(
                    "provider_lookup",
                    "invalid_request",
                    Some("provider_lookup_failed"),
                    None,
                    Vec::new(),
                );
            }
            invalid()
        })?
        .filter(|p| p.category.as_deref() != Some("official"))
        .ok_or_else(|| {
            if let Some(diag) = &diag {
                diag.record_error(
                    "provider_lookup",
                    "invalid_request",
                    Some("provider_not_found"),
                    None,
                    Vec::new(),
                );
            }
            invalid()
        })?;
    crate::qoder_config::validate_provider(&provider.settings_config).map_err(|_| {
        if let Some(diag) = &diag {
            diag.record_error(
                "provider_lookup",
                "invalid_request",
                Some("provider_invalid"),
                None,
                Vec::new(),
            );
        }
        invalid()
    })?;
    if let Some(diag) = &diag {
        diag.set_stage("auth");
    }
    let supplied = if provider.settings_config["authType"] == "api-key" {
        request
            .headers()
            .get("x-api-key")
            .and_then(|v| v.to_str().ok())
            == Some("varyai-local")
    } else {
        request
            .headers()
            .get(header::AUTHORIZATION)
            .and_then(|v| v.to_str().ok())
            == Some("Bearer varyai-local")
    };
    if !supplied {
        if let Some(diag) = &diag {
            diag.record_error(
                "auth",
                "invalid_request",
                Some("credential_mismatch"),
                None,
                Vec::new(),
            );
        }
        return Err(ProxyError::InvalidRequest(
            "Qoder managed credentials changed; reapply the configuration in Vary AI".into(),
        ));
    }
    if let Some(diag) = &diag {
        diag.set_stage("body_read");
    }
    let (mut parts, body) = request.into_parts();
    let bytes = super::read_request_body(body).await.map_err(|_| {
        if let Some(diag) = &diag {
            diag.record_error(
                "body_read",
                "invalid_request",
                Some("body_read"),
                None,
                Vec::new(),
            );
        }
        invalid()
    })?;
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
        serde_json::from_slice::<Value>(&bytes).map_err(|_| {
            if let Some(diag) = &diag {
                diag.record_error(
                    "json_parse",
                    "invalid_request",
                    Some("json_parse"),
                    None,
                    Vec::new(),
                );
            }
            invalid()
        })?
    } else {
        Value::Null
    };
    let model = payload
        .get("model")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    if is_model {
        if let Some(diag) = &diag {
            diag.set_route_target(Some(&id), Some(&model), None);
        }
        let expected = match provider.settings_config["protocol"].as_str() {
            Some("openai") => "chat/completions",
            Some("openai-responses") => "responses",
            Some("anthropic") => "messages",
            _ => {
                if let Some(diag) = &diag {
                    diag.record_error(
                        "provider_lookup",
                        "invalid_request",
                        Some("protocol_unsupported"),
                        None,
                        Vec::new(),
                    );
                }
                return Err(invalid());
            }
        };
        if suffix != expected
            || !provider.settings_config["models"]
                .as_array()
                .is_some_and(|ms| ms.iter().any(|m| m["model"].as_str() == Some(&model)))
        {
            if let Some(diag) = &diag {
                diag.record_error(
                    "model_validate",
                    "invalid_request",
                    Some("protocol_or_model_mismatch"),
                    None,
                    Vec::new(),
                );
            }
            return Err(invalid());
        }
        if let Some(diag) = &diag {
            diag.set_stage("dlp_inspect");
        }
        if let Some(blocked) = super::security::inspect_and_intercept_mut_with_headers(
            &AppType::Qoder,
            &mut payload,
            &parts.headers,
        )
        .inspect_err(|err| {
            if let Some(diag) = &diag {
                diag.record_proxy_error("dlp_inspect", err);
            }
        })? {
            return Ok(blocked);
        }
        state
            .intent_runtime
            .traces
            .observe_direct_history("qoder", &parts.headers, &payload);
    }
    let session = super::security::audit_session_id(&AppType::Qoder, &parts.headers, &payload);
    if is_model {
        let protocol = match suffix {
            "messages" => super::protocol_bridge::Protocol::Anthropic,
            "responses" => super::protocol_bridge::Protocol::Responses,
            _ => super::protocol_bridge::Protocol::Chat,
        };
        if let Some(metadata) = super::tool_observation::mount::native_metadata(
            &AppType::Qoder,
            protocol,
            &parts.headers,
            &payload,
        ) {
            parts.extensions.insert(metadata);
        }
    }
    let mut target = url::Url::parse(
        provider.settings_config["baseUrl"]
            .as_str()
            .ok_or_else(invalid)?,
    )
    .map_err(|_| invalid())?;
    target.set_path(&format!("{}/{suffix}", target.path().trim_end_matches('/')));
    let key = provider.settings_config["apiKey"]
        .as_str()
        .ok_or_else(invalid)?;
    // Native login cookies and Cosy credentials never leave for third-party models.
    let mut headers = HeaderMap::new();
    for name in [
        "content-type",
        "accept",
        "user-agent",
        "anthropic-version",
        "anthropic-beta",
    ] {
        if let Some(value) = parts.headers.get(name) {
            headers.insert(http::HeaderName::from_static(name), value.clone());
        }
    }
    if provider.settings_config["authType"] == "api-key" {
        headers.insert(
            "x-api-key",
            http::HeaderValue::from_str(key).map_err(|_| invalid())?,
        );
        if !headers.contains_key("anthropic-version") {
            headers.insert(
                "anthropic-version",
                http::HeaderValue::from_static("2023-06-01"),
            );
        }
    } else {
        headers.insert(
            header::AUTHORIZATION,
            http::HeaderValue::from_str(&format!("Bearer {key}")).map_err(|_| invalid())?,
        );
    }
    if provider.settings_config["protocol"] == "anthropic"
        && !headers.contains_key("anthropic-version")
    {
        headers.insert(
            "anthropic-version",
            http::HeaderValue::from_static("2023-06-01"),
        );
    }
    headers.insert(
        header::ACCEPT_ENCODING,
        http::HeaderValue::from_static("identity"),
    );
    parts.headers = headers;
    let bytes = if is_model {
        serde_json::to_vec(&payload).map_err(|_| invalid())?
    } else {
        bytes.to_vec()
    };
    let job = is_model.then(|| Job {
        scope: crate::services::usage_scope::UsageScope::request("qoder", &parts.headers, &payload),
        app_type: "qoder".into(),
        db: state.db.clone(),
        provider_id: id,
        request_model: model,
        session_id: session,
        usage: Default::default(),
        latency_ms: 0,
        status: 0,
        streaming: payload["stream"].as_bool().unwrap_or(false),
    });
    if is_model && super::native_protocol::needs_conversion(&provider, &parts.uri)? {
        return super::native_protocol::forward(
            &state,
            AppType::Qoder,
            &provider,
            parts,
            payload,
            job,
        )
        .await;
    }
    send(
        target.into(),
        parts,
        bytes,
        job,
        is_model.then_some(payload),
    )
    .await
}
pub async fn handle_official(
    State(state): State<OfficialState>,
    request: Request,
) -> Result<Response, ProxyError> {
    enabled(state.db.clone()).await?;
    let is_model = request.uri().path() == "/algo/api/v2/service/pro/sse/agent_chat_generation";
    let target = format!(
        "{}{}",
        state.upstream.trim_end_matches('/'),
        request
            .uri()
            .path_and_query()
            .map(|v| v.as_str())
            .unwrap_or("/")
    );
    let (mut parts, body) = request.into_parts();
    let bytes = super::read_request_body(body)
        .await
        .map_err(|_| invalid())?;
    if !is_model {
        return send(target, parts, bytes.to_vec(), None, None).await;
    }
    let wire = super::handlers::decode_codex_request_body(&mut parts.headers, bytes)?;
    let mut decoded =
        super::qoder_codec::call(json!({"operation":"decode","body":STANDARD.encode(&wire)}))
            .await?;
    let original = decoded
        .get_mut("body")
        .map(Value::take)
        .filter(Value::is_object)
        .ok_or_else(invalid)?;
    let mut payload = original.clone();
    if !payload["messages"].is_array() || !payload["chat_context"].is_object() {
        return Err(invalid());
    }
    let session = super::security::audit_session_id(&AppType::Qoder, &parts.headers, &payload);
    let model = payload
        .pointer("/model_config/key")
        .and_then(Value::as_str)
        .unwrap_or("qoder-official")
        .to_string();
    let policy_db = state.db.clone();
    let policy_model = model.clone();
    let gateway_grant = match tokio::task::spawn_blocking(move || {
        policy_db.authorize_gateway_agent("qoder", &policy_model, chrono::Utc::now().timestamp())
    })
    .await
    {
        Ok(Ok(grant)) => grant,
        Ok(Err(err)) => return Ok(super::gateway::policy_error_for("qoder", &model, err)),
        Err(_) => {
            return Ok(super::gateway::policy_error_for(
                "qoder",
                &model,
                super::gateway::GatewayError::Storage,
            ))
        }
    };
    let gateway_db = state.db.clone();
    if let Some(grant) = &gateway_grant {
        if payload
            .pointer("/model_config/key")
            .and_then(Value::as_str)
            .is_some()
        {
            parts.extensions.insert(grant.upstream_model.clone());
        }
    }
    if let Some(blocked) = super::security::inspect_and_intercept_mut_with_headers(
        &AppType::Qoder,
        &mut payload,
        &parts.headers,
    )? {
        return Ok(blocked);
    }
    state
        .traces
        .observe_direct_history("qoder", &parts.headers, &payload);
    let bytes = if original != payload {
        let headers = parts
            .headers
            .iter()
            .filter_map(|(k, v)| v.to_str().ok().map(|v| (k.as_str(), v)))
            .collect::<std::collections::HashMap<_, _>>();
        let encoded = super::qoder_codec::call(
            json!({"operation":"encode","body":payload,"headers":headers}),
        )
        .await?;
        parts.headers.insert(
            header::AUTHORIZATION,
            http::HeaderValue::from_str(encoded["authorization"].as_str().ok_or_else(invalid)?)
                .map_err(|_| invalid())?,
        );
        if let Some(date) = encoded["date"].as_str() {
            parts.headers.insert(
                "cosy-date",
                http::HeaderValue::from_str(date).map_err(|_| invalid())?,
            );
        }
        STANDARD
            .decode(encoded["body"].as_str().ok_or_else(invalid)?)
            .map_err(|_| invalid())?
    } else {
        wire.to_vec()
    };
    parts.headers.insert(
        header::ACCEPT_ENCODING,
        http::HeaderValue::from_static("identity"),
    );
    let job = Job {
        scope: crate::services::usage_scope::UsageScope::request("qoder", &parts.headers, &payload),
        app_type: "qoder".into(),
        db: state.db,
        provider_id: "qoder-official".into(),
        request_model: model,
        session_id: session,
        usage: Default::default(),
        latency_ms: 0,
        status: 0,
        streaming: true,
    };
    let response = send(target, parts, bytes, Some(job), Some(original)).await?;
    Ok(match gateway_grant {
        Some(grant) => super::gateway::meter_response(response, gateway_db, grant, true),
        None => response,
    })
}
pub async fn send(
    target: String,
    parts: http::request::Parts,
    bytes: Vec<u8>,
    job: Option<Job>,
    payload: Option<Value>,
) -> Result<Response, ProxyError> {
    send_with_dlp(target, parts, bytes, job, None, None, None, payload).await
}

#[allow(clippy::too_many_arguments)]
pub async fn send_with_dlp(
    target: String,
    mut parts: http::request::Parts,
    bytes: Vec<u8>,
    job: Option<Job>,
    dlp_request: Option<std::sync::Arc<super::security::http_restoration::DlpHttpRequest>>,
    protocol: Option<super::protocol_bridge::Protocol>,
    provider_id: Option<&str>,
    mut payload: Option<Value>,
) -> Result<Response, ProxyError> {
    let start = Instant::now();
    let gateway_model = parts
        .extensions
        .get::<super::gateway::GatewayUpstreamModel>()
        .cloned();
    let provider_trace = parts
        .extensions
        .remove::<super::native_protocol::ProviderTrace>();
    let observation = parts
        .extensions
        .remove::<super::tool_observation::channel::ResponseMetadata>();
    strip_hop_headers(&mut parts.headers);
    parts.headers.remove(header::CONTENT_LENGTH);
    let uri: http::Uri = target.parse().map_err(|_| invalid())?;
    let host = uri.authority().ok_or_else(invalid)?.as_str();
    parts.headers.insert(
        header::HOST,
        http::HeaderValue::from_str(host).map_err(|_| invalid())?,
    );
    let mut dlp_attempt = None;
    let mut _input_owner = None;
    let bytes = if let (Some(request), Some(protocol), Some(provider_id), Some(body)) = (
        dlp_request.as_ref(),
        protocol,
        provider_id,
        payload.as_mut(),
    ) {
        let auth_principal = super::forwarder::dlp_auth_principal(&parts.headers);
        let endpoint_path = uri
            .path_and_query()
            .map(|p| p.as_str())
            .unwrap_or(uri.path());
        let operation = super::providers::CodexAdapter::resolve_dlp_operation_descriptor(
            &target,
            endpoint_path,
            protocol.format(),
            &target,
            false,
        );
        let (mut attempt, owner) = request.prepare_owned_attempt_with_history_for_proxy(
            operation.as_ref(),
            provider_id,
            protocol.format(),
            &target,
            auth_principal.as_deref(),
            body,
            |b, _ctx| Ok((b, None)),
        )?;
        _input_owner = Some(owner);
        let error_credentials = request.capture_error_credentials(&parts.headers);
        request
            .prepare_native_error_safety(
                &mut attempt,
                &Value::Null,
                &[],
                error_credentials.as_ref(),
            )
            .map_err(ProxyError::DlpForward)?;
        attempt
            .validate_final_send_binding(
                provider_id,
                protocol.format(),
                &target,
                auth_principal.as_deref(),
            )
            .map_err(ProxyError::DlpForward)?;
        attempt
            .validate_final_send_history(body)
            .map_err(ProxyError::DlpForward)?;
        attempt.record_permitted_attempt(provider_id, None);
        let encoded = match attempt
            .encode_outbound_body(body)
            .map_err(ProxyError::DlpForward)?
        {
            Some(encoded) => encoded.to_vec(),
            None => serde_json::to_vec(body).map_err(|_| invalid())?,
        };
        dlp_attempt = Some(attempt);
        encoded
    } else {
        bytes
    };
    let diag = super::request_diagnostics::from_extensions(&parts.extensions);
    let proxy = super::http_client::get_current_proxy_url();
    let responses = parts.method == http::Method::POST && uri.path().ends_with("/responses");
    let mut bytes = bytes::Bytes::from(bytes);
    let mut recovery = super::responses_replay::Recovery::default();
    let response = loop {
        if let Some(diag) = &diag {
            diag.record_attempt();
            diag.set_stage("upstream_send");
        }
        let response = super::hyper_client::send_request(
            uri.clone(),
            "Qoder model endpoint",
            parts.method.clone(),
            parts.headers.clone(),
            parts.extensions.clone(),
            bytes.clone(),
            Duration::from_secs(600),
            proxy.as_deref(),
        )
        .await
        .map_err(|ref err| {
            if let Some(diag) = &diag {
                let (_, detail) = super::request_diagnostics::classify_proxy_error_detail(err);
                diag.record_error(
                    "upstream_send",
                    "forward_failed",
                    Some(detail),
                    None,
                    Vec::new(),
                );
            }
            ProxyError::ForwardFailed("Qoder upstream connection failed".into())
        })?;
        if !responses || dlp_attempt.is_some() {
            break response;
        }
        let (response, id) = recovery.inspect(response).await;
        if let Some(next) = id.and_then(|id| super::responses_replay::remove_wire(&bytes, &id)) {
            if let Some(diag) = &diag {
                diag.record_retry(
                    "responses_replay_recovery",
                    Some(response.status().as_u16()),
                    &[],
                );
            }
            bytes = next.into();
            continue;
        }
        break response;
    };
    if response.status().is_client_error() || response.status().is_server_error() {
        let error = if let Some(request) = dlp_request.as_ref() {
            let credentials = request.capture_error_credentials(&parts.headers);
            request
                .read_upstream_error(
                    response,
                    &serde_json::Value::Null,
                    &[],
                    credentials.as_ref(),
                    Duration::from_secs(5),
                )
                .await
        } else {
            super::security::upstream_error::relay_http_error(
                response,
                payload.as_ref().unwrap_or(&serde_json::Value::Null),
                &serde_json::Value::Null,
                &parts.headers,
                &[],
            )
            .await
        };
        if let Some(diag) = &diag {
            diag.record_error(
                "upstream_rejected",
                "upstream_error",
                Some(error.reason()),
                Some(error.status().as_u16()),
                error.hints(),
            );
        }
        if let Some(trace) = &provider_trace {
            trace
                .0
                .finish(error.status().as_u16(), super::intent::trace::State::Failed);
        }
        if let Some(mut item) = job {
            item.status = error.status().as_u16();
            item.latency_ms = start.elapsed().as_millis().min(u64::MAX as u128) as u64;
            super::qoder_usage::emit(item);
        }
        return Ok(error.to_response());
    }
    let response = if let Some(attempt) = dlp_attempt.as_mut() {
        attempt
            .guard_upstream_response(response)
            .await
            .map_err(|err| {
                if let Some(diag) = &diag {
                    diag.record_error(
                        "dlp_guard",
                        err.code(),
                        Some(err.failure_class()),
                        None,
                        Vec::new(),
                    );
                }
                ProxyError::DlpForward(err)
            })?
    } else {
        response
    };
    if !response.status().is_success() {
        if let Some(diag) = &diag {
            let status = response.status().as_u16();
            diag.record_error(
                "upstream_rejected",
                "upstream_error",
                None,
                Some(status),
                Vec::new(),
            );
        }
    }
    let result = relay_response(
        response,
        job,
        start,
        gateway_model,
        provider_trace,
        observation,
    )
    .await?;
    Ok(match dlp_attempt {
        Some(attempt)
            if attempt.is_native_chat()
                || attempt.is_native_anthropic()
                || attempt.is_native_gemini() =>
        {
            attempt.restore_native_chat_http_response(result).await
        }
        Some(attempt) => {
            attempt
                .restore_client_http_response(
                    result,
                    super::security::response_restoration::ArgumentNormalizationMode::Exact,
                    None,
                )
                .await
        }
        None => result,
    })
}

pub(super) async fn relay_response(
    response: super::hyper_client::ProxyResponse,
    mut job: Option<Job>,
    start: Instant,
    gateway_model: Option<super::gateway::GatewayUpstreamModel>,
    provider_trace: Option<super::native_protocol::ProviderTrace>,
    observation: Option<super::tool_observation::channel::ResponseMetadata>,
) -> Result<Response, ProxyError> {
    use super::intent::trace::{Kind, State};
    let status = response.status();
    if status.is_success() {
        if let (Some(trace), Some(item)) = (&gateway_model, &job) {
            trace.record(Some(&item.request_model));
        }
    }
    let mut headers = response.headers().clone();
    strip_hop_headers(&mut headers);
    // Never follow redirects with native credentials or third-party API keys.
    if status.is_redirection() {
        return Err(ProxyError::ForwardFailed(
            "Qoder upstream returned a redirect; configure its final API URL".into(),
        ));
    }
    if let Some(trace) = &provider_trace {
        if status.is_success() {
            trace
                .0
                .step(Kind::Connected, Some(0), Some(status.as_u16()));
        } else {
            trace.0.finish(status.as_u16(), State::Failed);
        }
    }
    let observation = observation
        .filter(|_| status.is_success() && (response.is_sse() || response.is_json()))
        .map(|mut metadata| {
            metadata.transport = if response.is_sse() {
                super::tool_observation::channel::Transport::Sse
            } else {
                super::tool_observation::channel::Transport::Json
            };
            metadata
        });
    let mut upstream = response.bytes_stream();
    use futures::StreamExt;
    let (tx, rx) = tokio::sync::mpsc::channel(16);
    tokio::spawn(async move {
        let mut collector = Collector::default();
        let mut tap = observation.and_then(super::tool_observation::mount::start_stream);
        while let Some(chunk) = upstream.next().await {
            match chunk {
                Ok(bytes) => {
                    if let Some(tap) = tap.as_mut() {
                        tap.push(&bytes);
                    }
                    if job.is_some() {
                        collector.push(&bytes);
                    }
                    if tx.send(Ok::<_, std::io::Error>(bytes)).await.is_err() {
                        if let Some(trace) = &provider_trace {
                            trace.0.finish(499, State::Cancelled);
                        }
                        break;
                    }
                }
                Err(_) => {
                    if let Some(tap) = tap.as_ref() {
                        tap.fail();
                    }
                    if let Some(trace) = &provider_trace {
                        trace.0.finish(status.as_u16(), State::Failed);
                    }
                    let _ = tx
                        .send(Err(std::io::Error::other("Qoder upstream stream failed")))
                        .await;
                    break;
                }
            }
        }
        if let Some(trace) = provider_trace {
            trace.0.finish(status.as_u16(), State::Completed);
        }
        if let Some(mut item) = job.take() {
            collector.finish();
            item.usage = collector.usage;
            item.status = status.as_u16();
            item.latency_ms = start.elapsed().as_millis().min(u64::MAX as u128) as u64;
            super::qoder_usage::emit(item);
        }
    });
    let stream = futures::stream::unfold(rx, |mut rx| async move {
        rx.recv().await.map(|item| (item, rx))
    });
    let mut result = Response::new(Body::from_stream(stream));
    *result.status_mut() = status;
    *result.headers_mut() = headers;
    Ok(result)
}
fn strip_hop_headers(headers: &mut HeaderMap) {
    let names = headers
        .get_all(header::CONNECTION)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|s| s.split(',').map(|v| v.trim().to_string()))
        .collect::<Vec<_>>();
    for name in names {
        headers.remove(name);
    }
    for name in [
        "connection",
        "keep-alive",
        "proxy-authenticate",
        "proxy-authorization",
        "te",
        "trailer",
        "transfer-encoding",
        "upgrade",
    ] {
        headers.remove(name);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{routing::post, Router};
    use serde_json::json;
    use std::sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    };
    #[tokio::test]
    async fn qoder_relay_keeps_http_error_and_withholds_tool_input_echo(
    ) -> Result<(), Box<dyn std::error::Error>> {
        crate::proxy::security::runtime::ensure_security_runtime_for_test();
        let private = "fixture-private-qoder-tool-path";
        let safe = b"{\"error\":\"Capacity exceeded\"}\n";
        let app = Router::new().route(
            "/:mode",
            post(
                move |axum::extract::Path(mode): axum::extract::Path<String>| async move {
                    let body = if mode == "echo" {
                        json!({"error": private}).to_string().into_bytes()
                    } else {
                        safe.to_vec()
                    };
                    (
                        http::StatusCode::TOO_MANY_REQUESTS,
                        [
                            (header::CONTENT_TYPE, "application/json"),
                            (header::RETRY_AFTER, "17"),
                        ],
                        body,
                    )
                },
            ),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
        let address = listener.local_addr()?;
        let task = tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });
        let payload = json!({"messages":[{"role":"assistant","tool_calls":[{"function":{"arguments":{"path":private}}}]}]});
        for mode in ["safe", "echo"] {
            let parts = http::Request::builder()
                .method("POST")
                .body(())?
                .into_parts()
                .0;
            let response = send_with_dlp(
                format!("http://{address}/{mode}"),
                parts,
                b"opaque native wire".to_vec(),
                None,
                None,
                None,
                None,
                Some(payload.clone()),
            )
            .await?;
            assert_eq!(response.status(), http::StatusCode::TOO_MANY_REQUESTS);
            assert_eq!(response.headers()[header::RETRY_AFTER], "17");
            let body = axum::body::to_bytes(response.into_body(), 1024).await?;
            if mode == "echo" {
                let error: Value = serde_json::from_slice(&body)?;
                assert_eq!(error["error"]["code"], "upstream_error_body_unavailable");
            } else {
                assert_eq!(&body[..], safe);
            }
        }
        task.abort();
        Ok(())
    }

    #[tokio::test]
    async fn qoder_custom_models_use_saved_keys_and_keep_protocol_fields() {
        crate::proxy::security::runtime::ensure_security_runtime_for_test();
        let _ = rustls::crypto::ring::default_provider().install_default();
        let calls = Arc::new(AtomicUsize::new(0));
        let count = calls.clone();
        let app=Router::new().route("/v1/chat/completions",post(move|req:axum::extract::Request|{let count=count.clone();async move{
   assert_eq!(req.headers()["authorization"],"Bearer synthetic-api-key");assert!(!req.headers().contains_key("cookie"));assert!(!req.headers().contains_key("cosy-key"));
   let body:Value=serde_json::from_slice(&axum::body::to_bytes(req.into_body(),1024*1024).await.expect("body")).expect("json");
   assert_eq!(body["model"],"model-b");assert_eq!(body["messages"][0]["content"],"[REDACTED_PRIVATE_KEY]");assert_eq!(body["future"],json!({"keep":true}));count.fetch_add(1,Ordering::SeqCst);
   axum::Json(json!({"model":"model-b","usage":{"prompt_tokens":12,"completion_tokens":7},"choices":[]}))
  }}));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("port");
        let addr = listener.local_addr().expect("addr");
        let task = tokio::spawn(async move {
            axum::serve(listener, app).await.expect("serve");
        });
        let db = Arc::new(crate::database::Database::memory().expect("db"));
        db.set_setting(crate::services::qoder_proxy::ENABLED_KEY, "true")
            .expect("enable");
        let p = crate::provider::Provider::with_id(
            "api".into(),
            "API".into(),
            json!({"baseUrl":format!("http://{addr}/v1"),"apiKey":"synthetic-api-key","protocol":"openai","model":"model-a","models":[{"model":"model-a"},{"model":"model-b"}]}),
            None,
        );
        db.save_provider("qoder", &p).expect("save");
        let server = super::super::server::ProxyServer::new(
            crate::proxy::ProxyConfig {
                listen_port: 0,
                ..Default::default()
            },
            db.clone(),
            None,
        );
        let info = server.start().await.expect("gateway");
        let url = format!(
            "http://127.0.0.1:{}/qoder/providers/api/v1/chat/completions",
            info.port
        );
        let client = reqwest::Client::new();
        let payload = json!({"model":"model-b","messages":[{"role":"user","content":"-----BEGIN RSA PRIVATE KEY----- SYNTHETIC_ONLY"}],"future":{"keep":true}});
        let response = client
            .post(&url)
            .header("authorization", "Bearer varyai-local")
            .header("cookie", "synthetic-official-cookie")
            .header("cosy-key", "synthetic-official-key")
            .header("x-session-id", "native-session")
            .json(&payload)
            .send()
            .await
            .expect("send");
        assert_eq!(response.status(), 200);
        let _ = response.bytes().await.expect("response");
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        tokio::time::timeout(Duration::from_secs(3), async {
            loop {
                let summary = db
                    .get_usage_summary(None, None, Some("qoder"), None, None)
                    .expect("usage summary");
                if summary.total_requests == 1 {
                    assert_eq!(summary.total_input_tokens, 12);
                    assert_eq!(summary.total_output_tokens, 7);
                    break;
                }
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        })
        .await
        .expect("queued usage persisted");
        let changed = client
            .post(&url)
            .header("authorization", "Bearer user-edited-key")
            .json(&payload)
            .send()
            .await
            .expect("changed native key");
        assert!(!changed.status().is_success());
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        db.set_setting(crate::services::qoder_proxy::ENABLED_KEY, "false")
            .expect("off");
        let response = client.post(url).json(&payload).send().await.expect("send");
        assert!(!response.status().is_success());
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        server.stop().await.expect("stop");
        task.abort();
    }
}

#[cfg(test)]
mod session_tests {
    #[test]
    fn qoder_audits_use_native_session_ids_with_a_client_prefix() {
        use crate::{app_config::AppType, proxy::security::audit_session_id};
        let mut headers = http::HeaderMap::new();
        let body = serde_json::json!({"session_id":"native-body-session"});
        assert_eq!(
            audit_session_id(&AppType::Qoder, &headers, &body).as_deref(),
            Some("qoder_native-body-session")
        );
        headers.insert(
            "x-session-id",
            "native-header-session".parse().expect("header"),
        );
        assert_eq!(
            audit_session_id(&AppType::Qoder, &headers, &body).as_deref(),
            Some("qoder_native-header-session")
        );
        headers.insert("x-session-id", "invalid session".parse().expect("header"));
        assert!(audit_session_id(&AppType::Qoder, &headers, &body).is_none());
    }
}

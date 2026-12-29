use super::*;
use crate::proxy::{handler_context::RequestIngress, server::ProxyState};
use axum::{
    body::Body,
    extract::{Request, State},
    http::{StatusCode, Uri},
    response::{IntoResponse, Response},
    Json,
};
use futures::StreamExt;
use serde_json::{json, Value};
use std::sync::Arc;

pub fn error_code(err: &GatewayError) -> &'static str {
    match err {
        GatewayError::Unauthorized => "invalid_gateway_key",
        GatewayError::Forbidden => "model_not_allowed",
        GatewayError::UnsupportedOperation => "gateway_operation_not_supported",
        GatewayError::Exhausted(_) => "gateway_budget_exhausted",
        GatewayError::Catalog => "routing_catalog_stale",
        GatewayError::Storage => "gateway_policy_unavailable",
    }
}

pub fn log_rejection(agent: &str, model: &str, err: &GatewayError) {
    let selection = if model.starts_with("vary-provider/") {
        "provider_model"
    } else if model.starts_with("vary-auto/") || model.starts_with("auto/") {
        "routing_group"
    } else if model.is_empty() {
        "missing"
    } else {
        "other"
    };
    log::warn!(
        "[Gateway] Request rejected: agent={} code={} selection={}",
        agent,
        error_code(err),
        selection
    );
}

pub fn policy_error_for(agent: &str, model: &str, err: GatewayError) -> Response {
    log_rejection(agent, model, &err);
    error(err)
}

pub fn error(err: GatewayError) -> Response {
    let code = error_code(&err);
    let (status, reset) = match err {
        GatewayError::Unauthorized => (StatusCode::UNAUTHORIZED, None),
        GatewayError::Forbidden => (StatusCode::FORBIDDEN, None),
        GatewayError::UnsupportedOperation => (StatusCode::FORBIDDEN, None),
        GatewayError::Exhausted(reset) => (StatusCode::PAYMENT_REQUIRED, reset),
        GatewayError::Catalog => return crate::proxy::intent::catalog_stale(),
        GatewayError::Storage => (StatusCode::SERVICE_UNAVAILABLE, None),
    };
    let message = crate::proxy::error_i18n::gateway_message(code);
    let mut body = json!({"error":{"code":code,"message":message,"resets_at":reset}});
    let exhausted = matches!(err, GatewayError::Exhausted(_));
    if exhausted {
        crate::pixel_cat::exhausted();
        body["error"]["type"] = json!("insufficient_quota");
    }
    let mut response = (status, Json(body)).into_response();
    if exhausted {
        response
            .headers_mut()
            .insert("x-should-retry", http::HeaderValue::from_static("false"));
    }
    response
}

pub async fn handle(State(state): State<ProxyState>, request: Request) -> Response {
    let diag = crate::proxy::request_diagnostics::from_request(&request);
    if let Some(diag) = &diag {
        diag.set_agent("gateway");
        diag.set_stage("route_parse");
    }
    let path = request
        .uri()
        .path()
        .strip_prefix("/gateway")
        .unwrap_or("")
        .to_owned();
    let gemini = path.starts_with("/v1beta/models/")
        && (path.ends_with(":generateContent") || path.ends_with(":streamGenerateContent"));
    let listing = request.method() == http::Method::GET
        && matches!(path.as_str(), "/v1/models" | "/v1beta/models");
    if !listing
        && !gemini
        && !matches!(
            path.as_str(),
            "/v1/messages" | "/v1/responses" | "/v1/responses/compact" | "/v1/chat/completions"
        )
    {
        if let Some(diag) = &diag {
            diag.record_error(
                "route_parse",
                "gateway_endpoint_not_found",
                None,
                None,
                Vec::new(),
            );
        }
        return StatusCode::NOT_FOUND.into_response();
    }
    if !listing && request.method() != http::Method::POST {
        if let Some(diag) = &diag {
            diag.record_error("route_parse", "method_not_allowed", None, None, Vec::new());
        }
        return StatusCode::METHOD_NOT_ALLOWED.into_response();
    }
    if let Some(diag) = &diag {
        diag.set_stage("gateway_auth");
    }
    let (mut parts, body) = request.into_parts();
    let secret = parts
        .headers
        .get("authorization")
        .and_then(|h| h.to_str().ok())
        .and_then(|s| s.strip_prefix("Bearer "))
        .or_else(|| parts.headers.get("x-api-key").and_then(|h| h.to_str().ok()))
        .or_else(|| {
            parts
                .headers
                .get("x-goog-api-key")
                .and_then(|h| h.to_str().ok())
        })
        .unwrap_or("")
        .to_owned();
    if listing {
        let db = state.db.clone();
        let policy =
            match tokio::task::spawn_blocking(move || db.gateway_catalog_policy(&secret)).await {
                Ok(Ok(policy)) => policy,
                Ok(Err(err)) => {
                    if let Some(diag) = &diag {
                        diag.record_error("gateway_auth", error_code(&err), None, None, Vec::new());
                    }
                    return policy_error_for("external", "<models>", err);
                }
                Err(_) => {
                    if let Some(diag) = &diag {
                        diag.record_error(
                            "gateway_auth",
                            error_code(&GatewayError::Storage),
                            None,
                            None,
                            Vec::new(),
                        );
                    }
                    return policy_error_for("external", "<models>", GatewayError::Storage);
                }
            };
        if !state.intent_runtime.ensure_global_current(&state.db).await {
            if let Some(diag) = &diag {
                diag.record_error(
                    "catalog_check",
                    "routing_catalog_stale",
                    None,
                    None,
                    Vec::new(),
                );
            }
            return crate::proxy::intent::catalog_stale();
        }
        let menu = match state.intent_runtime.global_snapshot() {
            Ok(menu) => menu,
            Err(_) => {
                if let Some(diag) = &diag {
                    diag.record_error(
                        "catalog_check",
                        error_code(&GatewayError::Catalog),
                        None,
                        None,
                        Vec::new(),
                    );
                }
                return policy_error_for("external", "<models>", GatewayError::Catalog);
            }
        };
        let data = menu
            .as_ref()
            .map(|menu| {
                menu.listed_aliases()
                    .filter_map(|id| {
                        menu.groups
                            .get(id)
                            .filter(|session| {
                                super::GroupMemberPolicy::permits_published_group(
                                    &policy, id, session, menu,
                                )
                            })
                            .map(|session| {
                                let mut entry = session.model_entry(id);
                                entry["display_name"] =
                                    json!(super::display_name(menu, id, session));
                                entry
                            })
                    })
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        if path == "/v1beta/models" {
            return Json(json!({
                "models": data
                    .into_iter()
                    .map(|model| {
                        json!({
                            "name": format!("models/{}", model["id"].as_str().unwrap_or_default()),
                            "displayName": model["display_name"],
                            "supportedGenerationMethods": ["generateContent", "streamGenerateContent"]
                        })
                    })
                    .collect::<Vec<_>>()
            }))
            .into_response();
        }
        return Json(json!({"object":"list","data":data})).into_response();
    }
    if let Some(diag) = &diag {
        diag.set_stage("body_read");
    }
    let bytes = match crate::proxy::read_request_body(body).await {
        Ok(b) => b,
        Err(_) => {
            if let Some(diag) = &diag {
                diag.record_error("body_read", "body_read_failed", None, None, Vec::new());
            }
            return StatusCode::BAD_REQUEST.into_response();
        }
    };
    let bytes = match crate::proxy::handlers::decode_codex_request_body(&mut parts.headers, bytes) {
        Ok(b) => b,
        Err(_) => {
            if let Some(diag) = &diag {
                diag.record_error(
                    "body_read",
                    "routing_invalid_encoding",
                    None,
                    None,
                    Vec::new(),
                );
            }
            return StatusCode::BAD_REQUEST.into_response();
        }
    };
    let model = super::bindings::path_model(&path).or_else(|| {
        crate::proxy::pi::json::parse(&bytes)
            .ok()
            .and_then(|v| v.get("model").and_then(Value::as_str).map(str::to_owned))
    });
    let requested_model = model.clone().unwrap_or_default();
    if let Some(diag) = &diag {
        diag.set_route_target(None, Some(&requested_model), None);
        diag.set_stage("gateway_auth");
    }
    let catalog = match super::bindings::agent_policy_catalog(&state).await {
        Ok(catalog) => catalog,
        Err(err) => {
            if let Some(diag) = &diag {
                diag.record_error("catalog_check", error_code(&err), None, None, Vec::new());
            }
            return policy_error_for("external", &requested_model, err);
        }
    };
    let db = state.db.clone();
    let policy_model = requested_model.clone();
    let policy_catalog = catalog.clone();
    let grant = match tokio::task::spawn_blocking(move || {
        let route = policy_catalog
            .as_ref()
            .and_then(|menu| menu.groups.get(&policy_model))
            .filter(|session| super::gateway_exposed(&policy_model, session))
            .map(Arc::as_ref);
        db.authorize_gateway_key_model(
            &secret,
            &policy_model,
            route,
            policy_catalog.as_ref(),
            Utc::now().timestamp(),
        )
    })
    .await
    {
        Ok(Ok(grant)) => grant,
        Ok(Err(err)) => {
            if let Some(diag) = &diag {
                diag.record_error("gateway_auth", error_code(&err), None, None, Vec::new());
            }
            return policy_error_for("external", &requested_model, err);
        }
        Err(_) => {
            if let Some(diag) = &diag {
                diag.record_error(
                    "gateway_auth",
                    error_code(&GatewayError::Storage),
                    None,
                    None,
                    Vec::new(),
                );
            }
            return policy_error_for("external", &requested_model, GatewayError::Storage);
        }
    };
    for name in [
        "authorization",
        "x-api-key",
        "x-goog-api-key",
        "proxy-authorization",
        "cookie",
        "chatgpt-account-id",
    ] {
        parts.headers.remove(name);
    }
    parts.extensions.insert(grant.upstream_model.clone());
    if let Some(group_members) = &grant.group_members {
        parts.extensions.insert(group_members.clone());
    }
    let endpoint = parts
        .uri
        .path_and_query()
        .map(|p| p.as_str())
        .unwrap_or(parts.uri.path())
        .strip_prefix("/gateway")
        .unwrap_or(&path);
    parts.uri = match endpoint.parse::<Uri>() {
        Ok(uri) => uri,
        Err(_) => {
            if let Some(diag) = &diag {
                diag.record_error("route_parse", "gateway_invalid_uri", None, None, Vec::new());
            }
            return StatusCode::BAD_REQUEST.into_response();
        }
    };
    let request = Request::from_parts(parts, Body::from(bytes));
    let global = match state.intent_runtime.global_snapshot() {
        Ok(menu) => menu.is_some_and(|menu| menu.groups.contains_key(&requested_model)),
        Err(_) => {
            if let Some(diag) = &diag {
                diag.record_error(
                    "catalog_check",
                    error_code(&GatewayError::Catalog),
                    None,
                    None,
                    Vec::new(),
                );
            }
            return error(GatewayError::Catalog);
        }
    };
    let reserved = match state.intent_runtime.global_alias_reserved(&requested_model) {
        Ok(reserved) => reserved,
        Err(_) => {
            if let Some(diag) = &diag {
                diag.record_error(
                    "catalog_check",
                    error_code(&GatewayError::Catalog),
                    None,
                    None,
                    Vec::new(),
                );
            }
            return error(GatewayError::Catalog);
        }
    };
    if let Some(diag) = &diag {
        diag.set_stage("gateway_forward");
    }
    if global || reserved {
        let response = crate::proxy::intent::handle_global(
            state.clone(),
            request,
            grant.id.clone(),
            &requested_model,
            RequestIngress::Gateway,
        )
        .await;
        return if response.status().is_success() {
            meter(response, state.db, grant, path != "/v1/messages")
        } else {
            response
        };
    }
    let response = if gemini {
        crate::proxy::handlers::handle_gemini_with_ingress(
            state.clone(),
            request.uri().clone(),
            request,
            RequestIngress::Gateway,
        )
        .await
    } else {
        match path.as_str() {
            "/v1/messages" => {
                crate::proxy::handlers::handle_messages_with_ingress(
                    state.clone(),
                    request,
                    RequestIngress::Gateway,
                )
                .await
            }
            "/v1/chat/completions" => {
                crate::proxy::handlers::handle_chat_completions_with_ingress(
                    state.clone(),
                    request,
                    RequestIngress::Gateway,
                )
                .await
            }
            "/v1/responses/compact" => return StatusCode::NOT_FOUND.into_response(),
            _ => {
                crate::proxy::handlers::handle_responses_with_ingress(
                    state.clone(),
                    request,
                    RequestIngress::Gateway,
                )
                .await
            }
        }
    }
    .unwrap_or_else(IntoResponse::into_response);
    meter(response, state.db, grant, path != "/v1/messages")
}

struct Meter {
    db: Arc<Database>,
    grant: Grant,
    inclusive: bool,
    sse: bool,
    buffer: Vec<u8>,
    events: Vec<Value>,
    overflow: bool,
}
impl Meter {
    fn observe(&mut self, bytes: &[u8]) {
        if self.overflow {
            return;
        }
        if self.buffer.len() + bytes.len() > 1024 * 1024 {
            self.buffer.clear();
            self.overflow = true;
            return;
        }
        self.buffer.extend_from_slice(bytes);
        if self.sse {
            while let Some(end) = self.buffer.iter().position(|b| *b == b'\n') {
                let line: Vec<_> = self.buffer.drain(..=end).collect();
                if let Some(data) = line.strip_prefix(b"data:") {
                    if let Ok(mut value) = serde_json::from_slice::<Value>(data) {
                        if let Some(body) = value.get("body").and_then(Value::as_str) {
                            if let Ok(decoded) = serde_json::from_str(body) {
                                value = decoded;
                            }
                        }
                        // Keep only usage-bearing envelopes; never retain generated text.
                        if let Some(obj) = value.as_object_mut() {
                            obj.retain(|k, _| {
                                matches!(
                                    k.as_str(),
                                    "usage" | "usageMetadata" | "type" | "message" | "response"
                                )
                            });
                        }
                        for key in ["message", "response"] {
                            if let Some(obj) = value.get_mut(key).and_then(Value::as_object_mut) {
                                obj.retain(|k, _| k == "usage");
                            }
                        }
                        if value.get("usage").is_some()
                            || value.pointer("/message/usage").is_some()
                            || value.pointer("/response/usage").is_some()
                            || value.get("usageMetadata").is_some()
                        {
                            let kind = value.get("type").cloned();
                            self.events.retain(|e| e.get("type").cloned() != kind);
                            if self.events.len() < 8 {
                                self.events.push(value);
                            }
                        }
                    }
                }
            }
        }
    }
}
impl Drop for Meter {
    fn drop(&mut self) {
        let usage = if self.sse {
            if self.inclusive {
                TokenUsage::from_codex_stream_events_auto(&self.events)
                    .or_else(|| TokenUsage::from_openai_stream_events(&self.events))
                    .or_else(|| TokenUsage::from_gemini_stream_chunks(&self.events))
            } else {
                TokenUsage::from_claude_stream_events(&self.events)
            }
        } else {
            serde_json::from_slice::<Value>(&self.buffer)
                .ok()
                .and_then(|v| {
                    if self.inclusive {
                        TokenUsage::from_codex_response_auto(&v)
                            .or_else(|| TokenUsage::from_openai_response(&v))
                            .or_else(|| TokenUsage::from_gemini_response(&v))
                    } else {
                        TokenUsage::from_claude_response(&v)
                    }
                })
        };
        {
            let tokens = usage.map(|usage| total_tokens(&usage, self.inclusive));
            let (tx, mut rx) = tokio::sync::mpsc::channel(1);
            let db = self.db.clone();
            let grant = self.grant.clone();
            // Persistence runs off the forwarding task and cannot alter its result.
            tokio::spawn(async move {
                if let Some(tokens) = rx.recv().await {
                    let _ = tokio::task::spawn_blocking(move || {
                        if db.record_gateway_observation(&grant, tokens).is_err() {
                            log::warn!("Gateway usage persistence failed");
                        }
                    })
                    .await;
                }
            });
            let _ = tx.try_send(tokens);
        }
    }
}
pub fn meter(response: Response, db: Arc<Database>, grant: Grant, inclusive: bool) -> Response {
    let (parts, body) = response.into_parts();
    let sse = parts
        .headers
        .get("content-type")
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.contains("text/event-stream"));
    let mut meter = Meter {
        db,
        grant,
        inclusive,
        sse,
        buffer: Vec::new(),
        events: Vec::new(),
        overflow: false,
    };
    let stream = async_stream::stream! {
        let mut body = body.into_data_stream();
        while let Some(chunk) = body.next().await {
            if let Ok(bytes) = &chunk { meter.observe(bytes); }
            yield chunk;
        }
        drop(meter);
    };
    Response::from_parts(parts, Body::from_stream(stream))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn fragmented_sse_passes_through_and_charges_usage(
    ) -> Result<(), Box<dyn std::error::Error>> {
        let db = Arc::new(Database::memory()?);
        let created = db.create_gateway_key(KeyPolicy {
            name: "Synthetic".into(),
            models: vec!["allowed".into()],
            all_models: false,
            token_limit: None,
            period: Period::Never,
        })?;
        let grant = db.authorize_gateway_key(&created.secret, "allowed", Utc::now().timestamp())?;
        let text = concat!(
            "data: {\"type\":\"message_start\",\"message\":{\"content\":[{\"text\":\"synthetic\"}],\"usage\":{\"input_tokens\":20,\"cache_read_input_tokens\":4}}}\r\n\r\n",
            "data: {\"type\":\"message_delta\",\"usage\":{\"output_tokens\":5}}\n\n"
        );
        let chunks: Vec<Result<bytes::Bytes, std::io::Error>> = text
            .as_bytes()
            .chunks(7)
            .map(|b| Ok(bytes::Bytes::copy_from_slice(b)))
            .collect();
        let response = Response::builder()
            .header("content-type", "text/event-stream")
            .body(Body::from_stream(futures::stream::iter(chunks)))?;
        let response = meter(response, db.clone(), grant, false);
        let bytes = axum::body::to_bytes(response.into_body(), 1024 * 1024).await?;
        assert_eq!(bytes.as_ref(), text.as_bytes());
        tokio::time::timeout(std::time::Duration::from_secs(5), async {
            loop {
                if db
                    .list_gateway_keys()
                    .is_ok_and(|keys| keys[0].used_tokens == 29)
                {
                    break;
                }
                tokio::time::sleep(std::time::Duration::from_millis(10)).await;
            }
        })
        .await?;
        Ok(())
    }
}

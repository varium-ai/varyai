//! ImageGen is a side operation: the image model names the payload model, not
//! a picker alias. Resolve the conversation's transport without switching the
//! current provider, running a classifier or replaying a billable request.
use super::{
    identity, legacy_codex, native, native_gateway, PublishedMenu, Runtime, Session,
    SideSessionRoute, Target,
};
use crate::{
    app_config::AppType,
    provider::Provider,
    proxy::{
        forwarder::{rewrite_codex_standalone_full_url, CodexStandaloneEndpoint},
        handler_config::CODEX_PARSER_CONFIG,
        handler_context::RequestContext,
        http_client,
        hyper_client::ProxyResponse,
        pi::json,
        protocol_bridge::{self, Protocol},
        request_diagnostics::{self, RequestDiagnosticHandle},
        response_processor::process_response,
        security::http_restoration::{admit_http_request, DlpForwardError, RestorationAdmission},
        server::ProxyState,
        ProxyError,
    },
};
use axum::{extract::Request, response::Response};
use http::{header, HeaderMap, HeaderValue, StatusCode};
use std::{sync::Arc, time::Duration};

fn image_session(
    runtime: &Runtime,
    menu: Option<&PublishedMenu>,
    consumer: &str,
    name: Option<&str>,
    native: bool,
) -> Result<Option<Arc<Session>>, &'static str> {
    // A named thread must never inherit another thread's most recent supplier.
    let alias = match runtime.session_route(consumer, name, false) {
        SideSessionRoute::Managed(alias) => Some(alias),
        SideSessionRoute::Native if native => return Ok(None),
        SideSessionRoute::Native => None,
        SideSessionRoute::Unknown => match runtime.native.configured_codex_model() {
            Some(alias) => Some(alias),
            None if native => return Ok(None),
            None => menu.and_then(|m| m.default_model.clone()),
        },
    };
    alias
        .and_then(|id| menu?.resolve_group(&id))
        .map(Some)
        .ok_or("routing_model_unavailable")
}

pub(super) fn image_target<'a>(
    runtime: &Runtime,
    session: &'a Session,
    consumer: &str,
    name: Option<&str>,
) -> Result<&'a Target, &'static str> {
    let pinned = name
        .map(|id| runtime.conversations.bound_target(consumer, session, id))
        .transpose()?
        .flatten();
    let index = match pinned {
        Some(index) => index,
        None => session
            .group
            .plan_prepared(None)
            .map_err(|_| "routing_model_unavailable")?
            .candidates
            .iter()
            .flat_map(|member| session.target_indices(member))
            .next()
            .ok_or("routing_model_unavailable")?,
    };
    let target = session
        .targets
        .get(index)
        .ok_or("routing_model_unavailable")?;
    if !session
        .group
        .members
        .iter()
        .any(|member| target.matches_member(member) && session.group.includes_in_menu(member))
    {
        return Err("routing_model_unavailable");
    }
    Ok(target)
}

async fn managed_request(
    state: &ProxyState,
    session: &Session,
    target: &Target,
    source: &HeaderMap,
    endpoint: CodexStandaloneEndpoint,
) -> Result<reqwest::RequestBuilder, &'static str> {
    use crate::services::{intent_routing::execution, subscription_provider};
    if let Some(provider) = &target.upstream {
        let protocol = provider
            .meta
            .as_ref()
            .and_then(|m| m.api_format.as_deref())
            .and_then(Protocol::from_format);
        if !matches!(protocol, Some(Protocol::Responses | Protocol::Chat)) {
            return Err("routing_endpoint_unsupported");
        }
    }
    let unavailable = "routing_account_unavailable";
    let (base, mut headers) = if let Some(provider) = target
        .upstream
        .as_ref()
        .filter(|p| subscription_provider::binding(p).is_some())
    {
        let resolved = tokio::time::timeout(
            Duration::from_secs(30),
            subscription_provider::resolve(provider, state.app_handle.as_ref()),
        )
        .await
        .map_err(|_| unavailable)?
        .map_err(|_| unavailable)?;
        execution::static_transport(&resolved, &target.model).map_err(|_| unavailable)?
    } else {
        (target.url.to_string(), target.headers.clone())
    };
    let url = rewrite_codex_standalone_full_url(&base, None, endpoint)
        .map_err(|_| "routing_endpoint_unsupported")?;
    if target.official {
        crate::codex_client::apply_identity(&mut headers)
            .map_err(|_| "routing_client_identity_unavailable")?;
    }
    if let Some(credentials) = &target.credentials {
        let token = tokio::time::timeout(Duration::from_secs(30), credentials.token())
            .await
            .map_err(|_| unavailable)?
            .ok_or(unavailable)?;
        headers.insert(
            header::AUTHORIZATION,
            HeaderValue::from_str(&format!("Bearer {token}")).map_err(|_| unavailable)?,
        );
    }
    protocol_bridge::copy_caller_headers(Protocol::Responses, source, &mut headers);
    Ok(session.resolve_client().post(url).headers(headers))
}

pub(super) async fn handle(
    state: ProxyState,
    request: Request,
    endpoint: CodexStandaloneEndpoint,
    menu: Option<PublishedMenu>,
    temporary: Option<Arc<Session>>,
    native_context: Option<&native::Context>,
) -> Response {
    let diag = request_diagnostics::from_request(&request);
    let fail = |status, code| {
        if let Some(diag) = &diag {
            diag.record_error_if_unset("image_ingress", code);
        }
        super::error(status, code)
    };
    let (mut parts, body) = request.into_parts();
    // Some Codex builds append client_version. Consume it locally; only the
    // supplier's configured query belongs on the upstream image endpoint.
    if parts
        .uri
        .query()
        .is_some_and(|query| !query.starts_with("client_version=") || query.contains('&'))
    {
        return fail(StatusCode::BAD_REQUEST, "routing_query_unsupported");
    }
    let bytes = match native::read_body(&parts, body).await {
        Ok(bytes) => bytes,
        Err(response) => return *response,
    };
    parts.headers.remove(header::CONTENT_ENCODING);
    parts.headers.remove(header::CONTENT_LENGTH);
    let original = match json::parse(&bytes) {
        Ok(v) if v.is_object() => v,
        _ => return fail(StatusCode::BAD_REQUEST, "routing_invalid_json"),
    };
    let name = legacy_codex::session_id(&parts.headers, &original)
        .or_else(|| identity::named(&parts.headers));
    let consumer = native_context.map(|c| format!("native-codex:{}", c.identity));
    let consumer = consumer.as_deref().unwrap_or(legacy_codex::CONSUMER);
    let session = match temporary {
        Some(session) => Some(session),
        None => match image_session(
            &state.intent_runtime,
            menu.as_ref(),
            consumer,
            name,
            native_context.is_some(),
        ) {
            Ok(session) => session,
            Err(code) => return fail(StatusCode::NOT_FOUND, code),
        },
    };
    if let Some(diag) = &diag {
        diag.set_stage("dlp_inspect");
    }
    let mut inspected = original.clone();
    match admit_http_request(
        &state.restoration_gateway,
        &AppType::Codex,
        false,
        false,
        false,
        &mut inspected,
        &parts.headers,
    ) {
        Ok(RestorationAdmission::Intercepted(response)) => {
            if let Some(diag) = &diag {
                diag.record_error_if_unset("dlp_inspect", "dlp_rejected");
            }
            return response;
        }
        Ok(RestorationAdmission::Passthrough) => (),
        // Only Responses can own a reversible lease. Never forward an unprepared one.
        Ok(RestorationAdmission::Admitted(_)) => {
            return DlpForwardError::RestoreUnsupported.into_codex_response()
        }
        Err(e) => return proxy_error(diag.as_ref(), e),
    }
    let (provider_id, request) = if let Some(session) = session {
        let target = match image_target(&state.intent_runtime, &session, consumer, name) {
            Ok(t) => t,
            Err(code) => return fail(StatusCode::SERVICE_UNAVAILABLE, code),
        };
        let request = managed_request(&state, &session, target, &parts.headers, endpoint).await;
        (target.provider_id.clone(), request)
    } else {
        (
            "native-codex-official".into(),
            native_gateway::image_request(endpoint, &parts.headers),
        )
    };
    let request = match request {
        Ok(req) => req,
        Err(code) => return fail(StatusCode::SERVICE_UNAVAILABLE, code),
    };
    if menu
        .as_ref()
        .is_some_and(|m| !m.current(state.db.routing_generation()))
    {
        return super::catalog_stale();
    }
    let provider = Provider::with_id(
        provider_id.clone(),
        provider_id,
        serde_json::Value::Null,
        None,
    );
    let ctx = RequestContext::for_routed_target(provider, AppType::Codex, "codex", &original, name);
    if let Some(diag) = &diag {
        diag.set_route_target(
            Some(&ctx.provider.id),
            original["model"].as_str(),
            Some("Images"),
        );
    }
    let bytes = if inspected == original {
        bytes
    } else {
        match json::encode_redacted(&bytes, &original, &inspected) {
            Ok(b) => b.into(),
            Err(_) => return fail(StatusCode::BAD_REQUEST, "routing_unsafe_payload_edit"),
        }
    };
    drop(inspected);
    send(
        &state,
        &ctx,
        request,
        bytes,
        original["stream"] == true,
        diag.as_ref(),
    )
    .await
}

async fn send(
    state: &ProxyState,
    ctx: &RequestContext,
    request: reqwest::RequestBuilder,
    bytes: bytes::Bytes,
    streaming: bool,
    diag: Option<&RequestDiagnosticHandle>,
) -> Response {
    let mut headers = HeaderMap::new();
    headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/json"),
    );
    headers.insert(
        header::ACCEPT_ENCODING,
        HeaderValue::from_static("identity"),
    );
    let original = serde_json::from_slice(&bytes).unwrap_or(serde_json::Value::Null);
    let request = request.headers(headers).body(bytes);
    let (client, built) = request.build_split();
    let built = match built {
        Ok(built) => built,
        Err(_) => return super::error(StatusCode::BAD_REQUEST, "routing_invalid_target"),
    };
    let outbound_headers = built.headers().clone();
    let request = reqwest::RequestBuilder::from_parts(client, built);
    if let Some(diag) = diag {
        diag.record_attempt();
        diag.set_stage("upstream_send");
    }
    let upstream = match http_client::send_routed(request, streaming).await {
        Ok(upstream) => upstream,
        Err(err) => return proxy_error(diag, err),
    };
    if !upstream.status().is_success() {
        let status = upstream.status();
        if let Some(diag) = diag {
            diag.record_error(
                "upstream_send",
                "routing_upstream_rejected",
                None,
                Some(status.as_u16()),
                Vec::new(),
            );
        }
        super::emit_failed_usage_log(
            state.db.clone(),
            uuid::Uuid::new_v4().to_string(),
            "codex",
            ctx.provider.id.clone(),
            ctx.request_model.clone(),
            ctx.request_model.clone(),
            status.as_u16(),
            "routing_upstream_rejected".into(),
            ctx.latency_ms(),
            streaming,
        );
        return super::super::security::upstream_error::relay_http_error(
            ProxyResponse::Reqwest(upstream),
            &original,
            &ctx.provider.settings_config,
            &outbound_headers,
            &[],
        )
        .await
        .to_response();
    }
    match process_response(
        ProxyResponse::Reqwest(upstream),
        ctx,
        state,
        &CODEX_PARSER_CONFIG,
        None,
    )
    .await
    {
        Ok(mut response) => {
            *response.headers_mut() = super::public_response_headers(response.headers());
            response
        }
        Err(err) => proxy_error(diag, err),
    }
}

fn proxy_error(diag: Option<&RequestDiagnosticHandle>, err: ProxyError) -> Response {
    if let Some(diag) = diag {
        diag.record_proxy_error("image_forward", &err);
    }
    match err {
        ProxyError::DlpForward(error) => error.into_codex_response(),
        ProxyError::SafeUpstream(error) => error.to_response(),
        _ => {
            let (status, code) = super::super::error::upstream_transport_failure(&err);
            super::error(status, code)
        }
    }
}

//! Authenticated local consumers execute the same immutable global model catalog.
use super::{intent, server::ProxyState};
use axum::{
    body::Body,
    extract::{Request, State},
    http::{StatusCode, Uri},
    response::{IntoResponse, Response},
    Json,
};
use serde_json::{json, Value};
use std::{collections::BTreeMap, sync::RwLock};

#[cfg(test)]
mod admission_tests;
pub mod desktop;
#[cfg(test)]
mod desktop_tests;

#[derive(Clone)]
pub struct Connection {
    token: String,
    model_map: BTreeMap<String, String>,
    visible_models: Option<Vec<String>>,
}
impl Connection {
    fn resolve(&self, model: &str) -> String {
        self.model_map
            .get(model)
            .or_else(|| {
                self.model_map
                    .get(super::model_mapper::strip_one_m_suffix_for_upstream(model))
            })
            .cloned()
            .unwrap_or_else(|| model.to_owned())
    }
}
#[derive(Clone, Copy)]
pub struct Agent(pub &'static str);
// Admission is independent from the latest catalog delivery. A revoked slot
// cannot be activated by a delayed refresh, even if disk cleanup failed.
#[derive(Default)]
struct Registration {
    connection: Option<Connection>,
    revoked: bool,
    pending: bool,
}

#[derive(Default)]
pub struct Connections {
    entries: RwLock<BTreeMap<String, Registration>>,
    desktop: desktop::Desktop,
}
impl Connections {
    pub fn with_desktop(
        path: std::path::PathBuf,
        selectors: Vec<std::path::PathBuf>,
    ) -> std::io::Result<Self> {
        Ok(Self {
            entries: RwLock::default(),
            desktop: desktop::Desktop::load(path, selectors)?,
        })
    }
    pub fn active(&self, app: &str) -> bool {
        self.entries
            .read()
            .is_ok_and(|map| map.get(app).is_some_and(|slot| slot.connection.is_some()))
    }
    pub fn catalog_pending(&self, app: &str) -> bool {
        self.entries
            .read()
            .is_ok_and(|map| map.get(app).is_some_and(|slot| slot.pending))
    }
    pub(crate) fn can_sync(&self, app: &str, retry: bool) -> bool {
        self.entries.read().is_ok_and(|map| match map.get(app) {
            None => !retry,
            Some(slot) => !slot.revoked && (!retry || slot.pending),
        })
    }
    pub(crate) fn defer_sync(&self, app: &str) -> bool {
        let Ok(mut map) = self.entries.write() else {
            return false;
        };
        let slot = map.entry(app.into()).or_default();
        slot.pending = !slot.revoked;
        slot.pending
    }
    pub(crate) fn accepts_receipt(&self, app: &str, token: &str) -> bool {
        self.entries.read().is_ok_and(|map| {
            map.get(app).is_none_or(|slot| {
                !slot.revoked && slot.connection.as_ref().is_none_or(|c| c.token == token)
            })
        })
    }
    pub fn install(
        &self,
        receipt: &crate::services::agent_connections::Receipt,
    ) -> Result<(), String> {
        self.publish(receipt, false)
    }
    pub(crate) fn publish(
        &self,
        receipt: &crate::services::agent_connections::Receipt,
        background: bool,
    ) -> Result<(), String> {
        if receipt.suspended || receipt.token.is_empty() {
            return Err("agentConnections.conflict".into());
        }
        let mut model_map = receipt.model_map.clone();
        if receipt.app == "claude-desktop" {
            // Publish valid native names, but retain the old aliases for existing conversations.
            for alias in receipt.model_map.values() {
                model_map.insert(
                    crate::claude_desktop_config::shared_plain_model_name(alias),
                    alias.clone(),
                );
                model_map.insert(
                    crate::claude_desktop_config::shared_reasoning_model_name(alias),
                    alias.clone(),
                );
                model_map.insert(
                    crate::claude_desktop_config::shared_model_name(alias),
                    alias.clone(),
                );
                model_map.insert(
                    crate::claude_desktop_config::legacy_shared_model_name(alias),
                    alias.clone(),
                );
            }
        }
        let mut map = self
            .entries
            .write()
            .map_err(|_| "agentConnections.failed")?;
        let slot = map.entry(receipt.app.clone()).or_default();
        if background
            && (slot.revoked
                || slot
                    .connection
                    .as_ref()
                    .is_some_and(|c| c.token != receipt.token))
        {
            return Err("agentConnections.conflict".into());
        }
        *slot = Registration {
            connection: Some(Connection {
                token: receipt.token.clone(),
                model_map,
                visible_models: receipt.visible_models.clone(),
            }),
            ..Default::default()
        };
        Ok(())
    }
    pub fn revoke(&self, app: &str, reason: &'static str) {
        if let Ok(mut map) = self.entries.write() {
            let slot = map.entry(app.to_owned()).or_default();
            slot.revoked = true;
            slot.pending = false;
            if slot.connection.take().is_some() {
                log::info!("[AgentConnections] Registration revoked: agent={app} reason={reason}");
            }
        }
    }
    pub(crate) fn suspend(&self, app: &str) {
        if let Ok(mut map) = self.entries.write() {
            if let Some(slot) = map.get_mut(app) {
                slot.pending = false;
                slot.connection = None;
            }
        }
    }
    fn authenticate(&self, app: &str, supplied: &str) -> Result<Connection, &'static str> {
        let connections = self.entries.read().map_err(|_| "registry_unavailable")?;
        let connection = connections
            .get(app)
            .and_then(|slot| slot.connection.as_ref())
            .ok_or("registration_missing")?;
        if supplied.is_empty() {
            return Err("credential_missing");
        }
        // Fixed-length credentials; compare every byte before deciding.
        let difference = supplied
            .bytes()
            .zip(connection.token.bytes())
            .fold(0u8, |diff, (a, b)| diff | (a ^ b));
        (supplied.len() == connection.token.len() && difference == 0)
            .then(|| connection.clone())
            .ok_or("credential_mismatch")
    }
}

fn error(status: StatusCode, code: &'static str) -> Response {
    (status, Json(json!({"error":{"code":code,"message":code}}))).into_response()
}
fn ingress_diagnostic(request: &Request) -> String {
    let peer = match request.extensions().get::<std::net::SocketAddr>() {
        Some(peer) if peer.ip().is_loopback() => "loopback",
        Some(_) => "nonloopback",
        None => "unknown",
    };
    let method = match *request.method() {
        http::Method::POST => "post",
        http::Method::GET => "get",
        http::Method::OPTIONS => "options",
        _ => "other",
    };
    let route = if request.uri().path() == "/connections/trae/v1/chat/completions" {
        "trae_chat"
    } else {
        "other"
    };
    let mut origins = request.headers().get_all(http::header::ORIGIN).iter();
    let origin = match (origins.next(), origins.next()) {
        (None, _) => "absent",
        (_, Some(_)) => "multiple",
        (Some(value), None) if value.as_bytes() == b"vscode-file://vscode-app" => "native",
        _ => "other",
    };
    let fetch_site = request.headers().contains_key("sec-fetch-site");
    format!("peer={peer} method={method} route={route} origin={origin} fetch_site={fetch_site}")
}
pub(super) fn local_client(request: &Request) -> bool {
    let peer = request.extensions().get::<std::net::SocketAddr>();
    if peer.is_some_and(|peer| !peer.ip().is_loopback()) {
        return false;
    }
    if !request.headers().contains_key("origin")
        && !request.headers().contains_key("sec-fetch-site")
    {
        return true;
    }
    // Native clients also send Fetch Metadata. Connection credentials are checked below.
    if !peer.is_some_and(|peer| peer.ip().is_loopback()) {
        return false;
    }
    let mut origins = request.headers().get_all(http::header::ORIGIN).iter();
    let origin = origins.next();
    if origins.next().is_some() {
        return false;
    }
    match (request.method(), request.uri().path()) {
        (
            &http::Method::POST,
            "/connections/trae/v1/chat/completions" | "/connections/trae-intl/v1/chat/completions",
        ) => origin.is_none_or(|origin| origin.as_bytes() == b"vscode-file://vscode-app"),
        (&http::Method::POST, path)
            if (path.starts_with("/upstream/trae/providers/")
                || path.starts_with("/upstream/trae-intl/providers/"))
                && path.ends_with("/v1/responses") =>
        {
            origin.is_none_or(|origin| origin.as_bytes() == b"vscode-file://vscode-app")
        }
        (&http::Method::GET, "/connections/claude-desktop/v1/models")
        | (&http::Method::POST, "/connections/claude-desktop/v1/messages") => {
            origin.is_none_or(|origin| matches!(origin.as_bytes(), b"null" | b"app://localhost"))
                && ![
                    "forwarded",
                    "x-forwarded-for",
                    "x-real-ip",
                    "cf-connecting-ip",
                    "true-client-ip",
                    "tailscale-user-login",
                ]
                .iter()
                .any(|name| request.headers().contains_key(*name))
        }
        _ => false,
    }
}
pub async fn handle(State(state): State<ProxyState>, request: Request) -> Response {
    let diag = super::request_diagnostics::from_request(&request);
    let fail_diag = |stage: &'static str, status: StatusCode, code: &'static str| {
        if let Some(diag) = &diag {
            diag.record_error(stage, code, None, None, Vec::new());
        }
        error(status, code)
    };
    if let Some(diag) = &diag {
        diag.set_stage("local_client_check");
    }
    if !local_client(&request) {
        log::debug!("[AgentIngress] rejected {}", ingress_diagnostic(&request));
        return fail_diag(
            "local_client_check",
            StatusCode::FORBIDDEN,
            "routing_local_clients_only",
        );
    }
    if let Some(diag) = &diag {
        diag.set_stage("route_parse");
    }
    let Some((app, endpoint)) = request
        .uri()
        .path()
        .strip_prefix("/connections/")
        .and_then(|path| path.split_once('/'))
    else {
        if let Some(diag) = &diag {
            diag.record_error(
                "route_parse",
                "routing_endpoint_unsupported",
                None,
                None,
                Vec::new(),
            );
        }
        return StatusCode::NOT_FOUND.into_response();
    };
    let Some(app) = crate::services::agent_connections::APPS
        .iter()
        .copied()
        .chain(["trae", "trae-intl"])
        .find(|id| *id == app && *id != "codex")
    else {
        if let Some(diag) = &diag {
            diag.record_error(
                "route_parse",
                "routing_endpoint_unsupported",
                Some("unsupported_agent"),
                None,
                Vec::new(),
            );
        }
        return StatusCode::NOT_FOUND.into_response();
    };
    if let Some(diag) = &diag {
        diag.set_agent(app);
        diag.set_stage("connection_auth");
    }
    let supplied = request
        .headers()
        .get("authorization")
        .and_then(|h| h.to_str().ok())
        .and_then(|h| h.strip_prefix("Bearer "))
        .or_else(|| {
            request
                .headers()
                .get("x-api-key")
                .and_then(|h| h.to_str().ok())
        })
        .or_else(|| {
            request
                .headers()
                .get("x-goog-api-key")
                .and_then(|h| h.to_str().ok())
        })
        .unwrap_or("");
    let connection = match state.intent_runtime.connections.authenticate(app, supplied) {
        Ok(connection) => connection,
        Err(reason) => {
            if let Some(diag) = &diag {
                diag.record_error(
                    "connection_auth",
                    "agent_connection_unavailable",
                    Some(reason),
                    None,
                    Vec::new(),
                );
            }
            return (
                StatusCode::UNAUTHORIZED,
                Json(json!({"error": {
                    "code": "agent_connection_unavailable",
                    "message": super::error_i18n::routing_message("agent_connection_unavailable")
                }})),
            )
                .into_response();
        }
    };
    let endpoint = format!("/{}", endpoint.trim_start_matches('/'));
    let gemini = endpoint
        .strip_prefix("/v1beta/models/")
        .and_then(|path| path.rsplit_once(':'))
        .filter(|(model, operation)| {
            !model.is_empty()
                && matches!(
                    *operation,
                    "generateContent" | "streamGenerateContent" | "countTokens"
                )
        });
    let query = request.uri().query();
    let claude_discovery = app == "claude"
        && request.method() == http::Method::GET
        && endpoint == "/v1/models"
        && query == Some("limit=1000");
    if let Some(diag) = &diag {
        diag.set_stage("query_validate");
    }
    if !claude_discovery && !super::protocol_bridge::supported_query(&endpoint, query) {
        return fail_diag(
            "query_validate",
            StatusCode::BAD_REQUEST,
            "routing_query_unsupported",
        );
    }
    if request.method() == http::Method::GET
        && matches!(endpoint.as_str(), "/v1/models" | "/v1beta/models")
    {
        if let Some(diag) = &diag {
            diag.set_stage("catalog_check");
        }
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
            return intent::catalog_stale();
        }
        let menu = match state.intent_runtime.global_snapshot() {
            Ok(Some(menu)) => menu,
            _ => {
                return fail_diag(
                    "catalog_check",
                    StatusCode::SERVICE_UNAVAILABLE,
                    "routing_catalog_unavailable",
                )
            }
        };
        let mut catalog = crate::services::agent_connections::models(&menu)
            .into_iter()
            .filter(|model| {
                // Visibility is a picker preference, not an authorization boundary for existing chats.
                app != "claude-desktop"
                    || connection
                        .visible_models
                        .as_ref()
                        .is_none_or(|visible| visible.contains(&model.id))
            })
            .collect::<Vec<_>>();
        if app == "claude-desktop" {
            if let Some(visible) = &connection.visible_models {
                catalog.sort_by_key(|model| {
                    visible
                        .iter()
                        .position(|id| id == &model.id)
                        .unwrap_or(usize::MAX)
                });
            }
        }
        if endpoint == "/v1beta/models" {
            let models = catalog.into_iter().map(|model| {
                let wire = crate::services::agent_connections::model_wire(&connection.model_map, connection.visible_models.as_deref(), &model.id);
                let mut row = json!({"name":format!("models/{wire}"),"displayName":model.name,"supportedGenerationMethods":["generateContent","streamGenerateContent","countTokens"]});
                if let Some(window) = model.context_window { row["inputTokenLimit"] = json!(window); }
                row
            }).collect::<Vec<_>>();
            return Json(json!({"models":models})).into_response();
        }
        let models = catalog
            .into_iter()
            .filter_map(|model| {
                let mut entry = menu.groups.get(&model.id)?.model_entry(&model.id);
                if app == "claude-desktop" {
                    let wire = crate::claude_desktop_config::shared_model_wire(&model);
                    if connection.model_map.get(&wire) != Some(&model.id) {
                        return None;
                    }
                    entry = crate::claude_desktop_config::desktop_model_entry(&model, entry);
                }
                if app != "claude-desktop" {
                    entry["id"] = json!(crate::services::agent_connections::model_wire(
                        &connection.model_map,
                        connection.visible_models.as_deref(),
                        &model.id
                    ));
                }
                entry["display_name"] = json!(model.name);
                Some(entry)
            })
            .collect::<Vec<_>>();
        return Json(json!({"object":"list","data":models})).into_response();
    }
    if request.method() != http::Method::POST
        || (gemini.is_none()
            && !matches!(
                endpoint.as_str(),
                "/v1/messages"
                    | "/v1/messages/count_tokens"
                    | "/v1/chat/completions"
                    | "/v1/responses"
                    | "/v1/responses/compact"
            ))
    {
        if let Some(diag) = &diag {
            diag.record_error(
                "route_parse",
                "routing_endpoint_unsupported",
                None,
                None,
                Vec::new(),
            );
        }
        return StatusCode::NOT_FOUND.into_response();
    }
    if let Some(diag) = &diag {
        diag.set_stage("body_read");
    }
    let (mut parts, body) = request.into_parts();
    let bytes = match super::read_request_body(body).await {
        Ok(bytes) => bytes,
        Err(_) => {
            return fail_diag(
                "body_read",
                StatusCode::BAD_REQUEST,
                "routing_invalid_encoding",
            )
        }
    };
    let bytes = match super::handlers::decode_codex_request_body(&mut parts.headers, bytes) {
        Ok(bytes) => bytes,
        Err(_) => {
            return fail_diag(
                "body_read",
                StatusCode::BAD_REQUEST,
                "routing_invalid_encoding",
            )
        }
    };
    if let Some(diag) = &diag {
        diag.set_stage("json_parse");
    }
    let mut body: Value = match super::pi::json::parse(&bytes) {
        Ok(body) if body.is_object() => body,
        _ => {
            return fail_diag(
                "json_parse",
                StatusCode::BAD_REQUEST,
                "routing_invalid_json",
            )
        }
    };
    if let Some(diag) = &diag {
        diag.set_stage("model_resolve");
    }
    let decoded = if let Some((wire, _)) = gemini.filter(|_| app == "gemini") {
        let Ok(decoded) = percent_encoding::percent_decode_str(wire).decode_utf8() else {
            return fail_diag(
                "model_resolve",
                StatusCode::BAD_REQUEST,
                "routing_model_invalid",
            );
        };
        Some(decoded)
    } else {
        None
    };
    let Some(model) = decoded
        .as_deref()
        .or_else(|| gemini.map(|(model, _)| model))
        .or_else(|| body["model"].as_str())
    else {
        return fail_diag(
            "model_resolve",
            StatusCode::BAD_REQUEST,
            "routing_model_required",
        );
    };
    let mut alias = connection
        .model_map
        .get(model)
        .or_else(|| {
            matches!(app, "claude" | "claude-desktop")
                .then(|| crate::proxy::model_mapper::strip_one_m_suffix_for_upstream(model))
                .and_then(|plain| connection.model_map.get(plain))
        })
        .map(String::as_str)
        .unwrap_or(model)
        .to_owned();
    let mut purpose = None;
    let mut remember = false;
    if app == "claude-desktop" && endpoint == "/v1/messages" {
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
            return intent::catalog_stale();
        }
        if let Ok(Some(menu)) = state.intent_runtime.global_snapshot() {
            let choices = if desktop::probe(&body) && desktop::unmapped_native_model(model, &alias)
            {
                let runtime = state.intent_runtime.clone();
                tokio::task::spawn_blocking(move || runtime.connections.desktop.chosen())
                    .await
                    .unwrap_or_default()
            } else {
                vec![]
            };
            let decision = state.intent_runtime.connections.desktop.resolve(
                &connection,
                &menu,
                model,
                &body,
                &parts.headers,
                &choices,
            );
            remember = decision.purpose.is_none()
                && decision.alias == alias
                && menu.groups.contains_key(&alias)
                && body["tools"]
                    .as_array()
                    .is_some_and(|tools| !tools.is_empty())
                && !parts
                    .headers
                    .get("x-claude-code-agent-id")
                    .is_some_and(|v| !v.as_bytes().is_empty());
            alias = decision.alias;
            purpose = decision.purpose;
        }
    }
    if let Some(diag) = &diag {
        diag.set_route_target(None, Some(&alias), None);
    }
    if gemini.is_some_and(|(_, op)| op == "countTokens") {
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
            return intent::catalog_stale();
        }
        if !state
            .intent_runtime
            .global_snapshot()
            .ok()
            .flatten()
            .is_some_and(|menu| menu.groups.contains_key(&alias))
        {
            return fail_diag(
                "model_resolve",
                StatusCode::NOT_FOUND,
                "routing_model_unavailable",
            );
        }
    }
    let rewritten = gemini.is_none() && alias != model;
    if rewritten {
        body["model"] = json!(alias);
    }
    let normalized_trae = matches!(app, "trae" | "trae-intl")
        && matches!(endpoint.as_str(), "/v1/responses" | "/v1/responses/compact")
        && super::native_protocol::normalize_trae_responses(&mut body);
    if let Some(diag) = &diag {
        diag.set_stage("policy_auth");
    }
    let db = state.db.clone();
    let mut policy_model = alias.clone();
    let catalog = match super::gateway::agent_policy_catalog(&state).await {
        Ok(catalog) => catalog,
        Err(error) => {
            if let Some(diag) = &diag {
                diag.record_error(
                    "catalog_check",
                    super::gateway::error_code(&error),
                    None,
                    None,
                    Vec::new(),
                );
            }
            return super::gateway::policy_error_for(app, &policy_model, error);
        }
    };
    let redirected = if intent::is_side_request(&parts.headers) {
        state
            .intent_runtime
            .side_session_alias(
                &format!("agent:{app}"),
                intent::named_conversation(&parts.headers),
            )
            .and_then(|side_alias| {
                catalog
                    .as_ref()
                    .and_then(|menu| menu.resolve_group_entry(&side_alias))
                    .map(|(canonical, _)| canonical)
            })
    } else {
        None
    };
    if let Some(side_alias) = redirected {
        policy_model = side_alias;
    }
    let logged_model = policy_model.clone();
    let grant = match tokio::task::spawn_blocking(move || {
        let route = catalog
            .as_ref()
            .and_then(|menu| menu.resolve_group(&policy_model));
        db.authorize_gateway_agent_model(
            app,
            &policy_model,
            None,
            route.as_deref(),
            catalog.as_ref(),
            false,
            chrono::Utc::now().timestamp(),
        )
    })
    .await
    {
        Ok(Ok(grant)) => grant,
        Ok(Err(error)) => {
            if let Some(diag) = &diag {
                diag.record_error(
                    "policy_auth",
                    super::gateway::error_code(&error),
                    None,
                    None,
                    Vec::new(),
                );
            }
            let code = super::gateway::error_code(&error).to_string();
            let response = super::gateway::policy_error_for(app, &logged_model, error);
            intent::emit_failed_usage_log(
                state.db.clone(),
                uuid::Uuid::new_v4().to_string(),
                app,
                "_routing".to_string(),
                logged_model.clone(),
                logged_model,
                response.status().as_u16(),
                code,
                0,
                body["stream"] == true,
            );
            return response;
        }
        Err(_) => {
            if let Some(diag) = &diag {
                diag.record_error(
                    "policy_auth",
                    "gateway_policy_unavailable",
                    None,
                    None,
                    Vec::new(),
                );
            }
            let response = super::gateway::policy_error_for(
                app,
                &logged_model,
                super::gateway::GatewayError::Storage,
            );
            intent::emit_failed_usage_log(
                state.db.clone(),
                uuid::Uuid::new_v4().to_string(),
                app,
                "_routing".to_string(),
                logged_model.clone(),
                logged_model,
                response.status().as_u16(),
                "gateway_policy_unavailable".to_string(),
                0,
                body["stream"] == true,
            );
            return response;
        }
    };
    if remember {
        state
            .intent_runtime
            .connections
            .desktop
            .remember(&parts.headers, &alias);
    }
    if let Some(purpose) = purpose {
        if let Some(diag) = &diag {
            diag.exclude_from_star_invitation();
        }
        parts.extensions.insert(purpose);
    }
    if gemini.is_some_and(|(_, op)| op == "countTokens") {
        let payload = body.get("generateContentRequest").unwrap_or(&body);
        let projection = match super::group_forward::canonical_request(
            super::protocol_bridge::Protocol::Gemini,
            payload,
            &endpoint,
        ) {
            Ok(value) => value,
            Err(_) => {
                return fail_diag(
                    "json_parse",
                    StatusCode::BAD_REQUEST,
                    "routing_invalid_json",
                )
            }
        };
        let Some(tokens) = intent::length::estimate(&projection, payload) else {
            return fail_diag(
                "model_resolve",
                StatusCode::BAD_REQUEST,
                "routing_token_estimate_unavailable",
            );
        };
        return Json(json!({"totalTokens":tokens})).into_response();
    }
    if let Some(grant) = &grant {
        parts.extensions.insert(grant.upstream_model.clone());
        if let Some(group_members) = &grant.group_members {
            parts.extensions.insert(group_members.clone());
        }
    }
    for name in [
        "authorization",
        "x-api-key",
        "x-goog-api-key",
        "cookie",
        "proxy-authorization",
        "chatgpt-account-id",
    ] {
        parts.headers.remove(name);
    }
    parts.headers.remove(http::header::CONTENT_LENGTH);
    parts.extensions.insert(Agent(app));
    let target_endpoint = parts
        .uri
        .query()
        .filter(|query| !query.is_empty())
        .map_or_else(|| endpoint.clone(), |query| format!("{endpoint}?{query}"));
    parts.uri = match target_endpoint.parse::<Uri>() {
        Ok(uri) => uri,
        Err(_) => {
            if let Some(diag) = &diag {
                diag.record_error(
                    "route_parse",
                    "routing_invalid_endpoint",
                    None,
                    None,
                    Vec::new(),
                );
            }
            return StatusCode::BAD_REQUEST.into_response();
        }
    };
    let bytes = if normalized_trae {
        if let Some(diag) = &diag {
            diag.set_stage("trae_normalize");
        }
        match super::native_protocol::normalize_trae_responses_raw(&bytes) {
            Ok(Some(normalized)) => normalized.into(),
            Ok(None) => bytes,
            Err(code) => return fail_diag("trae_normalize", StatusCode::BAD_REQUEST, code),
        }
    } else {
        bytes
    };
    let bytes = if rewritten || purpose == Some(desktop::Purpose::Probe) {
        if let Some(diag) = &diag {
            diag.set_stage("desktop_patch");
        }
        match desktop::patch(&bytes, &alias, purpose == Some(desktop::Purpose::Probe)) {
            Ok(bytes) => bytes.into(),
            Err(_) => {
                return fail_diag(
                    "desktop_patch",
                    StatusCode::BAD_REQUEST,
                    "routing_invalid_json",
                )
            }
        }
    } else {
        bytes
    };
    if let Some(diag) = &diag {
        diag.set_stage("intent_forward");
    }
    let response = intent::handle_global(
        state.clone(),
        Request::from_parts(parts, Body::from(bytes)),
        format!("agent:{app}"),
        &alias,
        super::handler_context::RequestIngress::Direct,
    )
    .await;
    match grant {
        Some(grant) if endpoint != "/v1/messages/count_tokens" => {
            super::gateway::meter_response(response, state.db, grant, endpoint != "/v1/messages")
        }
        _ => response,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::services::agent_connections::Receipt;

    #[test]
    fn desktop_alias_upgrade_preserves_existing_conversation_names() -> Result<(), String> {
        let alias = "synthetic-provider/first";
        let current = crate::claude_desktop_config::shared_model_name(alias);
        let plain = crate::claude_desktop_config::shared_plain_model_name(alias);
        let reasoning = crate::claude_desktop_config::shared_reasoning_model_name(alias);
        use sha2::{Digest, Sha256};
        let legacy = format!("claude-vary-{:x}", Sha256::digest(alias.as_bytes()));
        assert_ne!(legacy, current);
        let connections = Connections::default();
        for wire in [&current, &legacy, &reasoning, &plain] {
            connections.install(&Receipt {
                app: "claude-desktop".into(),
                token: concat!("synthetic", "-local-token").into(),
                model: alias.into(),
                model_map: BTreeMap::from([(wire.clone(), alias.into())]),
                visible_models: Some(vec![]),
                files: vec![],
                suspended: false,
                applied_at_ms: None,
            })?;
            let connection =
                connections.authenticate("claude-desktop", concat!("synthetic", "-local-token"))?;
            for id in [&current, &legacy, &reasoning, &plain] {
                assert_eq!(connection.resolve(&format!("{id}[1m]")), alias);
            }
            assert_eq!(
                connection.model_map.get(&reasoning).map(String::as_str),
                Some(alias)
            );
            assert_eq!(
                connection.model_map.get(&current).map(String::as_str),
                Some(alias)
            );
            assert_eq!(
                connection.model_map.get(&legacy).map(String::as_str),
                Some(alias)
            );
            assert_eq!(
                connection.model_map.get(&plain).map(String::as_str),
                Some(alias)
            );
        }
        assert!(connections
            .authenticate("claude-desktop", "wrong-local-token")
            .is_err());
        Ok(())
    }
}

#[cfg(test)]
mod raw_patch_tests {
    use super::*;

    #[test]
    fn trae_summary_and_model_patch_preserve_numeric_lexemes(
    ) -> Result<(), Box<dyn std::error::Error>> {
        let raw = br#"{"model":"synthetic-old","native_integer":18446744073709551615,"native_decimal":0.12345678901234567890123456789,"input":[{"type":"reasoning","id":"synthetic-reasoning","native_exponent":1.234567890123456789e-100},{"type":"function_call","call_id":"synthetic-call","name":"synthetic_tool","arguments":{"integer":9007199254740993,"decimal":0.98765432109876543210987654321}}]}"#;
        let normalized = super::super::native_protocol::normalize_trae_responses_raw(raw)?
            .ok_or("missing reasoning normalization")?;
        let patched = desktop::patch(&normalized, "synthetic-alias", false)?;
        let wire = std::str::from_utf8(&patched)?;
        for number in [
            "18446744073709551615",
            "0.12345678901234567890123456789",
            "1.234567890123456789e-100",
            "9007199254740993",
            "0.98765432109876543210987654321",
        ] {
            assert!(wire.contains(number), "native numeric lexeme changed");
        }
        let body: Value = serde_json::from_slice(&patched)?;
        assert_eq!(body["model"], "synthetic-alias");
        assert_eq!(body["input"][0]["summary"], json!([]));
        assert!(body["input"][1].get("summary").is_none());
        Ok(())
    }
}

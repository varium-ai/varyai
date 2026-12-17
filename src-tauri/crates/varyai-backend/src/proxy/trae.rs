//! Authenticated local bridge for native TRAE user-message text, before internal encryption.
use super::server::ProxyState;
use crate::{app_config::AppType, services::trae_bridge};
use axum::{
    extract::State,
    http::{HeaderMap, StatusCode},
    Json,
};
use serde_json::{json, Value};

pub async fn tool_risk(
    axum::extract::Path(app): axum::extract::Path<String>,
    diag: Option<axum::Extension<super::request_diagnostics::RequestDiagnosticHandle>>,
    headers: HeaderMap,
    Json(value): Json<Value>,
) -> Result<Json<Value>, StatusCode> {
    let diag = diag.map(|axum::Extension(h)| h);
    let Some(edition) = trae_bridge::shared::Edition::parse(&app) else {
        if let Some(diag) = &diag {
            diag.record_error("route_parse", "edition_unknown", None, None, Vec::new());
        }
        return Err(StatusCode::NOT_FOUND);
    };
    if let Some(diag) = &diag {
        diag.set_agent(edition.app());
        diag.set_stage("auth");
    }
    let Some(token) = headers
        .get("authorization")
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.strip_prefix("Bearer "))
    else {
        if let Some(diag) = &diag {
            diag.record_error("auth", "auth_missing", None, None, Vec::new());
        }
        return Err(StatusCode::UNAUTHORIZED);
    };
    if !trae_bridge::tool_risk::authorized(edition, token) {
        if let Some(diag) = &diag {
            diag.record_error("auth", "auth_invalid", None, None, Vec::new());
        }
        return Err(StatusCode::UNAUTHORIZED);
    }
    if crate::services::tool_risk::runtime::collection_enabled() {
        if let Some(observation) =
            super::tool_observation::native::trae_observation(edition.app(), &value)
        {
            super::tool_observation::channel::observe_native(observation);
        }
    }
    Ok(Json(json!({})))
}

pub async fn audit(
    State(state): State<ProxyState>,
    diag: Option<axum::Extension<super::request_diagnostics::RequestDiagnosticHandle>>,
    headers: HeaderMap,
    Json(mut value): Json<Value>,
) -> Result<Json<Value>, StatusCode> {
    let diag = diag.map(|axum::Extension(h)| h);
    if let Some(diag) = &diag {
        diag.set_agent("trae");
        diag.set_stage("auth");
    }
    if !authorized(&headers) {
        if let Some(diag) = &diag {
            diag.record_error("auth", "auth_invalid", None, None, Vec::new());
        }
        return Err(StatusCode::UNAUTHORIZED);
    }
    if value["health"] == true {
        return Ok(Json(json!({"ready":true})));
    }
    let session = value["sessionId"]
        .as_str()
        .filter(|s| !s.is_empty() && s.len() < 200 && !s.chars().any(char::is_whitespace))
        .and_then(|s| trae_bridge::shared::Edition::China.session_id(s));
    if let Some(usage) = value.get("usage") {
        let number = |key: &str| {
            usage[key]
                .as_u64()
                .and_then(|v| u32::try_from(v).ok())
                .unwrap_or(0)
        };
        let db = state.db.clone();
        let provider_id =
            tokio::task::spawn_blocking(move || db.get_current_provider("trae").ok().flatten())
                .await
                .ok()
                .flatten()
                .unwrap_or_else(|| "trae-official".into());
        super::qoder_usage::emit(super::qoder_usage::Job {
            scope: None,
            app_type: "trae".into(),
            db: state.db,
            provider_id,
            request_model: value["model"]
                .as_str()
                .filter(|s| s.len() < 256)
                .unwrap_or("auto")
                .into(),
            session_id: session,
            usage: super::usage::parser::TokenUsage {
                input_tokens: number("input_tokens").saturating_sub(number("cache_read_tokens")),
                output_tokens: number("output_tokens"),
                cache_read_tokens: number("cache_read_tokens"),
                cache_creation_tokens: number("cache_creation_tokens"),
                ..Default::default()
            },
            latency_ms: value["latencyMs"].as_u64().unwrap_or(0).min(86_400_000),
            status: 200,
            streaming: true,
        });
        return Ok(Json(json!({"recorded":true})));
    }
    let Some(body) = value.get_mut("body").filter(|v| v.is_object()) else {
        if let Some(diag) = &diag {
            diag.record_error("json_parse", "body_not_object", None, None, Vec::new());
        }
        return Err(StatusCode::BAD_REQUEST);
    };
    if let Some(session) = session {
        body["metadata"] = json!({"session_id":session});
    }
    match super::security::inspect_and_intercept_mut_with_headers(
        &AppType::Trae,
        body,
        &HeaderMap::new(),
    ) {
        Ok(blocked) => Ok(Json(
            json!({"blocked":blocked.is_some(),"body":if blocked.is_some(){Value::Null}else{body.clone()}}),
        )),
        Err(_) => {
            if let Some(diag) = &diag {
                diag.record_error("dlp_inspect", "dlp_unavailable", None, None, Vec::new());
            }
            Err(StatusCode::SERVICE_UNAVAILABLE)
        }
    }
}

fn authorized(headers: &HeaderMap) -> bool {
    headers
        .get("authorization")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .is_some_and(trae_bridge::authorized)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn unauthenticated_bridge_never_accepts_message_data() {
        assert!(!authorized(&HeaderMap::new()));
    }
}

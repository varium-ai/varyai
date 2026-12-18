//! Shared predicates, numeric rejection classification, and runtime hook for
//! specialized native-subscription proxy forwarding.
//!
//! Full upstream transport implementations live in
//! `varyai_native_subscription::proxy::native_subscription`.

use super::{
    hyper_client::ProxyResponse,
    protocol_bridge::Protocol,
    security::http_restoration::TransportMask,
    ProxyError,
};
use crate::{provider::Provider, services::routing_upstreams::SubscriptionProvider};
use http::HeaderMap;
use serde_json::Value;
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, OnceLock};

fn invalid() -> ProxyError {
    ProxyError::TransformError("Subscription response is unavailable".into())
}

fn workbuddy_code(bytes: &[u8]) -> Option<String> {
    let value = serde_json::from_slice::<Value>(bytes).ok()?;
    let error = value.get("error").unwrap_or(&value);
    let code = value
        .get("error")
        .and_then(Value::as_str)
        .and_then(leading_numeric_code)
        .or_else(|| {
            error
                .get("internal_code")
                .or_else(|| error.get("code"))
                .or_else(|| value.get("internal_code"))
                .or_else(|| value.get("code"))
                .and_then(numeric_code)
        })?;
    (!code.is_empty()).then_some(code)
}

fn numeric_code(code: &Value) -> Option<String> {
    code.as_i64()
        .map(|code| code.to_string())
        .or_else(|| code.as_str().map(str::to_owned))
        .filter(|code| !code.is_empty() && code.bytes().all(|byte| byte.is_ascii_digit()))
}

fn leading_numeric_code(text: &str) -> Option<String> {
    let (code, rest) = text.split_once(':')?;
    (code.len() == 5 && code.bytes().all(|byte| byte.is_ascii_digit()) && !rest.is_empty())
        .then(|| code.to_string())
}

/// Classify a WorkBuddy upstream rejection into a fixed code from its numeric
/// metadata only. Upstream message text is never read, echoed, or logged.
pub fn workbuddy_rejection_code(bytes: &[u8]) -> Option<&'static str> {
    match workbuddy_code(bytes).as_deref() {
        Some("11128") => Some("routing_upstream_channel_restricted"),
        Some("11133") => Some("routing_upstream_invalid_parameters_rejected"),
        Some("11159") => Some("routing_upstream_thinking_signature_rejected"),
        Some("11140") => Some("routing_upstream_account_restricted"),
        Some("14018") => Some("routing_upstream_quota_exhausted"),
        Some("11153") => Some("routing_upstream_tool_separator_required"),
        Some("11158") => Some("routing_upstream_entitlement_missing"),
        _ => None,
    }
}

/// Classify a subscription upstream rejection from fixed numeric metadata only.
pub fn rejection_code(provider: &Provider, status: u16, bytes: &[u8]) -> Option<&'static str> {
    if status != 400
        || !crate::services::subscription_provider::binding(provider)?
            .provider
            .is_workbuddy()
    {
        return None;
    }
    workbuddy_rejection_code(bytes)
}

pub fn specialized(provider: &Provider) -> bool {
    crate::services::subscription_provider::binding(provider).is_some_and(|binding| {
        matches!(
            binding.provider,
            SubscriptionProvider::Claude
                | SubscriptionProvider::XaiOauth
                | SubscriptionProvider::ChatgptApi
                | SubscriptionProvider::GeminiCli
                | SubscriptionProvider::Antigravity
        ) || binding.provider.is_workbuddy()
    })
}

#[derive(Debug, PartialEq, Eq)]
pub struct ClassifierRequestError {
    pub outcome: &'static str,
    pub status: u16,
    pub detail: String,
}

impl std::fmt::Display for ClassifierRequestError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.outcome, self.detail)
    }
}

impl std::error::Error for ClassifierRequestError {}

pub trait NativeSubscriptionProxy: Send + Sync {
    #[allow(clippy::too_many_arguments)]
    fn forward<'a>(
        &'a self,
        provider: &'a Provider,
        protocol: Protocol,
        payload: &'a Value,
        endpoint: &'a str,
        caller_headers: &'a HeaderMap,
        session: Option<&'a str>,
        shadow: Arc<super::providers::gemini_shadow::GeminiShadowStore>,
        history: Arc<super::providers::codex_chat_history::CodexChatHistoryStore>,
        client: reqwest::Client,
        app: Option<&'a tauri::AppHandle>,
        mask: Option<TransportMask<'a>>,
    ) -> Pin<Box<dyn Future<Output = Result<ProxyResponse, ProxyError>> + Send + 'a>>;

    #[allow(clippy::too_many_arguments)]
    fn workbuddy_classifier_request<'a>(
        &'a self,
        binding: crate::services::subscription_provider::Binding,
        client: &'a reqwest::Client,
        protocol: Protocol,
        payload: Value,
        provider: &'a Provider,
        max_bytes: usize,
        on_dispatch: Box<dyn FnOnce() + Send + 'a>,
    ) -> Pin<Box<dyn Future<Output = Result<Value, ClassifierRequestError>> + Send + 'a>>;
}

static PROXY_BACKEND: OnceLock<Arc<dyn NativeSubscriptionProxy>> = OnceLock::new();

/// Register the concrete native-subscription proxy forwarder during startup.
pub fn register_proxy(proxy: Arc<dyn NativeSubscriptionProxy>) {
    let _ = PROXY_BACKEND.set(proxy);
}

#[allow(clippy::too_many_arguments)]
pub async fn forward(
    provider: &Provider,
    protocol: Protocol,
    payload: &Value,
    endpoint: &str,
    caller_headers: &HeaderMap,
    session: Option<&str>,
    shadow: Arc<super::providers::gemini_shadow::GeminiShadowStore>,
    history: Arc<super::providers::codex_chat_history::CodexChatHistoryStore>,
    client: reqwest::Client,
    app: Option<&tauri::AppHandle>,
    mask: Option<TransportMask<'_>>,
) -> Result<ProxyResponse, ProxyError> {
    let Some(proxy) = PROXY_BACKEND.get() else {
        return Err(invalid());
    };
    proxy
        .forward(
            provider,
            protocol,
            payload,
            endpoint,
            caller_headers,
            session,
            shadow,
            history,
            client,
            app,
            mask,
        )
        .await
}

pub async fn workbuddy_classifier_request(
    binding: crate::services::subscription_provider::Binding,
    client: &reqwest::Client,
    protocol: Protocol,
    payload: Value,
    provider: &Provider,
    max_bytes: usize,
    on_dispatch: impl FnOnce() + Send,
) -> Result<Value, ClassifierRequestError> {
    let Some(proxy) = PROXY_BACKEND.get() else {
        return Err(ClassifierRequestError {
            outcome: "unavailable",
            status: 0,
            detail: "classifier_unavailable".into(),
        });
    };
    proxy
        .workbuddy_classifier_request(
            binding,
            client,
            protocol,
            payload,
            provider,
            max_bytes,
            Box::new(on_dispatch),
        )
        .await
}

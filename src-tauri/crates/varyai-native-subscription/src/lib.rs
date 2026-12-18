//! Device-local native subscription account management and specialized
//! upstream forwarding (Claude CLI, ChatGPT API, Gemini CLI, Antigravity,
//! WorkBuddy, and xAI OAuth).

pub mod proxy;
pub mod services;

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use http::HeaderMap;
use serde_json::Value;
use varyai_backend::provider::Provider;
use varyai_backend::proxy::hyper_client::ProxyResponse;
use varyai_backend::proxy::native_subscription::{
    ClassifierRequestError, NativeSubscriptionProxy,
};
use varyai_backend::proxy::providers::{
    codex_chat_history::CodexChatHistoryStore, gemini_shadow::GeminiShadowStore,
};
use varyai_backend::proxy::security::http_restoration::TransportMask;
use varyai_backend::proxy::{Protocol, ProxyError};
use varyai_backend::services::native_subscription::{
    ClaudeRoutingQuota, NativeSubscriptionAccountService, ResolvedAccount,
};
use varyai_backend::services::routing_upstreams::SubscriptionProvider;
use varyai_backend::services::subscription_provider::Binding;

struct AccountServiceImpl;

impl NativeSubscriptionAccountService for AccountServiceImpl {
    fn resolve<'a>(
        &'a self,
        provider: SubscriptionProvider,
        id: &'a str,
    ) -> Pin<Box<dyn Future<Output = Result<ResolvedAccount, String>> + Send + 'a>> {
        Box::pin(async move {
            let account = services::native_subscription::resolve(provider, id).await?;
            Ok(ResolvedAccount {
                access: account.token().to_owned(),
            })
        })
    }

    fn claude_routing_quota<'a>(
        &'a self,
        account_id: &'a str,
    ) -> Pin<Box<dyn Future<Output = Result<ClaudeRoutingQuota, String>> + Send + 'a>> {
        Box::pin(async move {
            services::native_subscription::claude_routing_quota(account_id).await
        })
    }
}

struct ProxyImpl;

impl NativeSubscriptionProxy for ProxyImpl {
    fn forward<'a>(
        &'a self,
        provider: &'a Provider,
        protocol: Protocol,
        payload: &'a Value,
        endpoint: &'a str,
        caller_headers: &'a HeaderMap,
        session: Option<&'a str>,
        shadow: Arc<GeminiShadowStore>,
        history: Arc<CodexChatHistoryStore>,
        client: reqwest::Client,
        app: Option<&'a tauri::AppHandle>,
        mask: Option<TransportMask<'a>>,
    ) -> Pin<Box<dyn Future<Output = Result<ProxyResponse, ProxyError>> + Send + 'a>> {
        Box::pin(async move {
            proxy::native_subscription::forward(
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
        })
    }

    fn workbuddy_classifier_request<'a>(
        &'a self,
        binding: Binding,
        client: &'a reqwest::Client,
        protocol: Protocol,
        payload: Value,
        provider: &'a Provider,
        max_bytes: usize,
        on_dispatch: Box<dyn FnOnce() + Send + 'a>,
    ) -> Pin<Box<dyn Future<Output = Result<Value, ClassifierRequestError>> + Send + 'a>> {
        Box::pin(async move {
            proxy::native_subscription::workbuddy_classifier_request(
                binding,
                client,
                protocol,
                payload,
                provider,
                max_bytes,
                on_dispatch,
            )
            .await
        })
    }
}

/// Register the native-subscription account service and proxy forwarder with
/// `varyai-backend` at application startup.
pub fn register() {
    varyai_backend::services::native_subscription::register_account_service(Arc::new(
        AccountServiceImpl,
    ));
    varyai_backend::proxy::native_subscription::register_proxy(Arc::new(ProxyImpl));
}

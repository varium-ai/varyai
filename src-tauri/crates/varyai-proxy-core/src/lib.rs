//! Core proxy transport, middleware, optimizers, rectifiers, system proxy,
//! circuit breaker, and OAuth/subscription auth managers.
//!
//! Extracted from `cc_switch_lib::proxy` to compile independently and in parallel
//! without Tauri, SQLite, or security runtime dependencies.

#![allow(dead_code)]

use thiserror::Error;

#[derive(Debug, Clone, Error)]
pub enum HttpTransportError {
    #[error("Timeout: {0}")]
    Timeout(String),
    #[error("Forward failed: {0}")]
    ForwardFailed(String),
    #[error("Response body too large: {0} bytes")]
    ResponseBodyTooLarge(usize),
    #[error("Auth error: {0}")]
    AuthError(String),
}

pub mod body_filter;
pub mod cache_injector;
pub mod circuit_breaker;
pub mod content_encoding;
pub mod copilot_auth;
pub mod copilot_model_map;
pub mod copilot_optimizer;
pub mod gemini_url;
pub mod http_client;
pub mod log_codes;
pub mod subscription_plan;
pub mod system_proxy;
pub mod thinking_budget_rectifier;
pub mod thinking_rectifier;
pub mod types;
pub mod upstream_tls;
pub mod xai_oauth_auth;

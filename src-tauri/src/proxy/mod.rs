//! 代理服务器模块
//!
//! 提供本地HTTP代理服务，支持多Provider故障转移和请求透传

pub(crate) mod agent_clients;
pub mod body_filter;
pub mod cache_injector;
pub mod circuit_breaker;
pub(crate) mod client_activity;
pub(crate) mod content_encoding;
pub mod copilot_optimizer;
pub mod error;
pub(crate) mod error_i18n;
pub mod error_mapper;
pub(crate) mod failover_switch;
mod forwarder;
pub(crate) use forwarder::is_protected_local_proxy_override_header;
pub(crate) mod gateway;
pub mod gemini_url;
pub(crate) mod group_forward;
pub mod handler_config;
pub mod handler_context;
mod handlers;
pub mod http_client;
pub mod hyper_client;
pub use varyai_protocol_transforms::json_canonical;
pub mod log_codes;
pub mod media_sanitizer;
pub mod model_mapper;
mod native_protocol;
mod native_subscription;
pub(crate) use native_subscription::workbuddy_classifier_request;
mod protocol_bridge;
pub(crate) use protocol_bridge::Protocol;
pub mod provider_router;
pub mod providers;
pub(crate) mod qoder;
pub(crate) mod qoder_codec;
pub(crate) mod qoder_tls;
pub(crate) mod qoder_usage;
pub(crate) mod request_diagnostics;
pub mod response_processor;
mod responses_replay;
pub mod security;
pub(crate) mod server;
pub mod session;
#[cfg(test)]
mod session_identity_tests;
pub use varyai_protocol_transforms::sse;
pub(crate) mod switch_lock;
pub(crate) mod system_proxy;
pub mod thinking_budget_rectifier;
pub mod thinking_optimizer;
pub mod thinking_rectifier;
#[cfg(test)]
mod tls_compat_tests;
pub use varyai_protocol_transforms::tool_media;
pub mod tool_observation;
pub(crate) mod trae;
pub(crate) mod types;
mod upstream_tls;
pub mod usage;
pub(crate) mod workbuddy;

// 公开导出给外部使用（commands, services等模块需要）
#[allow(unused_imports)]
pub use circuit_breaker::{
    CircuitBreaker, CircuitBreakerConfig, CircuitBreakerStats, CircuitState,
};
#[allow(unused_imports)]
pub use error::ProxyError;
#[allow(unused_imports)]
pub use provider_router::ProviderRouter;
#[allow(unused_imports)]
pub use session::{extract_session_id, SessionIdResult, SessionIdSource};

#[cfg(test)]
mod proxy_panic_guard_tests {
    #[test]
    fn baseline_proxy_production_sources_do_not_unwrap_or_expect() {
        let sources = [
            (
                "json_canonical.rs",
                include_str!("../../crates/varyai-protocol-transforms/src/json_canonical.rs"),
            ),
            ("provider_router.rs", include_str!("provider_router.rs")),
            ("providers/claude.rs", include_str!("providers/claude.rs")),
            ("providers/codex.rs", include_str!("providers/codex.rs")),
            (
                "providers/transform_codex_anthropic.rs",
                include_str!("providers/transform_codex_anthropic.rs"),
            ),
            ("usage/logger.rs", include_str!("usage/logger.rs")),
        ];
        let boundary = "\n#[cfg(test)]\nmod tests {";
        let forbidden = regex::Regex::new(r"\.\s*(?:unwrap|expect)\s*\(").unwrap();
        let mut violations = Vec::new();
        for (path, source) in sources {
            assert_eq!(source.matches(boundary).count(), 1, "{path}: test boundary");
            let (production, _) = source.split_once(boundary).unwrap();
            for call in forbidden.find_iter(production) {
                let line = production[..call.start()]
                    .bytes()
                    .filter(|b| *b == b'\n')
                    .count()
                    + 1;
                violations.push(format!("{path}:{line}"));
            }
        }
        assert!(
            violations.is_empty(),
            "production panic calls ({}): {}",
            violations.len(),
            violations.join(", ")
        );
    }
}
#[allow(unused_imports)]
pub use types::{ProxyConfig, ProxyServerInfo, ProxyStatus};

// 内部模块间共享（供子模块使用）
// 注意：这个导出用于模块内部，编译器可能警告未使用但实际被子模块使用
#[allow(unused_imports)]
pub(crate) use types::*;
pub(crate) mod intent;
pub(crate) mod pi;

#[cfg(test)]
mod protocol_matrix_tests;
#[cfg(test)]
mod request_body_limit_tests;

pub(crate) mod connections;

/// Collects a local client request body without imposing a proxy-side byte limit.
pub(crate) async fn read_request_body(body: axum::body::Body) -> Result<bytes::Bytes, axum::Error> {
    use http_body_util::BodyExt;
    body.collect().await.map(|collected| collected.to_bytes())
}

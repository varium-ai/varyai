//! 请求上下文模块
//!
//! 提供请求生命周期的上下文管理，封装通用初始化逻辑

use crate::app_config::AppType;
use crate::provider::Provider;
use crate::proxy::{
    extract_session_id,
    forwarder::RequestForwarder,
    server::ProxyState,
    types::{AppProxyConfig, CopilotOptimizerConfig, OptimizerConfig, RectifierConfig},
    ProxyError,
};
use axum::http::HeaderMap;
use std::time::Instant;

/// Internal call-site classification; request headers never select ingress.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RequestIngress {
    Direct,
    Gateway,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RestorationOperation {
    Responses,
    ResponsesCompact,
    ChatCompletions,
    Messages,
    GenerateContent,
    StreamGenerateContent,
    Unsupported,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RestorationFraming {
    Json,
    Sse,
    Unsupported,
}

/// Trusted handler-owned scope, separate from application and actual upstream identity.
#[derive(Clone, Copy)]
pub struct RestorationRouteScope {
    pub client: super::protocol_bridge::Protocol,
    pub ingress: RequestIngress,
    pub operation: RestorationOperation,
    pub framing: RestorationFraming,
}

impl RestorationRouteScope {
    pub fn new(
        client: super::protocol_bridge::Protocol,
        ingress: RequestIngress,
        operation: RestorationOperation,
        framing: RestorationFraming,
    ) -> Self {
        Self {
            client,
            ingress,
            operation,
            framing,
        }
    }

    pub fn json_endpoint(
        client: super::protocol_bridge::Protocol,
        ingress: RequestIngress,
        operation: RestorationOperation,
        body: &serde_json::Value,
    ) -> Self {
        Self::new(
            client,
            ingress,
            operation,
            if body.get("stream").and_then(serde_json::Value::as_bool) == Some(true) {
                RestorationFraming::Sse
            } else {
                RestorationFraming::Json
            },
        )
    }

    pub fn gemini_endpoint(
        ingress: RequestIngress,
        method: &axum::http::Method,
        uri: &axum::http::Uri,
    ) -> Self {
        let unsupported = Self::new(
            super::protocol_bridge::Protocol::Gemini,
            ingress,
            RestorationOperation::Unsupported,
            RestorationFraming::Unsupported,
        );
        if method != axum::http::Method::POST {
            return unsupported;
        }
        let model_and_operation = [
            "/v1beta/models/",
            "/gemini/v1beta/models/",
            "/gemini/v1/models/",
        ]
        .into_iter()
        .find_map(|prefix| uri.path().strip_prefix(prefix));
        let Some((model, operation)) = model_and_operation.and_then(|path| path.split_once(':'))
        else {
            return unsupported;
        };
        if model.is_empty()
            || model
                .split('/')
                .any(|segment| segment.is_empty() || segment == "." || segment == "..")
        {
            return unsupported;
        }
        // Keep bare alt keys visible so malformed duplicates cannot select SSE.
        let mut alt = uri
            .query()
            .into_iter()
            .flat_map(|query| query.split('&'))
            .map(|pair| pair.split_once('=').unwrap_or((pair, "")))
            .filter(|(key, _)| *key == "alt")
            .map(|(_, value)| value);
        let alt_value = alt.next();
        let single_alt = alt.next().is_none();
        let (operation, framing) = match operation {
            "generateContent" => (
                RestorationOperation::GenerateContent,
                if single_alt && matches!(alt_value, None | Some("json")) {
                    RestorationFraming::Json
                } else {
                    RestorationFraming::Unsupported
                },
            ),
            "streamGenerateContent" => (
                RestorationOperation::StreamGenerateContent,
                if single_alt && alt_value == Some("sse") {
                    RestorationFraming::Sse
                } else {
                    RestorationFraming::Unsupported
                },
            ),
            _ => return unsupported,
        };
        Self::new(
            super::protocol_bridge::Protocol::Gemini,
            ingress,
            operation,
            framing,
        )
    }
}

/// 流式超时配置
#[derive(Debug, Clone, Copy)]
pub struct StreamingTimeoutConfig {
    /// 首字节超时（秒），0 表示禁用
    pub first_byte_timeout: u64,
    /// 静默期超时（秒），0 表示禁用
    pub idle_timeout: u64,
}

/// 请求上下文
///
/// 贯穿整个请求生命周期，包含：
/// - 计时信息
/// - 应用级代理配置（per-app）
/// - 选中的 Provider 列表（用于故障转移）
/// - 请求模型名称
/// - 日志标签
/// - Session ID（用于日志关联）
pub struct RequestContext {
    pub usage_scope: Option<crate::services::usage_scope::UsageScope>,
    /// Original client session for observations; never an internal routing affinity.
    pub tool_session_id: Option<String>,
    pub converted_output: bool,
    /// Bounded, validated tool schema references from this request only.
    pub tool_schemas: std::sync::Arc<Vec<crate::proxy::tool_observation::channel::ToolSchemaRef>>,
    /// 请求开始时间
    pub start_time: Instant,
    /// 应用级代理配置（per-app，包含重试次数和超时配置）
    pub app_config: AppProxyConfig,
    /// 选中的 Provider（故障转移链的第一个）
    pub provider: Provider,
    /// 完整的 Provider 列表（用于故障转移）
    providers: Vec<Provider>,
    /// 请求开始时的"当前供应商"（用于判断是否需要同步 UI/托盘）
    ///
    /// 这里使用本地 settings 的设备级 current provider。
    /// 代理模式下如果实际使用的 provider 与此不一致，会触发切换以确保 UI 始终准确。
    pub current_provider_id: String,
    /// 请求中的模型名称
    pub request_model: String,
    /// 实际发往上游的模型名（路由接管/模型映射后的真值，forward 成功后回填）。
    ///
    /// usage 归因的兜底顺序：上游响应回显 → outbound_model → request_model。
    /// 不能直接用 request_model 兜底：接管场景下它是映射前的客户端别名。
    pub outbound_model: Option<String>,
    /// 日志标签（如 "Claude"、"Codex"、"Gemini"）
    pub tag: &'static str,
    /// 应用类型字符串（如 "claude"、"codex"、"gemini"）
    pub app_type_str: &'static str,
    /// 应用类型（预留，目前通过 app_type_str 使用）
    #[allow(dead_code)]
    pub app_type: AppType,
    /// Session ID（从客户端请求提取或新生成）
    pub session_id: String,
    usage_history_id: Option<String>,
    /// Session ID 是否由客户端提供。生成的 UUID 不能作为上游缓存 key，否则每个请求都会换 key。
    pub session_client_provided: bool,
    /// 整流器配置
    pub rectifier_config: RectifierConfig,
    /// 优化器配置
    pub optimizer_config: OptimizerConfig,
    /// Copilot 优化器配置
    pub copilot_optimizer_config: CopilotOptimizerConfig,
}

impl RequestContext {
    /// 创建请求上下文
    ///
    /// # Arguments
    /// * `state` - 代理服务器状态
    /// * `body` - 请求体 JSON
    /// * `headers` - 请求头（用于提取 Session ID）
    /// * `app_type` - 应用类型
    /// * `tag` - 日志标签
    /// * `app_type_str` - 应用类型字符串
    ///
    /// # Errors
    /// 返回 `ProxyError` 如果 Provider 选择失败
    pub async fn new(
        state: &ProxyState,
        body: &serde_json::Value,
        headers: &HeaderMap,
        app_type: AppType,
        tag: &'static str,
        app_type_str: &'static str,
        dlp_request: Option<&super::security::http_restoration::DlpHttpRequest>,
    ) -> Result<Self, ProxyError> {
        let start_time = Instant::now();

        // 从数据库读取应用级代理配置（per-app）
        let app_config = state
            .db
            .get_proxy_config_for_app(app_type_str)
            .await
            .map_err(|e| ProxyError::DatabaseError(e.to_string()))?;

        // 从数据库读取整流器配置
        let rectifier_config = state.db.get_rectifier_config().unwrap_or_default();
        let optimizer_config = state.db.get_optimizer_config().unwrap_or_default();
        let copilot_optimizer_config = state.db.get_copilot_optimizer_config().unwrap_or_default();

        let current_provider_id =
            crate::settings::get_current_provider(&app_type).unwrap_or_default();

        // 从请求体提取模型名称
        let request_model = body
            .get("model")
            .and_then(|m| m.as_str())
            .unwrap_or("unknown")
            .to_string();

        // 提取 Session ID
        let session_result = extract_session_id(headers, body, app_type_str);
        let session_id = session_result.session_id.clone();

        if dlp_request.is_none() {
            log::debug!(
                "[{}] Session ID: {} (from {:?}, client_provided: {})",
                tag,
                session_id,
                session_result.source,
                session_result.client_provided
            );
        }

        // 使用共享的 ProviderRouter 选择 Provider（熔断器状态跨请求保持）
        // 注意：只在这里调用一次，结果传递给 forwarder，避免重复消耗 HalfOpen 名额
        let providers = state
            .provider_router
            .select_providers(app_type_str)
            .await
            .map_err(|e| match e {
                crate::error::AppError::AllProvidersCircuitOpen => {
                    ProxyError::AllProvidersCircuitOpen
                }
                crate::error::AppError::NoProvidersConfigured => ProxyError::NoProvidersConfigured,
                _ => ProxyError::DatabaseError(e.to_string()),
            })?;

        let provider = providers
            .first()
            .cloned()
            .ok_or(ProxyError::NoAvailableProvider)?;

        if dlp_request.is_none() {
            log::debug!(
                "[{}] Provider: {}, model: {}, failover chain: {} providers, session: {}",
                tag,
                provider.name,
                request_model,
                providers.len(),
                session_id
            );
        }

        let tool_schemas = if crate::services::tool_risk::runtime::collection_enabled() {
            crate::proxy::tool_observation::mount::collect_tool_schemas(body, app_type_str)
        } else {
            std::sync::Arc::new(Vec::new())
        };

        Ok(Self {
            usage_scope: crate::services::usage_scope::UsageScope::request(
                app_type_str,
                headers,
                body,
            ),
            tool_session_id: session_result.client_provided.then(|| session_id.clone()),
            converted_output: false,
            tool_schemas,
            start_time,
            app_config,
            provider,
            providers,
            current_provider_id,
            request_model,
            outbound_model: None,
            tag,
            app_type_str,
            app_type,
            session_id,
            usage_history_id: state.intent_runtime.traces.accounting_history_id(
                app_type_str,
                headers,
                body,
            ),
            session_client_provided: session_result.client_provided,
            rectifier_config,
            optimizer_config,
            copilot_optimizer_config,
        })
    }
    /// A routed target is already selected. Never resolve native suppliers or
    /// mutate their current selection while finalizing its owned response.
    pub fn for_routed_target(
        provider: Provider,
        app: AppType,
        actor: &'static str,
        body: &serde_json::Value,
        session: Option<&str>,
    ) -> Self {
        Self {
            usage_scope: None,
            tool_session_id: None,
            converted_output: false,
            tool_schemas: crate::proxy::tool_observation::mount::collect_tool_schemas(body, actor),
            start_time: Instant::now(),
            app_config: AppProxyConfig {
                app_type: actor.into(),
                enabled: true,
                auto_failover_enabled: false,
                max_retries: 0,
                streaming_first_byte_timeout: 0,
                streaming_idle_timeout: 0,
                non_streaming_timeout: 0,
                circuit_failure_threshold: 5,
                circuit_success_threshold: 2,
                circuit_timeout_seconds: 60,
                circuit_error_rate_threshold: 0.5,
                circuit_min_requests: 10,
            },
            providers: vec![provider.clone()],
            current_provider_id: provider.id.clone(),
            provider,
            request_model: body["model"].as_str().unwrap_or("unknown").into(),
            outbound_model: None,
            tag: "Routing",
            app_type_str: actor,
            app_type: app,
            session_id: session.unwrap_or_default().into(),
            usage_history_id: None,
            session_client_provided: session.is_some(),
            rectifier_config: RectifierConfig::default(),
            optimizer_config: OptimizerConfig::default(),
            copilot_optimizer_config: CopilotOptimizerConfig::default(),
        }
    }

    #[cfg(test)]
    pub(super) fn for_tool_risk_test(body: &serde_json::Value) -> Self {
        Self {
            usage_scope: None,
            tool_session_id: None,
            converted_output: false,
            tool_schemas: crate::proxy::tool_observation::mount::collect_tool_schemas(
                body, "codex",
            ),
            start_time: Instant::now(),
            app_config: AppProxyConfig {
                app_type: "codex".into(),
                enabled: true,
                auto_failover_enabled: false,
                max_retries: 0,
                streaming_first_byte_timeout: 0,
                streaming_idle_timeout: 0,
                non_streaming_timeout: 0,
                circuit_failure_threshold: 5,
                circuit_success_threshold: 2,
                circuit_timeout_seconds: 60,
                circuit_error_rate_threshold: 0.5,
                circuit_min_requests: 10,
            },
            provider: Provider::with_id(
                "test".into(),
                "DeepSeek test".into(),
                serde_json::json!({}),
                None,
            ),
            providers: Vec::new(),
            current_provider_id: "test".into(),
            request_model: "deepseek-test".into(),
            outbound_model: None,
            tag: "Codex",
            app_type_str: "codex",
            app_type: AppType::Codex,
            session_id: "test-session".into(),
            usage_history_id: None,
            session_client_provided: false,
            rectifier_config: RectifierConfig::default(),
            optimizer_config: OptimizerConfig::default(),
            copilot_optimizer_config: CopilotOptimizerConfig::default(),
        }
    }

    /// Persist the checked history key without changing forwarding or audit identity.
    pub(super) fn usage_session_id(&self) -> String {
        self.usage_history_id
            .as_ref()
            .unwrap_or(&self.session_id)
            .clone()
    }

    /// 从 URI 提取模型名称（Gemini 专用）
    ///
    /// Gemini API 的模型名称在 URI 中，格式如：
    /// `/v1beta/models/gemini-pro:generateContent`
    pub fn with_model_from_uri(mut self, uri: &axum::http::Uri) -> Self {
        // 用 path() 而不是 path_and_query()：模型名必须从路径段中解析，
        // 否则 GET /v1beta/models/<id>?key=... 会把 query 拼到 request_model 上。
        let endpoint = uri.path();

        self.request_model =
            extract_gemini_model_from_path(endpoint).unwrap_or_else(|| "unknown".to_string());

        self
    }

    /// 创建 RequestForwarder
    ///
    /// 使用共享的 ProviderRouter，确保熔断器状态跨请求保持
    ///
    /// 配置生效规则：
    /// - 故障转移开启：超时配置正常生效（0 表示禁用超时）
    /// - 故障转移关闭：超时配置不生效（全部传入 0）
    pub fn create_forwarder(&self, state: &ProxyState) -> RequestForwarder {
        let (non_streaming_timeout, first_byte_timeout, idle_timeout) =
            if self.app_config.auto_failover_enabled {
                // 故障转移开启：使用配置的值（0 = 禁用超时）
                (
                    self.app_config.non_streaming_timeout as u64,
                    self.app_config.streaming_first_byte_timeout as u64,
                    self.app_config.streaming_idle_timeout as u64,
                )
            } else {
                // 故障转移关闭：不启用超时配置
                log::debug!(
                    "[{}] Failover disabled, timeout configs are bypassed",
                    self.tag
                );
                (0, 0, 0)
            };

        // 故障转移关闭时强制 max_retries=0（仅尝试 1 个 provider），与「不超时 + 不切换」语义一致。
        let max_retries = if self.app_config.auto_failover_enabled {
            self.app_config.max_retries
        } else {
            0
        };

        RequestForwarder::new(
            state.provider_router.clone(),
            non_streaming_timeout,
            state.status.clone(),
            state.current_providers.clone(),
            state.gemini_shadow.clone(),
            state.codex_chat_history.clone(),
            state.failover_manager.clone(),
            state.app_handle.clone(),
            self.current_provider_id.clone(),
            self.session_id.clone(),
            self.session_client_provided,
            first_byte_timeout,
            idle_timeout,
            self.rectifier_config.clone(),
            self.optimizer_config.clone(),
            self.copilot_optimizer_config.clone(),
            max_retries,
        )
    }

    /// 获取 Provider 列表（用于故障转移）
    ///
    /// 返回在创建上下文时已选择的 providers，避免重复调用 select_providers()
    pub fn get_providers(&self) -> Vec<Provider> {
        self.providers.clone()
    }

    /// 计算请求延迟（毫秒）
    #[inline]
    pub fn latency_ms(&self) -> u64 {
        self.start_time.elapsed().as_millis() as u64
    }

    /// 获取流式超时配置
    ///
    /// 配置生效规则：
    /// - 故障转移开启：返回配置的值（0 表示禁用超时检查）
    /// - 故障转移关闭：返回 0（禁用超时检查）
    #[inline]
    pub fn streaming_timeout_config(&self) -> StreamingTimeoutConfig {
        if self.app_config.auto_failover_enabled {
            // 故障转移开启：使用配置的值（0 = 禁用超时）
            StreamingTimeoutConfig {
                first_byte_timeout: self.app_config.streaming_first_byte_timeout as u64,
                idle_timeout: self.app_config.streaming_idle_timeout as u64,
            }
        } else {
            // 故障转移关闭：禁用流式超时检查
            StreamingTimeoutConfig {
                first_byte_timeout: 0,
                idle_timeout: 0,
            }
        }
    }
}

/// Pull the Gemini model name out of an API path.
///
/// Accepts forms like `/v1beta/models/gemini-pro:generateContent`,
/// `/v1/models/gemini-1.5-flash`, `gemini/v1beta/models/<model>:streamGenerateContent`.
/// Returns `None` when no `models/<name>` segment is present.
pub fn extract_gemini_model_from_path(endpoint: &str) -> Option<String> {
    let segments: Vec<&str> = endpoint.split('/').collect();
    segments
        .iter()
        .position(|s| *s == "models")
        .and_then(|i| segments.get(i + 1).copied())
        // 防御性裁剪：即便调用方传入带 ? 或 :action 的字符串，也只保留 model id 本身
        .map(|s| s.split('?').next().unwrap_or(s))
        .map(|s| s.split(':').next().unwrap_or(s))
        .filter(|s| !s.is_empty())
        .map(|s| s.to_string())
}

#[cfg(test)]
mod tests {
    use super::extract_gemini_model_from_path;

    #[test]
    fn extract_model_with_action() {
        assert_eq!(
            extract_gemini_model_from_path("/v1beta/models/gemini-pro:generateContent").as_deref(),
            Some("gemini-pro"),
        );
    }

    #[test]
    fn extract_model_with_dotted_version() {
        assert_eq!(
            extract_gemini_model_from_path("/v1beta/models/gemini-1.5-flash:streamGenerateContent")
                .as_deref(),
            Some("gemini-1.5-flash"),
        );
    }

    #[test]
    fn extract_model_without_action() {
        assert_eq!(
            extract_gemini_model_from_path("/v1/models/gemini-1.5-pro").as_deref(),
            Some("gemini-1.5-pro"),
        );
    }

    #[test]
    fn extract_model_with_proxy_prefix() {
        assert_eq!(
            extract_gemini_model_from_path("/gemini/v1beta/models/gemini-2.0-flash:countTokens")
                .as_deref(),
            Some("gemini-2.0-flash"),
        );
    }

    #[test]
    fn extract_model_with_query_string() {
        assert_eq!(
            extract_gemini_model_from_path("/v1beta/models/gemini-pro:generateContent?key=abc")
                .as_deref(),
            Some("gemini-pro"),
        );
    }

    #[test]
    fn extract_model_missing_segment() {
        assert_eq!(extract_gemini_model_from_path("/v1beta/operations"), None);
    }

    #[test]
    fn extract_model_trailing_models_segment() {
        // `/v1beta/models` (list endpoint) has no following segment → None.
        assert_eq!(extract_gemini_model_from_path("/v1beta/models"), None);
    }

    #[test]
    fn extract_model_get_with_query_only() {
        // GET /v1beta/models/<id>?key=... 无 action verb，仅靠 ':' 拆分会把 query 带进 model 名。
        // 修复后应该把 query 剥掉。
        assert_eq!(
            extract_gemini_model_from_path("/v1beta/models/gemini-pro?key=abc").as_deref(),
            Some("gemini-pro"),
        );
    }

    #[test]
    fn extract_model_get_with_proxy_prefix_and_query() {
        assert_eq!(
            extract_gemini_model_from_path("/gemini/v1beta/models/gemini-2.0-flash?key=abc")
                .as_deref(),
            Some("gemini-2.0-flash"),
        );
    }
}

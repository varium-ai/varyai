//! Bounded side-channel usage parsing; accounting never stalls forwarding.
use super::super::usage::{logger::UsageLogger, parser::TokenUsage};
use crate::database::Database;
use serde_json::{json, Value};
use std::sync::{Arc, Mutex, OnceLock};
pub struct Collector {
    protocol: crate::services::pi_routing::catalog::Protocol,
    pub observed: bool,
    buffer: String,
    remainder: Vec<u8>,
    pub usage: TokenUsage,
}
impl Collector {
    pub fn new(protocol: crate::services::pi_routing::catalog::Protocol) -> Self {
        Self {
            protocol,
            observed: false,
            buffer: String::new(),
            remainder: Vec::new(),
            usage: Default::default(),
        }
    }
    pub fn push(&mut self, bytes: &[u8]) {
        if self.buffer.len().saturating_add(bytes.len()) > 1024 * 1024 {
            self.buffer.clear();
            self.remainder.clear();
            return;
        }
        super::super::sse::append_utf8_safe(&mut self.buffer, &mut self.remainder, bytes);
        while let Some(block) = super::super::sse::take_sse_block(&mut self.buffer) {
            let data = block
                .lines()
                .filter_map(|l| super::super::sse::strip_sse_field(l, "data"))
                .collect::<Vec<_>>()
                .join("\n");
            if let Ok(value) = serde_json::from_str::<Value>(&data) {
                self.observe(value);
            }
        }
    }
    pub fn finish(&mut self) {
        if let Ok(value) = serde_json::from_str::<Value>(&self.buffer) {
            self.observe(value);
        }
        self.buffer.clear();
    }
    fn observe(&mut self, mut value: Value) {
        if let Some(body) = value.get("body").and_then(Value::as_str) {
            if let Ok(decoded) = serde_json::from_str(body) {
                value = decoded;
            }
        }
        let value = value
            .get("response")
            .or_else(|| value.get("message"))
            .unwrap_or(&value);
        use crate::services::pi_routing::catalog::Protocol;
        let anthropic = self.protocol == Protocol::Anthropic;
        let mut parsed = match self.protocol {
            Protocol::Anthropic => TokenUsage::from_claude_response(value),
            Protocol::Gemini => TokenUsage::from_gemini_response(value),
            _ => TokenUsage::from_codex_response_auto(value),
        };
        if !anthropic {
            if let Some(usage) = &mut parsed {
                usage.input_tokens = usage.input_tokens.saturating_sub(usage.cache_read_tokens);
            }
        }
        if parsed.is_none() && value["usage"]["output_tokens"].is_u64() {
            parsed = TokenUsage::from_claude_response(
                &json!({"usage":{"input_tokens":0,"output_tokens":value["usage"]["output_tokens"]}}),
            );
        }
        if let Some(parsed) = parsed {
            self.observed = true;
            self.usage.input_tokens = self.usage.input_tokens.max(parsed.input_tokens);
            self.usage.output_tokens = self.usage.output_tokens.max(parsed.output_tokens);
            self.usage.cache_read_tokens =
                self.usage.cache_read_tokens.max(parsed.cache_read_tokens);
            self.usage.cache_creation_tokens = self
                .usage
                .cache_creation_tokens
                .max(parsed.cache_creation_tokens);
            if parsed.model.is_some() {
                self.usage.model = parsed.model;
            }
            if parsed.message_id.is_some() {
                self.usage.message_id = parsed.message_id;
            }
        }
    }
}
pub struct Job {
    pub scope: Option<crate::services::usage_scope::UsageScope>,
    pub app_type: &'static str,
    pub db: Arc<Database>,
    pub request_id: String,
    pub provider_id: String,
    pub request_model: String,
    pub session_id: Option<String>,
    pub usage: TokenUsage,
    pub latency_ms: u64,
    pub status: u16,
    pub streaming: bool,
    pub error_message: Option<String>,
    pub classification: Option<super::super::usage::logger::Classification>,
}
static SENDER: OnceLock<Mutex<Option<tokio::sync::mpsc::Sender<Job>>>> = OnceLock::new();
pub fn emit(job: Job) {
    let Ok(mut slot) = SENDER.get_or_init(|| Mutex::new(None)).lock() else {
        log::warn!("[Pi] stage=usage_queue category=locked");
        return;
    };
    if slot.as_ref().is_none_or(|tx| tx.is_closed()) {
        *slot = start_worker();
    }
    if slot
        .as_ref()
        .is_none_or(|sender| sender.try_send(job).is_err())
    {
        log::warn!("[Pi] stage=usage_queue category=unavailable");
    }
}

fn start_worker() -> Option<tokio::sync::mpsc::Sender<Job>> {
    let (tx, mut rx) = tokio::sync::mpsc::channel::<Job>(1000);
    std::thread::Builder::new()
        .name("pi-usage".into())
        .spawn(move || {
            while let Some(job) = rx.blocking_recv() {
                let logger = UsageLogger::new(&job.db)
                    .with_classification(job.classification)
                    .with_scope(job.scope);
                let model = job
                    .usage
                    .model
                    .clone()
                    .unwrap_or_else(|| job.request_model.clone());
                let id = job.request_id;
                if let Some(error_message) = job
                    .error_message
                    .as_ref()
                    .filter(|_| !job.usage.has_billable_tokens())
                {
                    if logger
                        .log_error_with_request_model(
                            id,
                            job.provider_id,
                            job.app_type.into(),
                            model,
                            job.request_model,
                            job.status,
                            error_message.clone(),
                            job.latency_ms,
                            job.streaming,
                            job.session_id,
                            Some(job.app_type.into()),
                        )
                        .is_err()
                    {
                        log::warn!("[Pi] stage=usage_write category=failed");
                    }
                    continue;
                }
                let (multiplier, source) = futures::executor::block_on(
                    logger.resolve_pricing_config(&job.provider_id, job.app_type),
                );
                let pricing_model = if source == crate::database::PRICING_SOURCE_REQUEST {
                    job.request_model.clone()
                } else {
                    model.clone()
                };
                if logger
                    .with_stream_error(job.error_message)
                    .log_with_calculation(
                        id,
                        job.provider_id,
                        job.app_type.into(),
                        model.clone(),
                        job.request_model,
                        pricing_model,
                        job.usage,
                        multiplier,
                        job.latency_ms,
                        None,
                        job.status,
                        job.session_id,
                        Some(job.app_type.into()),
                        job.streaming,
                    )
                    .is_err()
                {
                    log::warn!("[Pi] stage=usage_write category=failed");
                }
            }
        })
        .ok()?;
    Some(tx)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::services::pi_routing::catalog::Protocol;
    #[test]
    fn pi_usage_worker_survives_the_runtime_that_created_it(
    ) -> Result<(), Box<dyn std::error::Error>> {
        let db = Arc::new(Database::memory()?);
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()?;
        let sender = runtime
            .block_on(async { start_worker() })
            .ok_or("pi usage worker did not start")?;
        drop(runtime);
        sender
            .try_send(Job {
                scope: None,
                classification: None,
                app_type: "intent_classifier",
                db: db.clone(),
                request_id: "pi-usage-survival-1".into(),
                provider_id: "synthetic-provider".into(),
                request_model: "synthetic-model".into(),
                session_id: None,
                usage: TokenUsage {
                    input_tokens: 11,
                    output_tokens: 4,
                    ..Default::default()
                },
                latency_ms: 1,
                status: 200,
                streaming: false,
                error_message: None,
            })
            .map_err(|_| "pi usage worker stopped with its creator runtime")?;
        emit(Job {
            scope: None,
            classification: None,
            app_type: "intent_classifier",
            db: db.clone(),
            request_id: "pi-usage-survival-2".into(),
            provider_id: "synthetic-provider".into(),
            request_model: "synthetic-model".into(),
            session_id: None,
            usage: TokenUsage {
                input_tokens: 5,
                output_tokens: 2,
                ..Default::default()
            },
            latency_ms: 1,
            status: 200,
            streaming: false,
            error_message: None,
        });
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
        loop {
            let summary =
                db.get_usage_summary(None, None, Some("intent_classifier"), None, None)?;
            if summary.total_requests == 2 {
                assert_eq!(summary.total_input_tokens, 16);
                assert_eq!(summary.total_output_tokens, 6);
                break;
            }
            if std::time::Instant::now() >= deadline {
                return Err("pi usage was not persisted after creator runtime shutdown".into());
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        Ok(())
    }
    #[test]
    fn pi_usage_keeps_cache_and_fresh_input_separate_across_protocols() {
        for (protocol, frame) in [
            (
                Protocol::Chat,
                r#"{"model":"chat","usage":{"prompt_tokens":100,"completion_tokens":7,"prompt_tokens_details":{"cached_tokens":30}}}"#,
            ),
            (
                Protocol::Responses,
                r#"{"type":"response.completed","response":{"model":"responses","usage":{"input_tokens":100,"output_tokens":7,"input_tokens_details":{"cached_tokens":30}}}}"#,
            ),
            (
                Protocol::Gemini,
                r#"{"usageMetadata":{"promptTokenCount":100,"totalTokenCount":107,"cachedContentTokenCount":30}}"#,
            ),
            (
                Protocol::Anthropic,
                r#"{"type":"message","usage":{"input_tokens":70,"output_tokens":7,"cache_read_input_tokens":30}}"#,
            ),
        ] {
            let mut c = Collector::new(protocol);
            let sse = format!("data: {frame}\n\n");
            for bytes in sse.as_bytes().chunks(3) {
                c.push(bytes);
            }
            c.finish();
            assert!(c.observed);
            assert_eq!(c.usage.input_tokens, 70);
            assert_eq!(c.usage.output_tokens, 7);
            assert_eq!(c.usage.cache_read_tokens, 30);
        }
        let mut c = Collector::new(Protocol::Anthropic);
        c.push(b"data: {\"type\":\"message_start\",\"message\":{\"usage\":{\"input_tokens\":70,\"output_tokens\":0}}}\n\n");
        c.push(b"data: {\"type\":\"message_delta\",\"usage\":{\"output_tokens\":7}}\n\n");
        assert_eq!(c.usage.input_tokens, 70);
        assert_eq!(c.usage.output_tokens, 7);
        let mut missing = Collector::new(Protocol::Chat);
        missing.push(b"data: [DONE]\n\n");
        missing.finish();
        assert!(
            !missing.observed,
            "missing usage must not become a zero-usage record"
        );
    }
}

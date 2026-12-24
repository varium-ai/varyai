//! Only fixed categories cross from a streamed response into persistent accounting.
use crate::proxy::security::restore_diagnostics::RestoreStage;
use serde_json::Value;
use std::sync::{Arc, OnceLock};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct StreamFailure {
    pub status: u16,
    category: &'static str,
}

// A provider can return any code, including our own generic client-facing code.
// Only a local verifier can set this attempt-scoped signal.
pub(crate) type LocalFailure = Arc<OnceLock<StreamFailure>>;

impl StreamFailure {
    fn new(status: u16, category: &'static str) -> Self {
        Self { status, category }
    }

    pub fn summary(self, initial_status: u16) -> String {
        format!("stream:{}:http={initial_status}", self.category)
    }

    pub fn local(stage: RestoreStage) -> Self {
        match stage {
            RestoreStage::SseRead | RestoreStage::SseEof => Self::interrupted(),
            RestoreStage::SseFrame | RestoreStage::SseEvent => {
                Self::new(502, "invalid_stream_event")
            }
            RestoreStage::CompletionEvidence | RestoreStage::SseSnapshot => {
                Self::new(502, "response_unverified")
            }
            _ => Self::new(500, "dlp_restore_failed"),
        }
    }

    pub fn interrupted() -> Self {
        Self::new(502, "stream_interrupted")
    }

    pub fn upstream(value: &Value) -> Self {
        let response = value.get("response").unwrap_or(value);
        let error = response
            .get("error")
            .filter(|e| e.is_object())
            .or_else(|| value.get("error").filter(|e| e.is_object()))
            .or_else(|| (value["type"] == "error").then_some(value));
        if let Some(error) = error {
            for key in ["code", "type", "status"] {
                let Some(code) = error[key].as_str() else {
                    continue;
                };
                let failure = match code {
                    "context_length_exceeded" | "context_window_exceeded" | "prompt_too_long" => {
                        Self::new(400, "context_length_exceeded")
                    }
                    "insufficient_quota" | "billing_hard_limit_reached" => {
                        Self::new(429, "insufficient_quota")
                    }
                    "rate_limit_exceeded" | "rate_limit_error" | "RESOURCE_EXHAUSTED" => {
                        Self::new(429, "rate_limit_exceeded")
                    }
                    "overloaded_error" | "server_overloaded" | "UNAVAILABLE" => {
                        Self::new(503, "overloaded")
                    }
                    "invalid_api_key" | "authentication_error" | "UNAUTHENTICATED" => {
                        Self::new(401, "authentication_failed")
                    }
                    "permission_error" | "PERMISSION_DENIED" => Self::new(403, "permission_denied"),
                    "model_not_found" => Self::new(404, "model_not_found"),
                    "invalid_request_error" | "INVALID_ARGUMENT" => {
                        Self::new(400, "invalid_request")
                    }
                    "server_error" | "api_error" | "INTERNAL" => Self::new(500, "upstream_error"),
                    _ => continue,
                };
                return failure;
            }
            if let Some(status @ 400..=599) = error["code"].as_u64() {
                return Self::new(status as u16, "upstream_error");
            }
        }
        if value["type"] == "response.incomplete" || response["status"] == "incomplete" {
            return match response["incomplete_details"]["reason"].as_str() {
                Some("max_output_tokens") => Self::new(422, "max_output_tokens"),
                Some("content_filter") => Self::new(422, "content_filter"),
                _ => Self::new(502, "response_incomplete"),
            };
        }
        Self::new(502, "upstream_error")
    }
}

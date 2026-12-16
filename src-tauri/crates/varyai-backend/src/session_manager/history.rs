//! Re-export shared lightweight history usage and redaction primitives for backend modules.
pub mod usage {
    pub use super::super::history_shared::{
        audit_prefix, model_name, provider_gateway, provider_name, HistoryMetrics,
    };
}

pub mod redactions {
    pub use super::super::history_shared::{
        bosagent_current_input, is_gemini_context, message_key, native_content_key,
        request_turn_for_agent, session_id, settle, Finding,
    };
}

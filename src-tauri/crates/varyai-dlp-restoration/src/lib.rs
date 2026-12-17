//! Pure DLP tokenization, restoration state machines, completion verification,
//! and native protocol adapters (Anthropic, Chat Completions, Gemini).
//!
//! Extracted below `varyai-backend` (above `varyai-dlp-core`, `varyai-dlp-payload`,
//! and `varyai-protocol-bridge`) so the large restoration engine compiles in
//! parallel with backend storage and services without pulling in Tauri, Axum,
//! SQLite, or HTTP client dependencies.

#![allow(dead_code)]

pub use varyai_dlp_core::{
    atomic_update, builtin_rules, extractor, identity, pii, restore_diagnostics, token_error,
    token_format, token_format_diagnostics, types, TokenError,
};
pub use varyai_dlp_payload::{
    completion_evidence, completion_json, completion_tools, history_types, payload_budget,
    payload_buffer, payload_json, payload_metadata, payload_text, snapshot, token_store_owners,
};

pub mod client_error;
pub mod completed_context;
pub mod completion_verifier;
pub mod history_provenance;
#[cfg(any(test, feature = "test-support"))]
pub mod history_test_process;
pub mod host;
pub mod native_driver;
pub mod operation;
pub mod output_text_matching;
pub mod protocol_adapters;
pub mod request_carriers;
pub mod request_plan;
pub mod request_transaction;
pub mod response_restoration;
pub mod restoration_contract;
pub mod restoration_core;
pub mod tokenization;

pub use completed_context::ActualAttemptBinding;
#[cfg(any(test, feature = "test-support"))]
pub use history_provenance::history_allocation_test_support;
pub use operation::{DlpOperationDescriptor, DlpResponsesOperation};
pub use tokenization::{DlpRequestLease, DlpTokenStore};

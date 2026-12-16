//! Pure DLP payload budgeting, guarded JSON/text/metadata containers,
//! completion evidence, and allocation ledger owners.
//!
//! Extracted from `cc_switch_lib::proxy::security` so protocol transforms and
//! security restoration engines compile independently and in parallel.

#![allow(dead_code)]

pub use varyai_dlp_core::{
    atomic_update, builtin_rules, extractor, identity, pii, restore_diagnostics, token_error,
    token_format, token_format_diagnostics, types, TokenError,
};

pub mod completion_evidence;
pub mod completion_json;
pub mod completion_tools;
pub mod history_types;
pub mod payload_budget;
pub mod payload_buffer;
pub mod payload_json;
pub mod payload_metadata;
pub mod payload_text;
pub mod snapshot;
pub mod token_store_owners;

pub mod tokenization {
    pub use varyai_dlp_core::TokenError;
}

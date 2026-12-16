//! Pure DLP core primitives: built-in rules, content identity, request-text
//! extraction, PII scanners, token format/diagnostics, and restore diagnostics.
//!
//! Extracted from `cc_switch_lib` so core DLP types, matchers, and token format
//! helpers compile independently and in parallel with protocol/tool-risk crates.

#![allow(dead_code)]

pub mod atomic_update;
pub mod builtin_rules;
pub mod extractor;
pub mod identity;
pub mod pii;
pub mod restore_diagnostics;
pub mod token_error;
pub mod token_format;
pub mod token_format_diagnostics;
pub mod types;

pub use token_error::TokenError;

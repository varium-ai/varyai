//! Cross-protocol wire IR (`protocol_bridge::ir`, `grok`), Codex/Anthropic/Chat
//! request & SSE transforms, and thinking optimizer helpers.
//!
//! Extracted from `cc_switch_lib::proxy` to compile independently and in parallel
//! without Tauri, SQLite, or HTTP client dependencies.

#![allow(dead_code)]

pub use varyai_protocol_transforms::error::{ProtocolError, ProxyError};
pub use varyai_protocol_transforms::shared_types::{
    ByteStream, CodexChatReasoningConfig, NamespaceLookup, NamespacedName, OptimizerConfig,
    Protocol, StackToolName,
};

pub mod protocol_bridge;
pub mod providers;
pub mod thinking_optimizer;

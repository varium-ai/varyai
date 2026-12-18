//! Standalone native configuration file codecs and readers/writers for local
//! Agents, shared atomic file-I/O primitives, and the core `AppError` type.
//!
//! Separated below `varyai-backend` so Agent config codecs compile in parallel
//! with other core leaf crates and keep `varyai-backend` focused on storage,
//! proxy routing, and service orchestration.

#![allow(dead_code)]

pub mod claude_mcp;
pub mod codex_config;
pub mod codex_rollout;
pub mod codex_state_db;
pub mod error;
pub mod fs_io;
pub mod gemini_config;
pub mod gemini_mcp;
pub mod hermes_config;
pub mod host;
pub mod model_capabilities;
pub mod openclaw_config;
pub mod pi_config;
pub mod qoder_config;
pub mod speed;
pub mod workbuddy_config;

pub use error::AppError;

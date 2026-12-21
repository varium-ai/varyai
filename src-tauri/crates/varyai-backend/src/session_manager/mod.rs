//! Shared session metadata DTOs, access descriptors, and backend-required
//! session providers (`deepseek_harness`, `trae`, `workbuddy`, `utils`).
//!
//! Full session scanning, message loading, deletion, terminal launching, and
//! remaining providers live in `varyai-session-history` and `varyai-ops`.

pub mod access;
pub mod history;
pub mod history_shared;
pub mod providers;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionMeta {
    pub provider_id: String,
    pub session_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(skip)]
    pub has_native_title: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub summary: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub project_dir: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub created_at: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_active_at: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source_path: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub resume_command: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionMessage {
    pub role: String,
    pub content: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ts: Option<i64>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeleteSessionRequest {
    pub provider_id: String,
    pub session_id: String,
    pub source_path: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeleteSessionOutcome {
    pub provider_id: String,
    pub session_id: String,
    pub source_path: String,
    pub success: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

pub fn has_named_sessions(agent: &str) -> bool {
    matches!(
        agent,
        "codex"
            | "zcode"
            | "trae"
            | "trae-intl"
            | "workbuddy"
            | "workbuddy-ai"
            | "claude"
            | "opencode"
            | "openclaw"
            | "hermes"
            | "grokbuild"
            | "pi"
            | "bosagent"
            | "deepseek-harness"
    )
}

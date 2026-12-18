//! Pure request-kind header classification and trace counter DTOs.

use serde::{Deserialize, Serialize};

pub fn request_kind(
    headers: &http::HeaderMap,
    compact: bool,
) -> Option<&'static str> {
    if compact {
        return Some("compact");
    }
    if let Some(marker) = headers
        .get("x-openai-subagent")
        .and_then(|value| value.to_str().ok())
        .filter(|value| !value.is_empty())
    {
        return Some(known_kind(marker).unwrap_or("unknown"));
    }
    if headers
        .get("x-deepseek-harness-compact")
        .and_then(|value| value.to_str().ok())
        .map(str::trim)
        .is_some_and(|value| {
            !value.is_empty()
                && !matches!(
                    value.to_ascii_lowercase().as_str(),
                    "0" | "false" | "no" | "off"
                )
        })
    {
        return Some("compact");
    }
    #[derive(serde::Deserialize)]
    struct Metadata {
        thread_source: Option<String>,
    }
    headers
        .get("x-codex-turn-metadata")
        .filter(|value| value.as_bytes().len() <= 8192)
        .and_then(|value| serde_json::from_slice::<Metadata>(value.as_bytes()).ok())
        .and_then(|metadata| metadata.thread_source)
        .filter(|source| !matches!(source.as_str(), "" | "user" | "subagent"))
        .map(|source| known_kind(&source).unwrap_or("unknown"))
}

pub fn is_side_request(headers: &http::HeaderMap) -> bool {
    matches!(
        request_kind(headers, false),
        Some(
            "thread_title"
                | "thread_title_reconsideration"
                | "title_generation"
                | "title"
                | "thread_description"
                | "thread_summary"
                | "composer_predictions"
        )
    )
}
// Keep only catalog tokens, never arbitrary client metadata or header text.
fn known_kind(marker: &str) -> Option<&'static str> {
    match marker {
        "guardian" => Some("guardian"),
        "auto_review" => Some("auto_review"),
        "guardian_review" => Some("guardian_review"),
        "review" => Some("review"),
        "compact" => Some("compact"),
        "memory_consolidation" => Some("memory_consolidation"),
        "memgen" => Some("memgen"),
        "memory" => Some("memory"),
        "thread_title" => Some("thread_title"),
        "thread_title_reconsideration" => Some("thread_title_reconsideration"),
        "title_generation" => Some("title_generation"),
        "title" => Some("title"),
        "thread_description" => Some("thread_description"),
        "thread_summary" => Some("thread_summary"),
        "composer_predictions" => Some("composer_predictions"),
        "collab_spawn" => Some("collab_spawn"),
        "thread_spawn" => Some("thread_spawn"),
        "agent_job" => Some("agent_job"),
        "luna_reserve" => Some("luna_reserve"),
        "ambient_suggestions" => Some("ambient_suggestions"),
        "ambient_suggestion_safety" => Some("ambient_suggestion_safety"),
        "web_search" => Some("web_search"),
        "vision" => Some("vision"),
        "routing" => Some("routing"),
        "provider_test" => Some("provider_test"),
        "api_detect" => Some("api_detect"),
        "model_list" => Some("model_list"),
        "mcp" => Some("mcp"),
        _ => None,
    }
}

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Counters {
    pub requests: u64,
    pub rerouted: u64,
    pub errors: u64,
}

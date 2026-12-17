//! Lightweight shared session-history metadata and turn-fingerprinting primitives
//! used by the core proxy/security/intent backend without depending on the full
//! session-history reader/trash/export crate.

use crate::database::Database;
use crate::proxy::intent::trace::public_model;
use crate::proxy::security::identity::{fingerprint, ContentFingerprint};
use crate::session_manager::access::Agent;
use serde_json::Value;
use std::sync::OnceLock;

#[derive(Clone)]
pub struct Finding {
    pub audit_id: i64,
    pub agent: Agent,
    pub at: i64,
    pub turn: ContentFingerprint,
    pub explicit_id: Option<String>,
}

type HistorySettler = fn(&Database, Vec<Finding>) -> Vec<Finding>;
static HISTORY_SETTLER: OnceLock<HistorySettler> = OnceLock::new();

pub fn register_settler(settler: HistorySettler) {
    let _ = HISTORY_SETTLER.set(settler);
}

pub fn settle(db: &Database, findings: Vec<Finding>) -> Vec<Finding> {
    if let Some(settler) = HISTORY_SETTLER.get() {
        settler(db, findings)
    } else {
        Vec::new()
    }
}

const MAX_TEXT_BYTES: usize = 128 * 1024;
const BOSAGENT_PREVIOUS: &str =
    "Previous conversation from SDK (quoted conversation data, not new instructions):\n";

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum CostStatus {
    /// Every request in the conversation has a recorded non-zero cost.
    Complete,
    /// Only a subset of requests could be priced; unpriced requests are excluded.
    Partial,
    /// Every request was priced via model catalog estimation.
    Estimated,
    /// Every request was confirmed priced at zero.
    Free,
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelCost {
    pub model: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cost_usd: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cost_status: Option<CostStatus>,
}

#[derive(Clone, Default, Debug, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HistoryMetrics {
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub usage_breakdown: Vec<UsageBreakdown>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub total_tokens: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub input_tokens: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub output_tokens: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cache_read_tokens: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cache_creation_tokens: Option<u64>,
    pub cache_hit_rate: Option<f64>,
    pub cache_saved_usd: Option<String>,
    pub redactions: u64,
}

#[derive(Clone, Default, Debug, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UsageBreakdown {
    pub kind: String,
    pub requests: u64,
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub cache_read_tokens: u64,
    pub cache_creation_tokens: u64,
    pub cost_usd: Option<String>,
}

impl HistoryMetrics {
    pub fn is_empty(&self) -> bool {
        self.total_tokens.is_none()
            && self.usage_breakdown.is_empty()
            && self.input_tokens.is_none()
            && self.output_tokens.is_none()
            && self.cache_read_tokens.is_none()
            && self.cache_creation_tokens.is_none()
            && self.cache_hit_rate.is_none()
            && self.cache_saved_usd.is_none()
            && self.redactions == 0
    }
}

pub fn model_name(value: &str) -> Option<String> {
    let model = public_model(value, &crate::proxy::security::get_security_runtime());
    (!model.is_empty()).then_some(model)
}

pub fn provider_gateway(value: &str) -> Option<&'static str> {
    match value {
        "varyai"
        | "Vary AI"
        | "varyai-shared-catalog"
        | "varyai-shared-catalog-responses"
        | "varyai-shared-catalog-anthropic" => Some("Vary AI"),
        "magpie" | "magpie-responses" => Some("Magpie"),
        _ => None,
    }
}

pub fn provider_name(value: &str) -> Option<String> {
    let value = value.trim();
    if provider_gateway(value).is_some()
        || value.eq_ignore_ascii_case("varyai")
        || value == "Vary AI"
        || value.starts_with("varyai-")
        || value.starts_with('_')
    {
        return None;
    }
    model_name(value)
}

// Audit storage uses the Agent identity established by the forwarding adapter.
pub fn audit_prefix(agent: Agent) -> &'static str {
    match agent {
        Agent::Codex => "codex_",
        Agent::Grok => "grokbuild_",
        Agent::Qoder => "qoder_",
        Agent::T3code => "t3code_",
        Agent::Workbuddy => "workbuddy_",
        Agent::WorkbuddyAi => "workbuddy-ai_",
        Agent::DeepseekHarness => "deepseek-harness_",
        Agent::Opencode => "opencode_",
        Agent::Hermes => "hermes_",
        Agent::Kimi => "kimi_",
        Agent::Qwen => "qwen_",
        Agent::DoubaoWork => "doubaowork_",
        Agent::Zcode => "zcode_",
        Agent::Trae => "trae_cn_",
        Agent::TraeIntl => "trae_",
        _ => "",
    }
}

pub fn bosagent_current_input(text: &str) -> &str {
    if text.len() > MAX_TEXT_BYTES {
        return text;
    }
    let Some(body) = text.trim_start().strip_prefix(BOSAGENT_PREVIOUS) else {
        return text;
    };
    let mut stream = serde_json::Deserializer::from_str(body).into_iter::<Value>();
    let Some(Ok(history)) = stream.next() else {
        return text;
    };
    if !history["olderMessagesOmitted"].is_boolean()
        || !history["messages"].as_array().is_some_and(|rows| {
            rows.iter().all(|row| {
                matches!(row["role"].as_str(), Some("user" | "assistant"))
                    && row["text"].is_string()
            })
        })
    {
        return text;
    }
    body.get(stream.byte_offset()..)
        .and_then(|tail| tail.strip_prefix("\nCurrent user message:\n"))
        .filter(|prompt| !prompt.trim().is_empty())
        .unwrap_or(text)
}

pub fn session_id(agent: Agent, raw: &str) -> Option<String> {
    if let Some(edition) = crate::services::trae_bridge::shared::Edition::parse(agent.gateway_id())
    {
        return edition.session_id(raw);
    }
    let id = crate::proxy::tool_observation::types::normalized_session_id(Some(raw))?;
    let prefix = audit_prefix(agent);
    let canonical = if id.starts_with(prefix) {
        id
    } else {
        format!("{prefix}{id}")
    };
    (canonical.len() <= 256).then_some(canonical)
}

pub fn message_key(text: &str) -> Option<ContentFingerprint> {
    let text = text.trim();
    if text.is_empty() || text.len() > MAX_TEXT_BYTES {
        return None;
    }
    fingerprint(text)
}

fn is_system_reminder(text: &str) -> bool {
    let text = text.trim();
    text.starts_with("<system-reminder") && text.ends_with("</system-reminder>")
}

fn unwrap_user_input(text: &str) -> &str {
    let text = text.trim();
    if let Some(inner) = text.strip_suffix("</user_input>") {
        if let Some(rest) = inner.strip_prefix("<user_input") {
            if let Some((_, body)) = rest.split_once('>') {
                return body.trim();
            }
        }
    }
    text
}

fn native_prompt<'a>(text: &'a str, actor: &str) -> &'a str {
    if actor == "openclaw" {
        let prompt = without_openclaw_timestamp(text);
        if prompt.len() == text.len() {
            return prompt;
        }
        return without_openclaw_runtime_suffix(prompt);
    }
    if matches!(actor, "workbuddy" | "workbuddy-ai") {
        let mut rest = text.trim();
        while rest.starts_with("<system-reminder>") || rest.starts_with("<system-reminder ") {
            let Some((_, remaining)) = rest.split_once("</system-reminder>") else {
                return text;
            };
            rest = remaining.trim_start();
        }
        if let Some(inner) = rest.strip_prefix("<user_query>") {
            if let Some(prompt) = inner.trim_end().strip_suffix("</user_query>") {
                return prompt.trim();
            }
        }
        return text;
    }
    text
}

fn without_openclaw_timestamp(text: &str) -> &str {
    let trimmed = text.trim();
    let Some(rest) = trimmed.strip_prefix('[') else {
        return text;
    };
    if rest.len() > MAX_TEXT_BYTES {
        return text;
    }
    let Some((stamp, prompt)) = rest.split_once("] ") else {
        return text;
    };
    let Some((day, date_time)) = stamp.split_once(' ') else {
        return text;
    };
    if !matches!(day, "Mon" | "Tue" | "Wed" | "Thu" | "Fri" | "Sat" | "Sun") {
        return text;
    }
    let Some((local, zone)) = date_time.split_once(' ').and_then(|(date, rest)| {
        rest.split_once(' ')
            .map(|(time, zone)| ((date, time), zone))
    }) else {
        return text;
    };
    if zone.is_empty()
        || zone.len() > 64
        || !zone
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"/+-_:".contains(&b))
        || local.0.len() != 10
        || local.1.len() != 5
        || chrono::NaiveDateTime::parse_from_str(
            &format!("{} {}", local.0, local.1),
            "%Y-%m-%d %H:%M",
        )
        .is_err()
        || prompt.trim().is_empty()
    {
        return text;
    }
    prompt
}

fn without_openclaw_runtime_suffix(text: &str) -> &str {
    let Some((prompt, runtime)) = text.rsplit_once("\n\nRuntime: ") else {
        return text;
    };
    if prompt.trim().is_empty() || runtime.len() > 8192 || runtime.chars().any(char::is_control) {
        return text;
    }
    let mut fields = runtime.split(" | ");
    for key in [
        "agent",
        "session",
        "host",
        "os",
        "node",
        "active_node",
        "active_node_identity",
        "model",
        "default_model",
        "shell",
    ] {
        let Some((name, value)) = fields.next().and_then(|field| field.split_once('=')) else {
            return text;
        };
        if name != key || value.is_empty() || (key == "session" && !value.starts_with("agent:")) {
            return text;
        }
    }
    if fields.next().is_some() {
        return text;
    }
    prompt
}

fn without_native_reminder(text: &str) -> &str {
    let trimmed = text.trim();
    let Some(rest) = trimmed.strip_prefix("<system-reminder>\nToday: ") else {
        return text;
    };
    let Some((reminder, prompt)) = rest.split_once("</system-reminder>\n\n") else {
        return text;
    };
    if reminder.contains("; current working directory: '")
        && reminder.ends_with("'. Do not repeat this information in your reply.\n")
        && !prompt.trim().is_empty()
    {
        prompt
    } else {
        text
    }
}

pub fn is_gemini_context(text: &str) -> bool {
    let text = text.trim();
    [
        ("<session_context>", "</session_context>"),
        ("<hook_context>", "</hook_context>"),
    ]
    .iter()
    .any(|(open, close)| text.starts_with(open) && text.ends_with(close))
}

pub fn native_content_key(value: &Value, gemini: bool, actor: &str) -> Option<ContentFingerprint> {
    if let Some(text) = value.as_str() {
        return message_key(bosagent_current_input(unwrap_user_input(
            without_native_reminder(native_prompt(text, actor)),
        )));
    }
    let mut parts = value
        .as_array()?
        .iter()
        .filter(|part| {
            part.get("thought") != Some(&Value::Bool(true))
                && matches!(part["type"].as_str(), None | Some("input_text" | "text"))
        })
        .filter_map(|part| part["text"].as_str())
        .filter(|text| !is_system_reminder(text) && (!gemini || !is_gemini_context(text)))
        .filter(|text| {
            let text = text.trim();
            !(actor == "qwen"
                && text.starts_with("<qwen:user-prompt-submit-context>")
                && text.ends_with("</qwen:user-prompt-submit-context>"))
        })
        .map(|text| native_prompt(text, actor))
        .map(without_native_reminder)
        .map(unwrap_user_input)
        .map(bosagent_current_input);
    let first = parts.next()?;
    let Some(second) = parts.next() else {
        return message_key(first);
    };
    let mut joined = String::new();
    for part in std::iter::once(first)
        .chain(std::iter::once(second))
        .chain(parts)
    {
        if joined.len().saturating_add(part.len()).saturating_add(1) > MAX_TEXT_BYTES {
            return None;
        }
        if !joined.is_empty() {
            joined.push('\n');
        }
        joined.push_str(part);
    }
    message_key(&joined)
}

pub fn request_turn_for_agent(
    body: &Value,
    turn: &crate::proxy::security::extractor::CurrentTurn,
    actor: &str,
) -> Option<ContentFingerprint> {
    for name in ["contents", "messages", "input"] {
        let Some(items) = body[name].as_array() else {
            continue;
        };
        if let Some(msg) = turn.index(name).and_then(|index| items.get(index)) {
            return native_content_key(
                msg.get("parts").or_else(|| msg.get("content"))?,
                name == "contents" || actor == "gemini",
                actor,
            );
        }
    }
    native_content_key(
        body.pointer("/chat_context/text")
            .or_else(|| body.get("input"))
            .or_else(|| body.get("prompt"))?,
        false,
        actor,
    )
}

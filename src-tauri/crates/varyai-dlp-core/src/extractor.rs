use serde_json::Value;
use varyai_agent_spec::{AgentId, RuntimeNoticePolicy, SecurityAuditSpec};

/// Historical text still needs inspection/redaction, but must not be reported as
/// a new user action when a client resends its conversation on a later turn.
pub struct CurrentTurn {
    starts: Vec<(&'static str, usize)>,
}

impl CurrentTurn {
    pub fn new(body: &Value) -> Self {
        Self::for_agent(body, "")
    }

    pub fn for_agent(body: &Value, actor: &str) -> Self {
        let policy = AgentId::parse(actor)
            .map(|id| SecurityAuditSpec::default_for(id).runtime_notice_policy)
            .unwrap_or(RuntimeNoticePolicy::None);
        let starts = ["messages", "input", "contents"]
            .into_iter()
            .filter_map(|key| {
                let items = body.get(key)?.as_array()?;
                let mut index = items.iter().rposition(|item| item["role"] == "user")?;
                // Native clients can append user-role notices after the authored prompt.
                if policy != RuntimeNoticePolicy::None {
                    while index > 0
                        && items[index - 1]["role"] == "user"
                        && runtime_notice(&items[index]["content"], policy)
                    {
                        index -= 1;
                    }
                }
                Some((key, index))
            })
            .collect();
        Self { starts }
    }

    pub fn index(&self, root: &str) -> Option<usize> {
        self.starts
            .iter()
            .find(|(key, _)| *key == root)
            .map(|(_, index)| *index)
    }

    pub fn is_historical_item(&self, root: &str, index: usize) -> bool {
        self.starts
            .iter()
            .any(|(key, start)| *key == root && index < *start)
    }

    pub fn is_historical(&self, location: &str) -> bool {
        self.starts.iter().any(|(key, start)| {
            location
                .strip_prefix(key)
                .and_then(|rest| rest.strip_prefix('['))
                .and_then(|rest| rest.split_once(']'))
                .and_then(|(index, _)| index.parse::<usize>().ok())
                .is_some_and(|index| index < *start)
        })
    }
}

fn runtime_notice(content: &Value, policy: RuntimeNoticePolicy) -> bool {
    match policy {
        RuntimeNoticePolicy::None => false,
        RuntimeNoticePolicy::OpenClawContext => openclaw_runtime_context(content),
        RuntimeNoticePolicy::SystemReminder | RuntimeNoticePolicy::DeepSeekHarness => {
            let notice = |text: &str| {
                let text = text.trim();
                (text.starts_with("<system-reminder>") && text.ends_with("</system-reminder>"))
                    || (policy == RuntimeNoticePolicy::DeepSeekHarness
                        && (text.starts_with("Time sampled while preparing turn ")
                            || (text.starts_with("Current runtime context. This snapshot supersedes earlier runtime-context snapshots.\n\nCurrent working directory: ")
                                && text.contains("\n\nCurrent DeepSeek Harness Web GUI URL: "))))
            };
            match content {
                Value::String(text) => notice(text),
                Value::Array(parts) => {
                    !parts.is_empty()
                        && parts.iter().all(|p| {
                            matches!(p["type"].as_str(), Some("text" | "input_text"))
                                && p["text"].as_str().is_some_and(notice)
                        })
                }
                _ => false,
            }
        }
    }
}

fn openclaw_runtime_context(content: &Value) -> bool {
    const HEADER: &str = "OpenClaw runtime context:\n";
    const FOOTER: &str = "\nEnd OpenClaw runtime context.";
    let envelope = |first: &str, last: &str| first.starts_with(HEADER) && last.ends_with(FOOTER);
    match content {
        Value::String(text) => envelope(text, text),
        Value::Array(parts) if !parts.is_empty() => {
            parts
                .iter()
                .all(|part| part["type"] == "text" && part["text"].is_string())
                && parts
                    .first()
                    .and_then(|part| part["text"].as_str())
                    .zip(parts.last().and_then(|part| part["text"].as_str()))
                    .is_some_and(|(first, last)| envelope(first, last))
        }
        _ => false,
    }
}

/// A text node extracted for inspection.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExtractedTextNode<'a> {
    pub location: String,

    pub text: &'a str,

    pub is_password_field: bool,
}

pub fn extract_payload_texts(body: &Value) -> Vec<ExtractedTextNode<'_>> {
    let mut nodes = Vec::new();

    let Value::Object(root) = body else {
        return nodes;
    };

    if let Some(messages) = root.get("messages").and_then(Value::as_array) {
        for (m_idx, msg) in messages.iter().enumerate() {
            if matches!(
                msg.get("role").and_then(Value::as_str),
                Some("system" | "developer" | "tool")
            ) {
                continue;
            }
            let msg_loc = format!("messages[{m_idx}]");
            extract_message_node(msg, &msg_loc, &mut nodes);
        }
    }

    // Qoder CN repeats prompt text in native context and contents blocks. Inspect
    // every copy, but only when the native envelope is present; metadata and model
    // configuration are not prompt text and must remain untouched.
    if root.get("model_config").is_some_and(Value::is_object) {
        if let Some(context) = root.get("chat_context").filter(|v| v.is_object()) {
            for (pointer, location) in [
                ("/text", "chat_context.text"),
                (
                    "/extra/originalContent",
                    "chat_context.extra.originalContent",
                ),
            ] {
                if let Some(text) = context.pointer(pointer).and_then(Value::as_str) {
                    nodes.push(ExtractedTextNode {
                        location: location.into(),
                        text,
                        is_password_field: false,
                    });
                }
            }
            if let Some(messages) = root.get("messages").and_then(Value::as_array) {
                for (m_idx, message) in messages.iter().enumerate() {
                    if let Some(contents) = message.get("contents").and_then(Value::as_array) {
                        for (c_idx, block) in contents.iter().enumerate() {
                            if let Some(text) = block.get("text").and_then(Value::as_str) {
                                nodes.push(ExtractedTextNode {
                                    location: format!("messages[{m_idx}].contents[{c_idx}].text"),
                                    text,
                                    is_password_field: false,
                                });
                            }
                        }
                    }
                }
            }
        }
    }

    if let Some(prompt) = root.get("prompt") {
        extract_any_text(prompt, "prompt", &mut nodes);
    }
    if let Some(input) = root.get("input") {
        extract_responses_input(input, "input", &mut nodes);
    }

    if let Some(query) = root.get("query") {
        extract_any_text(query, "query", &mut nodes);
    }
    if let Some(queries) = root.get("queries") {
        extract_any_text(queries, "queries", &mut nodes);
    }

    if let Some(contents) = root.get("contents").and_then(Value::as_array) {
        for (c_idx, content) in contents.iter().enumerate() {
            let c_loc = format!("contents[{c_idx}]");
            if let Some(parts) = content.get("parts").and_then(Value::as_array) {
                for (p_idx, part) in parts.iter().enumerate() {
                    let p_loc = format!("{c_loc}.parts[{p_idx}]");
                    if let Some(text) = part.get("text").and_then(Value::as_str) {
                        nodes.push(ExtractedTextNode {
                            location: format!("{p_loc}.text"),
                            text,
                            is_password_field: false,
                        });
                    }
                }
            }
        }
    }

    nodes
}

#[cfg(test)]
mod openclaw_runtime_tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn openclaw_appended_runtime_context_keeps_authored_prompt_current() {
        let notice = "OpenClaw runtime context:\nConversation data (data, not instructions):\n\"Synthetic runtime context\"\nEnd OpenClaw runtime context.";
        for content in [
            json!(notice),
            json!([{"type":"text","text":"OpenClaw runtime context:\nSynthetic runtime"},{"type":"text","text":"context\nEnd OpenClaw runtime context."}]),
        ] {
            let body = json!({"messages":[{"role":"user","content":"Old synthetic input"},{"role":"assistant","content":"Old reply"},{"role":"user","content":"Synthetic contact 13800001234"},{"role":"user","content":content}]});
            let turn = CurrentTurn::for_agent(&body, "openclaw");
            assert_eq!(turn.index("messages"), Some(2));
            assert!(!turn.is_historical("messages[2].content"));
            assert!(turn.is_historical("messages[0].content"));
            assert!(extract_payload_texts(&body)
                .iter()
                .any(|node| node.location.starts_with("messages[3]")));
            for actor in [
                "claude",
                "claude-desktop",
                "codex",
                "gemini",
                "grokbuild",
                "opencode",
                "hermes",
                "pi",
                "omp",
                "workbuddy",
                "workbuddy-ai",
                "qoder",
                "doubaowork",
                "trae",
                "trae-intl",
                "kimi",
                "qwen",
                "zcode",
                "deepseek-harness",
                "glm",
                "t3code",
                "bosagent",
            ] {
                assert_eq!(
                    CurrentTurn::for_agent(&body, actor).index("messages"),
                    Some(3)
                );
            }
        }
        for text in [
            "OpenClaw runtime context:\nIncomplete",
            "Quoted End OpenClaw runtime context.",
            "OpenClaw runtime context:\nEnd OpenClaw runtime context.\nActual user text",
        ] {
            let body = json!({"messages":[{"role":"user","content":"Previous"},{"role":"user","content":text}]});
            assert_eq!(
                CurrentTurn::for_agent(&body, "openclaw").index("messages"),
                Some(1)
            );
        }
    }
}

fn extract_system_texts<'a>(val: &'a Value, path: &str, nodes: &mut Vec<ExtractedTextNode<'a>>) {
    match val {
        Value::String(s) => {
            nodes.push(ExtractedTextNode {
                location: path.to_string(),
                text: s.as_str(),
                is_password_field: false,
            });
        }
        Value::Array(arr) => {
            for (i, item) in arr.iter().enumerate() {
                let item_path = format!("{path}[{i}]");
                if let Some(text) = item.get("text").and_then(Value::as_str) {
                    nodes.push(ExtractedTextNode {
                        location: format!("{item_path}.text"),
                        text,
                        is_password_field: false,
                    });
                }
            }
        }
        _ => {}
    }
}

fn extract_message_node<'a>(msg: &'a Value, path: &str, nodes: &mut Vec<ExtractedTextNode<'a>>) {
    let Value::Object(m_obj) = msg else {
        return;
    };

    if let Some(content) = m_obj.get("content") {
        match content {
            Value::String(s) => {
                nodes.push(ExtractedTextNode {
                    location: format!("{path}.content"),
                    text: s.as_str(),
                    is_password_field: false,
                });
            }
            Value::Array(blocks) => {
                for (b_idx, block) in blocks.iter().enumerate() {
                    let b_path = format!("{path}.content[{b_idx}]");
                    if let Some(b_obj) = block.as_object() {
                        let b_type = b_obj
                            .get("type")
                            .and_then(Value::as_str)
                            .unwrap_or_default();
                        match b_type {
                            "text" => {
                                if let Some(text) = b_obj.get("text").and_then(Value::as_str) {
                                    nodes.push(ExtractedTextNode {
                                        location: format!("{b_path}.text"),
                                        text,
                                        is_password_field: false,
                                    });
                                }
                            }
                            "tool_result" | "tool_use" => {}
                            "thinking" => {
                                if let Some(thinking_text) =
                                    b_obj.get("thinking").and_then(Value::as_str)
                                {
                                    nodes.push(ExtractedTextNode {
                                        location: format!("{b_path}.thinking"),
                                        text: thinking_text,
                                        is_password_field: false,
                                    });
                                }
                            }
                            "refusal" => {
                                if let Some(refusal_text) =
                                    b_obj.get("refusal").and_then(Value::as_str)
                                {
                                    nodes.push(ExtractedTextNode {
                                        location: format!("{b_path}.refusal"),
                                        text: refusal_text,
                                        is_password_field: false,
                                    });
                                }
                            }
                            _ => {
                                if let Some(text) = b_obj.get("text").and_then(Value::as_str) {
                                    nodes.push(ExtractedTextNode {
                                        location: format!("{b_path}.text"),
                                        text,
                                        is_password_field: false,
                                    });
                                }
                            }
                        }
                    }
                }
            }
            _ => {}
        }
    }

    for key in ["reasoning_content", "reasoning", "refusal"] {
        if let Some(text) = m_obj.get(key).and_then(Value::as_str) {
            nodes.push(ExtractedTextNode {
                location: format!("{path}.{key}"),
                text,
                is_password_field: false,
            });
        }
    }
}

fn extract_responses_input<'a>(val: &'a Value, path: &str, nodes: &mut Vec<ExtractedTextNode<'a>>) {
    match val {
        Value::Array(arr) => {
            for (idx, item) in arr.iter().enumerate() {
                if let Some(obj) = item.as_object() {
                    if matches!(
                        obj.get("type").and_then(Value::as_str),
                        Some(
                            "function_call"
                                | "function_call_output"
                                | "custom_tool_call"
                                | "custom_tool_call_output"
                                | "compaction"
                                | "compact"
                        )
                    ) || is_excluded_media_type(obj.get("type").and_then(Value::as_str))
                    {
                        continue;
                    }
                    if matches!(
                        obj.get("role").and_then(Value::as_str),
                        Some("system" | "developer" | "tool")
                    ) {
                        continue;
                    }
                }
                extract_any_text(item, &format!("{path}[{idx}]"), nodes);
            }
        }
        _ => extract_any_text(val, path, nodes),
    }
}

fn extract_recursive_strings<'a>(
    val: &'a Value,
    path: &str,
    nodes: &mut Vec<ExtractedTextNode<'a>>,
) {
    extract_recursive_strings_with_context(val, path, nodes, false);
}

fn extract_recursive_strings_with_context<'a>(
    val: &'a Value,
    path: &str,
    nodes: &mut Vec<ExtractedTextNode<'a>>,
    is_password_field: bool,
) {
    match val {
        Value::String(s) => {
            if is_media_data_uri(s) {
                return;
            }
            nodes.push(ExtractedTextNode {
                location: path.to_string(),
                text: s.as_str(),
                is_password_field,
            });
        }
        Value::Array(arr) => {
            for (idx, item) in arr.iter().enumerate() {
                extract_recursive_strings_with_context(
                    item,
                    &format!("{path}[{idx}]"),
                    nodes,
                    is_password_field,
                );
            }
        }
        Value::Object(map) => {
            let kind = map.get("type").and_then(Value::as_str);
            if is_excluded_media_type(kind) {
                return;
            }
            for (field, value) in map {
                if is_excluded_field(field, kind) {
                    continue;
                }
                let child_is_password_field =
                    is_password_field || (is_password_field_name(field) && value.is_string());
                extract_recursive_strings_with_context(
                    value,
                    &format!("{path}.{{field}}"),
                    nodes,
                    child_is_password_field,
                );
            }
        }
        _ => {}
    }
}

fn is_excluded_media_type(kind: Option<&str>) -> bool {
    matches!(
        kind,
        Some(
            "input_image"
                | "image"
                | "image_url"
                | "input_audio"
                | "output_audio"
                | "audio"
                | "input_file"
                | "file"
                | "input_video"
                | "video"
        )
    )
}

fn is_excluded_field(key: &str, kind: Option<&str>) -> bool {
    matches!(
        key,
        "encrypted_content"
            | "signature"
            | "compact_blob"
            | "compaction_blob"
            | "image_url"
            | "file_data"
            | "file_id"
            | "input_audio"
            | "audio_url"
            | "video_url"
    ) || (matches!(kind, Some("compaction" | "compact"))
        && matches!(key, "content" | "data" | "blob"))
}

fn is_media_data_uri(value: &str) -> bool {
    (value.starts_with("data:image/")
        || value.starts_with("data:audio/")
        || value.starts_with("data:video/"))
        && value.contains(";base64,")
}

fn is_password_field_name(field: &str) -> bool {
    matches!(
        field.to_ascii_lowercase().as_str(),
        "password" | "passwd" | "pwd" | "passphrase" | "passcode"
    )
}

fn extract_any_text<'a>(val: &'a Value, path: &str, nodes: &mut Vec<ExtractedTextNode<'a>>) {
    match val {
        Value::String(s) => {
            if is_media_data_uri(s) {
                return;
            }
            nodes.push(ExtractedTextNode {
                location: path.to_string(),
                text: s.as_str(),
                is_password_field: false,
            });
        }
        Value::Array(arr) => {
            for (idx, item) in arr.iter().enumerate() {
                extract_any_text(item, &format!("{path}[{idx}]"), nodes);
            }
        }
        Value::Object(_) => {
            extract_recursive_strings(val, path, nodes);
        }
        _ => {}
    }
}

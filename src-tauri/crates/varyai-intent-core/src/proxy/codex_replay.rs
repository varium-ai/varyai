//! Distinguish closed inline tool history from the active turn.
use serde_json::Value;
use std::collections::HashMap;

pub struct InlineReplay {
    pub current_turn_start: usize,
    pub new_user_turn: bool,
    pub closed_tool_calls: bool,
    pub follows_interruption: bool,
}

/// Classifies the read-only planner view. All items, including historical tool
/// pairs, still go through the usual request conversion and inspection.
pub fn inline_tool_history(body: &Value, per_turn_intent: bool) -> Option<InlineReplay> {
    inline_tool_history_inner(body, per_turn_intent, false)
}

/// Same per-turn closed-history check for `turn`/`off` intent groups, allowing
/// sealed reasoning items, inline tool-output media, and custom tool calls that
/// are stripped or replayed safely across models.
pub fn inline_tool_history_stripping_reasoning(
    body: &Value,
    per_turn_intent: bool,
) -> Option<InlineReplay> {
    inline_tool_history_inner(body, per_turn_intent, true)
}

fn inline_tool_history_inner(
    body: &Value,
    per_turn_intent: bool,
    strip_opaque_reasoning: bool,
) -> Option<InlineReplay> {
    if body["_group_projection_incomplete"] == true
        || !body["previous_response_id"].is_null()
        || !body["conversation"].is_null()
    {
        return None;
    }
    let items = body["input"].as_array()?;
    let mut start = items
        .iter()
        .rposition(|item| is_user(item) && !is_interrupt_marker(item))?;
    if !visible_message(&items[start]) {
        return None;
    }
    if let Some(turn) = turn_id(&items[start]) {
        // Steering messages share the original turn's tool-call ownership.
        for (index, item) in items[..start].iter().enumerate().rev() {
            if is_user(item) {
                if is_interrupt_marker(item) || turn_id(item) != Some(turn) {
                    break;
                }
                if !visible_message(item) {
                    return None;
                }
                start = index;
            }
        }
    }
    let mut calls = HashMap::new();
    let mut open_calls = 0usize;
    let mut awaiting_reply = false;
    let mut page_context = false;
    let mut closed_reply = false;
    let mut last_user_turn = None;
    let mut interrupted_turn = None;
    for item in &items[..start] {
        if visible_message(item) {
            if is_user(item) && is_interrupt_marker(item) {
                let turn = turn_id(item)?;
                if open_calls != 0 || last_user_turn != Some(turn) {
                    return None;
                }
                awaiting_reply = false;
                interrupted_turn = Some(turn);
            } else if is_user(item) {
                if open_calls != 0
                    || (awaiting_reply && !per_turn_intent)
                    || interrupted_turn.is_some_and(|turn| turn_id(item) == Some(turn))
                {
                    return None;
                }
                awaiting_reply = false;
                last_user_turn = turn_id(item);
                closed_reply = false;
            } else if item["role"] == "assistant"
                && item["phase"] != "commentary"
                && open_calls == 0
            {
                // Text emitted beside an outstanding call is visible history,
                // not its final reply. Wait for all outputs and a later reply.
                awaiting_reply = false;
                interrupted_turn = None;
                closed_reply = true;
            }
        } else if super::length::visible_reasoning(item)
            || reasoning_preference(item)
            || (strip_opaque_reasoning
                && (super::length::empty_reasoning(item) || item["type"] == "reasoning"))
        {
            continue;
        } else if is_page_context(item) {
            page_context = true;
        } else {
            match item["type"].as_str() {
                Some("function_call") if full_call(item) => {
                    let id = call_id(item)?;
                    if calls.len() >= 4096 || calls.insert(id, (false, true)).is_some() {
                        return None;
                    }
                    open_calls += 1;
                    awaiting_reply = true;
                }
                Some("function_call_output")
                    if if strip_opaque_reasoning {
                        full_compaction_output(item)
                    } else {
                        full_output(item)
                    } =>
                {
                    let Some((false, open @ true)) = calls.get_mut(call_id(item)?) else {
                        return None;
                    };
                    *open = false;
                    open_calls -= 1;
                }
                Some("custom_tool_call") if strip_opaque_reasoning && full_custom_call(item) => {
                    let id = call_id(item)?;
                    if calls.len() >= 4096 || calls.insert(id, (true, true)).is_some() {
                        return None;
                    }
                    open_calls += 1;
                    awaiting_reply = true;
                }
                Some("custom_tool_call_output")
                    if strip_opaque_reasoning && full_compaction_output(item) =>
                {
                    let Some((true, open @ true)) = calls.get_mut(call_id(item)?) else {
                        return None;
                    };
                    *open = false;
                    open_calls -= 1;
                }
                _ => return None,
            }
        }
    }
    let current = &items[start + 1..];
    let new_user_turn = current
        .iter()
        .all(|item| is_page_context(item) || is_instruction_message(item));
    let live_tools = per_turn_intent
        && current.iter().any(|item| {
            matches!(
                item["type"].as_str(),
                Some("function_call" | "function_call_output")
            ) || (strip_opaque_reasoning
                && matches!(
                    item["type"].as_str(),
                    Some("custom_tool_call" | "custom_tool_call_output")
                ))
        });
    // Message IDs from a plain completed conversation can also belong to
    // several models. They are not references when the text is present.
    let plain_boundary = new_user_turn && (closed_reply || interrupted_turn.is_some());
    // A new user message can supersede an interrupted answer once every
    // earlier call has an inline result. A pending call is still live state.
    if open_calls != 0
        || (awaiting_reply && !per_turn_intent)
        || (calls.is_empty()
            && !page_context
            && !current.iter().any(is_page_context)
            && !plain_boundary
            && !live_tools)
    {
        return None;
    }
    // Codex can close an interrupted turn without an assistant reply. Its own
    // abort marker and a distinct user turn identify this boundary; plain text
    // resembling the marker, or an unmatched tool output, is not sufficient.
    let follows_interruption = match interrupted_turn {
        Some(previous) if previous != turn_id(&items[start])? => true,
        Some(_) => return None,
        None => false,
    };
    Some(InlineReplay {
        current_turn_start: start,
        new_user_turn,
        closed_tool_calls: !calls.is_empty(),
        follows_interruption,
    })
}

/// A tools-disabled summary can consume inline calls as history once every
/// call has its result. It does not need the next assistant reply.
#[cfg(any(test, feature = "test-support"))]
pub fn portable_compaction_tools(body: &Value) -> bool {
    portable_compaction_tools_inner(body, false)
}

/// Same closed-tool check for routed compaction, allowing opaque reasoning items
/// that are stripped before dispatching to a different compaction target.
pub fn portable_compaction_tools_stripping_reasoning(body: &Value) -> bool {
    portable_compaction_tools_inner(body, true)
}

fn portable_compaction_tools_inner(body: &Value, strip_opaque_reasoning: bool) -> bool {
    if body["_group_projection_incomplete"] == true
        || !body["previous_response_id"].is_null()
        || !body["conversation"].is_null()
    {
        return false;
    }
    let Some(items) = body["input"].as_array() else {
        return false;
    };
    let mut calls = HashMap::new();
    for item in items {
        if visible_message(item)
            || super::length::visible_reasoning(item)
            || super::length::empty_reasoning(item)
            || (strip_opaque_reasoning && item["type"] == "reasoning")
            || is_page_context(item)
            || reasoning_preference(item)
        {
            continue;
        }
        let Some(id) = call_id(item) else {
            return false;
        };
        match item["type"].as_str() {
            Some("function_call") if full_call(item) => {
                if calls.len() >= 4096 || calls.insert(id, (false, true)).is_some() {
                    return false;
                }
            }
            Some("custom_tool_call") if full_custom_call(item) => {
                if calls.len() >= 4096 || calls.insert(id, (true, true)).is_some() {
                    return false;
                }
            }
            Some("function_call_output") if full_compaction_output(item) => {
                let Some((false, open @ true)) = calls.get_mut(id) else {
                    return false;
                };
                *open = false;
            }
            Some("custom_tool_call_output") if full_compaction_output(item) => {
                let Some((true, open @ true)) = calls.get_mut(id) else {
                    return false;
                };
                *open = false;
            }
            _ => return false,
        }
    }
    !calls.is_empty() && calls.values().all(|(_, open)| !open)
}

pub fn is_reasoning_preference(item: &Value) -> bool {
    reasoning_preference(item)
}

// Codex can include the model picker's reasoning preference in the transcript.
// Only this exact, inline shape has no provider-owned continuation state.
fn reasoning_preference(item: &Value) -> bool {
    item["type"] == "configuration_update"
        && item.as_object().is_some_and(|fields| fields.len() == 2)
        && item["reasoning"]
            .as_object()
            .is_some_and(|fields| fields.len() == 1)
        && matches!(
            item["reasoning"]["effort"].as_str(),
            Some("none" | "minimal" | "low" | "medium" | "high" | "xhigh")
        )
}

fn item_fields(item: &Value, fields: &[&str]) -> bool {
    item.as_object().is_some_and(|object| {
        object.keys().all(|name| {
            matches!(
                name.as_str(),
                "type" | "id" | "internal_chat_message_metadata_passthrough"
            ) || fields.contains(&name.as_str())
        }) && (item["id"].is_null() || item["id"].is_string())
            && (item["internal_chat_message_metadata_passthrough"].is_null()
                || item["internal_chat_message_metadata_passthrough"].is_object())
    })
}

fn nonempty_bounded(value: &Value) -> Option<&str> {
    value
        .as_str()
        .filter(|text| !text.is_empty() && text.len() <= 256)
}

fn call_id(item: &Value) -> Option<&str> {
    nonempty_bounded(&item["call_id"])
}

fn turn_id(item: &Value) -> Option<&str> {
    nonempty_bounded(&item["internal_chat_message_metadata_passthrough"]["turn_id"])
}

fn is_user(item: &Value) -> bool {
    (item["type"].is_null() || item["type"] == "message") && item["role"] == "user"
}

fn is_interrupt_marker(item: &Value) -> bool {
    item["internal_chat_message_metadata_passthrough"]["content_item_kinds"]
        .as_array()
        .is_some_and(|kinds| kinds.len() == 1 && kinds[0] == "generic.turn_aborted")
        && item["content"].as_array().is_some_and(|parts| {
            parts.len() == 1
                && parts[0]["type"] == "input_text"
                && parts[0]["text"].as_str().is_some_and(|text| {
                    text.trim().starts_with("<turn_aborted>")
                        && text.trim().ends_with("</turn_aborted>")
                })
        })
}

fn text_parts(value: &Value, kinds: &[&str]) -> bool {
    value.is_string()
        || value.as_array().is_some_and(|parts| {
            !parts.is_empty()
                && parts.iter().all(|part| {
                    part["type"]
                        .as_str()
                        .is_some_and(|kind| kinds.contains(&kind))
                        && part["text"].is_string()
                        && part.as_object().is_some_and(|fields| {
                            fields.keys().all(|key| match key.as_str() {
                                "type" | "text" => true,
                                "annotations" | "logprobs" if part["type"] == "output_text" => {
                                    fields
                                        .get(key)
                                        .and_then(Value::as_array)
                                        .is_some_and(Vec::is_empty)
                                }
                                _ => false,
                            })
                        })
                })
        })
}

fn completed(item: &Value) -> bool {
    item["status"].is_null() || item["status"] == "completed"
}

pub fn legacy_inline_assistant_id(item: &Value, id: &str) -> bool {
    id.strip_prefix("msg_")
        .is_some_and(|index| !index.is_empty() && index.bytes().all(|byte| byte.is_ascii_digit()))
        && item["role"] == "assistant"
        && visible_message(item)
}

/// Desktop can append runtime instructions after the user's message.
pub fn is_instruction_message(item: &Value) -> bool {
    matches!(item["role"].as_str(), Some("system" | "developer")) && visible_message(item)
}

fn visible_message(item: &Value) -> bool {
    let allow_media = item["role"] == "user";
    (item["type"].is_null() || item["type"] == "message")
        && matches!(
            item["role"].as_str(),
            Some("user" | "assistant" | "system" | "developer")
        )
        && item_fields(item, &["role", "content", "status", "phase"])
        && (item["phase"].is_null()
            || matches!(item["phase"].as_str(), Some("commentary" | "final_answer")))
        && completed(item)
        && (text_parts(&item["content"], &["text", "input_text", "output_text"])
            || (allow_media
                && item["content"].as_array().is_some_and(|parts| {
                    !parts.is_empty()
                        && parts.iter().all(|part| {
                            super::length::inline_media_part(part)
                                || (matches!(part["type"].as_str(), Some("text" | "input_text"))
                                    && part["text"].is_string()
                                    && part.as_object().is_some_and(|fields| {
                                        fields
                                            .keys()
                                            .all(|key| matches!(key.as_str(), "type" | "text"))
                                    }))
                        })
                })))
}

fn full_call(item: &Value) -> bool {
    item_fields(
        item,
        &["call_id", "name", "namespace", "arguments", "status"],
    ) && completed(item)
        && nonempty_bounded(&item["name"]).is_some()
        && (item["namespace"].is_null() || nonempty_bounded(&item["namespace"]).is_some())
        && item["arguments"].as_str().is_some_and(|args| {
            args.len() <= 1024 * 1024
                && args.trim_start().starts_with('{')
                && serde_json::from_str::<&serde_json::value::RawValue>(args).is_ok()
        })
}

fn full_output(item: &Value) -> bool {
    item_fields(item, &["call_id", "output", "status"])
        && completed(item)
        && text_parts(&item["output"], &["input_text", "text"])
}

fn full_compaction_output(item: &Value) -> bool {
    item_fields(item, &["call_id", "output", "status"])
        && completed(item)
        && (text_parts(&item["output"], &["input_text", "text"])
            || item["output"].as_array().is_some_and(|parts| {
                parts.iter().all(|part| {
                    super::length::inline_media_part(part)
                        || (matches!(part["type"].as_str(), Some("input_text" | "text"))
                            && part["text"].is_string()
                            && part.as_object().is_some_and(|fields| {
                                fields
                                    .keys()
                                    .all(|key| matches!(key.as_str(), "type" | "text"))
                            }))
                })
            }))
}

fn full_custom_call(item: &Value) -> bool {
    item_fields(item, &["call_id", "name", "namespace", "input", "status"])
        && completed(item)
        && nonempty_bounded(&item["name"]).is_some()
        && (item["namespace"].is_null() || nonempty_bounded(&item["namespace"]).is_some())
        && item["input"]
            .as_str()
            .is_some_and(|input| input.len() <= 1024 * 1024)
}

pub fn is_page_context(item: &Value) -> bool {
    varyai_protocol_bridge::providers::codex_chat_common::is_unsolicited_page_context(item)
        && item_fields(item, &["name", "namespace", "call_id", "output", "status"])
        && completed(item)
        && text_parts(&item["output"], &["input_text", "text"])
}


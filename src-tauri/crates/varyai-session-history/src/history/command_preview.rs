use serde_json::Value;
use std::collections::HashMap;
use varyai_backend::proxy::security::runtime::audit_security_runtime;
use varyai_backend::services::tool_risk::sanitize::{
    summarize_command_with_policy, transcript::redact_transcript_text, MAX_SOURCE_BYTES,
};

use super::{shell, HistoryStep, Turn};

// The older readers already validate shell records for history handoff. Keep
// those records intact and use only uniquely associated results in the UI.
pub(super) fn project_legacy(turns: &mut [Turn]) {
    let mut records = HashMap::new();
    for (index, turn) in turns.iter().enumerate() {
        if let Some(record) = &turn.tool {
            records
                .entry(record.id.clone())
                .or_insert_with(Vec::new)
                .push(index);
        }
    }
    if records.is_empty() {
        return;
    }
    let first_index = turns
        .iter()
        .flat_map(|turn| &turn.steps)
        .filter_map(|step| match step {
            HistoryStep::ToolCall { call_index, .. }
            | HistoryStep::ToolResult { call_index, .. } => *call_index,
            _ => None,
        })
        .max()
        .map_or(0, |index| index.saturating_add(1));
    for indices in records.values() {
        let [call, rest @ ..] = indices.as_slice() else {
            continue;
        };
        let Some(shell::Part::Call { command: text, .. }) = turns[*call]
            .tool
            .as_ref()
            .and_then(|record| record.part.as_ref())
        else {
            continue;
        };
        let call_index = Some(first_index.saturating_add(*call));
        let command = command(text);
        turns[*call].steps.push(HistoryStep::ToolCall {
            name: "command_execution".into(),
            detail: None,
            command,
            call_index,
        });
        turns[*call].text.clear();
        let [result] = rest else { continue };
        let Some(shell::Part::Output { text, failed }) = turns[*result]
            .tool
            .as_ref()
            .and_then(|record| record.part.as_ref())
        else {
            continue;
        };
        let step = HistoryStep::ToolResult {
            name: "command_execution".into(),
            failed: *failed,
            output: (!text.ends_with(" [truncated]"))
                .then(|| output(text))
                .flatten(),
            call_index,
        };
        turns[*result].steps.push(step);
        turns[*result].text.clear();
    }
}

pub(super) fn command(text: &str) -> Option<String> {
    let text = terminal_text(text)?;
    let policy = audit_security_runtime()?;
    Some(summarize_command_with_policy(&text, &policy))
}

pub(super) fn output(text: &str) -> Option<String> {
    let text = terminal_text(text)?;
    let policy = audit_security_runtime()?;
    let (safe, _) = redact_transcript_text(&text, &policy)?;
    Some(summarize_command_with_policy(&safe, &policy))
}

pub(super) fn text_blocks(body: &Value) -> Option<String> {
    let single = body.as_str().or_else(|| {
        (body["type"] == "text" && super::native::visible_visual_block(body))
            .then(|| body["text"].as_str())
            .flatten()
    });
    if let Some(text) = single {
        return (text.len() <= MAX_SOURCE_BYTES).then(|| text.into());
    }
    let mut result = String::new();
    for block in body.as_array()? {
        if block["type"] != "text" || !super::native::visible_visual_block(block) {
            continue;
        }
        let text = block["text"].as_str()?;
        if result.len() + text.len() + 1 > MAX_SOURCE_BYTES {
            return None;
        }
        if !result.is_empty() {
            result.push('\n');
        }
        result.push_str(text);
    }
    (!result.is_empty()).then_some(result)
}

fn terminal_text(text: &str) -> Option<String> {
    if text.len() > MAX_SOURCE_BYTES || text.trim().is_empty() {
        return None;
    }
    let text = text.replace("\r\n", "\n");
    // Control sequences can alter displayed text and obscure credential matches.
    if text.chars().any(|ch| {
        (ch.is_control() && !matches!(ch, '\n' | '\t'))
            || matches!(ch, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
    }) {
        return None;
    }
    Some(text)
}

#[cfg(test)]
mod tests {
    use super::*;
    use varyai_backend::proxy::security::runtime::set_security_runtime_for_test;

    #[test]
    #[serial_test::serial]
    fn legacy_projection_uses_only_the_unique_native_shell_pair() {
        set_security_runtime_for_test(Default::default());
        let mut parsed = super::super::native::Parsed::empty(false, None);
        let call = serde_json::json!({"type":"function_call","name":"exec_command","arguments":"{\"cmd\":\"printf fixture\"}"});
        let body = serde_json::json!("fixture output");
        parsed.note(
            "call",
            "call",
            "exec_command",
            &call["arguments"],
            "",
            shell::codex_call(&call),
        );
        parsed.note("result", "call", "", &body, "", shell::codex_output(&body));
        parsed.note("result", "other", "", &body, "", shell::codex_output(&body));
        project_legacy(&mut parsed.turns);
        assert!(parsed.turns[0].text.is_empty());
        assert!(parsed.turns[1].text.is_empty());
        let call = serde_json::to_value(&parsed.turns[0].steps[0]).unwrap();
        let result = serde_json::to_value(&parsed.turns[1].steps[0]).unwrap();
        assert_eq!(call["command"], "printf fixture");
        assert_eq!(call["callIndex"], result["callIndex"]);
        assert_eq!(result["output"], "fixture output");
        assert!(parsed.turns[2].steps.is_empty());
    }
}

use super::*;
use crate::history::command_preview;
use std::collections::HashMap;

// IDs stay within the current prompt. Only public progress, validated tool
// names and outcomes can travel from a native event to the transcript.
#[derive(Default)]
pub(in crate::history) struct Steps {
    pending: Vec<HistoryStep>,
    calls: HashMap<String, (String, usize)>,
    server_searches: HashMap<String, usize>,
    next_call: usize,
}

// Project user-facing labels and bounded file targets. Native shell adapters
// opt into separate, redacted command and output previews.
fn tool_detail(name: &str, input: &Value) -> Option<String> {
    use varyai_backend::proxy::security::runtime::get_security_runtime;
    use varyai_backend::services::tool_risk::sanitize::transcript::redact_transcript_text;

    let tool = name.to_ascii_lowercase();
    let files;
    let label = match tool.as_str() {
        "toolsearch" if input["tool_names"].is_null() => {
            let selection = input["query"].as_str()?.strip_prefix("select:")?;
            let names = selection
                .split(',')
                .map(str::trim)
                .take(9)
                .collect::<Vec<_>>();
            if names.len() > 8 || !names.iter().all(|name| valid_tool_name(name)) {
                return None;
            }
            files = names.join(", ");
            &files
        }
        "toolsearch" | "tool_search" => {
            files = input["tool_names"]
                .as_array()?
                .iter()
                .take(8)
                .filter_map(Value::as_str)
                .filter(|name| valid_tool_name(name))
                .collect::<Vec<_>>()
                .join(", ");
            &files
        }
        "deferexecutetool" => input["toolName"]
            .as_str()
            .filter(|name| valid_tool_name(name))?,
        "bash" | "shell" | "terminal" | "command_execution" | "exec_command" | "run_command" => {
            let label = input["description"].as_str()?.trim();
            if label.contains(['/', '\\', '=', ':', '`', '$']) {
                return None;
            }
            label
        }
        "present_files"
        | "mcp__cowork__present_files"
        | "mcp__workbuddy__present_files"
        | "proxy__present_files" => {
            let mut names = Vec::new();
            for entry in input["files"].as_array()?.iter().take(16) {
                let path = entry.as_str().or_else(|| entry["file_path"].as_str());
                if let Some(name) = path.and_then(file_basename) {
                    if !names.contains(&name) {
                        names.push(name);
                    }
                }
            }
            files = names.join(", ");
            &files
        }
        "read"
        | "readfile"
        | "read_file"
        | "readmediafile"
        | "view_image"
        | "viewimage"
        | "write"
        | "write_file"
        | "writefile"
        | "edit"
        | "edit_file"
        | "replace"
        | "mcp__cowork__screenshot_file_preview" => {
            let path = ["file_path", "filePath", "path", "filename"]
                .iter()
                .find_map(|key| input[*key].as_str())?;
            file_basename(path)?
        }
        "glob" => {
            let pattern = input["pattern"].as_str()?;
            if pattern.starts_with('.')
                || !pattern
                    .bytes()
                    .all(|ch| ch.is_ascii_alphanumeric() || b"_*.{}?,-".contains(&ch))
            {
                return None;
            }
            pattern
        }
        "skill" => input["name"].as_str().filter(|s| valid_tool_name(s))?,
        _ => return None,
    };
    if label.is_empty() || label.len() > 180 || label.chars().any(char::is_control) {
        return None;
    }
    let (redacted, masks) = redact_transcript_text(label, &get_security_runtime())?;
    (masks == 0 && redacted == label).then_some(redacted)
}

fn file_basename(path: &str) -> Option<&str> {
    if path.contains("://") || path.chars().any(char::is_control) {
        return None;
    }
    let file = path.rsplit(['/', '\\']).next()?;
    (!file.starts_with('.')
        && file.contains('.')
        && file
            .chars()
            .all(|ch| ch.is_alphanumeric() || matches!(ch, '.' | '_' | '-' | ' ')))
    .then_some(file)
}

#[cfg(test)]
#[test]
fn native_file_deliveries_use_only_safe_basenames() {
    let paths = serde_json::json!({"files":["/private/output/result.svg","C:\\private\\preview.png",{"file_path":"/private/output/result.svg"}]} );
    for name in [
        "present_files",
        "mcp__cowork__present_files",
        "mcp__workbuddy__present_files",
    ] {
        assert_eq!(
            tool_detail(name, &paths).as_deref(),
            Some("result.svg, preview.png")
        );
    }
    let screenshot =
        serde_json::json!({"file_path":"C:\\private\\result.svg", "internal":"omitted"});
    assert_eq!(
        tool_detail("mcp__cowork__screenshot_file_preview", &screenshot).as_deref(),
        Some("result.svg")
    );
    assert!(tool_detail(
        "present_files",
        &serde_json::json!({"files":["/.env", "https://example.invalid/result.svg"]})
    )
    .is_none());
}

impl Steps {
    // Hosted searches put both blocks on the assistant side. Keep their IDs
    // separate from client tools and never project queries or search payloads.
    pub(in crate::history) fn server_search(&mut self, block: &Value) {
        if !native::visible_visual_block(block) {
            return;
        }
        let id = |key: &str| {
            block[key]
                .as_str()
                .filter(|s| !s.trim().is_empty() && s.len() <= 256)
        };
        match native::field(block, "type") {
            "server_tool_use" if block["name"] == "web_search" && block["input"].is_object() => {
                let Some(id) = id("id") else { return };
                if !self.server_searches.contains_key(id) {
                    let index = self.record_call("web_search", None, None);
                    self.server_searches.insert(id.to_owned(), index);
                }
            }
            "web_search_tool_result" => {
                let failed = match &block["content"] {
                    Value::Array(items)
                        if items.iter().all(|item| item["type"] == "web_search_result") =>
                    {
                        false
                    }
                    error if error["type"] == "web_search_tool_result_error" => true,
                    _ => return,
                };
                if let Some(index) =
                    id("tool_use_id").and_then(|id| self.server_searches.remove(id))
                {
                    self.pending.push(HistoryStep::ToolResult {
                        name: "web_search".into(),
                        failed,
                        output: None,
                        call_index: Some(index),
                    });
                }
            }
            _ => (),
        }
    }

    pub(super) fn thinking(&mut self) {
        self.pending.push(HistoryStep::Thinking);
    }

    pub(super) fn progress(&mut self, text: &str) -> bool {
        if text.trim().is_empty()
            || text.len() > 65536
            || text.contains("![")
            || text.contains("<svg")
            || text.contains("data:image/")
        {
            return false;
        }
        self.pending.push(HistoryStep::Progress {
            text: text.to_owned(),
        });
        true
    }

    // A tool call following a public update identifies intermediate text.
    // Keep media and the terminal response in the normal message flow.
    pub(super) fn fold_update(&mut self, parsed: &mut native::Parsed) {
        let Some(turn) = parsed.turns.last_mut().filter(|t| {
            t.role == "assistant"
                && t.images.is_empty()
                && t.attachments.is_empty()
                && !t.text.is_empty()
        }) else {
            return;
        };
        let mut earlier = Self::default();
        earlier.pending.append(&mut turn.steps);
        if earlier.progress(&turn.text) {
            earlier.pending.append(&mut self.pending);
            self.pending = earlier.pending;
            parsed.turns.pop();
        } else {
            turn.steps = earlier.pending;
        }
    }

    pub(super) fn shell_call(&mut self, id: Option<&str>, name: Option<&str>, input: &Value) {
        let Some(name) = name.filter(|s| valid_tool_name(s)) else {
            return;
        };
        let id = id.filter(|id| !id.is_empty() && id.len() <= 256);
        let decoded;
        let input = if let Some(raw) = input.as_str() {
            decoded = (raw.len() <= MAX_BYTES)
                .then(|| serde_json::from_str(raw).ok())
                .flatten()
                .unwrap_or(Value::Null);
            &decoded
        } else {
            input
        };
        let detail = tool_detail(name, input);
        let command = is_shell(name)
            .then(|| input["command"].as_str().and_then(command_preview::command))
            .flatten();
        if let Some((prior_name, index)) = id.and_then(|key| self.calls.get(key)) {
            // Harness can record the same call twice. The second record may
            // have structured input that was absent from the assistant event.
            if prior_name == name && (detail.is_some() || command.is_some()) {
                for step in self.pending.iter_mut().rev() {
                    if let HistoryStep::ToolCall {
                        call_index: Some(prior),
                        detail: existing,
                        command: prior_command,
                        ..
                    } = step
                    {
                        if prior == index {
                            if existing.is_none() {
                                *existing = detail;
                            }
                            if prior_command.is_none() {
                                *prior_command = command;
                            }
                            break;
                        }
                    }
                }
            }
            return;
        }
        let index = self.record_call(name, detail, command);
        if let Some(id) = id {
            self.calls.insert(id.to_owned(), (name.to_owned(), index));
        }
    }

    fn record_call(
        &mut self,
        name: &str,
        detail: Option<String>,
        command: Option<String>,
    ) -> usize {
        let index = self.next_call;
        self.next_call += 1;
        self.pending.push(HistoryStep::ToolCall {
            name: name.into(),
            detail,
            command,
            call_index: Some(index),
        });
        index
    }

    pub(super) fn shell_result(&mut self, id: Option<&str>, failed: bool, body: &Value) {
        if let Some(step) = self.take_shell_result(id, failed, body) {
            self.pending.push(step);
        }
    }

    pub(super) fn terminal_call(&mut self, name: &str, id: Option<&str>, args: &Value) {
        if id.is_some_and(|key| !key.is_empty() && key.len() <= 256) {
            self.shell_call(id, Some(name), args);
        }
    }

    pub(super) fn terminal_result(
        &mut self,
        name: &str,
        id: Option<&str>,
        failed: bool,
        body: &Value,
    ) {
        if id
            .and_then(|key| self.calls.get(key))
            .is_some_and(|(tool, _)| tool == name)
        {
            self.shell_result(id, failed, body);
        }
    }

    pub(super) fn take_result(&mut self, id: Option<&str>, failed: bool) -> Option<HistoryStep> {
        self.take_shell_result(id, failed, &Value::Null)
    }

    fn take_shell_result(
        &mut self,
        id: Option<&str>,
        failed: bool,
        body: &Value,
    ) -> Option<HistoryStep> {
        let (name, index) = self.calls.remove(id?)?;
        let output = if is_shell(&name) {
            command_preview::text_blocks(body)
                .as_deref()
                .and_then(command_preview::output)
        } else {
            None
        };
        Some(HistoryStep::ToolResult {
            name,
            failed,
            output,
            call_index: Some(index),
        })
    }

    pub(super) fn tool_status(&mut self, name: &str, status: &str, input: &Value) {
        self.tool_status_with_preview(name, status, input, None, None);
    }

    pub(super) fn tool_status_with_preview(
        &mut self,
        name: &str,
        status: &str,
        input: &Value,
        command: Option<String>,
        output: Option<String>,
    ) {
        if !valid_tool_name(name) {
            return;
        }
        let index = self.record_call(name, tool_detail(name, input), command);
        if matches!(status, "completed" | "error" | "failed") {
            self.pending.push(HistoryStep::ToolResult {
                name: name.into(),
                failed: status != "completed",
                call_index: Some(index),
                output,
            });
        }
    }

    pub(in crate::history) fn attach(&mut self, turn: Option<&mut Turn>) {
        if let Some(turn) = turn.filter(|t| t.role == "assistant") {
            turn.steps.append(&mut self.pending);
        }
    }

    pub(in crate::history) fn finish(&mut self, parsed: &mut native::Parsed) {
        self.calls.clear();
        self.server_searches.clear();
        self.attach(parsed.turns.last_mut().filter(|turn| {
            turn.text.is_empty() && (!turn.images.is_empty() || !turn.attachments.is_empty())
        }));
        if !self.pending.is_empty() {
            let mut turn = Turn::text("assistant", "", "");
            self.attach(Some(&mut turn));
            parsed.turns.push(turn);
        }
    }
}

pub(super) fn is_shell(name: &str) -> bool {
    matches!(
        name,
        "Bash"
            | "bash"
            | "Shell"
            | "shell"
            | "terminal"
            | "exec"
            | "run_shell_command"
            | "exec_command"
            | "run_command"
            | "shell_command"
            | "command_execution"
    )
}

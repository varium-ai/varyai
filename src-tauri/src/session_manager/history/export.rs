//! Local Markdown export from one complete, revision-checked native snapshot.
use super::*;
use crate::proxy::security::{runtime::audit_security_runtime, SecurityRuntimeConfig};
use crate::services::tool_risk::sanitize::transcript::redact_transcript_text;
use native::field;
use serde_json::Value;
use tauri_plugin_dialog::DialogExt;

const EMPTY: &str = "sessionHistory.exportMenu.empty";
const EXPORT_FAILED: &str = "sessionHistory.exportMenu.failed";

// Handoffs from older versions encode historical tool activity as assistant text.
// Their bodies can be truncated JSON with embedded attachments.
fn text_block(parsed: &mut native::Parsed, start: usize, role: &str, text: &str, tools: bool) {
    if role == "user" && native::runtime_text(text) {
        return;
    }
    if role == "assistant" && text.trim_start().starts_with("[Historical tool ") {
        if tools {
            if text.trim_end().ends_with("[truncated]") {
                parsed.complete = false;
            } else {
                parsed.turns.push(Turn::text(
                    "tool",
                    "Historical tool record (original details omitted)",
                    "",
                ));
            }
        }
        return;
    }
    if let Some(last) = parsed.turns[start..].last_mut().filter(|t| t.role == role) {
        last.text.push('\n');
        last.text.push_str(text);
    } else if !text.trim().is_empty() {
        parsed.turns.push(Turn::text(role, text, ""));
    }
}

pub(super) fn blocks(parsed: &mut native::Parsed, role: &str, content: &Value, tools: bool) {
    if !matches!(role, "user" | "assistant") {
        return;
    }
    let start = parsed.turns.len();
    if let Some(text) = content.as_str() {
        text_block(parsed, start, role, text, tools);
        return;
    }
    let Some(blocks) = content.as_array() else {
        parsed.complete = false;
        return;
    };
    for block in blocks {
        match field(block, "type") {
            "input_text" | "output_text" | "text" => match block["text"].as_str() {
                Some(text) => text_block(parsed, start, role, text, tools),
                None => parsed.complete = false,
            },
            "tool_use" if tools => tool(
                &mut parsed.turns,
                "call",
                field(block, "name"),
                &block["input"],
            ),
            "tool_result" if tools => tool(
                &mut parsed.turns,
                if block["is_error"] == true {
                    "error"
                } else {
                    "result"
                },
                "",
                &block["content"],
            ),
            "image" | "input_image" | "thinking" | "redacted_thinking" | "tool_use"
            | "tool_result" => (),
            _ => parsed.complete = false,
        }
    }
}

// Project only documented text fields. Unknown tools still contribute a call
// record without serializing arbitrary arguments, IDs or result envelopes.
pub(super) fn tool(turns: &mut Vec<Turn>, kind: &str, name: &str, body: &Value) {
    let mut note = match kind {
        "call" => String::from("Tool call"),
        "error" => String::from("Tool error"),
        _ => String::from("Tool result"),
    };
    if !name.is_empty()
        && name.len() <= 100
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.'))
    {
        note.push_str(" · ");
        note.push_str(name);
    }
    let mut append = |s: &str| {
        note.push('\n');
        note.push_str(s);
    };
    if kind == "call" {
        let decoded = body
            .as_str()
            .and_then(|s| serde_json::from_str::<Value>(s).ok());
        let args = decoded.as_ref().unwrap_or(body);
        let command = match name {
            "Bash" => args["command"].as_str(),
            "exec_command" => args["cmd"].as_str(),
            _ => None,
        };
        if let Some(s) = command {
            append(s);
        }
    } else if let Some(s) = body.as_str() {
        // Stringified result envelopes may contain media or private metadata.
        if !s.trim_start().starts_with(['{', '[']) {
            append(s);
        }
    } else if let Some(blocks) = body.as_array() {
        for block in blocks {
            if matches!(field(block, "type"), "text" | "output_text") {
                if let Some(s) = block["text"].as_str() {
                    append(s);
                }
            }
        }
    }
    turns.push(Turn::text("tool", &note, ""));
}

pub(super) fn markdown(
    root: &Path,
    agent: Agent,
    file: &FileEntry,
    revision: &str,
    tools: bool,
    policy: &SecurityRuntimeConfig,
) -> Result<String> {
    let home = store(root)?;
    let (bytes, whole) = read(&home, &file.path, MAX_BYTES)?;
    if !whole {
        return Err(UNSUPPORTED);
    }
    if digest(&bytes) != revision {
        return Err(STALE);
    }
    let parsed = native::decode_with_export(agent, &file.id, &bytes, true, Some(tools))?;
    if !parsed.complete
        || (agent == Agent::Codex
            && !publish::verified_history(root, &file.id, &parsed, bytes.len()))
    {
        return Err(UNSUPPORTED);
    }

    let project = parsed.cwd.as_deref().filter(|p| !p.is_empty());
    let mut out = String::new();
    for turn in parsed.turns {
        let heading = match turn.role.as_str() {
            "assistant" => "Assistant",
            "user" => "User",
            "tool" => "Historical tool record",
            _ => return Err(UNSUPPORTED),
        };
        let lower = turn.text.to_ascii_lowercase();
        let mut text = if ["data:image/", "<think>", "<thinking>"]
            .iter()
            .any(|tag| lower.contains(tag))
        {
            String::from("[omitted]")
        } else {
            redact_transcript_text(&turn.text, policy).ok_or(UNSUPPORTED)?
        };
        if let Some(project) = project {
            text = text.replace(project, "[project]");
            if project.contains('\\') {
                text = text.replace(&project.replace('\\', "/"), "[project]");
            }
        }
        out.push_str("## ");
        out.push_str(heading);
        out.push_str("\n\n");
        // Literal Markdown blocks keep HTML, links and remote images inert.
        for line in text.replace("\r\n", "\n").replace('\r', "\n").lines() {
            out.push_str("    ");
            out.push_str(line);
            out.push('\n');
        }
        out.push('\n');
        if out.len() > MAX_BYTES {
            return Err(UNSUPPORTED);
        }
    }
    if out.is_empty() {
        return Err(EMPTY);
    }
    Ok(out)
}

fn with_visible_markdown<T>(
    grant: &Grant,
    reference: &Reference,
    revision: &str,
    include_tools: bool,
    deliver: impl FnOnce(String) -> Result<T>,
) -> Result<T> {
    let file = locate(&store(&grant.root)?, &grant.root, reference)?;
    grant.finish(|| trash::ensure_visible(grant, &file.id))?;
    let policy = audit_security_runtime().ok_or(EXPORT_FAILED)?;
    let text = markdown(
        &grant.root,
        reference.agent,
        &file,
        revision,
        include_tools,
        &policy,
    )?;
    grant.finish(|| {
        trash::ensure_visible(grant, &file.id)?;
        deliver(text)
    })
}

#[tauri::command]
pub(crate) async fn native_history_markdown(
    reference: Reference,
    revision: String,
    include_tools: bool,
) -> Result<String> {
    tauri::async_runtime::spawn_blocking(move || {
        let grant = Grant::acquire(reference.agent)?;
        with_visible_markdown(&grant, &reference, &revision, include_tools, Ok)
    })
    .await
    .map_err(|_| EXPORT_FAILED)?
}

pub(super) fn write_markdown(path: &Path, text: &str) -> Result<()> {
    if !crate::session_manager::access::is_local_absolute(path)
        || !path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("md"))
    {
        return Err("sessionHistory.exportMenu.mdRequired");
    }
    crate::config::atomic_write_private(path, text.as_bytes()).map_err(|_| EXPORT_FAILED)
}

#[tauri::command]
pub(crate) async fn save_native_history_markdown(
    app: tauri::AppHandle,
    reference: Reference,
    revision: String,
    include_tools: bool,
) -> Result<bool> {
    tauri::async_runtime::spawn_blocking(move || {
        let grant = Grant::acquire(reference.agent)?;
        let Some(file) = app
            .dialog()
            .file()
            .add_filter("Markdown", &["md"])
            .set_file_name("conversation.md")
            .blocking_save_file()
        else {
            return Ok(false);
        };
        let path = file.into_path().map_err(|_| EXPORT_FAILED)?;
        with_visible_markdown(&grant, &reference, &revision, include_tools, |text| {
            write_markdown(&path, &text)
        })?;
        Ok(true)
    })
    .await
    .map_err(|_| EXPORT_FAILED)?
}

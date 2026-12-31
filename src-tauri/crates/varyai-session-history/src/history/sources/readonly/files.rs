use super::*;
pub(super) mod gemini;
mod visual_results;
use serde::de::{IgnoredAny, MapAccess, Visitor};
use serde::{Deserialize, Deserializer};
use std::fmt;

type Summary = (String, Option<String>, Option<String>);

fn field<'a>(v: &'a Value, key: &str) -> Option<&'a str> {
    v.get(key)?.as_str()
}

fn timestamp_text(v: &Value) -> Option<String> {
    for key in ["timestamp", "ts", "created_at"] {
        let Some(value) = v.get(key) else {
            continue;
        };
        if let Some(s) = value.as_str().filter(|s| !s.is_empty()) {
            return Some(s.to_owned());
        }
        if let Some(n) = value.as_i64() {
            return Some(n.to_string());
        }
        if let Some(n) = value.as_f64().filter(|n| n.is_finite()) {
            return Some(n.to_string());
        }
    }
    None
}

fn stem(p: &Path) -> Result<&str> {
    compression::logical(p)
        .file_stem()
        .and_then(|s| s.to_str())
        .ok_or(STALE)
}

fn cwd(v: &Value) -> Option<String> {
    field(v, "cwd")
        .or_else(|| field(v, "directory"))
        .or_else(|| field(v, "workDir"))
        .filter(|s| !s.is_empty() && s.len() <= 8192 && !s.chars().any(char::is_control))
        .map(str::to_owned)
}

pub(super) fn deepseek_version(name: &str) -> Option<(u32, bool)> {
    let path = Path::new(name);
    let (version, _) =
        deepseek_harness::parse_session_filename(compression::logical(path).to_str()?)?;
    Some((version, compression::packed(path)))
}

pub(super) fn latest_versions(paths: &mut Vec<(PathBuf, u64)>) {
    let mut latest = HashMap::new();
    for (p, time) in paths.drain(..) {
        let Some((version, compressed)) = p
            .file_name()
            .and_then(|n| n.to_str())
            .and_then(deepseek_version)
        else {
            continue;
        };
        let key = p.parent().map(Path::to_owned);
        let rank = (version, time, !compressed);
        let chosen = latest.entry(key).or_insert_with(|| (rank, p.clone()));
        if rank > chosen.0 {
            *chosen = (rank, p);
        }
    }
    paths.extend(latest.into_values().map(|((_, time, _), p)| (p, time)));
}

// Gemini's filename may contain only an ID prefix. Read the top-level ID before the
// messages array, even when a long transcript ends outside the bounded header.
struct GeminiId<'a>(&'a mut Option<String>);
impl<'de> Visitor<'de> for GeminiId<'_> {
    type Value = ();
    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Gemini session")
    }
    fn visit_map<M: MapAccess<'de>>(self, mut map: M) -> std::result::Result<(), M::Error> {
        while let Some(key) = map.next_key::<String>()? {
            if key == "sessionId" {
                *self.0 = Some(map.next_value()?);
                break;
            }
            if key == "messages" {
                break;
            }
            map.next_value::<IgnoredAny>()?;
        }
        Ok(())
    }
}

fn gemini_id(bytes: &[u8], whole: bool) -> Result<String> {
    let mut id = None;
    let _ = serde_json::Deserializer::from_slice(bytes).deserialize_map(GeminiId(&mut id));
    if let Some(id) = id {
        return Ok(id);
    }
    if whole {
        #[derive(Deserialize)]
        struct Header {
            #[serde(rename = "sessionId")]
            id: String,
        }
        return serde_json::from_slice::<Header>(bytes)
            .map(|h| h.id)
            .map_err(|_| UNSUPPORTED);
    }
    Err(UNSUPPORTED)
}

fn first(bytes: &[u8], whole: bool) -> Result<Value> {
    let line = bytes
        .split_inclusive(|b| *b == b'\n')
        .find(|l| !l.iter().all(u8::is_ascii_whitespace))
        .ok_or(UNSUPPORTED)?;
    if !whole && !line.ends_with(b"\n") {
        return Err(UNSUPPORTED);
    }
    serde_json::from_slice(line).map_err(|_| UNSUPPORTED)
}

fn header(agent: Agent, path: &Path, v: &Value) -> Result<Summary> {
    let kind = field(v, "type");
    let directory = path
        .parent()
        .and_then(Path::file_name)
        .and_then(|n| n.to_str())
        .ok_or(STALE)?;
    let id = match agent {
        Agent::Openclaw if kind == Some("session") => field(v, "id").ok_or(UNSUPPORTED)?,
        Agent::DeepseekHarness if kind == Some("session") && field(v, "id") == Some(directory) => {
            directory
        }
        Agent::Hermes if matches!(kind, Some("session" | "init")) => field(v, "id")
            .or_else(|| field(v, "sessionId"))
            .or_else(|| field(v, "session_id"))
            .ok_or(UNSUPPORTED)?,
        Agent::Hermes
            if field(v, "role").is_some()
                || (kind == Some("message") && v["message"]["role"].is_string()) =>
        {
            stem(path)?
        }
        Agent::Workbuddy | Agent::WorkbuddyAi
            if field(v, "sessionId") == Some(stem(path)?)
                && matches!(
                    kind,
                    Some(
                        "message"
                            | "session-meta"
                            | "custom-title"
                            | "ai-title"
                            | "function_call"
                            | "function_call_result"
                            | "reasoning"
                    )
                ) =>
        {
            stem(path)?
        }
        Agent::ClaudeDesktop | Agent::Qoder
            if field(v, "sessionId") == Some(stem(path)?)
                && matches!(
                    kind,
                    Some("user" | "assistant" | "ai-title" | "custom-title" | "summary" | "system")
                ) =>
        {
            stem(path)?
        }
        Agent::Qoder
            if matches!(kind, Some("session_meta" | "runtime-config"))
                && field(v, "sessionId") == Some(stem(path)?) =>
        {
            stem(path)?
        }
        Agent::Qwen
            if field(v, "sessionId") == Some(stem(path)?)
                && v["uuid"].is_string()
                && kind.is_some() =>
        {
            stem(path)?
        }
        Agent::Kimi if v.is_object() && field(v, "sessionId").is_none_or(|id| id == directory) => {
            directory
        }
        _ => return Err(UNSUPPORTED),
    };
    if !valid_id(id) {
        return Err(UNSUPPORTED);
    }
    let title = label(
        field(v, "title")
            .or_else(|| field(v, "customTitle"))
            .or_else(|| field(v, "aiTitle")),
    );
    Ok((id.to_owned(), title, cwd(v)))
}

fn identity(agent: Agent, path: &Path, buf: &[u8], whole: bool) -> Result<Summary> {
    if matches!(
        agent,
        Agent::ClaudeDesktop | Agent::Qoder | Agent::Workbuddy | Agent::WorkbuddyAi | Agent::Qwen
    ) {
        // The first line can be an unlabelled file snapshot. The following header
        // records may supply the project's directory or the user's preferred title.
        let bounded = &buf[..HEAD.min(buf.len())];
        let mut summary = None;
        let mut custom = None;
        let mut generated = None;
        let expected = stem(path)?;
        for record in records(bounded, whole && buf.len() <= HEAD).take(128) {
            let v = record?;
            if field(&v, "sessionId").is_some_and(|id| id != expected) {
                return Err(STALE);
            }
            if summary.is_none() {
                summary = header(agent, path, &v).ok();
            }
            if field(&v, "sessionId") == Some(expected) && v["isSidechain"] != true {
                match field(&v, "type") {
                    Some("custom-title") => custom = label(field(&v, "customTitle")),
                    Some("ai-title") => generated = label(field(&v, "aiTitle")),
                    _ => (),
                }
                if let Some((_, _, dir)) = &mut summary {
                    if dir.is_none() {
                        *dir = cwd(&v);
                    }
                }
            }
        }
        let (id, title, dir) = summary.ok_or(UNSUPPORTED)?;
        return Ok((id, custom.or(generated).or(title), dir));
    }
    header(agent, path, &first(buf, whole)?)
}

pub(super) fn gemini_metadata(
    buf: &[u8],
    id: &str,
    journal: bool,
    parsed: &mut native::Parsed,
    include_activity: bool,
) -> Result<Option<String>> {
    if journal {
        let rows = gemini::read_journal(buf, id, parsed)?;
        Ok(gemini::messages(rows.values(), parsed, include_activity))
    } else {
        let doc: Value = serde_json::from_slice(buf).map_err(|_| UNSUPPORTED)?;
        if field(&doc, "sessionId") != Some(id) {
            return Err(STALE);
        }
        parsed.title = label(field(&doc, "summary"));
        let rows = doc["messages"].as_array().ok_or(UNSUPPORTED)?;
        parsed.countable_history &= rows.len() <= MAX_RECORDS;
        Ok(gemini::messages(rows.iter(), parsed, include_activity))
    }
}

fn hermes_export_id(path: &Path) -> Option<&str> {
    let file = compression::logical(path);
    (file.extension()? == "json").then_some(())?;
    file.file_stem()?
        .to_str()?
        .strip_prefix("session_")
        .filter(|id| valid_id(id))
}

fn hermes_export(buf: &[u8], whole: bool, id: &str) -> Result<(native::Parsed, Option<String>)> {
    if !whole {
        return Err("sessionHistory.limit");
    }
    let doc: Value = serde_json::from_slice(buf).map_err(|_| UNSUPPORTED)?;
    if field(&doc, "session_id") != Some(id) {
        return Err(STALE);
    }
    let messages = doc["messages"].as_array().ok_or(UNSUPPORTED)?;
    let mut parsed = native::Parsed::empty(false, None);
    parsed.native_prompt_count = (messages.len() <= MAX_RECORDS
        && doc["parent_session_id"].is_null())
    .then(|| messages.iter().filter(|m| m["role"] == "user").count());
    for msg in messages.iter().take(MAX_RECORDS) {
        let at = timestamp_text(msg);
        message(
            &mut parsed,
            field(msg, "role"),
            &msg["content"],
            at.as_deref(),
        );
    }
    Ok((parsed, field(&doc, "model").and_then(usage::recorded_model)))
}

pub(super) fn summary(
    agent: Agent,
    home: &Dir,
    path: &Path,
    scan: &mut Scan,
) -> Result<Option<(Summary, Option<String>)>> {
    if !matches_path(agent, path) {
        return Ok(None);
    }
    if let Some(id) = (agent == Agent::Hermes)
        .then(|| hermes_export_id(path))
        .flatten()
    {
        let (buf, whole) = scan.prefix(home, path, MAX_BYTES)?;
        let (parsed, model) = hermes_export(&buf, whole, id)?;
        return Ok(Some(((id.to_owned(), parsed.title, parsed.cwd), model)));
    }
    let (buf, whole) = scan.prefix(home, path, HEAD)?;
    if matches!(agent, Agent::Workbuddy | Agent::WorkbuddyAi)
        && whole
        && buf.iter().all(u8::is_ascii_whitespace)
    {
        // The filename binds this empty native journal to its index row.
        return Ok(Some(((stem(path)?.to_owned(), None, None), None)));
    }
    if agent == Agent::Gemini {
        let journal = compression::logical(path)
            .extension()
            .is_some_and(|ext| ext == "jsonl");
        let identify = if journal {
            gemini::journal_id
        } else {
            gemini_id
        };
        let (buf, whole, id) = match identify(&buf, whole) {
            Ok(id) => (buf, whole, id),
            Err(_)
                if !whole && checked(home, path)?.len() <= MAX_BYTES.min(scan.remaining) as u64 =>
            {
                let (full, whole) = scan.prefix(home, path, MAX_BYTES)?;
                let id = identify(&full, whole)?;
                (full, whole, id)
            }
            Err(e) => return Err(e),
        };
        let cwd = path
            .parent()
            .and_then(Path::parent)
            .and_then(|p| scan.prefix(home, &p.join(".project_root"), 8192).ok())
            .and_then(|(b, whole)| whole.then(|| String::from_utf8(b).ok()).flatten())
            .map(|s| s.trim().to_owned())
            .filter(|s| !s.is_empty() && !s.chars().any(char::is_control));
        let mut parsed = native::Parsed::empty(false, None);
        let model = if whole {
            gemini_metadata(&buf, &id, journal, &mut parsed, false)?
        } else {
            None
        };
        return Ok(Some(((id, parsed.title, cwd), model)));
    }
    let (id, mut title, mut dir) = if agent == Agent::Kimi {
        let parent = path.parent().ok_or(STALE)?;
        if compression::find(home, &parent.join("agents/main/wire.jsonl"))?.is_none() {
            return Ok(None);
        }
        let v: Value = serde_json::from_slice(&buf).map_err(|_| UNSUPPORTED)?;
        header(agent, path, &v)?
    } else {
        match identity(agent, path, &buf, whole) {
            Err(_) if agent == Agent::Qwen && !whole => {
                let (larger, whole) = scan.prefix(home, path, MAX_BYTES)?;
                identity(agent, path, &larger, whole)?
            }
            result => result?,
        }
    };
    if agent == Agent::Qwen {
        let sidecar = compression::logical(path).with_extension("title.json");
        if let Ok((buf, true)) = scan.prefix(home, &sidecar, HEAD) {
            if let Ok(v) = serde_json::from_slice::<Value>(&buf) {
                title = label(field(&v, "displayName")).or(title);
            }
        }
    }
    if dir.is_none() && matches!(agent, Agent::Workbuddy | Agent::WorkbuddyAi) {
        let metadata = compression::logical(path).with_extension("meta.json");
        if let Ok(Some(metadata)) = compression::find(home, &metadata) {
            if let Ok((buf, true)) = scan.prefix(home, &metadata, HEAD) {
                if let Ok(v) = serde_json::from_slice::<Value>(&buf) {
                    if field(&v, "sessionId").is_none_or(|s| s == id) {
                        dir = cwd(&v);
                    }
                }
            }
        }
    }
    let mut index_model = None;
    if agent == Agent::ClaudeDesktop {
        let container = path.ancestors().nth(4).ok_or(STALE)?;
        let meta = container.with_extension("json");
        if let Ok(Some(meta)) = compression::find(home, &meta) {
            if let Ok((b, true)) = scan.prefix(home, &meta, HEAD) {
                if let Ok(v) = serde_json::from_slice::<Value>(&b) {
                    if field(&v, "sessionId") == container.file_name().and_then(|n| n.to_str())
                        && field(&v, "cliSessionId") == Some(&id)
                    {
                        title = label(field(&v, "title")).or(title);
                        index_model = field(&v, "model").and_then(usage::recorded_model);
                    }
                }
            }
        }
    }
    if agent == Agent::Openclaw {
        let index = path.with_file_name("sessions.json");
        if !scan.names.contains_key(&index) {
            let names = scan
                .prefix(home, &index, 1024 * 1024)
                .ok()
                .filter(|(_, whole)| *whole)
                .and_then(|(b, _)| {
                    serde_json::from_slice::<serde_json::Map<String, Value>>(&b).ok()
                })
                .map(|entries| {
                    entries
                        .into_iter()
                        .filter_map(|(_, v)| {
                            let card: OpenclawSession = serde_json::from_value(v).ok()?;
                            Some((card.session_id.clone(), card))
                        })
                        .collect()
                })
                .unwrap_or_default();
            scan.names.insert(index.clone(), names);
        }
        if let Some(card) = scan.names.get(&index).and_then(|m| m.get(&id)) {
            title = label(card.display_name.as_deref()).or(title);
            index_model = card.model.as_deref().and_then(usage::recorded_model);
        }
    }
    if agent == Agent::Openclaw && title.is_none() {
        for row in records(&buf, whole)
            .flatten()
            .take_while(|r| r["type"] != "session" || r["id"] == id)
        {
            if row["type"] == "message" && row["message"]["role"] == "user" {
                let mut parsed = native::Parsed::empty(false, None);
                message(&mut parsed, Some("user"), &row["message"]["content"], None);
                if parsed.title.is_some() {
                    title = parsed.title;
                    break;
                }
            }
        }
    }
    if agent == Agent::DeepseekHarness {
        for line in buf.split(|b| *b == b'\n') {
            if let Ok(record) = serde_json::from_slice::<Value>(line) {
                update_deepseek_title(&mut title, &id, &record);
            }
        }
    }
    let model = if agent == Agent::DeepseekHarness {
        None // Its card reader handles both plain and compressed step journals.
    } else if agent == Agent::Kimi {
        let wire = compression::find(
            home,
            &path.parent().ok_or(STALE)?.join("agents/main/wire.jsonl"),
        )?
        .ok_or(STALE)?;
        scan.prefix(home, &wire, HEAD)
            .ok()
            .and_then(|(buf, whole)| journal_model(agent, &id, home, &wire, &buf, whole, scan))
    } else {
        journal_model(agent, &id, home, path, &buf, whole, scan)
    };
    Ok(Some(((id, title, dir), model.or(index_model))))
}

pub(super) fn journal_model(
    agent: Agent,
    id: &str,
    home: &Dir,
    path: &Path,
    head: &[u8],
    whole: bool,
    scan: &mut Scan,
) -> Option<String> {
    let limit = HEAD.min(scan.remaining);
    let tail = if !whole && compression::packed(path) {
        scan.prefix(home, path, MAX_BYTES)
            .map_or_else(|_| Vec::new(), |(bytes, _)| bytes)
    } else if !whole && limit > 0 {
        scan.remaining -= limit;
        titles::tail(home, path, limit).unwrap_or_default()
    } else {
        Vec::new()
    };
    let mut selection = None;
    for line in tail
        .split(|b| *b == b'\n')
        .rev()
        .chain(head.split(|b| *b == b'\n').rev())
    {
        let Ok(row) = serde_json::from_slice::<Value>(line) else {
            continue;
        };
        let msg = &row["message"];
        let kind = field(&row, "type");
        if field(&row, "sessionId").is_some_and(|s| s != id)
            || row["isSidechain"] == true
            || row["isMeta"] == true
            || (agent == Agent::Qwen
                && (!row["agentId"].is_null() || !row["backgroundTurn"].is_null()))
            || (agent == Agent::Kimi && field(&row, "agentId").is_some_and(|s| s != "main"))
        {
            continue;
        }
        let (reply, configured) = match agent {
            Agent::Workbuddy | Agent::WorkbuddyAi
                if kind == Some("message") && row["role"] == "assistant" =>
            {
                (
                    field(&row["providerData"], "model"),
                    field(&row["providerData"], "requestModelName")
                        .or(field(&row["providerData"], "requestModelId")),
                )
            }
            Agent::Qwen | Agent::Qoder | Agent::ClaudeDesktop
                if kind == Some("assistant")
                    && field(msg, "role").is_none_or(|r| {
                        r == "assistant" || (agent == Agent::Qwen && r == "model")
                    }) =>
            {
                (field(msg, "model").or(field(&row, "model")), None)
            }
            Agent::Qwen if kind == Some("user") => {
                (None, field(&row["executionContext"], "modelId"))
            }
            Agent::Qoder if matches!(kind, Some("runtime-config" | "session_meta")) => {
                (None, field(&row, "model"))
            }
            Agent::Openclaw | Agent::Hermes
                if kind == Some("message") && msg["role"] == "assistant" =>
            {
                (field(msg, "model"), None)
            }
            Agent::Openclaw if kind == Some("model_change") => (None, field(&row, "modelId")),
            Agent::Hermes | Agent::DoubaoWork if row["role"] == "assistant" => {
                (field(&row, "model"), None)
            }
            Agent::Hermes if matches!(kind, Some("session" | "init")) => {
                (None, field(&row, "model"))
            }
            Agent::Kimi if kind == Some("usage.record") => (field(&row, "model"), None),
            Agent::Kimi if kind == Some("llm.request") => (None, field(&row, "model")),
            Agent::Kimi if matches!(kind, Some("profile.bind" | "config.update")) => {
                (None, field(&row, "modelAlias"))
            }
            _ => continue,
        };
        if let Some(name) = reply.and_then(usage::recorded_model) {
            return Some(name);
        }
        if selection.is_none() {
            selection = configured.and_then(usage::recorded_model);
        }
    }
    selection
}

pub(super) fn update_deepseek_title(title: &mut Option<String>, id: &str, record: &Value) {
    let candidate = match field(record, "type") {
        Some("session/title") => record
            .pointer("/data/title")
            .and_then(Value::as_str)
            .and_then(|s| titles::label(s, id)),
        Some("user/message") if title.is_none() && deepseek_harness::is_user_prompt(record) => {
            record
                .pointer("/data/content")
                .or_else(|| record.pointer("/data/message/content"))
                .and_then(|content| titles::label(&visible_text(content), id))
        }
        _ => None,
    };
    if let Some(candidate) = candidate {
        *title = Some(candidate);
    }
}

pub(super) fn message(
    parsed: &mut native::Parsed,
    role: Option<&str>,
    content: &Value,
    at: Option<&str>,
) {
    let Some(role @ ("user" | "assistant")) = role else {
        return;
    };
    let Some(parts) = content.as_array() else {
        push_text(parsed, role, content.as_str().unwrap_or_default(), at);
        return;
    };
    // Only top-level visible content belongs to the transcript. Never recurse
    // into tool results, hidden reasoning, or arbitrary tool arguments.
    let mut start = 0;
    if role == "assistant" {
        for (index, part) in parts.iter().enumerate() {
            if let Some(url) = native::claude_widget_preview(part) {
                visible_message(parsed, role, &parts[start..index], at);
                push_media(parsed, role, "", vec![url], at);
                start = index + 1;
            }
        }
    }
    visible_message(parsed, role, &parts[start..], at);
}

// Fold only text preceding a native tool call. Keep trailing text and visual
// blocks in the normal message renderer, including inline Claude widgets.
fn assistant_steps(
    parsed: &mut native::Parsed,
    steps: &mut steps::Steps,
    content: &Value,
    at: Option<&str>,
    call_kind: &str,
) {
    let before = parsed.turns.len();
    if let Some(parts) = content.as_array() {
        let last_call = parts.iter().rposition(|p| {
            p["type"] == call_kind
                && native::visible_visual_block(p)
                && field(p, "name").is_some_and(valid_tool_name)
                && p["name"] != "mcp__visualize__show_widget"
        });
        let mut visible = Vec::new();
        for (i, p) in parts.iter().enumerate() {
            if !native::visible_visual_block(p) {
                continue;
            }
            match field(p, "type") {
                Some("thinking" | "redacted_thinking" | "reasoning") => steps.thinking(),
                Some("server_tool_use" | "web_search_tool_result") if call_kind == "tool_use" => {
                    steps.server_search(p);
                }
                Some(kind) if kind == call_kind => {
                    steps.shell_call(
                        field(p, "id"),
                        field(p, "name"),
                        p.get("input").unwrap_or(&p["arguments"]),
                    );
                    if p["name"] == "mcp__visualize__show_widget" {
                        visible.push(p.clone());
                    }
                }
                _ if last_call.is_some_and(|end| i < end)
                    && visible_part(p).is_some_and(|text| steps.progress(text)) =>
                {
                    continue;
                }
                _ => visible.push(p.clone()),
            }
        }
        message(parsed, Some("assistant"), &Value::Array(visible), at);
    } else {
        message(parsed, Some("assistant"), content, at);
    }
    steps.attach(parsed.turns.get_mut(before));
}

fn visible_message(parsed: &mut native::Parsed, role: &str, parts: &[Value], at: Option<&str>) {
    let text = parts
        .iter()
        .filter_map(visible_part)
        .collect::<Vec<_>>()
        .join("\n");
    push_media(parsed, role, &text, part_images(parts), at);
}

fn qoder_shell_steps(steps: &mut steps::Steps, role: &str, msg: &Value) {
    if !native::visible_visual_block(msg) {
        return;
    }
    for part in msg["content"].as_array().into_iter().flatten() {
        if !native::visible_visual_block(part) {
            continue;
        }
        match (role, field(part, "type")) {
            ("assistant", Some("tool_use")) if part["name"] == "Bash" => {
                steps.terminal_call("Bash", field(part, "id"), &part["input"]);
            }
            ("user", Some("tool_result")) => steps.terminal_result(
                "Bash",
                field(part, "tool_use_id"),
                part["is_error"] == true,
                &part["content"],
            ),
            _ => (),
        }
    }
}

pub(super) fn openclaw_steps(steps: &mut steps::Steps, msg: &Value) {
    if !native::visible_visual_block(msg) {
        return;
    }
    match field(msg, "role") {
        Some("assistant") => {
            for call in msg["content"].as_array().into_iter().flatten() {
                if call["type"] == "toolCall"
                    && call["name"] == "exec"
                    && native::visible_visual_block(call)
                    && call["partialArgs"].is_null()
                {
                    steps.terminal_call("exec", field(call, "id"), &call["arguments"]);
                }
            }
        }
        Some("toolResult") if msg["toolName"] == "exec" => steps.terminal_result(
            "exec",
            field(msg, "toolCallId"),
            msg["isError"] == true,
            &msg["content"],
        ),
        _ => (),
    }
}

pub(super) fn hermes_calls(steps: &mut steps::Steps, calls: &Value) {
    for call in calls.as_array().into_iter().flatten() {
        if call["type"] == "function"
            && call["function"]["name"] == "terminal"
            && native::visible_visual_block(call)
        {
            steps.terminal_call(
                "terminal",
                field(call, "id"),
                &call["function"]["arguments"],
            );
        }
    }
}

fn part_images(parts: &[Value]) -> Vec<String> {
    parts
        .iter()
        .filter(|part| native::is_image_block(part))
        .map(native::image_data_url)
        .collect()
}

pub(super) fn content_images(content: &Value) -> Vec<String> {
    content
        .as_array()
        .map(|parts| part_images(parts))
        .unwrap_or_default()
}

// Qoder appends a localized file list to the prompt even when the journal
// already contains the image. Match the session-owned cache layout as text.
fn qoder_cached_image(path: &str, session: &str) -> bool {
    let normalized = path.trim().replace('\\', "/");
    let mut parts = normalized.rsplit('/');
    let Some(file) = parts.next() else {
        return false;
    };
    let path = Path::new(file);
    images::is_raster_extension(path)
        && path
            .file_stem()
            .and_then(|s| s.to_str())
            .is_some_and(canonical_id)
        && parts.next() == Some(session)
        && parts.next() == Some("images")
        && parts
            .next()
            .is_some_and(|dir| !matches!(dir, "" | "." | ".."))
        && parts.next() == Some("tmp")
        && matches!(parts.next(), Some(".qoder-cn" | ".qoder"))
}

fn qoder_prompt(text: &str, session: &str, images: &[String]) -> Option<String> {
    if images.is_empty() {
        return None;
    }
    let newline = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let (prompt, trailer) = text
        .trim_end()
        .rsplit_once(&newline.repeat(2))
        .unwrap_or(("", text.trim_end()));
    let mut lines = trailer.lines();
    let heading = lines.next()?;
    let prefix = match heading {
        "附件引用：" => "- 文件：",
        "Attachment references:" => "- File:",
        _ => return None,
    };
    let mut kept = Vec::new();
    let mut removed = 0;
    for line in lines {
        let path = line.strip_prefix(prefix)?;
        if qoder_cached_image(path, session) {
            removed += 1;
        } else {
            kept.push(line);
        }
    }
    if removed == 0 || removed != images.len() || !images.iter().all(|url| native::valid_image(url))
    {
        return None;
    }
    let mut cleaned = prompt.to_owned();
    if !kept.is_empty() {
        if !cleaned.is_empty() {
            cleaned.push_str(&newline.repeat(2));
        }
        cleaned.push_str(heading);
        for line in kept {
            cleaned.push_str(newline);
            cleaned.push_str(line);
        }
    }
    Some(cleaned)
}

fn qoder_user(parsed: &mut native::Parsed, text: &str, row: &Value, at: Option<&str>) {
    let images = content_images(&row["message"]["content"]);
    let cleaned = qoder_prompt(text, native::field(row, "sessionId"), &images);
    push_media(
        parsed,
        "user",
        cleaned.as_deref().unwrap_or(text),
        images,
        at,
    );
}

fn workbuddy_prompt(text: &str) -> Option<&str> {
    let mut rest = text.trim();
    while rest.starts_with("<system-reminder>") || rest.starts_with("<system-reminder ") {
        rest = rest.split_once("</system-reminder>")?.1.trim_start();
    }
    if let Some(body) = rest.strip_prefix("<user_query>") {
        return body.trim_end().strip_suffix("</user_query>").map(str::trim);
    }
    Some(rest)
}

fn workbuddy_user_text(content: &Value) -> String {
    let uploads = content
        .as_array()
        .into_iter()
        .flatten()
        .filter(|part| part["type"] == "image_blob_ref" && native::visible_visual_block(part))
        .filter_map(|part| field(part, "original_filename"))
        .take(16)
        .collect::<Vec<_>>();
    let mut paired = false;
    let mut words = Vec::new();
    for part in visible_parts(content).filter_map(workbuddy_prompt) {
        if paired && part.starts_with("<image_local_path>") && part.ends_with("</image_local_path>")
        {
            continue;
        }
        let mut body = part;
        for (index, name) in uploads.iter().enumerate().rev() {
            let marker = format!("@image#{}:{name}", index + 1);
            if let Some(prefix) = body.strip_suffix(&marker) {
                paired = true;
                body = prefix.trim_end();
            }
        }
        words.push(body);
    }
    words.join("\n")
}

fn deepseek_prompt(parsed: &mut native::Parsed, content: &Value, at: Option<&str>) {
    let text = visible_text(content);
    let mut turn = Turn::text("user", &text, at.unwrap_or_default());
    for part in content
        .as_array()
        .into_iter()
        .flatten()
        .filter(|part| native::is_image_block(part) && native::visible_visual_block(part))
    {
        let attachment = &part["attachment"];
        if let Some(hash) =
            field(attachment, "attachmentId").and_then(|id| id.strip_prefix("sha256:"))
        {
            turn.attachments.push(images::Attachment::DeepSeek {
                hash: hash.to_owned(),
                mime: native::field(attachment, "mediaType").into(),
                size: attachment["bytes"].as_u64().unwrap_or_default(),
            });
        } else {
            turn.images.push(native::image_data_url(part));
        }
    }
    if !turn.images.is_empty() || !turn.attachments.is_empty() {
        parsed.complete = false;
    } else if text.trim().is_empty() {
        return;
    }
    if parsed.title.is_none() {
        parsed.title = label(Some(&text));
    }
    parsed.turns.push(turn);
}

fn record_prompt(parsed: &mut native::Parsed) {
    if let Some(count) = &mut parsed.native_prompt_count {
        *count += 1;
    }
}

fn has_attachment(content: &Value) -> bool {
    content.as_array().into_iter().flatten().any(|part| {
        part.get("inlineData").is_some()
            || part.get("fileData").is_some()
            || matches!(
                field(part, "type"),
                Some("image" | "image_url" | "input_image" | "file" | "input_file")
            )
    })
}

pub(super) fn visible_text(content: &Value) -> String {
    visible_parts(content).collect::<Vec<_>>().join("\n")
}

fn visible_part(part: &Value) -> Option<&str> {
    if part["thought"] == true
        || !matches!(
            field(part, "type"),
            None | Some("text" | "input_text" | "output_text")
        )
    {
        return None;
    }
    field(part, "text")
}

fn visible_parts(content: &Value) -> impl Iterator<Item = &str> {
    content.as_str().into_iter().chain(
        content
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(visible_part),
    )
}

fn push_text(parsed: &mut native::Parsed, role: &str, text: &str, at: Option<&str>) {
    push_media(parsed, role, text, vec![], at);
}

fn push_media(
    parsed: &mut native::Parsed,
    role: &str,
    text: &str,
    images: Vec<String>,
    at: Option<&str>,
) {
    if text.trim().is_empty() && images.is_empty() {
        return;
    }
    if role == "user" && parsed.title.is_none() {
        parsed.title = label(Some(text));
    }
    let mut turn = Turn::text(role, text, at.unwrap_or_default());
    if !images.is_empty() {
        parsed.complete = false;
        turn.images = images;
    }
    parsed.turns.push(turn);
}

fn whole_journal(buf: &[u8], whole: bool) -> bool {
    whole
        && !buf.is_empty()
        && buf
            .split_inclusive(|b| *b == b'\n')
            .take(MAX_RECORDS + 1)
            .count()
            <= MAX_RECORDS
}

fn records(buf: &[u8], whole: bool) -> impl Iterator<Item = Result<Value>> + '_ {
    buf.split_inclusive(|b| *b == b'\n')
        .take(MAX_RECORDS)
        .take_while(move |l| whole || l.ends_with(b"\n"))
        .filter(|l| !l.iter().all(u8::is_ascii_whitespace))
        .map(|l| serde_json::from_slice(l).map_err(|_| UNSUPPORTED))
}

fn kimi_wire(parsed: &mut native::Parsed, wire: &Path, buf: &[u8], whole: bool) -> Result<()> {
    let mut prompts = 0;
    let mut media = visual_results::Kimi::new(wire)?;
    let mut steps = steps::Steps::default();
    let mut parents = HashMap::new();
    for record in records(buf, whole) {
        let v = record?;
        if field(&v, "agentId").is_some_and(|id| id != "main") {
            continue;
        }
        let time = v["time"].as_i64().filter(|n| *n > 0).map(|n| n.to_string());
        let at = time.as_deref().or_else(|| field(&v, "time"));
        match field(&v, "type") {
            Some("turn.prompt" | "turn.steer") if v["origin"]["kind"] == "user" => {
                prompts += 1;
                steps.finish(parsed);
                parents.clear();
                media.message(parsed, "user", &v["input"], at);
            }
            Some("context.append_loop_event") => {
                let event = &v["event"];
                if !native::visible_visual_block(event) {
                    continue;
                }
                let id = field(event, "toolCallId").filter(|s| !s.is_empty() && s.len() <= 256);
                match field(event, "type") {
                    Some("content.part")
                        if event["part"]["type"] == "think"
                            && native::visible_visual_block(&event["part"]) =>
                    {
                        steps.thinking()
                    }
                    Some("tool.call") => {
                        if let (Some(key), Some(name), Some(parent)) = (
                            id,
                            field(event, "name").filter(|name| valid_tool_name(name)),
                            field(event, "uuid"),
                        ) {
                            if name != "ReadMediaFile" {
                                steps.fold_update(parsed);
                            }
                            parents.insert(key.to_owned(), parent.to_owned());
                            steps.shell_call(id, Some(name), &event["args"]);
                        }
                    }
                    Some("tool.result") => {
                        if let Some(key) = id {
                            if !parents.get(key).is_some_and(|p| event["parentUuid"] == *p) {
                                continue;
                            }
                            parents.remove(key);
                            if native::visible_visual_block(&event["result"]) {
                                let failed = event["result"]["isError"] == true;
                                if let Some(slot) = media.read_slot(key) {
                                    if let Some(result) = steps.take_result(id, failed) {
                                        parsed.turns[slot].steps.push(result);
                                    }
                                } else {
                                    steps.shell_result(id, failed, &event["result"]["output"]);
                                }
                            }
                        }
                    }
                    _ => (),
                }
                let before = parsed.turns.len();
                media.event(parsed, event, at);
                if matches!(field(event, "type"), Some("content.part" | "tool.call")) {
                    steps.attach(parsed.turns.get_mut(before));
                }
            }
            Some("context.append_message")
                if v.get("time").is_none_or(|t| t.as_i64() == Some(0)) =>
            {
                if v["message"]["role"] == "user" {
                    prompts += 1;
                }
                if let Some(role @ ("user" | "assistant")) = field(&v["message"], "role") {
                    if role == "user" {
                        steps.finish(parsed);
                        parents.clear();
                    }
                    let before = parsed.turns.len();
                    media.message(parsed, role, &v["message"]["content"], None);
                    steps.attach(parsed.turns.get_mut(before));
                }
            }
            Some(k) if k.contains("fork") || k.contains("compact") || k.contains("restore") => {
                parsed.countable_history = false
            }
            None => parsed.countable_history = false,
            _ => (),
        }
    }
    media.finish(parsed);
    steps.finish(parsed);
    parsed.native_prompt_count =
        (whole_journal(buf, whole) && (prompts > 0 || !parsed.turns.is_empty())).then_some(prompts);
    Ok(())
}

// Qwen resumes from the last conversation record and follows its parent links.
// Side-channel snapshots have their own chains and never select the active leaf.
fn qwen_branch(parsed: &mut native::Parsed, buf: &[u8], whole: bool, id: &str) -> Result<()> {
    // Qwen 1.x journals use content blocks and explicit active-leaf records.
    // Older releases retain parts-based records in the chats directory.
    let content_journal = records(buf, whole).any(|record| {
        record.is_ok_and(|v| {
            matches!(field(&v, "type"), Some("user" | "assistant"))
                && v["message"].get("content").is_some()
                && v["message"].get("parts").is_none()
        })
    });
    if content_journal {
        return claude_branch(Agent::Qwen, parsed, buf, whole, id);
    }
    if !whole_journal(buf, whole) {
        return Ok(());
    }
    let mut nodes = HashMap::<String, Vec<Value>>::new();
    let mut leaf = None;
    for record in records(buf, whole) {
        let v = record?;
        if field(&v, "sessionId") != Some(id) {
            return Err(STALE);
        }
        if field(&v, "type") == Some("system")
            && matches!(
                field(&v, "subtype"),
                Some(
                    "session_artifact_event"
                        | "session_artifact_snapshot"
                        | "session_sources_snapshot"
                        | "managed_session_header_v1"
                        | "managed_session_event_v1"
                        | "managed_session_commit_v1"
                )
            )
        {
            continue;
        }
        let Some(key) = field(&v, "uuid").filter(|s| !s.is_empty()) else {
            return Ok(());
        };
        if !(v.get("parentUuid") == Some(&Value::Null) || v["parentUuid"].is_string()) {
            return Ok(());
        }
        let pieces = nodes.entry(key.to_owned()).or_default();
        if pieces.first().is_some_and(|first| {
            first["parentUuid"] != v["parentUuid"] || first["type"] != v["type"]
        }) {
            return Ok(());
        }
        leaf = Some(key.to_owned());
        pieces.push(v);
    }
    let mut branch = Vec::new();
    while let Some(key) = leaf {
        let Some(pieces) = nodes.remove(&key) else {
            return Ok(());
        };
        leaf = field(&pieces[0], "parentUuid").map(str::to_owned);
        branch.push(pieces);
    }

    let mut prompt_ids = HashSet::new();
    let mut visible_id = None;
    let mut steps = steps::Steps::default();
    for v in branch.iter().rev().flatten() {
        let role = field(v, "type");
        // Ordinary Qwen turns contain bookkeeping and tool results in the parent chain.
        // A rewind is represented by its new parent. Compacted content stays private.
        match (role, field(v, "subtype")) {
            (Some("user" | "assistant"), None) if v["subtype"].is_null() => (),
            (Some("tool_result"), None) if v["provenance"] == "tool_result" => (),
            (Some("user"), Some("mid_turn_user_message" | "realtime_message"))
            | (Some("assistant"), Some("realtime_message")) => (),
            // Metadata and injected prompts can be part of the active parent chain.
            // They connect visible messages but have no user-visible content of their own.
            _ => continue,
        }
        if v["isSidechain"] == true
            || v["isMeta"] == true
            || !v["agentId"].is_null()
            || !v["backgroundTurn"].is_null()
            || !matches!(
                (role, field(v, "provenance")),
                (_, None)
                    | (Some("user"), Some("real_user"))
                    | (Some("assistant"), Some("assistant_output"))
                    | (Some("tool_result"), Some("tool_result"))
            )
        {
            continue;
        }
        if matches!(role, Some("user" | "tool_result")) {
            let parts = &v["message"]["parts"];
            for part in parts.as_array().into_iter().flatten() {
                let response = &part["functionResponse"];
                if response["name"] == "run_shell_command" && native::visible_visual_block(part) {
                    let body = &response["response"];
                    let error = body["error"].as_str();
                    steps.shell_result(
                        field(response, "id"),
                        error.is_some(),
                        error.map_or(&body["output"], |_| &body["error"]),
                    );
                }
            }
            if role == Some("tool_result") {
                continue;
            }
            let text = match v
                .pointer("/systemPayload/displayText")
                .and_then(Value::as_str)
            {
                Some(display) => display.to_owned(),
                None => visible_parts(parts)
                    .filter(|text| {
                        let text = text.trim();
                        !(text.starts_with("<qwen:user-prompt-submit-context>")
                            && text.ends_with("</qwen:user-prompt-submit-context>"))
                    })
                    .collect::<Vec<_>>()
                    .join("\n"),
            };
            let key = field(v, "uuid");
            if !text.trim().is_empty() || has_attachment(parts) {
                prompt_ids.insert(key);
            } else if !parts.is_array() && !parts.is_string() {
                parsed.countable_history = false;
            }
            let images = content_images(parts);
            if !text.trim().is_empty() || !images.is_empty() {
                if visible_id == key && key.is_some() {
                    if let Some(turn) = parsed.turns.last_mut() {
                        if !turn.text.is_empty() && !text.is_empty() {
                            turn.text.push('\n');
                        }
                        turn.text.push_str(&text);
                        if !images.is_empty() {
                            parsed.complete = false;
                            turn.images.extend(images);
                        }
                    }
                } else {
                    steps.finish(parsed);
                    push_media(parsed, "user", &text, images, field(v, "timestamp"));
                }
                visible_id = key;
            }
        } else {
            let parts = &v["message"]["parts"];
            for part in parts.as_array().into_iter().flatten() {
                let call = &part["functionCall"];
                if call["name"] == "run_shell_command" && native::visible_visual_block(part) {
                    steps.shell_call(field(call, "id"), Some("run_shell_command"), &call["args"]);
                }
            }
            let before = parsed.turns.len();
            message(parsed, role, parts, field(v, "timestamp"));
            steps.attach(parsed.turns.get_mut(before));
        }
    }
    steps.finish(parsed);
    if !branch.is_empty()
        && nodes
            .values()
            .flatten()
            .all(|v| field(v, "type") != Some("user"))
        && !branch.iter().flatten().any(|v| {
            matches!(
                field(v, "subtype"),
                Some("compact_boundary" | "compaction" | "rewind")
            )
        })
    {
        parsed.native_prompt_count = Some(prompt_ids.len());
    }
    Ok(())
}

pub(super) fn claude_branch(
    agent: Agent,
    parsed: &mut native::Parsed,
    buf: &[u8],
    whole: bool,
    id: &str,
) -> Result<()> {
    project_branch(agent, parsed, buf, whole, id, None)
}

pub(super) fn project_branch(
    agent: Agent,
    parsed: &mut native::Parsed,
    buf: &[u8],
    whole: bool,
    id: &str,
    journal: Option<&Path>,
) -> Result<()> {
    let mut nodes = indexmap::IndexMap::new();
    let mut leaf = None;
    parsed.countable_history &= whole_journal(buf, whole);
    for record in records(buf, whole) {
        let v = record?;
        if field(&v, "sessionId").is_some_and(|s| s != id) {
            return Err(STALE);
        }
        if v["isCompactSummary"] == true
            || matches!(field(&v, "type"), Some("summary" | "compact_boundary"))
            || v["subtype"] == "compact_boundary"
        {
            parsed.countable_history = false;
        }
        if v["isSidechain"] == true {
            continue;
        }
        if matches!(agent, Agent::Qoder | Agent::Qwen) && field(&v, "type") == Some("active-leaf") {
            if let Some(id) = field(&v, "leafUuid") {
                leaf = Some(id.to_owned());
            }
        }
        if field(&v, "type") == Some("user")
            && v["isMeta"] != true
            && (field(&v, "uuid").is_none() || v["message"]["role"] != "user")
        {
            parsed.countable_history = false;
        }
        if let Some(key) = field(&v, "uuid").map(str::to_owned) {
            if matches!(field(&v, "type"), Some("user" | "assistant")) {
                if field(&v, "sessionId") != Some(id) {
                    return Err(STALE);
                }
                leaf = Some(key.clone());
            }
            if nodes.insert(key, v).is_some() {
                return Err(UNSUPPORTED);
            }
        }
    }
    if leaf.is_none() {
        parsed.countable_history = false;
    }
    let mut chain = Vec::new();
    let mut seen = HashSet::new();
    while let Some(key) = leaf {
        let Some(index) = nodes.get_index_of(&key).filter(|&i| seen.insert(i)) else {
            parsed.countable_history = false;
            break;
        };
        leaf = field(&nodes[index], "parentUuid").map(str::to_owned);
        chain.push(index);
    }
    // Archiving the session also affects inactive branches.
    if nodes
        .values()
        .enumerate()
        .any(|(i, v)| !seen.contains(&i) && v["type"] == "user" && v["isMeta"] != true)
    {
        parsed.countable_history = false;
    }
    chain.reverse();
    let branch = if agent == Agent::ClaudeDesktop {
        native::claude_branch_rows(nodes, chain)
    } else {
        chain.into_iter().map(|i| nodes[i].take()).collect()
    };
    let mut prompts = 0;
    let mut steps = steps::Steps::default();
    let mut presented = HashMap::new();
    let mut qwen_parent = None;
    for v in &branch {
        let parent = qwen_parent.take();
        if v["isMeta"] == true || v["isCompactSummary"] == true {
            continue;
        }
        if agent == Agent::Qwen && (!v["agentId"].is_null() || !v["backgroundTurn"].is_null()) {
            continue;
        }
        let role = field(v, "type");
        if agent == Agent::Qwen
            && role == Some("attachment")
            && parent.is_some()
            && field(v, "parentUuid") == parent
            && field(v, "sessionId") == Some(id)
            && native::visible_visual_block(v)
        {
            let part = &v["attachment"];
            if part["type"] == "image_file" && native::visible_visual_block(part) {
                if let Some(turn) = parsed.turns.last_mut().filter(|t| t.role == "user") {
                    let url = format!(
                        "data:{};base64,{}",
                        native::field(part, "mediaType"),
                        native::field(part, "base64")
                    );
                    turn.images.push(url);
                    parsed.complete = false;
                }
            }
            qwen_parent = field(v, "uuid");
            continue;
        }
        if agent == Agent::Qoder && role == Some("user") && v["origin"]["kind"] == "human" {
            if let Some(text) = field(&v["humanInput"], "text") {
                prompts += 1;
                steps.finish(parsed);
                qoder_user(parsed, text, v, field(v, "timestamp"));
                continue;
            }
        }
        if field(&v["message"], "role") == role {
            if agent == Agent::Qoder && native::visible_visual_block(v) {
                qoder_shell_steps(&mut steps, role.unwrap_or_default(), &v["message"]);
            }
            if agent == Agent::ClaudeDesktop {
                let content = &v["message"]["content"];
                if role == Some("assistant") {
                    if native::visible_visual_block(v)
                        && native::visible_visual_block(&v["message"])
                    {
                        if let Some(path) = journal {
                            visual_results::cowork(parsed, v, path, &mut presented);
                        }
                        assistant_steps(
                            parsed,
                            &mut steps,
                            content,
                            field(v, "timestamp"),
                            "tool_use",
                        );
                    }
                    continue;
                }
                if role == Some("user") {
                    for part in
                        content.as_array().into_iter().flatten().filter(|p| {
                            p["type"] == "tool_result" && native::visible_visual_block(p)
                        })
                    {
                        steps.shell_result(
                            field(part, "tool_use_id"),
                            part["is_error"] == true,
                            &part["content"],
                        );
                    }
                }
                if let Some(path) = journal {
                    let before = parsed.turns.len();
                    visual_results::cowork(parsed, v, path, &mut presented);
                    steps.attach(parsed.turns.get_mut(before));
                }
                if role == Some("user")
                    && (!visible_text(content).trim().is_empty() || has_attachment(content))
                {
                    steps.finish(parsed);
                }
            }
            if role == Some("user") {
                let content = &v["message"]["content"];
                if !visible_text(content).trim().is_empty() || has_attachment(content) {
                    prompts += 1;
                    if agent == Agent::Qoder {
                        steps.finish(parsed);
                    }
                } else if !content.as_array().is_some_and(|parts| {
                    !parts.is_empty() && parts.iter().all(|p| p["type"] == "tool_result")
                }) {
                    parsed.countable_history = false;
                }
            }
            let before = parsed.turns.len();
            if agent == Agent::Qoder && role == Some("user") {
                qoder_user(
                    parsed,
                    &visible_text(&v["message"]["content"]),
                    v,
                    field(v, "timestamp"),
                );
            } else {
                message(
                    parsed,
                    role,
                    &v["message"]["content"],
                    field(v, "timestamp"),
                );
            }
            if agent == Agent::Qwen && role == Some("user") && parsed.turns.len() > before {
                qwen_parent = field(v, "uuid");
            }
            if agent == Agent::Qoder {
                steps.attach(parsed.turns.get_mut(before));
            }
        }
    }
    steps.finish(parsed);
    parsed.native_prompt_count = Some(prompts);
    Ok(())
}

// Older receipts store the original journal as item-0 without its compression suffix.
pub(crate) fn staged_journal_title(
    agent: Agent,
    bin: &Dir,
    path: &Path,
    id: &str,
) -> Option<String> {
    if !matches!(agent, Agent::Qoder | Agent::Qwen) || !matches_path(agent, path) {
        return None;
    }
    let file = sources::pi::regular(bin, Path::new("item-0")).ok()?;
    let (buf, whole) = compression::prefix(file, path, MAX_BYTES).ok()?;
    let (native_id, title, _) = identity(agent, path, &buf, whole).ok()?;
    if native_id != id {
        return None;
    }
    title.and_then(|s| titles::label(&s, id)).or_else(|| {
        journal_prompt_title(agent, path, id, &buf, whole).and_then(|s| titles::label(&s, id))
    })
}

pub(crate) fn prompt_title(
    agent: Agent,
    home: &Dir,
    file: &FileEntry,
    budget: &mut usize,
) -> Option<String> {
    let path = match agent {
        Agent::Kimi => compression::find(
            home,
            &file.path.with_file_name("agents").join("main/wire.jsonl"),
        )
        .ok()??,
        Agent::Qwen | Agent::Qoder => file.path.clone(),
        _ => return None,
    };
    let (buf, whole) = bytes(home, &path, MAX_BYTES.min(*budget)).ok()?;
    *budget = budget.saturating_sub(buf.len());
    journal_prompt_title(agent, &path, &file.id, &buf, whole)
}

fn journal_prompt_title(
    agent: Agent,
    path: &Path,
    id: &str,
    buf: &[u8],
    whole: bool,
) -> Option<String> {
    let mut parsed = native::Parsed::empty(false, None);
    if agent == Agent::Kimi {
        kimi_wire(&mut parsed, path, buf, whole).ok()?;
    } else if agent == Agent::Qoder {
        if !whole {
            return None;
        }
        if path.components().count() == 3 {
            claude_branch(agent, &mut parsed, buf, true, id).ok()?;
        } else {
            for row in records(buf, true) {
                let row = row.ok()?;
                if row["type"] == "user"
                    && row["isSidechain"] != true
                    && row["isMeta"] != true
                    && field(&row, "sessionId") == Some(id)
                {
                    qoder_user(
                        &mut parsed,
                        &visible_text(&row["message"]["content"]),
                        &row,
                        None,
                    );
                    if parsed.title.is_some() {
                        break;
                    }
                }
            }
        }
    } else {
        qwen_branch(&mut parsed, buf, whole, id).ok()?;
        if parsed.turns.is_empty() {
            return None;
        }
    }
    parsed.title
}

pub(super) fn load(agent: Agent, home: &Dir, file: &FileEntry) -> Result<(native::Parsed, String)> {
    let (buf, whole) = bytes(home, &file.path, MAX_BYTES)?;
    let revision = digest(&buf);
    let mut parsed = native::Parsed::empty(false, None);
    (parsed.title, parsed.cwd) = file.summary.clone().unwrap_or_default();
    if matches!(agent, Agent::Workbuddy | Agent::WorkbuddyAi)
        && whole
        && buf.iter().all(u8::is_ascii_whitespace)
        && stem(&file.path)? == file.id
    {
        parsed.metadata_only = true;
        return Ok((parsed, revision));
    }
    if let Some(id) = (agent == Agent::Hermes)
        .then(|| hermes_export_id(&file.path))
        .flatten()
    {
        if id != file.id {
            return Err(STALE);
        }
        return Ok((hermes_export(&buf, whole, id)?.0, revision));
    }
    if agent == Agent::Gemini {
        let journal = compression::logical(&file.path)
            .extension()
            .is_some_and(|ext| ext == "jsonl");
        if whole {
            gemini_metadata(&buf, &file.id, journal, &mut parsed, true)?;
        } else {
            let id = if journal {
                gemini::journal_id(&buf, false)?
            } else {
                gemini_id(&buf, false)?
            };
            if id != file.id {
                return Err(STALE);
            }
        }
        parsed.countable_history &= whole;
        return Ok((parsed, revision));
    }
    if agent == Agent::Kimi {
        let v: Value = serde_json::from_slice(&buf).map_err(|_| UNSUPPORTED)?;
        let (id, title, cwd) = header(agent, &file.path, &v)?;
        if id != file.id {
            return Err(STALE);
        }
        parsed.title = title;
        parsed.cwd = cwd;
        let Some(wire) = compression::find(
            home,
            &file.path.with_file_name("agents").join("main/wire.jsonl"),
        )?
        else {
            parsed.body_unavailable = Some("sessionHistory.bodySourceMissing");
            return Ok((parsed, revision));
        };
        let (wire_bytes, wire_whole) = bytes(home, &wire, MAX_BYTES)?;
        kimi_wire(&mut parsed, &wire, &wire_bytes, wire_whole)?;
        let mut hash = Sha256::new();
        hash.update(revision.as_bytes());
        hash.update(&wire_bytes);
        return Ok((parsed, format!("{:x}", hash.finalize())));
    }
    if identity(agent, &file.path, &buf, whole)?.0 != file.id {
        return Err(STALE);
    }
    if agent == Agent::Qwen {
        qwen_branch(&mut parsed, &buf, whole, &file.id)?;
        if parsed.turns.is_empty() {
            parsed.title = file.summary.as_ref().and_then(|s| s.0.clone());
        }
        return Ok((parsed, revision));
    }
    if agent == Agent::ClaudeDesktop
        || (agent == Agent::Qoder && file.path.components().count() == 3)
    {
        project_branch(agent, &mut parsed, &buf, whole, &file.id, Some(&file.path))?;
        return Ok((parsed, revision));
    }
    if matches!(
        agent,
        Agent::DeepseekHarness
            | Agent::Workbuddy
            | Agent::WorkbuddyAi
            | Agent::Hermes
            | Agent::Openclaw
            | Agent::Qoder
    ) {
        parsed.native_prompt_count = whole_journal(&buf, whole).then_some(0);
    }
    let mut steps = steps::Steps::default();
    let mut workbuddy = visual_results::WorkBuddy::default();
    let mut metadata_only =
        matches!(agent, Agent::Workbuddy | Agent::WorkbuddyAi) && whole_journal(&buf, whole);
    for record in records(&buf, whole) {
        let v = record?;
        let ty = field(&v, "type");
        metadata_only &= matches!(
            ty,
            Some(
                "session-meta"
                    | "custom-title"
                    | "ai-title"
                    | "file-history-snapshot"
                    | "context-usage"
                    | "acp-terminal-state"
            )
        );
        if matches!(ty, Some("session" | "init" | "session_meta"))
            && header(agent, &file.path, &v)?.0 != file.id
        {
            return Err(STALE);
        }
        let workbuddy_at = matches!(agent, Agent::Workbuddy | Agent::WorkbuddyAi)
            .then(|| timestamp_text(&v))
            .flatten();
        let at = workbuddy_at.as_deref().or_else(|| field(&v, "timestamp"));
        if matches!(ty, Some("summary" | "compact_boundary" | "compaction"))
            || v["isCompactSummary"] == true
        {
            parsed.countable_history = false;
        }
        if field(&v, "sessionId").is_some_and(|id| id != file.id) {
            return Err(STALE);
        }
        match agent {
            Agent::Workbuddy | Agent::WorkbuddyAi if ty == Some("message") => {
                if field(&v, "role") == Some("user") {
                    workbuddy.new_prompt(&mut parsed);
                    steps.finish(&mut parsed);
                    let blobs = visual_results::clipboard(&v["content"]);
                    let words = workbuddy_user_text(&v["content"]);
                    if !words.trim().is_empty()
                        || has_attachment(&v["content"])
                        || !blobs.is_empty()
                    {
                        record_prompt(&mut parsed);
                    } else if visible_parts(&v["content"]).next().is_none() {
                        parsed.countable_history = false;
                    }
                    let mut turn = Turn::text("user", &words, at.unwrap_or_default());
                    turn.images = content_images(&v["content"]);
                    turn.attachments = blobs;
                    if !words.trim().is_empty()
                        || !turn.images.is_empty()
                        || !turn.attachments.is_empty()
                    {
                        if parsed.title.is_none() {
                            parsed.title = label(Some(&words));
                        }
                        parsed.turns.push(turn);
                    }
                } else {
                    let before = parsed.turns.len();
                    message(&mut parsed, field(&v, "role"), &v["content"], at);
                    steps.attach(parsed.turns.get_mut(before));
                }
            }
            Agent::Workbuddy | Agent::WorkbuddyAi if native::visible_visual_block(&v) => {
                let id = field(&v, "callId").filter(|s| !s.is_empty() && s.len() <= 256);
                match ty {
                    Some("reasoning") => steps.thinking(),
                    Some("function_call") if id.is_some() => {
                        if let Some(name) = field(&v, "name").filter(|s| valid_tool_name(s)) {
                            if !name.ends_with("show_widget") {
                                steps.fold_update(&mut parsed);
                            }
                            steps.shell_call(id, Some(name), &v["arguments"]);
                        }
                    }
                    Some("function_call_result")
                        if matches!(
                            field(&v, "status"),
                            Some("completed" | "failed" | "error" | "incomplete")
                        ) || v["isError"] == true =>
                    {
                        steps.shell_result(
                            id,
                            v["status"] != "completed" || v["isError"] == true,
                            &v["output"],
                        );
                    }
                    _ => (),
                }
                workbuddy.record(&mut parsed, &v);
            }
            Agent::Workbuddy | Agent::WorkbuddyAi => (),
            Agent::DeepseekHarness => {
                if ty == Some("session/title") {
                    update_deepseek_title(&mut parsed.title, &file.id, &v);
                }
                let role = match ty {
                    Some("user/message") if deepseek_harness::is_user_prompt(&v) => Some("user"),
                    Some("assistant/message")
                        if native::visible_visual_block(&v["data"]["message"]) =>
                    {
                        Some("assistant")
                    }
                    Some("tool/call") => {
                        steps.shell_call(
                            field(&v["data"], "callId"),
                            field(&v["data"], "name"),
                            &v["data"]["arguments"],
                        );
                        continue;
                    }
                    Some("tool/result") => {
                        let msg = &v["data"]["message"];
                        if native::visible_visual_block(msg) {
                            steps.shell_result(
                                field(msg, "toolCallId"),
                                msg["isError"] == true,
                                &msg["content"],
                            );
                        }
                        continue;
                    }
                    _ => None,
                };
                if role == Some("user") {
                    steps.finish(&mut parsed);
                    record_prompt(&mut parsed);
                }
                if let Some(content) = v
                    .pointer("/data/content")
                    .or_else(|| v.pointer("/data/message/content"))
                {
                    let time = v["time"].as_i64().map(|stamp| stamp.to_string());
                    let at = time.as_deref().or_else(|| field(&v, "time")).or(at);
                    if role == Some("user") {
                        deepseek_prompt(&mut parsed, content, at);
                    } else if role == Some("assistant") {
                        assistant_steps(&mut parsed, &mut steps, content, at, "tool-call");
                    }
                }
            }
            Agent::Qoder => {
                if v["isSidechain"] == true || v["isMeta"] == true {
                    continue;
                }
                if matches!(ty, Some("user" | "assistant"))
                    && field(&v, "sessionId") != Some(&file.id)
                {
                    return Err(STALE);
                }
                qoder_shell_steps(&mut steps, ty.unwrap_or_default(), &v["message"]);
                if ty == Some("user") {
                    let content = &v["message"]["content"];
                    if !visible_text(content).trim().is_empty() || has_attachment(content) {
                        record_prompt(&mut parsed);
                        steps.finish(&mut parsed);
                    } else if !content.as_array().is_some_and(|parts| {
                        !parts.is_empty() && parts.iter().all(|p| p["type"] == "tool_result")
                    }) {
                        parsed.countable_history = false;
                    }
                }
                if matches!(ty, Some("assistant" | "user"))
                    && v["message"]["role"].as_str().is_none_or(|r| Some(r) == ty)
                {
                    if ty == Some("user") {
                        qoder_user(&mut parsed, &visible_text(&v["message"]["content"]), &v, at);
                    } else {
                        let before = parsed.turns.len();
                        message(&mut parsed, ty, &v["message"]["content"], at);
                        steps.attach(parsed.turns.get_mut(before));
                    }
                }
            }
            Agent::Openclaw | Agent::Hermes => {
                // Legacy journals do not have an authoritative active window after a reset.
                if agent == Agent::Openclaw && (!v.is_object() || ty == Some("reset")) {
                    parsed.countable_history = false;
                    steps.finish(&mut parsed);
                }
                let msg = if ty == Some("message") {
                    &v["message"]
                } else if agent == Agent::Hermes {
                    &v
                } else {
                    continue;
                };
                let role = field(msg, "role");
                if role == Some("user") {
                    steps.finish(&mut parsed);
                    record_prompt(&mut parsed);
                } else if agent == Agent::Openclaw && role.is_none() {
                    parsed.countable_history = false;
                }
                let hermes_at = (agent == Agent::Hermes)
                    .then(|| {
                        timestamp_text(&v).or_else(|| {
                            (ty == Some("message"))
                                .then(|| timestamp_text(msg))
                                .flatten()
                        })
                    })
                    .flatten();
                if agent == Agent::Openclaw {
                    openclaw_steps(&mut steps, msg);
                } else if native::visible_visual_block(msg) {
                    match role {
                        Some("assistant") => hermes_calls(&mut steps, &msg["tool_calls"]),
                        Some("tool") if msg["tool_name"] == "terminal" => steps.terminal_result(
                            "terminal",
                            field(msg, "tool_call_id"),
                            msg["isError"] == true,
                            &msg["content"],
                        ),
                        _ => (),
                    }
                }
                let before = parsed.turns.len();
                message(
                    &mut parsed,
                    role,
                    &msg["content"],
                    hermes_at.as_deref().or(at),
                );
                steps.attach(parsed.turns.get_mut(before));
            }
            _ => return Err(UNSUPPORTED),
        }
    }
    workbuddy.finish(&mut parsed);
    steps.finish(&mut parsed);
    parsed.metadata_only = metadata_only;
    Ok((parsed, revision))
}

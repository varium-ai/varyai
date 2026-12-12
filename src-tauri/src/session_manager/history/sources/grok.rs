//! Grok Build stores the ACP event stream and, in newer sessions, a model-facing chat checkpoint.
use super::*;
use native::field;
use serde_json::{json, Value};
use std::path::Component;

fn snapshot_file(dir: &Dir, name: &Path, limit: usize) -> Result<Vec<u8>> {
    let (bytes, whole) = compression::prefix(pi::regular(dir, name)?, name, limit)?;
    whole.then_some(bytes).ok_or(UNSUPPORTED)
}

fn summary(bytes: &[u8], id: &str) -> Result<Value> {
    let s: Value = serde_json::from_slice(bytes).map_err(|_| UNSUPPORTED)?;
    if s["info"]["id"] != id
        || s["parent_session_id"]
            .as_str()
            .is_some_and(|parent| !canonical_id(parent))
    {
        return Err(STALE);
    }
    Ok(s)
}
fn title(s: &Value) -> Option<String> {
    pi::label(&s["generated_title"]).or_else(|| pi::label(&s["session_summary"]))
}

pub(super) fn entries(agent: Agent, root: &Path, home: &Dir) -> Result<(Vec<FileEntry>, bool)> {
    let mut files = Vec::new();
    let mut partial = false;
    let mut visited = 0;
    let mut remaining = 64 << 20;
    for project in home.entries().map_err(|_| FAILED)? {
        visited += 1;
        if visited > 200_000 {
            return Err("sessionHistory.limit");
        }
        let Ok(project) = project else {
            partial = true;
            continue;
        };
        let Ok(ty) = project.file_type() else {
            partial = true;
            continue;
        };
        if !ty.is_dir() {
            continue;
        }
        let slug = PathBuf::from(project.file_name());
        if slug
            .to_str()
            .is_none_or(|s| s.starts_with('.') || s.starts_with('-'))
        {
            continue;
        }
        let Ok(dir) = pi::child(home, &slug) else {
            partial = true;
            continue;
        };
        let Ok(children) = dir.entries() else {
            partial = true;
            continue;
        };
        for session in children {
            visited += 1;
            if visited > 200_000 {
                return Err("sessionHistory.limit");
            }
            let Ok(session) = session else {
                partial = true;
                continue;
            };
            let Ok(ty) = session.file_type() else {
                partial = true;
                continue;
            };
            if !ty.is_dir() {
                continue;
            }
            let name = session.file_name();
            let Some(id) = name.to_str().filter(|s| canonical_id(s)) else {
                continue;
            };
            if remaining == 0 {
                return Ok((files, true));
            }
            let indexed = (|| {
                let session = pi::child(&dir, Path::new(id))?;
                let summary_path =
                    compression::find(&session, Path::new("summary.json"))?.ok_or(STALE)?;
                let (bytes, whole) = compression::prefix(
                    pi::regular(&session, &summary_path)?,
                    &summary_path,
                    (1 << 20).min(remaining),
                )?;
                remaining -= bytes.len();
                if !whole {
                    return Err(UNSUPPORTED);
                }
                let s = summary(&bytes, id)?;
                if field(&s, "session_kind").starts_with("subagent") {
                    return Ok(None);
                }
                let updates_path =
                    compression::find(&session, Path::new("updates.jsonl"))?.ok_or(STALE)?;
                let meta = session.symlink_metadata(&updates_path).map_err(|_| STALE)?;
                let modified = [&s["updated_at"], &s["last_active_at"]]
                    .iter()
                    .filter_map(|v| {
                        chrono::DateTime::parse_from_rfc3339(v.as_str()?)
                            .ok()?
                            .timestamp()
                            .try_into()
                            .ok()
                    })
                    .max()
                    .unwrap_or_else(|| pi::modified(&meta));
                let mut file = entry(
                    agent,
                    root,
                    id.into(),
                    slug.join(id).join(updates_path),
                    modified,
                );
                file.model = pi::label(&s["current_model_id"]);
                if let Some(t) = title(&s) {
                    file.summary = Some((Some(t), pi::label(&s["info"]["cwd"])));
                }
                Ok(Some(file))
            })();
            match indexed {
                Ok(Some(row)) => files.push(row),
                Ok(None) => (),
                Err(_) => partial = true,
            }
        }
    }
    Ok((files, partial))
}

#[derive(Default)]
struct Tool {
    name: String,
    command: Option<String>,
    status: Option<bool>,
    background: bool,
    duplicate: bool,
    started: String,
    finished: String,
}

// One ACP message may arrive as many adjacent chunks. Chunk boundaries do not insert newlines.
#[derive(Default)]
struct Chunks {
    role: &'static str,
    prompt: Option<u64>,
    at: String,
    blocks: Vec<Value>,
}
impl Chunks {
    fn flush(&mut self, out: &mut native::Parsed) {
        if !self.blocks.is_empty() {
            out.blocks(
                self.role,
                &Value::Array(std::mem::take(&mut self.blocks)),
                &self.at,
                false,
            );
        }
        self.role = "";
    }
    fn push(&mut self, out: &mut native::Parsed, role: &'static str, update: &Value, at: &str) {
        let prompt = update["_meta"]["promptIndex"].as_u64();
        if self.role != role || self.prompt != prompt {
            self.flush(out);
            self.at = at.into();
        }
        self.role = role;
        self.prompt = prompt;
        let b = &update["content"];
        match field(b, "type") {
            "text" => {
                if let Some(s) = b["text"].as_str() {
                    if let Some(Value::String(prev)) =
                        self.blocks.last_mut().and_then(|b| b.get_mut("text"))
                    {
                        prev.push_str(s);
                    } else {
                        self.blocks.push(json!({"type":"text","text":s}));
                    }
                } else {
                    out.complete = false;
                }
            }
            "image" => self
                .blocks
                .push(json!({"type":"input_image","image_url":pi::image_url(b)})),
            _ => out.complete = false,
        }
    }
}

fn update_time(v: &Value) -> String {
    v["params"]["_meta"]["agentTimestampMs"]
        .as_i64()
        .and_then(chrono::DateTime::from_timestamp_millis)
        .or_else(|| chrono::DateTime::from_timestamp(v["timestamp"].as_i64()?, 0))
        .map(|t| t.to_rfc3339())
        .unwrap_or_default()
}

fn updates(
    out: &mut native::Parsed,
    s: &Value,
    rows: impl Iterator<Item = Result<Value>>,
    stream: bool,
    export: Option<bool>,
) -> Result<(HashMap<String, Tool>, Option<usize>)> {
    let mut tools = HashMap::<String, Tool>::new();
    let mut chunks = Chunks::default();
    let own = field(&s["info"], "id");
    let parent = s["parent_session_id"].as_str();
    let mut seen_own = false;
    let mut in_turn = false;
    let mut prompt_indexes = HashSet::new();
    let mut count_verified = true;
    let mut prompt_open = false;
    for row in rows {
        let row = row?;
        let p = &row["params"];
        let u = &p["update"];
        let id = field(p, "sessionId");
        if id == own {
            seen_own = true;
        } else if seen_own || Some(id) != parent {
            return Err(STALE);
        }
        let kind = field(u, "sessionUpdate");
        if !matches!(
            field(&row, "method"),
            "session/update" | "_x.ai/session/update"
        ) || kind.is_empty()
        {
            out.complete = false;
            count_verified = false;
            continue;
        }
        out.records += 1;
        match kind {
            "user_message_chunk" if u["_meta"]["hostTurn"] != true => {
                if let Some(index) = u["_meta"]["promptIndex"].as_u64() {
                    if !prompt_indexes.contains(&index) {
                        count_verified &= !prompt_open && index == prompt_indexes.len() as u64;
                        prompt_indexes.insert(index);
                    } else if !prompt_open {
                        count_verified = false;
                    }
                    prompt_open = true;
                } else {
                    count_verified = false;
                }
            }
            "turn_completed" => prompt_open = false,
            "agent_message_chunk" if u["_meta"]["hostTurn"] != true && !prompt_open => {
                count_verified = false
            }
            _ => (),
        }
        let at = update_time(&row);
        if stream && matches!(kind, "user_message_chunk" | "agent_message_chunk") {
            if u["_meta"]["hostTurn"] != true {
                in_turn = true;
                chunks.push(
                    out,
                    if kind == "user_message_chunk" {
                        "user"
                    } else {
                        "assistant"
                    },
                    u,
                    &at,
                );
            }
            continue;
        }
        if stream && !matches!(kind, "hook_execution" | "usage_update") {
            chunks.flush(out);
        }
        match kind {
            "tool_call" => {
                let key = field(u, "toolCallId");
                let meta = &u["_meta"]["x.ai/tool"];
                let name = meta["name"].as_str().unwrap_or(field(u, "title"));
                let args = &u["rawInput"];
                let t = tools.entry(key.into()).or_default();
                t.duplicate |= !t.name.is_empty() || key.is_empty();
                t.name = name.into();
                t.started = at.clone();
                let part = (name == "run_terminal_command"
                    && (meta["namespace"].is_null() || meta["namespace"] == "grok_build"))
                    .then(|| pi::shell_call(name, args))
                    .flatten();
                t.command = match &part {
                    Some(shell::Part::Call { command, .. }) => Some(command.clone()),
                    _ => None,
                };
                if stream {
                    pi::call(out, key, name, args, &at, part, export);
                }
            }
            "tool_call_update" => {
                let key = field(u, "toolCallId");
                let t = tools.entry(key.into()).or_default();
                let raw = &u["rawOutput"];
                t.background |= u["rawInput"]["is_background"] == true
                    || raw["is_background"] == true
                    || !raw["background_task_id"].is_null();
                let status = field(u, "status");
                if matches!(status, "completed" | "failed" | "cancelled") {
                    t.duplicate |= t.status.is_some();
                    let failed = status != "completed"
                        || raw["exit_code"].as_i64().is_some_and(|c| c != 0)
                        || raw["timed_out"] == true;
                    t.status = Some(failed);
                    t.background |= status == "cancelled";
                    t.finished = at.clone();
                    if stream && export != Some(false) {
                        let mut content = Vec::new();
                        if let Some(items) = u["content"].as_array() {
                            for item in items {
                                if item["type"] == "content" {
                                    content.push(item["content"].clone());
                                } else {
                                    out.complete = false;
                                }
                            }
                        }
                        if content.is_empty() {
                            if let Some(text) = raw["output_for_prompt"].as_str() {
                                content.push(json!({"type":"text","text":text}));
                            }
                        }
                        pi::result(
                            out,
                            key,
                            &t.name,
                            &Value::Array(content),
                            &at,
                            t.status,
                            export,
                        );
                    }
                }
            }
            "agent_thought_chunk" if stream && export == Some(true) => {
                export::thinking_step(&mut out.turns)
            }
            "compaction_checkpoint"
            | "auto_compact_completed"
            | "session_rewound"
            | "session_truncated" => {
                out.countable_history = false;
                if stream {
                    out.turns.clear();
                    tools.clear();
                    out.complete = false;
                }
            }
            "turn_completed" => in_turn = false,
            "user_message_chunk"
            | "agent_message_chunk"
            | "agent_thought_chunk"
            | "hook_execution"
            | "background_tasks"
            | "usage_update"
            | "available_commands_update"
            | "current_mode_update"
            | "session_info_update"
            | "config_option_update"
            | "plan" => (),
            _ => {
                count_verified = false;
                if stream {
                    out.complete = false;
                }
            }
        }
    }
    chunks.flush(out);
    if stream {
        out.complete &= !in_turn;
        for turn in &mut out.turns {
            if let Some(rec) = &mut turn.tool {
                if tools.get(&rec.id).is_none_or(|t| {
                    t.command.is_none() || t.duplicate || t.background || t.status.is_none()
                }) {
                    rec.part = None;
                }
            }
        }
    }
    Ok((
        tools,
        (count_verified && !prompt_open).then_some(prompt_indexes.len()),
    ))
}

// Grok wraps actual user input in user_query and adds host context to other blocks.
fn query(s: &str) -> Option<&str> {
    let start = s
        .trim_start()
        .strip_prefix("<user_query>")
        .or_else(|| s.split_once("\n<user_query>").map(|(_, body)| body))?;
    let (body, _) = start.rsplit_once("</user_query>")?;
    let body = body.strip_prefix('\n').unwrap_or(body);
    Some(body.strip_suffix('\n').unwrap_or(body))
}

fn chat_content(role: &str, content: &Value, out: &mut native::Parsed) -> Value {
    let items = content
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_else(|| std::slice::from_ref(content));

    let wrapped = role == "user"
        && items.iter().any(|b| {
            b.as_str()
                .or_else(|| b["text"].as_str())
                .is_some_and(|s| query(s).is_some())
        });
    let mut blocks = Vec::new();
    for b in items {
        if b.is_string() || b["type"] == "text" {
            let Some(s) = b.as_str().or_else(|| b["text"].as_str()) else {
                out.complete = false;
                continue;
            };
            if role != "user" {
                blocks.push(json!({"type":"text","text":s}));
            } else if let Some(body) = query(s) {
                blocks.push(json!({"type":"text","text":body}));
            } else if !wrapped {
                if s.trim_start().starts_with("<user_query>") {
                    out.complete = false;
                } else if ![
                    "<user_info>",
                    "<image_files>",
                    "<system-reminder>",
                    "<agent_context>",
                    "<workspace",
                    "<environment",
                    "<project_layout>",
                ]
                .iter()
                .any(|tag| s.trim_start().starts_with(tag))
                {
                    blocks.push(json!({"type":"text","text":s}));
                }
            }
        } else {
            match field(b, "type") {
                "image" => blocks.push(json!({"type":"input_image","image_url":pi::image_url(b)})),
                "thinking" | "reasoning" => blocks.push(json!({"type":"thinking"})),
                _ if b.is_null() => (),
                _ => out.complete = false,
            }
        }
    }
    Value::Array(blocks)
}
fn chat(
    out: &mut native::Parsed,
    rows: impl Iterator<Item = Result<Value>>,
    tools: &HashMap<String, Tool>,
    export: Option<bool>,
) -> Result<usize> {
    let mut count = 0;
    for row in rows {
        let v = row?;
        count += 1;
        let role = field(&v, "type");
        match role {
            "system" | "developer" => (),
            "user" if v["prompt_index"].as_u64().is_some() && v["synthetic_reason"].is_null() => {
                let content = chat_content(role, &v["content"], out);
                out.blocks(role, &content, "", false);
            }
            "user" => (),
            "assistant" => {
                let content = chat_content(role, &v["content"], out);
                out.blocks(role, &content, "", false);
                if let Some(calls) = v["tool_calls"].as_array() {
                    for c in calls {
                        let id = field(c, "id");
                        let name = field(c, "name");
                        let args = if let Some(raw) = c["arguments"].as_str() {
                            serde_json::from_str(raw).unwrap_or(Value::Null)
                        } else {
                            c["arguments"].clone()
                        };
                        let eligible = tools.get(id).is_some_and(|t| {
                            t.name == name
                                && !t.background
                                && !t.duplicate
                                && t.status.is_some()
                                && t.command.is_some()
                                && t.command.as_deref() == args["command"].as_str()
                        });
                        pi::call(
                            out,
                            id,
                            name,
                            &args,
                            tools.get(id).map_or("", |t| &t.started),
                            eligible.then(|| pi::shell_call(name, &args)).flatten(),
                            export,
                        );
                    }
                } else if !v["tool_calls"].is_null() {
                    out.complete = false;
                }
            }
            "tool_result" => {
                if export == Some(false) {
                    continue;
                }
                let id = field(&v, "tool_call_id");
                let t = tools.get(id);
                pi::result(
                    out,
                    id,
                    t.map_or("", |t| &t.name),
                    &v["content"],
                    t.map_or("", |t| &t.finished),
                    t.and_then(|t| t.status),
                    export,
                );
            }
            _ => out.complete = false,
        }
    }
    Ok(count)
}

pub(super) fn load(
    _agent: Agent,
    _root: &Path,
    home: &Dir,
    file: &FileEntry,
    export: Option<bool>,
) -> Result<(native::Parsed, String)> {
    let mut parts = file.path.components();
    let (
        Some(Component::Normal(project)),
        Some(Component::Normal(id)),
        Some(Component::Normal(name)),
        None,
    ) = (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return Err(STALE);
    };
    if id.to_str() != Some(&file.id)
        || !canonical_id(&file.id)
        || compression::logical(Path::new(name)) != Path::new("updates.jsonl")
    {
        return Err(STALE);
    }
    let dir = pi::child(&pi::child(home, Path::new(project))?, Path::new(id))?;
    let snapshot = || {
        ["summary.json", "updates.jsonl", "chat_history.jsonl"]
            .into_iter()
            .map(|name| {
                let Some(path) = compression::find(&dir, Path::new(name))? else {
                    return if name == "chat_history.jsonl" {
                        Ok(None)
                    } else {
                        Err(STALE)
                    };
                };
                let meta = dir.symlink_metadata(&path).map_err(|_| STALE)?;
                Ok(Some((
                    path,
                    meta.len(),
                    meta.modified().map_err(|_| STALE)?,
                )))
            })
            .collect::<Result<Vec<_>>>()
    };
    let before = snapshot()?;
    let summary_path = &before[0].as_ref().ok_or(STALE)?.0;
    let events_path = &before[1].as_ref().ok_or(STALE)?.0;
    if events_path.as_os_str() != name {
        return Err(STALE);
    }
    let summary_bytes = snapshot_file(&dir, summary_path, 1 << 20)?;
    let s = summary(&summary_bytes, &file.id)?;
    if field(&s, "session_kind").starts_with("subagent")
        || s.get("chat_format_version").is_some_and(|v| v != 1)
    {
        return Err(UNSUPPORTED);
    }
    let open = |path: &Path| journal::Journal::open(pi::regular(&dir, path)?, path);
    let mut events = open(events_path)?;
    let mut out = native::Parsed::empty(true, export);
    out.cwd = pi::label(&s["info"]["cwd"]);
    out.title = title(&s);
    out.countable_history = s["parent_session_id"].is_null();
    let has_history = before[2].is_some();
    let (tools, prompt_count) = updates(
        &mut out,
        &s,
        events.by_ref().map(journal::require_record),
        !has_history,
        export,
    )?;
    let (event_hash, _, whole, _) = events.finish()?;
    out.complete &= whole;
    let events_count_matches = s["num_messages"].as_u64() == Some(out.records as u64);
    let mut history_hash = String::new();
    let mut checkpoint_verified = true;
    if let Some((path, _, _)) = &before[2] {
        let mut history = open(path)?;
        let count = chat(
            &mut out,
            history.by_ref().map(journal::require_record),
            &tools,
            export,
        )?;
        let (hash, _, whole, _) = history.finish()?;
        history_hash = hash;
        out.complete &= whole;
        checkpoint_verified &= whole;
        if s["num_chat_messages"]
            .as_u64()
            .is_some_and(|n| n != count as u64)
        {
            out.complete = false;
            checkpoint_verified = false;
        }
        out.records += count;
    } else if s["num_messages"]
        .as_u64()
        .is_some_and(|n| n != out.records as u64)
        || (out.turns.is_empty() && s["num_chat_messages"].as_u64().is_some_and(|n| n > 0))
    {
        out.complete = false;
    }
    // Tool attachments may be unrenderable while the native prompt indexes still
    // prove the total. Truncated files, forks, rewinds and count mismatches do not.
    checkpoint_verified &= prompt_count
        .is_none_or(|count| out.turns.iter().filter(|turn| turn.role == "user").count() <= count);
    if whole && events_count_matches && checkpoint_verified && out.countable_history {
        out.native_prompt_count = prompt_count;
    }
    if out.title.is_none() {
        out.title = out
            .turns
            .iter()
            .find(|t| t.role == "user" && !t.text.is_empty())
            .map(|t| t.text.chars().take(96).collect());
    }
    if before != snapshot()? {
        return Err(STALE);
    }
    let revision =
        digest(format!("{}:{}:{}", digest(&summary_bytes), event_hash, history_hash).as_bytes());
    Ok((out, revision))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    const ID: &str = "0190aaaa-0000-7000-8000-00000000000a";
    fn event(id: &str, update: Value) -> Value {
        json!({"method":"session/update","timestamp":123,"params":{"sessionId":id,"update":update}})
    }
    fn lines(path: &Path, rows: &[Value]) {
        fs::write(
            path,
            rows.iter().map(|v| format!("{v}\n")).collect::<String>(),
        )
        .unwrap();
    }
    #[test]
    fn completed_prompt_count_survives_unrenderable_tool_attachments() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path().join("project").join(ID);
        fs::create_dir_all(&dir).unwrap();
        let mut events = vec![
            event(
                ID,
                json!({"sessionUpdate":"user_message_chunk","content":{"type":"text","text":"Synthetic question"},"_meta":{"promptIndex":0}}),
            ),
            event(
                ID,
                json!({"sessionUpdate":"tool_call_update","toolCallId":"t","status":"completed","content":[{"type":"unsupported_attachment"}]}),
            ),
            event(
                ID,
                json!({"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"Synthetic answer"}}),
            ),
            event(ID, json!({"sessionUpdate":"turn_completed"})),
        ];
        let summary = dir.join("summary.json");
        fs::write(
            &summary,
            json!({"info":{"id":ID},"num_messages":events.len()}).to_string(),
        )
        .unwrap();
        lines(&dir.join("updates.jsonl"), &events);
        let home = store(root.path()).unwrap();
        let file = entries(Agent::Grok, root.path(), &home)
            .unwrap()
            .0
            .pop()
            .unwrap();
        let read = || {
            load(Agent::Grok, root.path(), &home, &file, None)
                .unwrap()
                .0
        };
        let parsed = read();
        assert!(!parsed.complete);
        assert_eq!(parsed.turn_count(), Some(1));
        assert!(parsed.is_short());
        let (qa, revision) = load(Agent::Grok, root.path(), &home, &file, Some(false)).unwrap();
        assert!(qa.complete);
        assert_eq!(
            qa.turns
                .iter()
                .map(|turn| turn.text.as_str())
                .collect::<Vec<_>>(),
            ["Synthetic question", "Synthetic answer"]
        );
        let doc = export::markdown(
            root.path(),
            Agent::Grok,
            &file,
            &revision,
            false,
            &Default::default(),
        )
        .unwrap();
        assert!(doc.text.contains("Synthetic question") && doc.text.contains("Synthetic answer"));
        assert!(!doc.text.contains("Historical tool"));
        assert!(export::markdown(
            root.path(),
            Agent::Grok,
            &file,
            &revision,
            true,
            &Default::default()
        )
        .is_err());
        // The same non-text output in a native checkpoint is omitted only in Q&A mode.
        lines(
            &dir.join("chat_history.jsonl"),
            &[
                json!({"type":"user","prompt_index":0,"content":"Synthetic question"}),
                json!({"type":"assistant","content":null,"tool_calls":[{"id":"t","name":"synthetic_tool","arguments":"{}"}]}),
                json!({"type":"tool_result","tool_call_id":"t","content":[{"type":"unsupported_attachment"}]}),
                json!({"type":"assistant","content":"Synthetic answer"}),
            ],
        );
        let (qa, revision) = load(Agent::Grok, root.path(), &home, &file, Some(false)).unwrap();
        assert!(qa.complete);
        assert!(export::markdown(
            root.path(),
            Agent::Grok,
            &file,
            &revision,
            false,
            &Default::default()
        )
        .is_ok());
        assert!(
            !load(Agent::Grok, root.path(), &home, &file, Some(true))
                .unwrap()
                .0
                .complete
        );
        fs::remove_file(dir.join("chat_history.jsonl")).unwrap();
        events.pop();
        lines(&dir.join("updates.jsonl"), &events);
        fs::write(
            &summary,
            json!({"info":{"id":ID},"num_messages":events.len()}).to_string(),
        )
        .unwrap();
        assert!(!read().is_short());
        assert!(
            !load(Agent::Grok, root.path(), &home, &file, Some(false))
                .unwrap()
                .0
                .complete
        );
        events.push(event(ID, json!({"sessionUpdate":"turn_completed"})));
        for unsafe_event in [
            json!({"sessionUpdate":"compaction_checkpoint"}),
            json!({"sessionUpdate":"future_unknown_event"}),
            json!({"sessionUpdate":"user_message_chunk","content":{"type":"text","text":"Missing prompt index"}}),
            json!({"sessionUpdate":"user_message_chunk","content":{"type":"text","text":"Gapped prompt index"},"_meta":{"promptIndex":2}}),
        ] {
            let mut changed = events.clone();
            changed.push(event(ID, unsafe_event));
            changed.push(event(ID, json!({"sessionUpdate":"turn_completed"})));
            lines(&dir.join("updates.jsonl"), &changed);
            fs::write(
                &summary,
                json!({"info":{"id":ID},"num_messages":changed.len()}).to_string(),
            )
            .unwrap();
            assert!(!read().is_short());
        }
        lines(&dir.join("updates.jsonl"), &events);
        fs::write(
            &summary,
            json!({"info":{"id":ID},"num_messages":events.len()+1}).to_string(),
        )
        .unwrap();
        assert!(!read().is_short());
        fs::write(
            &summary,
            json!({"info":{"id":ID},"num_messages":events.len()}).to_string(),
        )
        .unwrap();
        let full = events
            .iter()
            .map(|row| format!("{row}\n"))
            .collect::<String>();
        fs::write(dir.join("updates.jsonl"), full.trim_end()).unwrap();
        assert!(!read().is_short());
        lines(&dir.join("updates.jsonl"), &events);
        let mut two = events.clone();
        two.extend([
            event(ID,json!({"sessionUpdate":"user_message_chunk","content":{"type":"text","text":"Second prompt"},"_meta":{"promptIndex":1}})),
            event(ID,json!({"sessionUpdate":"turn_completed"})),
        ]);
        lines(&dir.join("updates.jsonl"), &two);
        fs::write(
            &summary,
            json!({"info":{"id":ID},"num_messages":two.len()}).to_string(),
        )
        .unwrap();
        assert_eq!(read().turn_count(), Some(2));
        assert!(!read().is_short());
        lines(&dir.join("updates.jsonl"), &events);
        lines(
            &dir.join("chat_history.jsonl"),
            &[
                json!({"type":"user","prompt_index":0,"content":"Synthetic prompt"}),
                json!({"type":"assistant","content":[{"type":"unsupported_attachment"}]}),
            ],
        );
        fs::write(
            &summary,
            json!({"info":{"id":ID},"num_messages":events.len(),"num_chat_messages":2}).to_string(),
        )
        .unwrap();
        assert!(read().is_short());
        fs::write(
            &summary,
            json!({"info":{"id":ID},"num_messages":events.len(),"num_chat_messages":3}).to_string(),
        )
        .unwrap();
        assert!(!read().is_short());
    }

    #[test]
    #[ignore = "requires read-only Grok history in VARY_TEST_GROK_HISTORY"]
    fn installed_grok_history_completeness() {
        let root = PathBuf::from(std::env::var_os("VARY_TEST_GROK_HISTORY").unwrap());
        let home = store(&root).unwrap();
        let (files, _) = entries(Agent::Grok, &root, &home).unwrap();
        assert!(!files.is_empty());
        let mut snapshots = Vec::new();
        for file in &files {
            let dir = root.join(file.path.parent().unwrap());
            for name in ["summary.json", "updates.jsonl", "chat_history.jsonl"] {
                let path = dir.join(name);
                if path.is_file() {
                    snapshots.push((path.clone(), fs::read(path).unwrap()));
                }
            }
            let (parsed, _) = load(Agent::Grok, &root, &home, file, None).unwrap();
            println!(
                "Grok history: complete={}, countable={}, turns={:?}, short={}",
                parsed.complete,
                parsed.countable_history,
                parsed.turn_count(),
                parsed.is_short()
            );
        }
        for (path, before) in snapshots {
            assert!(fs::read(path).unwrap() == before);
        }
    }

    #[test]
    #[ignore = "requires an offline Grok Build executable in VARY_TEST_GROK"]
    fn installed_grok_export_agrees_on_streamed_messages() {
        use percent_encoding::{utf8_percent_encode, NON_ALPHANUMERIC};
        let tmp = tempfile::tempdir().unwrap();
        let home = tmp.path().canonicalize().unwrap();
        let cwd = home.join("project");
        fs::create_dir(&cwd).unwrap();
        let root = home.join(".grok/sessions");
        const ESCAPE: &percent_encoding::AsciiSet = &NON_ALPHANUMERIC
            .remove(b'-')
            .remove(b'_')
            .remove(b'.')
            .remove(b'~');
        let slug = utf8_percent_encode(cwd.to_str().unwrap(), ESCAPE).to_string();
        let dir = root.join(slug).join(ID);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("summary.json"),json!({"info":{"id":ID,"cwd":cwd},"generated_title":"Fixture","session_summary":"Fixture","created_at":"2026-09-27T08:00:00Z","updated_at":"2026-09-27T08:00:02Z","num_messages":4,"current_model_id":"fixture-model"}).to_string()).unwrap();
        lines(
            &dir.join("updates.jsonl"),
            &[
                event(
                    ID,
                    json!({"sessionUpdate":"user_message_chunk","content":{"type":"text","text":"fixture "},"_meta":{"promptIndex":0}}),
                ),
                event(
                    ID,
                    json!({"sessionUpdate":"user_message_chunk","content":{"type":"text","text":"question"},"_meta":{"promptIndex":0}}),
                ),
                event(
                    ID,
                    json!({"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"fixture answer"}}),
                ),
                event(
                    ID,
                    json!({"sessionUpdate":"turn_completed","stop_reason":"end_turn"}),
                ),
            ],
        );
        let cap = store(&root).unwrap();
        let file = entries(Agent::Grok, &root, &cap).unwrap().0.pop().unwrap();
        let parsed = load(Agent::Grok, &root, &cap, &file, None).unwrap().0;
        let result = pi::tests::isolated_cli("VARY_TEST_GROK", &home, &cwd)
            .args(["export", ID])
            .output()
            .unwrap();
        assert!(
            result.status.success(),
            "native export exited {}",
            result.status
        );
        let doc = String::from_utf8(result.stdout).unwrap();
        assert!(parsed.complete && parsed.turns.len() == 2);
        // Grok's Markdown renderer gives each user chunk a heading, even for one prompt index.
        for (heading, turn) in [("User", &parsed.turns[0]), ("Assistant", &parsed.turns[1])] {
            let exported = doc
                .split("## ")
                .filter_map(|section| {
                    let (role, body) = section.split_once('\n')?;
                    (role == heading).then_some(body)
                })
                .flat_map(str::split_whitespace)
                .collect::<Vec<_>>()
                .join(" ");
            assert_eq!(exported, turn.text);
        }
    }

    #[test]
    fn forks_keep_copied_prefix_and_subagents_stay_separate() {
        let root = tempfile::tempdir().unwrap();
        let base = root.path().join("%2Fproject");
        let parent = "0190aaaa-0000-7000-8000-00000000000b";
        let sub = "0190aaaa-0000-7000-8000-00000000000c";
        for (id, kind) in [(ID, "headless"), (sub, "subagent:explore")] {
            let dir = base.join(id);
            fs::create_dir_all(&dir).unwrap();
            fs::write(dir.join("summary.json"),json!({"info":{"id":id,"cwd":"/project"},"session_kind":kind,"parent_session_id":parent}).to_string()).unwrap();
            lines(
                &dir.join("updates.jsonl"),
                &[
                    event(
                        parent,
                        json!({"sessionUpdate":"user_message_chunk","content":{"type":"text","text":"parent"}}),
                    ),
                    event(parent, json!({"sessionUpdate":"turn_completed"})),
                    event(
                        id,
                        json!({"sessionUpdate":"user_message_chunk","content":{"type":"text","text":"fork"}}),
                    ),
                    event(id, json!({"sessionUpdate":"turn_completed"})),
                ],
            );
        }
        let home = store(root.path()).unwrap();
        let (files, partial) = entries(Agent::Grok, root.path(), &home).unwrap();
        assert!(!partial && files.len() == 1);
        let read = || load(Agent::Grok, root.path(), &home, &files[0], None);
        let (p, revision) = read().unwrap();
        assert!(p.complete && !p.is_short());
        assert_eq!(p.turns.len(), 2);
        assert_eq!(p.turns[0].text, "parent");
        assert_eq!(p.turns[1].text, "fork");
        let path = base.join(ID).join("summary.json");
        let mut s: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        s["generated_title"] = json!("renamed");
        fs::write(&path, s.to_string()).unwrap();
        let (p, next) = read().unwrap();
        assert_ne!(revision, next);
        assert_eq!(p.title.as_deref(), Some("renamed"));
        s["info"]["id"] = json!(parent);
        fs::write(path, s.to_string()).unwrap();
        assert!(matches!(read(), Err(STALE)));
    }

    #[test]
    fn streamed_and_checkpoint_histories_are_read_once_and_revision_checked() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path().join("%2Fproject").join(ID);
        fs::create_dir_all(&dir).unwrap();
        let summary = json!({"info":{"id":ID,"cwd":"/project"},"generated_title":"Fixture","current_model_id":"Grok · Provider"});
        fs::write(dir.join("summary.json"), summary.to_string()).unwrap();
        let mut events = vec![
            event(
                ID,
                json!({"sessionUpdate":"user_message_chunk","content":{"type":"text","text":"hel"},"_meta":{"promptIndex":0}}),
            ),
            event(
                ID,
                json!({"sessionUpdate":"user_message_chunk","content":{"type":"text","text":"lo"},"_meta":{"promptIndex":0}}),
            ),
            event(
                ID,
                json!({"sessionUpdate":"tool_call","toolCallId":"t","title":"run_terminal_command","rawInput":{"command":"printf ok"},"_meta":{"x.ai/tool":{"name":"run_terminal_command","namespace":"grok_build"}}}),
            ),
            event(
                ID,
                json!({"sessionUpdate":"tool_call_update","toolCallId":"t","status":"failed","content":[{"type":"content","content":{"type":"text","text":"shell output"}}]}),
            ),
            event(
                ID,
                json!({"sessionUpdate":"turn_completed","stop_reason":"end_turn"}),
            ),
        ];
        lines(&dir.join("updates.jsonl"), &events);
        let home = store(root.path()).unwrap();
        let (files, partial) = entries(Agent::Grok, root.path(), &home).unwrap();
        assert!(!partial);
        let [file] = &files[..] else {
            panic!("expected one fixture")
        };
        assert_eq!(file.model.as_deref(), Some("Grok · Provider"));
        assert_eq!(
            file.summary,
            Some((Some("Fixture".into()), Some("/project".into())))
        );
        let read = |mode| load(Agent::Grok, root.path(), &home, file, mode).unwrap();
        let check = |p: &native::Parsed| {
            assert!(p.complete);
            assert_eq!(p.turns.iter().filter(|t| t.role == "user").count(), 1);
            assert_eq!(p.turns[0].text, "hello");
            assert!(shell::ordered(&p.turns).any(|i|matches!(i,shell::Item::Shell(s) if s.failed && s.command=="printf ok" && s.text=="shell output")));
        };
        let (p, rev) = read(None);
        check(&p);
        let chat = vec![
            json!({"type":"system","content":"hidden system"}),
            json!({"type":"user","content":"hidden context","synthetic_reason":"metadata"}),
            json!({"type":"user","prompt_index":0,"content":[{"type":"text","text":"<user_info>hidden</user_info>\n<user_query>\nhello\n</user_query>"},{"type":"image","url":"data:image/png;base64,iVBORw0KGgo="}]}),
            json!({"type":"assistant","content":"","tool_calls":[{"name":"run_terminal_command","id":"t","arguments":"{\"command\":\"printf ok\"}"}]}),
            json!({"type":"tool_result","tool_call_id":"t","content":"shell output"}),
        ];
        lines(&dir.join("chat_history.jsonl"), &chat);
        let (p, rev2) = read(None);
        check(&p);
        assert_ne!(rev, rev2);
        assert_eq!(p.turns[0].images.len(), 1);
        for tools in [true, false] {
            let (p, r) = read(Some(tools));
            assert_eq!(r, rev2);
            let text = format!("{:?}", p.turns);
            assert!(!text.contains("hidden") && !text.contains("iVBOR"));
            assert_eq!(text.contains("shell output"), tools);
            assert_eq!(text.contains("printf ok"), tools);
        }
        events[0]["params"]["sessionId"] = json!("alien");
        lines(&dir.join("updates.jsonl"), &events);
        assert!(load(Agent::Grok, root.path(), &home, file, None).is_err());
    }
}

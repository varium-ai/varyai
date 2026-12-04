//! Grok Build stores the ACP event stream and, in newer sessions, a model-facing chat checkpoint.
use super::*;
use native::field;
use serde_json::{json, Value};
use std::io::ErrorKind;
use std::path::Component;

fn snapshot_file(dir: &Dir, name: &str, limit: usize) -> Result<Vec<u8>> {
    let f = pi::regular(dir, Path::new(name))?;
    if f.metadata().map_err(|_| STALE)?.len() > limit as u64 {
        return Err(UNSUPPORTED);
    }
    let mut bytes = Vec::new();
    f.take(limit as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| FAILED)?;
    if bytes.len() > limit {
        return Err(UNSUPPORTED);
    }
    Ok(bytes)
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
                let len = session
                    .symlink_metadata("summary.json")
                    .map_err(|_| STALE)?
                    .len();
                if len > 1 << 20 {
                    return Err(UNSUPPORTED);
                }
                if len > remaining as u64 {
                    remaining = 0;
                    return Err(UNSUPPORTED);
                }
                remaining -= len as usize;
                let bytes = snapshot_file(&session, "summary.json", len as usize)?;
                let s = summary(&bytes, id)?;
                if field(&s, "session_kind").starts_with("subagent") {
                    return Ok(None);
                }
                let meta = session
                    .symlink_metadata("updates.jsonl")
                    .map_err(|_| STALE)?;
                if !meta.is_file() {
                    return Err(STALE);
                }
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
                    slug.join(id).join("updates.jsonl"),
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

fn rows(bytes: &[u8]) -> impl Iterator<Item = Result<Value>> + '_ {
    bytes
        .split(|b| *b == b'\n')
        .filter(|line| !line.iter().all(u8::is_ascii_whitespace))
        .enumerate()
        .map(|(i, l)| {
            if i >= 60_000 {
                return Err(UNSUPPORTED);
            }
            serde_json::from_slice(l).map_err(|_| UNSUPPORTED)
        })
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
    bytes: &[u8],
    stream: bool,
    export: Option<bool>,
) -> Result<HashMap<String, Tool>> {
    let mut tools = HashMap::<String, Tool>::new();
    let mut chunks = Chunks::default();
    let own = field(&s["info"], "id");
    let parent = s["parent_session_id"].as_str();
    let mut seen_own = false;
    let mut in_turn = false;
    for row in rows(bytes) {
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
            continue;
        }
        out.records += 1;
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
                    if stream {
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
            _ if stream => out.complete = false,
            _ => (),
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
    Ok(tools)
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
    bytes: &[u8],
    tools: &HashMap<String, Tool>,
    export: Option<bool>,
) -> Result<usize> {
    let mut count = 0;
    for row in rows(bytes) {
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
    if id.to_str() != Some(&file.id) || !canonical_id(&file.id) || name != "updates.jsonl" {
        return Err(STALE);
    }
    let dir = pi::child(&pi::child(home, Path::new(project))?, Path::new(id))?;
    let metadata = || {
        ["summary.json", "updates.jsonl", "chat_history.jsonl"]
            .into_iter()
            .map(|n| match dir.symlink_metadata(n) {
                Ok(m) if m.is_file() => Ok(Some((m.len(), m.modified().map_err(|_| STALE)?))),
                Err(e) if n == "chat_history.jsonl" && e.kind() == ErrorKind::NotFound => Ok(None),
                _ => Err(STALE),
            })
            .collect::<Result<Vec<_>>>()
    };
    let before = metadata()?;
    let summary_bytes = snapshot_file(&dir, "summary.json", 1 << 20)?;
    let s = summary(&summary_bytes, &file.id)?;
    if field(&s, "session_kind").starts_with("subagent")
        || s.get("chat_format_version").is_some_and(|v| v != 1)
    {
        return Err(UNSUPPORTED);
    }
    let events = snapshot_file(&dir, "updates.jsonl", MAX_BYTES - summary_bytes.len())?;
    let history = if before[2].is_some() {
        Some(snapshot_file(
            &dir,
            "chat_history.jsonl",
            MAX_BYTES - summary_bytes.len() - events.len(),
        )?)
    } else {
        None
    };
    if before != metadata()? {
        return Err(STALE);
    }
    let complete = events.is_empty() || events.ends_with(b"\n");
    let mut out = native::Parsed::empty(complete, export);
    out.cwd = pi::label(&s["info"]["cwd"]);
    out.title = title(&s);
    out.countable_history = s["parent_session_id"].is_null();
    let tools = updates(&mut out, &s, &events, history.is_none(), export)?;
    if let Some(h) = &history {
        out.complete &= h.is_empty() || h.ends_with(b"\n");
        let count = chat(&mut out, h, &tools, export)?;
        if s["num_chat_messages"]
            .as_u64()
            .is_some_and(|n| n != count as u64)
        {
            out.complete = false;
        }
        out.records += count;
    } else if s["num_messages"]
        .as_u64()
        .is_some_and(|n| n != out.records as u64)
        || (out.turns.is_empty() && s["num_chat_messages"].as_u64().is_some_and(|n| n > 0))
    {
        out.complete = false;
    }
    if out.title.is_none() {
        out.title = out
            .turns
            .iter()
            .find(|t| t.role == "user" && !t.text.is_empty())
            .map(|t| t.text.chars().take(96).collect());
    }
    let revision = digest(
        format!(
            "{}:{}:{}",
            digest(&summary_bytes),
            digest(&events),
            history.as_deref().map(digest).unwrap_or_default()
        )
        .as_bytes(),
    );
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

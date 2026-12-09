use super::*;
pub(super) mod gemini;
use serde::de::{IgnoredAny, MapAccess, Visitor};
use serde::{Deserialize, Deserializer};
use std::fmt;

type Summary = (String, Option<String>, Option<String>);

fn field<'a>(v: &'a Value, key: &str) -> Option<&'a str> {
    v.get(key)?.as_str()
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
        Agent::ClaudeDesktop | Agent::Qoder | Agent::Workbuddy | Agent::WorkbuddyAi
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
) -> Result<Option<String>> {
    if journal {
        let rows = gemini::read_journal(buf, id, parsed)?;
        Ok(gemini::messages(rows.values(), parsed))
    } else {
        let doc: Value = serde_json::from_slice(buf).map_err(|_| UNSUPPORTED)?;
        if field(&doc, "sessionId") != Some(id) {
            return Err(STALE);
        }
        parsed.title = label(field(&doc, "summary"));
        let rows = doc["messages"].as_array().ok_or(UNSUPPORTED)?;
        parsed.countable_history &= rows.len() <= MAX_RECORDS;
        Ok(gemini::messages(rows.iter(), parsed))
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
    for msg in messages.iter().take(MAX_RECORDS) {
        message(
            &mut parsed,
            field(msg, "role"),
            &msg["content"],
            field(msg, "timestamp"),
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
            gemini_metadata(&buf, &id, journal, &mut parsed)?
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
    push_text(parsed, role, &visible_text(content), at);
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

fn visible_text(content: &Value) -> String {
    visible_parts(content).collect::<Vec<_>>().join("\n")
}

fn visible_parts(content: &Value) -> impl Iterator<Item = &str> {
    content.as_str().into_iter().chain(
        content
            .as_array()
            .into_iter()
            .flatten()
            .filter(|p| {
                p.get("thought").is_none_or(|v| v != true)
                    && matches!(
                        field(p, "type"),
                        None | Some("text" | "input_text" | "output_text")
                    )
            })
            .filter_map(|p| field(p, "text")),
    )
}

fn push_text(parsed: &mut native::Parsed, role: &str, text: &str, at: Option<&str>) {
    if !text.trim().is_empty() {
        if role == "user" && parsed.title.is_none() {
            parsed.title = label(Some(text));
        }
        parsed
            .turns
            .push(Turn::text(role, text, at.unwrap_or_default()));
    }
}

fn records(buf: &[u8], whole: bool) -> impl Iterator<Item = Result<Value>> + '_ {
    buf.split_inclusive(|b| *b == b'\n')
        .take(MAX_RECORDS)
        .take_while(move |l| whole || l.ends_with(b"\n"))
        .filter(|l| !l.iter().all(u8::is_ascii_whitespace))
        .map(|l| serde_json::from_slice(l).map_err(|_| UNSUPPORTED))
}

fn kimi_wire(parsed: &mut native::Parsed, buf: &[u8], whole: bool) -> Result<()> {
    for record in records(buf, whole) {
        let v = record?;
        if field(&v, "agentId").is_some_and(|id| id != "main") {
            continue;
        }
        let time = v["time"].as_i64().filter(|n| *n > 0).map(|n| n.to_string());
        let at = time.as_deref().or_else(|| field(&v, "time"));
        match field(&v, "type") {
            Some("turn.prompt" | "turn.steer") if v["origin"]["kind"] == "user" => {
                message(parsed, Some("user"), &v["input"], at)
            }
            Some("context.append_loop_event")
                if v["event"]["type"] == "content.part" && v["event"]["part"]["type"] == "text" =>
            {
                message(parsed, Some("assistant"), &v["event"]["part"]["text"], at)
            }
            Some("context.append_message")
                if v.get("time").is_none_or(|t| t.as_i64() == Some(0)) =>
            {
                message(
                    parsed,
                    field(&v["message"], "role"),
                    &v["message"]["content"],
                    None,
                )
            }
            _ => (),
        }
    }
    Ok(())
}

// Qwen resumes from the last conversation record and follows its parent links.
// Side-channel snapshots have their own chains and never select the active leaf.
fn qwen_branch(parsed: &mut native::Parsed, buf: &[u8], whole: bool, id: &str) -> Result<()> {
    if !whole || buf.split_inclusive(|b| *b == b'\n').count() > MAX_RECORDS {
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

    for v in branch.iter().rev().flatten() {
        let role = field(v, "type");
        // Ordinary Qwen turns contain bookkeeping and tool results in the parent chain.
        // A rewind is represented by its new parent. Compacted content stays private.
        match (role, field(v, "subtype")) {
            (Some("user" | "assistant"), None) if v["subtype"].is_null() => (),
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
            )
        {
            continue;
        }
        if role == Some("user") {
            if let Some(display) = v
                .pointer("/systemPayload/displayText")
                .and_then(Value::as_str)
            {
                push_text(parsed, "user", display, field(v, "timestamp"));
                continue;
            }
        }
        if role == Some("user") {
            let text = visible_parts(&v["message"]["parts"])
                .filter(|text| {
                    let text = text.trim();
                    !(text.starts_with("<qwen:user-prompt-submit-context>")
                        && text.ends_with("</qwen:user-prompt-submit-context>"))
                })
                .collect::<Vec<_>>()
                .join("\n");
            push_text(parsed, "user", &text, field(v, "timestamp"));
        } else {
            message(parsed, role, &v["message"]["parts"], field(v, "timestamp"));
        }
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
    let mut nodes = HashMap::new();
    let mut leaf = None;
    let desktop = agent == Agent::ClaudeDesktop;
    if desktop {
        parsed.countable_history &= whole && buf.split(|b| *b == b'\n').count() <= MAX_RECORDS;
    }
    for record in records(buf, whole) {
        let v = record?;
        if field(&v, "sessionId").is_some_and(|s| s != id) {
            return Err(STALE);
        }
        if desktop
            && (v["isCompactSummary"] == true
                || matches!(field(&v, "type"), Some("summary" | "compact_boundary"))
                || v["subtype"] == "compact_boundary")
        {
            parsed.countable_history = false;
        }
        if v["isSidechain"] == true {
            continue;
        }
        if agent == Agent::Qoder && field(&v, "type") == Some("active-leaf") {
            if let Some(id) = field(&v, "leafUuid") {
                leaf = Some(id.to_owned());
            }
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
    if desktop && leaf.is_none() {
        parsed.countable_history = false;
    }
    let mut branch = Vec::new();
    while let Some(key) = leaf {
        let Some(v) = nodes.remove(&key) else {
            if desktop {
                parsed.countable_history = false;
            }
            break;
        };
        leaf = field(&v, "parentUuid").map(str::to_owned);
        branch.push(v);
    }
    for v in branch.iter().rev() {
        if v["isMeta"] == true || v["isCompactSummary"] == true {
            continue;
        }
        let role = field(v, "type");
        if agent == Agent::Qoder && role == Some("user") && v["origin"]["kind"] == "human" {
            if let Some(text) = field(&v["humanInput"], "text") {
                push_text(parsed, "user", text, field(v, "timestamp"));
                continue;
            }
        }
        if field(&v["message"], "role") == role {
            message(
                parsed,
                role,
                &v["message"]["content"],
                field(v, "timestamp"),
            );
        }
    }
    Ok(())
}

pub(in crate::session_manager::history) fn prompt_title(
    agent: Agent,
    home: &Dir,
    file: &FileEntry,
    budget: &mut usize,
) -> Option<String> {
    let mut parsed = native::Parsed::empty(false, None);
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
    if agent == Agent::Kimi {
        kimi_wire(&mut parsed, &buf, whole).ok()?;
    } else if agent == Agent::Qoder {
        if !whole {
            return None;
        }
        if path.components().count() == 3 {
            claude_branch(agent, &mut parsed, &buf, true, &file.id).ok()?;
        } else {
            for row in records(&buf, true) {
                let row = row.ok()?;
                if row["type"] == "user"
                    && row["isSidechain"] != true
                    && row["isMeta"] != true
                    && field(&row, "sessionId") == Some(&file.id)
                {
                    message(&mut parsed, Some("user"), &row["message"]["content"], None);
                    if parsed.title.is_some() {
                        break;
                    }
                }
            }
        }
    } else {
        qwen_branch(&mut parsed, &buf, whole, &file.id).ok()?;
        if parsed.turns.is_empty() {
            return None;
        }
    }
    parsed.title
}

// Count prompts in the entire native file, including inactive branches and non-text
// prompts. An uncertain or inherited history must never be selected for bulk cleanup.
pub(in crate::session_manager::history) fn short_prompt_count(
    agent: Agent,
    home: &Dir,
    file: &FileEntry,
) -> Option<bool> {
    let path = match agent {
        Agent::Kimi => {
            compression::find(home, &file.path.parent()?.join("agents/main/wire.jsonl")).ok()??
        }
        Agent::Qoder => file.path.clone(),
        _ => return None,
    };
    let (buf, true) = bytes(home, &path, MAX_BYTES).ok()? else {
        return None;
    };
    let mut count = 0;
    for (i, line) in buf.split_inclusive(|b| *b == b'\n').enumerate() {
        if i >= MAX_RECORDS {
            return None;
        }
        if line.iter().all(u8::is_ascii_whitespace) {
            continue;
        }
        let row: Value = serde_json::from_slice(line).ok()?;
        let kind = field(&row, "type")?;
        if agent == Agent::Qoder {
            if field(&row, "sessionId").is_some_and(|s| s != file.id)
                || row["isCompactSummary"] == true
                || kind == "summary"
            {
                return None;
            }
            if kind == "user" {
                if field(&row, "sessionId") != Some(&file.id) {
                    return None;
                }
                if row["message"]["content"].as_array().is_some_and(|parts| {
                    !parts.is_empty() && parts.iter().all(|p| p["type"] == "tool_result")
                }) {
                    continue;
                }
                count += 1;
            }
        } else {
            if field(&row, "agentId").is_some_and(|s| s != "main") {
                continue;
            }
            match kind {
                "turn.prompt" | "turn.steer" if row["origin"]["kind"] == "user" => count += 1,
                "context.append_message"
                    if row["message"]["role"] == "user"
                        && row["time"].as_i64().unwrap_or(0) == 0 =>
                {
                    count += 1
                }
                k if k.contains("fork") || k.contains("compact") || k.contains("restore") => {
                    return None
                }
                _ => (),
            }
        }
        if count >= 2 {
            return Some(false);
        }
    }
    (count > 0).then_some(true)
}

pub(super) fn load(agent: Agent, home: &Dir, file: &FileEntry) -> Result<(native::Parsed, String)> {
    let (buf, whole) = bytes(home, &file.path, MAX_BYTES)?;
    let revision = digest(&buf);
    let mut parsed = native::Parsed::empty(false, None);
    (parsed.title, parsed.cwd) = file.summary.clone().unwrap_or_default();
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
            gemini_metadata(&buf, &file.id, journal, &mut parsed)?;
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
        let wire = compression::find(
            home,
            &file.path.with_file_name("agents").join("main/wire.jsonl"),
        )?
        .ok_or(STALE)?;
        let (wire_bytes, wire_whole) = bytes(home, &wire, MAX_BYTES)?;
        kimi_wire(&mut parsed, &wire_bytes, wire_whole)?;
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
        claude_branch(agent, &mut parsed, &buf, whole, &file.id)?;
        return Ok((parsed, revision));
    }
    if agent == Agent::DeepseekHarness {
        parsed.countable_history = whole
            && buf
                .split_inclusive(|b| *b == b'\n')
                .take(MAX_RECORDS + 1)
                .count()
                <= MAX_RECORDS;
    }
    for record in records(&buf, whole) {
        let v = record?;
        let ty = field(&v, "type");
        if matches!(ty, Some("session" | "init" | "session_meta"))
            && header(agent, &file.path, &v)?.0 != file.id
        {
            return Err(STALE);
        }
        let at = field(&v, "timestamp");
        if field(&v, "sessionId").is_some_and(|id| id != file.id) {
            return Err(STALE);
        }
        match agent {
            Agent::Workbuddy | Agent::WorkbuddyAi if ty == Some("message") => {
                if field(&v, "role") == Some("user") {
                    let words = visible_parts(&v["content"])
                        .filter_map(workbuddy_prompt)
                        .collect::<Vec<_>>()
                        .join("\n");
                    push_text(&mut parsed, "user", &words, at);
                } else {
                    message(&mut parsed, field(&v, "role"), &v["content"], at);
                }
            }
            Agent::Workbuddy | Agent::WorkbuddyAi => (),
            Agent::DeepseekHarness => {
                if ty == Some("session/title") {
                    update_deepseek_title(&mut parsed.title, &file.id, &v);
                }
                let role = match ty {
                    Some("user/message") if deepseek_harness::is_user_prompt(&v) => Some("user"),
                    Some("assistant/message") => Some("assistant"),
                    _ => None,
                };
                if let Some(content) = v
                    .pointer("/data/content")
                    .or_else(|| v.pointer("/data/message/content"))
                {
                    let time = v["time"].as_i64().map(|stamp| stamp.to_string());
                    message(
                        &mut parsed,
                        role,
                        content,
                        time.as_deref().or_else(|| field(&v, "time")).or(at),
                    );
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
                if matches!(ty, Some("assistant" | "user"))
                    && v["message"]["role"].as_str().is_none_or(|r| Some(r) == ty)
                {
                    message(&mut parsed, ty, &v["message"]["content"], at);
                }
            }
            Agent::Openclaw | Agent::Hermes => {
                let msg = if ty == Some("message") {
                    &v["message"]
                } else if agent == Agent::Hermes {
                    &v
                } else {
                    continue;
                };
                message(&mut parsed, field(msg, "role"), &msg["content"], at);
            }
            _ => return Err(UNSUPPORTED),
        }
    }
    Ok((parsed, revision))
}

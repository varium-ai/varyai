//! Read conversation content, not protocol instructions, reasoning or usage events.
use super::*;
use indexmap::IndexMap;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};

pub(super) struct Parsed {
    pub body_unavailable: Option<&'static str>,
    export_tools: Option<bool>,
    search_only: bool,
    activity_only: bool,
    pub cwd: Option<String>,
    pub title: Option<String>,
    pub provider: Option<String>,
    pub model: Option<String>,
    pub turns: Vec<Turn>,
    pub complete: bool,
    pub(super) countable_history: bool,
    pub(super) native_prompt_count: Option<usize>,
    pub(super) metadata_only: bool,
    pub paginated: bool,
    pub records: usize,
}

impl Parsed {
    pub(super) fn empty(complete: bool, export_tools: Option<bool>) -> Self {
        Self {
            body_unavailable: None,
            search_only: false,
            activity_only: false,
            cwd: None,
            title: None,
            provider: None,
            model: None,
            turns: Vec::new(),
            complete,
            countable_history: true,
            native_prompt_count: None,
            metadata_only: false,
            paginated: false,
            records: 0,
            export_tools,
        }
    }

    pub(super) fn turn_count(&self) -> Option<usize> {
        if !self.countable_history {
            return None;
        }
        self.native_prompt_count.or_else(|| {
            self.complete
                .then(|| self.turns.iter().filter(|t| t.role == "user").count())
        })
    }

    pub fn is_short(&self) -> bool {
        self.turn_count().is_some_and(|n| n < 2)
    }

    pub(super) fn blocks(&mut self, role: &str, content: &Value, at: &str, native_tools: bool) {
        if let Some(tools) = self.export_tools {
            export::blocks(self, role, content, tools);
            return;
        }
        if !matches!(role, "user" | "assistant") {
            return;
        }
        let mut parts = Vec::new();
        let mut images = Vec::new();
        if let Some(s) = content.as_str() {
            parts.push(s);
        } else if let Some(blocks) = content.as_array() {
            for b in blocks {
                match field(b, "type") {
                    "input_text" | "output_text" | "text" => parts.push(field(b, "text")),
                    "thinking" | "redacted_thinking" => (),
                    _ if is_image_block(b) => {
                        if self.activity_only {
                            if role == "user" {
                                images.push(String::new());
                            }
                            continue;
                        }
                        let url = image_data_url(b);
                        if !valid_image(&url) || role != "user" {
                            self.complete = false;
                        }
                        images.push(url);
                    }
                    "tool_use" | "tool_result" => {
                        self.flush_message(role, &mut parts, &mut images, at);
                        if b["type"] == "tool_use" {
                            if role == "assistant" && !self.search_only && !self.activity_only {
                                if let Some(url) = claude_widget_preview(b) {
                                    self.complete = false;
                                    self.turns.push(Turn {
                                        role: "assistant".into(),
                                        text: String::new(),
                                        at: at.into(),
                                        images: vec![url],
                                        attachments: vec![],
                                        image_links: vec![],
                                        direct_codex_content: false,
                                        inline_body_end: None,
                                        steps: vec![],
                                        tool: None,
                                    });
                                }
                            }
                            self.note(
                                "call",
                                field(b, "id"),
                                field(b, "name"),
                                &b["input"],
                                at,
                                (native_tools && role == "assistant")
                                    .then(|| shell::claude_call(b))
                                    .flatten(),
                            );
                        } else {
                            self.note(
                                if b["is_error"] == true {
                                    "error"
                                } else {
                                    "result"
                                },
                                field(b, "tool_use_id"),
                                "",
                                &b["content"],
                                at,
                                (native_tools && role == "user")
                                    .then(|| shell::output(&b["content"], b["is_error"] == true))
                                    .flatten(),
                            );
                        }
                    }
                    _ => self.complete = false,
                }
            }
        } else {
            self.complete = false;
        }
        let start = self.turns.len();
        self.flush_message(role, &mut parts, &mut images, at);
        if role == "user" && !self.activity_only {
            if let Some(turn) = self.turns.get_mut(start) {
                turn.image_links = super::images::native_links(content);
            }
        }
    }

    pub(super) fn flush_message(
        &mut self,
        role: &str,
        parts: &mut Vec<&str>,
        images: &mut Vec<String>,
        at: &str,
    ) {
        let text = parts
            .drain(..)
            .filter(|s| role != "user" || !runtime_text(s))
            .collect::<Vec<_>>()
            .join("\n");
        if !text.trim().is_empty() || !images.is_empty() {
            self.turns.push(Turn {
                role: role.into(),
                text,
                at: at.into(),
                images: std::mem::take(images),
                attachments: vec![],
                image_links: vec![],
                direct_codex_content: false,
                inline_body_end: None,
                steps: vec![],
                tool: None,
            });
        }
    }

    pub(super) fn note(
        &mut self,
        kind: &str,
        id: &str,
        name: &str,
        body: &Value,
        at: &str,
        part: Option<shell::Part>,
    ) {
        if self.search_only || self.activity_only {
            return;
        }
        if let Some(tools) = self.export_tools {
            if tools {
                export::tool(&mut self.turns, kind, name, body);
            }
            return;
        }
        let raw = body
            .as_str()
            .map(str::to_owned)
            .unwrap_or_else(|| body.to_string());
        let mut turn = Turn::text(
            "assistant",
            &format!(
                "[Historical tool {kind}: {name} {id}]\n{}",
                shell::bounded(&raw)
            ),
            at,
        );
        if !id.trim().is_empty() {
            turn.tool = Some(shell::Record {
                id: id.into(),
                part,
            });
        }
        self.turns.push(turn);
    }

    fn response(&mut self, p: &Value, at: &str) {
        match field(p, "type") {
            "message" => {
                let start = self.turns.len();
                self.blocks(field(p, "role"), &p["content"], at, false);
                if let ([turn], Some([first, rest @ ..])) = (
                    &mut self.turns[start..],
                    p["content"].as_array().map(Vec::as_slice),
                ) {
                    turn.direct_codex_content = turn.role == "user"
                        && field(first, "type") == "input_text"
                        && rest
                            .iter()
                            .all(|block| field(block, "type") == "input_image");
                    turn.inline_body_end = super::images::inline_body_end(turn, &p["content"]);
                }
            }
            "reasoning" | "magpie_reasoning" if self.export_tools == Some(true) => {
                export::thinking_step(&mut self.turns)
            }
            "reasoning" | "magpie_reasoning" => (),
            // Runtime tool catalogs, reasoning settings, and inter-agent coordination
            // messages do not belong to the user-facing conversation.
            "additional_tools" if p["tools"].is_array() => (),
            "configuration_update" if p["reasoning"].is_object() => (),
            "agent_message"
                if p["author"].is_string()
                    && p["recipient"].is_string()
                    && p["content"].is_array() => {}
            "web_search_call"
                if p["id"].is_string() || p["status"].is_string() || p["action"].is_object() =>
            {
                let fallback = json!({"status": field(p, "status")});
                self.note(
                    "call",
                    field(p, "id"),
                    "web_search",
                    p.get("action")
                        .filter(|action| !action.is_null())
                        .unwrap_or(&fallback),
                    at,
                    None,
                );
            }
            "tool_search_call" if p.get("arguments").is_some_and(|args| !args.is_null()) => self
                .note(
                    "call",
                    field(p, "call_id"),
                    "tool_search",
                    &p["arguments"],
                    at,
                    None,
                ),
            "tool_search_output" => {
                if let Some(tools) = p["tools"].as_array() {
                    self.note(
                        "result",
                        field(p, "call_id"),
                        "tool_search",
                        &json!({"tool_count": tools.len()}),
                        at,
                        None,
                    );
                } else {
                    self.complete = false;
                }
            }
            "function_call" | "custom_tool_call" | "local_shell_call" => self.note(
                "call",
                p["call_id"]
                    .as_str()
                    .or_else(|| {
                        (p["type"] == "local_shell_call")
                            .then(|| p["id"].as_str())
                            .flatten()
                    })
                    .unwrap_or_default(),
                field(p, "name"),
                p.get("arguments")
                    .or_else(|| p.get("input"))
                    .unwrap_or(&p["action"]),
                at,
                shell::codex_call(p),
            ),
            "function_call_output" | "custom_tool_call_output" => self.note(
                "result",
                field(p, "call_id"),
                "",
                &p["output"],
                at,
                (p["type"] == "function_call_output")
                    .then(|| shell::codex_output(&p["output"]))
                    .flatten(),
            ),
            "image_generation_call" => {
                // Handoff and export do not replay generated-image response items.
                self.complete = false;
                if !self.search_only && self.export_tools.is_none() && !self.activity_only {
                    if let Some(url) = generated_image_url(p) {
                        self.turns.push(Turn {
                            role: "assistant".into(),
                            text: String::new(),
                            at: at.into(),
                            images: vec![url],
                            attachments: vec![],
                            image_links: vec![],
                            direct_codex_content: false,
                            inline_body_end: None,
                            steps: vec![],
                            tool: None,
                        });
                    }
                }
            }
            _ => self.complete = false,
        }
    }
}

pub(super) fn sniff_raster_mime(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some("image/png")
    } else if bytes.starts_with(b"\xff\xd8\xff") {
        Some("image/jpeg")
    } else if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        Some("image/gif")
    } else if bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP") {
        Some("image/webp")
    } else {
        None
    }
}

pub(super) fn visible_visual_block(block: &Value) -> bool {
    ["thought", "ignored", "synthetic", "isMeta", "isSidechain"]
        .iter()
        .all(|key| block[*key] != true)
}

pub(super) fn claude_widget_preview(block: &Value) -> Option<String> {
    if block["type"] != "tool_use"
        || block["name"] != "mcp__visualize__show_widget"
        || !visible_visual_block(block)
    {
        return None;
    }
    super::svg::claude_widget_svg(block["input"]["widget_code"].as_str()?)
}

pub(super) fn is_image_block(block: &Value) -> bool {
    if block["thought"] == true || block["ignored"] == true || block["synthetic"] == true {
        return false;
    }
    match field(block, "type") {
        "image" | "image_url" | "input_image" | "output_image" => true,
        "file" | "input_file" => {
            field(block, "mime").starts_with("image/")
                || field(block, "mime_type").starts_with("image/")
        }
        "" | "inline_data" => {
            field(&block["inlineData"], "mimeType").starts_with("image/")
                || field(&block["inline_data"], "mime_type").starts_with("image/")
        }
        _ => false,
    }
}

pub(super) fn image_data_url(block: &Value) -> String {
    if let Some(url) = block["image_url"]
        .as_str()
        .or_else(|| block["image_url"]["url"].as_str())
        .or_else(|| block["url"].as_str())
        .or_else(|| block["dataUrl"].as_str())
        .or_else(|| block["source"]["url"].as_str())
    {
        return url.to_owned();
    }
    let source = block
        .get("source")
        .or_else(|| block.get("inlineData"))
        .or_else(|| block.get("inline_data"))
        .unwrap_or(block);
    let mime = ["media_type", "mimeType", "mime_type", "mime"]
        .into_iter()
        .find_map(|key| source[key].as_str())
        .unwrap_or_default();
    let data = field(source, "data");
    if data.starts_with("data:image/") {
        return data.to_owned();
    }
    format!("data:{mime};base64,{data}")
}

fn generated_image_url(payload: &Value) -> Option<String> {
    use base64::{engine::general_purpose::STANDARD, Engine};
    let data = payload["result"].as_str().filter(|s| !s.is_empty())?;
    let Ok(bytes) = STANDARD.decode(data) else {
        return Some(String::new());
    };
    let Some(mime) = sniff_raster_mime(&bytes) else {
        return Some(String::new());
    };
    Some(format!("data:{mime};base64,{data}"))
}

pub(super) fn valid_image(url: &str) -> bool {
    use base64::{engine::general_purpose::STANDARD, Engine};
    let Some((mime, data)) = url.split_once(";base64,") else {
        return false;
    };
    let Ok(b) = STANDARD.decode(data) else {
        return false;
    };
    sniff_raster_mime(&b).is_some_and(|detected| mime.strip_prefix("data:") == Some(detected))
}

pub(super) fn field<'a>(v: &'a Value, k: &str) -> &'a str {
    v[k].as_str().unwrap_or_default()
}
pub(super) fn runtime_text(s: &str) -> bool {
    let s = s.trim_start();
    [
        "<environment_context>",
        "<permissions instructions>",
        "<collaboration_mode>",
        "# AGENTS.md instructions for ",
        "<turn_aborted>",
        "<system-reminder>",
        "<local-command-",
        "<command-name>",
        "<command-message>",
        "<command-args>",
    ]
    .iter()
    .any(|p| s.starts_with(p))
}

pub(super) fn decode(
    agent: Agent,
    id: &str,
    bytes: &[u8],
    whole: bool,
) -> Result<Parsed, &'static str> {
    decode_with_export(agent, id, bytes, whole, None)
}

pub(super) fn decode_with_export(
    agent: Agent,
    id: &str,
    bytes: &[u8],
    whole: bool,
    export_tools: Option<bool>,
) -> Result<Parsed> {
    let records = bytes
        .split(|b| *b == b'\n')
        .filter(|line| !line.is_empty())
        .map(|line| Ok(serde_json::from_slice(line).ok()));
    decode_records(
        agent,
        id,
        records,
        whole && bytes.ends_with(b"\n"),
        export_tools,
    )
}

// Only the selected file is streamed. Digest every byte, including unreadable
// records, so confirmation cannot be reused for a different transcript.
pub(super) fn stream(
    file: cap_std::fs::File,
    path: &Path,
    agent: Agent,
    id: &str,
    export: Option<bool>,
) -> Result<(Parsed, String, usize, u64)> {
    let mut journal = super::journal::Journal::open(file, path)?;
    let mut parsed = decode_records(agent, id, journal.by_ref(), true, export)?;
    let (revision, size, whole, current_size) = journal.finish()?;
    parsed.complete &= whole;
    Ok((parsed, revision, size, current_size))
}

pub(super) fn stream_activity(
    file: cap_std::fs::File,
    path: &Path,
    agent: Agent,
    id: &str,
) -> Result<Parsed> {
    let mut journal = super::journal::Journal::open_unhashed(file, path)?;
    let (parsed, _) = decode_records_mode(agent, id, journal.by_ref(), true, None, None, true)?;
    journal.finish()?;
    Ok(parsed)
}

pub(super) fn decode_records(
    agent: Agent,
    id: &str,
    records: impl Iterator<Item = Result<Option<Value>>>,
    whole: bool,
    export_tools: Option<bool>,
) -> Result<Parsed> {
    decode_records_mode(agent, id, records, whole, export_tools, None, false)
        .map(|(parsed, _)| parsed)
}

pub(super) fn search_records(
    id: &str,
    records: impl Iterator<Item = Result<Option<Value>>>,
    needle: &str,
) -> Result<bool> {
    decode_records_mode(Agent::Codex, id, records, true, None, Some(needle), false)
        .map(|(_, found)| found)
}

fn decode_records_mode(
    agent: Agent,
    id: &str,
    records: impl Iterator<Item = Result<Option<Value>>>,
    whole: bool,
    export_tools: Option<bool>,
    search: Option<&str>,
    activity_only: bool,
) -> Result<(Parsed, bool)> {
    let mut found = false;
    let mut search_seen_user = false;
    let mut out = Parsed::empty(whole, export_tools);
    out.search_only = search.is_some();
    out.activity_only = activity_only;
    let mut nodes = IndexMap::new();
    let mut leaf = String::new();
    let mut identity = false;
    let mut relocated = None;
    let mut mirrored_users = 0;
    let mut codex_messages = super::codex_events::Messages::default();
    for (i, record) in records.enumerate() {
        let Some(v) = record? else {
            out.complete = false;
            continue;
        };
        let at = field(&v, "timestamp");
        out.records += 1;
        let kind = field(&v, "type");
        match agent {
            Agent::Codex => {
                let p = &v["payload"];
                match kind {
                    "session_meta" => {
                        if identity || field(p, "id") != id || p["source"].get("subagent").is_some()
                        {
                            return Err(UNSUPPORTED);
                        }
                        identity = true;
                        out.cwd = p["cwd"].as_str().map(str::to_owned);
                        out.provider = p["model_provider"].as_str().map(str::to_owned);
                        out.paginated = field(p, "history_mode") == "paginated";
                        if !matches!(field(p, "history_mode"), "" | "legacy" | "paginated")
                            || !p["history_base"].is_null()
                        {
                            out.complete = false;
                        }
                    }
                    "response_item" => {
                        codex_messages.response(p);
                        out.response(p, at);
                    }
                    "compacted" => {
                        out.countable_history = false;
                        if export_tools.is_some() {
                            return Err(UNSUPPORTED);
                        }
                        // A checkpoint replaces model context, not the preceding
                        // conversation in the journal. Never replay its duplicate messages.
                        if !search_seen_user && !out.turns.iter().any(|turn| turn.role == "user") {
                            out.complete = false;
                            if let Some(history) = p["replacement_history"].as_array() {
                                for item in history {
                                    out.response(item, at);
                                }
                            }
                        }
                    }
                    "event_msg" => {
                        codex_messages.event(p, at, &mut out);
                        if field(p, "type") == "user_message" {
                            mirrored_users += 1;
                        }
                        if field(p, "type") == "turn_aborted" {
                            out.countable_history = false;
                        }
                        if field(p, "type") == "thread_rolled_back" {
                            // An unverified branch must not reintroduce withdrawn messages.
                            out.turns.clear();
                            found = false;
                            search_seen_user = false;
                            codex_messages = super::codex_events::Messages::default();
                            out.countable_history = false;
                            out.complete = false;
                        }
                    }
                    "turn_context" | "world_state" | "token_usage_record" => (),
                    "inter_agent_communication_metadata" if p.is_object() => (),
                    _ => out.complete = false,
                }
                if let Some(needle) = search {
                    // Search retains only one decoded record. Mirrored completed
                    // events contain the same searchable text as their protocol copy.
                    std::mem::take(&mut codex_messages).finish(&mut out);
                    for turn in out.turns.drain(..) {
                        search_seen_user |= turn.role == "user";
                        found |= matches!(turn.role.as_str(), "user" | "assistant")
                            && turn.text.to_lowercase().contains(needle);
                    }
                }
                if out.paginated && v["ordinal"].as_u64() != Some(i as u64) {
                    out.complete = false;
                }
            }
            Agent::Claude => {
                if v["sessionId"].as_str().is_some_and(|s| s != id)
                    || kind == "fork-context-ref"
                    || matches!(
                        field(&v, "entrypoint"),
                        "claude-desktop" | "cowork" | "local-agent" | "desktop"
                    )
                {
                    return Err(UNSUPPORTED);
                }
                identity |= v["sessionId"] == id;
                if let Some(cwd) = v["relocatedCwd"].as_str() {
                    relocated = Some(cwd.to_owned());
                }
                let key = field(&v, "uuid").to_owned();
                if matches!(kind, "user" | "assistant")
                    && v["isSidechain"] != true
                    && (key.is_empty() || v["message"]["role"] != kind)
                {
                    out.countable_history = false;
                    if export_tools.is_some() {
                        return Err(UNSUPPORTED);
                    }
                }
                if !key.is_empty() && v["isSidechain"] != true {
                    if matches!(kind, "user" | "assistant")
                        || (super::super::providers::claude_events::event(&v).is_some()
                            && field(&v, "parentUuid") == leaf)
                    {
                        leaf = key.clone();
                        if let Some(cwd) = v["cwd"].as_str() {
                            out.cwd = Some(cwd.into());
                        }
                    }
                    if nodes.insert(key, v).is_some() {
                        out.complete = false;
                    }
                }
            }
            _ => return Err(UNSUPPORTED),
        }
    }
    codex_messages.finish(&mut out);
    if mirrored_users > out.turns.iter().filter(|t| t.role == "user").count() {
        out.countable_history = false;
    }
    if !identity {
        return Err(UNSUPPORTED);
    }
    if agent == Agent::Claude {
        let mut chain = Vec::new();
        let mut seen = HashSet::new();
        let mut key = leaf.as_str();
        while !key.is_empty() {
            if !seen.insert(key) {
                out.complete = false;
                break;
            }
            let Some(index) = nodes.get_index_of(key) else {
                out.complete = false;
                break;
            };
            let v = &nodes[index];
            chain.push(index);
            if v["subtype"] == "compact_boundary" {
                out.countable_history = false;
                if export_tools.is_some() {
                    return Err(UNSUPPORTED);
                }
                if !chain.iter().any(|&i| nodes[i]["isCompactSummary"] == true) {
                    out.complete = false;
                }
                break;
            }
            key = field(v, "parentUuid");
        }
        chain.reverse();
        let mut searches = sources::readonly::steps::Steps::default();
        for v in claude_branch_rows(nodes, chain) {
            if v["isMeta"] != true || v["isCompactSummary"] == true {
                if let Some(event) = super::super::providers::claude_events::event(&v) {
                    out.turns
                        .push(Turn::text(event.role, &event.text, field(&v, "timestamp")));
                    continue;
                }
                let role = field(&v, "type");
                if matches!(role, "user" | "assistant") {
                    let result = &v["toolUseResult"];
                    let before = out.turns.len();
                    let content = &v["message"]["content"];
                    if role == "user"
                        && (content.is_string()
                            || content.as_array().is_some_and(|parts| {
                                parts.iter().any(|p| p["type"] != "tool_result")
                            }))
                    {
                        searches.finish(&mut out);
                    }
                    if role == "assistant"
                        && v["message"]["role"] == role
                        && export_tools.is_none()
                        && !activity_only
                        && visible_visual_block(&v)
                        && visible_visual_block(&v["message"])
                    {
                        for block in content.as_array().into_iter().flatten() {
                            searches.server_search(block);
                        }
                    }
                    out.blocks(
                        role,
                        content,
                        field(&v, "timestamp"),
                        v["message"]["role"] == role
                            && result["interrupted"] != true
                            && result["backgroundTaskId"].is_null(),
                    );
                    searches.attach(out.turns.get_mut(before));
                }
            }
        }
        searches.finish(&mut out);
        if relocated.is_some() {
            out.cwd = relocated;
        }
    }
    out.title = out
        .turns
        .iter()
        .find(|t| {
            t.role == "user"
                && !t.text.is_empty()
                && (agent != Agent::Claude || titles::usable_prompt(&t.text))
        })
        .map(|t| t.text.chars().take(96).collect());
    Ok((out, found))
}

// Parallel results can point to different fragments of one assistant message.
// Both readers check session identity and exclude sidechains before selection.
pub(super) fn claude_branch_rows(nodes: IndexMap<String, Value>, chain: Vec<usize>) -> Vec<Value> {
    let mut owners = HashMap::new();
    for &index in &chain {
        let row = &nodes[index];
        if row["type"] == "assistant" && row["message"]["role"] == "assistant" {
            let owner = owners
                .get(field(row, "parentUuid"))
                .copied()
                .filter(|&parent| {
                    claude_message_id(row).is_some()
                        && claude_message_id(row) == claude_message_id(&nodes[parent])
                })
                .unwrap_or(index);
            owners.insert(field(row, "uuid"), owner);
        }
    }
    let mut selected: HashSet<_> = chain.into_iter().collect();
    for (index, row) in nodes.values().enumerate() {
        if selected.contains(&index) {
            continue;
        }
        let Some(message) = claude_message_id(row) else {
            continue;
        };
        let Some(&owner) = owners.get(field(row, "parentUuid")) else {
            continue;
        };
        if claude_message_id(&nodes[owner]) == Some(message) {
            owners.insert(field(row, "uuid"), owner);
            selected.insert(index);
        }
    }
    // Reserve selected results before matching siblings, including earlier duplicates.
    let mut calls = HashMap::new();
    let mut results = HashSet::new();
    for &index in &selected {
        let row = &nodes[index];
        for block in row["message"]["content"].as_array().into_iter().flatten() {
            if row["type"] == "assistant"
                && row["isMeta"] != true
                && row["isApiErrorMessage"] != true
                && block["type"] == "tool_use"
            {
                let id = field(block, "id");
                if !id.trim().is_empty() {
                    let owner = owners.get(field(row, "uuid")).copied();
                    // Ambiguous call identities must not pull in another branch.
                    calls
                        .entry(id)
                        .and_modify(|value| *value = None)
                        .or_insert(owner);
                }
            } else if row["type"] == "user" && block["type"] == "tool_result" {
                results.insert(field(block, "tool_use_id"));
            }
        }
    }
    let mut recovered: HashMap<usize, Vec<usize>> = HashMap::new();
    let mut result_owners = HashMap::new();
    for (index, row) in nodes.values().enumerate() {
        if row["type"] != "user"
            || row["message"]["role"] != "user"
            || !visible_visual_block(row)
            || !visible_visual_block(&row["message"])
            || row["isCompactSummary"] == true
        {
            continue;
        }
        let parent = field(row, "parentUuid");
        let Some(&owner) = owners.get(parent).or_else(|| result_owners.get(parent)) else {
            continue;
        };
        for (part, block) in row["message"]["content"]
            .as_array()
            .into_iter()
            .flatten()
            .enumerate()
        {
            let id = field(block, "tool_use_id");
            if block["type"] != "tool_result"
                || !visible_visual_block(block)
                || calls.get(id) != Some(&Some(owner))
            {
                continue;
            }
            result_owners.insert(field(row, "uuid"), owner);
            if !selected.contains(&index) && results.insert(id) {
                recovered.entry(index).or_default().push(part);
            }
        }
    }
    // Move only verified result blocks, never sibling prompts or attachments.
    nodes
        .into_values()
        .enumerate()
        .filter_map(|(index, mut row)| {
            if !selected.contains(&index) {
                let parts = recovered.remove(&index)?;
                let content = &mut row["message"]["content"];
                *content = Value::Array(parts.into_iter().map(|i| content[i].take()).collect());
            }
            Some(row)
        })
        .collect()
}

fn claude_message_id(row: &Value) -> Option<&str> {
    (row["type"] == "assistant"
        && row["message"]["role"] == "assistant"
        && row["isMeta"] != true
        && row["isApiErrorMessage"] != true)
        .then(|| row["message"]["id"].as_str())
        .flatten()
        .filter(|message| !message.trim().is_empty())
}

pub(super) fn stamp<'a>(at: &'a str, now: &'a str) -> &'a str {
    if chrono::DateTime::parse_from_rfc3339(at).is_ok() {
        at
    } else {
        now
    }
}

pub(super) fn claude_row(
    id: &str,
    cwd: &str,
    parent: &mut Option<String>,
    at: &str,
    role: &str,
    blocks: Vec<Value>,
    stop: &str,
) -> Value {
    let msg = if role == "user" {
        json!({"role":"user","content":blocks})
    } else {
        json!({"id":format!("msg_{}",uuid::Uuid::new_v4().simple()),"type":"message","role":"assistant","content":blocks,"model":"<synthetic>","stop_reason":stop,"stop_sequence":null,"usage":{"input_tokens":0,"output_tokens":0,"cache_creation_input_tokens":0,"cache_read_input_tokens":0}})
    };
    let u = uuid::Uuid::new_v4().to_string();
    let previous = parent.replace(u.clone());
    json!({"parentUuid":previous,"isSidechain":false,"type":role,"message":msg,"uuid":u,"timestamp":at,"userType":"external","entrypoint":"cli","cwd":cwd,"sessionId":id,"version":"2.0.0"})
}

pub(super) fn encode(
    agent: Agent,
    id: &str,
    cwd: &str,
    provider: &str,
    turns: &[Turn],
) -> Result<Vec<u8>, &'static str> {
    use std::io::Write;
    let now = chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
    let mut bytes = Vec::new();
    let mut emit = |v: Value| -> Result<()> {
        serde_json::to_writer(&mut bytes, &v).map_err(|_| FAILED)?;
        bytes.write_all(b"\n").map_err(|_| FAILED)?;
        Ok(())
    };
    if agent == Agent::Codex {
        emit(
            json!({"timestamp":now,"type":"session_meta","payload":{"id":id,"session_id":id,"timestamp":now,"source":"cli","originator":"codex_cli_rs","cli_version":"0.0.0","model_provider":provider,"cwd":cwd}}),
        )?;
    }
    let mut parent = None;
    for item in shell::ordered(turns) {
        let t = match item {
            shell::Item::Message(turn) => turn,
            shell::Item::Shell(pair) => {
                for record in pair.records(agent, id, cwd, &mut parent, &now)? {
                    emit(record)?;
                }
                continue;
            }
        };
        let at = stamp(&t.at, &now);
        let user = t.role == "user";
        match agent {
            Agent::Claude => {
                let mut blocks = vec![];
                if !t.text.is_empty() {
                    blocks.push(json!({"type":"text","text":t.text}));
                }
                for url in &t.images {
                    let (mime, data) = url
                        .strip_prefix("data:")
                        .and_then(|s| s.split_once(";base64,"))
                        .ok_or(UNSUPPORTED)?;
                    blocks.push(json!({"type":"image","source":{"type":"base64","media_type":mime,"data":data}}));
                }
                emit(claude_row(
                    id,
                    cwd,
                    &mut parent,
                    at,
                    &t.role,
                    blocks,
                    "end_turn",
                ))?;
            }
            Agent::Codex => {
                let mut blocks = Vec::new();
                if !t.text.is_empty() {
                    blocks.push(
                        json!({"type":if user{"input_text"}else{"output_text"},"text":t.text}),
                    );
                }
                for url in &t.images {
                    blocks.push(json!({"type":"input_image","image_url":url}));
                }
                emit(
                    json!({"timestamp":at,"type":"response_item","payload":{"type":"message","role":t.role,"content":blocks}}),
                )?;
                let p = if user {
                    json!({"type":"user_message","message":t.text,"images":t.images,"local_images":[],"text_elements":[]})
                } else {
                    json!({"type":"agent_message","message":t.text})
                };
                emit(json!({"timestamp":at,"type":"event_msg","payload":p}))?;
            }
            _ => return Err(UNSUPPORTED),
        }
    }
    Ok(bytes)
}

#[cfg(test)]
#[path = "claude_event_tests.rs"]
mod claude_event_tests;

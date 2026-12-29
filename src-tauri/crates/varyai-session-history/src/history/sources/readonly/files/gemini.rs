//! Gemini CLI 0.71 stores metadata, message replacements, patches and rewinds in one journal.
use super::*;
use indexmap::IndexMap;

pub(super) fn journal_id(buf: &[u8], whole: bool) -> Result<String> {
    let header = first(buf, whole)?;
    let metadata = header.get("$set").unwrap_or(&header);
    field(metadata, "sessionId")
        .filter(|id| valid_id(id))
        .map(str::to_owned)
        .ok_or(UNSUPPORTED)
}

pub(super) fn messages<'a>(
    rows: impl Iterator<Item = &'a Value>,
    parsed: &mut native::Parsed,
    include_activity: bool,
) -> Option<String> {
    let mut model = None;
    let mut prompts = 0;
    let mut activity = steps::Steps::default();
    for msg in rows.take(MAX_RECORDS) {
        let role = match field(msg, "type") {
            Some("user") => Some("user"),
            Some("gemini") => {
                if let Some(name) = field(msg, "model").and_then(usage::recorded_model) {
                    model = Some(name);
                }
                Some("assistant")
            }
            _ => None,
        };
        if field(msg, "type").is_none() {
            parsed.countable_history = false;
        }
        if let Some(role) = role {
            let text_for = |key: &str| {
                visible_parts(&msg[key])
                    .filter(|text| {
                        role != "user" || !crate::history::redactions::is_gemini_context(text)
                    })
                    .collect::<Vec<_>>()
                    .join("\n")
            };
            let display = text_for("displayContent");
            let text = if display.is_empty() {
                text_for("content")
            } else {
                display
            };
            if role == "user"
                && (!text.trim().is_empty()
                    || has_attachment(&msg["content"])
                    || has_attachment(&msg["displayContent"]))
            {
                prompts += 1;
            } else if role == "user"
                && visible_parts(&msg["content"])
                    .chain(visible_parts(&msg["displayContent"]))
                    .next()
                    .is_none()
            {
                parsed.countable_history = false;
            }
            let mut images = content_images(&msg["displayContent"]);
            if images.is_empty() {
                images = content_images(&msg["content"]);
            }
            let at = field(msg, "timestamp");
            let before = parsed.turns.len();
            push_media(parsed, role, &text, images, at);
            if include_activity && role == "assistant" && native::visible_visual_block(msg) {
                record_activity(msg, &mut activity);
                if let Some(turn) = parsed.turns.get_mut(before) {
                    activity.attach(Some(turn));
                } else {
                    activity.finish(parsed);
                }
            }
        }
    }
    parsed.native_prompt_count = Some(prompts);
    model
}

fn record_activity(message: &Value, activity: &mut steps::Steps) {
    if message["thoughts"].as_array().is_some_and(|thoughts| {
        thoughts.iter().any(|thought| {
            native::visible_visual_block(thought)
                && ["subject", "description"]
                    .iter()
                    .any(|key| field(thought, key).is_some_and(|value| !value.trim().is_empty()))
        })
    }) {
        activity.thinking();
    }
    for call in message["toolCalls"].as_array().into_iter().flatten() {
        if !native::visible_visual_block(call) {
            continue;
        }
        let Some(name) = field(call, "name") else {
            continue;
        };
        let status = match field(call, "status") {
            Some("success") => "completed",
            Some("error") => "error",
            _ => "",
        };
        if name == "run_shell_command" {
            let command = call["args"]["command"]
                .as_str()
                .and_then(crate::history::command_preview::command);
            let output = call["result"]
                .as_array()
                .and_then(|parts| {
                    parts.iter().find_map(|part| {
                        let response = &part["functionResponse"];
                        if response["name"] != name || response["id"] != call["id"] {
                            return None;
                        }
                        let body = &response["response"];
                        body["output"].as_str().or_else(|| body["error"].as_str())
                    })
                })
                .and_then(crate::history::command_preview::output);
            activity.tool_status_with_preview(name, status, &call["args"], command, output);
        } else {
            activity.tool_status(name, status, &call["args"]);
        }
    }
}

pub(in super::super) fn read_journal(
    buf: &[u8],
    id: &str,
    parsed: &mut native::Parsed,
) -> Result<IndexMap<String, Value>> {
    if journal_id(buf, true)? != id {
        return Err(STALE);
    }
    let mut rows = IndexMap::<String, Value>::new();
    let mut title = None;
    let mut work = 0usize;
    for line in buf
        .split_inclusive(|b| *b == b'\n')
        .filter(|l| !l.iter().all(u8::is_ascii_whitespace))
    {
        work += 1;
        if work > MAX_RECORDS {
            return Err("sessionHistory.limit");
        }
        let mut v: Value = match serde_json::from_slice(line) {
            Ok(v) => v,
            Err(e) if e.is_eof() && !line.ends_with(b"\n") => {
                parsed.countable_history = false;
                break;
            }
            Err(_) => return Err(UNSUPPORTED),
        };
        if let Some(rewind) = field(&v, "$rewindTo") {
            // Gemini removes the named message and everything after it.
            rows.truncate(rows.get_index_of(rewind).unwrap_or(0));
        } else if let Some(patch) = v.get_mut("$patch") {
            if !patch.is_object() {
                return Err(UNSUPPORTED);
            }
            if let Some(ids) = patch["removeIds"].as_array() {
                let remove: HashSet<_> = ids.iter().filter_map(Value::as_str).collect();
                work += rows.len();
                rows.retain(|id, _| !remove.contains(id.as_str()));
            }
            if let Some(ids) = patch["orderIds"].as_array() {
                let order: HashMap<_, _> = ids
                    .iter()
                    .filter_map(Value::as_str)
                    .enumerate()
                    .map(|(i, id)| (id, i))
                    .collect();
                work += rows.len();
                rows.sort_by_cached_key(|id, _| order.get(id.as_str()).copied());
            }
            let mut updates = patch["updates"].take();
            for edit in std::iter::once(patch).chain(updates.as_array_mut().into_iter().flatten()) {
                if let Some(target) = field(edit, "id").and_then(|id| rows.get_mut(id)) {
                    for field in [
                        "content",
                        "displayContent",
                        "model",
                        "tokens",
                        "thoughts",
                        "toolCalls",
                    ] {
                        if let Some(value) = edit.get_mut(field) {
                            target[field] = value.take();
                        }
                    }
                }
            }
        } else if let Some(key) = field(&v, "id") {
            rows.insert(key.to_owned(), v);
        } else {
            let reset = v.get("$set").is_some();
            let mut meta = if reset { v["$set"].take() } else { v };
            if meta.get("type").is_some() {
                parsed.countable_history = false;
            }
            if field(&meta, "sessionId").is_some_and(|other| other != id) {
                return Err(STALE);
            }
            if let Some(text) = meta.get("summary") {
                title = label(text.as_str());
            }
            if let Some(items) = meta.get_mut("messages").and_then(Value::as_array_mut) {
                if reset {
                    rows.clear();
                }
                work += items.len();
                if work > MAX_RECORDS {
                    return Err("sessionHistory.limit");
                }
                for item in items {
                    if let Some(key) = field(item, "id") {
                        rows.insert(key.to_owned(), item.take());
                    } else {
                        parsed.countable_history = false;
                    }
                }
            }
        }
    }
    parsed.title = title;
    Ok(rows)
}

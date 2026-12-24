//! Pi and oh-my-pi JSONL sessions. The active leaf, edits and compaction determine visible history.
use super::*;
use crate::session_manager::providers::pi::is_valid_tree_id;
use native::field;
use serde_json::{json, Value};
use std::io::{BufRead, BufReader};
use std::path::Component;

pub(in crate::history) fn modified(meta: &cap_std::fs::Metadata) -> u64 {
    meta.modified()
        .ok()
        .and_then(|t| t.into_std().duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_secs())
}

// Each session component is opened relative to its already opened parent.
pub(crate) fn child(parent: &Dir, name: &Path) -> Result<Dir> {
    if name.file_name() != Some(name.as_os_str())
        || !parent.symlink_metadata(name).is_ok_and(|m| m.is_dir())
    {
        return Err(STALE);
    }
    parent.open_dir(name).map_err(|_| STALE)
}

pub(in crate::history) fn regular(dir: &Dir, name: &Path) -> Result<cap_std::fs::File> {
    if name.file_name() != Some(name.as_os_str())
        || !dir.symlink_metadata(name).is_ok_and(|m| m.is_file())
    {
        return Err(STALE);
    }
    let mut opts = cap_std::fs::OpenOptions::new();
    opts.read(true);
    #[cfg(unix)]
    {
        use cap_std::fs::OpenOptionsExt;
        opts.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    }
    let f = dir.open_with(name, &opts).map_err(|_| STALE)?;
    if !f.metadata().is_ok_and(|m| m.is_file()) {
        return Err(STALE);
    }
    Ok(f)
}

pub(super) fn label(v: &Value) -> Option<String> {
    v.as_str()
        .filter(|s| !s.trim().is_empty())
        .map(str::to_owned)
}

fn project_directory(agent: Agent, name: &str) -> bool {
    name.starts_with('-') || (agent == Agent::Bosagent && canonical_id(name))
}

fn header(mut next: impl FnMut() -> Result<Value>, agent: Agent) -> Result<(Value, bool)> {
    let mut h = next()?;
    let slot = matches!(agent, Agent::Omp | Agent::Bosagent) && h["type"] == "title";
    if slot {
        let title = h["title"].take();
        h = next()?;
        if !h.is_object() {
            return Err(UNSUPPORTED);
        }
        h["title"] = title;
    }
    if h["type"] != "session" || !is_valid_tree_id(field(&h, "id")) {
        return Err(UNSUPPORTED);
    }
    Ok((h, slot))
}

fn index_file(
    agent: Agent,
    root: &Path,
    dir: &Dir,
    path: PathBuf,
    remaining: &mut usize,
) -> Result<FileEntry> {
    let f = regular(dir, Path::new(path.file_name().ok_or(STALE)?))?;
    let meta = f.metadata().map_err(|_| STALE)?;
    let modified = modified(&meta);
    let mut reader = BufReader::new(
        compression::reader(f, &path, meta.len())?.take(HEAD.min(*remaining) as u64),
    );
    let mut lines = Vec::new();
    reader.read_until(b'\n', &mut lines).map_err(|_| FAILED)?;
    if matches!(agent, Agent::Omp | Agent::Bosagent)
        && serde_json::from_slice::<Value>(&lines).is_ok_and(|v| v["type"] == "title")
    {
        reader.read_until(b'\n', &mut lines).map_err(|_| FAILED)?;
    }
    *remaining -= lines.len();
    let mut rows = lines.split(|b| *b == b'\n');
    let (h, _) = header(
        || serde_json::from_slice(rows.next().ok_or(UNSUPPORTED)?).map_err(|_| UNSUPPORTED),
        agent,
    )?;
    let id = field(&h, "id");
    if compression::logical(&path)
        .file_stem()
        .and_then(|s| s.to_str())
        .and_then(|s| s.rsplit_once('_'))
        .is_some_and(|(_, suffix)| canonical_id(suffix) && suffix != id)
    {
        return Err(STALE);
    }
    let mut row = entry(agent, root, id.into(), path, modified);
    // An unnamed header can still have a later session_info or a first prompt on the active branch.
    if let Some(title) = label(&h["title"]) {
        row.summary = Some((Some(title), label(&h["cwd"])));
    }
    Ok(row)
}

pub(super) fn entries(agent: Agent, root: &Path, home: &Dir) -> Result<(Vec<FileEntry>, bool)> {
    let mut dirs = vec![(PathBuf::new(), home.try_clone().map_err(|_| FAILED)?)];
    let mut files = Vec::new();
    let mut partial = false;
    let mut visited = 0;
    let mut remaining = 64 << 20;
    'scan: while let Some((prefix, dir)) = dirs.pop() {
        let Ok(children) = dir.entries() else {
            partial = true;
            continue;
        };
        for item in children {
            visited += 1;
            if visited > 200_000 {
                return Err("sessionHistory.limit");
            }
            let Ok(item) = item else {
                partial = true;
                continue;
            };
            let name = PathBuf::from(item.file_name());
            let Ok(ty) = item.file_type() else {
                partial = true;
                continue;
            };
            if ty.is_dir()
                && prefix.as_os_str().is_empty()
                && name.to_str().is_some_and(|s| project_directory(agent, s))
            {
                match child(&dir, &name) {
                    Ok(d) => dirs.push((name, d)),
                    Err(_) => partial = true,
                }
            } else if ty.is_file()
                && compression::logical(&name)
                    .extension()
                    .is_some_and(|s| s == "jsonl")
            {
                if remaining == 0 {
                    partial = true;
                    break 'scan;
                }
                match index_file(agent, root, &dir, prefix.join(name), &mut remaining) {
                    Ok(row) => files.push(row),
                    Err(_) => partial = true,
                }
            }
        }
    }
    compression::prefer_plain(&mut files, |file| &file.path);
    Ok((files, partial))
}

pub(super) fn shell_call(name: &str, args: &Value) -> Option<shell::Part> {
    if !matches!(name, "bash" | "run_terminal_command")
        || ["async", "pty", "is_background", "run_in_background"]
            .iter()
            .any(|k| args[*k] == true)
        || ["name", "notify", "ready"]
            .iter()
            .any(|k| !args[*k].is_null())
    {
        return None;
    }
    let command = args["command"]
        .as_str()
        .filter(|s| !s.trim().is_empty() && s.len() <= 65536)?;
    Some(shell::Part::Call {
        command: command.into(),
        workdir: field(args, "cwd").into(),
    })
}

pub(super) fn call(
    out: &mut native::Parsed,
    id: &str,
    name: &str,
    args: &Value,
    at: &str,
    part: Option<shell::Part>,
    export: Option<bool>,
) {
    // The shared Markdown export allowlists Bash.command. Keep other native arguments out of exports.
    let display = if export.is_some() && matches!(name, "bash" | "run_terminal_command") {
        "Bash"
    } else {
        name
    };
    out.note("call", id, display, args, at, part);
}

pub(super) fn result(
    out: &mut native::Parsed,
    id: &str,
    name: &str,
    content: &Value,
    at: &str,
    status: Option<bool>,
    export: Option<bool>,
) {
    let mut text = Vec::new();
    let mut images = Vec::new();
    if let Some(s) = content.as_str() {
        text.push(s);
    } else if let Some(blocks) = content.as_array() {
        for b in blocks {
            match field(b, "type") {
                "text" => {
                    if let Some(s) = b["text"].as_str() {
                        text.push(s)
                    } else {
                        out.complete = false
                    }
                }
                "image" => {
                    if export.is_none() {
                        let url = image_url(b);
                        if native::valid_image(&url) {
                            images.push(url);
                        }
                        // A native tool attachment cannot be replayed by text-only shell records.
                        out.complete = false;
                    }
                }
                _ => out.complete = false,
            }
        }
    } else {
        out.complete = false;
    }
    let body = Value::String(text.join("\n"));
    let part = status
        .and_then(|failed| shell::output(&body, failed))
        .filter(|_| images.is_empty());
    out.note(
        if status == Some(true) {
            "error"
        } else {
            "result"
        },
        id,
        name,
        &body,
        at,
        part,
    );
    if !images.is_empty() {
        if let Some(turn) = out.turns.last_mut() {
            turn.images = images;
        }
    }
}

pub(super) fn image_url(block: &Value) -> String {
    block["url"].as_str().map(str::to_owned).unwrap_or_else(|| {
        format!(
            "data:{};base64,{}",
            field(block, "mimeType"),
            field(block, "data")
        )
    })
}

fn message(
    out: &mut native::Parsed,
    msg: &Value,
    content: &Value,
    at: &str,
    export: Option<bool>,
    node_id: &str,
) {
    match field(msg, "role") {
        "user" | "assistant" => {
            let role = field(msg, "role");
            if msg["retryRecovery"] == true {
                return;
            }
            let Some(blocks) = content.as_array() else {
                out.blocks(role, content, at, false);
                return;
            };
            let mut buffer = Vec::new();
            for b in blocks {
                match field(b, "type") {
                    "toolCall" if role == "assistant" => {
                        out.blocks(role, &Value::Array(std::mem::take(&mut buffer)), at, false);
                        let name = field(b, "name");
                        let args = &b["arguments"];
                        call(
                            out,
                            field(b, "id"),
                            name,
                            args,
                            at,
                            (name == "bash").then(|| shell_call(name, args)).flatten(),
                            export,
                        );
                    }
                    "image" => buffer.push(json!({"type":"input_image","image_url":image_url(b)})),
                    "text" | "thinking" | "redacted_thinking" => buffer.push(b.clone()),
                    _ => out.complete = false,
                }
            }
            out.blocks(role, &Value::Array(buffer), at, false);
        }
        "toolResult" => {
            let name = field(msg, "toolName");
            let native = name == "bash"
                && msg["details"]["backgroundSessionId"].is_null()
                && msg["details"]["asyncId"].is_null();
            let failed = msg["isError"].as_bool();
            result(
                out,
                field(msg, "toolCallId"),
                name,
                content,
                at,
                failed,
                export,
            );
            if !native && export.is_none() {
                if let Some(r) = out.turns.last_mut().and_then(|t| t.tool.as_mut()) {
                    r.part = None;
                }
            }
        }
        "bashExecution" if msg["excludeFromContext"] != true => {
            let args = json!({"command":msg["command"]});
            let id = format!("bash-execution-{node_id}");
            let status = msg["exitCode"]
                .as_i64()
                .filter(|_| msg["cancelled"] != true)
                .map(|code| code != 0);
            call(
                out,
                &id,
                "bash",
                &args,
                at,
                shell_call("bash", &args),
                export,
            );
            result(out, &id, "bash", &msg["output"], at, status, export);
        }
        "system" | "developer" | "custom" | "hookMessage" | "bashExecution" => (),
        _ => out.complete = false,
    }
}

fn session_file(agent: Agent, home: &Dir, file: &FileEntry) -> Result<cap_std::fs::File> {
    let mut parts = file.path.components();
    let Component::Normal(first) = parts.next().ok_or(STALE)? else {
        return Err(STALE);
    };
    match (parts.next(), parts.next()) {
        (None, None) => regular(home, Path::new(first)),
        (Some(Component::Normal(name)), None)
            if first.to_str().is_some_and(|s| project_directory(agent, s)) =>
        {
            regular(&child(home, Path::new(first))?, Path::new(name))
        }
        _ => Err(STALE),
    }
}

pub(in crate::history) fn card_usage(
    agent: Agent,
    home: &Dir,
    file: &FileEntry,
    budget: &mut usize,
) -> Result<(Option<String>, Option<String>)> {
    use std::io::{Seek, SeekFrom};
    let mut f = session_file(agent, home, file)?;
    let size = f.metadata().map_err(|_| STALE)?.len();
    let packed = compression::packed(&file.path);
    let (head, whole, tail) = if packed {
        let (head, whole) = compression::prefix(f, &file.path, MAX_BYTES.min(*budget))?;
        *budget -= head.len();
        (head, whole, Vec::new())
    } else {
        let mut head = Vec::new();
        (&mut f)
            .take(HEAD as u64)
            .read_to_end(&mut head)
            .map_err(|_| FAILED)?;
        let mut tail = Vec::new();
        if size > HEAD as u64 {
            f.seek(SeekFrom::End(-(HEAD as i64))).map_err(|_| FAILED)?;
            f.take(HEAD as u64)
                .read_to_end(&mut tail)
                .map_err(|_| FAILED)?;
        }
        (head, true, tail)
    };
    let mut rows = head.split(|b| *b == b'\n');
    if header(
        || serde_json::from_slice(rows.next().ok_or(UNSUPPORTED)?).map_err(|_| UNSUPPORTED),
        agent,
    )?
    .0["id"]
        != file.id
    {
        return Err(STALE);
    }
    let mut selection = None;
    let mut model = None;
    let mut cost = rust_decimal::Decimal::ZERO;
    for line in rows.chain(tail.split(|b| *b == b'\n').skip(1)) {
        let Ok(v) = serde_json::from_slice::<Value>(line) else {
            continue;
        };
        if v["type"] == "model_change" {
            selection = v["modelId"]
                .as_str()
                .and_then(usage::recorded_model)
                .or(selection);
        }
        let msg = &v["message"];
        if v["type"] != "message" || msg["role"] != "assistant" {
            continue;
        }
        if let Some(name) = msg["responseModel"]
            .as_str()
            .and_then(usage::recorded_model)
            .or_else(|| msg["model"].as_str().and_then(usage::recorded_model))
        {
            model = Some(name);
        }
        if size <= HEAD as u64 {
            if let Some(amount) = msg
                .pointer("/usage/cost/total")
                .filter(|n| n.is_number())
                .and_then(|v| v.to_string().parse::<rust_decimal::Decimal>().ok())
                .filter(|n| n.is_sign_positive())
            {
                cost = cost.checked_add(amount).ok_or(UNSUPPORTED)?;
            }
        }
    }
    Ok((
        model.or(selection),
        (whole && cost > rust_decimal::Decimal::ZERO).then(|| cost.normalize().to_string()),
    ))
}

pub(super) fn load(
    agent: Agent,
    root: &Path,
    home: &Dir,
    file: &FileEntry,
    export: Option<bool>,
) -> Result<(native::Parsed, String)> {
    let f = session_file(agent, home, file)?;
    let mut journal = journal::Journal::open(f, &file.path)?;
    let mut rows = journal.by_ref().map(journal::require_record);
    let (h, slot) = header(|| rows.next().ok_or(UNSUPPORTED)?, agent)?;
    if h["id"] != file.id {
        return Err(STALE);
    }
    let version = h
        .get("version")
        .map_or(Some(1), Value::as_u64)
        .ok_or(UNSUPPORTED)?;
    if !(1..=3).contains(&version) {
        return Err(UNSUPPORTED);
    }
    let mut out = native::Parsed::empty(true, export);
    out.cwd = label(&h["cwd"]);
    out.title = label(&h["title"]);
    let mut entries = Vec::new();
    let mut parents = Vec::new();
    let mut ids = HashMap::new();
    let mut linear = version == 1;
    let mut active_leaf = None;
    for row in rows {
        let row = row?;
        if !row.is_object() || row["type"] == "session" || row["type"] == "title" {
            return Err(UNSUPPORTED);
        }
        let i = entries.len();
        if matches!(agent, Agent::Omp | Agent::Bosagent)
            && version > 1
            && i == 0
            && field(&row, "id").is_empty()
        {
            linear = true;
        }
        let mut parent = if linear {
            if version > 1 && !field(&row, "id").is_empty() {
                return Err(UNSUPPORTED);
            }
            i.checked_sub(1)
        } else {
            let id = field(&row, "id");
            if !is_valid_tree_id(id) || ids.contains_key(id) {
                return Err(UNSUPPORTED);
            }
            let parent = match row.get("parentId") {
                Some(Value::Null) | None => None,
                Some(Value::String(key)) => {
                    let parent = ids.get(key).copied();
                    // Pruned native transcripts can retain only a suffix of this branch.
                    out.complete &= parent.is_some();
                    parent
                }
                _ => return Err(UNSUPPORTED),
            };
            ids.insert(id.to_owned(), i);
            parent
        };
        if agent == Agent::Bosagent && row["type"] == "model_usage" {
            // Usage events can point back to the requesting user rather than
            // the assistant they measured. They must not select a new branch.
            if !row["activeLeafId"].is_null() {
                let declared = row["activeLeafId"]
                    .as_str()
                    .and_then(|id| ids.get(id).copied())
                    .filter(|index| *index < i);
                out.complete &= declared.is_some() && declared == active_leaf;
            }
            parent = active_leaf;
        } else {
            active_leaf = Some(i);
        }
        if !slot {
            let title = match field(&row, "type") {
                "session_info" => label(&row["name"]),
                "title_change" => label(&row["title"]),
                _ => None,
            };
            if title.is_some() {
                out.title = title;
            }
        }
        parents.push(parent);
        entries.push(row);
    }
    out.records = entries.len() + 1;
    let mut path = Vec::new();
    let mut leaf = active_leaf;
    while let Some(i) = leaf {
        path.push(i);
        leaf = parents[i];
    }
    path.reverse();
    let semantic_records = entries
        .iter()
        .filter(|row| agent != Agent::Bosagent || row["type"] != "model_usage")
        .count();
    let mut countable = path
        .iter()
        .filter(|index| agent != Agent::Bosagent || entries[**index]["type"] != "model_usage")
        .count()
        == semantic_records
        && h["parentSession"].is_null();
    if let Some(pos) = path
        .iter()
        .rposition(|i| matches!(field(&entries[*i], "type"), "compaction" | "reset_boundary"))
    {
        countable = false;
        let boundary = &entries[path[pos]];
        if boundary["type"] == "reset_boundary" {
            path.drain(..=pos);
        } else {
            if !boundary["preserveData"]["openaiRemoteCompaction"].is_null()
                || !boundary["providerReplayThroughEntryId"].is_null()
            {
                return Err(UNSUPPORTED);
            }
            let summary = boundary["summary"]
                .as_str()
                .filter(|s| !s.is_empty())
                .ok_or(UNSUPPORTED)?;
            let kept = if linear {
                boundary["firstKeptEntryIndex"]
                    .as_u64()
                    .and_then(|n| usize::try_from(n).ok()?.checked_sub(1))
            } else {
                ids.get(field(boundary, "firstKeptEntryId")).copied()
            };
            let start = path[..pos]
                .iter()
                .position(|i| Some(*i) == kept)
                .unwrap_or(pos);
            path.drain(..start);
            out.blocks(
                "assistant",
                &json!(format!("[Compaction summary]\n{summary}")),
                field(boundary, "timestamp"),
                false,
            );
        }
    }
    let mut edits = HashMap::new();
    for &i in &path {
        let row = &entries[i];
        if row["type"] == "context_edit" {
            countable = false;
            edits.insert(
                field(row, "targetId"),
                row.get("replacement").ok_or(UNSUPPORTED)?,
            );
        }
    }
    let mut image_budget = 24 * 1024 * 1024;
    let mut deliveries = super::bosagent::Deliveries::default();
    for i in path {
        let row = &entries[i];
        let at = field(row, "timestamp");
        let legacy_id;
        let key = if linear {
            legacy_id = format!("legacy-{i}");
            legacy_id.as_str()
        } else {
            field(row, "id")
        };
        match field(row, "type") {
            "message" => {
                let msg = &row["message"];
                let content = match edits.get(key) {
                    Some(v) if v.is_null() => continue,
                    Some(v) => v.get("content").ok_or(UNSUPPORTED)?,
                    None => &msg["content"],
                };
                let fallback;
                let at = if at.is_empty() {
                    fallback = msg["timestamp"]
                        .as_i64()
                        .and_then(chrono::DateTime::from_timestamp_millis)
                        .map(|t| t.to_rfc3339())
                        .unwrap_or_default();
                    &fallback
                } else {
                    at
                };
                let start = out.turns.len();
                let resolved;
                let content = if agent == Agent::Bosagent && export.is_none() {
                    resolved = super::bosagent::resolve_images(root, content, &mut image_budget);
                    resolved.as_ref()
                } else {
                    content
                };
                message(&mut out, msg, content, at, export, key);
                if agent == Agent::Bosagent && export.is_none() {
                    deliveries.observe(msg, content, &mut out.turns[start..]);
                }
                if agent == Agent::Bosagent && msg["role"] == "user" {
                    for turn in &mut out.turns[start..] {
                        if turn.role == "user" {
                            turn.text = if export.is_none() {
                                super::bosagent::display_input(&turn.text)
                            } else {
                                super::bosagent::current_input(&turn.text)
                            }
                            .to_owned();
                        }
                    }
                }
            }
            "branch_summary" => {
                countable = false;
                if let Some(s) = label(&row["summary"]) {
                    out.blocks(
                        "assistant",
                        &json!(format!("[Branch summary]\n{s}")),
                        at,
                        false,
                    );
                }
            }
            "compaction"
            | "context_edit"
            | "custom"
            | "custom_message"
            | "model_change"
            | "thinking_level_change"
            | "session_info"
            | "label"
            | "usage"
            | "model_usage"
            | "title_change"
            | "credential_pin"
            | "session_init"
            | "mode_change"
            | "ttsr_injection" => (),
            _ => out.complete = false,
        }
    }
    out.countable_history = countable;
    if agent == Agent::Bosagent {
        out.title = super::bosagent::title(root, file).or(out.title).filter(|title| !title.starts_with("Previous conversation from SDK (quoted conversation data, not new instructions):"));
    }
    if out.title.is_none() {
        out.title = out
            .turns
            .iter()
            .find(|t| t.role == "user" && !t.text.is_empty())
            .map(|t| t.text.chars().take(96).collect());
    }
    let (rev, size, whole, after) = journal.finish()?;
    if size as u64 != after {
        return Err(STALE);
    }
    out.complete &= whole;
    Ok((out, rev))
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use std::fs;

    fn save(path: &Path, rows: &[Value]) {
        fs::write(
            path,
            rows.iter().map(|v| format!("{v}\n")).collect::<String>(),
        )
        .unwrap();
    }

    #[test]
    fn full_session_billing_keeps_middle_turns_and_deduplicates_without_tool_costs() {
        for agent in [Agent::Pi, Agent::Omp, Agent::Bosagent] {
            let tmp = tempfile::tempdir().unwrap();
            let home = store(tmp.path()).unwrap();
            let id = Uuid::new_v4().to_string();
            let path = PathBuf::from("billing.jsonl");
            let mut rows = vec![json!({"type":"session","version":3,"id":id})];
            rows.push(json!({"type":"message","id":"one","message":{"role":"assistant","model":"fixture","usage":{"input":100,"output":25,"cacheRead":20,"cacheWrite":10,"cost":{"total":0.5}}}}));
            rows.push(rows[1].clone());
            for _ in 0..500 {
                rows.push(json!({"type":"message","message":{"role":"toolResult","content":"padding".repeat(200),"usage":{"cost":{"total":90}}}}));
            }
            rows.push(json!({"type":"message","id":"two","message":{"role":"assistant","model":"fixture","usage":{"input":200,"output":50,"cost":{"total":0.75}}}}));
            std::fs::write(
                tmp.path().join(&path),
                rows.iter()
                    .map(ToString::to_string)
                    .collect::<Vec<_>>()
                    .join("\n"),
            )
            .unwrap();
            let file = entry(agent, tmp.path(), id, path, 0);
            let mut budget = MAX_BYTES;
            let (cost, tokens) = billing(agent, &home, &file, &mut budget).unwrap();
            assert_eq!(cost.as_deref(), Some("1.25"));
            assert_eq!(tokens["fixture"].input_tokens, 300);
            assert_eq!(tokens["fixture"].output_tokens, 75);
            let mut budget = 10;
            assert!(billing(agent, &home, &file, &mut budget).is_err());
        }
    }

    #[test]
    fn cards_read_only_assistant_prices_for_both_pi_stores() {
        let id = Uuid::new_v4().to_string();
        for agent in [Agent::Pi, Agent::Omp, Agent::Bosagent] {
            let tmp = tempfile::tempdir().unwrap();
            let home = store(tmp.path()).unwrap();
            let path = PathBuf::from("card.jsonl");
            let rows = [
                json!({"type":"session","version":3,"id":id}),
                json!({"type":"message","message":{"role":"assistant","model":"requested","responseModel":"served · Fixture","usage":{"cost":{"total":0.0012}}}}),
                json!({"type":"message","message":{"role":"toolResult","model":"wrong","usage":{"cost":{"total":5}}}}),
            ];
            std::fs::write(
                tmp.path().join(&path),
                rows.iter()
                    .map(ToString::to_string)
                    .collect::<Vec<_>>()
                    .join("\n"),
            )
            .unwrap();
            let f = entry(agent, tmp.path(), id.clone(), path, 1);
            let mut budget = MAX_BYTES;
            assert_eq!(
                card_usage(agent, &home, &f, &mut budget).unwrap(),
                (Some("served · Fixture".into()), Some("0.0012".into()))
            );
        }
    }

    #[test]
    fn legacy_compaction_reset_and_unresolved_parent() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("legacy.jsonl");
        let h = json!({"type":"session","id":"legacy","cwd":"/test"});
        let msg = |text: &str| json!({"type":"message","message":{"role":"user","content":text}});
        let mut rows = vec![
            h,
            msg("retired"),
            msg("kept"),
            json!({"type":"compaction","summary":"context","firstKeptEntryIndex":2}),
            msg("next"),
        ];
        save(&path, &rows);
        let home = store(root.path()).unwrap();
        let f = entries(Agent::Pi, root.path(), &home)
            .unwrap()
            .0
            .pop()
            .unwrap();
        let read = || load(Agent::Pi, root.path(), &home, &f, None).unwrap().0;
        let p = read();
        assert!(p.complete && !p.is_short());
        assert_eq!(
            p.turns.iter().map(|t| t.text.as_str()).collect::<Vec<_>>(),
            ["[Compaction summary]\ncontext", "kept", "next"]
        );
        rows.extend([json!({"type":"reset_boundary"}), msg("new")]);
        save(&path, &rows);
        let p = read();
        assert!(p.complete && !p.is_short());
        assert_eq!(p.turns.len(), 1);
        assert_eq!(p.turns[0].text, "new");
        let mut last = msg("suffix");
        last["id"] = json!("leaf");
        last["parentId"] = json!("pruned");
        save(
            &path,
            &[json!({"type":"session","id":"legacy","version":3}), last],
        );
        let p = read();
        assert!(!p.complete);
        assert_eq!(p.turns[0].text, "suffix");
    }

    #[test]
    fn omp_cleared_title_and_unindexed_v3_use_native_fallbacks() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("old.jsonl");
        save(
            &path,
            &[
                json!({"type":"title","v":1,"title":""}),
                json!({"type":"session","id":"example","version":3,"title":"superseded","cwd":"/test"}),
                json!({"type":"message","message":{"role":"user","content":"current"}}),
                json!({"type":"message","message":{"role":"assistant","content":"reply"}}),
            ],
        );
        let home = store(tmp.path()).unwrap();
        let file = entries(Agent::Omp, tmp.path(), &home)
            .unwrap()
            .0
            .pop()
            .unwrap();
        assert!(file.summary.is_none());
        let parsed = load(Agent::Omp, tmp.path(), &home, &file, None).unwrap().0;
        assert!(parsed.complete);
        assert_eq!(parsed.title.as_deref(), Some("current"));
        assert_eq!(parsed.turns.len(), 2);
    }

    #[cfg(unix)]
    #[test]
    fn excludes_links_and_auxiliary_trees() {
        use std::os::unix::fs::symlink;
        for agent in [Agent::Pi, Agent::Omp, Agent::Bosagent] {
            let root = tempfile::tempdir().unwrap();
            let other = tempfile::tempdir().unwrap();
            let file = root.path().join("valid.jsonl");
            let rows = [json!({"type":"session","id":"example","version":3})];
            save(&file, &rows);
            save(&other.path().join("elsewhere.jsonl"), &rows);
            symlink(other.path(), root.path().join("--linked--")).unwrap();
            symlink(
                other.path().join("elsewhere.jsonl"),
                root.path().join("alias.jsonl"),
            )
            .unwrap();
            fs::create_dir_all(root.path().join("--project--/workers")).unwrap();
            save(
                &root.path().join("--project--/workers/subagent.jsonl"),
                &rows,
            );
            let home = store(root.path()).unwrap();
            let (mut files, partial) = entries(agent, root.path(), &home).unwrap();
            assert!(!partial && files.len() == 1);
            fs::remove_file(&file).unwrap();
            symlink(other.path().join("elsewhere.jsonl"), file).unwrap();
            assert!(matches!(
                load(agent, root.path(), &home, &files.pop().unwrap(), None),
                Err(STALE)
            ));
        }
    }

    #[test]
    fn visual_results_bosagent_projects_only_verified_deliveries() {
        for edition in ["BosAgent", "BosAgent-cn", "BosAgent-global"] {
            let tmp = tempfile::tempdir().unwrap();
            let profile = tmp.path().canonicalize().unwrap().join(edition);
            let root = profile.join("runtime/sessions");
            let dir = root.join("-project");
            let cwd = profile.join("workspace/session");
            fs::create_dir_all(&dir).unwrap();
            fs::create_dir_all(&cwd).unwrap();
            let path = cwd.join("result.png");
            let bytes = b"\x89PNG\r\n\x1a\nfixture";
            fs::write(&path, bytes).unwrap();
            let delivery = json!({"bosagent_resource_delivery":{"version":1,"files":[{"name":"result.png","path":path,"size":bytes.len(),"sha256":digest(bytes)}]}}).to_string();
            let journal = dir.join("fixture.jsonl");
            let mut rows = [
                json!({"type":"session","version":3,"id":"session-id","cwd":cwd}),
                json!({"type":"message","id":"u","message":{"role":"user","content":"Draw"}}),
                json!({"type":"message","id":"a","parentId":"u","message":{"role":"assistant","content":[{"type":"toolCall","name":"deliver_resources","id":"c","arguments":{}}]}}),
                json!({"type":"message","id":"r","parentId":"a","message":{"role":"toolResult","toolName":"deliver_resources","toolCallId":"c","isError":false,"content":[{"type":"text","text":delivery}]}}),
                json!({"type":"message","id":"z","parentId":"r","message":{"role":"assistant","content":"Done"}}),
            ];
            save(&journal, &rows);
            let home = store(&root).unwrap();
            let (entries, _) = entries(Agent::Bosagent, &root, &home).unwrap();
            let read = |export| {
                let parsed = load(Agent::Bosagent, &root, &home, &entries[0], export)
                    .unwrap()
                    .0;
                images::messages_with_assistant_roots(
                    parsed.turns.into_iter(),
                    std::slice::from_ref(&root),
                    Some(&cwd),
                    std::slice::from_ref(&cwd),
                )
            };
            let messages = read(None);
            assert_eq!(messages.len(), 4);
            assert_eq!(messages[2].image_urls.len(), 1);
            assert!(native::valid_image(&messages[2].image_urls[0]));
            assert_eq!(messages[3].text, "Done");
            assert!(read(Some(true)).iter().all(|m| m.images == 0));
            fs::write(&path, b"\x89PNG\r\n\x1a\nchanged").unwrap();
            let changed = read(None);
            assert!(changed[2].image_urls.is_empty());
            assert_eq!(changed[2].images, 1);
            fs::write(&path, bytes).unwrap();
            rows[3]["message"]["isError"] = json!(true);
            save(&journal, &rows);
            assert_eq!(read(None)[2].images, 0);
            rows[3]["message"]["isError"] = json!(false);
            rows[3]["message"]["toolCallId"] = json!("unpaired");
            save(&journal, &rows);
            assert_eq!(read(None)[2].images, 0);
        }
    }

    #[test]
    fn selected_branch_edits_shell_images_and_exports() {
        for agent in [Agent::Pi, Agent::Omp, Agent::Bosagent] {
            let root = tempfile::tempdir().unwrap();
            let dir = if matches!(agent, Agent::Omp | Agent::Bosagent) {
                root.path().join("-project")
            } else {
                root.path().to_owned()
            };
            fs::create_dir_all(&dir).unwrap();
            let path = dir.join("renamed.jsonl");
            let id = "fixture-id";
            let mut rows = vec![];
            if matches!(agent, Agent::Omp | Agent::Bosagent) {
                rows.push(json!({"type":"title","v":1,"title":"Indexed title"}));
            }
            rows.extend([
                json!({"type":"session","version":3,"id":id,"cwd":"/project"}),
                json!({"type":"message","id":"u","parentId":null,"message":{"role":"user","content":"private old content"}}),
                json!({"type":"message","id":"b","parentId":"u","message":{"role":"assistant","content":"abandoned"}}),
                json!({"type":"context_edit","id":"e","parentId":"u","targetId":"u","replacement":{"content":[{"type":"text","text":"prompt"},{"type":"image","mimeType":"image/png","data":"iVBORw0KGgo="}]}}),
                json!({"type":"message","id":"c","parentId":"e","message":{"role":"assistant","content":[{"type":"thinking","thinking":"private reasoning"},{"type":"toolCall","name":"bash","id":"t","arguments":{"command":"printf ok"}}]}}),
                json!({"type":"message","id":"r","parentId":"c","message":{"role":"toolResult","toolName":"bash","toolCallId":"t","isError":true,"content":[{"type":"text","text":"shell output"}]}}),
                json!({"type":"session_info","id":"s","parentId":"r","name":"Named fixture"}),
            ]);
            save(&path, &rows);
            let home = store(root.path()).unwrap();
            let (entries, partial) = entries(agent, root.path(), &home).unwrap();
            assert!(!partial);
            let [file] = &entries[..] else {
                panic!("expected one fixture")
            };
            assert_eq!(file.id, id);
            if matches!(agent, Agent::Omp | Agent::Bosagent) {
                assert_eq!(
                    file.summary.as_ref().unwrap().1.as_deref(),
                    Some("/project")
                );
            }
            let read = |mode| load(agent, root.path(), &home, file, mode).unwrap();
            let (out, revision) = read(None);
            assert!(out.complete);
            assert_eq!(out.turns[0].text, "prompt");
            assert_eq!(out.turns[0].images.len(), 1);
            assert_eq!(out.cwd.as_deref(), Some("/project"));
            assert!(shell::ordered(&out.turns).any(|i| matches!(i,shell::Item::Shell(p) if p.failed && p.command=="printf ok" && p.text=="shell output")));
            for tools in [true, false] {
                let (parsed, rev) = read(Some(tools));
                assert_eq!(rev, revision);
                let text = format!("{:?}", parsed.turns);
                for hidden in ["private old", "private reasoning", "abandoned", "iVBOR"] {
                    assert!(!text.contains(hidden));
                }
                assert_eq!(text.contains("shell output"), tools);
                assert_eq!(text.contains("printf ok"), tools);
            }
            rows.push(json!({"type":"context_edit","id":"d","parentId":"s","targetId":"u","replacement":null}));
            save(&path, &rows);
            let (out, rev) = read(None);
            assert_ne!(rev, revision);
            assert!(out.turns.iter().all(|t| t.role != "user"));
            rows.iter_mut().find(|v| v["type"] == "session").unwrap()["id"] = json!("other");
            save(&path, &rows);
            assert!(load(agent, root.path(), &home, file, None).is_err());
        }
    }
}

/// Aggregate the complete journal only; a preview cannot establish session spend.
pub(in crate::history) fn billing(
    agent: Agent,
    home: &Dir,
    file: &FileEntry,
    budget: &mut usize,
) -> Result<(Option<String>, usage::NativeUsage)> {
    let f = session_file(agent, home, file)?;
    let limit = MAX_BYTES.min(*budget);
    let (data, whole) = compression::prefix(f, &file.path, limit)?;
    *budget = budget.saturating_sub(data.len());
    if !whole {
        return Err("sessionHistory.limit");
    }
    let mut records = data
        .split(|b| *b == b'\n')
        .filter(|line| !line.iter().all(u8::is_ascii_whitespace));
    if header(
        || serde_json::from_slice(records.next().ok_or(UNSUPPORTED)?).map_err(|_| UNSUPPORTED),
        agent,
    )?
    .0["id"]
        != file.id
    {
        return Err(STALE);
    }
    let mut total = rust_decimal::Decimal::ZERO;
    let mut costs_known = true;
    let mut tokens_known = true;
    let mut seen = false;
    let mut ids = std::collections::HashMap::new();
    let mut tokens = usage::NativeUsage::new();
    for (index, line) in records.enumerate() {
        if index >= 60_000 {
            return Err("sessionHistory.limit");
        }
        let row: Value = serde_json::from_slice(line).map_err(|_| UNSUPPORTED)?;
        if row["sessionId"].as_str().is_some_and(|id| id != file.id) {
            return Err(STALE);
        }
        let msg = &row["message"];
        if row["type"] != "message" || msg["role"] != "assistant" {
            continue;
        }
        if let Some(id) = row["id"].as_str() {
            if let Some(previous) = ids.insert(id.to_owned(), msg.clone()) {
                if previous != *msg {
                    return Err(STALE);
                }
                continue;
            }
        }
        let counts = &msg["usage"];
        // Interrupted or abandoned responses can have no usage record at all.
        // Report the recorded spend, matching the gateway ledger semantics.
        if !counts.is_object() {
            continue;
        }
        seen = true;
        let number = |key| match counts.get(key) {
            Some(v) => u32::try_from(v.as_u64()?).ok(),
            None => Some(0),
        };
        let observed = counts
            .is_object()
            .then(|| {
                Some(varyai_backend::proxy::usage::TokenUsage {
                    input_tokens: number("input")?,
                    output_tokens: number("output")?,
                    cache_read_tokens: number("cacheRead")?,
                    cache_creation_tokens: number("cacheWrite")?,
                    ..Default::default()
                })
            })
            .flatten();
        let cost = counts
            .pointer("/cost/total")
            .filter(|v| v.is_number())
            .and_then(|v| v.to_string().parse::<rust_decimal::Decimal>().ok())
            .filter(|v| *v >= rust_decimal::Decimal::ZERO)
            .filter(|v| {
                !v.is_zero() || observed.as_ref().is_some_and(|t| !t.has_billable_tokens())
            });
        if let Some(cost) = cost {
            total = total.checked_add(cost).ok_or(UNSUPPORTED)?;
        } else {
            costs_known = false;
        }
        let model = msg["responseModel"]
            .as_str()
            .or_else(|| msg["model"].as_str())
            .and_then(usage::recorded_model);
        match (model, observed) {
            (Some(model), Some(observed)) if observed.has_billable_tokens() => {
                let tally = tokens.entry(model).or_default();
                tally.input_tokens = tally
                    .input_tokens
                    .checked_add(observed.input_tokens)
                    .ok_or(UNSUPPORTED)?;
                tally.output_tokens = tally
                    .output_tokens
                    .checked_add(observed.output_tokens)
                    .ok_or(UNSUPPORTED)?;
                tally.cache_read_tokens = tally
                    .cache_read_tokens
                    .checked_add(observed.cache_read_tokens)
                    .ok_or(UNSUPPORTED)?;
                tally.cache_creation_tokens = tally
                    .cache_creation_tokens
                    .checked_add(observed.cache_creation_tokens)
                    .ok_or(UNSUPPORTED)?;
            }
            (_, Some(observed)) if !observed.has_billable_tokens() => (),
            _ => tokens_known = false,
        }
    }
    Ok((
        (seen && costs_known).then(|| total.normalize().to_string()),
        if tokens_known {
            tokens
        } else {
            Default::default()
        },
    ))
}

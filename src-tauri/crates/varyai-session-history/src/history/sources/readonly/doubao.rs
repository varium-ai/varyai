//! Doubao Work task journals and the active desktop sidebar catalog.
use super::*;
mod catalog;
#[cfg(test)]
mod list_tests;
mod store;

pub(super) fn account_owner(home: &Dir, file: &FileEntry) -> Result<String> {
    let Some(Component::Normal(name)) = file.path.components().next() else {
        return Err(STALE);
    };
    if !name.to_str().is_some_and(profile) {
        return Err(STALE);
    }
    let mut budget = MAX_DISCOVERY_BYTES;
    catalog::owner(home, Path::new(name), &mut budget)?
        .filter(|owner| !owner.is_empty())
        .ok_or("sessionHistory.doubaoAccountUnavailable")
}

fn layout(filename: &str) -> [&str; 9] {
    [
        ".doubaowork",
        "agent_mode",
        "workspace",
        ".sessions",
        "*",
        "agents",
        "m_*",
        "system",
        filename,
    ]
}

fn profile(name: &str) -> bool {
    name == "Default" || name.strip_prefix("Profile ").is_some_and(decimal)
}
fn decimal(s: &str) -> bool {
    !s.is_empty() && s.len() <= 32 && s.bytes().all(|b| b.is_ascii_digit())
}

fn task_dir(path: &Path) -> Option<&Path> {
    let mut parts = path.components();
    let Component::Normal(name) = parts.next()? else {
        return None;
    };
    let dir = path.ancestors().nth(4)?;
    let filename = compression::logical(path).file_name()?.to_str()?;
    (profile(name.to_str()?)
        && matches!(filename, "trajectory.jsonl" | "assignment.md")
        && pattern_matches(&layout(filename), parts.as_path())
        && decimal(dir.file_name()?.to_str()?))
    .then_some(dir)
}

pub(in crate::history) fn media_journal_prefix(home: &Dir, file: &FileEntry) -> Option<Vec<u8>> {
    let task = task_dir(&file.path)?;
    if task.file_name()?.to_str()? != file.id {
        return None;
    }
    let path = compression::find(home, &file.path.with_file_name("trajectory.jsonl")).ok()??;
    let (mut prefix, whole) = bytes(home, &path, 1024 * 1024).ok()?;
    if !whole {
        prefix.truncate(prefix.iter().rposition(|&b| b == b'\n')? + 1);
    }
    Some(prefix)
}

// The main agent writes user requests in timestamped sections of its own assignment.
fn requests(path: &Path, buf: &[u8]) -> Option<Vec<Turn>> {
    let text = std::str::from_utf8(buf).ok()?;
    if text.starts_with("## [") && task_dir(path).is_some() {
        return request_sections(text);
    }
    let (header, body) = text.split_once("> append-only:")?;
    let run = path.parent()?.parent()?.file_name()?.to_str()?;
    if header.lines().next()? != "# Assignment"
        || !header
            .lines()
            .any(|l| l.strip_prefix("- Agent ID: ") == Some(run))
        || !header.lines().any(|l| l == "- Assigned by: user")
        || !header.lines().any(|l| l == "- Role: main")
    {
        return None;
    }
    let (_, sections) = body.split_once('\n')?;
    request_sections(sections)
}

fn request_sections(sections: &str) -> Option<Vec<Turn>> {
    let mut turns = vec![];
    let mut section = None;
    let mut start = 0;
    for line in sections.split_inclusive('\n') {
        let next = start + line.len();
        if let Some(heading) = line.trim_end().strip_prefix("## [") {
            let (at, kind) = heading.split_once("] ")?;
            chrono::DateTime::parse_from_rfc3339(at).ok()?;
            if kind != "需求" || turns.len() >= MAX_RECORDS {
                return None;
            }
            if let Some((previous, from)) = section {
                turns.push(Turn::text("user", sections[from..start].trim(), previous));
            }
            section = Some((at, next));
        }
        start = next;
    }
    let (at, from) = section?;
    turns.push(Turn::text("user", sections[from..].trim(), at));
    turns
        .iter()
        .all(|turn| !turn.text.is_empty())
        .then_some(turns)
}

fn clipboard_parent(root: &Path, path: &Path) -> bool {
    let expected = root.join("ClipboardTemp");
    let Some(parent) = path.parent() else {
        return false;
    };
    #[cfg(windows)]
    {
        // The grant is canonicalized, while desktop receipts use normal drive paths.
        let plain = |p: &Path| {
            p.to_string_lossy()
                .trim_start_matches(r"\\?\")
                .replace('/', "\\")
        };
        plain(parent).eq_ignore_ascii_case(&plain(&expected))
    }
    #[cfg(not(windows))]
    {
        parent == expected
    }
}

// Compact local tasks open pasted media before the first assistant reply.
// Bind only successful, matching Read receipts to the single saved request.
fn clipboard_reads(root: &Path, buf: &[u8]) -> Vec<images::Attachment> {
    let mut pending = HashMap::new();
    let mut uploads = Vec::new();
    for row in buf.split(|&b| b == b'\n').take(32) {
        let Ok(v) = serde_json::from_slice::<Value>(row) else {
            break;
        };
        if !native::visible_visual_block(&v) {
            break;
        }
        match v["role"].as_str() {
            Some("assistant") if v["content"].is_null() => {
                let Some(calls) = v["tool_calls"].as_array() else {
                    break;
                };
                for call in calls.iter().take(16) {
                    let function = &call["function"];
                    if function["name"] != "Read" || call["type"] != "function" {
                        return uploads;
                    }
                    let path = Path::new(native::field(&function["arguments"], "file_path"));
                    let id = native::field(call, "id");
                    if !id.is_empty()
                        && clipboard_parent(root, path)
                        && path
                            .file_stem()
                            .and_then(|s| s.to_str())
                            .is_some_and(canonical_id)
                        && images::is_raster_extension(path)
                    {
                        pending.insert(id.to_owned(), path.to_owned());
                    }
                }
            }
            Some("tool") if v["is_error"] != true => {
                let Some(path) = pending.remove(native::field(&v, "tool_call_id")) else {
                    continue;
                };
                if v["image_link_list"]
                    .as_array()
                    .is_some_and(|a| !a.is_empty())
                    && native::field(&v, "content")
                        .starts_with(&format!("Read media file {} (image).", path.display()))
                    && !uploads
                        .iter()
                        .any(|a| matches!(a,images::Attachment::Doubao(p) if p==&path))
                {
                    uploads.push(images::Attachment::Doubao(path));
                }
            }
            _ => break,
        }
    }
    uploads
}

fn merge_requests(parsed: &mut native::Parsed, saved: Vec<Turn>) {
    if saved.len() == 1 && parsed.turns.iter().all(|t| t.role == "assistant") {
        parsed.turns.splice(0..0, saved);
    } else if parsed
        .turns
        .iter()
        .all(|t| t.role == "user" && t.images.is_empty())
    {
        let mut remaining = saved.iter();
        if parsed
            .turns
            .iter()
            .all(|t| remaining.any(|r| r.text == t.text))
        {
            parsed.turns = saved;
        }
    } else {
        let matches_saved = parsed.turns.iter().any(|t| t.role == "user")
            && parsed
                .turns
                .iter()
                .filter(|t| t.role == "user")
                .enumerate()
                .all(|(i, t)| saved.get(i).is_some_and(|r| r.text == t.text));
        if matches_saved {
            let mut saved_iter = saved.into_iter();
            for turn in &mut parsed.turns {
                if turn.role == "user" {
                    if let Some(saved_turn) = saved_iter.next() {
                        if turn.at.is_empty() {
                            turn.at = saved_turn.at;
                        }
                    }
                }
            }
            parsed.turns.extend(saved_iter);
        }
    }
    if let Some(first) = parsed.turns.iter().find(|t| t.role == "user") {
        parsed.title = label(Some(&first.text));
    }
}

fn content_shape(value: &Value) -> String {
    match value {
        Value::Null => "null".into(),
        Value::Bool(_) => "bool".into(),
        Value::Number(_) => "number".into(),
        Value::String(s) if s.trim().is_empty() => "empty_string".into(),
        Value::String(_) => "string".into(),
        Value::Array(items) => {
            let kinds: Vec<String> = items
                .iter()
                .take(6)
                .map(|item| {
                    item.get("type")
                        .and_then(Value::as_str)
                        .map(|t| format!("type:{t}"))
                        .unwrap_or_else(|| content_shape(item))
                })
                .collect();
            format!("array(len={},items={kinds:?})", items.len())
        }
        Value::Object(map) => {
            let keys: Vec<&str> = map.keys().take(8).map(String::as_str).collect();
            format!("object(keys={keys:?})")
        }
    }
}

fn dialogue(buf: &[u8], whole: bool, preview: bool) -> Result<native::Parsed> {
    let mut parsed = native::Parsed::empty(false, None);
    let mut first_reply = None;
    let mut steps = steps::Steps::default();
    let mut generated_calls = HashMap::new();
    let mut skipped_shapes: Vec<String> = Vec::new();
    for (index, line) in buf.split_inclusive(|b| *b == b'\n').enumerate() {
        if index >= MAX_RECORDS {
            return Err("sessionHistory.limit");
        }
        if (!whole && !line.ends_with(b"\n")) || line.iter().all(u8::is_ascii_whitespace) {
            continue;
        }
        let value: Value = match serde_json::from_slice(line) {
            Ok(v) => v,
            Err(e) if e.is_eof() && !line.ends_with(b"\n") => break,
            Err(_) => return Err(UNSUPPORTED),
        };
        if !native::visible_visual_block(&value) {
            generated_calls.clear();
            continue;
        }
        if value["role"] == "tool" {
            let id = value["tool_call_id"].as_str();
            steps.shell_result(id, value["is_error"] == true, &value["content"]);
            if !preview
                && id.and_then(|id| generated_calls.remove(id)) == Some(true)
                && matches!(value["is_error"], Value::Null | Value::Bool(false))
            {
                let mut seen = HashSet::new();
                let attachments = value["image_link_list"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .take(8)
                    .filter_map(|link| {
                        super::super::super::doubao_account::media::generated_image_url(
                            link.as_str()?,
                        )
                    })
                    .filter(|url| seen.insert(url.clone()))
                    .map(images::Attachment::DoubaoGenerated)
                    .collect::<Vec<_>>();
                if !attachments.is_empty() {
                    let mut turn = Turn::text("assistant", "", "");
                    turn.attachments = attachments;
                    steps.attach(Some(&mut turn));
                    parsed.turns.push(turn);
                }
            }
            continue;
        }
        let Some(role @ ("user" | "assistant")) = value["role"].as_str() else {
            generated_calls.clear();
            continue;
        };
        generated_calls.clear();
        let content = &value["content"];
        let visible = files::visible_text(content);
        let text = visible.trim();
        if !preview && role == "assistant" {
            if value["reasoning_content"]
                .as_str()
                .is_some_and(|s| !s.is_empty())
            {
                steps.thinking();
            }
            let mut calls = value["tool_calls"]
                .as_array()
                .into_iter()
                .flatten()
                .filter(|call| {
                    call["type"] == "function"
                        && call["function"]["name"]
                            .as_str()
                            .is_some_and(valid_tool_name)
                })
                .peekable();
            let folded = calls.peek().is_some() && content.is_string() && steps.progress(text);
            for call in calls {
                if let Some(id) = call["id"]
                    .as_str()
                    .filter(|id| !id.is_empty() && id.len() <= 128)
                {
                    if generated_calls.len() < 32 || generated_calls.contains_key(id) {
                        generated_calls
                            .entry(id.to_owned())
                            .and_modify(|valid| *valid = false)
                            .or_insert(call["function"]["name"] == "image_gen");
                    }
                }
                steps.shell_call(
                    call["id"].as_str(),
                    call["function"]["name"].as_str(),
                    &call["function"]["arguments"],
                );
            }
            if folded {
                continue;
            }
        }
        if text.is_empty() && !content.is_array() {
            if !preview && skipped_shapes.len() < 5 {
                let shape = format!("role={role} content={}", content_shape(&value["content"]));
                if !skipped_shapes.contains(&shape) {
                    skipped_shapes.push(shape);
                }
            }
            continue;
        };
        if role == "user" && parsed.title.is_none() && !text.is_empty() {
            parsed.title = label(Some(text));
            if preview {
                break;
            }
        }
        if role == "assistant" && first_reply.is_none() {
            first_reply = label(Some(text));
        }
        if !preview {
            if role == "user" {
                steps.finish(&mut parsed);
            }
            let before = parsed.turns.len();
            let at = ["timestamp", "created_at", "create_time"]
                .into_iter()
                .find_map(|key| {
                    let val = value.get(key)?;
                    if let Some(s) = val.as_str().filter(|s| !s.is_empty()) {
                        return Some(s.to_owned());
                    }
                    if let Some(n) = val.as_i64() {
                        return Some(n.to_string());
                    }
                    val.as_f64()
                        .filter(|n| n.is_finite())
                        .map(|n| n.to_string())
                })
                .unwrap_or_default();
            if content.is_array() {
                files::message(&mut parsed, Some(role), content, Some(&at));
            } else {
                parsed.turns.push(Turn::text(role, text, &at));
            }
            steps.attach(parsed.turns.get_mut(before));
        }
    }
    steps.finish(&mut parsed);
    if !skipped_shapes.is_empty() {
        log::info!("[DoubaoHistory] dialogue skipped non-text content shapes={skipped_shapes:?}");
    }
    parsed.title = parsed.title.or(first_reply);
    Ok(parsed)
}

pub(super) fn entries(root: &Path, home: &Dir, scan: &mut Scan) -> Result<Vec<FileEntry>> {
    let mut catalogs = HashMap::new();
    for entry in home.entries().map_err(|_| FAILED)? {
        scan.visited += 1;
        if scan.visited > MAX_VISITS {
            return Err("sessionHistory.limit");
        }
        let entry = entry.map_err(|_| FAILED)?;
        let name = entry.file_name();
        if name.to_str().is_some_and(profile) && entry.file_type().map_err(|_| FAILED)?.is_dir() {
            match catalog::read(home, Path::new(&name), &mut scan.remaining) {
                Ok(Some(catalog)) => {
                    scan.partial |= !catalog.complete;
                    catalogs.insert(PathBuf::from(&name), catalog);
                }
                Ok(None) => {
                    log::info!("[DoubaoHistory] entries no catalog loaded profile={name:?}");
                }
                Err(err) => {
                    log::warn!(
                        "[DoubaoHistory] entries catalog::read failed profile={name:?}: {err}"
                    );
                    scan.partial = true;
                }
            }
            for filename in ["trajectory.jsonl", "assignment.md"] {
                scan.walk(home, Path::new(&name), &layout(filename))?;
            }
        }
    }
    // A task can have several agent runs. Display its latest journal without stitching branches.
    let mut latest = HashMap::<PathBuf, (u64, PathBuf)>::new();
    for (path, time) in std::mem::take(&mut scan.paths) {
        if let Some(dir) = task_dir(&path) {
            let run = latest.entry(dir.to_owned()).or_default();
            if (time, &path) > (run.0, &run.1) {
                *run = (time, path);
            }
        }
    }
    let mut rows = Vec::new();
    let mut skipped_archived = 0usize;
    let mut skipped_not_in_catalog = 0usize;
    let mut skipped_no_journal_or_prompt = 0usize;
    let mut preview_errors = 0usize;
    let local_candidates = latest.len();
    for (dir, (time, mut path)) in latest {
        let id = dir.file_name().and_then(|n| n.to_str()).ok_or(STALE)?;
        let profile = dir.components().next().ok_or(STALE)?.as_os_str();
        let mut card = None;
        if let Some(catalog) = catalogs.get_mut(Path::new(profile)) {
            card = catalog.active.remove(id);
            if catalog.archived.contains(id) {
                skipped_archived += 1;
                continue;
            }
            if catalog.complete && card.is_none() {
                skipped_not_in_catalog += 1;
                log::debug!(
                    "[DoubaoHistory] entries skipped local task not in complete catalog profile={profile:?} conversation_id={id}"
                );
                continue;
            }
        }
        let assignment = compression::find(home, &path.with_file_name("assignment.md"))
            .ok()
            .flatten();
        let prompt = assignment.as_deref().and_then(|source| {
            let (b, whole) = scan.prefix(home, source, HEAD).ok()?;
            let end = if whole {
                b.len()
            } else {
                std::str::from_utf8(&b).map_or_else(|e| e.valid_up_to(), str::len)
            };
            let saved = requests(source, &b[..end])?;
            label(Some(&saved.first()?.text))
        });
        if let Ok(Some(journal)) = compression::find(home, &path.with_file_name("trajectory.jsonl"))
        {
            path = journal;
        } else if prompt.is_none() {
            skipped_no_journal_or_prompt += 1;
            scan.partial = true;
            log::debug!(
                "[DoubaoHistory] entries skipped local task without trajectory or prompt profile={profile:?} conversation_id={id}"
            );
            continue;
        }
        let preview = if assignment.as_ref() == Some(&path) {
            Ok((native::Parsed::empty(false, None), None))
        } else {
            scan.prefix(home, &path, HEAD).and_then(|(buf, whole)| {
                let parsed = dialogue(&buf, whole, true)?;
                let model =
                    files::journal_model(Agent::DoubaoWork, id, home, &path, &buf, whole, scan);
                Ok((parsed, model))
            })
        };
        let mut row = entry(Agent::DoubaoWork, root, id.to_owned(), path, time);
        match preview {
            Ok((p, model)) => {
                row.summary = Some((prompt.or(p.title), None));
                row.model = model;
            }
            Err(err) => {
                preview_errors += 1;
                log::warn!(
                    "[DoubaoHistory] entries preview failed profile={profile:?} conversation_id={id}: {err}"
                );
                scan.partial = true;
                row.summary = Some((None, None));
            }
        }
        if let Some(card) = card {
            let (title, _) = row.summary.take().unwrap_or_default();
            row.summary = Some((card.name.or(title), card.project));
            row.modified = row.modified.max(card.updated);
        }
        rows.push(row);
    }
    let local_rows = rows.len();
    for (profile, catalog) in catalogs {
        let marker = profile.join(catalog::DATABASE).join(catalog::MARKER);
        for (id, card) in catalog.active {
            let mut row = entry(Agent::DoubaoWork, root, id, marker.clone(), card.updated);
            row.summary = Some((card.name, card.project));
            rows.push(row);
        }
    }
    let catalog_only_rows = rows.len().saturating_sub(local_rows);
    log::info!(
        "[DoubaoHistory] entries complete local_candidates={local_candidates} local_rows={local_rows} catalog_only_rows={catalog_only_rows} skipped_archived={skipped_archived} skipped_not_in_catalog={skipped_not_in_catalog} skipped_no_journal_or_prompt={skipped_no_journal_or_prompt} preview_errors={preview_errors} partial={}",
        scan.partial
    );
    Ok(rows)
}

pub(super) fn load(root: &Path, home: &Dir, file: &FileEntry) -> Result<(native::Parsed, String)> {
    if catalog_path(&file.path) {
        let mut parsed = native::Parsed::empty(false, None);
        (parsed.title, parsed.cwd) = file.summary.clone().unwrap_or_default();
        let revision = digest(
            &serde_json::to_vec(&(&file.id, &parsed.title, &parsed.cwd, file.modified))
                .map_err(|_| FAILED)?,
        );
        return Ok((parsed, revision));
    }
    if task_dir(&file.path)
        .and_then(Path::file_name)
        .and_then(|n| n.to_str())
        != Some(&file.id)
    {
        return Err(STALE);
    }
    let assignment = compression::find(home, &file.path.with_file_name("assignment.md"))
        .ok()
        .flatten();
    let assignment_only = compression::logical(&file.path)
        .file_name()
        .is_some_and(|n| n == "assignment.md");
    let mut hash = Sha256::new();
    let mut clipboard = Vec::new();
    let mut parsed = if assignment_only {
        native::Parsed::empty(false, None)
    } else {
        let (buf, whole) = bytes(home, &file.path, MAX_BYTES).inspect_err(|&err| {
            log::warn!(
                "[DoubaoHistory] load read trajectory failed conversation_id={}: {err}",
                file.id
            );
        })?;
        hash.update((buf.len() as u64).to_be_bytes());
        hash.update(&buf);
        clipboard = clipboard_reads(root, &buf);
        dialogue(&buf, whole, false).inspect_err(|&err| {
            log::warn!(
                "[DoubaoHistory] load parse trajectory failed conversation_id={}: {err}",
                file.id
            );
        })?
    };
    if let Some((turns, buf)) = assignment.and_then(|path| {
        let (buf, true) = bytes(home, &path, MAX_BYTES).ok()? else {
            return None;
        };
        Some((requests(&path, &buf)?, buf))
    }) {
        let single = turns.len() == 1 && parsed.turns.iter().all(|t| t.role == "assistant");
        merge_requests(&mut parsed, turns);
        if single {
            if let Some(first) = parsed.turns.first_mut() {
                first.attachments = clipboard;
            }
        }
        hash.update(&buf);
    }
    if assignment_only && parsed.turns.is_empty() {
        log::warn!(
            "[DoubaoHistory] load assignment_only empty conversation_id={}",
            file.id
        );
        return Err(STALE);
    }
    log::info!(
        "[DoubaoHistory] load local conversation_id={} assignment_only={assignment_only} turns={}",
        file.id,
        parsed.turns.len()
    );
    if let Some((title, cwd)) = file.summary.as_ref() {
        parsed.title = title.clone().or(parsed.title);
        parsed.cwd = cwd.clone();
    }
    Ok((parsed, format!("{:x}", hash.finalize())))
}

fn catalog_path(path: &Path) -> bool {
    let mut parts = path.components();
    matches!(parts.next(), Some(Component::Normal(n)) if n.to_str().is_some_and(profile))
        && parts.as_path() == Path::new(catalog::DATABASE).join(catalog::MARKER)
}

use super::index_cache::{self, Activity, ActivityFingerprint, FileStamp};
use super::*;
use serde_json::Value;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::SystemTime;

pub(super) fn latest(parsed: &native::Parsed) -> Option<u64> {
    latest_with(parsed, parse_rfc3339_epoch, false)
}

fn latest_with(
    parsed: &native::Parsed,
    timestamp: impl Fn(&str) -> Option<u64>,
    include_attachments: bool,
) -> Option<u64> {
    parsed
        .turns
        .iter()
        .filter(|turn| {
            matches!(turn.role.as_str(), "user" | "assistant")
                && (!turn.text.trim().is_empty()
                    || !turn.images.is_empty()
                    || (include_attachments && !turn.attachments.is_empty()))
                && turn.tool.is_none()
                && !turn.text.starts_with("[Historical tool ")
        })
        .filter_map(|turn| timestamp(&turn.at))
        .max()
}

fn parse_rfc3339_epoch(at: &str) -> Option<u64> {
    chrono::DateTime::parse_from_rfc3339(at)
        .ok()
        .and_then(|stamp| u64::try_from(stamp.timestamp()).ok())
        .filter(|&stamp| stamp > 0)
}

pub(super) fn worker_count(items: usize) -> usize {
    if items < 8 {
        return 1;
    }
    std::thread::available_parallelism()
        .map(std::num::NonZeroUsize::get)
        .unwrap_or(1)
        .clamp(1, 8)
        .min(items)
}

fn is_cacheable_single_file(agent: Agent, file: &FileEntry) -> bool {
    match agent {
        Agent::Codex | Agent::Claude | Agent::Pi | Agent::Omp | Agent::Bosagent => true,
        Agent::Grok | Agent::Opencode | Agent::Trae | Agent::TraeIntl => false,
        _ => sources::readonly::is_single_file(agent, &file.path),
    }
}

fn fingerprint_for_activity(
    agent: Agent,
    home: &Dir,
    file: &FileEntry,
    verifier: Option<&publish::Verification>,
    now: SystemTime,
) -> Option<ActivityFingerprint> {
    if !is_cacheable_single_file(agent, file) {
        return None;
    }
    let leaf_hash = if agent == Agent::Codex && codex_pages::uses_pages(file) {
        let leaf = verifier?.rollout_leaf(&file.id).ok()?;
        Some(digest(leaf.as_deref().unwrap_or("none").as_bytes()))
    } else {
        None
    };
    let mut paths: Vec<&Path> = Vec::with_capacity(1 + file.codex_pages.len());
    paths.push(file.path.as_path());
    if !file.codex_pages.is_empty() {
        let mut pages: Vec<&Path> = file.codex_pages.iter().map(PathBuf::as_path).collect();
        pages.sort_unstable();
        paths.extend(pages);
    }
    let mut stamps = Vec::with_capacity(paths.len());
    for path in paths {
        let (stamp, modified) = FileStamp::from_dir(home, path)?;
        if index_cache::is_racy(modified, now) {
            return None;
        }
        stamps.push(stamp);
    }
    Some(ActivityFingerprint {
        files: stamps,
        leaf_hash,
    })
}

fn scan_single_file_activity(
    agent: Agent,
    root: &Path,
    home: &Dir,
    file: &FileEntry,
) -> Option<u64> {
    match agent {
        Agent::Codex => {
            let handle = home.open(&file.path).ok()?;
            codex_file_activity_timestamp(handle, &file.path, &file.id)
                .ok()
                .flatten()
        }
        Agent::Claude => {
            let handle = home.open(&file.path).ok()?;
            let parsed =
                native::stream_activity(handle, &file.path, Agent::Claude, &file.id).ok()?;
            parsed
                .body_unavailable
                .is_none()
                .then(|| latest(&parsed))
                .flatten()
        }
        _ => {
            let (parsed, _) = sources::load(agent, root, home, file, None).ok()?;
            parsed
                .body_unavailable
                .is_none()
                .then(|| latest(&parsed))
                .flatten()
        }
    }
}

fn scan_activity(agent: Agent, root: &Path, home: &Dir, file: &FileEntry) -> Activity {
    if matches!(agent, Agent::Workbuddy | Agent::WorkbuddyAi) {
        if !sources::readonly::is_single_file(agent, &file.path) {
            return Activity::default();
        }
        let Ok((parsed, _)) = sources::load(agent, root, home, file, None) else {
            return Activity::default();
        };
        return Activity {
            updated: latest_with(
                &parsed,
                |timestamp| {
                    sources::readonly::native_timestamp_seconds(timestamp)
                        .filter(|stamp| *stamp > 0)
                },
                true,
            ),
            metadata_only: parsed.metadata_only,
        };
    }
    Activity {
        updated: scan_single_file_activity(agent, root, home, file),
        metadata_only: false,
    }
}

#[cfg(test)]
pub(super) fn refresh(
    agent: Agent,
    roots: &[(&Path, Dir)],
    files: &mut Vec<(usize, FileEntry)>,
) -> HashMap<String, u64> {
    let verifiers: Vec<_> = roots
        .iter()
        .map(|(root, _)| publish::Verification::new(root))
        .collect();
    refresh_with_verifiers(agent, roots, &verifiers, files)
}

pub(super) fn refresh_with_verifiers(
    agent: Agent,
    roots: &[(&Path, Dir)],
    verifiers: &[publish::Verification<'_>],
    files: &mut Vec<(usize, FileEntry)>,
) -> HashMap<String, u64> {
    let mut timestamps = HashMap::new();
    let mut empty = HashSet::new();
    if matches!(agent, Agent::Trae | Agent::TraeIntl) || files.is_empty() {
        return timestamps;
    }
    let now = SystemTime::now();
    let mut fingerprints: Vec<Option<ActivityFingerprint>> = Vec::with_capacity(files.len());
    for (root_index, file) in files.iter() {
        let (_, home) = &roots[*root_index];
        let verifier = (agent == Agent::Codex && codex_pages::uses_pages(file))
            .then(|| &verifiers[*root_index]);
        fingerprints.push(fingerprint_for_activity(agent, home, file, verifier, now));
    }

    let mut page_misses = Vec::new();
    let mut parallel_misses = Vec::new();
    let _ = index_cache::with_cache(|cache| {
        for (idx, (_, file)) in files.iter().enumerate() {
            if let Some(fp) = &fingerprints[idx] {
                if let Some(cached) = cache.get_activity(&file.key, fp) {
                    if let Some(updated) = cached.updated {
                        timestamps.insert(file.key.clone(), updated);
                    }
                    if cached.metadata_only {
                        empty.insert(file.key.clone());
                    }
                    continue;
                }
            }
            if agent == Agent::Codex && codex_pages::uses_pages(file) {
                page_misses.push(idx);
            } else {
                parallel_misses.push(idx);
            }
        }
    });

    let mut computed: Vec<(usize, Activity)> =
        Vec::with_capacity(page_misses.len() + parallel_misses.len());

    // Multi-page Codex sessions reuse the shared per-root Verification (state_5.sqlite only).
    for idx in page_misses {
        let (root_index, file) = &files[idx];
        let (_, home) = &roots[*root_index];
        let updated = codex_pages::activity_timestamp(home, file, &verifiers[*root_index])
            .ok()
            .flatten();
        computed.push((
            idx,
            Activity {
                updated,
                metadata_only: false,
            },
        ));
    }

    if !parallel_misses.is_empty() {
        let workers = worker_count(parallel_misses.len());
        if workers <= 1 {
            for idx in parallel_misses {
                let (root_index, file) = &files[idx];
                let (root, home) = &roots[*root_index];
                computed.push((idx, scan_activity(agent, root, home, file)));
            }
        } else {
            let next = AtomicUsize::new(0);
            let files_ref: &[(usize, FileEntry)] = files;
            let misses_ref: &[usize] = &parallel_misses;
            let per_worker: Vec<Vec<(usize, Activity)>> = std::thread::scope(|scope| {
                let mut handles = Vec::with_capacity(workers);
                for _ in 0..workers {
                    let next = &next;
                    handles.push(scope.spawn(move || {
                        let mut local = Vec::new();
                        loop {
                            let pos = next.fetch_add(1, Ordering::Relaxed);
                            let Some(&idx) = misses_ref.get(pos) else {
                                break;
                            };
                            let (root_index, file) = &files_ref[idx];
                            let (root, home) = &roots[*root_index];
                            local.push((idx, scan_activity(agent, root, home, file)));
                        }
                        local
                    }));
                }
                handles.into_iter().filter_map(|h| h.join().ok()).collect()
            });
            for batch in per_worker {
                computed.extend(batch);
            }
        }
    }

    let mut cache_entries = Vec::new();
    for (idx, activity) in computed {
        let (_, file) = &files[idx];
        if let Some(ts) = activity.updated {
            timestamps.insert(file.key.clone(), ts);
        }
        if activity.metadata_only {
            empty.insert(file.key.clone());
        }
        if let Some(fp) = fingerprints[idx].take() {
            cache_entries.push((file.key.clone(), fp, activity));
        }
    }
    if !cache_entries.is_empty()
        && index_cache::with_cache(|cache| {
            for (key, fp, activity) in cache_entries {
                cache.put_activity(key, fp, activity);
            }
        })
        .is_some()
    {
        index_cache::flush();
    }
    files.retain(|(_, file)| !empty.contains(&file.key));
    timestamps
}

pub(super) fn codex_file_activity_timestamp(
    file: cap_std::fs::File,
    path: &Path,
    id: &str,
) -> Result<Option<u64>> {
    let mut reader = journal::Journal::open_unhashed(file, path)?;
    let mut scanner = CodexActivityScanner::new(id);
    while let Some(raw) = reader.next_raw_line()? {
        if let Some(line) = raw {
            scanner.process_raw_line(line)?;
        }
    }
    reader.finish()?;
    scanner.finish()
}

struct PendingCodexEvent {
    id: String,
    segment: usize,
    text: String,
    stamp: Option<u64>,
}

/// Fast streaming extractor for Codex conversation activity timestamps.
/// Produces the exact same result as `load_snapshot` + `activity::latest`
/// while skipping SHA-256 hashing, projection verification, base64 image
/// decoding, tool-call string allocation, and JSON parsing of non-message lines.
pub(super) struct CodexActivityScanner<'a> {
    id: &'a str,
    identity: bool,
    seen_user: bool,
    max_ts: Option<u64>,
    segment: usize,
    response_ids: HashSet<String>,
    response_text: HashMap<(usize, String), usize>,
    pending_events: Vec<PendingCodexEvent>,
}

impl<'a> CodexActivityScanner<'a> {
    pub(super) fn new(id: &'a str) -> Self {
        Self {
            id,
            identity: false,
            seen_user: false,
            max_ts: None,
            segment: 0,
            response_ids: HashSet::new(),
            response_text: HashMap::new(),
            pending_events: Vec::new(),
        }
    }

    pub(super) fn process_raw_line(&mut self, line: &[u8]) -> Result<()> {
        if can_skip_codex_line(line, self.seen_user) {
            return Ok(());
        }
        let Ok(value) = serde_json::from_slice::<Value>(line) else {
            return Ok(());
        };
        self.process_value(&value)
    }

    pub(super) fn process_value(&mut self, v: &Value) -> Result<()> {
        let kind = native::field(v, "type");
        let at = native::field(v, "timestamp");
        let p = &v["payload"];
        match kind {
            "session_meta" => {
                if self.identity
                    || native::field(p, "id") != self.id
                    || p["source"].get("subagent").is_some()
                {
                    return Err(UNSUPPORTED);
                }
                self.identity = true;
            }
            "response_item" => {
                if native::field(p, "type") == "message" {
                    self.record_response_mirror(p);
                    self.record_message_blocks(native::field(p, "role"), &p["content"], at);
                }
            }
            "compacted" => {
                if !self.seen_user {
                    if let Some(history) = p["replacement_history"].as_array() {
                        for item in history {
                            if native::field(item, "type") == "message" {
                                self.record_message_blocks(
                                    native::field(item, "role"),
                                    &item["content"],
                                    at,
                                );
                            }
                        }
                    }
                }
            }
            "event_msg" => match native::field(p, "type") {
                "thread_rolled_back" => {
                    self.seen_user = false;
                    self.max_ts = None;
                    self.segment = 0;
                    self.response_ids.clear();
                    self.response_text.clear();
                    self.pending_events.clear();
                }
                "agent_message" => {
                    if let Some(text) = p["message"].as_str() {
                        if !text.trim().is_empty() {
                            let stamp = (!text.starts_with("[Historical tool "))
                                .then(|| parse_rfc3339_epoch(at))
                                .flatten();
                            self.pending_events.push(PendingCodexEvent {
                                id: String::new(),
                                segment: self.segment,
                                text: text.to_owned(),
                                stamp,
                            });
                        }
                    }
                }
                "item_completed" if native::field(&p["item"], "type") == "AgentMessage" => {
                    let item = &p["item"];
                    if let Some(blocks) = item["content"].as_array() {
                        let text = blocks
                            .iter()
                            .filter(|block| native::field(block, "type") == "Text")
                            .filter_map(|block| block["text"].as_str())
                            .collect::<Vec<_>>()
                            .join("\n");
                        if !text.trim().is_empty() {
                            let stamp = (!text.starts_with("[Historical tool "))
                                .then(|| parse_rfc3339_epoch(at))
                                .flatten();
                            self.pending_events.push(PendingCodexEvent {
                                id: native::field(item, "id").to_owned(),
                                segment: self.segment,
                                text,
                                stamp,
                            });
                        }
                    }
                }
                _ => (),
            },
            _ => (),
        }
        Ok(())
    }

    fn record_response_mirror(&mut self, payload: &Value) {
        let role = native::field(payload, "role");
        if role == "user" {
            self.segment += 1;
        } else if role == "assistant" {
            let id = native::field(payload, "id");
            if !id.is_empty() {
                self.response_ids.insert(id.to_owned());
            }
            let text = if let Some(text) = payload["content"].as_str() {
                text.to_owned()
            } else {
                payload["content"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter(|block| matches!(native::field(block, "type"), "output_text" | "text"))
                    .map(|block| native::field(block, "text"))
                    .collect::<Vec<_>>()
                    .join("\n")
            };
            *self.response_text.entry((self.segment, text)).or_default() += 1;
        }
    }

    fn record_message_blocks(&mut self, role: &str, content: &Value, at: &str) {
        if !matches!(role, "user" | "assistant") {
            return;
        }
        let mut parts: Vec<&str> = Vec::new();
        let mut has_image = false;
        let mut emitted_user = false;
        let mut emitted_activity = false;
        let flush = |parts: &mut Vec<&str>,
                     has_image: &mut bool,
                     emitted_user: &mut bool,
                     emitted_activity: &mut bool| {
            let text = parts
                .drain(..)
                .filter(|s| role != "user" || !native::runtime_text(s))
                .collect::<Vec<_>>()
                .join("\n");
            let had_image = std::mem::take(has_image);
            if !text.trim().is_empty() || had_image {
                if role == "user" {
                    *emitted_user = true;
                }
                if !text.starts_with("[Historical tool ") {
                    *emitted_activity = true;
                }
            }
        };

        if let Some(s) = content.as_str() {
            parts.push(s);
        } else if let Some(blocks) = content.as_array() {
            for b in blocks {
                match native::field(b, "type") {
                    "input_text" | "output_text" | "text" => parts.push(native::field(b, "text")),
                    "image" | "input_image" if role == "user" => has_image = true,
                    "tool_use" | "tool_result" => {
                        flush(
                            &mut parts,
                            &mut has_image,
                            &mut emitted_user,
                            &mut emitted_activity,
                        );
                    }
                    _ => (),
                }
            }
        }
        flush(
            &mut parts,
            &mut has_image,
            &mut emitted_user,
            &mut emitted_activity,
        );
        if emitted_user {
            self.seen_user = true;
        }
        if emitted_activity {
            if let Some(stamp) = parse_rfc3339_epoch(at) {
                self.max_ts = Some(self.max_ts.map_or(stamp, |prev| prev.max(stamp)));
            }
        }
    }

    pub(super) fn finish(mut self) -> Result<Option<u64>> {
        if !self.identity {
            return Err(UNSUPPORTED);
        }
        let mut seen_ids = HashSet::new();
        for event in self.pending_events {
            let mirrored = if event.id.is_empty() {
                self.response_text
                    .get_mut(&(event.segment, event.text))
                    .is_some_and(|count| {
                        if *count == 0 {
                            return false;
                        }
                        *count -= 1;
                        true
                    })
            } else {
                self.response_ids.contains(&event.id) || !seen_ids.insert(event.id)
            };
            if !mirrored {
                if let Some(stamp) = event.stamp {
                    self.max_ts = Some(self.max_ts.map_or(stamp, |prev| prev.max(stamp)));
                }
            }
        }
        Ok(self.max_ts)
    }
}

/// Strict, zero-allocation prefix cursor over a JSONL line.
/// Any escape sequence, unexpected syntax, or non-scalar before `"type"` returns `None`,
/// causing the caller to fall back to `serde_json::from_slice`.
struct JsonPrefix<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> JsonPrefix<'a> {
    fn new(line: &'a [u8]) -> Self {
        Self {
            bytes: &line[..line.len().min(1024)],
            pos: 0,
        }
    }

    fn skip_ws(&mut self) {
        while self
            .bytes
            .get(self.pos)
            .is_some_and(|b| matches!(b, b' ' | b'\t' | b'\r' | b'\n'))
        {
            self.pos += 1;
        }
    }

    fn consume_byte(&mut self, expected: u8) -> bool {
        self.skip_ws();
        if self.bytes.get(self.pos) == Some(&expected) {
            self.pos += 1;
            true
        } else {
            false
        }
    }

    fn read_plain_string(&mut self) -> Option<&'a str> {
        self.skip_ws();
        if self.bytes.get(self.pos) != Some(&b'"') {
            return None;
        }
        self.pos += 1;
        let start = self.pos;
        while let Some(&b) = self.bytes.get(self.pos) {
            if b == b'"' {
                let s = std::str::from_utf8(&self.bytes[start..self.pos]).ok()?;
                self.pos += 1;
                return Some(s);
            }
            if b == b'\\' || b < 0x20 {
                return None;
            }
            self.pos += 1;
        }
        None
    }

    fn skip_plain_scalar(&mut self) -> bool {
        self.skip_ws();
        let Some(&b) = self.bytes.get(self.pos) else {
            return false;
        };
        match b {
            b'"' => self.read_plain_string().is_some(),
            b'-' | b'0'..=b'9' => {
                while self.bytes.get(self.pos).is_some_and(|c| {
                    c.is_ascii_digit() || matches!(c, b'-' | b'+' | b'.' | b'e' | b'E')
                }) {
                    self.pos += 1;
                }
                true
            }
            b't' if self.bytes[self.pos..].starts_with(b"true") => {
                self.pos += 4;
                true
            }
            b'f' if self.bytes[self.pos..].starts_with(b"false") => {
                self.pos += 5;
                true
            }
            b'n' if self.bytes[self.pos..].starts_with(b"null") => {
                self.pos += 4;
                true
            }
            _ => false,
        }
    }
}

/// Returns `true` only when the record's top-level/payload type is positively identified
/// as one that cannot affect Codex identity, rollback state, or conversation activity time.
pub(super) fn can_skip_codex_line(line: &[u8], seen_user: bool) -> bool {
    let mut cur = JsonPrefix::new(line);
    if !cur.consume_byte(b'{') {
        return false;
    }
    let mut record_type: Option<&str> = None;
    for _ in 0..8 {
        let Some(key) = cur.read_plain_string() else {
            return false;
        };
        if !cur.consume_byte(b':') {
            return false;
        }
        match key {
            "type" => {
                let Some(val) = cur.read_plain_string() else {
                    return false;
                };
                match val {
                    "turn_context"
                    | "world_state"
                    | "token_usage_record"
                    | "inter_agent_communication_metadata" => return true,
                    "compacted" if seen_user => return true,
                    "session_meta" | "compacted" => return false,
                    "response_item" | "event_msg" => record_type = Some(val),
                    _ => return false,
                }
            }
            "payload" => {
                let Some(kind) = record_type else {
                    return false;
                };
                if !cur.consume_byte(b'{') {
                    return false;
                }
                let mut payload_type: Option<&str> = None;
                for _ in 0..8 {
                    let Some(pkey) = cur.read_plain_string() else {
                        return false;
                    };
                    if !cur.consume_byte(b':') {
                        return false;
                    }
                    match pkey {
                        "type" => {
                            let Some(pval) = cur.read_plain_string() else {
                                return false;
                            };
                            match kind {
                                "response_item" => return pval != "message",
                                "event_msg" => match pval {
                                    "agent_message" | "thread_rolled_back" => return false,
                                    "item_completed" => payload_type = Some("item_completed"),
                                    _ => return true,
                                },
                                _ => return false,
                            }
                        }
                        "item" if kind == "event_msg" && payload_type == Some("item_completed") => {
                            if !cur.consume_byte(b'{') {
                                return false;
                            }
                            for _ in 0..8 {
                                let Some(ikey) = cur.read_plain_string() else {
                                    return false;
                                };
                                if !cur.consume_byte(b':') {
                                    return false;
                                }
                                if ikey == "type" {
                                    let Some(ival) = cur.read_plain_string() else {
                                        return false;
                                    };
                                    return ival != "AgentMessage";
                                }
                                if !cur.skip_plain_scalar() || !cur.consume_byte(b',') {
                                    return false;
                                }
                            }
                            return false;
                        }
                        _ => {
                            if !cur.skip_plain_scalar() {
                                return false;
                            }
                        }
                    }
                    if !cur.consume_byte(b',') {
                        return false;
                    }
                }
                return false;
            }
            _ => {
                if !cur.skip_plain_scalar() {
                    return false;
                }
            }
        }
        if !cur.consume_byte(b',') {
            return false;
        }
    }
    false
}

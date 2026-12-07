use super::*;
use crate::session_manager::providers::{workbuddy, zcode};
use rusqlite::{params, Connection, OptionalExtension};
use std::io::{Seek, SeekFrom};

const ROW_LIMIT: usize = 5000;
const LOG_TAIL: usize = 2 * 1024 * 1024;

pub(super) fn paths(agent: Agent) -> &'static [&'static str] {
    match agent {
        Agent::Hermes => &["state.db"],
        Agent::Zcode => &["tasks-index.sqlite"],
        Agent::Workbuddy | Agent::WorkbuddyAi => &["workbuddy.db"],
        Agent::T3code => &["statev2.sqlite", "state.sqlite"],
        _ => &[],
    }
}

pub(super) fn is_index(agent: Agent, path: &Path) -> bool {
    paths(agent).iter().any(|name| path == Path::new(name))
}

fn db(root: &Path, home: &Dir, path: &Path) -> Result<metadata_db::Database> {
    let meta = checked(home, path)?;
    let name = path.to_str().ok_or(STALE)?;
    for suffix in ["-wal", "-journal"] {
        let side = PathBuf::from(format!("{name}{suffix}"));
        match home.symlink_metadata(&side) {
            Ok(m) if !m.is_file() => return Err(STALE),
            Ok(m)
                if m.len() > 0
                    && (meta.len() > 128 * 1024 * 1024 || m.len() > 64 * 1024 * 1024) =>
            {
                return Err("sessionHistory.limit")
            }
            Err(e) if e.kind() != ErrorKind::NotFound => return Err(FAILED),
            _ => (),
        }
    }
    metadata_db::Database::open(&root.join(path))
}

fn schema(conn: &Connection, table: &str) -> Result<HashSet<String>> {
    let mut stmt = conn
        .prepare("SELECT name FROM pragma_table_info(?1)")
        .map_err(|_| UNSUPPORTED)?;
    let cols = stmt
        .query_map([table], |r| r.get(0))
        .map_err(|_| UNSUPPORTED)?;
    cols.collect::<std::result::Result<_, _>>()
        .map_err(|_| UNSUPPORTED)
}

fn sql(agent: Agent, conn: &Connection) -> Result<String> {
    let query = match agent {
        Agent::Zcode => format!(
            "SELECT session_id AS id, title, NULL AS cwd, NULL AS updated, model FROM ({})",
            zcode::local_task_titles(schema(conn, "tasks")?.contains("model"))
        ),
        Agent::Workbuddy | Agent::WorkbuddyAi => format!(
            "SELECT id, title, NULL AS cwd, NULL AS updated, model FROM ({})",
            workbuddy::session_titles(schema(conn, "sessions")?.contains("model"))
        ),
        Agent::Hermes => {
            let columns = schema(conn, "sessions")?;
            if !columns.contains("id") {
                return Err(UNSUPPORTED);
            }
            let col = |choices: &[&'static str]| {
                choices
                    .iter()
                    .copied()
                    .find(|name| columns.contains(*name))
                    .unwrap_or("NULL")
            };
            format!(
                "SELECT id, {} AS title, {} AS cwd, {} AS updated, {} AS model FROM sessions",
                col(&["title"]),
                col(&["cwd", "directory"]),
                col(&["ended_at", "updated_at", "started_at", "created_at"]),
                col(&["model"])
            )
        }
        Agent::T3code => t3_threads(conn)?,
        _ => return Err(UNSUPPORTED),
    };
    Ok(format!(
        "SELECT id,substr(title,1,160),substr(cwd,1,8192),CAST(updated AS TEXT), CASE WHEN typeof(model)='text' AND length(model)<=4096 THEN model END FROM ({query})
        WHERE length(id) BETWEEN 1 AND 256 AND (?1 IS NULL OR id=?1)
        ORDER BY updated DESC,id LIMIT ?2"
    ))
}

const T3_V2: &str = "orchestration_v2_projection_threads";

fn t3_threads(conn: &Connection) -> Result<String> {
    let mut queries = Vec::new();
    let modern = schema(conn, T3_V2)?.contains("payload_json");
    if modern {
        let mut model = "CASE WHEN json_valid(payload_json) THEN json_extract(payload_json,'$.modelSelection.model') END".to_owned();
        if schema(conn, "orchestration_v2_projection_provider_sessions")?.contains("model") {
            model = format!("COALESCE((SELECT p.model FROM orchestration_v2_projection_provider_sessions p WHERE p.thread_id=t.thread_id AND p.model IS NOT NULL AND p.model<>'' ORDER BY p.updated_at DESC LIMIT 1),{model})");
        }
        queries.push(format!("SELECT thread_id AS id,title,NULL AS cwd,updated_at AS updated,{model} AS model FROM {T3_V2} t WHERE deleted_at IS NULL"));
    }
    let columns = schema(conn, "projection_threads")?;
    if columns.contains("thread_id") {
        let model = if columns.contains("model_selection_json") {
            "CASE WHEN json_valid(model_selection_json) THEN json_extract(model_selection_json,'$.model') END"
        } else if columns.contains("model") {
            "model"
        } else {
            "NULL"
        };
        let mut query = format!("SELECT thread_id AS id,title,NULL AS cwd,updated_at AS updated,{model} AS model FROM projection_threads t WHERE 1=1");
        if columns.contains("deleted_at") {
            query.push_str(" AND deleted_at IS NULL");
        }
        if modern {
            query.push_str(" AND NOT EXISTS (SELECT 1 FROM orchestration_v2_projection_threads n WHERE n.thread_id=t.thread_id)");
        }
        queries.push(query);
    }
    if queries.is_empty() {
        return Err(UNSUPPORTED);
    }
    Ok(queries.join(" UNION ALL "))
}

pub(in crate::session_manager::history) fn workbuddy_credits<'a>(
    agent: Agent,
    root: &Path,
    home: &Dir,
    rows: impl Iterator<Item = &'a mut Row>,
) {
    use rust_decimal::Decimal;
    let Some(path) = paths(agent).first() else {
        return;
    };
    let Ok(database) = db(root, home, Path::new(path)) else {
        return;
    };
    let Ok(mut stmt) = database.conn.prepare(
        "SELECT credit_json FROM session_usage WHERE session_id = ?1 AND length(CAST(credit_json AS BLOB)) BETWEEN 2 AND 65536"
    ) else { return };
    for row in rows {
        let Ok(raw) = stmt.query_row([&row.native_id], |r| r.get::<_, String>(0)) else {
            continue;
        };
        let Ok(Value::Object(parts)) = serde_json::from_str(&raw) else {
            continue;
        };
        if parts.is_empty() {
            continue;
        }
        let total = parts.values().try_fold(Decimal::ZERO, |sum, part| {
            let value = Decimal::try_from(part.as_number()?.to_string().as_str()).ok()?;
            if value < Decimal::ZERO {
                return None;
            }
            sum.checked_add(value)
        });
        if let Some(n) = total {
            row.cost_credits = Some(n.normalize().to_string());
        }
    }
}

fn seconds(value: &str) -> Option<u64> {
    if let Ok(n) = value.parse::<u64>() {
        return Some(if n >= 1_000_000_000_000 { n / 1000 } else { n });
    }
    chrono::DateTime::parse_from_rfc3339(value)
        .ok()?
        .timestamp()
        .try_into()
        .ok()
}

type Fields = (
    String,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
);
fn fields(row: &rusqlite::Row<'_>) -> rusqlite::Result<Fields> {
    Ok((
        row.get(0)?,
        row.get(1)?,
        row.get(2)?,
        row.get(3)?,
        row.get(4)?,
    ))
}

pub(super) fn rows(
    agent: Agent,
    root: &Path,
    home: &Dir,
    path: &Path,
    modified: u64,
    files: &mut Vec<(PathBuf, u64)>,
) -> Result<(Vec<FileEntry>, bool)> {
    let db = db(root, home, path)?;
    if matches!(agent, Agent::Workbuddy | Agent::WorkbuddyAi) && !files.is_empty() {
        // Native deletion can leave the project JSONL in place. Check the discovered IDs
        // against the same snapshot used for titles before opening any such transcripts.
        let ids: Vec<_> = files
            .iter()
            .filter_map(|(p, _)| compression::logical(p).file_stem()?.to_str())
            .collect();
        let mut deleted = db.conn.prepare(
            "SELECT id FROM sessions WHERE deleted_at IS NOT NULL AND id IN (SELECT value FROM json_each(?1))"
        ).map_err(|_| UNSUPPORTED)?;
        let deleted = deleted
            .query_map([serde_json::to_string(&ids).map_err(|_| FAILED)?], |r| {
                r.get(0)
            })
            .map_err(|_| UNSUPPORTED)?
            .collect::<rusqlite::Result<HashSet<String>>>()
            .map_err(|_| UNSUPPORTED)?;
        files.retain(|(p, _)| {
            compression::logical(p)
                .file_stem()
                .and_then(|s| s.to_str())
                .is_some_and(|id| !deleted.contains(id))
        });
    }
    let mut stmt = db
        .conn
        .prepare(&sql(agent, &db.conn)?)
        .map_err(|_| UNSUPPORTED)?;
    let mapped = stmt
        .query_map(params![Option::<String>::None, ROW_LIMIT + 1], fields)
        .map_err(|_| UNSUPPORTED)?;
    let mut rows = Vec::new();
    for row in mapped {
        let (id, title, cwd, updated, model) = row.map_err(|_| UNSUPPORTED)?;
        if rows.len() == ROW_LIMIT {
            return Ok((rows, true));
        }
        if valid_id(&id) {
            let time = updated.as_deref().and_then(seconds).unwrap_or(modified);
            let mut file = entry(agent, root, id, path.to_owned(), time);
            file.model = model;
            file.summary = Some((label(title.as_deref()), cwd));
            rows.push(file);
        }
    }
    Ok((rows, false))
}

pub(super) fn load(
    agent: Agent,
    root: &Path,
    home: &Dir,
    file: &FileEntry,
) -> Result<(native::Parsed, String)> {
    let db = db(root, home, &file.path)?;
    let (_, title, cwd, updated, _) = db
        .conn
        .query_row(&sql(agent, &db.conn)?, params![file.id, 1], fields)
        .optional()
        .map_err(|_| UNSUPPORTED)?
        .ok_or(STALE)?;
    let mut parsed = native::Parsed::empty(false, None);
    parsed.title = label(title.as_deref());
    parsed.cwd = cwd;
    let mut hash = Sha256::new();
    let meta =
        serde_json::to_vec(&(&file.id, &parsed.title, &parsed.cwd, updated)).map_err(|_| FAILED)?;
    hash.update(meta);
    let query = match agent {
        Agent::Hermes => Some(
            "SELECT role,substr(content,1,65536),CAST(created_at AS TEXT) FROM messages
             WHERE session_id=?1 AND role IN ('user','assistant') ORDER BY created_at,rowid LIMIT 4096"
        ),
        Agent::T3code if db.conn.query_row("SELECT EXISTS(SELECT 1 FROM orchestration_v2_projection_threads WHERE thread_id=?1)", [&file.id], |r| r.get(0)).unwrap_or(false) => Some(
            "SELECT role,substr(json_extract(payload_json,'$.text'),1,65536),CAST(created_at AS TEXT) FROM orchestration_v2_projection_messages
             WHERE thread_id=?1 AND role IN ('user','assistant') AND json_valid(payload_json) ORDER BY created_at,message_id LIMIT 4096"
        ),
        Agent::T3code => Some(
            "SELECT role,substr(text,1,65536),created_at FROM projection_thread_messages
             WHERE thread_id=?1 AND role IN ('user','assistant') ORDER BY created_at,message_id LIMIT 4096"
        ),
        _ => None,
    };
    if let Some(query) = query {
        // A supported index can exist without a message table. Keep that row metadata-only.
        if let Ok(mut stmt) = db.conn.prepare(query) {
            let mut rows = stmt.query([&file.id]).map_err(|_| UNSUPPORTED)?;
            let mut total = 0;
            while let Some(row) = rows.next().map_err(|_| UNSUPPORTED)? {
                let role: String = row.get(0).map_err(|_| UNSUPPORTED)?;
                let text: Option<String> = row.get(1).map_err(|_| UNSUPPORTED)?;
                let at: Option<String> = row.get(2).map_err(|_| UNSUPPORTED)?;
                let Some(text) = text.filter(|s| !s.trim().is_empty()) else {
                    continue;
                };
                total += text.len();
                if total > MAX_BYTES {
                    break;
                }
                let at = at.unwrap_or_default();
                for part in [&role, &text, &at] {
                    hash.update((part.len() as u64).to_be_bytes());
                    hash.update(part.as_bytes());
                }
                parsed.turns.push(Turn::text(&role, &text, &at));
            }
        }
    }
    Ok((parsed, format!("{:x}", hash.finalize())))
}

fn log_path(path: &Path) -> bool {
    let parts: Vec<_> = compression::logical(path)
        .components()
        .filter_map(|p| p.as_os_str().to_str())
        .collect();
    matches!(parts.as_slice(),[run,window,log] if chrono::NaiveDateTime::parse_from_str(run,"%Y%m%dT%H%M%S").is_ok()
        && window.strip_prefix("window").is_some_and(|s|!s.is_empty() && s.bytes().all(|b|b.is_ascii_digit())) && trae::renderer_log(log))
}

fn log_tail(home: &Dir, path: &Path, limit: usize, budget: &mut usize) -> Result<(Vec<u8>, bool)> {
    if compression::packed(path) {
        let available = MAX_BYTES.min(*budget);
        let read = bytes(home, path, available);
        *budget -= read.as_ref().map_or(available, |(decoded, _)| {
            decoded.len().max(1).min(available)
        });
        let (mut decoded, complete) = read?;
        if !complete {
            return Err(UNSUPPORTED);
        }
        let truncated = decoded.len() > limit;
        if truncated {
            let start = decoded.len() - limit;
            let skip = decoded[start..]
                .iter()
                .position(|byte| *byte == b'\n')
                .map_or(limit, |at| at + 1);
            decoded.drain(..start + skip);
        }
        return Ok((decoded, truncated));
    }
    let size = checked(home, path)?.len();
    let mut file = home.open(path).map_err(|_| STALE)?;
    let start = size.saturating_sub(limit as u64);
    file.seek(SeekFrom::Start(start)).map_err(|_| FAILED)?;
    let mut bytes = Vec::new();
    file.take(limit as u64)
        .read_to_end(&mut bytes)
        .map_err(|_| FAILED)?;
    if start > 0 {
        let end = bytes
            .iter()
            .position(|b| *b == b'\n')
            .map_or(bytes.len(), |n| n + 1);
        bytes.drain(..end);
    }
    *budget = budget.saturating_sub(if start > 0 { limit } else { bytes.len().max(1) });
    Ok((bytes, start > 0))
}

fn updates(bytes: &[u8]) -> impl Iterator<Item = trae::TitleUpdate> + '_ {
    bytes
        .split(|b| *b == b'\n')
        .filter(|l| l.len() <= 64 * 1024)
        .filter_map(|l| trae::title_update(std::str::from_utf8(l).ok()?))
        .filter(|u| valid_id(&u.chat_session_id))
}

fn log_model(line: &[u8]) -> Option<(String, i64, String)> {
    let (prefix, json) = std::str::from_utf8(line)
        .ok()?
        .split_once(" [MetadataHandler] received metadata ")?;
    let timestamp = prefix
        .strip_suffix(" [info] [ai-chat/v2]")
        .or_else(|| prefix.strip_suffix(" [info] [trae-chat-core]"))?;
    let time = chrono::DateTime::parse_from_rfc3339(timestamp)
        .ok()?
        .timestamp_millis();
    let event: Value = serde_json::from_str(json).ok()?;
    let id = event["session_id"].as_str()?;
    if event["message_type"] != "task" || event["sessionId"] != id || !valid_id(id) {
        return None;
    }
    let info = &event["user_message_context"]["model_info"];
    let model = ["model", "model_name", "model_id"]
        .iter()
        .find_map(|k| info[*k].as_str().and_then(usage::recorded_model))?;
    Some((id.to_owned(), time, model))
}

pub(super) fn logs(
    agent: Agent,
    root: &Path,
    home: &Dir,
    scan: &mut Scan,
    mut paths: Vec<(PathBuf, u64)>,
) -> Result<Vec<FileEntry>> {
    paths.sort_unstable_by(|(a, ta), (b, tb)| tb.cmp(ta).then_with(|| a.cmp(b)));
    let mut latest = HashMap::new();
    let mut models = HashMap::new();
    for (p, mtime) in paths {
        if !log_path(&p) {
            continue;
        }
        if scan.remaining == 0 {
            scan.partial = true;
            break;
        }
        let limit = LOG_TAIL.min(scan.remaining);
        let Ok((bytes, truncated)) = log_tail(home, &p, limit, &mut scan.remaining) else {
            scan.partial = true;
            continue;
        };
        scan.partial |= truncated;
        for (id, time, model) in bytes
            .split(|b| *b == b'\n')
            .filter(|line| line.len() <= 64 * 1024)
            .filter_map(log_model)
        {
            let current = models.entry(id).or_insert((i64::MIN, String::new()));
            if time >= current.0 {
                *current = (time, model);
            }
        }
        for event in updates(&bytes) {
            let item =
                latest
                    .entry(event.chat_session_id)
                    .or_insert((i64::MIN, None, p.clone(), mtime));
            if event.updated_at >= item.0 {
                *item = (
                    event.updated_at,
                    label(Some(&event.title)),
                    p.clone(),
                    mtime,
                );
            }
        }
    }
    Ok(latest
        .into_iter()
        .filter_map(|(id, (_, title, path, mtime))| {
            let title = title?;
            let model = models.remove(&id).map(|(_, model)| model);
            let mut row = entry(agent, root, id, path, mtime);
            row.model = model;
            row.summary = Some((Some(title), None));
            Some(row)
        })
        .collect())
}

pub(super) fn load_log(home: &Dir, file: &FileEntry) -> Result<(native::Parsed, String)> {
    if !log_path(&file.path) {
        return Err(STALE);
    }
    let mut budget = MAX_BYTES;
    let (buf, _) = log_tail(home, &file.path, LOG_TAIL, &mut budget)?;
    let event = updates(&buf)
        .filter(|u| u.chat_session_id == file.id)
        .max_by_key(|u| u.updated_at)
        .ok_or(STALE)?;
    let mut parsed = native::Parsed::empty(false, None);
    parsed.title = label(Some(&event.title));
    if parsed.title.is_none() {
        return Err(STALE);
    }
    let revision = digest(
        &serde_json::to_vec(&(file.id.as_str(), &parsed.title, event.updated_at))
            .map_err(|_| FAILED)?,
    );
    Ok((parsed, revision))
}

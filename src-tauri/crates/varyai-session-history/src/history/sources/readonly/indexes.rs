use super::*;
use crate::session_manager::providers::zcode;
use rusqlite::{params, Connection, OptionalExtension};
use std::io::{Seek, SeekFrom};

mod t3_steps;
mod zcode_transcript;

pub(in crate::history) fn zcode_usage<'a>(
    root: &Path,
    home: &Dir,
    rows: impl Iterator<Item = &'a mut Row>,
) {
    let Ok(index) = db(root, home, Path::new("tasks-index.sqlite")) else {
        return;
    };
    let Some((base, path)) = zcode::transcript_store(root) else {
        return;
    };
    let Ok(source) = store(base) else { return };
    let Ok(transcripts) = db(base, &source, path) else {
        return;
    };
    let Ok(local) = zcode::local_tasks(&index.conn) else {
        return;
    };
    let Ok(mut task) = index.conn.prepare(&format!(
        "SELECT task_id FROM ({local}) WHERE session_id=?1"
    )) else {
        return;
    };
    let Ok(mut messages) = transcripts.conn.prepare("SELECT m.id,json_extract(m.data,'$.modelId'),json_extract(m.data,'$.tokens') FROM message m JOIN session s ON s.id=m.session_id WHERE s.id=?1 AND s.time_deleted IS NULL AND length(m.data)<=65536 AND json_valid(m.data) AND json_extract(m.data,'$.role')='assistant' LIMIT 60001") else { return };
    for row in rows {
        let Ok(id) = task.query_row([&row.native_id], |r| r.get::<_, String>(0)) else {
            continue;
        };
        let Ok(mut records) = messages.query([id]) else {
            continue;
        };
        let mut tally = standard_usage::Tally::default();
        let result = (|| -> Option<()> {
            let mut count = 0;
            while let Some(record) = records.next().ok()? {
                count += 1;
                if count > 60000 {
                    return None;
                }
                let id: String = record.get(0).ok()?;
                let counts: Option<String> = record.get(2).ok()?;
                let Some(counts) = counts else { continue };
                let counts: Value = serde_json::from_str(&counts).ok()?;
                let model: String = record.get(1).ok()?;
                let number = |path| -> Option<u32> {
                    match counts.pointer(path) {
                        Some(v) => u32::try_from(v.as_u64()?).ok(),
                        None => Some(0),
                    }
                };
                tally.add(
                    &model,
                    Some(&id),
                    varyai_backend::proxy::usage::TokenUsage {
                        input_tokens: number("/input")?,
                        output_tokens: number("/output")?.checked_add(number("/reasoning")?)?,
                        cache_read_tokens: number("/cache/read")?,
                        cache_creation_tokens: number("/cache/write")?,
                        ..Default::default()
                    },
                )?;
            }
            Some(())
        })();
        if result.is_some() {
            row.native_usage = tally.totals;
        }
    }
}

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

pub(super) const OPENCLAW_STORE: &[&str] = &["agents", "*", "agent", "openclaw-agent.sqlite"];

pub(super) fn is_index(agent: Agent, path: &Path) -> bool {
    if agent == Agent::Openclaw {
        return path
            .file_name()
            .is_some_and(|n| n == "openclaw-agent.sqlite")
            && pattern_matches(OPENCLAW_STORE, path);
    }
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
            "SELECT session_id AS id, title, cwd, updated, model FROM ({})",
            zcode::local_tasks(conn).map_err(|_| UNSUPPORTED)?
        ),
        Agent::Workbuddy | Agent::WorkbuddyAi => {
            let columns = schema(conn, "sessions")?;
            let date = |column| {
                if columns.contains(column) {
                    format!("CASE WHEN trim({column}) <> '' AND trim({column}) NOT GLOB '*[^0-9]*' THEN
                        CASE WHEN CAST({column} AS INTEGER) >= 1000000000000 THEN CAST({column} AS INTEGER)/1000
                             WHEN CAST({column} AS INTEGER) > 0 THEN CAST({column} AS INTEGER) END
                        WHEN {column} GLOB '????-??-??T*' AND unixepoch({column}) > 0 THEN unixepoch({column}) END")
                } else {
                    "NULL".to_owned()
                }
            };
            let model = if columns.contains("model") { "model" } else { "NULL" };
            format!(
                "SELECT id, COALESCE(NULLIF(TRIM(custom_title), ''), NULLIF(TRIM(title), '')) AS title,
                        NULL AS cwd, COALESCE({}, {}) AS updated, {model} AS model
                 FROM sessions WHERE deleted_at IS NULL OR deleted_at < 0",
                date("last_activity_at"), date("created_at"),
            )
        }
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
            let dates = ["last_activity_at","ended_at", "updated_at", "started_at", "created_at"]
                .into_iter()
                .filter(|name| columns.contains(*name))
                .collect::<Vec<_>>();
            let updated = match dates.as_slice() {
                [] => "NULL".to_owned(),
                [only] => only.to_string(),
                _ => format!("COALESCE({})", dates.join(",")),
            };
            format!(
                "SELECT id, {} AS title, {} AS cwd, {} AS updated, {} AS model FROM sessions",
                col(&["title"]),
                col(&["cwd", "directory"]),
                updated,
                col(&["model"])
            )
        }
        Agent::Openclaw => "SELECT w.session_id AS id, COALESCE(NULLIF(n.label,''),NULLIF(n.display_name,''),NULLIF(w.display_name,''),n.session_key) AS title,
            NULL AS cwd, n.updated_at AS updated, w.model FROM session_nodes n
            JOIN session_windows w ON w.session_id=n.current_session_id WHERE n.archived_at IS NULL
            AND n.session_key NOT GLOB 'agent:*:internal-session-effects:*'".to_owned(),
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
    let v2 = schema(conn, T3_V2)?;
    let modern = v2.contains("payload_json");
    let projects = schema(conn, "projection_projects")?;
    let workspace = |columns: &HashSet<String>| {
        if columns.contains("project_id")
            && projects.contains("project_id")
            && projects.contains("workspace_root")
        {
            "(SELECT p.workspace_root FROM projection_projects p WHERE p.project_id=t.project_id)"
        } else {
            "NULL"
        }
    };
    if modern {
        let root = workspace(&v2);
        let cwd = format!("CASE WHEN json_valid(t.payload_json) THEN COALESCE(NULLIF(json_extract(t.payload_json,'$.worktreePath'),''),{root}) END");
        let mut model = "CASE WHEN json_valid(payload_json) THEN json_extract(payload_json,'$.modelSelection.model') END".to_owned();
        if schema(conn, "orchestration_v2_projection_provider_sessions")?.contains("model") {
            model = format!("COALESCE((SELECT p.model FROM orchestration_v2_projection_provider_sessions p WHERE p.thread_id=t.thread_id AND p.model IS NOT NULL AND p.model<>'' ORDER BY p.updated_at DESC LIMIT 1),{model})");
        }
        queries.push(format!("SELECT thread_id AS id,title,{cwd} AS cwd,updated_at AS updated,{model} AS model FROM {T3_V2} t WHERE deleted_at IS NULL"));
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
        let root = workspace(&columns);
        let cwd = if columns.contains("worktree_path") {
            format!("COALESCE(NULLIF(t.worktree_path,''),{root})")
        } else {
            root.to_owned()
        };
        let mut query = format!("SELECT thread_id AS id,title,{cwd} AS cwd,updated_at AS updated,{model} AS model FROM projection_threads t WHERE 1=1");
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

fn t3_v2_native_thread_ids(conn: &Connection, thread: &str) -> Vec<String> {
    const TABLE: &str = "orchestration_v2_projection_provider_threads";
    let Ok(columns) = schema(conn, TABLE) else {
        return Vec::new();
    };
    if !columns.contains("thread_id") || !columns.contains("payload_json") {
        return Vec::new();
    }
    let mut order = Vec::new();
    if columns.contains("provider_thread_id")
        && schema(conn, T3_V2)
            .ok()
            .is_some_and(|cols| cols.contains("active_provider_thread_id"))
    {
        order.push(
            "CASE WHEN p.provider_thread_id = (SELECT t.active_provider_thread_id FROM orchestration_v2_projection_threads t WHERE t.thread_id = ?1) THEN 0 ELSE 1 END ASC",
        );
    }
    if columns.contains("updated_at") {
        order.push("p.updated_at DESC");
    }
    order.push("p.rowid DESC");
    let query = format!(
        "SELECT json_extract(p.payload_json,'$.nativeThreadRef.nativeId')
         FROM {TABLE} p
         WHERE p.thread_id=?1
           AND json_valid(p.payload_json)
           AND json_extract(p.payload_json,'$.appThreadId')=?1
           AND json_extract(p.payload_json,'$.nativeThreadRef.driver')='codex'
           AND json_extract(p.payload_json,'$.nativeThreadRef.strength')='strong'
           AND typeof(json_extract(p.payload_json,'$.nativeThreadRef.nativeId'))='text'
           AND NOT EXISTS (
               SELECT 1
               FROM {TABLE} other
               WHERE json_valid(other.payload_json)
                 AND (other.thread_id IS NULL OR other.thread_id<>?1
                      OR json_extract(other.payload_json,'$.appThreadId')<>?1)
                 AND json_extract(other.payload_json,'$.nativeThreadRef.driver')='codex'
                 AND json_extract(other.payload_json,'$.nativeThreadRef.nativeId') =
                     json_extract(p.payload_json,'$.nativeThreadRef.nativeId')
           )
         ORDER BY {}",
        order.join(", ")
    );
    let Ok(mut stmt) = conn.prepare(&query) else {
        return Vec::new();
    };
    let Ok(rows) = stmt.query_map([thread], |r| r.get::<_, String>(0)) else {
        return Vec::new();
    };
    let mut ids = Vec::new();
    for id in rows.flatten() {
        let trimmed = id.trim();
        if valid_id(trimmed) && !ids.iter().any(|existing| existing == trimmed) {
            ids.push(trimmed.to_owned());
            if ids.len() >= 64 {
                break;
            }
        }
    }
    ids
}

fn t3_legacy_native_thread_ids(conn: &Connection, thread: &str) -> Vec<String> {
    const TABLE: &str = "projection_thread_sessions";
    let Ok(columns) = schema(conn, TABLE) else {
        return Vec::new();
    };
    if !columns.contains("thread_id") || !columns.contains("provider_thread_id") {
        return Vec::new();
    }
    let has_name = columns.contains("provider_name");
    let has_instance = columns.contains("provider_instance_id");
    let driver_filter = match (has_name, has_instance) {
        (true, true) => {
            "(s.provider_name IN ('codex','varyai') OR s.provider_instance_id='varyai')"
        }
        (true, false) => "s.provider_name IN ('codex','varyai')",
        (false, true) => "s.provider_instance_id='varyai'",
        (false, false) => return Vec::new(),
    };
    let query = format!(
        "SELECT s.provider_thread_id
         FROM {TABLE} s
         WHERE s.thread_id=?1
           AND typeof(s.provider_thread_id)='text'
           AND s.provider_thread_id<>''
           AND {driver_filter}
           AND NOT EXISTS (
               SELECT 1
               FROM {TABLE} other
               WHERE other.thread_id<>?1
                 AND other.provider_thread_id=s.provider_thread_id
           )"
    );
    let Ok(mut stmt) = conn.prepare(&query) else {
        return Vec::new();
    };
    let Ok(rows) = stmt.query_map([thread], |r| r.get::<_, String>(0)) else {
        return Vec::new();
    };
    let mut ids = Vec::new();
    for id in rows.flatten() {
        let trimmed = id.trim();
        if valid_id(trimmed) && !ids.iter().any(|existing| existing == trimmed) {
            ids.push(trimmed.to_owned());
            if ids.len() >= 64 {
                break;
            }
        }
    }
    ids
}

pub(super) fn t3_native_thread_ids(conn: &Connection, thread: &str) -> Vec<String> {
    let ids = t3_v2_native_thread_ids(conn, thread);
    if !ids.is_empty() {
        return ids;
    }
    t3_legacy_native_thread_ids(conn, thread)
}

#[cfg(test)]
pub(super) fn t3_audit_scope(conn: &Connection, thread: &str) -> Option<String> {
    let ids = t3_native_thread_ids(conn, thread);
    if ids.len() != 1 {
        return None;
    }
    crate::history::redactions::session_id(Agent::T3code, &ids[0])
}

fn t3_codex_rollouts(home: &Dir, wanted: &HashSet<String>) -> HashMap<String, Option<PathBuf>> {
    let mut dirs = Vec::new();
    for sub in ["sessions", "archived_sessions"] {
        let rel = Path::new("varyai-codex").join(sub);
        let mut cursor = PathBuf::new();
        let mut valid_dir = true;
        for part in rel.components() {
            let Component::Normal(name) = part else {
                valid_dir = false;
                break;
            };
            cursor.push(name);
            match home.symlink_metadata(&cursor) {
                Ok(meta) if !meta.is_symlink() && meta.is_dir() => (),
                _ => {
                    valid_dir = false;
                    break;
                }
            }
        }
        if valid_dir {
            dirs.push((rel, 0usize));
        }
    }
    let mut matches: HashMap<String, Vec<PathBuf>> = HashMap::new();
    let mut visited = 0usize;
    while let Some((dir, depth)) = dirs.pop() {
        let Ok(entries) = home.read_dir(&dir) else {
            continue;
        };
        for entry in entries {
            visited += 1;
            if visited > MAX_VISITS {
                return HashMap::new();
            }
            let Ok(entry) = entry else { continue };
            let Ok(ty) = entry.file_type() else { continue };
            let path = dir.join(entry.file_name());
            if ty.is_dir() {
                if depth < 3
                    && entry
                        .file_name()
                        .to_str()
                        .is_some_and(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()))
                {
                    dirs.push((path, depth + 1));
                }
                continue;
            }
            if !ty.is_file() {
                continue;
            }
            let Some(name) = path.file_name().and_then(|s| s.to_str()) else {
                continue;
            };
            let Some(stem) = compression::logical(Path::new(name))
                .to_str()
                .and_then(|s| s.strip_suffix(".jsonl"))
            else {
                continue;
            };
            if !stem.starts_with("rollout-") {
                continue;
            }
            let id = stem.get(stem.len().saturating_sub(36)..).unwrap_or("");
            if canonical_id(id) && wanted.contains(id) && checked(home, &path).is_ok() {
                matches.entry(id.to_owned()).or_default().push(path);
            }
        }
    }
    matches
        .into_iter()
        .map(|(id, mut paths)| {
            compression::prefer_plain(&mut paths, |p| p);
            let unique = (paths.len() == 1).then(|| paths.remove(0));
            (id, unique)
        })
        .collect()
}

pub(in crate::history) fn t3_metadata<'a>(
    root: &Path,
    home: &Dir,
    rows: impl Iterator<Item = &'a mut Row>,
    budget: &mut usize,
) {
    let mut rows: Vec<&mut Row> = rows.collect();
    if rows.is_empty() {
        return;
    }
    for name in paths(Agent::T3code) {
        if rows.iter().all(|row| !row.gateway_session_ids.is_empty()) {
            break;
        }
        let Ok(database) = db(root, home, Path::new(name)) else {
            continue;
        };
        for row in &mut rows {
            if !row.gateway_session_ids.is_empty() {
                continue;
            }
            let ids = t3_native_thread_ids(&database.conn, &row.native_id);
            if ids.len() == 1 {
                row.hermes_audit_scope =
                    crate::history::redactions::session_id(Agent::T3code, &ids[0]);
            }
            row.gateway_session_ids = ids;
        }
    }
    let wanted: HashSet<String> = rows
        .iter()
        .flat_map(|row| row.gateway_session_ids.iter())
        .filter(|id| canonical_id(id))
        .cloned()
        .collect();
    if wanted.is_empty() {
        return;
    }
    let rollouts = t3_codex_rollouts(home, &wanted);
    if rollouts.is_empty() {
        return;
    }
    for row in rows {
        if row.gateway_session_ids.is_empty() {
            continue;
        }
        let mut combined = Vec::new();
        let mut fallback_total = 0u64;
        let mut complete = true;
        for id in &row.gateway_session_ids {
            let Some(Some(path)) = rollouts.get(id) else {
                complete = false;
                break;
            };
            let entry = FileEntry {
                codex_pages: Vec::new(),
                id: id.clone(),
                path: path.clone(),
                key: String::new(),
                modified: 0,
                model: None,
                archived: false,
                summary: None,
            };
            let Some(codex_usage) = usage::codex_journal(home, &entry, &[], false, budget) else {
                complete = false;
                break;
            };
            if let Some(total) = codex_usage.total_tokens {
                fallback_total = fallback_total.saturating_add(total);
            }
            combined.extend(codex_usage.events);
        }
        if complete && !combined.is_empty() {
            if let Some(totals) = usage::sum_events(&combined) {
                row.native_usage = totals;
                row.native_usage_events = Some(combined);
            }
        } else if complete && fallback_total > 0 {
            row.native_total_tokens = Some(fallback_total);
        }
    }
}

pub(in crate::history) fn workbuddy_credits<'a>(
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

fn hermes_scope_sql(conn: &Connection, single: bool) -> Option<String> {
    let columns = schema(conn, "sessions").ok()?;
    if ![
        "id",
        "source",
        "session_key",
        "chat_id",
        "parent_session_id",
    ]
    .iter()
    .all(|col| columns.contains(*col))
    {
        return None;
    }
    // Current Hermes persists the source used by declared_conversation_scope. Legacy
    // schemas predate created_source and used CLI affinity for the local transport.
    let source = if columns.contains("created_source") {
        "s.source"
    } else {
        "'cli'"
    };
    let has_generations = !schema(conn, "conversation_generations")
        .unwrap_or_default()
        .is_empty();
    let (join, generation) = if has_generations {
        (
            format!("LEFT JOIN conversation_generations g ON g.source={source} AND g.session_key=s.session_key"),
            "COALESCE(g.generation,0)",
        )
    } else {
        (String::new(), "0")
    };
    let filter = if single { "s.id=?1 AND " } else { "" };
    Some(format!(
        "SELECT s.id, s.session_key, {generation}, {source} FROM sessions s
         {join}
         WHERE {filter}s.source='local' AND s.parent_session_id IS NULL AND s.chat_id=s.id
           AND length(s.session_key)<=1024 AND s.session_key LIKE 'agent:%'
           AND substr(s.session_key,-length(':local:dm:'||s.id))=':local:dm:'||s.id
           AND NOT EXISTS (SELECT 1 FROM sessions sibling WHERE sibling.session_key=s.session_key AND sibling.id<>s.id)"
    ))
}

fn hermes_scope_id(source: &str, key: &str, generation: i64) -> String {
    let boundary = if generation > 0 {
        generation.to_string()
    } else {
        String::new()
    };
    let hash = digest(format!("{source}|{key}|{boundary}").as_bytes());
    format!("hermes_gwk_{}", &hash[..24])
}

pub(crate) fn hermes_audit_scopes(root: &Path, home: &Dir) -> HashMap<String, String> {
    let Ok(database) = db(root, home, Path::new("state.db")) else {
        return HashMap::new();
    };
    let Some(query) = hermes_scope_sql(&database.conn, false) else {
        return HashMap::new();
    };
    let Ok(mut stmt) = database.conn.prepare(&query) else {
        return HashMap::new();
    };
    let mut scopes = HashMap::new();
    if let Ok(mut rows) = stmt.query([]) {
        while let Ok(Some(row)) = rows.next() {
            let (Ok(id), Ok(key), Ok(generation), Ok(source)) = (
                row.get::<_, String>(0),
                row.get::<_, String>(1),
                row.get::<_, i64>(2),
                row.get::<_, String>(3),
            ) else {
                continue;
            };
            scopes.insert(id, hermes_scope_id(&source, &key, generation));
        }
    }
    scopes
}

pub(in crate::history) fn bump_hermes_recent_activity(
    root: &Path,
    home: &Dir,
    rows: &mut [FileEntry],
    since: u64,
) {
    if since == 0 || rows.is_empty() {
        return;
    }
    let Ok(database) = db(root, home, Path::new("state.db")) else {
        return;
    };
    let Ok(columns) = schema(&database.conn, "messages") else {
        return;
    };
    let Some(time) = ["timestamp", "created_at"]
        .into_iter()
        .find(|col| columns.contains(*col))
    else {
        return;
    };
    let active = if columns.contains("active") {
        " AND active=1"
    } else {
        ""
    };
    let Ok(mut stmt) = database.conn.prepare(&format!(
        "SELECT session_id, CAST({time} AS TEXT) FROM messages
         WHERE role='user'{active} AND {time} IS NOT NULL
         ORDER BY rowid DESC LIMIT 512"
    )) else {
        return;
    };
    let mut recent = HashMap::<String, u64>::new();
    if let Ok(mut records) = stmt.query([]) {
        while let Ok(Some(record)) = records.next() {
            let (Ok(id), Ok(raw)) = (record.get::<_, String>(0), record.get::<_, String>(1)) else {
                continue;
            };
            if let Some(ts) = seconds(&raw).filter(|ts| *ts >= since) {
                recent
                    .entry(id)
                    .and_modify(|cur| *cur = (*cur).max(ts))
                    .or_insert(ts);
            }
        }
    }
    for row in rows.iter_mut().filter(|r| r.path == Path::new("state.db")) {
        if let Some(&ts) = recent.get(&row.id) {
            row.modified = row.modified.max(ts);
        }
    }
}

pub(in crate::history) fn hermes_metadata<'a>(
    root: &Path,
    home: &Dir,
    rows: impl Iterator<Item = &'a mut Row>,
) {
    use rust_decimal::Decimal;
    let Ok(db) = db(root, home, Path::new("state.db")) else {
        return;
    };
    let Ok(columns) = schema(&db.conn, "sessions") else {
        return;
    };
    let actual_expr = if columns.contains("actual_cost_usd") {
        "CAST(actual_cost_usd AS TEXT)"
    } else {
        "NULL"
    };
    let estimated_expr = if columns.contains("estimated_cost_usd") {
        if columns.contains("cost_status") {
            "CAST(CASE WHEN cost_status = 'estimated' OR estimated_cost_usd > 0 THEN estimated_cost_usd END AS TEXT)"
        } else {
            "CAST(estimated_cost_usd AS TEXT)"
        }
    } else {
        "NULL"
    };
    let Ok(mut stmt) = db.conn.prepare(&format!(
        "SELECT {actual_expr}, {estimated_expr} FROM sessions WHERE id=?1"
    )) else {
        return;
    };
    // Hermes records auxiliary calls separately and can receive unattributed cumulative updates.
    // Only price the main model rows when all four billable counters match the session total.
    let mut by_model = db.conn.prepare(
        "WITH main AS (
            SELECT model,input_tokens,output_tokens,cache_read_tokens,cache_write_tokens
            FROM session_model_usage WHERE session_id=?1 AND task=''
         ) SELECT * FROM main WHERE EXISTS (
            SELECT 1 FROM sessions s WHERE s.id=?1 AND
                (s.input_tokens,s.output_tokens,s.cache_read_tokens,s.cache_write_tokens) =
                (SELECT SUM(input_tokens),SUM(output_tokens),SUM(cache_read_tokens),SUM(cache_write_tokens)
                 FROM main HAVING COUNT(*)<=?2)
         )"
    ).ok();
    // Match the persisted source and conversation boundary. Only use a route owned by this
    // physical session. A fork or a shared chat key cannot identify a unique conversation.
    let mut scope = hermes_scope_sql(&db.conn, true).and_then(|q| db.conn.prepare(&q).ok());
    for row in rows {
        if let Some(stmt) = scope.as_mut() {
            row.hermes_audit_scope = stmt
                .query_row([&row.native_id], |r| {
                    let key: String = r.get(1)?;
                    let generation: i64 = r.get(2)?;
                    let source: String = r.get(3)?;
                    Ok(hermes_scope_id(&source, &key, generation))
                })
                .ok();
        }
        if let Ok((actual_val, estimated_val)) = stmt.query_row([&row.native_id], |r| {
            Ok((
                r.get::<_, Option<String>>(0)?,
                r.get::<_, Option<String>>(1)?,
            ))
        }) {
            if let Some(n) = actual_val
                .as_deref()
                .and_then(|value| value.parse::<Decimal>().ok())
                .filter(|n| *n >= Decimal::ZERO)
            {
                row.cost_usd = Some(n.normalize().to_string());
                row.cost_status = Some(if n.is_zero() {
                    usage::CostStatus::Free
                } else {
                    usage::CostStatus::Complete
                });
            } else if let Some(n) = estimated_val
                .as_deref()
                .and_then(|value| value.parse::<Decimal>().ok())
                .filter(|n| *n >= Decimal::ZERO)
            {
                row.cost_usd = Some(n.normalize().to_string());
                row.cost_status = Some(if n.is_zero() {
                    usage::CostStatus::Free
                } else {
                    usage::CostStatus::Estimated
                });
            }
        }
        if let Some(stmt) = by_model.as_mut() {
            if let Some(usage) = hermes_model_usage(stmt, &row.native_id) {
                row.native_usage = usage;
            }
        }
    }
}

fn hermes_model_usage(stmt: &mut rusqlite::Statement<'_>, id: &str) -> Option<usage::NativeUsage> {
    let mut rows = stmt.query(params![id, MAX_RECORDS]).ok()?;
    let mut tally = super::standard_usage::Tally::default();
    while let Some(row) = rows.next().ok()? {
        let model: String = row.get(0).ok()?;
        let tokens = varyai_backend::proxy::usage::TokenUsage {
            input_tokens: row.get(1).ok()?,
            output_tokens: row.get(2).ok()?,
            cache_read_tokens: row.get(3).ok()?,
            cache_creation_tokens: row.get(4).ok()?,
            ..Default::default()
        };
        tally.add(&model, None, tokens)?;
    }
    Some(tally.totals)
}

pub(in crate::history) fn seconds(value: &str) -> Option<u64> {
    if let Ok(n) = value
        .split_once('.')
        .filter(|(_, fraction)| {
            !fraction.is_empty() && fraction.bytes().all(|b| b.is_ascii_digit())
        })
        .map_or(value, |(whole, _)| whole)
        .parse::<u64>()
    {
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

// Official account selectors have a separate display name in ZCode's bundled public catalog.
fn zcode_official_names(home: &Dir) -> Option<HashMap<String, String>> {
    let mut scan = Scan::new();
    scan.walk(
        home,
        Path::new(""),
        &[
            "runtime",
            "provider",
            "*",
            "*",
            "endpoint-*",
            "zcode-builtin.json",
        ],
    )
    .ok()?;
    let (path, _) = scan.paths.iter().max_by_key(|(p, time)| (time, p))?;
    let (bytes, true) = bytes(home, path, 4 * 1024 * 1024).ok()? else {
        return None;
    };
    let catalog: Value = serde_json::from_slice(&bytes).ok()?;
    Some(
        catalog
            .pointer("/config/providerConfigRules/providerRules")?
            .as_array()?
            .iter()
            .filter_map(|rule| {
                Some((
                    rule["providerId"].as_str()?.to_string(),
                    usage::provider_name(rule["providerName"].as_str()?)?,
                ))
            })
            .collect(),
    )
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
    let archived = if matches!(agent, Agent::Workbuddy | Agent::WorkbuddyAi)
        && schema(&db.conn, "sessions")?.contains("status")
    {
        let mut stmt = db.conn.prepare("SELECT id FROM sessions WHERE status='archived' AND (deleted_at IS NULL OR deleted_at<0)").map_err(|_| UNSUPPORTED)?;
        let ids = stmt
            .query_map([], |row| row.get::<_, String>(0))
            .map_err(|_| UNSUPPORTED)?;
        ids.collect::<rusqlite::Result<HashSet<_>>>()
            .map_err(|_| UNSUPPORTED)?
    } else {
        HashSet::new()
    };
    if matches!(agent, Agent::Workbuddy | Agent::WorkbuddyAi) && !files.is_empty() {
        // Native deletion can leave the project JSONL in place. Check the discovered IDs
        // against the same snapshot used for titles before opening any such transcripts.
        let ids: Vec<_> = files
            .iter()
            .filter_map(|(p, _)| compression::logical(p).file_stem()?.to_str())
            .collect();
        let mut deleted = db.conn.prepare(
            "SELECT id FROM sessions WHERE deleted_at >= 0 AND id IN (SELECT value FROM json_each(?1))"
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
    let official = std::cell::OnceCell::new();
    // Opening the client can touch the shared index without changing any conversation.
    let fallback_time = if matches!(agent, Agent::Zcode | Agent::Workbuddy | Agent::WorkbuddyAi) {
        0
    } else {
        modified
    };
    let mut rows = Vec::new();
    for row in mapped {
        let (id, title, cwd, updated, model) = row.map_err(|_| UNSUPPORTED)?;
        if rows.len() == ROW_LIMIT {
            return Ok((rows, true));
        }
        if valid_id(&id) {
            let time = updated
                .as_deref()
                .and_then(seconds)
                .unwrap_or(fallback_time);
            let mut file = entry(agent, root, id, path.to_owned(), time);
            file.archived = archived.contains(&file.id);
            file.model = model.map(|model| {
                if agent == Agent::Zcode && model.starts_with("account:") {
                    if let Some((source, wire)) = model.split_once('/') {
                        let names = official.get_or_init(|| zcode_official_names(home));
                        if let (Some(provider), Some(name)) = (
                            names.as_ref().and_then(|map| map.get(source)),
                            usage::model_name(wire),
                        ) {
                            return format!("{name} · {provider}");
                        }
                    }
                }
                model
            });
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
    if agent == Agent::Zcode {
        zcode_transcript::load(root, &db.conn, &file.id, &mut parsed, &mut hash)?;
    }
    if agent == Agent::Openclaw {
        openclaw_messages(&db.conn, file, &mut parsed, &mut hash, None, MAX_BYTES)?;
    }
    let mut activity = if agent == Agent::T3code {
        t3_steps::Activity::read(&db.conn, &file.id)
    } else {
        None
    };
    let hermes_query;
    let mut hermes_steps = steps::Steps::default();
    let query = match agent {
        Agent::Hermes => {
            let columns = schema(&db.conn, "messages")?;
            let time = if columns.contains("timestamp") { "timestamp" } else { "created_at" };
            let active = if columns.contains("active") { " AND active=1" } else { "" };
            // A full role count remains valid even when the preview stops at its byte or row limit.
            let sessions = schema(&db.conn, "sessions")?;
            let parent = if sessions.contains("parent_session_id") { "AND s.parent_session_id IS NULL" } else { "" };
            parsed.native_prompt_count = if columns.is_empty() {
                None
            } else {
                db.conn.query_row(
                    &format!("SELECT (SELECT COUNT(*) FROM messages WHERE session_id=s.id AND role='user'{active})
                        FROM sessions s WHERE s.id=?1 {parent}"), [&file.id], |r| r.get(0),
                ).ok()
            };
            let tool_calls = if columns.contains("tool_calls") {
                "CASE WHEN length(CAST(tool_calls AS BLOB))<=262144 THEN tool_calls END"
            } else { "NULL" };
            let tool_columns = columns.contains("tool_call_id") && columns.contains("tool_name");
            let tools = if tool_columns { "OR (role='tool' AND tool_name='terminal')" } else { "" };
            let tool_id = if tool_columns { "tool_call_id" } else { "NULL" };
            hermes_query = format!("SELECT role,
                CASE WHEN role='tool' THEN CASE WHEN length(CAST(content AS BLOB))<=262144 THEN content END ELSE
                CASE WHEN substr(ltrim(content),1,1)='[' AND length(content)<={MAX_BYTES}
                     THEN content ELSE substr(content,1,65536) END END,
                CAST({time} AS TEXT), NULL, {tool_calls}, {tool_id} FROM messages
                WHERE session_id=?1 AND (role IN ('user','assistant') {tools}){active} ORDER BY {time},rowid LIMIT 4096");
            Some(hermes_query.as_str())
        }
        Agent::T3code if activity.is_some() => Some(t3_steps::MESSAGES),
        Agent::T3code if db.conn.query_row("SELECT EXISTS(SELECT 1 FROM orchestration_v2_projection_threads WHERE thread_id=?1)", [&file.id], |r| r.get(0)).unwrap_or(false) => Some(
            "SELECT role,substr(json_extract(payload_json,'$.text'),1,65536),CAST(created_at AS TEXT),
               CASE WHEN json_type(payload_json,'$.attachments')='array' AND length(payload_json)<=25165824
               THEN json_extract(payload_json,'$.attachments') END FROM orchestration_v2_projection_messages
             WHERE thread_id=?1 AND role IN ('user','assistant') AND json_valid(payload_json) ORDER BY created_at,message_id LIMIT 4096"
        ),
        Agent::T3code => Some(
            "SELECT role,substr(text,1,65536),created_at FROM projection_thread_messages
             WHERE thread_id=?1 AND role IN ('user','assistant') ORDER BY created_at,message_id LIMIT 4096"
        ),
        _ => None,
    };
    if agent == Agent::T3code {
        let modern = db.conn.query_row("SELECT EXISTS(SELECT 1 FROM orchestration_v2_projection_threads WHERE thread_id=?1)", [&file.id], |r| r.get::<_, bool>(0)).unwrap_or(false);
        // Count the full projection, independently of preview truncation. Invalid
        // payloads leave the count unknown rather than disappearing from it.
        let count = if modern {
            "SELECT CASE WHEN SUM(CASE WHEN json_valid(payload_json) THEN 0 ELSE 1 END)>0 THEN NULL ELSE COUNT(CASE WHEN role='user' THEN 1 END) END FROM orchestration_v2_projection_messages WHERE thread_id=?1"
        } else {
            "SELECT COUNT(*) FROM projection_thread_messages WHERE thread_id=?1 AND role='user'"
        };
        parsed.native_prompt_count = db
            .conn
            .query_row(count, [&file.id], |r| r.get::<_, Option<usize>>(0))
            .ok()
            .flatten();
    }
    if let Some(query) = query {
        // A supported index can exist without a message table. Keep that row metadata-only.
        if let Ok(mut stmt) = db.conn.prepare(query) {
            let mut rows = stmt.query([&file.id]).map_err(|_| UNSUPPORTED)?;
            let mut total = 0;
            while let Some(row) = rows.next().map_err(|_| UNSUPPORTED)? {
                let role: String = row.get(0).map_err(|_| UNSUPPORTED)?;
                let text: Option<String> = row.get(1).map_err(|_| UNSUPPORTED)?;
                let at: Option<String> = row.get(2).map_err(|_| UNSUPPORTED)?;
                let text = text.unwrap_or_default();
                if agent == Agent::Hermes {
                    if role == "user" {
                        hermes_steps.finish(&mut parsed);
                    } else if role == "assistant" {
                        let raw = row.get::<_, Option<String>>(4).ok().flatten();
                        if let Some(calls) =
                            raw.as_deref().and_then(|s| serde_json::from_str(s).ok())
                        {
                            files::hermes_calls(&mut hermes_steps, &calls);
                        }
                    } else if role == "tool" {
                        let id = row.get::<_, Option<String>>(5).ok().flatten();
                        let body = serde_json::from_str::<Value>(&text).ok();
                        let failed = body.as_ref().is_some_and(|v| {
                            v["exit_code"].as_i64().is_some_and(|code| code != 0)
                                || v["success"] == false
                        });
                        let output = body
                            .as_ref()
                            .and_then(|v| v["output"].as_str())
                            .unwrap_or(&text);
                        hermes_steps.terminal_result(
                            "terminal",
                            id.as_deref(),
                            failed,
                            &Value::String(output.into()),
                        );
                        continue;
                    }
                }
                let attachments: Option<String> = if row.as_ref().column_count() > 3 {
                    row.get(3).map_err(|_| UNSUPPORTED)?
                } else {
                    None
                };
                if text.trim().is_empty() && attachments.is_none() {
                    continue;
                }
                total += text.len() + attachments.as_ref().map_or(0, String::len);
                if total > MAX_BYTES {
                    break;
                }
                let at = at.unwrap_or_default();
                for part in [&role, &text, &at] {
                    hash.update((part.len() as u64).to_be_bytes());
                    hash.update(part.as_bytes());
                }
                // Hermes also stores multimodal message content as a JSON array.
                // Only unwrap recognized media; literal JSON replies are still text.
                if agent == Agent::Hermes && text.trim_start().starts_with('[') {
                    if let Ok(parts) = serde_json::from_str::<Value>(&text) {
                        if parts
                            .as_array()
                            .is_some_and(|a| a.iter().any(native::is_image_block))
                        {
                            let before = parsed.turns.len();
                            files::message(&mut parsed, Some(&role), &parts, Some(&at));
                            hermes_steps.attach(parsed.turns.get_mut(before));
                            continue;
                        }
                    }
                }
                let mut turn = Turn::text(&role, &text, &at);
                if let Some(raw) = attachments {
                    if let Ok(parts) = serde_json::from_str::<Value>(&raw) {
                        hash.update((raw.len() as u64).to_be_bytes());
                        hash.update(raw.as_bytes());
                        t3_images(&mut turn, &file.id, &parts);
                    }
                }
                if !turn.text.trim().is_empty()
                    || !turn.images.is_empty()
                    || !turn.attachments.is_empty()
                {
                    if let Some(activity) = &mut activity {
                        activity.project(&mut parsed, row, turn);
                    } else {
                        if agent == Agent::Hermes {
                            hermes_steps.attach(Some(&mut turn));
                        }
                        parsed.turns.push(turn);
                    }
                }
            }
        }
    }
    if let Some(activity) = activity {
        activity.finish(&mut parsed, &mut hash)?;
    }
    if agent == Agent::Hermes {
        hermes_steps.finish(&mut parsed);
        for turn in &parsed.turns {
            hash.update(serde_json::to_vec(&turn.steps).map_err(|_| FAILED)?);
        }
    }
    Ok((parsed, format!("{:x}", hash.finalize())))
}

fn t3_images(turn: &mut Turn, thread: &str, parts: &Value) {
    for part in parts
        .as_array()
        .into_iter()
        .flatten()
        .filter(|p| native::is_image_block(p) && native::visible_visual_block(p))
    {
        let Some(id) = part["id"]
            .as_str()
            .filter(|_| turn.role == "user" && part["type"] == "image")
        else {
            turn.images.push(native::image_data_url(part));
            continue;
        };
        let Some((owner, upload)) = id.split_at_checked(36) else {
            turn.images.push(native::image_data_url(part));
            continue;
        };
        if owner != thread
            || !canonical_id(owner)
            || !upload.strip_prefix('-').is_some_and(canonical_id)
        {
            turn.images.push(native::image_data_url(part));
            continue;
        }
        if let Some(name) = part["name"]
            .as_str()
            .filter(|s| s.len() <= 255 && !s.contains(['[', ']', '\n', '\r']))
        {
            let prefix = format!("![{name}](t3-context://v1/image/image_");
            if let Some((before, rest)) = turn.text.split_once(&prefix) {
                if let Some((key, after)) = rest.split_once(')') {
                    if canonical_id(key) {
                        turn.text = format!("{before}{after}").trim().to_owned();
                    }
                }
            }
        }
        turn.attachments.push(images::Attachment::T3 {
            id: id.to_owned(),
            mime: native::field(part, "mimeType").into(),
            size: part["sizeBytes"].as_u64().unwrap_or_default(),
        });
    }
}

pub(super) fn openclaw_billing(
    root: &Path,
    home: &Dir,
    file: &FileEntry,
    budget: &mut usize,
) -> Result<(Option<String>, usage::NativeUsage)> {
    let limit = MAX_BYTES.min(*budget);
    if limit == 0 {
        return Err("sessionHistory.limit");
    }
    *budget -= limit;
    let database = db(root, home, &file.path)?;
    database
        .conn
        .query_row(
            &sql(Agent::Openclaw, &database.conn)?,
            params![file.id, 1],
            fields,
        )
        .optional()
        .map_err(|_| UNSUPPORTED)?
        .ok_or(STALE)?;
    let mut billing = super::openclaw_usage::Billing::default();
    let remaining = openclaw_messages(
        &database.conn,
        file,
        &mut native::Parsed::empty(false, None),
        &mut Sha256::new(),
        Some(&mut billing),
        limit,
    )?;
    *budget += remaining;
    Ok(billing.finish())
}

fn openclaw_messages(
    conn: &Connection,
    file: &FileEntry,
    parsed: &mut native::Parsed,
    hash: &mut Sha256,
    mut billing: Option<&mut super::openclaw_usage::Billing>,
    limit: usize,
) -> Result<usize> {
    if schema(conn, "session_transcript_index_state")?.contains("needs_rebuild") {
        let current: bool = conn
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM session_transcript_index_state
            WHERE session_id=?1 AND needs_rebuild=0 AND indexed_seq=COALESCE(
                (SELECT MAX(seq) FROM transcript_events WHERE session_id=?1),0))",
                [&file.id],
                |r| r.get(0),
            )
            .map_err(|_| UNSUPPORTED)?;
        if !current {
            return Err(STALE);
        }
    }
    let packed = if schema(conn, "transcript_events")?.contains("event_zstd") {
        "e.event_zstd"
    } else {
        "NULL"
    };
    let query = format!("SELECT e.event_json, {packed}, CAST(e.created_at AS TEXT), a.message_position IS NOT NULL FROM session_transcript_active_events a
        JOIN transcript_events e ON e.session_id=a.session_id AND e.seq=a.event_seq
        WHERE a.session_id=?1 ORDER BY a.active_position LIMIT ?2");
    let mut stmt = conn.prepare(&query).map_err(|_| UNSUPPORTED)?;
    let mut rows = stmt
        .query(params![file.id, MAX_RECORDS + 1])
        .map_err(|_| UNSUPPORTED)?;
    let mut remaining = limit;
    let mut positions = HashMap::new();
    let mut first_visible = (0, 0, 0);
    let mut resolved_window = true;
    let mut prompts = 0;
    let mut invalid_messages = 0;
    let mut count = 0;
    let mut command_steps = steps::Steps::default();
    while let Some(row) = rows.next().map_err(|_| UNSUPPORTED)? {
        use rusqlite::types::ValueRef;
        count += 1;
        if count > MAX_RECORDS {
            return Err("sessionHistory.limit");
        }
        let decoded;
        let bytes = match row.get_ref(0).map_err(|_| UNSUPPORTED)? {
            ValueRef::Text(s) if s.len() <= remaining => s,
            ValueRef::Null => {
                let blob = row
                    .get_ref(1)
                    .map_err(|_| UNSUPPORTED)?
                    .as_blob()
                    .map_err(|_| UNSUPPORTED)?;
                if blob.len() > MAX_BYTES {
                    return Err("sessionHistory.limit");
                }
                let mut stream = zstd::stream::read::Decoder::new(blob).map_err(|_| UNSUPPORTED)?;
                stream.window_log_max(25).map_err(|_| UNSUPPORTED)?;
                let mut plain = Vec::new();
                stream
                    .take(remaining as u64 + 1)
                    .read_to_end(&mut plain)
                    .map_err(|_| UNSUPPORTED)?;
                if plain.len() > remaining {
                    return Err("sessionHistory.limit");
                }
                decoded = plain;
                &decoded
            }
            ValueRef::Text(_) => return Err("sessionHistory.limit"),
            _ => return Err(UNSUPPORTED),
        };
        remaining -= bytes.len();
        let event: Value = serde_json::from_slice(bytes).map_err(|_| UNSUPPORTED)?;
        if let Some(billing) = billing.as_deref_mut() {
            if row.get::<_, bool>(3).map_err(|_| UNSUPPORTED)? {
                billing.observe(&event);
            }
        }
        // Only the last active reset defines the client-visible history window.
        let position = (parsed.turns.len(), prompts, invalid_messages);
        if event["type"] == "reset" {
            command_steps.finish(parsed);
            let kept = &event["firstKeptEntryId"];
            let retained = kept.as_str().and_then(|id| positions.get(id).copied());
            resolved_window = kept.is_null() || retained.is_some();
            first_visible = retained.unwrap_or((parsed.turns.len(), prompts, invalid_messages));
        }
        if let Some(id) = event["id"].as_str() {
            positions.entry(id.to_owned()).or_insert(position);
        }
        hash.update((bytes.len() as u64).to_be_bytes());
        hash.update(bytes);
        if event["type"] != "message" || !row.get::<_, bool>(3).map_err(|_| UNSUPPORTED)? {
            continue;
        }
        let msg = &event["message"];
        let at: String = row.get(2).map_err(|_| UNSUPPORTED)?;
        let role = msg["role"].as_str();
        match role {
            Some("user") => {
                command_steps.finish(parsed);
                prompts += 1;
            }
            None | Some("") => invalid_messages += 1,
            _ => (),
        }
        if billing.is_none() {
            files::openclaw_steps(&mut command_steps, msg);
        }
        let before = parsed.turns.len();
        files::message(parsed, role, &msg["content"], Some(&at));
        command_steps.attach(parsed.turns.get_mut(before));
    }
    command_steps.finish(parsed);
    let (first_turn, skipped_prompts, skipped_invalid) = first_visible;
    parsed.native_prompt_count = (resolved_window && invalid_messages == skipped_invalid)
        .then_some(prompts - skipped_prompts);
    parsed.turns.drain(..first_turn);
    Ok(remaining)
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

// Current desktop editions can enumerate existing sessions without emitting any title or turn.
fn inventory(buf: &[u8]) -> impl Iterator<Item = String> + '_ {
    buf.split(|b| *b == b'\n')
        .filter(|line| line.len() <= 64 * 1024)
        .filter_map(|line| {
            let (prefix, rest) = std::str::from_utf8(line)
                .ok()?
                .split_once(" [SessionStatusTrace] Session status changed")?;
            let timestamp = prefix
                .strip_suffix(" [info] [trae-chat-core]")
                .or_else(|| prefix.strip_suffix(" [info] [ai-chat/v2]"))?;
            chrono::DateTime::parse_from_rfc3339(timestamp).ok()?;
            let event: Value = serde_json::from_str(rest.trim_start_matches(':').trim()).ok()?;
            let id = event["sessionId"].as_str()?;
            (event["source"] == "core.set"
                && matches!(event["nextStatus"].as_u64(), Some(4..=6))
                && id.len() == 24
                && id.bytes().all(|b| b.is_ascii_hexdigit()))
            .then(|| id.to_owned())
        })
}

struct Task {
    id: String,
    time: i64,
    model: Option<String>,
    text: Option<String>,
}

fn task(line: &[u8]) -> Option<Task> {
    let (prefix, json) = std::str::from_utf8(line)
        .ok()?
        .split_once(" [MetadataHandler] received metadata ")?;
    let stamp = prefix
        .strip_suffix(" [info] [ai-chat/v2]")
        .or_else(|| prefix.strip_suffix(" [info] [trae-chat-core]"))?;
    let time = chrono::DateTime::parse_from_rfc3339(stamp)
        .ok()?
        .timestamp_millis();
    let event: Value = serde_json::from_str(json).ok()?;
    let id = event["session_id"].as_str()?;
    if event["message_type"] != "task" || event["sessionId"] != id || !valid_id(id) {
        return None;
    }
    let context = &event["user_message_context"];
    let info = &context["model_info"];
    let model = info["display_model_name"]
        .as_str()
        .and_then(trae_native::recorded_model)
        .or_else(|| {
            ["model", "model_name", "model_id", "custom_model_uniq_id"]
                .iter()
                .find_map(|k| info[*k].as_str().and_then(trae_native::recorded_model))
        });
    let text = context["query"].as_str().and_then(|query| {
        let q = query.trim();
        if q.is_empty() {
            return None;
        }
        if !q.starts_with(['[', '{']) {
            return Some(q.to_owned());
        }
        let parts: Vec<Value> = serde_json::from_str(q).ok()?;
        let text = parts
            .iter()
            .filter(|p| p["type"] == "text")
            .filter_map(|p| p["data"]["content"].as_str())
            .collect::<Vec<_>>()
            .join("\n");
        (!text.trim().is_empty()).then_some(text)
    });
    Some(Task {
        id: id.to_owned(),
        time,
        model,
        text,
    })
}

// A dated request takes precedence over an older message replayed when a chat opens.
#[derive(PartialEq, Eq, PartialOrd, Ord)]
enum ModelPosition {
    SavedMessage(u64),
    Request(i64),
}

fn model_snapshot(line: &[u8]) -> Option<(String, ModelPosition, String)> {
    let (prefix, rest) = std::str::from_utf8(line)
        .ok()?
        .split_once(" [AiChatV2SelectionFlow][core]")?;
    let stamp = prefix
        .strip_suffix(" [info] [trae-chat-core]")
        .or_else(|| prefix.strip_suffix(" [info] [ai-chat/v2]"))?;
    let time = chrono::DateTime::parse_from_rfc3339(stamp)
        .ok()?
        .timestamp_millis();
    let (kind, json) = rest.split_at(rest.find(" {")?);
    let stream = match kind {
        "[request] start stream selection snapshot" => true,
        "[model-store] message-derived model selection changed" => false,
        _ => return None,
    };
    let event: Value = serde_json::from_str(json).ok()?;
    let id = event["sessionId"]
        .as_str()
        .filter(|id| trae_native::valid_session(id))?;
    let (position, wire) = if stream {
        (ModelPosition::Request(time), event["modelName"].as_str()?)
    } else {
        let next = &event["next"];
        next["messageId"].as_str().filter(|s| !s.is_empty())?;
        (
            ModelPosition::SavedMessage(next["messageIndex"].as_u64()?),
            next["identity"]["name"].as_str()?,
        )
    };
    Some((id.to_owned(), position, trae_native::recorded_model(wire)?))
}

#[derive(Default)]
struct LogSession {
    title: Option<(i64, String)>,
    first_prompt: Option<(i64, String)>,
    model: Option<(ModelPosition, String)>,
    activity: Option<(i64, PathBuf)>,
}

impl LogSession {
    fn record_model(&mut self, position: ModelPosition, model: String) {
        if self.model.as_ref().is_none_or(|(old, _)| position >= *old) {
            self.model = Some((position, model));
        }
    }
    fn observe(&mut self, time: i64, path: &Path) {
        if self
            .activity
            .as_ref()
            .is_none_or(|(latest, _)| time > *latest)
        {
            self.activity = Some((time, path.to_owned()));
        }
    }
    fn label(&self) -> Option<String> {
        self.title
            .as_ref()
            .or(self.first_prompt.as_ref())
            .map(|(_, label)| label.clone())
    }
}

fn log_buffers(
    home: &Dir,
    scan: &mut Scan,
    mut paths: Vec<(PathBuf, u64)>,
    mut visit: impl FnMut(&Path, &[u8]),
) {
    paths.sort_unstable_by(|(a, ta), (b, tb)| tb.cmp(ta).then_with(|| a.cmp(b)));
    for (p, _) in paths.into_iter().filter(|(p, _)| log_path(p)) {
        if scan.remaining == 0 {
            scan.partial = true;
            break;
        }
        let limit = LOG_TAIL.min(scan.remaining);
        match log_tail(home, &p, limit, &mut scan.remaining) {
            Ok((buf, truncated)) => {
                scan.partial |= truncated;
                visit(&p, &buf);
            }
            Err(_) => scan.partial = true,
        }
    }
}

pub(super) fn logs(
    agent: Agent,
    root: &Path,
    home: &Dir,
    scan: &mut Scan,
    paths: Vec<(PathBuf, u64)>,
) -> Result<Vec<FileEntry>> {
    let mut sessions = HashMap::<String, LogSession>::new();
    log_buffers(home, scan, paths, |path, buf| {
        for id in inventory(buf) {
            sessions.entry(id).or_default().observe(0, path);
        }
        for event in updates(buf) {
            let Some(title) = label(Some(&event.title)) else {
                continue;
            };
            let time = if event.updated_at < 1_000_000_000_000 {
                event.updated_at.saturating_mul(1000)
            } else {
                event.updated_at
            };
            if !(1..=253_402_300_799_999).contains(&time) {
                continue;
            }
            let session = sessions.entry(event.chat_session_id).or_default();
            if session.title.as_ref().is_none_or(|(old, _)| time >= *old) {
                session.title = Some((time, title));
            }
            // A cached title can be replayed when an idle client starts.
            session.observe(0, path);
        }
        for line in buf.split(|b| *b == b'\n').filter(|l| l.len() <= 64 * 1024) {
            let Some(task) = task(line) else {
                if let Some((id, position, model)) = model_snapshot(line) {
                    let session = sessions.entry(id).or_default();
                    let time = match &position {
                        ModelPosition::Request(time) => *time,
                        ModelPosition::SavedMessage(_) => 0,
                    };
                    session.observe(time, path);
                    session.record_model(position, model);
                }
                continue;
            };
            let session = sessions.entry(task.id).or_default();
            if let Some(model) = task.model {
                session.record_model(ModelPosition::Request(task.time), model);
            }
            if let Some(title) = label(task.text.as_deref()) {
                if session
                    .first_prompt
                    .as_ref()
                    .is_none_or(|(old, _)| task.time < *old)
                {
                    session.first_prompt = Some((task.time, title));
                }
            }
            session.observe(task.time, path);
        }
    });
    Ok(sessions
        .into_iter()
        .filter_map(|(id, session)| {
            let title = session.label();
            let (time, path) = session.activity?;
            let mut row = entry(agent, root, id, path, u64::try_from(time / 1000).ok()?);
            row.model = session.model.map(|(_, m)| m);
            row.summary = Some((title, None));
            Some(row)
        })
        .collect())
}

pub(super) fn load_log(home: &Dir, file: &FileEntry) -> Result<(native::Parsed, String)> {
    if !log_path(&file.path) {
        return Err(STALE);
    }
    let mut scan = Scan::new();
    scan.walk(home, Path::new(""), &["*", "*", "*"])?;
    let mut paths = std::mem::take(&mut scan.paths);
    compression::prefer_plain(&mut paths, |(p, _)| p);
    let mut turns = std::collections::BTreeSet::new();
    let mut found = false;
    log_buffers(home, &mut scan, paths, |path, buf| {
        if path == file.path
            && (updates(buf).any(|e| e.chat_session_id == file.id)
                || inventory(buf).any(|id| id == file.id)
                || buf
                    .split(|b| *b == b'\n')
                    .filter(|line| line.len() <= 64 * 1024)
                    .filter_map(model_snapshot)
                    .any(|(id, _, _)| id == file.id))
        {
            found = true;
        }
        for task in buf
            .split(|b| *b == b'\n')
            .filter(|l| l.len() <= 64 * 1024)
            .filter_map(task)
            .filter(|t| t.id == file.id)
        {
            found |= path == file.path;
            if let Some(text) = task.text {
                turns.insert((task.time, text));
            }
        }
    });
    if !found {
        return Err(STALE);
    }
    let mut parsed = native::Parsed::empty(false, None);
    parsed.title = file.summary.as_ref().and_then(|(title, _)| title.clone());
    let mut hash = Sha256::new();
    hash.update(serde_json::to_vec(&(&file.id, &parsed.title, &turns)).map_err(|_| FAILED)?);
    for (time, text) in turns {
        let stamp = chrono::DateTime::from_timestamp_millis(time)
            .map(|t| t.to_rfc3339())
            .unwrap_or_default();
        parsed.turns.push(Turn::text("user", &text, &stamp));
    }
    Ok((parsed, format!("{:x}", hash.finalize())))
}

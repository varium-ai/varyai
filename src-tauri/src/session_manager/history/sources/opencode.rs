//! OpenCode's SQLite sessions and pre-1.2 JSON store.
use super::*;

use handoff::opencode::{database, db_error, open_readonly};
use native::field;
use rusqlite::{Connection, OptionalExtension};
use serde_json::{json, Value};
use std::io::ErrorKind;

const LIMIT: &str = "sessionHistory.limit";
const MAX_ROWS: usize = 60_000;
const LIST_LIMIT: usize = 200_000;

#[cfg(unix)]
type FileId = (u64, u64);
#[cfg(windows)]
type FileId = same_file::Handle;

#[derive(PartialEq)]
enum Store {
    Database(PathBuf, FileId),
    Legacy,
    Missing,
}

fn selected(root: &Path) -> Result<Store> {
    let artifact = database(root)?;
    let legacy_allowed = artifact == Path::new("opencode.db")
        && std::env::var_os("OPENCODE_DB").is_none_or(|p| p.is_empty());
    let path = if artifact.is_absolute() {
        artifact
    } else {
        root.canonicalize().map_err(|_| STALE)?.join(artifact)
    };
    match path.symlink_metadata() {
        Ok(m) if m.is_file() => {
            #[cfg(unix)]
            let identity = {
                use std::os::unix::fs::MetadataExt;
                (m.dev(), m.ino())
            };
            #[cfg(windows)]
            let identity = same_file::Handle::from_path(&path).map_err(|_| STALE)?;
            Ok(Store::Database(path, identity))
        }
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(if legacy_allowed {
            Store::Legacy
        } else {
            Store::Missing
        }),
        _ => Err(STALE),
    }
}

fn transaction<T>(path: &Path, f: impl FnOnce(&Connection) -> Result<T>) -> Result<T> {
    let mut db = open_readonly(path)?;
    db.execute_batch("PRAGMA query_only=ON; PRAGMA trusted_schema=OFF")
        .map_err(db_error)?;
    let tx = db.transaction().map_err(db_error)?;
    let result = f(&tx)?;
    tx.commit().map_err(db_error)?;
    Ok(result)
}

// During the v1 migration each copied ID belongs to v2. Once it completes,
// remaining v1 rows are obsolete, including IDs subsequently deleted in v2.
fn has_table(db: &Connection, name: &str) -> Result<bool> {
    db.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_schema WHERE type='table' AND name=?)",
        [name],
        |r| r.get::<_, bool>(0),
    )
    .map_err(db_error)
}

fn layouts(db: &Connection) -> Result<Vec<&'static str>> {
    let table = |name: &str| has_table(db, name);
    let mut tables = vec![];
    if table("session_v2")? {
        tables.push("session_v2");
        if table("kv")? {
            let phase: Option<bool> = db.query_row(
                "SELECT COALESCE(json_extract(value,'$.phase')='completed',0) FROM kv WHERE key='migration.v1-v2'",
                [], |r|r.get(0)).optional().map_err(db_error)?;
            if phase == Some(true) {
                return Ok(tables);
            }
        }
    }
    if table("session")? {
        tables.push("session");
    }
    if tables.is_empty() {
        return Err(UNSUPPORTED);
    }
    Ok(tables)
}

fn projected_messages(db: &Connection, header: &str, id: &str) -> Result<bool> {
    if header == "session_v2" {
        return Ok(true);
    }
    // Desktop 1.17 stores both session formats under the same header table.
    let shared: bool = db
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM pragma_foreign_key_list('session_message')
        WHERE \"table\"='session' AND \"from\"='session_id')",
            [],
            |r| r.get(0),
        )
        .map_err(db_error)?;
    if !shared {
        return Ok(false);
    }
    db.query_row(
        "SELECT EXISTS(SELECT 1 FROM session_message WHERE session_id=?1)",
        [id],
        |r| r.get(0),
    )
    .map_err(db_error)
}

fn fallback_title_from_text(text: &str, id: &str) -> Option<String> {
    titles::usable_prompt(text)
        .then(|| titles::label(text, id))
        .flatten()
}

fn real_user_message(value: &Value) -> bool {
    value["semantics"]["origin"]
        .as_str()
        .is_none_or(|origin| origin.is_empty() || origin == "real_user")
}

fn session_revert(db: &Connection, id: &str) -> Result<Option<Value>> {
    if !db
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM pragma_table_info('session') WHERE name='revert')",
            [],
            |r| r.get::<_, bool>(0),
        )
        .map_err(db_error)?
    {
        return Ok(None);
    }
    let raw: Option<String> = db
        .query_row(
            "SELECT CAST(revert AS TEXT) FROM session WHERE id=?",
            [id],
            |r| r.get(0),
        )
        .map_err(db_error)?;
    let Some(raw) = raw else {
        return Ok(None);
    };
    let revert: Value = serde_json::from_str(&raw).map_err(|_| UNSUPPORTED)?;
    Ok((!revert.is_null()).then_some(revert))
}

fn db_fallback_title_v2(db: &Connection, sid: &str) -> Result<Option<String>> {
    let sql = "SELECT CASE WHEN length(CAST(data AS BLOB))<=?2 AND json_valid(CAST(data AS TEXT))
        THEN CAST(data AS TEXT) END
        FROM session_message WHERE session_id=?1 AND type='user' ORDER BY seq ASC LIMIT ?3";
    let mut stmt = db.prepare(sql).map_err(db_error)?;
    let mut rows = stmt
        .query(rusqlite::params![sid, MAX_BYTES, MAX_ROWS + 1])
        .map_err(db_error)?;
    let mut count = 0;
    while let Some(row) = rows.next().map_err(db_error)? {
        count += 1;
        if count > MAX_ROWS {
            return Ok(None);
        }
        let raw: Option<String> = row.get(0).map_err(db_error)?;
        let Some(value) = raw.and_then(|raw| serde_json::from_str::<Value>(&raw).ok()) else {
            continue;
        };
        if !real_user_message(&value) {
            continue;
        }
        if let Some(title) = value["text"]
            .as_str()
            .and_then(|text| fallback_title_from_text(text, sid))
        {
            return Ok(Some(title));
        }
    }
    Ok(None)
}

fn db_fallback_title_v1(db: &Connection, sid: &str) -> Result<Option<String>> {
    let revert = session_revert(db, sid)?;
    let msg_sql =
        "SELECT id, CASE WHEN length(CAST(data AS BLOB))<=?2 AND json_valid(CAST(data AS TEXT))
        THEN CAST(data AS TEXT) END AS doc
        FROM message WHERE session_id=?1 ORDER BY time_created ASC, id ASC LIMIT ?3";
    let part_sql =
        "SELECT id, CASE WHEN length(CAST(data AS BLOB))<=?2 AND json_valid(CAST(data AS TEXT))
        THEN CAST(data AS TEXT) END
        FROM part WHERE message_id=?1 AND session_id=?3 ORDER BY id ASC LIMIT ?4";
    let mut messages = db.prepare(msg_sql).map_err(db_error)?;
    let mut query_parts = db.prepare(part_sql).map_err(db_error)?;
    let mut rows = messages
        .query(rusqlite::params![sid, MAX_BYTES, MAX_ROWS + 1])
        .map_err(db_error)?;
    let mut msg_count = 0;
    while let Some(row) = rows.next().map_err(db_error)? {
        msg_count += 1;
        if msg_count > MAX_ROWS {
            return Ok(None);
        }
        let mid: String = row.get(0).map_err(db_error)?;
        let revert_here = revert.as_ref().filter(|r| r["messageID"] == mid);
        if revert_here.is_some_and(|r| r["partID"].is_null()) {
            break;
        }
        let Some(doc) = row.get::<_, Option<String>>(1).map_err(db_error)? else {
            if revert_here.is_some() {
                break;
            }
            continue;
        };
        let Ok(msg) = serde_json::from_str::<Value>(&doc) else {
            if revert_here.is_some() {
                break;
            }
            continue;
        };
        if field(&msg, "role") != "user" || !real_user_message(&msg) {
            if revert_here.is_some() {
                break;
            }
            continue;
        }
        let mut part_rows = query_parts
            .query(rusqlite::params![mid, MAX_BYTES, sid, MAX_ROWS + 1])
            .map_err(db_error)?;
        let mut text_parts = Vec::new();
        let mut part_count = 0;
        let stop_part = revert_here.and_then(|r| r["partID"].as_str());
        while let Some(part_row) = part_rows.next().map_err(db_error)? {
            part_count += 1;
            if part_count > MAX_ROWS {
                return Ok(None);
            }
            let pid: String = part_row.get(0).map_err(db_error)?;
            if stop_part.is_some_and(|boundary| boundary == pid) {
                break;
            }
            let Some(part_doc) = part_row.get::<_, Option<String>>(1).map_err(db_error)? else {
                continue;
            };
            let Ok(part) = serde_json::from_str::<Value>(&part_doc) else {
                continue;
            };
            if part["synthetic"] == true || part["ignored"] == true {
                continue;
            }
            if field(&part, "type") == "text" {
                if let Some(text) = part["text"].as_str() {
                    if !native::runtime_text(text) {
                        text_parts.push(text.to_owned());
                    }
                }
            }
        }
        let joined = text_parts.join("\n");
        if let Some(title) = fallback_title_from_text(&joined, sid) {
            return Ok(Some(title));
        }
        if revert_here.is_some() {
            break;
        }
    }
    Ok(None)
}

#[cfg(test)]
pub(in crate::session_manager::history) fn card_usage(
    root: &Path,
    home: &Dir,
    f: &FileEntry,
) -> Result<(Option<String>, Option<String>)> {
    let (model, cost, _) = card_metadata(root, home, f, false)?;
    Ok((model, cost))
}

#[cfg(test)]
pub(in crate::session_manager::history) fn card_metadata(
    root: &Path,
    home: &Dir,
    f: &FileEntry,
    need_title: bool,
) -> Result<(Option<String>, Option<String>, Option<String>)> {
    let (model, cost, title, _) = card_metadata_with_models(root, home, f, need_title)?;
    Ok((model, cost, title))
}

type CardMetadata = (Option<String>, Option<String>, Option<String>, Vec<String>);

pub(in crate::session_manager::history) fn card_metadata_with_models(
    root: &Path,
    home: &Dir,
    f: &FileEntry,
    need_title: bool,
) -> Result<CardMetadata> {
    let Store::Database(path, _) = selected(root)? else {
        let (parsed, _) = load(Agent::Opencode, root, home, f, None)?;
        let models = parsed.model.iter().cloned().collect();
        return Ok((
            parsed.model,
            None,
            need_title.then_some(parsed.title).flatten(),
            models,
        ));
    };
    let header = if f.path == path.join("session_v2").join(&f.id) {
        "session_v2"
    } else if f.path == path.join("session").join(&f.id) {
        "session"
    } else {
        return Err(STALE);
    };
    transaction(&path, |db| {
        let is_projected = projected_messages(db, header, &f.id)?;
        let (table, model, condition, order) = if is_projected {
            (
                "session_message",
                "$.model.modelID",
                "type='assistant'",
                "seq",
            )
        } else {
            (
                "message",
                "$.modelID",
                "json_extract(doc,'$.role')='assistant'",
                "time_created",
            )
        };
        // Project only metadata, but accept the same bounded native document size
        // as the detail reader: desktop replies can inline their full content.
        let sql = format!("WITH messages AS (SELECT *, CASE WHEN length(CAST(data AS BLOB))<=?2 AND json_valid(CAST(data AS TEXT))
            THEN CAST(data AS TEXT) END AS doc FROM {table} WHERE session_id=?1)
            SELECT json_extract(doc,'{model}'), CASE WHEN json_type(doc,'$.cost') IN ('real','integer')
            THEN CAST(json_extract(doc,'$.cost') AS TEXT) END FROM messages WHERE {condition} ORDER BY {order} DESC LIMIT ?3");
        let mut stmt = db.prepare(&sql).map_err(db_error)?;
        let mut rows = stmt
            .query(rusqlite::params![f.id, MAX_BYTES, MAX_ROWS + 1])
            .map_err(db_error)?;
        let mut model = None;
        let mut models = std::collections::BTreeSet::new();
        let mut total = rust_decimal::Decimal::ZERO;
        let mut count = 0;
        while let Some(row) = rows.next().map_err(db_error)? {
            count += 1;
            if count > MAX_ROWS {
                let fallback = if need_title {
                    if is_projected {
                        db_fallback_title_v2(db, &f.id)?
                    } else {
                        db_fallback_title_v1(db, &f.id)?
                    }
                } else {
                    None
                };
                return Ok((model, None, fallback, models.into_iter().collect()));
            }
            let name: Option<String> = row.get(0).map_err(db_error)?;
            if let Some(name) = name.as_deref().and_then(usage::recorded_model) {
                model.get_or_insert_with(|| name.clone());
                models.insert(name);
            }
            let cost: Option<String> = row.get(1).map_err(db_error)?;
            if let Some(value) = cost
                .and_then(|s| s.parse::<rust_decimal::Decimal>().ok())
                .filter(|v| *v > rust_decimal::Decimal::ZERO)
            {
                total = total.checked_add(value).ok_or(LIMIT)?;
            }
        }
        let fallback = if need_title {
            if is_projected {
                db_fallback_title_v2(db, &f.id)?
            } else {
                db_fallback_title_v1(db, &f.id)?
            }
        } else {
            None
        };
        Ok((
            model,
            (total > rust_decimal::Decimal::ZERO).then(|| total.normalize().to_string()),
            fallback,
            models.into_iter().collect(),
        ))
    })
}

fn db_list(
    agent: Agent,
    root: &Path,
    path: &Path,
    db: &Connection,
) -> Result<(Vec<FileEntry>, bool)> {
    let mut files = vec![];
    let mut partial = false;
    let mut seen = HashSet::new();
    for table in layouts(db)? {
        let sql = format!("SELECT id,title,directory,time_updated FROM {table} LIMIT ?");
        let mut q = db.prepare(&sql).map_err(db_error)?;
        let mut rows = q.query([LIST_LIMIT + 1]).map_err(db_error)?;
        let mut visited = 0;
        while let Some(r) = rows.next().map_err(db_error)? {
            visited += 1;
            if visited > LIST_LIMIT {
                return Err(LIMIT);
            }
            let id: String = r.get(0).map_err(db_error)?;
            if !valid_id(&id) {
                partial = true;
                continue;
            }
            if !seen.insert(id.clone()) {
                continue;
            }
            if seen.len() > LIST_LIMIT {
                return Err(LIMIT);
            }
            let updated: i64 = r.get(3).map_err(db_error)?;
            let key = path.join(table).join(&id);
            let mut file = entry(agent, root, id, key, updated.max(0) as u64 / 1000);
            file.summary = Some((r.get(1).map_err(db_error)?, r.get(2).map_err(db_error)?));
            files.push(file);
        }
    }
    Ok((files, partial))
}

pub(super) fn entries(agent: Agent, root: &Path, home: &Dir) -> Result<(Vec<FileEntry>, bool)> {
    let store = selected(root)?;
    let rows = match &store {
        Store::Database(path, _) => transaction(path, |db| db_list(agent, root, path, db))?,
        Store::Legacy => legacy_list(agent, root, home)?,
        Store::Missing => (vec![], false),
    };
    if selected(root)? != store {
        return Err(STALE);
    }
    Ok(rows)
}

// Hash length-delimited source records before projecting them for a detail
// view, carry, or export. Sibling rows and WAL housekeeping are independent.
struct Snapshot {
    parsed: native::Parsed,
    export: Option<bool>,
    hash: Sha256,
    revert: Option<Value>,
    past_revert: bool,
    // v1 compaction markers refer back to native message IDs.
    starts: HashMap<String, usize>,
    tails: HashMap<String, String>,
    fallback_title: Option<String>,
}

impl Snapshot {
    fn feed(&mut self, b: &[u8]) -> Result<()> {
        if b.len() > MAX_BYTES {
            return Err(LIMIT);
        }
        self.hash.update((b.len() as u64).to_be_bytes());
        self.hash.update(b);
        Ok(())
    }
    fn record(&mut self, id: &str, raw: &[u8]) -> Result<Value> {
        self.parsed.records += 1;
        self.feed(id.as_bytes())?;
        self.feed(raw)?;
        let v: Value = serde_json::from_slice(raw).map_err(|_| UNSUPPORTED)?;
        if !v.is_object() {
            return Err(UNSUPPORTED);
        }
        Ok(v)
    }
    fn compaction(&mut self, summary: &str, at: &str, parent: &str) -> Result<()> {
        if summary.trim().is_empty() {
            return Err(UNSUPPORTED);
        }
        let tail = if let Some(first) = self.tails.remove(parent) {
            let start = *self.starts.get(&first).ok_or(STALE)?;
            let end = *self.starts.get(parent).ok_or(STALE)?;
            if start > end || end > self.parsed.turns.len() {
                return Err(STALE);
            }
            self.starts.retain(|_, i| {
                if !(start..end).contains(i) {
                    return false;
                }
                *i = *i - start + 1;
                true
            });
            self.parsed.turns.drain(start..end).collect::<Vec<_>>()
        } else {
            self.starts.clear();
            vec![]
        };
        self.tails.clear();
        self.parsed.turns.clear();
        self.parsed.countable_history = false;
        self.parsed.blocks(
            "assistant",
            &json!(format!("[Compaction summary]\n{summary}")),
            at,
            false,
        );
        self.parsed.turns.extend(tail);
        Ok(())
    }
}

pub(super) fn load(
    agent: Agent,
    root: &Path,
    home: &Dir,
    file: &FileEntry,
    export: Option<bool>,
) -> Result<(native::Parsed, String)> {
    if agent != Agent::Opencode || !valid_id(&file.id) {
        return Err(STALE);
    }
    let store = selected(root)?;
    let mut s = Snapshot {
        parsed: native::Parsed::empty(true, export),
        export,
        hash: Sha256::new(),
        revert: None,
        past_revert: false,
        starts: HashMap::new(),
        tails: HashMap::new(),
        fallback_title: None,
    };
    s.feed(file.key.as_bytes())?;
    match &store {
        Store::Database(path, _) => {
            if !["session", "session_v2"]
                .iter()
                .any(|t| file.path == path.join(t).join(&file.id))
            {
                return Err(STALE);
            }
            transaction(path, |db| db_load(db, path, file, &mut s))?;
        }
        Store::Legacy => legacy_load(home, file, &mut s)?,
        Store::Missing => return Err(STALE),
    }
    if selected(root)? != store || (s.revert.is_some() && !s.past_revert) {
        return Err(STALE);
    }
    if s.parsed
        .title
        .as_deref()
        .and_then(|t| titles::label(t, &file.id))
        .is_none()
    {
        s.parsed.title = s.fallback_title;
    }
    Ok((s.parsed, format!("{:x}", s.hash.finalize())))
}

fn db_load(db: &Connection, path: &Path, file: &FileEntry, s: &mut Snapshot) -> Result<()> {
    let id = &file.id;
    for table in layouts(db)? {
        let sql =
            format!("SELECT title,directory,time_created,time_updated FROM {table} WHERE id=?");
        let header = db
            .query_row(&sql, [id], |r| {
                Ok((
                    r.get::<_, Option<String>>(0)?,
                    r.get::<_, Option<String>>(1)?,
                    r.get::<_, i64>(2)?,
                    r.get::<_, i64>(3)?,
                ))
            })
            .optional()
            .map_err(db_error)?;
        let Some((title, cwd, created, updated)) = header else {
            continue;
        };
        if file.path != path.join(table).join(id) {
            return Err(STALE);
        }
        s.feed(&serde_json::to_vec(&(&title, &cwd, created, updated)).map_err(|_| FAILED)?)?;
        s.parsed.title = title;
        s.parsed.cwd = cwd;
        if projected_messages(db, table, id)? {
            return db_v2(db, id, s);
        }
        // Before revert is finalized, the database can contain abandoned turns.
        if db
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM pragma_table_info('session') WHERE name='revert')",
                [],
                |r| r.get::<_, bool>(0),
            )
            .map_err(db_error)?
        {
            let raw: Option<String> = db
                .query_row(
                    "SELECT CAST(revert AS TEXT) FROM session WHERE id=?",
                    [id],
                    |r| r.get(0),
                )
                .map_err(db_error)?;
            if let Some(raw) = raw {
                s.feed(raw.as_bytes())?;
                let revert: Value = serde_json::from_str(&raw).map_err(|_| UNSUPPORTED)?;
                s.revert = (!revert.is_null()).then_some(revert);
            }
        }
        return db_v1(db, id, s);
    }
    Err(STALE)
}

// SQLite can store the JSON as TEXT or BLOB. Bound the result in SQL before
// SQLite materializes it in Rust, then charge the entire selected session.
const DATA: &str = "CASE WHEN length(CAST(data AS BLOB))<=?2 THEN CAST(data AS BLOB) END";
fn row_doc(r: &rusqlite::Row<'_>, col: usize, id: &str, s: &mut Snapshot) -> Result<Value> {
    let data = r
        .get_ref(col)
        .map_err(db_error)?
        .as_blob()
        .map_err(|_| LIMIT)?;
    s.record(id, data)
}
fn check_id(v: &Value, key: &str, expected: &str) -> Result<()> {
    if v.get(key).is_some_and(|x| x.as_str() != Some(expected)) {
        return Err(STALE);
    }
    Ok(())
}

fn db_v1(db: &Connection, sid: &str, s: &mut Snapshot) -> Result<()> {
    let count: usize = db
        .query_row(
            "SELECT count(*) FROM part WHERE session_id=?1",
            [sid],
            |r| r.get(0),
        )
        .map_err(db_error)?;
    // The native indexes order the messages by (session_id,time_created,id)
    // and their parts by (message_id,id), including uncheckpointed WAL rows.
    let message_sql = format!(
        "SELECT id,time_created,{DATA} FROM message
        WHERE session_id=?1 ORDER BY time_created,id"
    );
    let part_sql = format!(
        "SELECT id,{DATA} FROM part
        WHERE message_id=?1 AND session_id=?3 ORDER BY id"
    );
    let mut messages = db.prepare(&message_sql).map_err(db_error)?;
    let mut query_parts = db.prepare(&part_sql).map_err(db_error)?;
    let mut rows = messages
        .query(rusqlite::params![sid, MAX_BYTES])
        .map_err(db_error)?;
    let mut seen = 0;
    while let Some(r) = rows.next().map_err(db_error)? {
        let mid: String = r.get(0).map_err(db_error)?;
        let created: i64 = r.get(1).map_err(db_error)?;
        let v = row_doc(r, 2, &mid, s)?;
        check_id(&v, "id", &mid)?;
        check_id(&v, "sessionID", sid)?;
        s.feed(&created.to_be_bytes())?;
        let mut part_rows = query_parts
            .query(rusqlite::params![mid, MAX_BYTES, sid])
            .map_err(db_error)?;
        let mut parts = Vec::new();
        while let Some(r) = part_rows.next().map_err(db_error)? {
            let id: String = r.get(0).map_err(db_error)?;
            let mut part = row_doc(r, 1, &id, s)?;
            check_id(&part, "id", &id)?;
            check_id(&part, "messageID", &mid)?;
            check_id(&part, "sessionID", sid)?;
            part["id"] = Value::String(id);
            parts.push(part);
            seen += 1;
        }
        v1_message(s, &mid, &v, parts, created)?;
    }
    if seen != count {
        return Err(STALE);
    }
    Ok(())
}

fn db_v2(db: &Connection, sid: &str, s: &mut Snapshot) -> Result<()> {
    let mut parts = if has_table(db, "session_part")? {
        Some(
            db.prepare(&format!(
                "SELECT ordinal,type,{DATA} FROM session_part
             WHERE session_id=?1 AND message_id=?3 ORDER BY ordinal"
            ))
            .map_err(db_error)?,
        )
    } else {
        None
    };
    let sql = format!(
        "SELECT id,type,seq,time_created,{DATA} FROM session_message
        WHERE session_id=?1 ORDER BY seq"
    );
    let mut q = db.prepare(&sql).map_err(db_error)?;
    let mut rows = q
        .query(rusqlite::params![sid, MAX_BYTES])
        .map_err(db_error)?;
    let mut previous = None;
    while let Some(r) = rows.next().map_err(db_error)? {
        let mid: String = r.get(0).map_err(db_error)?;
        let kind: String = r.get(1).map_err(db_error)?;
        let seq: i64 = r.get(2).map_err(db_error)?;
        let created: i64 = r.get(3).map_err(db_error)?;
        let mut v = row_doc(r, 4, &mid, s)?;
        check_id(&v, "id", &mid)?;
        check_id(&v, "sessionID", sid)?;
        check_id(&v, "type", &kind)?;
        if previous == Some(seq) {
            return Err(UNSUPPORTED);
        }
        previous = Some(seq);
        s.feed(kind.as_bytes())?;
        s.feed(&seq.to_be_bytes())?;
        s.feed(&created.to_be_bytes())?;
        if kind == "assistant" && v["content"].as_array().is_some_and(Vec::is_empty) {
            if let Some(query) = &mut parts {
                v["content"] = split_content(query, sid, &mid, s)?;
            }
        }
        v2_message(s, &kind, &v, &mid, created)?;
    }
    Ok(())
}

fn split_content(
    query: &mut rusqlite::Statement<'_>,
    session: &str,
    message: &str,
    snapshot: &mut Snapshot,
) -> Result<Value> {
    let mut rows = query
        .query(rusqlite::params![session, MAX_BYTES, message])
        .map_err(db_error)?;
    let mut content = Vec::new();
    let mut previous = None;
    let mut bytes = 0;
    while let Some(row) = rows.next().map_err(db_error)? {
        let ordinal: i64 = row.get(0).map_err(db_error)?;
        if ordinal < 0 || previous == Some(ordinal) {
            return Err(UNSUPPORTED);
        }
        previous = Some(ordinal);
        let kind: String = row.get(1).map_err(db_error)?;
        let raw = row
            .get_ref(2)
            .map_err(db_error)?
            .as_blob()
            .map_err(|_| LIMIT)?;
        bytes += raw.len();
        if content.len() >= MAX_ROWS || bytes > MAX_BYTES {
            return Err(LIMIT);
        }
        let part = snapshot.record(&ordinal.to_string(), raw)?;
        if part["type"] != kind {
            return Err(UNSUPPORTED);
        }
        check_id(&part, "messageID", message)?;
        check_id(&part, "sessionID", session)?;
        content.push(part);
    }
    Ok(Value::Array(content))
}

fn timestamp(ms: i64) -> String {
    chrono::DateTime::from_timestamp_millis(ms)
        .map(|t| t.to_rfc3339_opts(chrono::SecondsFormat::Millis, true))
        .unwrap_or_default()
}
fn at(v: &Value, fallback: i64) -> String {
    timestamp(v["time"]["created"].as_i64().unwrap_or(fallback))
}
fn error_text(v: &Value) -> Option<&str> {
    v.as_str()
        .or_else(|| v["message"].as_str())
        .or_else(|| v["data"]["message"].as_str())
        .or_else(|| v["name"].as_str())
        .or_else(|| v["type"].as_str())
}

fn message_error(s: &mut Snapshot, v: &Value, at: &str) {
    if !v["error"].is_null() {
        if let Some(text) = error_text(&v["error"]) {
            s.parsed.note("error", "", "", &json!(text), at, None);
        } else {
            s.parsed.complete = false;
        }
    }
}

fn v1_message(
    s: &mut Snapshot,
    mid: &str,
    v: &Value,
    mut parts: Vec<Value>,
    created: i64,
) -> Result<()> {
    if s.past_revert {
        return Ok(());
    }
    if let Some(revert) = s.revert.as_ref().filter(|r| r["messageID"] == mid) {
        s.past_revert = true;
        s.parsed.countable_history = false;
        if revert["partID"].is_null() {
            return Ok(());
        }
        let boundary = parts
            .iter()
            .position(|p| p["id"] == revert["partID"])
            .ok_or(STALE)?;
        parts.truncate(boundary);
        if parts.is_empty() {
            return Ok(());
        }
    }
    let role = field(v, "role");
    if !matches!(role, "user" | "assistant") {
        return Err(UNSUPPORTED);
    }
    let at = at(v, created);
    if role == "assistant" {
        if v["summary"] != true {
            if let Some(model) = v["modelID"].as_str().and_then(usage::recorded_model) {
                s.parsed.model = Some(model);
            }
        }
        if let Some(p) = v["providerID"].as_str() {
            s.parsed.provider = Some(p.to_owned());
        }
        if v["summary"] == true {
            if !v["error"].is_null() || v["finish"] == "error" {
                message_error(s, v, &at);
                return Ok(());
            }
            if v["finish"].as_str().is_none() && v["time"]["completed"].is_null() {
                s.parsed.complete = false;
                return Ok(());
            }
            let text = parts
                .iter()
                .filter(|p| p["type"] == "text" && p["synthetic"] != true && p["ignored"] != true)
                .map(|p| p["text"].as_str().ok_or(UNSUPPORTED))
                .collect::<Result<Vec<_>>>()?
                .join("\n");
            s.compaction(&text, &at, field(v, "parentID"))?;
            s.starts.insert(mid.to_owned(), 0);
            return Ok(());
        }
    }
    s.starts.insert(mid.to_owned(), s.parsed.turns.len());
    if role == "user" && real_user_message(v) && s.fallback_title.is_none() {
        let text = parts
            .iter()
            .filter(|part| {
                part["type"] == "text" && part["synthetic"] != true && part["ignored"] != true
            })
            .filter_map(|part| part["text"].as_str())
            .filter(|text| !native::runtime_text(text))
            .collect::<Vec<_>>()
            .join("\n");
        s.fallback_title = fallback_title_from_text(&text, field(v, "sessionID"));
    }
    if role == "user" {
        for marker in parts.iter().filter(|p| p["type"] == "compaction") {
            if let Some(first) = marker["tail_start_id"].as_str() {
                s.tails.insert(mid.to_owned(), first.to_owned());
            }
        }
    }
    if role == "assistant" && parts.is_empty() && v["error"].is_null() {
        s.parsed.complete = false;
    }
    project_parts(s, role, &parts, &at)?;
    message_error(s, v, &at);
    Ok(())
}

fn v2_message(s: &mut Snapshot, kind: &str, v: &Value, mid: &str, created: i64) -> Result<()> {
    let at = at(v, created);
    match kind {
        "user" => {
            if real_user_message(v) && s.fallback_title.is_none() {
                s.fallback_title = v["text"]
                    .as_str()
                    .and_then(|text| fallback_title_from_text(text, field(v, "sessionID")));
            }
            let mut blocks = vec![];
            if let Some(text) = v["text"].as_str() {
                blocks.push(json!({"type":"text","text":text}));
            }
            if let Some(files) = v.get("files") {
                for f in files.as_array().ok_or(UNSUPPORTED)? {
                    if let (Some(mime), Some(data)) = (f["mime"].as_str(), f["data"].as_str()) {
                        if mime.starts_with("image/") {
                            blocks.push(json!({"type":"input_image","image_url":format!("data:{mime};base64,{data}")}));
                            continue;
                        }
                    }
                    if s.export.is_none() {
                        s.parsed.complete = false;
                    }
                }
            }
            if blocks.is_empty() {
                s.parsed.complete = false;
            }
            s.parsed.blocks("user", &Value::Array(blocks), &at, false);
        }
        "assistant" => {
            if let Some(p) = v["model"]["providerID"].as_str() {
                s.parsed.provider = Some(p.into());
            }
            project_parts(
                s,
                "assistant",
                v["content"].as_array().ok_or(UNSUPPORTED)?,
                &at,
            )?;
            message_error(s, v, &at);
        }
        "shell" => {
            let input = json!({"command":v["command"].as_str().ok_or(UNSUPPORTED)?});
            let failed =
                v["output"]["exitCode"].as_i64().is_some_and(|n| n != 0) || !v["error"].is_null();
            let result = v["output"]["output"]
                .as_str()
                .or_else(|| error_text(&v["error"]))
                .ok_or(UNSUPPORTED)?;
            let part = json!({"type":"tool","id":mid,"name":"shell","state":{"input":input,"status":if failed {"error"}else{"completed"},"output":result}});
            project_parts(s, "assistant", &[part], &at)?;
        }
        "compaction" if v["status"] == "completed" => {
            let text = v["summary"]
                .as_str()
                .filter(|s| !s.trim().is_empty())
                .ok_or(UNSUPPORTED)?;
            s.compaction(text, &at, "")?;
        }
        "idle" | "compaction" if !v["error"].is_null() => message_error(s, v, &at),
        "system" | "synthetic" | "skill" | "compaction" | "idle" => (),
        _ => s.parsed.complete = false,
    }
    Ok(())
}

fn flush_blocks(s: &mut Snapshot, role: &str, blocks: &mut Vec<Value>, at: &str) {
    if !blocks.is_empty() {
        s.parsed
            .blocks(role, &Value::Array(std::mem::take(blocks)), at, false);
    }
}

fn project_parts(s: &mut Snapshot, role: &str, parts: &[Value], at: &str) -> Result<()> {
    let mut blocks = vec![];
    for p in parts {
        if p["synthetic"] == true || p["ignored"] == true {
            continue;
        }
        match field(p, "type") {
            "text" => {
                blocks.push(json!({"type":"text","text":p["text"].as_str().ok_or(UNSUPPORTED)?}))
            }
            "reasoning" => blocks.push(json!({"type":"thinking"})),
            "file" => {
                let mime = field(p, "mime");
                let url = field(p, "url");
                if role == "user"
                    && mime.starts_with("image/")
                    && url
                        .strip_prefix("data:")
                        .and_then(|s| s.split_once(";base64,"))
                        .is_some_and(|(m, _)| m == mime)
                {
                    blocks.push(json!({"type":"input_image","image_url":url}));
                } else if s.export.is_none() {
                    s.parsed.complete = false;
                }
            }
            "tool" if role == "assistant" => tool_part(s, p, &mut blocks, at)?,
            "step-start" | "step-finish" | "snapshot" | "patch" | "agent" | "compaction" => (),
            "retry" => message_error(s, p, at),
            _ => s.parsed.complete = false,
        }
    }
    flush_blocks(s, role, &mut blocks, at);
    Ok(())
}

fn tool_part(s: &mut Snapshot, p: &Value, blocks: &mut Vec<Value>, at: &str) -> Result<()> {
    let name = p["tool"]
        .as_str()
        .or_else(|| p["name"].as_str())
        .ok_or(UNSUPPORTED)?;
    let id = p["callID"]
        .as_str()
        .or_else(|| p["id"].as_str())
        .filter(|x| !x.is_empty())
        .ok_or(UNSUPPORTED)?;
    let state = &p["state"];
    let input = &state["input"];
    let is_shell = matches!(name, "bash" | "shell");
    let started = state["time"]["start"]
        .as_i64()
        .or_else(|| p["time"]["created"].as_i64())
        .map(timestamp);
    let finished = state["time"]["end"]
        .as_i64()
        .or_else(|| p["time"]["completed"].as_i64())
        .map(timestamp);
    if s.export.is_some() {
        blocks
            .push(json!({"type":"tool_use","name":if is_shell {"Bash"} else {name},"input":input}));
    } else {
        flush_blocks(s, "assistant", blocks, at);
        let call = input["command"]
            .as_str()
            .filter(|cmd| is_shell && !cmd.trim().is_empty() && cmd.len() <= 65536)
            .map(|cmd| shell::Part::Call {
                command: cmd.to_owned(),
                workdir: field(input, "workdir").to_owned(),
            });
        s.parsed.note(
            "call",
            id,
            name,
            input,
            started.as_deref().unwrap_or(at),
            call,
        );
    }
    let failed = match field(state, "status") {
        "completed" => is_shell && state["metadata"]["exit"].as_i64().is_some_and(|n| n != 0),
        "error" => true,
        "pending" | "running" => {
            s.parsed.complete = false;
            return Ok(());
        }
        _ => return Err(UNSUPPORTED),
    };
    let mut words = vec![];
    if let Some(out) = state["output"].as_str() {
        words.push(out);
    }
    if let Some(content) = state.get("content") {
        for block in content.as_array().ok_or(UNSUPPORTED)? {
            if block["type"] == "text" {
                words.push(block["text"].as_str().ok_or(UNSUPPORTED)?);
            }
        }
    }
    if failed {
        if let Some(error) = error_text(&state["error"]) {
            words.push(error);
        }
    }
    let body = if state["time"]["compacted"].as_i64().is_some_and(|n| n > 0) {
        json!("Tool output omitted after compaction")
    } else {
        json!(words.join("\n"))
    };
    if s.export.is_some() {
        blocks.push(json!({"type":"tool_result","content":body,"is_error":failed}));
    } else {
        s.parsed.note(
            if failed { "error" } else { "result" },
            id,
            name,
            &body,
            finished.as_deref().unwrap_or(at),
            if is_shell {
                shell::output(&body, failed)
            } else {
                None
            },
        );
    }
    Ok(())
}

// Open legacy directories one component at a time. Each new handle confines
// its children, even if a project or session directory is concurrently moved.
fn directory(home: &Dir, relative: &Path) -> Result<Option<Dir>> {
    let mut dir = home.try_clone().map_err(|_| FAILED)?;
    for component in relative.components() {
        let std::path::Component::Normal(name) = component else {
            return Err(STALE);
        };
        match dir.symlink_metadata(name) {
            Ok(m) if m.is_dir() => (),
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
            _ => return Err(STALE),
        }
        dir = dir.open_dir(name).map_err(|_| STALE)?;
    }
    Ok(Some(dir))
}

fn safe_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 128
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
}
// The official importer also accepts shorter, prefixed IDs. Source IDs must
// be usable as one local filename component in every supported store.
fn valid_id(id: &str) -> bool {
    id.strip_prefix("ses_").is_some_and(safe_name)
}

fn read_json(dir: &Dir, name: &str, limit: usize) -> Result<Vec<u8>> {
    let mut options = cap_std::fs::OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use cap_std::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    }
    #[cfg(windows)]
    {
        use cap_std::fs::OpenOptionsExt;
        options.custom_flags(windows_sys::Win32::Storage::FileSystem::FILE_FLAG_OPEN_REPARSE_POINT);
    }
    if !dir.symlink_metadata(name).is_ok_and(|m| m.is_file()) {
        return Err(STALE);
    }
    let file = dir.open_with(name, &options).map_err(|_| STALE)?;
    let (bytes, whole) = compression::prefix(file, Path::new(name), limit)?;
    whole.then_some(bytes).ok_or(LIMIT)
}

fn legacy_list(agent: Agent, root: &Path, home: &Dir) -> Result<(Vec<FileEntry>, bool)> {
    let base = Path::new("storage/session");
    let Some(sessions) = directory(home, base)? else {
        return Ok((vec![], false));
    };
    let mut files = vec![];
    let mut partial = false;
    let mut visited = 0;
    for project in sessions.entries().map_err(|_| FAILED)? {
        visited += 1;
        if visited > LIST_LIMIT {
            return Err(LIMIT);
        }
        let project = project.map_err(|_| FAILED)?;
        let name = project.file_name();
        let Some(name) = name.to_str().filter(|s| safe_name(s)) else {
            continue;
        };
        if !project.file_type().map_err(|_| FAILED)?.is_dir() {
            partial = true;
            continue;
        }
        let Some(dir) = directory(&sessions, Path::new(name))? else {
            partial = true;
            continue;
        };
        for f in dir.entries().map_err(|_| FAILED)? {
            visited += 1;
            if visited > LIST_LIMIT {
                return Err(LIMIT);
            }
            let f = f.map_err(|_| FAILED)?;
            let filename = f.file_name();
            let Some((filename, id)) = filename.to_str().and_then(|n| {
                Some((
                    n,
                    compression::logical(Path::new(n))
                        .to_str()?
                        .strip_suffix(".json")?,
                ))
            }) else {
                continue;
            };
            if !valid_id(id) || !f.file_type().map_err(|_| FAILED)?.is_file() {
                partial = true;
                continue;
            }
            let header = read_json(&dir, filename, 1 << 20)
                .and_then(|b| serde_json::from_slice::<Value>(&b).map_err(|_| UNSUPPORTED));
            let Ok(header) = header else {
                partial = true;
                continue;
            };
            if header["id"] != id {
                partial = true;
                continue;
            }
            let updated = header["time"]["updated"]
                .as_u64()
                .or_else(|| header["time"]["created"].as_u64())
                .unwrap_or(0);
            let mut file = entry(
                agent,
                root,
                id.to_owned(),
                base.join(name).join(filename),
                updated / 1000,
            );
            file.summary = Some((
                header["title"].as_str().map(str::to_owned),
                header["directory"].as_str().map(str::to_owned),
            ));
            files.push(file);
        }
    }
    compression::prefer_plain(&mut files, |file| &file.path);
    Ok((files, partial))
}

type Stamp = Option<(cap_std::time::SystemTime, u64)>;
fn stamp(home: &Dir, path: &Path) -> Result<Stamp> {
    match home.symlink_metadata(path) {
        Ok(m) if m.is_file() || m.is_dir() => {
            Ok(Some((m.modified().map_err(|_| FAILED)?, m.len())))
        }
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
        _ => Err(STALE),
    }
}

struct Legacy<'a> {
    home: &'a Dir,
    checked: Vec<(PathBuf, Stamp)>,
}
impl Legacy<'_> {
    fn watch(&mut self, path: &Path) -> Result<()> {
        if self.checked.len() > 2 * MAX_ROWS {
            return Err(LIMIT);
        }
        self.checked
            .push((path.to_owned(), stamp(self.home, path)?));
        Ok(())
    }
    fn doc(&mut self, dir: &Dir, path: &Path, id: &str, s: &mut Snapshot) -> Result<Value> {
        self.watch(path)?;
        let name = path.file_name().and_then(|n| n.to_str()).ok_or(STALE)?;
        let v = s.record(id, &read_json(dir, name, MAX_BYTES)?)?;
        if v["id"] != id {
            return Err(STALE);
        }
        Ok(v)
    }
    fn children(&mut self, path: &Path, prefix: &str, s: &mut Snapshot) -> Result<Vec<Value>> {
        self.watch(path)?;
        let Some(dir) = directory(self.home, path)? else {
            return Ok(vec![]);
        };
        let mut entries = vec![];
        for (n, item) in dir.entries().map_err(|_| FAILED)?.enumerate() {
            if n >= MAX_ROWS {
                return Err(LIMIT);
            }
            let item = item.map_err(|_| FAILED)?;
            let name = item.file_name();
            let Some(id) = compression::logical(Path::new(&name))
                .to_str()
                .and_then(|n| n.strip_suffix(".json"))
            else {
                continue;
            };
            if !id.strip_prefix(prefix).is_some_and(safe_name)
                || !item.file_type().map_err(|_| FAILED)?.is_file()
            {
                return Err(STALE);
            }
            entries.push((id.to_owned(), path.join(name)));
        }
        compression::prefer_plain(&mut entries, |(_, file)| file);
        entries
            .into_iter()
            .map(|(id, file)| self.doc(&dir, &file, &id, s))
            .collect()
    }
}

fn legacy_load(home: &Dir, file: &FileEntry, s: &mut Snapshot) -> Result<()> {
    let sid = &file.id;
    let base = Path::new("storage/session");
    let parent = file.path.parent().ok_or(STALE)?;
    let project = parent
        .strip_prefix(base)
        .ok()
        .and_then(Path::to_str)
        .filter(|p| safe_name(p))
        .ok_or(STALE)?;
    if compression::logical(&file.path) != base.join(project).join(format!("{sid}.json")) {
        return Err(STALE);
    }
    let mut legacy = Legacy {
        home,
        checked: vec![],
    };
    let dir = directory(home, parent)?.ok_or(STALE)?;
    let header = legacy.doc(&dir, &file.path, sid, s)?;
    s.revert = header.get("revert").filter(|r| !r.is_null()).cloned();
    s.parsed.title = header["title"].as_str().map(str::to_owned);
    s.parsed.cwd = header["directory"].as_str().map(str::to_owned);
    let mut messages = legacy.children(&Path::new("storage/message").join(sid), "msg_", s)?;
    messages.sort_unstable_by(|a, b| {
        a["time"]["created"]
            .as_i64()
            .cmp(&b["time"]["created"].as_i64())
            .then_with(|| field(a, "id").cmp(field(b, "id")))
    });
    for m in messages {
        let mid = field(&m, "id");
        if m["sessionID"] != sid.as_str() {
            return Err(STALE);
        }
        let parts = legacy.children(&Path::new("storage/part").join(mid), "prt_", s)?;
        for p in &parts {
            if p["messageID"] != mid || p["sessionID"] != sid.as_str() {
                return Err(STALE);
            }
        }
        v1_message(s, mid, &m, parts, 0)?;
    }
    for (path, before) in legacy.checked {
        if stamp(home, &path)? != before {
            return Err(STALE);
        }
    }
    Ok(())
}

pub(in crate::session_manager::history) fn recycle_paths(
    root: &Path,
    home: &Dir,
    file: &FileEntry,
) -> Result<Vec<PathBuf>> {
    if selected(root)? != Store::Legacy {
        return Err(UNSUPPORTED);
    }
    // Validate the complete message/part ownership graph before moving any directories.
    load(Agent::Opencode, root, home, file, None)?;
    let mut paths = vec![file.path.clone()];
    for twin in compression::variants(compression::logical(&file.path)) {
        if twin != file.path && super::super::trash::files::exists(home, &twin)? {
            let (parent, name) = super::super::trash::files::parent(home, &twin)?;
            let bytes = read_json(&parent, &name, 1 << 20)?;
            let value: Value = serde_json::from_slice(&bytes).map_err(|_| UNSUPPORTED)?;
            if value["id"] != file.id {
                return Err(STALE);
            }
            paths.push(twin);
        }
    }
    let messages = Path::new("storage/message").join(&file.id);
    let mut budget = MAX_ROWS;
    if let Some(dir) = directory(home, &messages)? {
        for entry in dir.entries().map_err(|_| FAILED)? {
            budget = budget.checked_sub(1).ok_or(LIMIT)?;
            let entry = entry.map_err(|_| FAILED)?;
            let name = PathBuf::from(entry.file_name());
            let logical = compression::logical(&name);
            if logical.extension().is_none_or(|ext| ext != "json") {
                return Err(UNSUPPORTED);
            }
            let mid = logical
                .file_stem()
                .and_then(|s| s.to_str())
                .filter(|s| s.starts_with("msg_") && safe_name(s))
                .ok_or(UNSUPPORTED)?;
            let bytes = read_json(&dir, name.to_str().ok_or(STALE)?, MAX_BYTES)?;
            let message: Value = serde_json::from_slice(&bytes).map_err(|_| UNSUPPORTED)?;
            if message["id"] != mid || message["sessionID"] != file.id {
                return Err(STALE);
            }
            let path = Path::new("storage/part").join(mid);
            if let Some(parts) = directory(home, &path)? {
                for part in parts.entries().map_err(|_| FAILED)? {
                    budget = budget.checked_sub(1).ok_or(LIMIT)?;
                    let part = part.map_err(|_| FAILED)?;
                    let name = PathBuf::from(part.file_name());
                    let logical = compression::logical(&name);
                    if logical.extension().is_none_or(|ext| ext != "json") {
                        return Err(UNSUPPORTED);
                    }
                    let pid = logical
                        .file_stem()
                        .and_then(|s| s.to_str())
                        .filter(|s| s.starts_with("prt_") && safe_name(s))
                        .ok_or(UNSUPPORTED)?;
                    let bytes = read_json(&parts, name.to_str().ok_or(STALE)?, MAX_BYTES)?;
                    let part: Value = serde_json::from_slice(&bytes).map_err(|_| UNSUPPORTED)?;
                    if part["id"] != pid || part["messageID"] != mid || part["sessionID"] != file.id
                    {
                        return Err(STALE);
                    }
                }
                if !paths.contains(&path) {
                    paths.push(path);
                }
            }
        }
        paths.push(messages);
    }
    let diff = Path::new("storage/session_diff").join(format!("{}.json", file.id));
    for path in compression::variants(&diff) {
        if super::super::trash::files::exists(home, &path)? {
            paths.push(path);
        }
    }
    if selected(root)? != Store::Legacy {
        return Err(STALE);
    }
    Ok(paths)
}

#[cfg(test)]
mod tests {
    use super::*;
    use rusqlite::params;
    use serde_json::json;
    use std::fs;

    const A: &str = "ses_0123456789abcdefABCDEFGHIJ";
    const B: &str = "ses_1123456789abcdefABCDEFGHIJ";
    const IMAGE: &str = "data:image/png;base64,iVBORw0KGgo=";
    const V1: &str = "CREATE TABLE session(id TEXT PRIMARY KEY,title TEXT,directory TEXT,time_created INTEGER,time_updated INTEGER,revert TEXT);
        CREATE TABLE message(id TEXT PRIMARY KEY,session_id TEXT,time_created INTEGER,data TEXT);
        CREATE INDEX messages ON message(session_id,time_created,id);
        CREATE TABLE part(id TEXT PRIMARY KEY,message_id TEXT,session_id TEXT,data TEXT);
        CREATE INDEX parts ON part(message_id,id);";
    const V2: &str = "CREATE TABLE session_v2(id TEXT PRIMARY KEY,title TEXT,directory TEXT,time_created INTEGER,time_updated INTEGER);
        CREATE TABLE session_message(id TEXT PRIMARY KEY,session_id TEXT,type TEXT,seq INTEGER,time_created INTEGER,data TEXT);
        CREATE INDEX messages2 ON session_message(session_id,seq);
        CREATE TABLE kv(key TEXT PRIMARY KEY,value TEXT);";

    fn fixture() -> (tempfile::TempDir, Dir) {
        let dir = tempfile::tempdir().unwrap();
        let home = store(dir.path()).unwrap();
        (dir, home)
    }
    fn list(root: &Path, home: &Dir) -> Vec<FileEntry> {
        let (rows, partial) = entries(Agent::Opencode, root, home).unwrap();
        assert!(!partial);
        rows
    }

    // Never let a developer's configured OPENCODE_DB enter source-reader tests.
    // A subprocess keeps the setting isolated from concurrent tests.
    fn isolated() -> bool {
        if std::env::var_os("OPENCODE_DB").is_none() {
            return true;
        }
        let thread = std::thread::current();
        assert!(std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", thread.name().unwrap()])
            .env_remove("OPENCODE_DB")
            .status()
            .unwrap()
            .success());
        false
    }

    #[test]
    fn desktop_split_assistant_parts_preserve_order_and_session_scope() {
        if !isolated() {
            return;
        }
        let (dir, home) = fixture();
        let root = dir.path();
        let db = Connection::open(root.join("opencode.db")).unwrap();
        db.execute_batch(V2).unwrap();
        db.execute_batch("CREATE TABLE session_part(message_id TEXT,session_id TEXT,ordinal INTEGER,type TEXT,data TEXT,PRIMARY KEY(message_id,ordinal))").unwrap();
        db.execute(
            "INSERT INTO session_v2 VALUES(?,'title','/project',1,3)",
            [A],
        )
        .unwrap();
        for (id, kind, seq, data) in [
            ("q", "user", 1, json!({"text":"Question"})),
            ("a", "assistant", 2, json!({"content":[]})),
            (
                "b",
                "assistant",
                3,
                json!({"content":[{"type":"text","text":"Inline"}]}),
            ),
        ] {
            db.execute(
                "INSERT INTO session_message VALUES(?,?,?,?,1,?)",
                params![id, A, kind, seq, data.to_string()],
            )
            .unwrap();
        }
        for (id, session, ordinal, kind, text) in [
            ("a", A, 2, "text", "Second"),
            ("a", A, 0, "reasoning", "Hidden"),
            ("a", A, 1, "text", "First"),
            ("a", B, 3, "text", "Other"),
            ("b", A, 0, "text", "Duplicate"),
        ] {
            db.execute(
                "INSERT INTO session_part VALUES(?,?,?,?,?)",
                params![
                    id,
                    session,
                    ordinal,
                    kind,
                    json!({"type":kind,"text":text}).to_string()
                ],
            )
            .unwrap();
        }
        let file = &list(root, &home)[0];
        let (parsed, _) = load(Agent::Opencode, root, &home, file, None).unwrap();
        let words: Vec<_> = parsed
            .turns
            .iter()
            .flat_map(|turn| turn.text.split_whitespace())
            .collect();
        assert_eq!(words, ["Question", "First", "Second", "Inline"]);
        db.execute(
            "UPDATE session_part SET type='text' WHERE ordinal=0 AND message_id='a'",
            [],
        )
        .unwrap();
        assert!(load(Agent::Opencode, root, &home, file, None).is_err());
    }

    #[test]
    fn desktop_117_reads_projected_messages_from_the_shared_session_header() {
        if !isolated() {
            return;
        }
        let (dir, home) = fixture();
        let root = dir.path();
        let db = Connection::open(root.join("opencode.db")).unwrap();
        db.execute_batch(V1).unwrap();
        db.execute_batch("CREATE TABLE session_message(id TEXT PRIMARY KEY,session_id TEXT REFERENCES session(id),type TEXT,seq INTEGER,time_created INTEGER,data TEXT)").unwrap();
        for sid in [A, B] {
            db.execute(
                "INSERT INTO session VALUES(?,'title','/project',1,3,NULL)",
                [sid],
            )
            .unwrap();
            db.execute(
                "INSERT INTO message VALUES(?,?,1,?)",
                params![sid, sid, r#"{"role":"user"}"#],
            )
            .unwrap();
            db.execute(
                "INSERT INTO part VALUES(?,?,?,?)",
                params![sid, sid, sid, r#"{"type":"text","text":"legacy prompt"}"#],
            )
            .unwrap();
        }
        db.execute(
            "INSERT INTO session_message VALUES('q',?,'user',1,1,?)",
            params![A, r#"{"text":"Question?"}"#],
        )
        .unwrap();
        db.execute("INSERT INTO session_message VALUES('a',?,'assistant',2,2,?)", params![A,r#"{"model":{"providerID":"example","modelID":"fixture"},"cost":0.01,"content":[{"type":"reasoning","text":"internal"},{"type":"text","id":"out","text":"Answer."}]}"#]).unwrap();
        let files = list(root, &home);
        assert_eq!(files.len(), 2);
        for file in files {
            let (p, _) = load(Agent::Opencode, root, &home, &file, None).unwrap();
            let texts: Vec<_> = p.turns.iter().map(|t| t.text.as_str()).collect();
            if file.id == A {
                assert_eq!(texts, ["Question?", "Answer."]);
                assert_eq!(
                    card_usage(root, &home, &file).unwrap(),
                    (Some("fixture".into()), Some("0.01".into()))
                );
            } else {
                assert_eq!(texts, ["legacy prompt"]);
            }
        }
    }

    #[test]
    fn selected_long_sqlite_session_reads_all_parts() {
        if !isolated() {
            return;
        }
        let (dir, home) = fixture();
        let db = Connection::open(dir.path().join("opencode.db")).unwrap();
        db.execute_batch(V1).unwrap();
        db.execute(
            "INSERT INTO session VALUES(?,'title','/project',1,2,NULL)",
            [A],
        )
        .unwrap();
        db.execute(
            "INSERT INTO message VALUES('msg_a',?,1,?)",
            params![A, json!({"role":"user"}).to_string()],
        )
        .unwrap();
        let padding = "x".repeat(1024 * 1024);
        for i in 0..25 {
            db.execute(
                "INSERT INTO part VALUES(?,'msg_a',?,?)",
                params![
                    format!("prt_{i:02}"),
                    A,
                    json!({"type":"text","text":format!("fact {i}"),"padding":padding}).to_string()
                ],
            )
            .unwrap();
        }
        let file = list(dir.path(), &home).pop().unwrap();
        let (p, _) = load(Agent::Opencode, dir.path(), &home, &file, None).unwrap();
        assert!(p.complete);
        assert!(p.turns.last().unwrap().text.contains("fact 24"));
    }

    #[test]
    fn card_usage_reads_authoritative_sqlite_layout() {
        if !isolated() {
            return;
        }
        let (dir, home) = fixture();
        let db = Connection::open(dir.path().join("opencode.db")).unwrap();
        db.execute_batch(V1).unwrap();
        db.execute(
            "INSERT INTO session VALUES(?,'title','/project',1,2,NULL)",
            [A],
        )
        .unwrap();
        for (id, model, cost) in [
            ("one", "model-one", "0.01"),
            ("two", "model-two · Fixture", "0.12"),
        ] {
            db.execute(
                "INSERT INTO message VALUES(?,?,?,?)",
                params![
                    id,
                    A,
                    if id == "one" { 1 } else { 2 },
                    format!(r#"{{"role":"assistant","modelID":"{model}","cost":{cost}}}"#)
                ],
            )
            .unwrap();
        }
        let f = list(dir.path(), &home).pop().unwrap();
        assert_eq!(
            card_usage(dir.path(), &home, &f).unwrap(),
            (Some("model-two · Fixture".into()), Some("0.13".into()))
        );
        db.execute_batch(V2).unwrap();
        db.execute(
            "INSERT INTO session_v2 VALUES(?,'title','/project',1,3)",
            [A],
        )
        .unwrap();
        db.execute("INSERT INTO session_message(id,session_id,type,seq,time_created,data) VALUES('msg_a',?,'assistant',1,3,?)",
            params![A,r#"{"model":{"modelID":"model-v2"}}"#]).unwrap();
        let f = list(dir.path(), &home).pop().unwrap();
        assert_eq!(
            card_usage(dir.path(), &home, &f).unwrap(),
            (Some("model-v2".into()), None)
        );
    }

    #[test]
    fn selected_session_reads_live_wal_and_isolates_revisions_and_exports() {
        if !isolated() {
            return;
        }
        let (dir, home) = fixture();
        let root = dir.path();
        let db = rusqlite::Connection::open(root.join("opencode.db")).unwrap();
        db.execute_batch("PRAGMA journal_mode=WAL; PRAGMA wal_autocheckpoint=0;")
            .unwrap();
        db.execute_batch(V1).unwrap();
        for (id, mid) in [(A, "msg_a"), (B, "msg_b")] {
            db.execute(
                "INSERT INTO session VALUES(?,'title','/project',1000,3000,NULL)",
                [id],
            )
            .unwrap();
            db.execute(
                "INSERT INTO message VALUES(?,?,2000,?)",
                params![mid, id, r#"{"role":"user"}"#],
            )
            .unwrap();
            db.execute(
                "INSERT INTO part VALUES(?,?,?,?)",
                params![
                    mid.replace("msg", "prt"),
                    mid,
                    id,
                    json!({"type":"text","text":"first"}).to_string()
                ],
            )
            .unwrap();
        }
        db.execute(
            "INSERT INTO part VALUES('prt_i','msg_a',?,?)",
            params![
                A,
                json!({"type":"file","mime":"image/png","url":IMAGE}).to_string()
            ],
        )
        .unwrap();
        let rows = list(root, &home);
        let target = rows.iter().find(|f| f.id == A).unwrap();
        assert_eq!(
            target.summary,
            Some((Some("title".into()), Some("/project".into())))
        );
        assert_eq!(target.modified, 3);
        let read = |mode| load(Agent::Opencode, root, &home, target, mode).unwrap();
        let (p, rev) = read(None);
        assert!(p.complete);
        assert_eq!(p.turns.len(), 1);
        assert_eq!(p.turns[0].images, [IMAGE]);
        db.execute("UPDATE part SET data='bad' WHERE session_id=?", [B])
            .unwrap();
        for mode in [Some(true), Some(false)] {
            let (p, r) = read(mode);
            assert_eq!(r, rev);
            assert_eq!(p.turns[0].text, "first");
            assert!(p.turns[0].images.is_empty());
        }
        db.execute(
            "UPDATE part SET data=? WHERE id='prt_a'",
            [json!({"type":"text","text":"other"}).to_string()],
        )
        .unwrap();
        assert_ne!(read(None).1, rev);
    }

    #[test]
    fn migration_selects_one_layout_and_never_resurrects_a_deleted_session() {
        if !isolated() {
            return;
        }
        let (dir, home) = fixture();
        let root = dir.path();
        let db = rusqlite::Connection::open(root.join("opencode.db")).unwrap();
        db.execute_batch(V1).unwrap();
        for id in [A, B] {
            db.execute("INSERT INTO session VALUES(?,'old','/old',1,2,NULL)", [id])
                .unwrap();
        }
        let old = list(root, &home).into_iter().find(|f| f.id == A).unwrap();
        db.execute_batch(V2).unwrap();
        db.execute("INSERT INTO session_v2 VALUES(?,'new','/v2',1,2)", [A])
            .unwrap();
        let call = json!({"type":"tool","id":"call_xyz","name":"shell","state":{"status":"error","input":{"command":"false","workdir":"/v2","private":"hidden input"},"error":{"message":"fixture failed"}}});
        for (mid, kind, seq, body) in [
            (
                "msg_a",
                "assistant",
                2,
                json!({"content":[{"type":"reasoning","text":"hidden thought"},call]}),
            ),
            (
                "msg_z",
                "user",
                1,
                json!({"text":"question","files":[{"mime":"image/png","data":"iVBORw0KGgo="}]}),
            ),
        ] {
            db.execute(
                "INSERT INTO session_message VALUES(?,?,?,?,1000,?)",
                params![mid, A, kind, seq, body.to_string()],
            )
            .unwrap();
        }
        assert!(matches!(
            load(Agent::Opencode, root, &home, &old, None),
            Err(STALE)
        ));
        let rows = list(root, &home);
        assert_eq!(rows.len(), 2);
        let f = rows.iter().find(|f| f.id == A).unwrap();
        let (p, revision) = load(Agent::Opencode, root, &home, f, None).unwrap();
        assert!(p.complete);
        assert_eq!(p.turns[0].images, [IMAGE]);
        assert!(matches!(
            &p.turns[2].tool.as_ref().unwrap().part,
            Some(shell::Part::Output { failed: true, .. })
        ));
        let (p, r) = load(Agent::Opencode, root, &home, f, Some(true)).unwrap();
        assert_eq!(r, revision);
        let output = p
            .turns
            .iter()
            .map(|t| t.text.as_str())
            .collect::<Vec<_>>()
            .join("\n");
        assert!(output.contains("fixture failed") && output.contains("false"));
        assert!(!output.contains("hidden"));
        db.execute_batch("INSERT INTO kv VALUES('migration.v1-v2','{\"phase\":\"completed\"}')")
            .unwrap();
        assert_eq!(list(root, &home).len(), 1);
        db.execute("DELETE FROM session_v2 WHERE id=?", [A])
            .unwrap();
        assert!(list(root, &home).is_empty());
    }

    #[test]
    fn legacy_checks_embedded_ids_and_switch_to_database() {
        if !isolated() {
            return;
        }
        let (dir, home) = fixture();
        let root = dir.path();
        let session = root.join("storage/session/global");
        let messages = root.join("storage/message").join(A);
        let parts = root.join("storage/part/msg_a");
        for path in [&session, &messages, &parts] {
            fs::create_dir_all(path).unwrap();
        }
        fs::write(
            session.join(format!("{A}.json")),
            json!({"id":A,"title":"legacy","time":{"updated":5000}}).to_string(),
        )
        .unwrap();
        fs::write(
            messages.join("msg_a.json"),
            json!({"id":"msg_a","sessionID":A,"role":"user","time":{"created":2000}}).to_string(),
        )
        .unwrap();
        let part = parts.join("prt_a.json");
        let body = |id| {
            json!({"id":"prt_a","messageID":"msg_a","sessionID":id,"type":"text","text":"legacy question"}).to_string()
        };
        fs::write(&part, body(A)).unwrap();
        fs::write(messages.join("msg_b.json"), json!({"id":"msg_b","sessionID":A,"role":"assistant","time":{"created":3000},"modelID":"Legacy · Provider"}).to_string()).unwrap();
        let f = list(root, &home).pop().unwrap();
        assert_eq!(f.modified, 5);
        assert_eq!(
            card_usage(root, &home, &f).unwrap().0.as_deref(),
            Some("Legacy · Provider")
        );
        let read = || load(Agent::Opencode, root, &home, &f, None);
        assert_eq!(read().unwrap().0.turns[0].text, "legacy question");
        fs::write(&part, body(B)).unwrap();
        assert!(read().is_err());
        fs::write(&part, body(A)).unwrap();
        compression::pack_fixture(&session.join(format!("{A}.json")));
        compression::pack_fixture(&messages.join("msg_a.json"));
        compression::pack_fixture(&part);
        let packed = list(root, &home).pop().unwrap();
        assert_eq!(
            load(Agent::Opencode, root, &home, &packed, None)
                .unwrap()
                .0
                .turns[0]
                .text,
            "legacy question"
        );
        let db = rusqlite::Connection::open(root.join("opencode.db")).unwrap();
        db.execute_batch(V1).unwrap();
        assert!(list(root, &home).is_empty());
        assert!(matches!(read(), Err(STALE)));
    }

    #[test]
    fn revert_and_compaction_keep_only_the_active_history() {
        if !isolated() {
            return;
        }
        let (dir, home) = fixture();
        let root = dir.path();
        let db = rusqlite::Connection::open(root.join("opencode.db")).unwrap();
        db.execute_batch(V1).unwrap();
        db.execute(
            "INSERT INTO session VALUES(?,'title','/project',1,2,?)",
            params![A, r#"{"messageID":"msg_b","partID":"prt_2"}"#],
        )
        .unwrap();
        for (mid, role, summary, n) in [
            ("msg_a", "user", false, 1),
            ("msg_b", "assistant", false, 2),
            ("msg_c", "assistant", true, 3),
        ] {
            db.execute(
                "INSERT INTO message VALUES(?,?,?,?)",
                params![
                    mid,
                    A,
                    n,
                    json!({"role":role,"summary":summary,"finish":"stop"}).to_string()
                ],
            )
            .unwrap();
        }
        for (pid, mid, text) in [
            ("prt_0", "msg_a", "first"),
            ("prt_1", "msg_b", "retained"),
            ("prt_2", "msg_b", "undone"),
            ("prt_3", "msg_c", "compact summary"),
        ] {
            db.execute(
                "INSERT INTO part VALUES(?,?,?,?)",
                params![pid, mid, A, json!({"type":"text","text":text}).to_string()],
            )
            .unwrap();
        }
        let f = list(root, &home).pop().unwrap();
        let read = |export| load(Agent::Opencode, root, &home, &f, export);
        for mode in [None, Some(false), Some(true)] {
            let (p, _) = read(mode).unwrap();
            assert_eq!(
                p.turns.iter().map(|t| t.text.as_str()).collect::<Vec<_>>(),
                ["first", "retained"]
            );
            assert!(!p.is_short());
        }
        db.execute("UPDATE session SET revert=NULL WHERE id=?", [A])
            .unwrap();
        let (p, _) = read(None).unwrap();
        assert_eq!(p.turns.len(), 1);
        assert_eq!(p.turns[0].text, "[Compaction summary]\ncompact summary");
        assert!(!p.is_short());
        for mode in [Some(false), Some(true)] {
            let (p, _) = read(mode).unwrap();
            assert_eq!(p.turns.len(), 1);
            assert_eq!(p.turns[0].text, "[Compaction summary]\ncompact summary");
        }
    }

    #[test]
    fn completed_compaction_retains_its_tail_and_failed_summary_preserves_history() {
        if !isolated() {
            return;
        }
        let (dir, home) = fixture();
        let root = dir.path();
        let db = rusqlite::Connection::open(root.join("opencode.db")).unwrap();
        db.execute_batch(V1).unwrap();
        db.execute(
            "INSERT INTO session VALUES(?,'title','/project',1,2,NULL)",
            [A],
        )
        .unwrap();
        for (seq,(mid,info,part)) in [
            ("msg_a",json!({"role":"user"}),json!({"type":"text","text":"old"})),
            ("msg_b",json!({"role":"user"}),json!({"type":"text","text":"keep"})),
            ("msg_c",json!({"role":"user"}),json!({"type":"compaction","tail_start_id":"msg_b"})),
            ("msg_d",json!({"role":"assistant","parentID":"msg_c","summary":true,"finish":"stop"}),json!({"type":"text","text":"summary"})),
            ("msg_e",json!({"role":"assistant","parentID":"msg_c","summary":true,"finish":"error","error":{"data":{"message":"summary failed"}}}),json!({"type":"text","text":"partial summary"}))
        ].into_iter().enumerate(){
            db.execute("INSERT INTO message VALUES(?,?,?,?)",params![mid,A,seq,info.to_string()]).unwrap();
            db.execute("INSERT INTO part VALUES(?,?,?,?)",params![format!("prt_{seq}"),mid,A,part.to_string()]).unwrap();
        }
        let f = list(root, &home).pop().unwrap();
        let (p, _) = load(Agent::Opencode, root, &home, &f, None).unwrap();
        assert_eq!(p.turns[0].text, "[Compaction summary]\nsummary");
        assert_eq!(p.turns[1].text, "keep");
        assert!(p.turns.last().unwrap().text.contains("summary failed"));
        assert!(!p
            .turns
            .iter()
            .any(|t| t.text == "partial summary" || t.text == "old"));
    }

    #[test]
    fn busy_database_and_malformed_tool_are_uncertain() {
        if !isolated() {
            return;
        }
        let (dir, home) = fixture();
        let root = dir.path();
        let db = rusqlite::Connection::open(root.join("opencode.db")).unwrap();
        db.execute_batch(V1).unwrap();
        db.execute(
            "INSERT INTO session VALUES(?,'lock test','/project',1,2,NULL)",
            [A],
        )
        .unwrap();
        let f = list(root, &home).pop().unwrap();
        db.execute_batch("BEGIN EXCLUSIVE").unwrap();
        assert!(matches!(
            load(Agent::Opencode, root, &home, &f, None),
            Err("sessionHistory.openCodeBusy")
        ));
        db.execute_batch("ROLLBACK").unwrap();
        db.execute(
            "INSERT INTO message VALUES('msg_a',?,1,?)",
            params![A, r#"{"role":"assistant"}"#],
        )
        .unwrap();
        db.execute("INSERT INTO part VALUES('prt_a','msg_a',?,?)",params![A,r#"{"type":"tool","tool":"bash","callID":"call_0","state":{"status":"completed","input":{"command":"false"},"output":"failure","metadata":{"exit":1}}}"#]).unwrap();
        let (p, _) = load(Agent::Opencode, root, &home, &f, None).unwrap();
        assert!(matches!(
            &p.turns[1].tool.as_ref().unwrap().part,
            Some(shell::Part::Output { failed: true, .. })
        ));
        db.execute("UPDATE part SET data='{}' WHERE id='prt_a'", [])
            .unwrap();
        let (p, _) = load(Agent::Opencode, root, &home, &f, None).unwrap();
        assert!(!p.complete);
        assert!(!p.is_short());
    }

    #[cfg(unix)]
    #[test]
    fn legacy_rejects_a_symlink_and_fifo_without_opening_them() {
        use std::os::unix::fs::symlink;
        if !isolated() {
            return;
        }
        let (dir, home) = fixture();
        let root = dir.path();
        let session = root.join("storage/session/global");
        let messages = root.join("storage/message").join(A);
        for p in [&session, &messages] {
            fs::create_dir_all(p).unwrap();
        }
        fs::write(
            session.join(format!("{A}.json")),
            json!({"id":A}).to_string(),
        )
        .unwrap();
        let f = list(root, &home).pop().unwrap();
        let name = messages.join("msg_a.json");
        symlink(root.join("unrelated"), &name).unwrap();
        assert!(matches!(
            load(Agent::Opencode, root, &home, &f, None),
            Err(STALE)
        ));
        fs::remove_file(&name).unwrap();
        use std::os::unix::ffi::OsStrExt;
        let fifo = std::ffi::CString::new(name.as_os_str().as_bytes()).unwrap();
        assert_eq!(unsafe { libc::mkfifo(fifo.as_ptr(), 0o600) }, 0);
        assert!(matches!(
            load(Agent::Opencode, root, &home, &f, None),
            Err(STALE)
        ));
    }

    #[test]
    fn external_database_binding_and_missing_override() {
        // The child gets two fresh paths under a single temporary fixture.
        if let Some(base) = std::env::var_os("VARY_TEST_OC_SOURCE_OVERRIDE_ROOT") {
            let base = PathBuf::from(base);
            let root = base.join("opencode");
            let home = store(&root).unwrap();
            assert_eq!(
                std::env::var_os("OPENCODE_DB"),
                Some(base.join("target.db").into_os_string())
            );
            assert!(list(&root, &home).is_empty());
            let db = rusqlite::Connection::open(base.join("target.db")).unwrap();
            db.execute_batch(V1).unwrap();
            db.execute(
                "INSERT INTO session VALUES(?,'external','/test',1,2,NULL)",
                [A],
            )
            .unwrap();
            let mut f = list(&root, &home).pop().unwrap();
            assert_eq!(f.summary.as_ref().unwrap().0.as_deref(), Some("external"));
            assert!(load(Agent::Opencode, &root, &home, &f, None).is_ok());
            f.path = root.join("opencode.db/session").join(A);
            assert!(matches!(
                load(Agent::Opencode, &root, &home, &f, None),
                Err(STALE)
            ));
            return;
        }
        let tmp = tempfile::tempdir().unwrap();
        let base = tmp.path().canonicalize().unwrap();
        let legacy = base.join("opencode/storage/session/global");
        fs::create_dir_all(&legacy).unwrap();
        fs::write(
            legacy.join(format!("{B}.json")),
            json!({"id":B}).to_string(),
        )
        .unwrap();
        let thread = std::thread::current();
        assert!(std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", thread.name().unwrap()])
            .env("VARY_TEST_OC_SOURCE_OVERRIDE_ROOT", &base)
            .env("OPENCODE_DB", base.join("target.db"))
            .status()
            .unwrap()
            .success());
    }

    #[test]
    #[ignore = "requires an installed OpenCode 1.x CLI in VARY_TEST_OPENCODE"]
    fn installed_cli_import_reads_native_history() {
        assert!(
            std::env::var_os("OPENCODE_DB").is_none(),
            "run with an empty fixture environment"
        );
        let exe = PathBuf::from(std::env::var_os("VARY_TEST_OPENCODE").unwrap());
        assert!(exe.is_absolute());
        let tmp = tempfile::tempdir().unwrap();
        let work = tmp.path().canonicalize().unwrap();
        let root = work.join("data/opencode");
        fs::create_dir_all(&root).unwrap();
        let cli = |args: &[&str]| {
            let mut cmd = std::process::Command::new(&exe);
            cmd.current_dir(&work)
                .env_clear()
                .env("HOME", &work)
                .env("USERPROFILE", &work)
                .env("TMPDIR", &work)
                .env("XDG_DATA_HOME", work.join("data"))
                .env("XDG_CONFIG_HOME", work.join("config"))
                .env("XDG_STATE_HOME", work.join("state"))
                .env("XDG_CACHE_HOME", work.join("cache"))
                .env("OPENCODE_DISABLE_MODELS_FETCH", "1")
                .env("OPENCODE_DISABLE_AUTOUPDATE", "1")
                .env("OPENCODE_DISABLE_PROJECT_CONFIG", "1")
                .env("OPENCODE_PURE", "1")
                .env("NO_COLOR", "1");
            for key in ["PATH", "SystemRoot"] {
                if let Some(value) = std::env::var_os(key) {
                    cmd.env(key, value);
                }
            }
            let out = cmd.args(args).output().unwrap();
            assert!(out.status.success());
            String::from_utf8(out.stdout).unwrap()
        };
        let version = cli(&["--version"]);
        assert!(version.trim().starts_with("1."));
        let sid = "ses_native_import";
        let mid = "msg_0123456789abcdefABCDEFGHIJ";
        let reply = "msg_1123456789abcdefABCDEFGHIJ";
        let doc = json!({"info":{"id":sid,"version":version.trim(),"slug":"fixture","title":"CLI fixture",
            "projectID":"global","directory":work,"time":{"created":1000,"updated":3000}},
            "messages":[{"info":{"id":mid,"sessionID":sid,"time":{"created":1000},"role":"user","agent":"build",
                "model":{"modelID":"fixture","providerID":"fixture"}},"parts":[
                {"id":"prt_0123456789abcdefABCDEFGHIJ","messageID":mid,"sessionID":sid,"type":"text","text":"native prompt"},
                {"id":"prt_1123456789abcdefABCDEFGHIJ","messageID":mid,"sessionID":sid,"type":"file","mime":"image/png","url":IMAGE}]},
                {"info":{"id":reply,"sessionID":sid,"parentID":mid,"role":"assistant","agent":"build","mode":"build",
                    "modelID":"fixture","providerID":"original-provider","cost":0,"path":{"cwd":work,"root":work},
                    "tokens":{"input":0,"output":0,"reasoning":0,"cache":{"read":0,"write":0}},
                    "time":{"created":2000,"completed":3000},"finish":"tool-calls"},
                 "parts":[{"id":"prt_2123456789abcdefABCDEFGHIJ","messageID":reply,"sessionID":sid,
                    "type":"tool","tool":"bash","callID":"call_fixture","state":{"status":"error",
                    "input":{"command":"false","workdir":work},"time":{"start":2000,"end":3000},"error":"native failure"}}]}]});
        fs::write(work.join("import.json"), doc.to_string()).unwrap();
        cli(&["import", "import.json"]);
        let exported: Value = serde_json::from_str(&cli(&["export", sid])).unwrap();
        let home = store(&root).unwrap();
        let f = list(&root, &home).pop().unwrap();
        assert_eq!(f.id, sid);
        let (p, revision) = load(Agent::Opencode, &root, &home, &f, None).unwrap();
        assert!(p.complete);
        assert_eq!(p.title.as_deref(), exported["info"]["title"].as_str());
        assert_eq!(p.turns.len(), 3);
        assert_eq!(p.provider.as_deref(), Some("original-provider"));
        assert!(
            matches!(&p.turns[2].tool.as_ref().unwrap().part,Some(shell::Part::Output{text,failed:true}) if text=="native failure")
        );
        assert_eq!(p.turns[0].text, exported["messages"][0]["parts"][0]["text"]);
        assert_eq!(p.turns[0].images, [IMAGE]);
        let (p, r) = load(Agent::Opencode, &root, &home, &f, Some(false)).unwrap();
        assert_eq!(r, revision);
        assert_eq!(p.turns.len(), 1);
        assert_eq!(p.turns[0].text, "native prompt");
        assert!(p.turns[0].images.is_empty());
        println!(
            "Native import, export and source read verified with OpenCode {}",
            version.trim()
        );
    }

    #[test]
    fn missing_title_falls_back_to_first_valid_user_message_in_v2_v1_and_legacy() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();

        // 1. SQLite v2 layout: skips runtime/empty/punctuation user messages, picks first valid one
        let db_path = root.join("opencode.db");
        let db = Connection::open(&db_path).unwrap();
        db.execute_batch(
            "CREATE TABLE session_v2(id TEXT PRIMARY KEY,title TEXT,directory TEXT,time_created INTEGER,time_updated INTEGER);
             CREATE TABLE session_message(id TEXT PRIMARY KEY,session_id TEXT,type TEXT,seq INTEGER,time_created INTEGER,data TEXT);",
        )
        .unwrap();
        db.execute(
            "INSERT INTO session_v2 VALUES('ses_v2_missing','','/project',1000,2000)",
            [],
        )
        .unwrap();
        db.execute(
            "INSERT INTO session_message VALUES('m1','ses_v2_missing','user',1,1001,?)",
            [json!({"id":"m1","sessionID":"ses_v2_missing","type":"user","text":"<system-reminder>ignore</system-reminder>"}).to_string()],
        )
        .unwrap();
        db.execute(
            "INSERT INTO session_message VALUES('m2','ses_v2_missing','user',2,1002,?)",
            [
                json!({"id":"m2","sessionID":"ses_v2_missing","type":"user","text":"   ...   "})
                    .to_string(),
            ],
        )
        .unwrap();
        db.execute(
            "INSERT INTO session_message VALUES('m3','ses_v2_missing','user',3,1003,?)",
            [json!({"id":"m3","sessionID":"ses_v2_missing","type":"user","text":"  First valid v2 prompt  "}).to_string()],
        )
        .unwrap();
        db.execute(
            "INSERT INTO session_v2 VALUES('ses_v2_named','Explicit v2 title','/project',1000,2000)",
            [],
        )
        .unwrap();
        db.execute(
            "INSERT INTO session_message VALUES('m4','ses_v2_named','user',1,1001,?)",
            [json!({"id":"m4","sessionID":"ses_v2_named","type":"user","text":"Should not overwrite explicit title"}).to_string()],
        )
        .unwrap();
        drop(db);

        let home = store(root).unwrap();
        let files = list(root, &home);
        let missing_v2 = files.iter().find(|f| f.id == "ses_v2_missing").unwrap();
        let named_v2 = files.iter().find(|f| f.id == "ses_v2_named").unwrap();

        let (_, _, fallback_v2) = card_metadata(root, &home, missing_v2, true).unwrap();
        assert_eq!(fallback_v2.as_deref(), Some("First valid v2 prompt"));
        let (parsed_v2, _) = load(Agent::Opencode, root, &home, missing_v2, None).unwrap();
        assert_eq!(parsed_v2.title.as_deref(), Some("First valid v2 prompt"));

        let (_, _, named_fallback) = card_metadata(root, &home, named_v2, false).unwrap();
        assert_eq!(named_fallback, None);
        let (parsed_named, _) = load(Agent::Opencode, root, &home, named_v2, None).unwrap();
        assert_eq!(parsed_named.title.as_deref(), Some("Explicit v2 title"));

        // 2. SQLite v1 layout: skips synthetic/ignored parts and picks first valid user message
        fs::remove_file(&db_path).unwrap();
        let db = Connection::open(&db_path).unwrap();
        db.execute_batch(
            "CREATE TABLE session(id TEXT PRIMARY KEY,title TEXT,directory TEXT,time_created INTEGER,time_updated INTEGER,revert TEXT);
             CREATE TABLE message(id TEXT PRIMARY KEY,session_id TEXT,time_created INTEGER,data TEXT);
             CREATE TABLE part(id TEXT PRIMARY KEY,message_id TEXT,session_id TEXT,data TEXT);",
        )
        .unwrap();
        db.execute(
            "INSERT INTO session VALUES('ses_v1_missing',NULL,'/project',1000,2000,NULL)",
            [],
        )
        .unwrap();
        db.execute(
            "INSERT INTO message VALUES('msg_1','ses_v1_missing',1001,?)",
            [json!({"id":"msg_1","sessionID":"ses_v1_missing","role":"user"}).to_string()],
        )
        .unwrap();
        db.execute(
            "INSERT INTO part VALUES('prt_1','msg_1','ses_v1_missing',?)",
            [json!({"id":"prt_1","messageID":"msg_1","sessionID":"ses_v1_missing","type":"text","synthetic":true,"text":"Synthetic prompt"}).to_string()],
        )
        .unwrap();
        db.execute(
            "INSERT INTO message VALUES('msg_2','ses_v1_missing',1002,?)",
            [json!({"id":"msg_2","sessionID":"ses_v1_missing","role":"user"}).to_string()],
        )
        .unwrap();
        db.execute(
            "INSERT INTO part VALUES('prt_2','msg_2','ses_v1_missing',?)",
            [json!({"id":"prt_2","messageID":"msg_2","sessionID":"ses_v1_missing","type":"text","text":"First valid v1 prompt"}).to_string()],
        )
        .unwrap();
        drop(db);

        let home = store(root).unwrap();
        let files = list(root, &home);
        let missing_v1 = files.iter().find(|f| f.id == "ses_v1_missing").unwrap();
        let (_, _, fallback_v1) = card_metadata(root, &home, missing_v1, true).unwrap();
        assert_eq!(fallback_v1.as_deref(), Some("First valid v1 prompt"));
        let (parsed_v1, _) = load(Agent::Opencode, root, &home, missing_v1, None).unwrap();
        assert_eq!(parsed_v1.title.as_deref(), Some("First valid v1 prompt"));

        // 3. Legacy JSON layout
        fs::remove_file(&db_path).unwrap();
        let session_dir = root.join("storage/session/proj_1");
        let msg_dir = root.join("storage/message/ses_legacy_missing");
        let part_dir = root.join("storage/part/msg_legacy_1");
        fs::create_dir_all(&session_dir).unwrap();
        fs::create_dir_all(&msg_dir).unwrap();
        fs::create_dir_all(&part_dir).unwrap();
        fs::write(
            session_dir.join("ses_legacy_missing.json"),
            json!({"id":"ses_legacy_missing","title":"","directory":"/project","time":{"created":1000,"updated":2000}}).to_string(),
        )
        .unwrap();
        fs::write(
            msg_dir.join("msg_legacy_1.json"),
            json!({"id":"msg_legacy_1","sessionID":"ses_legacy_missing","role":"user","time":{"created":1001}}).to_string(),
        )
        .unwrap();
        fs::write(
            part_dir.join("prt_legacy_1.json"),
            json!({"id":"prt_legacy_1","messageID":"msg_legacy_1","sessionID":"ses_legacy_missing","type":"text","text":"First valid legacy prompt"}).to_string(),
        )
        .unwrap();

        let home = store(root).unwrap();
        let files = list(root, &home);
        let missing_legacy = files.iter().find(|f| f.id == "ses_legacy_missing").unwrap();
        let (_, _, fallback_legacy) = card_metadata(root, &home, missing_legacy, true).unwrap();
        assert_eq!(
            fallback_legacy.as_deref(),
            Some("First valid legacy prompt")
        );
        let (parsed_legacy, _) = load(Agent::Opencode, root, &home, missing_legacy, None).unwrap();
        assert_eq!(
            parsed_legacy.title.as_deref(),
            Some("First valid legacy prompt")
        );
    }
}

#[cfg(test)]
#[path = "opencode_title_tests.rs"]
mod title_tests;

#[cfg(test)]
#[path = "opencode_cost_tests.rs"]
mod cost_tests;

#[cfg(test)]
#[path = "opencode_attribution_tests.rs"]
mod attribution_tests;

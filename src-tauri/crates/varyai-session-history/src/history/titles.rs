//! Optional display metadata. Only resolve names for rows already discovered in the granted home.
use super::{Agent, Dir, Path, Row};
use serde::Deserialize;
use std::io::{Read, Seek, SeekFrom};

pub(super) fn label(value: &str, id: &str) -> Option<String> {
    let s = value.trim();
    (!s.is_empty() && !s.eq_ignore_ascii_case(id)).then(|| s.chars().take(120).collect())
}

pub(super) fn tail(home: &Dir, path: &Path, limit: usize) -> Option<Vec<u8>> {
    if !home.symlink_metadata(path).ok()?.is_file() {
        return None;
    }
    let mut f = home.open(path).ok()?;
    let size = f.metadata().ok()?.len();
    let start = size.saturating_sub(limit as u64 + 1);
    f.seek(SeekFrom::Start(start)).ok()?;
    let mut bytes = Vec::new();
    f.take(limit as u64 + 1).read_to_end(&mut bytes).ok()?;
    if start != 0 {
        let pos = bytes.iter().position(|b| *b == b'\n')?;
        bytes.drain(..=pos);
    }
    Some(bytes)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ClaudeTitle<'a> {
    r#type: &'a str,
    session_id: Option<&'a str>,
    custom_title: Option<String>,
    ai_title: Option<String>,
    summary: Option<String>,
    last_prompt: Option<String>,
    is_sidechain: Option<bool>,
}

pub(super) fn usable_prompt(text: &str) -> bool {
    text.chars().any(char::is_alphanumeric) && !super::native::runtime_text(text)
}

pub(super) fn claude(id: &str, head: &[u8], end: &[u8]) -> Option<String> {
    let (mut custom, mut generated, mut summary, mut prompt) = (None, None, None, None);
    for line in head
        .split(|b| *b == b'\n')
        .chain(end.split(|b| *b == b'\n'))
    {
        let Ok(entry) = serde_json::from_slice::<ClaudeTitle>(line) else {
            continue;
        };
        if entry.session_id.is_some_and(|s| s != id) || entry.is_sidechain == Some(true) {
            continue;
        }
        match entry.r#type {
            "custom-title" => custom = entry.custom_title.and_then(|s| label(&s, id)),
            "ai-title" => generated = entry.ai_title.and_then(|s| label(&s, id)),
            "summary" => summary = entry.summary.and_then(|s| label(&s, id)),
            "last-prompt" => {
                if let Some(value) = entry.last_prompt.filter(|s| usable_prompt(s)) {
                    prompt = label(&value, id);
                }
            }
            _ => (),
        }
    }
    custom.or(generated).or(summary).or(prompt)
}

#[derive(Deserialize)]
struct IndexName<'a> {
    id: &'a str,
    thread_name: String,
}

pub(super) fn codex_title(home: &Dir, root: &Path, id: &str) -> Option<String> {
    let index = tail(home, Path::new("session_index.jsonl"), 256 * 1024).unwrap_or_default();
    let indexed = index
        .split(|b| *b == b'\n')
        .filter_map(|line| {
            let entry = serde_json::from_slice::<IndexName>(line).ok()?;
            (entry.id == id)
                .then(|| label(&entry.thread_name, id))
                .flatten()
        })
        .next_back();
    let db = super::metadata_db::Database::open(
        &root.join(varyai_backend::codex_state_db::CODEX_STATE_DB_FILENAME),
    )
    .ok();
    let (explicit, generated): (Option<String>, Option<String>) = db
        .as_ref()
        .and_then(|db| {
            db.conn.busy_timeout(std::time::Duration::ZERO).ok()?;
            db.conn
                .prepare("SELECT substr(name,1,120), substr(title,1,120) FROM threads WHERE id=?1")
                .or_else(|_| {
                    db.conn
                        .prepare("SELECT NULL, substr(title,1,120) FROM threads WHERE id=?1")
                })
                .ok()?
                .query_row([id], |row| Ok((row.get(0)?, row.get(1)?)))
                .ok()
        })
        .unwrap_or_default();
    explicit
        .and_then(|value| label(&value, id))
        .or(indexed)
        .or_else(|| generated.and_then(|value| label(&value, id)))
}

pub(super) fn codex<'a>(home: &Dir, root: &Path, rows: impl IntoIterator<Item = &'a mut Row>) {
    let index = tail(home, Path::new("session_index.jsonl"), 256 * 1024).unwrap_or_default();
    let mut names = std::collections::HashMap::new();
    for line in index.split(|b| *b == b'\n') {
        if let Ok(r) = serde_json::from_slice::<IndexName>(line) {
            if let Some(name) = label(&r.thread_name, r.id) {
                names.insert(r.id, name);
            }
        }
    }
    let filename = varyai_backend::codex_state_db::CODEX_STATE_DB_FILENAME;
    let db = super::metadata_db::Database::open(&root.join(filename)).ok();
    let mut stmt = db.as_ref().and_then(|db| {
        let db = &db.conn;
        db.busy_timeout(std::time::Duration::ZERO).ok()?;
        db.prepare("SELECT substr(name,1,120), substr(title,1,120) FROM threads WHERE id=?1")
            .or_else(|_| db.prepare("SELECT NULL, substr(title,1,120) FROM threads WHERE id=?1"))
            .ok()
    });
    let mut models = db.as_ref().and_then(|db| {
        db.conn.prepare(
        "SELECT model FROM threads WHERE id=?1 AND typeof(model)='text' AND length(model)<=4096"
    ).ok()
    });
    let mut tokens_used = db.as_ref().and_then(|db| {
        db.conn
            .prepare(
                "SELECT tokens_used FROM threads WHERE id=?1 AND typeof(tokens_used)='integer' AND tokens_used>0",
            )
            .ok()
    });
    for row in rows {
        let id = &row.native_id;
        if row.native_usage.is_empty() && row.native_total_tokens.is_none() {
            if let Some(total) = tokens_used
                .as_mut()
                .and_then(|s| s.query_row([id], |r| r.get::<_, i64>(0)).ok())
                .and_then(|v| u64::try_from(v).ok())
                .filter(|&v| v > 0)
            {
                row.native_total_tokens = Some(total);
            }
        }
        if row.model.is_none() && row.model_alias.is_none() {
            if let Some(name) = models
                .as_mut()
                .and_then(|s| s.query_row([id], |r| r.get::<_, String>(0)).ok())
            {
                row.model = super::usage::model_name(&name);
                row.model_alias =
                    varyai_backend::services::usage_model_labels::history_alias(&name);
            }
        }
        let (explicit, generated) = stmt
            .as_mut()
            .and_then(|s| {
                s.query_row([id], |r| {
                    Ok((
                        r.get::<_, Option<String>>(0)?,
                        r.get::<_, Option<String>>(1)?,
                    ))
                })
                .ok()
            })
            .unwrap_or_default();
        row.title = explicit
            .and_then(|s| label(&s, id))
            .or_else(|| names.remove(id.as_str()))
            .or_else(|| generated.and_then(|s| label(&s, id)))
            .or_else(|| row.title.take());
    }
}

pub(super) fn model(agent: Agent, id: &str, head: &[u8], tail: &[u8]) -> Option<String> {
    for line in tail
        .split(|b| *b == b'\n')
        .rev()
        .chain(head.split(|b| *b == b'\n').rev())
    {
        let Ok(v) = serde_json::from_slice::<serde_json::Value>(line) else {
            continue;
        };
        let candidate = match agent {
            Agent::Codex if v["type"] == "turn_context" => &v["payload"]["model"],
            Agent::Claude
                if v["type"] == "assistant"
                    && v["sessionId"] == id
                    && v["isSidechain"] != true
                    && v["message"]["role"] == "assistant" =>
            {
                &v["message"]["model"]
            }
            _ => continue,
        };
        if let Some(name) = candidate.as_str().and_then(super::usage::recorded_model) {
            return Some(name);
        }
    }
    None
}

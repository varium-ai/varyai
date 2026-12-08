//! Associate a committed gateway finding with a consented native transcript.
//! Only a process-keyed message fingerprint crosses the background queue.
use super::{load_snapshot, store, usage, walk, Agent, FileEntry, Grant, Result, Turn};
use crate::database::Database;
use crate::proxy::security::identity::{fingerprint, ContentFingerprint};
use cap_std::fs::Dir;
use serde_json::Value;
use std::path::Path;

const TURN_WINDOW_MS: i64 = 60_000;
const MAX_CANDIDATES: usize = 24;
const MAX_TEXT_BYTES: usize = 128 * 1024;

pub(crate) fn session_id(agent: Agent, raw: &str) -> Option<String> {
    if let Some(edition) = crate::services::trae_bridge::shared::Edition::parse(agent.gateway_id())
    {
        return edition.session_id(raw);
    }
    let id = crate::proxy::tool_observation::types::normalized_session_id(Some(raw))?;
    let prefix = usage::audit_prefix(agent);
    let canonical = if id.starts_with(prefix) {
        id
    } else {
        format!("{prefix}{id}")
    };
    (canonical.len() <= 256).then_some(canonical)
}

fn message_key(text: &str) -> Option<ContentFingerprint> {
    let text = text.trim();
    if text.is_empty() || text.len() > MAX_TEXT_BYTES {
        return None;
    }
    fingerprint(text)
}

fn content_key(value: &Value, gemini: bool) -> Option<ContentFingerprint> {
    if let Some(text) = value.as_str() {
        return message_key(text);
    }
    let mut parts = value
        .as_array()?
        .iter()
        .filter(|part| {
            part.get("thought") != Some(&Value::Bool(true))
                && matches!(part["type"].as_str(), None | Some("input_text" | "text"))
        })
        .filter_map(|part| part["text"].as_str())
        .filter(|text| !gemini || !is_gemini_context(text));
    let first = parts.next()?;
    let Some(second) = parts.next() else {
        return message_key(first);
    };
    let mut joined = String::new();
    for part in std::iter::once(first)
        .chain(std::iter::once(second))
        .chain(parts)
    {
        if joined.len().saturating_add(part.len()).saturating_add(1) > MAX_TEXT_BYTES {
            return None;
        }
        if !joined.is_empty() {
            joined.push('\n');
        }
        joined.push_str(part);
    }
    message_key(&joined)
}

// Gemini CLI combines its separately journaled setup turn with the prompt on the wire.
pub(super) fn is_gemini_context(text: &str) -> bool {
    let text = text.trim();
    [
        ("<session_context>", "</session_context>"),
        ("<hook_context>", "</hook_context>"),
    ]
    .iter()
    .any(|(open, close)| text.starts_with(open) && text.ends_with(close))
}

pub(crate) fn request_turn(
    body: &Value,
    turn: &crate::proxy::security::extractor::CurrentTurn,
) -> Option<ContentFingerprint> {
    for name in ["contents", "messages", "input"] {
        let Some(items) = body[name].as_array() else {
            continue;
        };
        if let Some(msg) = turn.index(name).and_then(|index| items.get(index)) {
            return content_key(
                msg.get("parts").or_else(|| msg.get("content"))?,
                name == "contents",
            );
        }
    }
    content_key(
        body.pointer("/chat_context/text")
            .or_else(|| body.get("input"))
            .or_else(|| body.get("prompt"))?,
        false,
    )
}

#[derive(Clone)]
pub(crate) struct Finding {
    pub audit_id: i64,
    pub agent: Agent,
    pub at: i64,
    pub turn: ContentFingerprint,
    pub explicit_id: Option<String>,
}

fn timely(turn: &Turn, at: i64, latest_modified: Option<u64>) -> bool {
    let stamp = if let Ok(time) = chrono::DateTime::parse_from_rfc3339(&turn.at) {
        time.timestamp_millis()
    } else if let Ok(value) = turn.at.parse::<i64>() {
        if value < 10_000_000_000 {
            value.saturating_mul(1000)
        } else {
            value
        }
    } else if let Some((seconds, fraction)) = turn.at.split_once('.') {
        let Ok(seconds) = seconds.parse::<i64>() else {
            return false;
        };
        if fraction.is_empty()
            || !fraction.bytes().all(|b| b.is_ascii_digit())
            || !(0..10_000_000_000).contains(&seconds)
        {
            return false;
        }
        let millis = fraction
            .bytes()
            .chain(std::iter::repeat(b'0'))
            .take(3)
            .fold(0, |v, d| v * 10 + i64::from(d - b'0'));
        seconds * 1000 + millis
    } else if let Some(modified) = latest_modified.filter(|_| turn.at.is_empty()) {
        i64::try_from(modified)
            .unwrap_or_default()
            .saturating_mul(1000)
    } else {
        return false;
    };
    (at.saturating_sub(TURN_WINDOW_MS)..=at.saturating_add(3_000)).contains(&stamp)
}

struct Candidates {
    ids: Vec<Option<String>>,
    ambiguous: Vec<bool>,
    remaining: usize,
}
impl Candidates {
    fn new(count: usize) -> Self {
        Self {
            ids: vec![None; count],
            ambiguous: vec![false; count],
            remaining: MAX_CANDIDATES,
        }
    }
}
fn scan(
    agent: Agent,
    root: &Path,
    dir: &Dir,
    findings: &[Finding],
    candidates: &mut Candidates,
) -> Result<()> {
    let earliest = findings
        .iter()
        .map(|f| f.at)
        .min()
        .ok_or(super::FAILED)?
        .saturating_sub(TURN_WINDOW_MS + 1000)
        / 1000;
    let since = earliest.max(0) as u64;
    let (entries, partial) = match agent {
        Agent::Claude | Agent::Codex | Agent::Pi | Agent::Omp | Agent::Grok | Agent::Opencode => {
            walk(dir, agent, root)?
        }
        _ => super::sources::readonly::recent_entries(agent, root, dir, since)?,
    };
    if partial {
        return Err(super::UNSUPPORTED);
    }
    for file in entries.iter().filter(|e| e.modified >= since) {
        candidates.remaining = candidates
            .remaining
            .checked_sub(1)
            .ok_or(super::UNSUPPORTED)?;
        let parsed = if matches!(agent, Agent::Codex | Agent::Claude) {
            let (bytes, whole) = super::read(dir, &file.path, super::MAX_BYTES)?;
            super::native::decode(agent, &file.id, &bytes, whole)?
        } else {
            load_snapshot(agent, root, dir, file, None)?.0
        };
        match_turns(file, &parsed.turns, findings, candidates);
    }
    Ok(())
}

fn match_turns(
    file: &FileEntry,
    turns: &[Turn],
    findings: &[Finding],
    candidates: &mut Candidates,
) {
    // A shared index or a later assistant write cannot date an undated user turn.
    let journal = file.path.extension().is_some_and(|ext| ext == "jsonl");
    for (index, turn) in turns.iter().enumerate().filter(|(_, t)| t.role == "user") {
        let mut key = None;
        for (i, finding) in findings.iter().enumerate() {
            if finding
                .explicit_id
                .as_ref()
                .is_some_and(|id| id != &file.id)
                || candidates.ambiguous[i]
                || !timely(
                    turn,
                    finding.at,
                    (journal && index + 1 == turns.len()).then_some(file.modified),
                )
            {
                continue;
            }
            if *key.get_or_insert_with(|| message_key(&turn.text)) != Some(finding.turn) {
                continue;
            }
            if candidates.ids[i].as_ref().is_some_and(|id| id != &file.id) {
                candidates.ambiguous[i] = true;
            } else {
                candidates.ids[i] = Some(file.id.clone());
            }
        }
    }
}

fn resolve(agent: Agent, findings: &[Finding]) -> Result<Candidates> {
    let grant = Grant::acquire(agent)?;
    let mut candidates = Candidates::new(findings.len());
    for root in std::iter::once(&grant.root).chain(&grant.additional_roots) {
        scan(agent, root, &store(root)?, findings, &mut candidates)?;
    }
    grant.finish(|| Ok(candidates))
}

fn record(db: &Database, finding: &Finding, owner: Agent, raw: &str) -> rusqlite::Result<usize> {
    let Some(id) = session_id(owner, raw) else {
        return Ok(0);
    };
    let conn = db
        .extension_connection()
        .lock()
        .map_err(|_| rusqlite::Error::InvalidQuery)?;
    conn.execute(
        "INSERT OR IGNORE INTO security_history_redactions(audit_id,app_type,session_id)
        SELECT id,?1,?2 FROM security_audit_logs
        WHERE id=?3 AND app_type=?4 AND action_taken IN ('redact','redact_restore')
          AND ?5 BETWEEN timestamp AND COALESCE(last_seen_at,timestamp)",
        rusqlite::params![
            owner.gateway_id(),
            id,
            finding.audit_id,
            finding.agent.gateway_id(),
            finding.at
        ],
    )
}

pub(crate) fn settle(db: &Database, findings: Vec<Finding>) -> Vec<Finding> {
    let mut by_agent = std::collections::HashMap::<Agent, Vec<Finding>>::new();
    for finding in findings {
        by_agent.entry(finding.agent).or_default().push(finding);
    }
    let mut pending = Vec::new();
    for (agent, group) in by_agent {
        let result = resolve(agent, &group);
        let retry_scan = !matches!(result, Err("sessionHistory.denied"));
        let own = result.ok();
        // Pi and oh-my-pi can share the Pi endpoint. Search both granted
        // journals and discard a turn that appears in both.
        let omp = (agent == Agent::Pi)
            .then(|| resolve(Agent::Omp, &group).ok())
            .flatten();
        for (i, finding) in group.into_iter().enumerate() {
            let own_id = own.as_ref().and_then(|c| c.ids[i].as_deref());
            let omp_id = omp.as_ref().and_then(|c| c.ids[i].as_deref());
            if own.as_ref().is_some_and(|c| c.ambiguous[i])
                || omp.as_ref().is_some_and(|c| c.ambiguous[i])
            {
                continue;
            }
            let target = match (own_id, omp_id) {
                (Some(id), None) => Some((agent, id)),
                (None, Some(id)) if own.is_some() || finding.explicit_id.as_deref() == Some(id) => {
                    Some((Agent::Omp, id))
                }
                _ => None,
            };
            if let Some((owner, id)) = target {
                if record(db, &finding, owner, id).is_err() {
                    pending.push(finding);
                }
            } else if own_id.is_none() && omp_id.is_none() && (retry_scan || omp.is_some()) {
                pending.push(finding);
            }
        }
    }
    pending
}

#[cfg(test)]
#[path = "redaction_tests.rs"]
mod tests;

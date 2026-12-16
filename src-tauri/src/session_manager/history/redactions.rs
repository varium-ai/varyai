//! Associate a committed gateway finding with a consented native transcript.
//! Only a process-keyed message fingerprint crosses the background queue.
use super::{load_snapshot, store, usage, walk, Agent, FileEntry, Grant, Result, Turn};
use crate::database::Database;
use crate::proxy::security::identity::{fingerprint, ContentFingerprint};
use cap_std::fs::Dir;
use serde_json::Value;
use std::path::Path;

const TURN_WINDOW_MS: i64 = 60_000;
const AMBIGUOUS_MARGIN_MS: i64 = 5_000;
const HEADERLESS_REQUEST_SKEW_MS: i64 = 3_000;
// OpenClaw can persist a user turn several seconds before sending the request.
const OPENCLAW_REQUEST_DELAY_MS: i64 = 10_000;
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

fn is_system_reminder(text: &str) -> bool {
    let text = text.trim();
    text.starts_with("<system-reminder") && text.ends_with("</system-reminder>")
}

fn unwrap_user_input(text: &str) -> &str {
    let text = text.trim();
    if let Some(inner) = text.strip_suffix("</user_input>") {
        if let Some(rest) = inner.strip_prefix("<user_input") {
            if let Some((_, body)) = rest.split_once('>') {
                return body.trim();
            }
        }
    }
    text
}

#[cfg(test)]
fn content_key(value: &Value, gemini: bool) -> Option<ContentFingerprint> {
    native_content_key(value, gemini, "")
}

fn native_prompt<'a>(text: &'a str, actor: &str) -> &'a str {
    if actor == "openclaw" {
        return without_openclaw_timestamp(text);
    }
    if matches!(actor, "workbuddy" | "workbuddy-ai") {
        let mut rest = text.trim();
        while rest.starts_with("<system-reminder>") || rest.starts_with("<system-reminder ") {
            let Some((_, remaining)) = rest.split_once("</system-reminder>") else {
                return text;
            };
            rest = remaining.trim_start();
        }
        if let Some(inner) = rest.strip_prefix("<user_query>") {
            if let Some(prompt) = inner.trim_end().strip_suffix("</user_query>") {
                return prompt.trim();
            }
        }
        return text;
    }
    text
}

// OpenClaw stamps user messages at the LLM boundary while its journal stays bare.
// This affects correlation only, never inspection or the forwarded/native text.
fn without_openclaw_timestamp(text: &str) -> &str {
    let trimmed = text.trim();
    let Some(rest) = trimmed.strip_prefix('[') else {
        return text;
    };
    if rest.len() > MAX_TEXT_BYTES {
        return text;
    }
    let Some((stamp, prompt)) = rest.split_once("] ") else {
        return text;
    };
    let Some((day, date_time)) = stamp.split_once(' ') else {
        return text;
    };
    if !matches!(day, "Mon" | "Tue" | "Wed" | "Thu" | "Fri" | "Sat" | "Sun") {
        return text;
    }
    let Some((local, zone)) = date_time.split_once(' ').and_then(|(date, rest)| {
        rest.split_once(' ')
            .map(|(time, zone)| ((date, time), zone))
    }) else {
        return text;
    };
    if zone.is_empty()
        || zone.len() > 64
        || !zone
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"/+-_:".contains(&b))
        || local.0.len() != 10
        || local.1.len() != 5
        || chrono::NaiveDateTime::parse_from_str(
            &format!("{} {}", local.0, local.1),
            "%Y-%m-%d %H:%M",
        )
        .is_err()
        || prompt.trim().is_empty()
    {
        return text;
    }
    prompt
}

fn native_content_key(value: &Value, gemini: bool, actor: &str) -> Option<ContentFingerprint> {
    if let Some(text) = value.as_str() {
        return message_key(super::sources::bosagent::current_input(unwrap_user_input(
            without_native_reminder(native_prompt(text, actor)),
        )));
    }
    let mut parts = value
        .as_array()?
        .iter()
        .filter(|part| {
            part.get("thought") != Some(&Value::Bool(true))
                && matches!(part["type"].as_str(), None | Some("input_text" | "text"))
        })
        .filter_map(|part| part["text"].as_str())
        .filter(|text| !is_system_reminder(text) && (!gemini || !is_gemini_context(text)))
        .filter(|text| {
            let text = text.trim();
            !(actor == "qwen"
                && text.starts_with("<qwen:user-prompt-submit-context>")
                && text.ends_with("</qwen:user-prompt-submit-context>"))
        })
        .map(|text| native_prompt(text, actor))
        .map(without_native_reminder)
        .map(unwrap_user_input)
        .map(super::sources::bosagent::current_input);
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

fn without_native_reminder(text: &str) -> &str {
    let trimmed = text.trim();
    let Some(rest) = trimmed.strip_prefix("<system-reminder>\nToday: ") else {
        return text;
    };
    let Some((reminder, prompt)) = rest.split_once("</system-reminder>\n\n") else {
        return text;
    };
    if reminder.contains("; current working directory: '")
        && reminder.ends_with("'. Do not repeat this information in your reply.\n")
        && !prompt.trim().is_empty()
    {
        prompt
    } else {
        text
    }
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

#[cfg(test)]
fn request_turn(
    body: &Value,
    turn: &crate::proxy::security::extractor::CurrentTurn,
) -> Option<ContentFingerprint> {
    request_turn_for_agent(body, turn, "")
}

pub(crate) fn request_turn_for_agent(
    body: &Value,
    turn: &crate::proxy::security::extractor::CurrentTurn,
    actor: &str,
) -> Option<ContentFingerprint> {
    for name in ["contents", "messages", "input"] {
        let Some(items) = body[name].as_array() else {
            continue;
        };
        if let Some(msg) = turn.index(name).and_then(|index| items.get(index)) {
            return native_content_key(
                msg.get("parts").or_else(|| msg.get("content"))?,
                name == "contents" || actor == "gemini",
                actor,
            );
        }
    }
    native_content_key(
        body.pointer("/chat_context/text")
            .or_else(|| body.get("input"))
            .or_else(|| body.get("prompt"))?,
        false,
        actor,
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

fn timely_delta(turn: &Turn, at: i64, latest_modified: Option<u64>) -> Option<i64> {
    let stamp = if let Ok(time) = chrono::DateTime::parse_from_rfc3339(&turn.at) {
        time.timestamp_millis()
    } else if let Ok(value) = turn.at.parse::<i64>() {
        if value < 10_000_000_000 {
            value.saturating_mul(1000)
        } else {
            value
        }
    } else if let Some((seconds, fraction)) = turn.at.split_once('.') {
        let seconds = seconds.parse::<i64>().ok()?;
        if fraction.is_empty()
            || !fraction.bytes().all(|b| b.is_ascii_digit())
            || !(0..10_000_000_000).contains(&seconds)
        {
            return None;
        }
        let millis = fraction
            .bytes()
            .chain(std::iter::repeat(b'0'))
            .take(3)
            .fold(0, |v, d| v * 10 + i64::from(d - b'0'));
        seconds * 1000 + millis
    } else {
        let modified = latest_modified.filter(|_| turn.at.is_empty())?;
        i64::try_from(modified)
            .unwrap_or_default()
            .saturating_mul(1000)
    };
    (at.saturating_sub(TURN_WINDOW_MS)..=at.saturating_add(3_000))
        .contains(&stamp)
        .then(|| at.saturating_sub(stamp).abs())
}

#[cfg(test)]
fn timely(turn: &Turn, at: i64, latest_modified: Option<u64>) -> bool {
    timely_delta(turn, at, latest_modified).is_some()
}

fn is_affinity_id(agent: Agent, id: &str) -> bool {
    agent == Agent::Hermes && id.starts_with("hermes_gwk_")
}

fn is_headerless_like(finding: &Finding) -> bool {
    finding
        .explicit_id
        .as_deref()
        .is_none_or(|id| is_affinity_id(finding.agent, id))
}

struct Candidates {
    ids: Vec<Option<String>>,
    best_delta: Vec<i64>,
    runner_up_delta: Vec<i64>,
    ambiguous: Vec<bool>,
    remaining: usize,
}
impl Candidates {
    fn attributable_id(&self, index: usize, finding: &Finding) -> Option<&str> {
        let limit = if finding.agent == Agent::Openclaw {
            OPENCLAW_REQUEST_DELAY_MS
        } else {
            HEADERLESS_REQUEST_SKEW_MS
        };
        if is_headerless_like(finding) && self.best_delta[index] > limit {
            return None;
        }
        self.ids[index].as_deref()
    }
    fn new(count: usize) -> Self {
        Self {
            ids: vec![None; count],
            best_delta: vec![i64::MAX; count],
            runner_up_delta: vec![i64::MAX; count],
            ambiguous: vec![false; count],
            remaining: MAX_CANDIDATES,
        }
    }

    fn record(&mut self, index: usize, id: &str, delta: i64) {
        if self.ids[index].as_deref() == Some(id) {
            self.best_delta[index] = self.best_delta[index].min(delta);
        } else if self.ids[index].is_none() {
            self.ids[index] = Some(id.to_owned());
            self.best_delta[index] = delta;
        } else if delta < self.best_delta[index] {
            self.runner_up_delta[index] = self.runner_up_delta[index].min(self.best_delta[index]);
            self.ids[index] = Some(id.to_owned());
            self.best_delta[index] = delta;
        } else {
            self.runner_up_delta[index] = self.runner_up_delta[index].min(delta);
        }
        self.ambiguous[index] = self.runner_up_delta[index]
            <= self.best_delta[index].saturating_add(AMBIGUOUS_MARGIN_MS);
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
        Agent::Claude
        | Agent::Codex
        | Agent::Pi
        | Agent::Omp
        | Agent::Bosagent
        | Agent::Grok
        | Agent::Opencode => walk(dir, agent, root)?,
        _ => super::sources::readonly::recent_entries(agent, root, dir, since)?,
    };
    if partial && entries.is_empty() {
        log::info!(
            "[HistoryRedactions] stage=scan outcome=partial_empty agent={:?}",
            agent
        );
        return Err(super::UNSUPPORTED);
    }
    let hermes_scopes = if agent == Agent::Hermes
        && findings.iter().any(|f| {
            f.explicit_id
                .as_deref()
                .is_some_and(|id| is_affinity_id(agent, id))
        }) {
        super::sources::readonly::hermes_audit_scopes(root, dir)
    } else {
        std::collections::HashMap::new()
    };
    let mut recent_count = 0usize;
    let mut loaded_count = 0usize;
    for file in entries.iter().filter(|e| e.modified >= since) {
        recent_count += 1;
        candidates.remaining = candidates
            .remaining
            .checked_sub(1)
            .ok_or(super::UNSUPPORTED)?;
        let parsed = if agent == Agent::Codex && super::codex_pages::uses_pages(file) {
            let Ok((parsed, _)) = load_snapshot(agent, root, dir, file, None) else {
                continue;
            };
            parsed
        } else if matches!(agent, Agent::Codex | Agent::Claude) {
            let Ok((bytes, whole)) = super::read(dir, &file.path, super::MAX_BYTES) else {
                continue;
            };
            let Ok(parsed) = super::native::decode(agent, &file.id, &bytes, whole) else {
                continue;
            };
            parsed
        } else {
            let Ok((parsed, _)) = load_snapshot(agent, root, dir, file, None) else {
                continue;
            };
            parsed
        };
        loaded_count += 1;
        match_turns_with_scopes(file, &parsed.turns, findings, candidates, &hermes_scopes);
    }
    log::info!(
        "[HistoryRedactions] stage=scan agent={:?} total_entries={} recent_entries={} loaded={} partial={} matched={} ambiguous={}",
        agent,
        entries.len(),
        recent_count,
        loaded_count,
        partial,
        candidates.ids.iter().filter(|id| id.is_some()).count(),
        candidates.ambiguous.iter().filter(|a| **a).count(),
    );
    Ok(())
}

#[cfg(test)]
fn match_turns(
    file: &FileEntry,
    turns: &[Turn],
    findings: &[Finding],
    candidates: &mut Candidates,
) {
    match_turns_with_scopes(file, turns, findings, candidates, &Default::default());
}

fn match_turns_with_scopes(
    file: &FileEntry,
    turns: &[Turn],
    findings: &[Finding],
    candidates: &mut Candidates,
    affinity_scopes: &std::collections::HashMap<String, String>,
) {
    // A shared index or a later assistant write cannot date an undated user turn.
    let journal = super::compression::logical(&file.path)
        .extension()
        .is_some_and(|ext| ext == "jsonl");
    for (index, turn) in turns.iter().enumerate().filter(|(_, t)| t.role == "user") {
        let mut key = None;
        for (i, finding) in findings.iter().enumerate() {
            if let Some(id) = finding.explicit_id.as_deref() {
                if is_affinity_id(finding.agent, id) {
                    let scope = affinity_scopes.get(&file.id);
                    if scope.is_some_and(|scope| scope != id)
                        || (scope.is_none() && affinity_scopes.values().any(|scope| scope == id))
                    {
                        continue;
                    }
                } else if id != file.id {
                    continue;
                }
            }
            let Some(delta) = timely_delta(
                turn,
                finding.at,
                (journal && index + 1 == turns.len()).then_some(file.modified),
            ) else {
                continue;
            };
            // A journal modification time alone cannot establish a delayed submission.
            if finding.agent == Agent::Openclaw
                && finding.explicit_id.is_none()
                && turn.at.is_empty()
                && delta > HEADERLESS_REQUEST_SKEW_MS
            {
                continue;
            }
            if *key.get_or_insert_with(|| message_key(&turn.text)) != Some(finding.turn) {
                continue;
            }
            candidates.record(i, &file.id, delta);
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
    let inserted = conn.execute(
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
    )?;
    drop(conn);
    if inserted > 0 {
        crate::security_events::notify_audit_recorded();
    }
    Ok(inserted)
}

pub(crate) fn settle(db: &Database, findings: Vec<Finding>) -> Vec<Finding> {
    let mut by_agent = std::collections::HashMap::<Agent, Vec<Finding>>::new();
    for finding in findings {
        by_agent.entry(finding.agent).or_default().push(finding);
    }
    let mut pending = Vec::new();
    for (agent, group) in by_agent {
        let result = resolve(agent, &group);
        if let Err(err) = &result {
            log::info!(
                "[HistoryRedactions] stage=settle outcome=resolve_err agent={:?} count={} err={err}",
                agent,
                group.len(),
            );
        }
        let retry_scan = !matches!(result, Err("sessionHistory.denied"));
        let own = result.ok();
        // Pi and oh-my-pi can share the Pi endpoint. Search both granted
        // journals and discard a turn that appears in both.
        let omp = (agent == Agent::Pi)
            .then(|| resolve(Agent::Omp, &group).ok())
            .flatten();
        for (i, finding) in group.into_iter().enumerate() {
            let own_id = own.as_ref().and_then(|c| c.attributable_id(i, &finding));
            let omp_id = omp.as_ref().and_then(|c| c.attributable_id(i, &finding));
            if own.as_ref().is_some_and(|c| c.ambiguous[i])
                || omp.as_ref().is_some_and(|c| c.ambiguous[i])
            {
                if is_headerless_like(&finding) {
                    pending.push(finding);
                }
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
                match record(db, &finding, owner, id) {
                    Ok(inserted) => {
                        log::info!(
                            "[HistoryRedactions] stage=settle outcome=recorded agent={:?} owner={:?} audit_id={} inserted={}",
                            agent,
                            owner,
                            finding.audit_id,
                            inserted,
                        );
                        if inserted == 0 && is_headerless_like(&finding) {
                            pending.push(finding);
                        }
                    }
                    Err(err) => {
                        log::info!(
                            "[HistoryRedactions] stage=settle outcome=record_err agent={:?} audit_id={} err={err}",
                            agent,
                            finding.audit_id,
                        );
                        pending.push(finding);
                    }
                }
            } else if own_id.is_none() && omp_id.is_none() && (retry_scan || omp.is_some()) {
                log::info!(
                    "[HistoryRedactions] stage=settle outcome=unmatched_retry agent={:?} audit_id={}",
                    agent,
                    finding.audit_id,
                );
                pending.push(finding);
            }
        }
    }
    pending
}

#[cfg(test)]
#[path = "redaction_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "openclaw_redaction_tests.rs"]
mod openclaw_tests;

#[cfg(test)]
#[path = "hermes_doubao_redaction_tests.rs"]
mod hermes_doubao_tests;

//! Associate a committed gateway finding with a consented native transcript.
//! Only a process-keyed message fingerprint crosses the background queue.
#[cfg(test)]
use super::usage;
use super::{load_snapshot, store, walk, Agent, FileEntry, Grant, Result, Turn};
#[cfg(test)]
use crate::access::AgentAccessExt;
use cap_std::fs::Dir;
#[cfg(test)]
use serde_json::Value;
use std::path::Path;
use varyai_backend::database::Database;
#[cfg(test)]
use varyai_backend::proxy::security::identity::ContentFingerprint;

const TURN_WINDOW_MS: i64 = 60_000;
const AMBIGUOUS_MARGIN_MS: i64 = 5_000;
const HEADERLESS_REQUEST_SKEW_MS: i64 =
    varyai_backend::agent_plugin::SecurityAuditSpec::DEFAULT_HEADERLESS_SKEW_MS;
const MAX_CANDIDATES: usize = 24;

pub use varyai_backend::session_manager::history_shared::{
    is_gemini_context, message_key, native_content_key, request_turn_for_agent, session_id, Finding,
};

#[cfg(test)]
fn content_key(value: &Value, gemini: bool) -> Option<ContentFingerprint> {
    native_content_key(value, gemini, "")
}

#[cfg(test)]
fn request_turn(
    body: &Value,
    turn: &varyai_backend::proxy::security::extractor::CurrentTurn,
) -> Option<ContentFingerprint> {
    request_turn_for_agent(body, turn, "")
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

fn affinity_id_prefix(agent: Agent) -> Option<&'static str> {
    if let Some(plugin) = crate::plugin::global_history_registry()
        .and_then(|registry| registry.get_for_agent(agent))
    {
        return plugin.history_read().affinity_id_prefix();
    }
    (agent == Agent::Hermes).then_some("hermes_gwk_")
}

fn load_affinity_scopes(
    agent: Agent,
    root: &Path,
    dir: &Dir,
) -> std::collections::HashMap<String, String> {
    if let Some(plugin) = crate::plugin::global_history_registry()
        .and_then(|registry| registry.get_for_agent(agent))
    {
        return plugin.history_read().load_affinity_scopes(root, dir);
    }
    if agent == Agent::Hermes {
        super::sources::readonly::hermes_audit_scopes(root, dir)
    } else {
        std::collections::HashMap::new()
    }
}

fn enforce_default_skew_on_undated_turns(agent: Agent) -> bool {
    if let Some(plugin) = crate::plugin::global_history_registry()
        .and_then(|registry| registry.get_for_agent(agent))
    {
        return plugin.history_read().enforce_default_skew_on_undated_turns();
    }
    agent == Agent::Openclaw
}

fn secondary_redaction_agent(agent: Agent) -> Option<Agent> {
    if let Some(plugin) = crate::plugin::global_history_registry()
        .and_then(|registry| registry.get_for_agent(agent))
    {
        return plugin.history_read().secondary_redaction_agent();
    }
    (agent == Agent::Pi).then_some(Agent::Omp)
}

fn is_affinity_id(agent: Agent, id: &str) -> bool {
    affinity_id_prefix(agent).is_some_and(|prefix| id.starts_with(prefix))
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
        let limit =
            varyai_backend::agent_plugin::security_audit_for(finding.agent.agent_id())
                .headerless_skew_ms;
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
    let strategy = crate::plugin::global_history_registry()
        .and_then(|registry| registry.get_for_agent(agent))
        .map(|plugin| plugin.history_read().redaction_scan_strategy());
    let (entries, partial) = match strategy {
        Some(crate::plugin::HistoryScanStrategy::WalkNativeRoots) => walk(dir, agent, root)?,
        Some(crate::plugin::HistoryScanStrategy::ReadonlyRecentEntries) => {
            super::sources::readonly::recent_entries(agent, root, dir, since)?
        }
        None => match agent {
            Agent::Claude
            | Agent::Codex
            | Agent::Pi
            | Agent::Omp
            | Agent::Bosagent
            | Agent::Grok
            | Agent::Opencode => walk(dir, agent, root)?,
            _ => super::sources::readonly::recent_entries(agent, root, dir, since)?,
        },
    };
    if partial && entries.is_empty() {
        log::info!(
            "[HistoryRedactions] stage=scan outcome=partial_empty agent={:?}",
            agent
        );
        return Err(super::UNSUPPORTED);
    }
    let affinity_scopes = if findings.iter().any(|f| {
        f.explicit_id
            .as_deref()
            .is_some_and(|id| is_affinity_id(agent, id))
    }) {
        load_affinity_scopes(agent, root, dir)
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
        match_turns_with_scopes(file, &parsed.turns, findings, candidates, &affinity_scopes);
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
            if enforce_default_skew_on_undated_turns(finding.agent)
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
        varyai_backend::security_events::notify_audit_recorded();
    }
    Ok(inserted)
}

pub fn settle(db: &Database, findings: Vec<Finding>) -> Vec<Finding> {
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
        // Companion Agents (e.g. Pi and oh-my-pi) can share an endpoint.
        // Search both granted journals and discard a turn that appears in both.
        let secondary_agent = secondary_redaction_agent(agent);
        let secondary = secondary_agent
            .and_then(|companion| resolve(companion, &group).ok());
        for (i, finding) in group.into_iter().enumerate() {
            let own_id = own.as_ref().and_then(|c| c.attributable_id(i, &finding));
            let secondary_id = secondary
                .as_ref()
                .and_then(|c| c.attributable_id(i, &finding));
            if own.as_ref().is_some_and(|c| c.ambiguous[i])
                || secondary.as_ref().is_some_and(|c| c.ambiguous[i])
            {
                if is_headerless_like(&finding) {
                    pending.push(finding);
                }
                continue;
            }
            let target = match (own_id, secondary_id, secondary_agent) {
                (Some(id), None, _) => Some((agent, id)),
                (None, Some(id), Some(companion))
                    if own.is_some() || finding.explicit_id.as_deref() == Some(id) =>
                {
                    Some((companion, id))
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
            } else if own_id.is_none()
                && secondary_id.is_none()
                && (retry_scan || secondary.is_some())
            {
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

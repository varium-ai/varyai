//! Resolve card metadata on the history worker, using only already-listed sessions.
use super::{Agent, Row};
use crate::database::Database;
use crate::proxy::intent::trace::{public_model, HistoryObservation, Store};
use crate::services::usage_stats::{effective_usage_log_filter, find_model_pricing_row};
use rusqlite::{params, Connection};
use rust_decimal::Decimal;
use std::collections::HashMap;

pub(super) fn model_name(value: &str) -> Option<String> {
    let model = public_model(value, &crate::proxy::security::get_security_runtime());
    (!model.is_empty()).then_some(model)
}

fn prefixed(agent: Agent) -> bool {
    matches!(
        agent,
        Agent::Codex | Agent::Grok | Agent::Qoder | Agent::T3code
    )
}

fn lookup(
    conn: &Connection,
    agent: Agent,
    key: &str,
    native_id: Option<&str>,
    requests: &[String],
    native: bool,
) -> rusqlite::Result<(Option<String>, Option<String>)> {
    let mut ids = vec![format!("history v1:{key}")];
    if let Some(id) = native_id {
        ids.push(id.to_owned());
        if prefixed(agent) {
            ids.push(format!("{}_{id}", agent.gateway_id()));
        }
    }
    let dedup = effective_usage_log_filter("l");
    let mut stmt = conn.prepare_cached(&format!(
        "SELECT l.model,l.total_cost_usd,l.pricing_model FROM proxy_request_logs l
         WHERE (l.session_id IN (SELECT value FROM json_each(?1))
             OR l.request_id IN (SELECT value FROM json_each(?2)))
           AND l.app_type=?3 AND l.status_code BETWEEN 200 AND 299
           AND (?4 OR COALESCE(l.data_source,'proxy')='proxy')
           AND (COALESCE(l.data_source,'proxy')='proxy' OR l.session_id=?5)
           AND {dedup} ORDER BY l.created_at DESC,l.rowid DESC"
    ))?;
    let mut records = stmt.query(params![
        serde_json::json!(ids).to_string(),
        serde_json::json!(requests).to_string(),
        agent.gateway_id(),
        native,
        native_id
    ])?;
    let policy = crate::proxy::security::get_security_runtime();
    let mut model = None;
    let mut sum: Option<Decimal> = None;
    let mut zero_rates = HashMap::new();
    let mut missing = false;
    while let Some(record) = records.next()? {
        if model.is_none() {
            let name: String = record.get(0)?;
            let safe = public_model(&name, &policy);
            if !safe.is_empty() {
                model = Some(safe);
            }
        }
        let amount = record.get::<_, String>(1)?.parse::<Decimal>().ok();
        let priced = match amount {
            Some(v) if v > Decimal::ZERO => Some(v),
            Some(v) if v.is_zero() => {
                let name: Option<String> = record.get(2)?;
                name.filter(|n| !n.is_empty())
                    .filter(|n| {
                        *zero_rates.entry(n.clone()).or_insert_with(|| {
                            find_model_pricing_row(conn, n).ok().flatten().is_some_and(
                                |(a, b, c, d)| {
                                    [a, b, c, d]
                                        .iter()
                                        .all(|s| s.parse::<Decimal>() == Ok(Decimal::ZERO))
                                },
                            )
                        })
                    })
                    .map(|_| Decimal::ZERO)
            }
            _ => None,
        };
        if let Some(v) = priced {
            sum = Some(
                sum.unwrap_or_default()
                    .checked_add(v)
                    .ok_or(rusqlite::Error::InvalidQuery)?,
            );
        } else {
            missing = true;
        }
    }
    Ok((
        model,
        sum.filter(|v| !missing || *v > Decimal::ZERO)
            .map(|v| v.normalize().to_string()),
    ))
}

pub(crate) fn native(db: &Database, store: &Store, agent: Agent, rows: &mut [Row]) {
    let requests = store.history_request_ids();
    // Matching and browsing remain available when accounting is unavailable.
    for row in rows.iter_mut() {
        row.match_key = Some(store.history_match_key(agent.gateway_id(), &row.native_id));
    }
    let Ok(conn) = db.conn.lock() else { return };
    for row in rows {
        let Some(key) = row.match_key.as_deref() else {
            continue;
        };
        if let Ok((model, cost)) = lookup(
            &conn,
            agent,
            key,
            Some(&row.native_id),
            requests.get(key).map_or(&[], Vec::as_slice),
            true,
        ) {
            row.model = row.model.take().or(model);
            row.cost_usd = cost.or(row.cost_usd.take());
        }
    }
}

// Direct endpoints already write their client's ID into the usage ledger. Discover a
// bounded set of recent IDs, then use the session index to read all matching charges.
fn direct_ids(
    conn: &Connection,
    store: &Store,
    rows: &[HistoryObservation],
) -> rusqlite::Result<HashMap<String, String>> {
    let wanted: HashMap<_, _> = rows
        .iter()
        .filter(|r| r.live)
        .map(|r| (r.key.as_str(), r.agent))
        .collect();
    let mut result = HashMap::new();
    let mut stmt = conn.prepare("SELECT DISTINCT app_type,session_id FROM
        (SELECT app_type,session_id,data_source FROM proxy_request_logs ORDER BY created_at DESC LIMIT 512)
        WHERE COALESCE(data_source,'proxy')='proxy' AND session_id IS NOT NULL AND length(session_id) BETWEEN 1 AND 280")?;
    let mut candidates = stmt.query([])?;
    while let Some(r) = candidates.next()? {
        let app: String = r.get(0)?;
        let id: String = r.get(1)?;
        if id.starts_with("history v1:") {
            continue;
        }
        let Some(agent) = Agent::ALL.into_iter().find(|a| a.gateway_id() == app) else {
            continue;
        };
        let prefix = format!("{app}_");
        let raw = if prefixed(agent) {
            id.strip_prefix(&prefix).unwrap_or(&id)
        } else {
            &id
        };
        let key = store.history_match_key(&app, raw);
        if wanted.get(key.as_str()) == Some(&agent) {
            result.insert(key, raw.to_owned());
        }
    }
    Ok(result)
}

pub(crate) fn gateway(db: &Database, store: &Store, rows: &mut [HistoryObservation]) {
    if !rows.iter().any(|r| r.live) {
        return;
    }
    let requests = store.history_request_ids();
    let Ok(conn) = db.conn.lock() else { return };
    let direct = direct_ids(&conn, store, rows).unwrap_or_default();
    for r in rows.iter_mut().filter(|r| r.live) {
        if let Ok((model, cost)) = lookup(
            &conn,
            r.agent,
            &r.key,
            direct.get(&r.key).map(String::as_str),
            requests.get(&r.key).map_or(&[], Vec::as_slice),
            false,
        ) {
            if r.model.is_empty() {
                r.model = model.unwrap_or_default();
            }
            r.cost_usd = cost;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn card_totals_are_agent_scoped_priced_and_deduplicated() {
        let db = Database::memory().unwrap();
        let conn = db.conn.lock().unwrap();
        conn.execute("INSERT INTO model_pricing(model_id,display_name,input_cost_per_million,output_cost_per_million,cache_read_cost_per_million,cache_creation_cost_per_million)
            VALUES('fixture-zero','Fixture','0','0','0','0')", []).unwrap();
        for (app, session, req, model, cost, time, source) in [
            ("codex", "codex_same", "direct", "gpt-a", "0.1", 10, "proxy"),
            (
                "codex",
                "same",
                "imported",
                "gpt-a",
                "0.1",
                10,
                "codex_session",
            ),
            (
                "codex",
                "history v1:key",
                "routed",
                "gpt-b",
                "0.0234",
                20,
                "proxy",
            ),
            (
                "codex",
                "same",
                "local",
                "gpt-local",
                "0.01",
                5000,
                "codex_session",
            ),
            (
                "claude",
                "same",
                "other",
                "claude-fixture",
                "4",
                20,
                "proxy",
            ),
            (
                "codex",
                "codex_other",
                "unrelated",
                "another",
                "8",
                40,
                "proxy",
            ),
            (
                "codex",
                "unpriced",
                "no-price",
                "private-model",
                "0",
                30,
                "proxy",
            ),
            ("codex", "zero", "free", "fixture-zero", "0", 30, "proxy"),
        ] {
            conn.execute("INSERT INTO proxy_request_logs(request_id,provider_id,app_type,session_id,model,pricing_model,total_cost_usd,latency_ms,status_code,created_at,input_tokens,data_source)
                VALUES(?1,'fixture',?2,?3,?4,?4,?5,1,200,?6,10,?7)",params![req,app,session,model,cost,time,source]).unwrap();
        }
        let trace_ids = ["routed".to_string()];
        assert_eq!(
            lookup(&conn, Agent::Codex, "key", Some("same"), &trace_ids, true).unwrap(),
            (Some("gpt-local".into()), Some("0.1334".into()))
        );
        assert_eq!(
            lookup(&conn, Agent::Codex, "key", Some("same"), &trace_ids, false).unwrap(),
            (Some("gpt-b".into()), Some("0.1234".into()))
        );
        assert!(
            lookup(&conn, Agent::Codex, "x", Some("unpriced"), &[], false)
                .unwrap()
                .1
                .is_none()
        );
        assert_eq!(
            lookup(&conn, Agent::Codex, "x", Some("zero"), &[], false)
                .unwrap()
                .1
                .as_deref(),
            Some("0")
        );
    }
}

//! Resolve card metadata on the history worker, using only already-listed sessions.
use super::{Agent, Row};
use crate::database::Database;
use crate::proxy::intent::trace::{public_model, HistoryObservation, Store};
use crate::services::usage_stats::{history_usage_log_filter, history_usage_status_filter};
use rusqlite::{params, Connection};
use rust_decimal::Decimal;
use std::collections::HashMap;

use crate::services::intent_routing::client::Manager;
use crate::services::usage_model_labels::{history_alias, history_key, is_codex_reference};

pub(super) fn model_name(value: &str) -> Option<String> {
    let model = public_model(value, &crate::proxy::security::get_security_runtime());
    (!model.is_empty()).then_some(model)
}

pub(super) fn recorded_model(value: &str) -> Option<String> {
    history_alias(value).or_else(|| model_name(value))
}

pub(super) fn provider_gateway(value: &str) -> Option<&'static str> {
    match value {
        "varyai"
        | "Vary AI"
        | "varyai-shared-catalog"
        | "varyai-shared-catalog-responses"
        | "varyai-shared-catalog-anthropic" => Some("Vary AI"),
        "magpie" | "magpie-responses" => Some("Magpie"),
        _ => None,
    }
}

pub(crate) fn provider_name(value: &str) -> Option<String> {
    let value = value.trim();
    if provider_gateway(value).is_some()
        || value.eq_ignore_ascii_case("varyai")
        || value == "Vary AI"
        || value.starts_with("varyai-")
        || value.starts_with('_')
    {
        return None;
    }
    model_name(value)
}

pub(super) type NativeUsage = HashMap<String, crate::proxy::usage::TokenUsage>;

pub(super) fn codex_journal(
    home: &cap_std::fs::Dir,
    file: &super::FileEntry,
    prefix: &[u8],
    whole: bool,
    budget: &mut usize,
) -> Option<Vec<(String, crate::proxy::usage::TokenUsage)>> {
    use crate::services::session_usage_codex::history_usage_events;
    if whole {
        return history_usage_events(&file.path, &file.id, prefix);
    }
    let len = usize::try_from(home.symlink_metadata(&file.path).ok()?.len()).ok()?;
    if len > super::MAX_BYTES.min(*budget) {
        return None;
    }
    *budget -= len;
    let (bytes, complete) = super::read(home, &file.path, len).ok()?;
    if !complete {
        return None;
    }
    history_usage_events(&file.path, &file.id, &bytes)
}

pub(super) fn sum_events(
    events: &[(String, crate::proxy::usage::TokenUsage)],
) -> Option<NativeUsage> {
    let mut totals = NativeUsage::new();
    for (model, tokens) in events {
        let total = totals.entry(model.clone()).or_default();
        total.input_tokens = total.input_tokens.checked_add(tokens.input_tokens)?;
        total.output_tokens = total.output_tokens.checked_add(tokens.output_tokens)?;
        total.cache_read_tokens = total
            .cache_read_tokens
            .checked_add(tokens.cache_read_tokens)?;
        total.cache_creation_tokens = total
            .cache_creation_tokens
            .checked_add(tokens.cache_creation_tokens)?;
    }
    Some(totals)
}

fn history_pricing(conn: &Connection, model: &str) -> Option<crate::proxy::usage::ModelPricing> {
    use crate::services::usage_stats::find_model_pricing;
    find_model_pricing(conn, model).or_else(|| {
        let (model_id, _) = model.split_once(" · ")?;
        find_model_pricing(conn, model_id)
    })
}

pub(super) fn estimate(
    conn: &Connection,
    usage: &NativeUsage,
    direct_models: &HashMap<String, String>,
) -> Option<String> {
    use crate::proxy::usage::CostCalculator;
    if usage.is_empty() {
        return None;
    }
    usage
        .iter()
        .try_fold(Decimal::ZERO, |sum, (model, tokens)| {
            let mapped = history_key(model).and_then(|key| direct_models.get(&key));
            let pricing = history_pricing(conn, mapped.map_or(model.as_str(), String::as_str))?;
            if !pricing.context_tiers.is_empty() {
                return None;
            }
            sum.checked_add(CostCalculator::calculate(tokens, &pricing, Decimal::ONE).total_cost)
        })
        .map(|sum| sum.normalize().to_string())
}

fn estimate_events(
    conn: &Connection,
    events: &[(String, crate::proxy::usage::TokenUsage)],
    direct_models: &HashMap<String, String>,
) -> Option<String> {
    if events.is_empty() {
        return None;
    }
    events
        .iter()
        .try_fold(Decimal::ZERO, |sum, (model, tokens)| {
            let mapped = history_key(model).and_then(|key| direct_models.get(&key));
            let pricing = history_pricing(conn, mapped.map_or(model.as_str(), String::as_str))?;
            sum.checked_add(
                crate::proxy::usage::CostCalculator::calculate(tokens, &pricing, Decimal::ONE)
                    .total_cost,
            )
        })
        .map(|cost| cost.normalize().to_string())
}

#[cfg(test)]
mod tier_tests {
    use super::*;

    #[test]
    fn tiered_history_requires_request_boundaries() {
        let db = Database::memory().unwrap();
        let conn = db.conn.lock().unwrap();
        conn.execute(
            "INSERT INTO model_pricing VALUES('tier-history','Synthetic','1','2','0.1','1')",
            [],
        )
        .unwrap();
        conn.execute("INSERT INTO settings(key,value) VALUES(?1,?2)", params![
            format!("{}tier-history", crate::services::model_pricing::CONTEXT_TIER_PREFIX),
            r#"[{"above":100,"inputCostPerMillion":"4","outputCostPerMillion":"8","cacheReadCostPerMillion":"0.4","cacheCreationCostPerMillion":"4"}]"#
        ]).unwrap();
        let request = (
            "tier-history".to_string(),
            crate::proxy::usage::TokenUsage {
                input_tokens: 60,
                ..Default::default()
            },
        );
        let events = vec![request.clone(), request];
        let mapping = HashMap::new();
        assert_eq!(
            estimate_events(&conn, &events, &mapping).as_deref(),
            Some("0.00012")
        );
        assert_eq!(
            estimate(&conn, &sum_events(&events).unwrap(), &mapping),
            None
        );
        assert_eq!(estimate_events(&conn, &[], &mapping), None);
    }
}

fn prefixed(agent: Agent) -> bool {
    matches!(
        agent,
        Agent::Codex
            | Agent::Grok
            | Agent::Qoder
            | Agent::T3code
            | Agent::DeepseekHarness
            | Agent::Workbuddy
            | Agent::WorkbuddyAi
    )
}

#[derive(Clone, Default, Debug, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct HistoryMetrics {
    #[serde(skip_serializing_if = "Option::is_none")]
    input_tokens: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    output_tokens: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    cache_read_tokens: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    cache_creation_tokens: Option<u64>,
    cache_hit_rate: Option<f64>,
    cache_saved_usd: Option<String>,
    redactions: u64,
}

impl HistoryMetrics {
    pub(super) fn native(usage: &NativeUsage) -> Self {
        if usage.is_empty() {
            return Self::default();
        }
        let mut totals = [0_u64; 4];
        for tokens in usage.values() {
            for (sum, value) in totals.iter_mut().zip([
                tokens.input_tokens,
                tokens.output_tokens,
                tokens.cache_read_tokens,
                tokens.cache_creation_tokens,
            ]) {
                let Some(next) = sum.checked_add(u64::from(value)) else {
                    return Self::default();
                };
                *sum = next;
            }
        }
        let [input, output, read, write] = totals;
        if totals.iter().all(|v| *v == 0) {
            return Self::default();
        }
        Self {
            input_tokens: Some(input),
            output_tokens: Some(output),
            cache_read_tokens: Some(read),
            cache_creation_tokens: Some(write),
            cache_hit_rate: (input + read + write > 0)
                .then(|| read as f64 / (input + read + write) as f64),
            ..Default::default()
        }
    }
    fn fill_native_tokens(&mut self, usage: &NativeUsage) {
        if self.input_tokens.is_none() && self.output_tokens.is_none() {
            let native = Self::native(usage);
            self.input_tokens = native.input_tokens;
            self.output_tokens = native.output_tokens;
            self.cache_read_tokens = native.cache_read_tokens;
            self.cache_creation_tokens = native.cache_creation_tokens;
            self.cache_hit_rate = self.cache_hit_rate.or(native.cache_hit_rate);
        }
    }
    pub(crate) fn is_empty(&self) -> bool {
        self.input_tokens.is_none()
            && self.output_tokens.is_none()
            && self.cache_read_tokens.is_none()
            && self.cache_creation_tokens.is_none()
            && self.cache_hit_rate.is_none()
            && self.cache_saved_usd.is_none()
            && self.redactions == 0
    }
}

#[derive(Default)]
struct SessionUsage {
    provider: Option<(String, Option<String>)>,
    model_alias: Option<String>,
    model: Option<String>,
    cost: Option<String>,
    metrics: HistoryMetrics,
}

// Audit storage uses the Agent identity established by the forwarding adapter.
pub(crate) fn audit_prefix(agent: Agent) -> &'static str {
    match agent {
        Agent::Codex => "codex_",
        Agent::Grok => "grokbuild_",
        Agent::Qoder => "qoder_",
        Agent::T3code => "t3code_",
        Agent::Workbuddy => "workbuddy_",
        Agent::WorkbuddyAi => "workbuddy-ai_",
        Agent::DeepseekHarness => "deepseek-harness_",
        Agent::Opencode => "opencode_",
        Agent::Hermes => "hermes_",
        Agent::Kimi => "kimi_",
        Agent::Qwen => "qwen_",
        Agent::DoubaoWork => "doubaowork_",
        Agent::Zcode => "zcode_",
        Agent::Trae => "trae_cn_",
        Agent::TraeIntl => "trae_",
        _ => "",
    }
}

// Count attributable findings, not repeat triggers that older audit rows can
// aggregate across sessions. No matched text is needed for this projection.
pub(super) const REDACTIONS: &str = "SELECT session_id,COUNT(DISTINCT id) FROM (
    SELECT id,session_id FROM security_audit_logs WHERE app_type=?1
      AND action_taken IN ('redact','redact_restore') AND session_id IS NOT NULL
    UNION SELECT audit_id,session_id FROM security_history_redactions WHERE app_type=?1
) WHERE 1=1";

fn native_redactions(conn: &Connection, agent: Agent, rows: &mut [Row]) -> rusqlite::Result<()> {
    let mut stmt = conn.prepare_cached(&format!("{REDACTIONS} AND session_id IN (?2,?3)"))?;
    for row in rows {
        let Some(id) = super::redactions::session_id(agent, &row.native_id) else {
            continue;
        };
        row.metrics.redactions = stmt.query_row(
            params![agent.gateway_id(), id, row.hermes_audit_scope],
            |r| r.get(1),
        )?;
    }
    Ok(())
}

// The gateway index holds opaque keys. Group once per visible Agent and
// compare using the same device salt without retaining native session IDs.
fn gateway_redactions(
    conn: &Connection,
    store: &Store,
    rows: &mut [HistoryObservation],
) -> rusqlite::Result<()> {
    let mut stmt = conn.prepare_cached(&format!("{REDACTIONS} GROUP BY session_id"))?;
    for agent in Agent::ALL {
        let mut visible: HashMap<_, _> = rows
            .iter_mut()
            .filter(|r| r.live && r.agent == agent)
            .map(|r| (r.key.as_str(), &mut r.metrics))
            .collect();
        if visible.is_empty() {
            continue;
        }
        let mut findings = stmt.query([agent.gateway_id()])?;
        while let Some(finding) = findings.next()? {
            let id: String = finding.get(0)?;
            let Some(raw) = id.strip_prefix(audit_prefix(agent)) else {
                continue;
            };
            let key = store.history_match_key(agent.gateway_id(), raw);
            // Some native bridges send the already-namespaced ID on the wire.
            let wire_key = (raw != id).then(|| store.history_match_key(agent.gateway_id(), &id));
            let exact_wire = wire_key.as_deref().filter(|key| visible.contains_key(*key));
            if exact_wire.is_some() && visible.contains_key(key.as_str()) {
                continue;
            }
            if let Some(metrics) = visible.get_mut(exact_wire.unwrap_or(&key)) {
                metrics.redactions = finding.get(1)?;
            }
        }
    }
    Ok(())
}

fn lookup(
    conn: &Connection,
    agent: Agent,
    key: &str,
    native_id: Option<&str>,
    requests: &[String],
    native: bool,
) -> rusqlite::Result<SessionUsage> {
    let mut ids = vec![format!("history v1:{key}")];
    if let Some(id) = native_id {
        ids.push(id.to_owned());
        if prefixed(agent) {
            ids.push(format!("{}_{id}", agent.gateway_id()));
        }
    }
    let fresh = crate::services::sql_helpers::fresh_input_sql("l");
    let dedup = history_usage_log_filter("l");
    let status = history_usage_status_filter("l");
    let mut stmt = conn.prepare_cached(&format!(
        "WITH proxy_request_logs AS (SELECT l.rowid AS log_order,l.* FROM main.proxy_request_logs l
         WHERE (l.session_id IN (SELECT value FROM json_each(?1))
             OR l.request_id IN (SELECT value FROM json_each(?2)))
           AND l.app_type=?3 AND {status}
           AND (?4 OR COALESCE(l.data_source,'proxy')='proxy')
           AND (COALESCE(l.data_source,'proxy')='proxy' OR l.session_id=?5)
           ) SELECT l.model,l.total_cost_usd,l.pricing_model,{fresh},l.cache_read_tokens,l.cache_creation_tokens,
                    l.cost_multiplier,l.input_cost_usd,l.cache_read_cost_usd,l.provider_id,
                    (SELECT p.name FROM providers p WHERE p.id=l.provider_id AND p.app_type=l.app_type),l.output_tokens,l.data_source FROM proxy_request_logs l
         WHERE {dedup} ORDER BY l.created_at DESC,l.log_order DESC"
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
    let mut model_alias = None;
    let mut provider = None;
    let mut sum: Option<Decimal> = None;
    let mut missing = false;
    let mut total_input = 0_u64;
    let mut total_hits = 0_u64;
    let mut fresh_tokens = 0_u64;
    let mut output_tokens = 0_u64;
    let mut write_tokens = 0_u64;
    let mut saved = Some(Decimal::ZERO);
    let mut rates = HashMap::new();
    while let Some(record) = records.next()? {
        if model.is_none() && model_alias.is_none() {
            let name: String = record.get(0)?;
            let safe = public_model(&name, &policy);
            if !safe.is_empty() {
                provider = Some((record.get(9)?, record.get(10)?));
                model = Some(safe);
            } else {
                model_alias = history_alias(&name);
            }
        }
        let fresh: u64 = record.get(3)?;
        let hits: u64 = record.get(4)?;
        let writes: u64 = record.get(5)?;
        total_input = total_input
            .saturating_add(fresh)
            .saturating_add(hits)
            .saturating_add(writes);
        total_hits = total_hits.saturating_add(hits);
        fresh_tokens = fresh_tokens.saturating_add(fresh);
        output_tokens = output_tokens.saturating_add(record.get::<_, u64>(11)?);
        write_tokens = write_tokens.saturating_add(writes);
        if hits > 0 {
            let input_cost = record.get::<_, String>(7)?.parse::<Decimal>().ok();
            let read_cost = record.get::<_, String>(8)?.parse::<Decimal>().ok();
            let price_model: Option<String> = record.get(2)?;
            let difference = if fresh > 0 && input_cost.is_some_and(|c| c > Decimal::ZERO) {
                input_cost
                    .and_then(|c| c.checked_mul(hits.into()))
                    .and_then(|c| c.checked_div(fresh.into()))
                    .zip(read_cost)
                    .and_then(|(full, actual)| full.checked_sub(actual))
            } else {
                let name = price_model.unwrap_or(record.get(0)?);
                rates
                    .entry(name.clone())
                    .or_insert_with(|| history_pricing(conn, &name))
                    .as_ref()
                    .and_then(|p| {
                        p.input_cost_per_million
                            .checked_sub(p.cache_read_cost_per_million)
                    })
                    .and_then(|rate| rate.checked_mul(hits.into()))
                    .and_then(|v| v.checked_div(1_000_000.into()))
            };
            let multiplier = record
                .get::<_, String>(6)?
                .parse::<Decimal>()
                .ok()
                .filter(|v| *v >= Decimal::ZERO);
            saved = difference
                .zip(multiplier)
                .and_then(|(d, m)| d.checked_mul(m))
                .zip(saved)
                .and_then(|(d, s)| s.checked_add(d));
        }
        let amount = record.get::<_, String>(1)?.parse::<Decimal>().ok();
        let priced = match amount {
            Some(v) if v > Decimal::ZERO => Some(v),
            Some(v) if v.is_zero() => {
                let name = record
                    .get::<_, Option<String>>(2)?
                    .filter(|s| !s.is_empty())
                    .unwrap_or(record.get(0)?);
                let tokens = crate::proxy::usage::TokenUsage {
                    input_tokens: record.get(3)?,
                    output_tokens: record.get(11)?,
                    cache_read_tokens: record.get(4)?,
                    cache_creation_tokens: record.get(5)?,
                    ..Default::default()
                };
                rates
                    .entry(name.clone())
                    .or_insert_with(|| history_pricing(conn, &name))
                    .as_ref()
                    .filter(|pricing| {
                        tokens.has_billable_tokens()
                            || [
                                pricing.input_cost_per_million,
                                pricing.output_cost_per_million,
                                pricing.cache_read_cost_per_million,
                                pricing.cache_creation_cost_per_million,
                            ]
                            .iter()
                            .all(Decimal::is_zero)
                    })
                    .zip(
                        record
                            .get::<_, String>(6)?
                            .parse::<Decimal>()
                            .ok()
                            .filter(|m| *m >= Decimal::ZERO),
                    )
                    .map(|(p, multiplier)| {
                        crate::proxy::usage::CostCalculator::calculate(&tokens, p, multiplier)
                            .total_cost
                    })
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
    Ok(SessionUsage {
        provider,
        model,
        model_alias,
        metrics: HistoryMetrics {
            input_tokens: (total_input > 0 || output_tokens > 0).then_some(fresh_tokens),
            output_tokens: (total_input > 0 || output_tokens > 0).then_some(output_tokens),
            cache_read_tokens: (total_input > 0 || output_tokens > 0).then_some(total_hits),
            cache_creation_tokens: (total_input > 0 || output_tokens > 0).then_some(write_tokens),
            cache_hit_rate: (total_input > 0).then(|| total_hits as f64 / total_input as f64),
            cache_saved_usd: saved
                .filter(|v| total_hits > 0 && *v > Decimal::ZERO)
                .map(|v| v.normalize().to_string()),
            redactions: 0,
        },
        cost: sum
            .filter(|v| !missing || *v > Decimal::ZERO)
            .map(|v| v.normalize().to_string()),
    })
}

fn resolved_labels(
    db: &Database,
    aliases: Vec<String>,
    client: Option<&Manager>,
) -> HashMap<String, (String, Option<String>)> {
    let mut keys = aliases
        .into_iter()
        .filter_map(|raw| Some((raw.clone(), history_key(&raw)?)))
        .collect::<HashMap<_, _>>();
    if keys.values().any(|key| is_codex_reference(key)) {
        if let Some(map) = client.and_then(|c| c.history_model_map().ok()) {
            for key in keys.values_mut() {
                if let Some(canonical) = map.get(key).and_then(|id| history_key(id)) {
                    *key = canonical;
                }
            }
        }
    }
    let labels: HashMap<_, _> = db
        .get_usage_model_labels(&keys.values().cloned().collect::<Vec<_>>())
        .unwrap_or_default()
        .into_iter()
        .filter_map(|label| {
            let provider = provider_name(&label.provider_name);
            let mut name = model_name(&label.display_name).or_else(|| model_name(&label.model))?;
            if let Some(provider) = &provider {
                let suffix = format!(" · {provider}");
                if !name.ends_with(&suffix) {
                    name.push_str(&suffix);
                }
            }
            Some((label.id, (name, provider)))
        })
        .collect();
    let policy = crate::proxy::security::get_security_runtime();
    keys.into_iter()
        .filter_map(|(raw, key)| {
            let display = labels.get(&key).cloned().or_else(|| {
                let text = crate::proxy::intent::trace::safe_history_text(&raw, &policy);
                (!text.is_empty()).then_some((text, None))
            })?;
            Some((raw, display))
        })
        .collect()
}

// ZCode saves "providerId/modelId" in tasks.model, including the picker label on shared routes.
pub(crate) fn zcode<'a>(
    db: &Database,
    connections: &crate::services::agent_connections::Manager,
    rows: impl Iterator<Item = (&'a mut String, &'a mut Option<String>)>,
) {
    let rows: Vec<_> = rows
        .filter(|(model, _)| model.starts_with("varyai-") && model.contains('/'))
        .collect();
    if rows.is_empty() {
        return;
    }
    let mut selectors = HashMap::new();
    if rows
        .iter()
        .any(|(model, _)| model.starts_with("varyai-shared-catalog/"))
    {
        if let Ok(Some(receipt)) = connections.load("zcode") {
            for (model, _) in &rows {
                let Some(wire) = model.strip_prefix("varyai-shared-catalog/") else {
                    continue;
                };
                // Older ZCode versions appended the gateway name to an already qualified picker ID.
                let alias = receipt.model_map.get(wire).or_else(|| {
                    wire.strip_suffix(" · VaryAI")
                        .or_else(|| wire.strip_suffix(" · Vary AI"))
                        .and_then(|key| receipt.model_map.get(key))
                });
                if let Some(id) = alias.and_then(|value| history_key(value)) {
                    selectors.insert(model.to_string(), id);
                }
            }
        }
    }
    let requested = selectors.values().cloned().collect::<Vec<_>>();
    let labels: HashMap<_, _> = db
        .get_usage_model_labels(&requested)
        .unwrap_or_default()
        .into_iter()
        .map(|label| (label.id.clone(), label))
        .collect();
    for (model, provider) in rows {
        if let Some(label) = selectors.get(model.as_str()).and_then(|id| labels.get(id)) {
            if let Some(name) = model_name(&label.display_name).or_else(|| model_name(&label.model))
            {
                *model = name;
                if let Some(supplier) = provider_name(&label.provider_name) {
                    *provider = Some(supplier);
                }
            }
        } else if let Some((source, wire)) = model
            .strip_prefix("varyai-")
            .and_then(|s| s.split_once('/'))
        {
            if source == "shared-catalog" {
                continue;
            }
            let supplier = db
                .conn
                .lock()
                .ok()
                .and_then(|conn| {
                    conn.query_row(
                        "SELECT name FROM providers WHERE app_type='zcode' AND id=?1",
                        [source],
                        |r| r.get::<_, String>(0),
                    )
                    .ok()
                })
                .and_then(|name| provider_name(&name));
            if let (Some(supplier), Some(name)) = (supplier, model_name(wire)) {
                *model = name;
                *provider = Some(supplier);
            }
        }
    }
}

fn ledger_provider(
    usage: &SessionUsage,
    native_model: Option<&str>,
    routing: &HashMap<String, String>,
) -> Option<String> {
    let model = usage.model.as_deref()?;
    if native_model.is_some_and(|name| name != model) {
        return None;
    }
    let (id, recorded) = usage.provider.as_ref()?;
    provider_name(recorded.as_ref().or_else(|| routing.get(id))?)
}

pub(crate) fn native(
    db: &Database,
    store: &Store,
    agent: Agent,
    rows: &mut [Row],
    client: Option<&Manager>,
) {
    let routing = db.routing_usage_names().unwrap_or_default();
    let mut requests = store.history_request_ids();
    for (key, ids) in
        store.history_native_request_ids(agent, rows.iter().map(|r| r.native_id.as_str()))
    {
        requests.entry(key).or_default().extend(ids);
    }
    let price_keys: std::collections::BTreeSet<_> = rows
        .iter()
        .flat_map(|row| row.native_usage.keys())
        .filter_map(|key| history_key(key))
        .collect();
    let mut price_models = HashMap::new();
    for batch in price_keys
        .into_iter()
        .collect::<Vec<_>>()
        .chunks(crate::services::usage_model_labels::MAX_REQUEST_IDS)
    {
        price_models.extend(db.history_price_models(batch).unwrap_or_default());
    }
    // Matching and browsing remain available when accounting is unavailable.
    for row in rows.iter_mut() {
        if row.provider.is_none() && row.model_gateway == Some("Vary AI") {
            row.provider = row
                .response_id
                .as_deref()
                .and_then(|response| store.deepseek_reply_supplier(&row.native_id, response));
        }
        row.match_key = Some(store.history_match_key(agent.gateway_id(), &row.native_id));
    }
    if let Ok(conn) = db.conn.lock() {
        for row in &mut *rows {
            let Some(key) = row.match_key.as_deref() else {
                continue;
            };
            if let Ok(usage) = lookup(
                &conn,
                agent,
                key,
                Some(&row.native_id),
                requests.get(key).map_or(&[], Vec::as_slice),
                true,
            ) {
                row.provider = row
                    .provider
                    .take()
                    .or_else(|| ledger_provider(&usage, row.model.as_deref(), &routing));
                if row.model_alias.is_none() {
                    row.model = row.model.take().or(usage.model);
                }
                row.model_alias = row.model_alias.take().or(usage.model_alias);
                row.metrics = usage.metrics;
                row.cost_usd = usage.cost.or(row.cost_usd.take());
            }
            if row.cost_usd.is_none() {
                row.cost_usd = if let Some(events) = &row.native_usage_events {
                    estimate_events(&conn, events, &price_models)
                } else {
                    estimate(&conn, &row.native_usage, &price_models)
                };
            }
        }
    }
    for row in rows.iter_mut() {
        row.metrics.fill_native_tokens(&row.native_usage);
    }
    let labels = resolved_labels(
        db,
        rows.iter().filter_map(|r| r.model_alias.clone()).collect(),
        client,
    );
    for row in rows.iter_mut() {
        if let Some((name, provider)) = row.model_alias.as_ref().and_then(|id| labels.get(id)) {
            row.model.get_or_insert_with(|| name.clone());
            row.provider = row.provider.take().or_else(|| provider.clone());
        }
    }
    if let Ok(audit) = db.extension_connection().lock() {
        let _ = native_redactions(&audit, agent, rows);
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

pub(crate) fn gateway(
    db: &Database,
    store: &Store,
    rows: &mut [HistoryObservation],
    client: Option<&Manager>,
) {
    if !rows.iter().any(|r| r.live) {
        return;
    }
    let routing = db.routing_usage_names().unwrap_or_default();
    let requests = store.history_request_ids();
    if let Ok(conn) = db.conn.lock() {
        let direct = direct_ids(&conn, store, rows).unwrap_or_default();
        for r in rows.iter_mut().filter(|r| r.live) {
            if let Ok(usage) = lookup(
                &conn,
                r.agent,
                &r.key,
                direct.get(&r.key).map(String::as_str),
                requests.get(&r.key).map_or(&[], Vec::as_slice),
                false,
            ) {
                r.provider = r.provider.take().or_else(|| {
                    ledger_provider(
                        &usage,
                        (!r.model.is_empty()).then_some(r.model.as_str()),
                        &routing,
                    )
                });
                if r.model.is_empty() && r.model_alias.is_none() {
                    r.model = usage.model.unwrap_or_default();
                    r.model_alias = r.model_alias.take().or(usage.model_alias);
                }
                r.cost_usd = usage.cost;
                r.metrics = usage.metrics;
            }
        }
    }
    let labels = resolved_labels(
        db,
        rows.iter().filter_map(|r| r.model_alias.clone()).collect(),
        client,
    );
    for row in rows.iter_mut().filter(|r| r.model.is_empty()) {
        if let Some((name, provider)) = row.model_alias.as_ref().and_then(|id| labels.get(id)) {
            row.model.clone_from(name);
            row.provider = row.provider.take().or_else(|| provider.clone());
        }
    }
    if let Ok(audit) = db.extension_connection().lock() {
        let _ = gateway_redactions(&audit, store, rows);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn routing_group_history_prefers_bills_then_default_member_for_every_agent() {
        use crate::session_manager::history::{trash, Reference};
        let db = Database::memory().unwrap();
        let store = Store::default();
        let id = "e44ea5a8-b978-42de-b350-0427d58dfe82";
        let mut group = serde_json::json!({
            "id":id,"name":"Fixture group","enabled":true,"revision":1,
            "members":[{"id":"other","providerId":"fixture","modelId":"fixture-unpriced"},
                {"id":"preferred","providerId":"fixture","modelId":"fixture-priced"}],
            "defaultMemberId":"preferred","fallbackMemberIds":[],"rules":[],
            "intentRecognitionEnabled":false,"classificationBudgetMs":1000
        });
        let save = |config: &serde_json::Value| {
            db.extension_connection().lock().unwrap().execute(
                "INSERT OR REPLACE INTO intent_routing_groups(id,revision,config) VALUES(?1,1,?2)",
                params![id, config.to_string()],
            ).unwrap();
        };
        save(&group);
        db.conn
            .lock()
            .unwrap()
            .execute(
                "INSERT INTO model_pricing VALUES('fixture-priced','Fixture','1','2','0.5','3')",
                [],
            )
            .unwrap();
        let alias = format!("vary-auto/{id}");
        let tokens = crate::proxy::usage::TokenUsage {
            input_tokens: 100,
            output_tokens: 10,
            cache_read_tokens: 20,
            ..Default::default()
        };
        let card = |agent| Row {
            reference: Reference {
                agent,
                key: "fixture".into(),
            },
            title: None,
            project: None,
            updated: 1,
            archived: false,
            trashable: false,
            cleanup_effect: trash::Effect::Unsupported,
            model: None,
            provider: None,
            model_gateway: None,
            model_alias: Some(alias.clone()),
            response_id: None,
            cost_usd: None,
            metrics: Default::default(),
            cost_credits: None,
            native_usage: HashMap::from([(alias.clone(), tokens.clone())]),
            native_usage_events: (agent == Agent::Codex)
                .then(|| vec![(alias.clone(), tokens.clone())]),
            hermes_audit_scope: None,
            native_id: "fixture-session".into(),
            match_key: None,
        };
        for agent in Agent::ALL {
            let mut rows = [card(agent), card(agent)];
            rows[1].cost_usd = Some("0.05".into());
            native(&db, &store, agent, &mut rows, None);
            assert_eq!(rows[0].cost_usd.as_deref(), Some("0.00013"), "{agent:?}");
            assert_eq!(rows[1].cost_usd.as_deref(), Some("0.05"));
            db.conn.lock().unwrap().execute("INSERT INTO proxy_request_logs(request_id,provider_id,app_type,session_id,model,total_cost_usd,latency_ms,status_code,created_at) VALUES(?1,'fixture',?1,'fixture-session','actual','0.07',0,200,1)",[agent.gateway_id()]).unwrap();
            native(&db, &store, agent, &mut rows, None);
            assert_eq!(rows[1].cost_usd.as_deref(), Some("0.07"), "{agent:?}");
        }
        db.conn
            .lock()
            .unwrap()
            .execute("DELETE FROM proxy_request_logs", [])
            .unwrap();
        for (field, value) in [
            ("enabled", serde_json::json!(false)),
            ("defaultMemberId", serde_json::json!("other")),
            ("defaultMemberId", serde_json::json!("missing")),
        ] {
            group["enabled"] = serde_json::json!(true);
            group[field] = value;
            save(&group);
            let mut rows = [card(Agent::Qwen)];
            native(&db, &store, Agent::Qwen, &mut rows, None);
            assert!(rows[0].cost_usd.is_none());
        }
    }

    #[test]
    fn unpriced_recorded_tokens_are_available_for_every_agent_without_fabricated_cost() {
        let db = Database::memory().unwrap();
        let conn = db.conn.lock().unwrap();
        for agent in Agent::ALL {
            conn.execute("DELETE FROM proxy_request_logs", []).unwrap();
            conn.execute("INSERT INTO proxy_request_logs(request_id,provider_id,app_type,session_id,model,input_tokens,output_tokens,cache_read_tokens,cache_creation_tokens,latency_ms,status_code,created_at,input_token_semantics) VALUES('fixture','fixture',?1,'fixture','unpriced-usage-fixture',100,25,20,10,0,200,1,2)", [agent.gateway_id()]).unwrap();
            let row = lookup(&conn, agent, "key", Some("fixture"), &[], true).unwrap();
            let metrics = serde_json::to_value(row.metrics).unwrap();
            assert_eq!(metrics["inputTokens"], 100, "{agent:?}");
            assert_eq!(metrics["outputTokens"], 25, "{agent:?}");
            assert_eq!(metrics["cacheReadTokens"], 20, "{agent:?}");
            assert_eq!(metrics["cacheCreationTokens"], 10, "{agent:?}");
            assert!(row.cost.is_none(), "{agent:?}");
            let absent = lookup(&conn, agent, "key", Some("absent"), &[], true).unwrap();
            assert!(absent.metrics.is_empty(), "{agent:?}");
        }
    }

    #[test]
    fn zero_ledger_costs_recover_known_prices_for_every_agent_without_guessing_variants() {
        let db = Database::memory().unwrap();
        let conn = db.conn.lock().unwrap();
        conn.execute("INSERT INTO model_pricing(model_id,display_name,input_cost_per_million,output_cost_per_million,cache_read_cost_per_million,cache_creation_cost_per_million) VALUES('fixture-recovery','Fixture','1','2','0.5','3')", []).unwrap();
        for agent in Agent::ALL {
            conn.execute("DELETE FROM proxy_request_logs", []).unwrap();
            conn.execute("INSERT INTO proxy_request_logs(request_id,provider_id,app_type,session_id,model,pricing_model,input_tokens,output_tokens,cache_read_tokens,cost_multiplier,latency_ms,status_code,created_at,input_token_semantics) VALUES('fixture','fixture',?1,'session','response-model','fixture-recovery',100,10,20,'2',0,200,1,2)", [agent.gateway_id()]).unwrap();
            let row = lookup(&conn, agent, "key", Some("session"), &[], true).unwrap();
            assert_eq!(row.cost.as_deref(), Some("0.00026"), "{agent:?}");
            conn.execute(
                "UPDATE proxy_request_logs SET pricing_model='unpriced-fixture-fp8'",
                [],
            )
            .unwrap();
            assert!(lookup(&conn, agent, "key", Some("session"), &[], true)
                .unwrap()
                .cost
                .is_none());
        }
        assert!(history_pricing(&conn, "zai-org/GLM-5.2-FP8").is_none());
    }

    #[test]
    fn history_model_labels_use_retained_codex_ownership_and_exact_fallbacks() {
        use crate::services::usage_model_labels::UsageModelLabel;
        let root = tempfile::tempdir().unwrap();
        let config = root.path().join("config.toml");
        let receipt = root.path().join("receipt.json");
        let client = Manager::new(config.clone(), receipt.clone(), Default::default());
        let db = Database::memory().unwrap();
        let id = format!("model-{}", "a".repeat(64));
        let alias = format!("vary-provider/{id}");
        db.remember_usage_model_labels(&[UsageModelLabel {
            id,
            model: "demo".into(),
            display_name: "Fixture model".into(),
            provider_name: "Supplier".into(),
        }])
        .unwrap();
        let key = "87d05bbd-0221-4633-af00-47b0d4e39bbb/vendor/model";
        let unknown = "varyai/vary-provider/retired-selector[1m]";
        let sensitive = "vary-provider/sk-fixture";
        std::fs::write(
            receipt.with_extension("identity.json"),
            serde_json::to_vec(&serde_json::json!({
                "config": config, "token":"synthetic", "catalogs":[], "model_map":{(key):alias}
            }))
            .unwrap(),
        )
        .unwrap();
        let labels = resolved_labels(
            &db,
            [key, unknown, sensitive].map(str::to_owned).into(),
            Some(&client),
        );
        assert_eq!(labels[key].0, "Fixture model · Supplier");
        assert_eq!(labels[unknown].0, unknown);
        assert!(!labels.contains_key(sensitive));
    }

    #[test]
    fn recorded_labels_preserve_display_separators_and_reject_sensitive_values() {
        for label in [
            "Gemini 测试",
            "模型 · 测试",
            "Demo/2 · 示例供应商（API）",
            "[Preview] Demo | Provider: EU",
            "Demo... · Provider",
        ] {
            assert_eq!(model_name(label).as_deref(), Some(label));
        }
        for label in [
            "Gemini · sk-fixture",
            "模型 · Bearer fixture",
            "Gemini\nfixture",
            "vary-auto/model-fixture",
            "unknown",
        ] {
            assert!(model_name(label).is_none());
        }
    }

    #[test]
    fn session_cache_weights_normalized_reads_and_uses_recorded_costs() {
        let db = Database::memory().unwrap();
        let conn = db.conn.lock().unwrap();
        for (id, session, total, reads, input_cost, read_cost) in [
            ("a", "same", 100, 80, "0.04", "0.02"),
            ("b", "same", 100, 0, "0.2", "0"),
            ("c", "elsewhere", 1000, 1000, "0", "0"),
        ] {
            conn.execute("INSERT INTO proxy_request_logs(request_id,provider_id,app_type,session_id,model,input_tokens,cache_read_tokens,input_cost_usd,cache_read_cost_usd,cost_multiplier,latency_ms,status_code,created_at)
                VALUES(?1,'fixture','codex',?2,'unpriced-fixture',?3,?4,?5,?6,'2',0,200,1)",
                params![id,session,total,reads,input_cost,read_cost]).unwrap();
        }
        let scoped = lookup(&conn, Agent::Codex, "key", Some("same"), &[], true).unwrap();
        assert_eq!(scoped.metrics.cache_hit_rate, Some(0.4));
        assert_eq!(scoped.metrics.cache_saved_usd.as_deref(), Some("0.28"));
        let unknown = lookup(&conn, Agent::Codex, "key", Some("elsewhere"), &[], false).unwrap();
        assert_eq!(unknown.metrics.cache_hit_rate, Some(1.0));
        assert_eq!(unknown.metrics.cache_saved_usd, None);
    }

    #[test]
    fn native_usage_prices_display_labels_and_codex_imports_without_a_pricing_id() {
        let db = Database::memory().unwrap();
        let conn = db.conn.lock().unwrap();
        conn.execute("INSERT INTO model_pricing(model_id,display_name,input_cost_per_million,output_cost_per_million,cache_read_cost_per_million,cache_creation_cost_per_million) VALUES('fixture-price','Fixture','1','2','0.5','3')", []).unwrap();
        let usage = NativeUsage::from([(
            "fixture-price · Supplier".into(),
            crate::proxy::usage::TokenUsage {
                input_tokens: 100,
                ..Default::default()
            },
        )]);
        assert_eq!(
            estimate(&conn, &usage, &HashMap::new()).as_deref(),
            Some("0.0001")
        );
        let alias = format!("model-{}", "b".repeat(64));
        let aliased = NativeUsage::from([(
            format!("vary-provider/{alias}"),
            usage.values().next().unwrap().clone(),
        )]);
        assert!(estimate(&conn, &aliased, &HashMap::new()).is_none());
        assert_eq!(
            estimate(
                &conn,
                &aliased,
                &HashMap::from([(alias, "fixture-price".into())])
            )
            .as_deref(),
            Some("0.0001")
        );
        conn.execute("INSERT INTO proxy_request_logs(request_id,provider_id,app_type,session_id,model,input_tokens,output_tokens,cache_read_tokens,cost_multiplier,latency_ms,status_code,created_at,data_source)
            VALUES('fixture','_codex_session','codex','thread','fixture-price · Supplier',100,10,20,'1',0,200,1,'codex_session')", []).unwrap();
        let row = lookup(&conn, Agent::Codex, "key", Some("thread"), &[], true).unwrap();
        assert_eq!(row.cost.as_deref(), Some("0.00011"));
    }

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
            ("codex", "", "unscoped", "gpt-local", "0.01", 5000, "proxy"),
            (
                "deepseek-harness",
                "deepseek-harness_same",
                "dsh",
                "fixture",
                "0.2",
                10,
                "proxy",
            ),
            ("codex", "zero", "free", "fixture-zero", "0", 30, "proxy"),
        ] {
            conn.execute("INSERT INTO proxy_request_logs(request_id,provider_id,app_type,session_id,model,pricing_model,total_cost_usd,latency_ms,status_code,created_at,input_tokens,data_source)
                VALUES(?1,'fixture',?2,?3,?4,?4,?5,1,200,?6,10,?7)",params![req,app,session,model,cost,time,source]).unwrap();
        }
        assert_eq!(
            lookup(&conn, Agent::DeepseekHarness, "x", Some("same"), &[], true)
                .unwrap()
                .cost
                .as_deref(),
            Some("0.2")
        );
        let trace_ids = ["routed".to_string()];
        assert_eq!(
            {
                let u = lookup(&conn, Agent::Codex, "key", Some("same"), &trace_ids, true).unwrap();
                (u.model, u.cost)
            },
            (Some("gpt-local".into()), Some("0.1334".into()))
        );
        assert_eq!(
            {
                let u =
                    lookup(&conn, Agent::Codex, "key", Some("same"), &trace_ids, false).unwrap();
                (u.model, u.cost)
            },
            (Some("gpt-b".into()), Some("0.1234".into()))
        );
        assert!(
            lookup(&conn, Agent::Codex, "x", Some("unpriced"), &[], false)
                .unwrap()
                .cost
                .is_none()
        );
        assert_eq!(
            lookup(&conn, Agent::Codex, "x", Some("zero"), &[], false)
                .unwrap()
                .cost
                .as_deref(),
            Some("0")
        );
    }
}

#[cfg(test)]
#[path = "claude_accounting_tests.rs"]
mod claude_accounting_tests;

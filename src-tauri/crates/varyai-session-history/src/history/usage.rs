//! Resolve card metadata on the history worker, using only already-listed sessions.
use super::{Agent, Row};
use rusqlite::{params, Connection};
use rust_decimal::Decimal;
use std::collections::HashMap;
use varyai_backend::database::Database;
use varyai_backend::proxy::intent::trace::{public_model, HistoryObservation, Store};
use varyai_backend::services::usage_stats::{
    history_usage_log_filter, history_usage_status_filter,
};

use varyai_backend::services::intent_routing::client::Manager;
use varyai_backend::services::usage_model_labels::{
    history_alias, history_key, is_codex_reference,
};

#[cfg(test)]
#[path = "usage_pricing_attribution_tests.rs"]
mod pricing_attribution_tests;

pub use varyai_backend::session_manager::history_shared::{
    audit_prefix, model_name, provider_gateway, provider_name, CostStatus, HistoryMetrics,
    ModelCost,
};

fn finish_cost(
    sum: Option<Decimal>,
    missing: bool,
    used_estimate: bool,
) -> (Option<String>, Option<CostStatus>) {
    let priced_total = sum.filter(|v| !missing || *v > Decimal::ZERO);
    let cost_status = priced_total.map(|v| {
        if missing {
            CostStatus::Partial
        } else if v.is_zero() {
            CostStatus::Free
        } else if used_estimate {
            CostStatus::Estimated
        } else {
            CostStatus::Complete
        }
    });
    (priced_total.map(|v| v.normalize().to_string()), cost_status)
}

#[derive(Default)]
struct PerModelAcc {
    sum: Option<Decimal>,
    missing: bool,
    used_estimate: bool,
}

impl PerModelAcc {
    fn record(&mut self, priced: Option<Decimal>, from_estimate: bool) -> rusqlite::Result<()> {
        if let Some(v) = priced {
            self.used_estimate |= from_estimate;
            self.sum = Some(
                self.sum
                    .unwrap_or_default()
                    .checked_add(v)
                    .ok_or(rusqlite::Error::InvalidQuery)?,
            );
        } else {
            self.missing = true;
        }
        Ok(())
    }

    fn finish(self, model: String) -> ModelCost {
        let (cost_usd, cost_status) = finish_cost(self.sum, self.missing, self.used_estimate);
        ModelCost {
            model,
            cost_usd,
            cost_status,
        }
    }
}

fn sort_model_costs(costs: &mut [ModelCost]) {
    costs.sort_by(|a, b| {
        let amount = |entry: &ModelCost| {
            entry
                .cost_usd
                .as_deref()
                .and_then(|value| value.parse::<Decimal>().ok())
        };
        amount(b)
            .is_some()
            .cmp(&amount(a).is_some())
            .then_with(|| amount(b).cmp(&amount(a)))
            .then_with(|| a.model.cmp(&b.model))
    });
}

fn model_already_listed(listed: &[String], candidate: &str) -> bool {
    listed.iter().any(|recorded| {
        recorded == candidate
            || recorded
                .strip_prefix(candidate)
                .is_some_and(|suffix| suffix.starts_with(" · "))
    })
}

fn resolve_model_costs(
    costs: Vec<ModelCost>,
    labels: &HashMap<String, (String, Option<String>)>,
) -> Vec<ModelCost> {
    let mut merged: std::collections::BTreeMap<String, PerModelAcc> =
        std::collections::BTreeMap::new();
    for entry in costs {
        let model = labels
            .get(&entry.model)
            .map(|(name, _)| name.clone())
            .unwrap_or(entry.model);
        let acc = merged.entry(model).or_default();
        let parsed = entry
            .cost_usd
            .as_deref()
            .and_then(|v| v.parse::<Decimal>().ok());
        match (parsed, entry.cost_status) {
            (Some(v), Some(CostStatus::Partial)) => {
                acc.missing = true;
                acc.sum = acc.sum.unwrap_or_default().checked_add(v);
            }
            (Some(v), Some(CostStatus::Estimated)) => {
                acc.used_estimate = true;
                acc.sum = acc.sum.unwrap_or_default().checked_add(v);
            }
            (Some(v), Some(CostStatus::Complete | CostStatus::Free) | None) => {
                acc.sum = acc.sum.unwrap_or_default().checked_add(v);
            }
            (None, _) => {
                acc.missing = true;
            }
        }
    }
    let mut out: Vec<_> = merged
        .into_iter()
        .map(|(model, acc)| acc.finish(model))
        .collect();
    sort_model_costs(&mut out);
    out
}

pub(super) fn recorded_cost_status(cost: Option<&str>) -> Option<CostStatus> {
    let n = cost?.parse::<Decimal>().ok()?;
    if n < Decimal::ZERO {
        return None;
    }
    Some(if n.is_zero() {
        CostStatus::Free
    } else {
        CostStatus::Complete
    })
}

fn estimated_cost_status(cost: Option<&str>) -> Option<CostStatus> {
    let n = cost?.parse::<Decimal>().ok()?;
    if n < Decimal::ZERO {
        return None;
    }
    Some(if n.is_zero() {
        CostStatus::Free
    } else {
        CostStatus::Estimated
    })
}

pub(super) fn recorded_model(value: &str) -> Option<String> {
    history_alias(value).or_else(|| model_name(value))
}

pub(super) type NativeUsage = HashMap<String, varyai_backend::proxy::usage::TokenUsage>;

pub(super) fn codex_journal(
    home: &cap_std::fs::Dir,
    file: &super::FileEntry,
    prefix: &[u8],
    whole: bool,
    budget: &mut usize,
) -> Option<varyai_ops::services::session_usage_codex::CodexHistoryUsage> {
    codex_journal_path(home, &file.path, &file.id, prefix, whole, budget)
}

pub(super) fn codex_journal_path(
    home: &cap_std::fs::Dir,
    path: &std::path::Path,
    id: &str,
    prefix: &[u8],
    whole: bool,
    budget: &mut usize,
) -> Option<varyai_ops::services::session_usage_codex::CodexHistoryUsage> {
    use varyai_ops::services::session_usage_codex::history_usage_with_total;
    if whole {
        return history_usage_with_total(path, id, prefix);
    }
    let len = usize::try_from(home.symlink_metadata(path).ok()?.len()).ok()?;
    if len > super::MAX_BYTES.min(*budget) {
        return None;
    }
    *budget -= len;
    let (bytes, complete) = super::read(home, path, len).ok()?;
    if !complete {
        return None;
    }
    history_usage_with_total(path, id, &bytes)
}

pub(super) fn sum_events(
    events: &[(String, varyai_backend::proxy::usage::TokenUsage)],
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

fn history_pricing(
    conn: &Connection,
    model: &str,
) -> Option<varyai_backend::proxy::usage::ModelPricing> {
    use varyai_backend::services::usage_stats::find_model_pricing;
    find_model_pricing(conn, model).or_else(|| {
        let (model_id, _) = model.split_once(" · ")?;
        find_model_pricing(conn, model_id)
    })
}

#[cfg(test)]
pub(super) fn estimate(
    conn: &Connection,
    usage: &NativeUsage,
    direct_models: &HashMap<String, String>,
) -> Option<String> {
    estimate_with_breakdown(conn, usage, direct_models).map(|(total, _)| total)
}

fn estimate_with_breakdown(
    conn: &Connection,
    usage: &NativeUsage,
    direct_models: &HashMap<String, String>,
) -> Option<(String, Vec<ModelCost>)> {
    use varyai_backend::proxy::usage::CostCalculator;
    if usage.is_empty() {
        return None;
    }
    let mut sum = Decimal::ZERO;
    let mut per_model: std::collections::BTreeMap<String, Decimal> =
        std::collections::BTreeMap::new();
    for (model, tokens) in usage {
        let mapped = history_key(model).and_then(|key| direct_models.get(&key));
        let pricing = history_pricing(conn, mapped.map_or(model.as_str(), String::as_str))?;
        if !pricing.context_tiers.is_empty() {
            return None;
        }
        let cost = CostCalculator::calculate(tokens, &pricing, Decimal::ONE).total_cost;
        sum = sum.checked_add(cost)?;
        if let Some(label) = recorded_model(model) {
            let entry = per_model.entry(label).or_insert(Decimal::ZERO);
            *entry = entry.checked_add(cost)?;
        }
    }
    let mut breakdown: Vec<_> = per_model
        .into_iter()
        .map(|(model, amount)| {
            let cost_str = amount.normalize().to_string();
            let cost_status = estimated_cost_status(Some(cost_str.as_str()));
            ModelCost {
                model,
                cost_usd: Some(cost_str),
                cost_status,
            }
        })
        .collect();
    sort_model_costs(&mut breakdown);
    Some((sum.normalize().to_string(), breakdown))
}

#[cfg(test)]
fn estimate_events(
    conn: &Connection,
    events: &[(String, varyai_backend::proxy::usage::TokenUsage)],
    direct_models: &HashMap<String, String>,
) -> Option<String> {
    estimate_events_with_breakdown(conn, events, direct_models).map(|(total, _)| total)
}

fn estimate_events_with_breakdown(
    conn: &Connection,
    events: &[(String, varyai_backend::proxy::usage::TokenUsage)],
    direct_models: &HashMap<String, String>,
) -> Option<(String, Vec<ModelCost>)> {
    if events.is_empty() {
        return None;
    }
    let mut sum = Decimal::ZERO;
    let mut per_model: std::collections::BTreeMap<String, Decimal> =
        std::collections::BTreeMap::new();
    for (model, tokens) in events {
        let mapped = history_key(model).and_then(|key| direct_models.get(&key));
        let pricing = history_pricing(conn, mapped.map_or(model.as_str(), String::as_str))?;
        let cost =
            varyai_backend::proxy::usage::CostCalculator::calculate(tokens, &pricing, Decimal::ONE)
                .total_cost;
        sum = sum.checked_add(cost)?;
        if let Some(label) = recorded_model(model) {
            let entry = per_model.entry(label).or_insert(Decimal::ZERO);
            *entry = entry.checked_add(cost)?;
        }
    }
    let mut breakdown: Vec<_> = per_model
        .into_iter()
        .map(|(model, amount)| {
            let cost_str = amount.normalize().to_string();
            let cost_status = estimated_cost_status(Some(cost_str.as_str()));
            ModelCost {
                model,
                cost_usd: Some(cost_str),
                cost_status,
            }
        })
        .collect();
    sort_model_costs(&mut breakdown);
    Some((sum.normalize().to_string(), breakdown))
}

fn native_cache_savings(
    conn: &Connection,
    usage: &NativeUsage,
    events: Option<&[(String, varyai_backend::proxy::usage::TokenUsage)]>,
    direct_models: &HashMap<String, String>,
) -> Option<String> {
    let mut saved = Decimal::ZERO;
    let tokens: Vec<_> = if let Some(events) = events {
        events.iter().map(|event| (&event.0, &event.1)).collect()
    } else {
        usage.iter().collect()
    };
    for (model, tokens) in tokens {
        if tokens.cache_read_tokens == 0 {
            continue;
        }
        let mapped = history_key(model).and_then(|key| direct_models.get(&key));
        let pricing = history_pricing(conn, mapped.map_or(model.as_str(), String::as_str))?;
        if events.is_none() && !pricing.context_tiers.is_empty() {
            return None;
        }
        let prompt = u64::from(tokens.input_tokens)
            + u64::from(tokens.cache_read_tokens)
            + u64::from(tokens.cache_creation_tokens);
        let pricing = pricing.for_prompt(prompt);
        let difference = pricing
            .input_cost_per_million
            .checked_sub(pricing.cache_read_cost_per_million)?;
        saved = saved.checked_add(
            difference
                .checked_mul(tokens.cache_read_tokens.into())?
                .checked_div(1_000_000.into())?,
        )?;
    }
    (saved > Decimal::ZERO).then(|| saved.normalize().to_string())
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
            format!("{}tier-history", varyai_backend::services::model_pricing::CONTEXT_TIER_PREFIX),
            r#"[{"above":100,"inputCostPerMillion":"4","outputCostPerMillion":"8","cacheReadCostPerMillion":"0.4","cacheCreationCostPerMillion":"4"}]"#
        ]).unwrap();
        let request = (
            "tier-history".to_string(),
            varyai_backend::proxy::usage::TokenUsage {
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

pub(crate) trait HistoryMetricsExt {
    fn native(usage: &NativeUsage) -> Self;
    fn fill_native_tokens(&mut self, usage: &NativeUsage, fallback_total: Option<u64>);
}

impl HistoryMetricsExt for HistoryMetrics {
    fn native(usage: &NativeUsage) -> Self {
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
    fn fill_native_tokens(&mut self, usage: &NativeUsage, fallback_total: Option<u64>) {
        if self.input_tokens.is_none() && self.output_tokens.is_none() {
            let native = Self::native(usage);
            self.input_tokens = native.input_tokens;
            self.output_tokens = native.output_tokens;
            self.cache_read_tokens = native.cache_read_tokens;
            self.cache_creation_tokens = native.cache_creation_tokens;
            self.cache_hit_rate = self.cache_hit_rate.or(native.cache_hit_rate);
            if self.input_tokens.is_none()
                && self.output_tokens.is_none()
                && self.cache_read_tokens.is_none()
                && self.cache_creation_tokens.is_none()
            {
                self.total_tokens = fallback_total.filter(|&total| total > 0);
            }
        }
    }
}

#[derive(Default)]
struct SessionUsage {
    provider: Option<(String, Option<String>)>,
    model_alias: Option<String>,
    model: Option<String>,
    models: Vec<String>,
    cost: Option<String>,
    cost_status: Option<CostStatus>,
    model_costs: Vec<ModelCost>,
    recorded_cost: bool,
    metrics: HistoryMetrics,
}

// Count attributable findings, not repeat triggers that older audit rows can
// aggregate across sessions. No matched text is needed for this projection.
pub(super) const REDACTIONS: &str = "SELECT session_id,COUNT(DISTINCT id) FROM (
    SELECT id,session_id FROM security_audit_logs WHERE app_type=?1
      AND action_taken IN ('redact','redact_restore') AND session_id IS NOT NULL
    UNION SELECT audit_id,session_id FROM security_history_redactions WHERE app_type=?1
) WHERE 1=1";

fn native_redactions(conn: &Connection, agent: Agent, rows: &mut [Row]) -> rusqlite::Result<()> {
    let mut stmt = conn.prepare_cached(&format!(
        "{REDACTIONS} AND session_id IN (SELECT value FROM json_each(?2))"
    ))?;
    for row in rows {
        let mut ids = Vec::new();
        if let Some(id) = super::redactions::session_id(agent, &row.native_id) {
            ids.push(id);
        }
        if let Some(scope) = &row.hermes_audit_scope {
            if !ids.contains(scope) {
                ids.push(scope.clone());
            }
        }
        for alt in &row.gateway_session_ids {
            if let Some(id) = super::redactions::session_id(agent, alt) {
                if !ids.contains(&id) {
                    ids.push(id);
                }
            }
        }
        if ids.is_empty() {
            continue;
        }
        row.metrics.redactions = stmt.query_row(
            params![agent.gateway_id(), serde_json::json!(ids).to_string()],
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
    let keys = [key.to_owned()];
    let raw_ids: Vec<&str> = native_id.into_iter().collect();
    lookup_for_sessions(conn, agent, &keys, &raw_ids, requests, native)
}

fn lookup_for_sessions(
    conn: &Connection,
    agent: Agent,
    keys: &[String],
    raw_ids: &[&str],
    requests: &[String],
    native: bool,
) -> rusqlite::Result<SessionUsage> {
    let mut ids = Vec::new();
    let mut push_unique = |value: String| {
        if !ids.contains(&value) {
            ids.push(value);
        }
    };
    for key in keys {
        push_unique(format!("history v1:{key}"));
    }
    for &id in raw_ids {
        push_unique(id.to_owned());
        if prefixed(agent) {
            push_unique(format!("{}_{id}", agent.gateway_id()));
        }
    }
    let fresh = varyai_backend::services::sql_helpers::fresh_input_sql("l");
    let dedup = history_usage_log_filter("l");
    let status = history_usage_status_filter("l");
    let mut stmt = conn.prepare_cached(&format!(
        "WITH proxy_request_logs AS (SELECT l.rowid AS log_order,l.* FROM main.proxy_request_logs l
         WHERE (l.session_id IN (SELECT value FROM json_each(?1))
             OR l.request_id IN (SELECT value FROM json_each(?2)))
           AND l.app_type=?3 AND {status}
           AND (?4 OR COALESCE(l.data_source,'proxy')='proxy')
           AND (COALESCE(l.data_source,'proxy')='proxy'
                OR l.session_id IN (SELECT value FROM json_each(?5)))
           ) SELECT l.model,l.total_cost_usd,l.pricing_model,{fresh},l.cache_read_tokens,l.cache_creation_tokens,
                    l.cost_multiplier,l.input_cost_usd,l.cache_read_cost_usd,l.provider_id,
                    (SELECT p.name FROM providers p WHERE p.id=l.provider_id AND p.app_type=l.app_type),l.output_tokens,l.data_source,
                    (SELECT s.kind FROM usage_request_scopes s WHERE s.request_id=l.request_id AND s.app_type=l.app_type) FROM proxy_request_logs l
         WHERE {dedup} ORDER BY l.created_at DESC,l.log_order DESC"
    ))?;
    let mut records = stmt.query(params![
        serde_json::json!(ids).to_string(),
        serde_json::json!(requests).to_string(),
        agent.gateway_id(),
        native,
        serde_json::json!(raw_ids).to_string()
    ])?;
    let policy = varyai_backend::proxy::security::get_security_runtime();
    let mut model = None;
    let mut model_alias = None;
    let mut provider = None;
    let mut sum: Option<Decimal> = None;
    let mut missing = false;
    let mut recorded_cost = true;
    let mut used_estimate = false;
    let mut total_input = 0_u64;
    let mut total_hits = 0_u64;
    let mut fresh_tokens = 0_u64;
    let mut output_tokens = 0_u64;
    let mut write_tokens = 0_u64;
    let mut saved = Some(Decimal::ZERO);
    let mut rates = HashMap::new();
    let mut breakdown = std::collections::BTreeMap::<
        String,
        (
            varyai_backend::session_manager::history_shared::UsageBreakdown,
            Option<Decimal>,
        ),
    >::new();
    let mut models = std::collections::BTreeSet::new();
    let mut per_model: std::collections::BTreeMap<String, PerModelAcc> =
        std::collections::BTreeMap::new();
    while let Some(record) = records.next()? {
        let name: String = record.get(0)?;
        let record_model_label = recorded_model(&name).map(|mut name| {
            if history_alias(&name).is_none() {
                if let Some(supplier) = record
                    .get::<_, Option<String>>(10)
                    .ok()
                    .flatten()
                    .as_deref()
                    .and_then(provider_name)
                {
                    let suffix = format!(" · {supplier}");
                    if !name.ends_with(&suffix) {
                        name.push_str(&suffix);
                    }
                }
            }
            name
        });
        if let Some(label) = &record_model_label {
            models.insert(label.clone());
        }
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
                let name = price_model
                    .filter(|s| !s.is_empty())
                    .unwrap_or(record.get(0)?);
                let prompt = fresh.saturating_add(hits).saturating_add(writes);
                rates
                    .entry(name.clone())
                    .or_insert_with(|| history_pricing(conn, &name))
                    .as_ref()
                    .map(|p| p.for_prompt(prompt))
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
        let mut from_estimate = false;
        let priced = match amount {
            Some(v) if v > Decimal::ZERO => Some(v),
            Some(v) if v.is_zero() => {
                recorded_cost = false;
                let name = record
                    .get::<_, Option<String>>(2)?
                    .filter(|s| !s.is_empty())
                    .unwrap_or(record.get(0)?);
                let tokens = varyai_backend::proxy::usage::TokenUsage {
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
                        let calc = varyai_backend::proxy::usage::CostCalculator::calculate(
                            &tokens, p, multiplier,
                        )
                        .total_cost;
                        if calc > Decimal::ZERO {
                            from_estimate = true;
                        }
                        calc
                    })
            }
            _ => None,
        };
        if let Some(label) = record_model_label {
            per_model
                .entry(label)
                .or_default()
                .record(priced, from_estimate)?;
        }
        let kind = record
            .get::<_, Option<String>>(13)?
            .filter(|kind| matches!(kind.as_str(), "main" | "subagent" | "auxiliary"))
            .unwrap_or_else(|| "unclassified".into());
        let (category, category_cost) = breakdown.entry(kind.clone()).or_insert_with(|| {
            (
                varyai_backend::session_manager::history_shared::UsageBreakdown {
                    kind,
                    ..Default::default()
                },
                Some(Decimal::ZERO),
            )
        });
        category.requests += 1;
        category.input_tokens += fresh;
        category.output_tokens += record.get::<_, u64>(11)?;
        category.cache_read_tokens += hits;
        category.cache_creation_tokens += writes;
        *category_cost = category_cost
            .zip(priced)
            .and_then(|(sum, cost)| sum.checked_add(cost));
        if let Some(v) = priced {
            used_estimate |= from_estimate;
            sum = Some(
                sum.unwrap_or_default()
                    .checked_add(v)
                    .ok_or(rusqlite::Error::InvalidQuery)?,
            );
        } else {
            missing = true;
        }
    }
    let (cost, cost_status) = finish_cost(sum, missing, used_estimate);
    let mut model_costs: Vec<_> = per_model
        .into_iter()
        .map(|(model, acc)| acc.finish(model))
        .collect();
    sort_model_costs(&mut model_costs);
    Ok(SessionUsage {
        provider,
        model,
        model_alias,
        models: models.into_iter().collect(),
        metrics: HistoryMetrics {
            total_tokens: None,
            usage_breakdown: breakdown
                .into_values()
                .map(|(mut category, cost)| {
                    category.cost_usd = cost.map(|v| v.normalize().to_string());
                    category
                })
                .collect(),
            input_tokens: (total_input > 0 || output_tokens > 0).then_some(fresh_tokens),
            output_tokens: (total_input > 0 || output_tokens > 0).then_some(output_tokens),
            cache_read_tokens: (total_input > 0 || output_tokens > 0).then_some(total_hits),
            cache_creation_tokens: (total_input > 0 || output_tokens > 0).then_some(write_tokens),
            cache_hit_rate: if total_input > 0 {
                Some(total_hits as f64 / total_input as f64)
            } else {
                None
            },
            cache_saved_usd: saved
                .filter(|v| total_hits > 0 && *v > Decimal::ZERO)
                .map(|v| v.normalize().to_string()),
            redactions: 0,
        },
        cost,
        cost_status,
        model_costs,
        recorded_cost: recorded_cost && !missing,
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
    let policy = varyai_backend::proxy::security::get_security_runtime();
    keys.into_iter()
        .filter_map(|(raw, key)| {
            let display = labels.get(&key).cloned().or_else(|| {
                let text = varyai_backend::proxy::intent::trace::safe_history_text(&raw, &policy);
                (!text.is_empty()).then_some((text, None))
            })?;
            Some((raw, display))
        })
        .collect()
}

// ZCode saves "providerId/modelId" in tasks.model, including the picker label on shared routes.
pub fn zcode<'a>(
    db: &Database,
    connections: &varyai_backend::services::agent_connections::Manager,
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

// T3 Code persists readable ASCII wire slugs from `project_readable` in its local SQLite
// and managed Codex rollouts. Map them back through T3 Code's connection receipt so history
// cards show clean model/provider labels and rollout fallback pricing resolves canonical aliases.
pub fn t3code(
    db: &Database,
    connections: &varyai_backend::services::agent_connections::Manager,
    rows: &mut [Row],
) {
    if rows.is_empty() {
        return;
    }
    let Ok(Some(receipt)) = connections.load("t3code") else {
        return;
    };
    if receipt.model_map.is_empty() {
        return;
    }
    let mut selectors = HashMap::new();
    for row in rows.iter() {
        let Some(wire) = row.model.as_deref() else {
            continue;
        };
        if let Some(id) = receipt
            .model_map
            .get(wire)
            .and_then(|alias| history_key(alias))
        {
            selectors.insert(wire.to_owned(), id);
        }
    }
    let mut labels = HashMap::new();
    let requested: Vec<_> = selectors
        .values()
        .cloned()
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .collect();
    for batch in requested.chunks(varyai_backend::services::usage_model_labels::MAX_REQUEST_IDS) {
        for label in db.get_usage_model_labels(batch).unwrap_or_default() {
            labels.insert(label.id.clone(), label);
        }
    }
    let mut normalized_map: HashMap<String, Option<&str>> = HashMap::new();
    for (wire, alias) in &receipt.model_map {
        if history_key(alias).is_none() {
            continue;
        }
        let key = varyai_ops::services::session_usage_codex::normalize_codex_model(wire);
        normalized_map
            .entry(key)
            .and_modify(|slot| {
                if *slot != Some(alias.as_str()) {
                    *slot = None;
                }
            })
            .or_insert(Some(alias.as_str()));
    }
    let resolve_usage_alias = |model: &str| -> Option<&str> {
        receipt
            .model_map
            .get(model)
            .map(String::as_str)
            .filter(|alias| history_key(alias).is_some())
            .or_else(|| {
                let normalized =
                    varyai_ops::services::session_usage_codex::normalize_codex_model(model);
                normalized_map.get(&normalized).copied().flatten()
            })
    };
    for row in rows.iter_mut() {
        if let Some(label) = row
            .model
            .as_deref()
            .and_then(|wire| selectors.get(wire))
            .and_then(|id| labels.get(id))
        {
            if let Some(name) = model_name(&label.display_name).or_else(|| model_name(&label.model))
            {
                row.model = Some(name);
                if let Some(supplier) = provider_name(&label.provider_name) {
                    row.provider = Some(supplier);
                }
            }
        }
        if let Some(events) = row.native_usage_events.as_mut() {
            let mut changed = false;
            for (model, _) in events.iter_mut() {
                if let Some(alias) = resolve_usage_alias(model.as_str()) {
                    *model = alias.to_owned();
                    changed = true;
                }
            }
            if changed {
                row.native_usage = sum_events(events).unwrap_or_default();
            }
        } else if !row.native_usage.is_empty() {
            let mut remapped = NativeUsage::new();
            let mut overflow = false;
            for (model, tokens) in &row.native_usage {
                let target = resolve_usage_alias(model.as_str())
                    .map(str::to_owned)
                    .unwrap_or_else(|| model.clone());
                let total = remapped.entry(target).or_default();
                let Some(input) = total.input_tokens.checked_add(tokens.input_tokens) else {
                    overflow = true;
                    break;
                };
                let Some(output) = total.output_tokens.checked_add(tokens.output_tokens) else {
                    overflow = true;
                    break;
                };
                let Some(read) = total
                    .cache_read_tokens
                    .checked_add(tokens.cache_read_tokens)
                else {
                    overflow = true;
                    break;
                };
                let Some(write) = total
                    .cache_creation_tokens
                    .checked_add(tokens.cache_creation_tokens)
                else {
                    overflow = true;
                    break;
                };
                total.input_tokens = input;
                total.output_tokens = output;
                total.cache_read_tokens = read;
                total.cache_creation_tokens = write;
            }
            if !overflow {
                row.native_usage = remapped;
            }
        }
    }
}

pub fn native(
    db: &Database,
    store: &Store,
    agent: Agent,
    rows: &mut [Row],
    client: Option<&Manager>,
) {
    let routing = db.routing_usage_names().unwrap_or_default();
    let mut requests = store.history_request_ids();
    for (key, ids) in store.history_native_request_ids(
        agent,
        rows.iter().flat_map(|r| {
            std::iter::once(r.native_id.as_str())
                .chain(r.gateway_session_ids.iter().map(String::as_str))
        }),
    ) {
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
        .chunks(varyai_backend::services::usage_model_labels::MAX_REQUEST_IDS)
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
        let primary_id = row
            .gateway_session_ids
            .first()
            .map(String::as_str)
            .unwrap_or(&row.native_id);
        let primary_key = store.history_match_key(agent.gateway_id(), primary_id);
        let mut extra_keys = Vec::new();
        for id in row
            .gateway_session_ids
            .iter()
            .skip(1)
            .map(String::as_str)
            .chain(std::iter::once(row.native_id.as_str()))
        {
            let key = store.history_match_key(agent.gateway_id(), id);
            if key != primary_key && !extra_keys.contains(&key) {
                extra_keys.push(key);
            }
        }
        row.match_key = Some(primary_key);
        row.extra_match_keys = extra_keys;
    }
    if let Ok(conn) = db.conn.lock() {
        for row in &mut *rows {
            let Some(primary_key) = row.match_key.as_deref() else {
                continue;
            };
            let mut all_keys = Vec::with_capacity(1 + row.extra_match_keys.len());
            all_keys.push(primary_key.to_owned());
            all_keys.extend(row.extra_match_keys.iter().cloned());
            let mut raw_ids = Vec::with_capacity(1 + row.gateway_session_ids.len());
            raw_ids.push(row.native_id.as_str());
            for id in &row.gateway_session_ids {
                if !raw_ids.contains(&id.as_str()) {
                    raw_ids.push(id.as_str());
                }
            }
            let mut row_requests = Vec::new();
            for key in &all_keys {
                if let Some(ids) = requests.get(key) {
                    for id in ids {
                        if !row_requests.contains(id) {
                            row_requests.push(id.clone());
                        }
                    }
                }
            }
            if let Ok(usage) =
                lookup_for_sessions(&conn, agent, &all_keys, &raw_ids, &row_requests, true)
            {
                row.provider = row
                    .provider
                    .take()
                    .or_else(|| ledger_provider(&usage, row.model.as_deref(), &routing));
                row.models.extend(usage.models);
                if row.model_alias.is_none() {
                    row.model = row.model.take().or(usage.model);
                }
                row.model_alias = row.model_alias.take().or(usage.model_alias);
                row.metrics = usage.metrics;
                let keep_native = !usage.recorded_cost
                    && row
                        .cost_usd
                        .as_deref()
                        .and_then(|cost| cost.parse::<Decimal>().ok())
                        .is_some_and(|cost| cost > Decimal::ZERO);
                if !keep_native {
                    if let Some(cost) = usage.cost {
                        row.cost_usd = Some(cost);
                        row.cost_status = usage.cost_status;
                    }
                    if !usage.model_costs.is_empty() {
                        row.model_costs = usage.model_costs;
                    }
                }
                if row.cost_usd.is_some() && row.cost_status.is_none() {
                    row.cost_status = recorded_cost_status(row.cost_usd.as_deref());
                }
            }
            if row.cost_usd.is_none() {
                let estimated = if let Some(events) = &row.native_usage_events {
                    estimate_events_with_breakdown(&conn, events, &price_models)
                } else {
                    estimate_with_breakdown(&conn, &row.native_usage, &price_models)
                };
                if let Some((cost, breakdown)) = estimated {
                    row.cost_status = estimated_cost_status(Some(cost.as_str()));
                    row.cost_usd = Some(cost);
                    row.model_costs = breakdown;
                }
            }
            if row.metrics.input_tokens.is_none() && row.metrics.output_tokens.is_none() {
                row.metrics.cache_saved_usd = native_cache_savings(
                    &conn,
                    &row.native_usage,
                    row.native_usage_events.as_deref(),
                    &price_models,
                );
            }
        }
    }
    for row in rows.iter_mut() {
        row.metrics
            .fill_native_tokens(&row.native_usage, row.native_total_tokens);
        for model in row
            .native_usage
            .keys()
            .filter_map(|model| recorded_model(model))
        {
            if !model_already_listed(&row.models, &model) {
                row.models.push(model);
            }
        }
        if row.models.is_empty() {
            row.models
                .extend(row.model_alias.clone().or(row.model.clone()));
        }
        if !row.model_costs.is_empty() {
            let existing: Vec<String> = row.model_costs.iter().map(|c| c.model.clone()).collect();
            for model in &row.models {
                if !model_already_listed(&existing, model) {
                    row.model_costs.push(ModelCost {
                        model: model.clone(),
                        cost_usd: None,
                        cost_status: None,
                    });
                }
            }
        }
    }
    let labels = resolved_labels(
        db,
        rows.iter()
            .flat_map(|row| {
                row.model_alias
                    .iter()
                    .chain(row.models.iter())
                    .chain(row.model_costs.iter().map(|c| &c.model))
                    .cloned()
            })
            .collect(),
        client,
    );
    for row in rows.iter_mut() {
        for model in &mut row.models {
            if let Some((name, _)) = labels.get(model) {
                *model = name.clone();
            }
        }
        row.models.sort();
        row.models.dedup();
        if !row.model_costs.is_empty() {
            row.model_costs = resolve_model_costs(std::mem::take(&mut row.model_costs), &labels);
        }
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

pub fn gateway(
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
                r.models = usage.models;
                r.cost_usd = usage.cost;
                r.cost_status = usage.cost_status;
                r.model_costs = usage.model_costs;
                r.metrics = usage.metrics;
            }
        }
    }
    let labels = resolved_labels(
        db,
        rows.iter()
            .flat_map(|r| {
                r.model_alias
                    .iter()
                    .chain(r.models.iter())
                    .chain(r.model_costs.iter().map(|c| &c.model))
                    .cloned()
            })
            .collect(),
        client,
    );
    for row in rows.iter_mut() {
        for model in &mut row.models {
            if let Some((name, _)) = labels.get(model) {
                *model = name.clone();
            }
        }
        row.models.sort();
        row.models.dedup();
        if !row.model_costs.is_empty() {
            row.model_costs = resolve_model_costs(std::mem::take(&mut row.model_costs), &labels);
        }
        if row.model.is_empty() {
            if let Some((name, provider)) = row.model_alias.as_ref().and_then(|id| labels.get(id)) {
                row.model.clone_from(name);
                row.provider = row.provider.take().or_else(|| provider.clone());
            }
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
    fn routing_group_history_requires_recorded_bills_not_current_defaults_for_every_agent() {
        use crate::history::{trash, Reference};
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
        let tokens = varyai_backend::proxy::usage::TokenUsage {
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
            models: Vec::new(),
            provider: None,
            model_gateway: None,
            model_alias: Some(alias.clone()),
            response_id: None,
            cost_usd: None,
            cost_status: None,
            model_costs: Vec::new(),
            metrics: Default::default(),
            cost_credits: None,
            native_usage: HashMap::from([(alias.clone(), tokens.clone())]),
            native_total_tokens: None,
            native_usage_events: (agent == Agent::Codex)
                .then(|| vec![(alias.clone(), tokens.clone())]),
            hermes_audit_scope: None,
            gateway_session_ids: Vec::new(),
            native_id: "fixture-session".into(),
            match_key: None,
            extra_match_keys: Vec::new(),
        };
        for agent in Agent::ALL {
            let mut rows = [card(agent), card(agent)];
            rows[1].cost_usd = Some("0.05".into());
            native(&db, &store, agent, &mut rows, None);
            assert_eq!(rows[0].cost_usd, None, "{agent:?}");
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
        use varyai_backend::services::usage_model_labels::UsageModelLabel;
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
            varyai_backend::proxy::usage::TokenUsage {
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

    #[test]
    fn gateway_session_ids_correlate_ledger_and_redactions_for_every_agent() {
        use crate::history::{trash, Reference};
        let db = Database::memory().unwrap();
        let store = Store::default();
        for agent in Agent::ALL {
            let app = agent.gateway_id();
            let bound = "bound-gateway-session";
            let bound_key = store.history_match_key(app, bound);
            let native_key = store.history_match_key(app, "app-thread-id");
            {
                let conn = db.conn.lock().unwrap();
                conn.execute("DELETE FROM proxy_request_logs", []).unwrap();
                conn.execute(
                    "INSERT INTO proxy_request_logs(request_id,provider_id,app_type,session_id,model,pricing_model,input_tokens,output_tokens,total_cost_usd,latency_ms,status_code,created_at,input_token_semantics)
                     VALUES('req-bound','fixture',?1,?2,'fixture-model','fixture-model',12,3,'0.04',1,200,1,2)",
                    params![app, format!("history v1:{bound_key}")],
                )
                .unwrap();
            }
            {
                let audit = db.extension_connection().lock().unwrap();
                audit
                    .execute("DELETE FROM security_audit_logs", [])
                    .unwrap();
                if let Some(scoped) = super::super::redactions::session_id(agent, bound) {
                    audit
                        .execute(
                            "INSERT INTO security_audit_logs(id,timestamp,request_id,app_type,provider_id,rule_id,rule_name,rule_category,risk_level,action_taken,session_id,matched_snippet_masked)
                             VALUES(1,1,'req-bound',?1,'fixture','rule','Rule','pii','warning','redact',?2,'[masked]')",
                            params![app, scoped],
                        )
                        .unwrap();
                }
            }
            let mut rows = [Row {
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
                models: Vec::new(),
                provider: None,
                model_gateway: None,
                model_alias: None,
                response_id: None,
                cost_usd: None,
                cost_status: None,
                model_costs: Vec::new(),
                metrics: Default::default(),
                cost_credits: None,
                native_usage: Default::default(),
                native_total_tokens: None,
                native_usage_events: None,
                hermes_audit_scope: None,
                gateway_session_ids: vec![bound.into()],
                native_id: "app-thread-id".into(),
                match_key: None,
                extra_match_keys: Vec::new(),
            }];
            native(&db, &store, agent, &mut rows, None);
            assert_eq!(
                rows[0].match_key.as_deref(),
                Some(bound_key.as_str()),
                "{agent:?}"
            );
            assert_eq!(rows[0].extra_match_keys, vec![native_key], "{agent:?}");
            assert_eq!(rows[0].cost_usd.as_deref(), Some("0.04"), "{agent:?}");
            let metrics = serde_json::to_value(&rows[0].metrics).unwrap();
            assert_eq!(metrics["inputTokens"], 12, "{agent:?}");
            assert_eq!(metrics["outputTokens"], 3, "{agent:?}");
            assert_eq!(metrics["redactions"], 1, "{agent:?}");
        }
    }

    #[test]
    fn codex_total_tokens_without_breakdown_surfaces_total_only_metrics() {
        let temp = tempfile::tempdir().unwrap();
        let canonical = temp.path().canonicalize().unwrap();
        let root = canonical.as_path();
        let folder = root.join("sessions");
        std::fs::create_dir_all(&folder).unwrap();

        let id_total_snapshot = uuid::Uuid::new_v4().to_string();
        let id_last_only = uuid::Uuid::new_v4().to_string();
        let id_db_only = uuid::Uuid::new_v4().to_string();
        let id_normal = uuid::Uuid::new_v4().to_string();

        // 1. total_token_usage has total_tokens=740 with all 4 breakdown fields 0 (including duplicate replay)
        let tc_740 = serde_json::json!({
            "timestamp": "2026-12-16T04:01:00Z",
            "type": "event_msg",
            "payload": {
                "type": "token_count",
                "info": {
                    "total_token_usage": {
                        "input_tokens": 0,
                        "cached_input_tokens": 0,
                        "cache_write_input_tokens": 0,
                        "output_tokens": 0,
                        "reasoning_output_tokens": 0,
                        "total_tokens": 740
                    },
                    "last_token_usage": {
                        "input_tokens": 0,
                        "cached_input_tokens": 0,
                        "cache_write_input_tokens": 0,
                        "output_tokens": 0,
                        "reasoning_output_tokens": 0,
                        "total_tokens": 0
                    }
                }
            }
        });
        std::fs::write(
            folder.join(format!("rollout-2026-{id_total_snapshot}.jsonl")),
            format!(
                "{}\n{}\n{tc_740}\n{tc_740}\n",
                serde_json::json!({"type":"session_meta","payload":{"id":id_total_snapshot,"cwd":"/fixture"}}),
                serde_json::json!({"timestamp":"2026-12-16T04:01:00Z","type":"response_item","payload":{"type":"message","role":"user","content":[{"type":"input_text","text":"Synthetic prompt"}]}})
            ),
        )
        .unwrap();

        // 2. last_token_usage has total_tokens=291 while total_token_usage.total_tokens=0 and all parts=0
        let tc_291 = serde_json::json!({
            "timestamp": "2026-12-16T04:02:00Z",
            "type": "event_msg",
            "payload": {
                "type": "token_count",
                "info": {
                    "total_token_usage": {"input_tokens": 0, "output_tokens": 0, "total_tokens": 0},
                    "last_token_usage": {"input_tokens": 0, "output_tokens": 0, "total_tokens": 291}
                }
            }
        });
        std::fs::write(
            folder.join(format!("rollout-2026-{id_last_only}.jsonl")),
            format!(
                "{}\n{}\n{tc_291}\n",
                serde_json::json!({"type":"session_meta","payload":{"id":id_last_only,"cwd":"/fixture"}}),
                serde_json::json!({"timestamp":"2026-12-16T04:02:00Z","type":"response_item","payload":{"type":"message","role":"user","content":[{"type":"input_text","text":"Synthetic prompt"}]}})
            ),
        )
        .unwrap();

        // 3. No token_count in rollout, but state_5.sqlite records tokens_used=16
        std::fs::write(
            folder.join(format!("rollout-2026-{id_db_only}.jsonl")),
            format!(
                "{}\n{}\n",
                serde_json::json!({"type":"session_meta","payload":{"id":id_db_only,"cwd":"/fixture"}}),
                serde_json::json!({"timestamp":"2026-12-16T04:03:00Z","type":"response_item","payload":{"type":"message","role":"user","content":[{"type":"input_text","text":"Synthetic prompt"}]}})
            ),
        )
        .unwrap();
        let state = rusqlite::Connection::open(
            root.join(varyai_backend::codex_state_db::CODEX_STATE_DB_FILENAME),
        )
        .unwrap();
        state
            .execute_batch(
                "CREATE TABLE threads(id TEXT, title TEXT, model TEXT, tokens_used INTEGER)",
            )
            .unwrap();
        state
            .execute(
                "INSERT INTO threads VALUES(?1, 'DB total', 'gpt-5', 16)",
                [&id_db_only],
            )
            .unwrap();
        drop(state);

        // 4. Normal session with real breakdown keeps breakdown counters and omits totalTokens
        let tc_normal = serde_json::json!({
            "timestamp": "2026-12-16T04:04:00Z",
            "type": "event_msg",
            "payload": {
                "type": "token_count",
                "info": {
                    "total_token_usage": {
                        "input_tokens": 100,
                        "cached_input_tokens": 20,
                        "output_tokens": 30,
                        "total_tokens": 130
                    }
                }
            }
        });
        std::fs::write(
            folder.join(format!("rollout-2026-{id_normal}.jsonl")),
            format!(
                "{}\n{}\n{tc_normal}\n",
                serde_json::json!({"type":"session_meta","payload":{"id":id_normal,"cwd":"/fixture"}}),
                serde_json::json!({"timestamp":"2026-12-16T04:04:00Z","type":"response_item","payload":{"type":"message","role":"user","content":[{"type":"input_text","text":"Synthetic prompt"}]}})
            ),
        )
        .unwrap();

        let mut page = crate::history::list_page(
            Agent::Codex,
            0,
            &[(root, crate::history::store(root).unwrap())],
            &crate::history::trash::Index::new(),
            None,
        )
        .unwrap();
        let db = Database::memory().unwrap();
        let store = Store::default();
        native(&db, &store, Agent::Codex, &mut page.rows, None);

        let by_id: HashMap<_, _> = page
            .rows
            .iter()
            .map(|r| (r.native_id.as_str(), r))
            .collect();

        for (id, expected_total) in [
            (id_total_snapshot.as_str(), 740_u64),
            (id_last_only.as_str(), 291_u64),
            (id_db_only.as_str(), 16_u64),
        ] {
            let row = by_id[id];
            let m = serde_json::to_value(&row.metrics).unwrap();
            assert_eq!(m["totalTokens"], expected_total, "id={id}");
            assert!(m.get("inputTokens").is_none(), "id={id}");
            assert!(m.get("outputTokens").is_none(), "id={id}");
            assert!(m.get("cacheReadTokens").is_none(), "id={id}");
            assert!(m.get("cacheCreationTokens").is_none(), "id={id}");
            assert!(
                row.cost_usd.is_none(),
                "must not fabricate cost for total-only row"
            );
            assert!(row.metrics.cache_hit_rate.is_none());
        }

        let normal = by_id[id_normal.as_str()];
        let nm = serde_json::to_value(&normal.metrics).unwrap();
        assert!(nm.get("totalTokens").is_none());
        assert_eq!(nm["inputTokens"], 80);
        assert_eq!(nm["cacheReadTokens"], 20);
        assert_eq!(nm["outputTokens"], 30);
    }

    #[test]
    fn mixed_model_partial_pricing_and_all_five_cost_statuses_cover_every_agent() {
        use crate::history::{trash, Reference};

        let db = Database::memory().unwrap();
        let store = Store::default();
        {
            let conn = db.conn.lock().unwrap();
            conn.execute(
                "INSERT INTO model_pricing VALUES('fixture-catalog-priced','Fixture','1','2','0.5','1')",
                [],
            )
            .unwrap();
            conn.execute(
                "INSERT INTO model_pricing VALUES('fixture-free-model','Fixture Free','0','0','0','0')",
                [],
            )
            .unwrap();
        }

        let make_row = |agent: Agent, id: &str| Row {
            reference: Reference {
                agent,
                key: id.into(),
            },
            title: None,
            project: None,
            updated: 1,
            archived: false,
            trashable: false,
            cleanup_effect: trash::Effect::Unsupported,
            model: None,
            models: Vec::new(),
            provider: None,
            model_gateway: None,
            model_alias: None,
            response_id: None,
            cost_usd: None,
            cost_status: None,
            model_costs: Vec::new(),
            metrics: Default::default(),
            cost_credits: None,
            native_usage: Default::default(),
            native_total_tokens: None,
            native_usage_events: None,
            hermes_audit_scope: None,
            gateway_session_ids: Vec::new(),
            native_id: id.into(),
            match_key: None,
            extra_match_keys: Vec::new(),
        };

        for agent in Agent::ALL {
            let app = agent.gateway_id();
            let ledger_sid = |raw: &str| {
                if prefixed(agent) {
                    format!("{app}_{raw}")
                } else {
                    raw.to_owned()
                }
            };

            let sid_partial = format!("partial-{app}");
            let sid_complete = format!("complete-{app}");
            let sid_estimated_ledger = format!("est-ledger-{app}");
            let sid_estimated_native = format!("est-native-{app}");
            let sid_free = format!("free-{app}");
            let sid_unknown = format!("unknown-{app}");

            {
                let conn = db.conn.lock().unwrap();
                // 1) Partial: mixed-model conversation (priced gpt-6.2-sol + unpriced $0 deepseek-v4.1-flash).
                // session_sync stores raw session IDs; proxy stores prefixed IDs when `prefixed(agent)`.
                let p_sid = ledger_sid(&sid_partial);
                conn.execute(
                    "INSERT INTO proxy_request_logs(request_id,provider_id,app_type,model,input_tokens,output_tokens,cache_read_tokens,cache_creation_tokens,input_cost_usd,output_cost_usd,cache_creation_cost_usd,cache_read_cost_usd,total_cost_usd,cost_multiplier,latency_ms,status_code,created_at,session_id,data_source)
                     VALUES(?1,'fixture',?2,'gpt-6.2-sol',78694653,311953,0,0,'20','3.3654376','0','0','23.3654376','1',0,200,10,?3,'session_sync')",
                    params![format!("r-p1-{app}"), app, &sid_partial],
                )
                .unwrap();
                conn.execute(
                    "INSERT INTO proxy_request_logs(request_id,provider_id,app_type,model,input_tokens,output_tokens,cache_read_tokens,cache_creation_tokens,input_cost_usd,output_cost_usd,cache_creation_cost_usd,cache_read_cost_usd,total_cost_usd,cost_multiplier,latency_ms,status_code,created_at,session_id,data_source)
                     VALUES(?1,'fixture',?2,'gpt-6.2-sol',16116726,24708,0,0,'3','0.1985224','0','0','3.1985224','1',0,200,11,?3,'proxy')",
                    params![format!("r-p2-{app}"), app, p_sid],
                )
                .unwrap();
                conn.execute(
                    "INSERT INTO proxy_request_logs(request_id,provider_id,app_type,model,input_tokens,output_tokens,cache_read_tokens,cache_creation_tokens,input_cost_usd,output_cost_usd,cache_creation_cost_usd,cache_read_cost_usd,total_cost_usd,cost_multiplier,latency_ms,status_code,created_at,session_id,data_source)
                     VALUES(?1,'fixture',?2,'fixture-unpriced-flash',69738198,1068309,0,0,'0','0','0','0','0','1',0,200,12,?3,'session_sync')",
                    params![format!("r-p3-{app}"), app, &sid_partial],
                )
                .unwrap();

                // 2) Complete: all requests have recorded positive bills.
                let c_sid = ledger_sid(&sid_complete);
                conn.execute(
                    "INSERT INTO proxy_request_logs(request_id,provider_id,app_type,model,input_tokens,output_tokens,cache_read_tokens,cache_creation_tokens,input_cost_usd,output_cost_usd,cache_creation_cost_usd,cache_read_cost_usd,total_cost_usd,cost_multiplier,latency_ms,status_code,created_at,session_id,data_source)
                     VALUES(?1,'fixture',?2,'gpt-6.2-sol',1000,200,0,0,'0.1','0.05','0','0','0.15','1',0,200,10,?3,'proxy')",
                    params![format!("r-c1-{app}"), app, c_sid],
                )
                .unwrap();

                // 3) Estimated via ledger zero-cost fallback to model_pricing catalog.
                let el_sid = ledger_sid(&sid_estimated_ledger);
                conn.execute(
                    "INSERT INTO proxy_request_logs(request_id,provider_id,app_type,model,input_tokens,output_tokens,cache_read_tokens,cache_creation_tokens,input_cost_usd,output_cost_usd,cache_creation_cost_usd,cache_read_cost_usd,total_cost_usd,cost_multiplier,latency_ms,status_code,created_at,session_id,data_source)
                     VALUES(?1,'fixture',?2,'fixture-catalog-priced',1000000,500000,0,0,'0','0','0','0','0','1',0,200,10,?3,'proxy')",
                    params![format!("r-el1-{app}"), app, el_sid],
                )
                .unwrap();

                // 4) Confirmed Free: all requests priced at $0 in model_pricing.
                let f_sid = ledger_sid(&sid_free);
                conn.execute(
                    "INSERT INTO proxy_request_logs(request_id,provider_id,app_type,model,input_tokens,output_tokens,cache_read_tokens,cache_creation_tokens,input_cost_usd,output_cost_usd,cache_creation_cost_usd,cache_read_cost_usd,total_cost_usd,cost_multiplier,latency_ms,status_code,created_at,session_id,data_source)
                     VALUES(?1,'fixture',?2,'fixture-free-model',5000,1000,0,0,'0','0','0','0','0','1',0,200,10,?3,'proxy')",
                    params![format!("r-f1-{app}"), app, f_sid],
                )
                .unwrap();

                // 5) Unknown: all requests unpriced ($0 and absent from model_pricing).
                let u_sid = ledger_sid(&sid_unknown);
                conn.execute(
                    "INSERT INTO proxy_request_logs(request_id,provider_id,app_type,model,input_tokens,output_tokens,cache_read_tokens,cache_creation_tokens,input_cost_usd,output_cost_usd,cache_creation_cost_usd,cache_read_cost_usd,total_cost_usd,cost_multiplier,latency_ms,status_code,created_at,session_id,data_source)
                     VALUES(?1,'fixture',?2,'unpriced-mystery-model',5000,1000,0,0,'0','0','0','0','0','1',0,200,10,?3,'proxy')",
                    params![format!("r-u1-{app}"), app, u_sid],
                )
                .unwrap();
            }

            let mut native_est = make_row(agent, &sid_estimated_native);
            native_est.native_usage.insert(
                "fixture-catalog-priced".into(),
                varyai_backend::proxy::usage::TokenUsage {
                    input_tokens: 1_000_000,
                    output_tokens: 500_000,
                    ..Default::default()
                },
            );

            let mut rows = vec![
                make_row(agent, &sid_partial),
                make_row(agent, &sid_complete),
                make_row(agent, &sid_estimated_ledger),
                native_est,
                make_row(agent, &sid_free),
                make_row(agent, &sid_unknown),
            ];
            native(&db, &store, agent, &mut rows, None);

            // Partial (Problem 09 exact sum: 23.3654376 + 3.1985224 = 26.56396,
            // Problem 11 per-model cost attribution sorted by billed cost descending)
            assert_eq!(rows[0].cost_usd.as_deref(), Some("26.56396"), "{agent:?}");
            assert_eq!(rows[0].cost_status, Some(CostStatus::Partial), "{agent:?}");
            assert_eq!(
                rows[0].models,
                vec!["fixture-unpriced-flash", "gpt-6.2-sol"],
                "{agent:?}"
            );
            assert_eq!(
                rows[0].model_costs,
                vec![
                    ModelCost {
                        model: "gpt-6.2-sol".into(),
                        cost_usd: Some("26.56396".into()),
                        cost_status: Some(CostStatus::Complete),
                    },
                    ModelCost {
                        model: "fixture-unpriced-flash".into(),
                        cost_usd: None,
                        cost_status: None,
                    },
                ],
                "{agent:?}"
            );
            let partial_json = serde_json::to_value(&rows[0]).unwrap();
            assert_eq!(partial_json["costStatus"], "partial", "{agent:?}");
            assert_eq!(
                partial_json["modelCosts"],
                serde_json::json!([
                    {"model": "gpt-6.2-sol", "costUsd": "26.56396", "costStatus": "complete"},
                    {"model": "fixture-unpriced-flash"}
                ]),
                "{agent:?}"
            );

            // Complete
            assert_eq!(rows[1].cost_usd.as_deref(), Some("0.15"), "{agent:?}");
            assert_eq!(rows[1].cost_status, Some(CostStatus::Complete), "{agent:?}");
            assert_eq!(
                serde_json::to_value(&rows[1]).unwrap()["costStatus"],
                "complete",
                "{agent:?}"
            );

            // Estimated (ledger recovery: 1M*1 + 0.5M*2 = 2)
            assert_eq!(rows[2].cost_usd.as_deref(), Some("2"), "{agent:?}");
            assert_eq!(
                rows[2].cost_status,
                Some(CostStatus::Estimated),
                "{agent:?}"
            );

            // Estimated (native rollout catalog fallback)
            assert_eq!(rows[3].cost_usd.as_deref(), Some("2"), "{agent:?}");
            assert_eq!(
                rows[3].cost_status,
                Some(CostStatus::Estimated),
                "{agent:?}"
            );
            assert_eq!(
                rows[3].model_costs,
                vec![ModelCost {
                    model: "fixture-catalog-priced".into(),
                    cost_usd: Some("2".into()),
                    cost_status: Some(CostStatus::Estimated),
                }],
                "{agent:?}"
            );

            // Confirmed Free
            assert_eq!(rows[4].cost_usd.as_deref(), Some("0"), "{agent:?}");
            assert_eq!(rows[4].cost_status, Some(CostStatus::Free), "{agent:?}");
            assert_eq!(
                serde_json::to_value(&rows[4]).unwrap()["costStatus"],
                "free",
                "{agent:?}"
            );

            // Unknown
            assert_eq!(rows[5].cost_usd, None, "{agent:?}");
            assert_eq!(rows[5].cost_status, None, "{agent:?}");
            assert!(
                serde_json::to_value(&rows[5])
                    .unwrap()
                    .get("costStatus")
                    .is_none(),
                "{agent:?}"
            );

            // Verify gateway observation path also preserves CostStatus for every agent.
            let sid_gw_partial = format!("gw-partial-{app}");
            let gw_p_sid = ledger_sid(&sid_gw_partial);
            {
                let conn = db.conn.lock().unwrap();
                conn.execute(
                    "INSERT INTO proxy_request_logs(request_id,provider_id,app_type,model,input_tokens,output_tokens,cache_read_tokens,cache_creation_tokens,input_cost_usd,output_cost_usd,cache_creation_cost_usd,cache_read_cost_usd,total_cost_usd,cost_multiplier,latency_ms,status_code,created_at,session_id,data_source)
                     VALUES(?1,'fixture',?2,'gpt-6.2-sol',1000,100,0,0,'0.5','0.5','0','0','1','1',0,200,20,?3,'proxy')",
                    params![format!("r-gwp1-{app}"), app, gw_p_sid],
                )
                .unwrap();
                conn.execute(
                    "INSERT INTO proxy_request_logs(request_id,provider_id,app_type,model,input_tokens,output_tokens,cache_read_tokens,cache_creation_tokens,input_cost_usd,output_cost_usd,cache_creation_cost_usd,cache_read_cost_usd,total_cost_usd,cost_multiplier,latency_ms,status_code,created_at,session_id,data_source)
                     VALUES(?1,'fixture',?2,'unpriced-mystery-model',1000,100,0,0,'0','0','0','0','0','1',0,200,21,?3,'proxy')",
                    params![format!("r-gwp2-{app}"), app, gw_p_sid],
                )
                .unwrap();
            }
            let gw_store = Store::default();
            gw_store.observe_direct_history(
                app,
                &http::HeaderMap::new(),
                &serde_json::json!({ "session_id": sid_gw_partial }),
            );
            gw_store.observe_direct_history(
                app,
                &http::HeaderMap::new(),
                &serde_json::json!({ "session_id": sid_free }),
            );
            let mut obs = gw_store.history_observations().unwrap();
            gateway(&db, &gw_store, &mut obs, None);
            let partial_key = gw_store.history_match_key(app, &sid_gw_partial);
            let free_key = gw_store.history_match_key(app, &sid_free);
            let obs_partial = obs.iter().find(|o| o.key == partial_key).unwrap();
            let obs_free = obs.iter().find(|o| o.key == free_key).unwrap();
            assert_eq!(obs_partial.cost_usd.as_deref(), Some("1"), "{agent:?}");
            assert_eq!(
                obs_partial.cost_status,
                Some(CostStatus::Partial),
                "{agent:?}"
            );
            assert_eq!(
                obs_partial.models,
                vec!["gpt-6.2-sol", "unpriced-mystery-model"],
                "{agent:?}"
            );
            assert_eq!(
                obs_partial.model_costs,
                vec![
                    ModelCost {
                        model: "gpt-6.2-sol".into(),
                        cost_usd: Some("1".into()),
                        cost_status: Some(CostStatus::Complete),
                    },
                    ModelCost {
                        model: "unpriced-mystery-model".into(),
                        cost_usd: None,
                        cost_status: None,
                    },
                ],
                "{agent:?}"
            );
            assert_eq!(obs_free.cost_usd.as_deref(), Some("0"), "{agent:?}");
            assert_eq!(obs_free.cost_status, Some(CostStatus::Free), "{agent:?}");
        }
    }
}

#[cfg(test)]
#[path = "claude_accounting_tests.rs"]
mod claude_accounting_tests;

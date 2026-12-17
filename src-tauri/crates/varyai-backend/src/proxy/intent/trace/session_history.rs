//! Conversation History admits explicit client IDs independently of routing affinity and live title lookup.
use super::*;
use crate::session_manager::access::Agent;
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use http::HeaderMap;
use serde_json::Value;

#[derive(Clone, Serialize)]
pub struct HistoryObservation {
    pub key: String,
    pub agent: Agent,
    pub model: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub models: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub provider: Option<String>,
    #[serde(skip)]
    pub model_alias: Option<String>,
    #[serde(
        skip_serializing_if = "crate::session_manager::history::usage::HistoryMetrics::is_empty"
    )]
    pub metrics: crate::session_manager::history::usage::HistoryMetrics,
    #[serde(rename = "costUsd", skip_serializing_if = "Option::is_none")]
    pub cost_usd: Option<String>,
    #[serde(rename = "costStatus", skip_serializing_if = "Option::is_none")]
    pub cost_status: Option<crate::session_manager::history_shared::CostStatus>,
    #[serde(default, rename = "modelCosts", skip_serializing_if = "Vec::is_empty")]
    pub model_costs: Vec<crate::session_manager::history_shared::ModelCost>,
    #[serde(skip)]
    pub live: bool,
    pub(super) updated: i64,
}

pub fn checked_client_id<'a>(
    agent: &str,
    headers: &'a HeaderMap,
    body: &'a Value,
) -> Result<Option<&'a str>, ()> {
    if matches!(agent, "claude" | "claude-desktop")
        && headers.contains_key("x-claude-code-agent-id")
    {
        return Err(());
    }
    checked_accounting_id(agent, headers, body)
}

// Accounting uses explicit parent identity even for classified side requests.
// Chat admission and audit identity retain their independent stricter checks.
fn checked_accounting_id<'a>(
    agent: &str,
    headers: &'a HeaderMap,
    body: &'a Value,
) -> Result<Option<&'a str>, ()> {
    let specific: &[&str] = match agent {
        "claude" => &["x-claude-code-session-id", "claude-code-session-id"],
        "claude-desktop" => &["x-claude-code-session-id", "thread-id", "thread_id"],
        "codex" | "t3code" => &["thread-id"],
        // Grok's conversation ID survives individual CLI session changes.
        "grokbuild" if headers.contains_key("x-grok-conv-id") => &["x-grok-conv-id"],
        "grokbuild" => &["x-grok-session-id"],
        "opencode" => &["x-opencode-session-id", "x-opencode-session"],
        "hermes" => &["x-hermes-session-id", "x-vary-hermes-session-id"],
        "pi" => &["x-vary-pi-session-id"],
        "qoder" => &["x-qoder-session-id"],
        "deepseek-harness" => &["x-deepseek-harness-session-id"],
        _ => &[],
    };
    let edition = crate::services::trae_bridge::shared::Edition::parse(agent);
    let mut id = None;
    let mut accept = |raw: &'a str| {
        let value = raw.trim();
        if value.is_empty()
            || value.len() > 256
            || value
                .chars()
                .any(|ch| ch.is_whitespace() || ch.is_control())
            || id.is_some_and(|previous| {
                previous != value
                    && !edition.is_some_and(|e| {
                        e.session_id(previous)
                            .is_some_and(|id| e.session_id(value).as_ref() == Some(&id))
                    })
            })
        {
            return Err(());
        }
        id = Some(value);
        Ok(())
    };
    for header in specific.iter().copied().chain([
        "x-session-id",
        "session-id",
        "session_id",
        "x-conversation-id",
    ]) {
        let mut values = headers.get_all(header).iter();
        if let Some(value) = values.next() {
            if values.next().is_some() {
                return Err(());
            }
            accept(value.to_str().map_err(|_| ())?)?;
        }
    }
    // Kimi Code sends its native session ID here on OpenAI-compatible requests.
    if agent == "kimi" {
        if let Some(key) = body["prompt_cache_key"].as_str() {
            if key.strip_prefix("session_").is_some_and(|id| {
                uuid::Uuid::try_parse(id).is_ok_and(|uuid| uuid.hyphenated().to_string() == id)
            }) {
                accept(key)?;
            }
        }
    }
    for path in [
        "/session_id",
        "/metadata/session_id",
        "/conversation_id",
        "/metadata/conversation_id",
    ] {
        if let Some(value) = body.pointer(path) {
            accept(value.as_str().ok_or(())?)?;
        }
    }
    if agent == "gemini" {
        if let Some(value) = body.pointer("/request/session_id") {
            accept(value.as_str().ok_or(())?)?;
        }
    }
    if matches!(agent, "trae" | "trae-intl") {
        if let Some(value) = body.get("chat_session_id") {
            accept(value.as_str().ok_or(())?)?;
        }
    }
    if matches!(agent, "claude" | "claude-desktop") {
        if let Some((_, session)) = body
            .pointer("/metadata/user_id")
            .and_then(Value::as_str)
            .and_then(|s| s.split_once("_session_"))
        {
            accept(session)?;
        }
    }
    Ok(id)
}

fn client_id<'a>(agent: &str, headers: &'a HeaderMap, body: &'a Value) -> Option<&'a str> {
    checked_client_id(agent, headers, body).ok().flatten()
}

impl Request {
    pub fn observe_history(
        &self,
        agent: &str,
        headers: &HeaderMap,
        body: &Value,
    ) -> Option<String> {
        let id = client_id(agent, headers, body)?;
        let digest = self.store.history_digest(agent, id);
        let mut admitted = false;
        self.update(|row| {
            if row.kind.is_none() && row.agent == agent {
                row.history_session = Some(digest);
                admitted = true;
            }
        });
        admitted.then(|| format!("history v1:{}", URL_SAFE_NO_PAD.encode(digest)))
    }
}

impl Store {
    pub(in crate::proxy) fn accounting_history_id(
        &self,
        agent: &str,
        headers: &HeaderMap,
        body: &Value,
    ) -> Option<String> {
        let id = checked_accounting_id(agent, headers, body).ok().flatten()?;
        Some(format!("history v1:{}", self.history_match_key(agent, id)))
    }

    // Dedicated provider endpoints do not necessarily create a live routing trace.
    pub fn observe_direct_history(&self, name: &str, headers: &HeaderMap, body: &Value) {
        let Some(id) = client_id(name, headers, body) else {
            return;
        };
        let Some(agent) = Agent::ALL.into_iter().find(|a| a.gateway_id() == name) else {
            return;
        };
        if matches!(name, "codex" | "t3code" | "grokbuild")
            && request_kind(headers, false).is_some()
        {
            return;
        }
        let key = self.history_match_key(name, id);
        if let Ok(mut rows) = self.direct_history.try_write() {
            rows.retain(|r| r.key != key);
            rows.push_front(HistoryObservation {
                agent,
                key,
                updated: chrono::Utc::now().timestamp_millis(),
                model: String::new(),
                models: Vec::new(),
                provider: None,
                model_alias: None,
                live: true,
                cost_usd: None,
                cost_status: None,
                model_costs: Vec::new(),
                metrics: Default::default(),
            });
            rows.truncate(CAPACITY);
        }
    }

    pub fn deepseek_reply_supplier(&self, session: &str, response: &str) -> Option<String> {
        let rows = self.rows.try_read().ok()?;
        let mut matches = rows.iter().filter(|row| {
            row.agent == "deepseek-harness"
                && row.kind.is_none()
                && row.state == State::Completed
                && row.response_id.as_deref() == Some(response)
        });
        let row = matches.next()?;
        if matches.next().is_some()
            || row
                .history_session
                .is_some_and(|digest| digest != self.history_digest(&row.agent, session))
        {
            return None;
        }
        let connected = row.steps.iter().rev().find(|s| s.kind == Kind::Connected)?;
        crate::session_manager::history::usage::provider_name(
            &row.candidates.get(connected.candidate?)?.provider_name,
        )
    }

    pub fn history_request_ids(&self) -> BTreeMap<String, Vec<String>> {
        let mut sessions = BTreeMap::<_, Vec<_>>::new();
        if let Ok(rows) = self.rows.try_read() {
            for row in rows.iter().filter(|row| row.kind.is_none()) {
                if let Some(digest) = row.history_session {
                    sessions
                        .entry(URL_SAFE_NO_PAD.encode(digest))
                        .or_default()
                        .push(row.id.clone());
                }
            }
        }
        sessions
    }

    pub fn history_native_request_ids<'a>(
        &self,
        agent: Agent,
        ids: impl Iterator<Item = &'a str>,
    ) -> BTreeMap<String, Vec<String>> {
        let app = agent.gateway_id();
        let wanted: BTreeMap<_, _> = ids
            .map(|id| {
                (
                    self.native_session_digest(app, id),
                    self.history_match_key(app, id),
                )
            })
            .collect();
        if wanted.is_empty() {
            return BTreeMap::new();
        }
        let mut rows: Vec<_> = {
            let Ok(rows) = self.rows.try_read() else {
                return BTreeMap::new();
            };
            rows.iter()
                .filter(|row| {
                    row.agent == app && row.kind.is_none() && row.history_session.is_none()
                })
                .cloned()
                .collect()
        };
        match agent {
            Agent::Trae | Agent::TraeIntl => self.attach_trae_sessions(&mut rows),
            Agent::DeepseekHarness => self.attach_dsh_sessions(&mut rows),
            _ => {}
        }
        let mut requests: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for row in rows {
            if let Some(key) = row.native_session.and_then(|digest| wanted.get(&digest)) {
                requests.entry(key.clone()).or_default().push(row.id);
            }
        }
        requests
    }

    pub fn with_gateway_index(mut self, root: &std::path::Path) -> Self {
        self.gateway_index = gateway_trash::Index::open(root).ok();
        self
    }

    pub(super) fn history_digest(&self, agent: &str, id: &str) -> [u8; 32] {
        let salt = self
            .gateway_index
            .as_ref()
            .map_or(self.salt.as_str(), |idx| idx.salt.as_str());
        let mut hash = Sha256::new();
        for part in ["gateway-session-history-v1", salt, agent, id] {
            hash.update((part.len() as u64).to_le_bytes());
            hash.update(part.as_bytes());
        }
        hash.finalize().into()
    }

    fn index(&self) -> Result<&gateway_trash::Index, &'static str> {
        self.gateway_index
            .as_ref()
            .ok_or("sessionHistory.readFailed")
    }

    pub fn history_observations(&self) -> Result<Vec<HistoryObservation>, &'static str> {
        self.index()?.visible(self.recent_observations()?)
    }

    pub fn gateway_trash_list(&self) -> Result<GatewayBin, &'static str> {
        self.index()?.bin()
    }
    pub fn gateway_trash_move(&self, refs: &[GatewayRef]) -> Result<(), &'static str> {
        self.index()?.move_rows(
            refs,
            self.recent_observations()?,
            chrono::Utc::now().timestamp_millis(),
        )
    }
    pub fn gateway_trash_restore(&self, r: &GatewayRef) -> Result<(), &'static str> {
        self.index()?.restore(r)
    }
    pub fn gateway_trash_purge(&self, r: &GatewayRef) -> Result<(), &'static str> {
        self.index()?.purge(r)
    }

    pub(super) fn recent_observations(&self) -> Result<Vec<HistoryObservation>, &'static str> {
        let rows = self
            .rows
            .try_read()
            .map_err(|_| "sessionHistory.readFailed")?;
        let mut recent: Vec<_> = rows
            .iter()
            .filter_map(|row| {
                let digest = row.history_session?;
                let agent = Agent::ALL
                    .into_iter()
                    .find(|a| a.gateway_id() == row.agent)?;
                if row.kind.is_some() {
                    return None;
                }
                let connected = row
                    .steps
                    .iter()
                    .rev()
                    .find(|s| s.kind == Kind::Connected)
                    .and_then(|s| row.candidates.get(s.candidate?));
                let model = connected.map(|c| c.model.as_str()).unwrap_or_default();
                Some(HistoryObservation {
                    live: true,
                    cost_usd: None,
                    cost_status: None,
                    model_costs: Vec::new(),
                    metrics: Default::default(),
                    key: URL_SAFE_NO_PAD.encode(digest),
                    agent,
                    provider: connected.map(|c| c.provider_name.clone()),
                    model_alias: None,
                    models: Vec::new(),
                    model: if model.len() <= 4096 {
                        model.to_owned()
                    } else {
                        String::new()
                    },
                    updated: row.started_at,
                })
            })
            .collect();
        drop(rows);
        recent.extend(
            self.direct_history
                .try_read()
                .map_err(|_| "sessionHistory.readFailed")?
                .iter()
                .cloned(),
        );
        recent.sort_by_key(|r| std::cmp::Reverse(r.updated));
        let mut seen = BTreeSet::new();
        recent.retain(|r| seen.insert(r.key.clone()));
        recent.truncate(CAPACITY);
        let policy = crate::proxy::security::get_security_runtime();
        for row in &mut recent {
            row.provider = row
                .provider
                .as_deref()
                .and_then(crate::session_manager::history::usage::provider_name);
            if !row.model.is_empty() {
                row.model_alias = crate::services::usage_model_labels::history_alias(&row.model);
                row.model = public_model(&row.model, &policy);
            }
        }
        Ok(recent)
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn set_direct_history_model_for_test(&self, key: &str, model: &str) {
        if let Ok(mut direct) = self.direct_history.write() {
            if let Some(row) = direct.iter_mut().find(|row| row.key == key) {
                row.model = model.to_string();
            }
        }
    }
}

fn is_hidden_history_model(model: &str) -> bool {
    matches!(model, "carried" | "<synthetic>" | "[REDACTED]")
        || crate::services::usage_stats::is_placeholder_pricing_model(model)
        || crate::services::usage_model_labels::history_key(model).is_some()
        || uuid::Uuid::try_parse(model).is_ok()
        || (model.len() >= 32 && model.bytes().all(|b| b.is_ascii_hexdigit()))
        || ["vary-auto/", "vary-provider/", "auto/"]
            .iter()
            .any(|prefix| model.starts_with(prefix))
}

pub fn public_model(model: &str, policy: &crate::proxy::security::SecurityRuntimeConfig) -> String {
    if is_hidden_history_model(model.trim()) {
        return String::new();
    }
    safe_history_text(model, policy)
}

pub fn safe_history_text(
    model: &str,
    policy: &crate::proxy::security::SecurityRuntimeConfig,
) -> String {
    let trimmed = model.trim();
    if model.len() > 4096
        || model.chars().any(char::is_control)
        || trimmed.starts_with(['/', '~', '\\'])
        || trimmed.split('/').any(|part| matches!(part, "." | ".."))
        || model.contains("//")
        || model.contains(":/")
        || model.contains('\\')
        || (model.bytes().any(|b| b.is_ascii_graphic())
            && crate::proxy::request_diagnostics::sanitize_identifier(model).is_none())
    {
        return String::new();
    }
    if crate::services::tool_risk::sanitize::transcript::redact_transcript_text(model, policy)
        .is_some_and(|(_, count)| count == 0)
    {
        model.to_owned()
    } else {
        String::new()
    }
}

//! Unified per-request diagnostics, safe 4xx/5xx attribution, and in-flight stall detection.
//!
//! All emitted log lines use fixed stage/code/detail/hint labels and bounded sanitized
//! identifiers. Credentials, headers, query parameters, user prompts, and raw upstream
//! error messages are never logged.

use axum::{
    body::Body,
    extract::{Request, State},
    middleware::Next,
    response::Response,
};
use std::{
    collections::{HashMap, VecDeque},
    pin::Pin,
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc, Mutex, OnceLock, Weak,
    },
    task::{Context, Poll},
    time::{Duration, Instant},
};

use super::ProxyError;

const PRE_HEADER_STALL_THRESHOLDS_SECS: [u64; 3] = [10, 30, 90];
const STREAM_IDLE_STALL_THRESHOLDS_SECS: [u64; 3] = [30, 90, 240];
const ACTIVE_SNAPSHOT_MIN_AGE: Duration = Duration::from_secs(1);
const MAX_IDENTIFIER_LEN: usize = 160;
const MAX_HINTS: usize = 12;
const RECENT_AGENT_DIAG_CAP: usize = 200;

static RECENT_AGENT_DIAG: OnceLock<Mutex<VecDeque<String>>> = OnceLock::new();

#[cfg(test)]
static TEST_LOG_SINK: OnceLock<Mutex<Option<Vec<String>>>> = OnceLock::new();

#[cfg(test)]
pub struct TestLogCapture;

#[cfg(test)]
impl TestLogCapture {
    pub fn start() -> Self {
        let sink = TEST_LOG_SINK.get_or_init(|| Mutex::new(None));
        if let Ok(mut guard) = sink.lock() {
            *guard = Some(Vec::new());
        }
        Self
    }

    pub fn take(&self) -> Vec<String> {
        let Some(sink) = TEST_LOG_SINK.get() else {
            return Vec::new();
        };
        sink.lock()
            .ok()
            .and_then(|mut guard| guard.as_mut().map(std::mem::take))
            .unwrap_or_default()
    }
}

#[cfg(test)]
impl Drop for TestLogCapture {
    fn drop(&mut self) {
        if let Some(sink) = TEST_LOG_SINK.get() {
            if let Ok(mut guard) = sink.lock() {
                *guard = None;
            }
        }
    }
}

fn record_recent_agent_diag(line: &str) {
    if !line.starts_with("[AgentDiag] ") && !line.starts_with("[Intent] classification ") {
        return;
    }
    let timestamp = chrono::Local::now().format("%Y-%m-%d %H:%M:%S%.3f");
    let formatted = format!("[{timestamp}] {line}");
    let buffer = RECENT_AGENT_DIAG
        .get_or_init(|| Mutex::new(VecDeque::with_capacity(RECENT_AGENT_DIAG_CAP)));
    if let Ok(mut guard) = buffer.lock() {
        if guard.len() >= RECENT_AGENT_DIAG_CAP {
            guard.pop_front();
        }
        guard.push_back(formatted);
    }
}

pub fn snapshot_recent_agent_diagnostics() -> Vec<String> {
    let Some(buffer) = RECENT_AGENT_DIAG.get() else {
        return Vec::new();
    };
    buffer
        .lock()
        .map(|guard| guard.iter().cloned().collect())
        .unwrap_or_default()
}

pub(super) fn emit_log(level: log::Level, line: String) {
    record_recent_agent_diag(&line);
    #[cfg(test)]
    if let Some(sink) = TEST_LOG_SINK.get() {
        if let Ok(mut guard) = sink.lock() {
            if let Some(lines) = guard.as_mut() {
                lines.push(line.clone());
            }
        }
    }
    match level {
        log::Level::Error => log::error!("{line}"),
        log::Level::Warn => log::warn!("{line}"),
        log::Level::Info => log::info!("{line}"),
        log::Level::Debug => log::debug!("{line}"),
        log::Level::Trace => log::trace!("{line}"),
    }
}

static REGISTRIES: OnceLock<Mutex<Vec<Weak<RegistryInner>>>> = OnceLock::new();

fn registries() -> &'static Mutex<Vec<Weak<RegistryInner>>> {
    REGISTRIES.get_or_init(|| Mutex::new(Vec::new()))
}

struct RegistryInner {
    active: Mutex<HashMap<u64, Arc<Mutex<RequestDiagState>>>>,
    next_id: AtomicU64,
}

#[derive(Clone)]
pub struct RequestDiagnosticsRegistry {
    inner: Arc<RegistryInner>,
}

impl Default for RequestDiagnosticsRegistry {
    fn default() -> Self {
        Self::new()
    }
}

impl RequestDiagnosticsRegistry {
    #[cfg(test)]
    pub fn test_handle(&self, agent: &'static str) -> RequestDiagnosticHandle {
        let (_, state) = self.register(agent, "POST", "/test".to_string());
        RequestDiagnosticHandle { state }
    }

    pub fn new() -> Self {
        let inner = Arc::new(RegistryInner {
            active: Mutex::new(HashMap::new()),
            next_id: AtomicU64::new(1),
        });
        if let Ok(mut list) = registries().lock() {
            list.retain(|entry| entry.strong_count() > 0);
            list.push(Arc::downgrade(&inner));
        }
        Self { inner }
    }

    fn register(
        &self,
        agent: &'static str,
        method: &'static str,
        route: String,
    ) -> (u64, Arc<Mutex<RequestDiagState>>) {
        let id = self.inner.next_id.fetch_add(1, Ordering::Relaxed);
        let now = Instant::now();
        let state = Arc::new(Mutex::new(RequestDiagState {
            req_id: format!("req-{id:06x}"),
            route_trace_id: None,
            agent,
            method,
            route,
            started_at: now,
            stage: "ingress",
            stage_changed_at: now,
            last_chunk_at: None,
            streaming: false,
            chunks: 0,
            provider_id: None,
            model: None,
            protocol: None,
            attempts: 0,
            upstream_status: None,
            error_code: None,
            error_detail: None,
            upstream_hints: Vec::new(),
            stall_tier: 0,
            invitation_excluded: false,
            stream_failed: false,
        }));
        if let Ok(mut map) = self.inner.active.lock() {
            map.insert(id, state.clone());
        }
        (id, state)
    }

    fn remove(&self, id: u64) {
        if let Ok(mut map) = self.inner.active.lock() {
            map.remove(&id);
        }
    }

    pub fn scan_stalled_at(&self, now: Instant) -> Vec<StallEvent> {
        let entries: Vec<Arc<Mutex<RequestDiagState>>> = match self.inner.active.lock() {
            Ok(map) => map.values().cloned().collect(),
            Err(_) => return Vec::new(),
        };
        let mut events = Vec::new();
        for entry in entries {
            let Ok(mut state) = entry.lock() else {
                continue;
            };
            let elapsed_ms = now.saturating_duration_since(state.started_at).as_millis() as u64;
            let stage_elapsed_ms = now
                .saturating_duration_since(state.stage_changed_at)
                .as_millis() as u64;
            let (thresholds, idle_ms) = if state.streaming {
                let idle = state.last_chunk_at.map_or(stage_elapsed_ms, |at| {
                    now.saturating_duration_since(at).as_millis() as u64
                });
                (&STREAM_IDLE_STALL_THRESHOLDS_SECS, idle)
            } else {
                (&PRE_HEADER_STALL_THRESHOLDS_SECS, stage_elapsed_ms)
            };
            let target_tier = thresholds
                .iter()
                .enumerate()
                .filter(|(_, secs)| idle_ms >= secs.saturating_mul(1000))
                .map(|(idx, _)| (idx + 1) as u8)
                .max()
                .unwrap_or(0);
            if target_tier > state.stall_tier {
                state.stall_tier = target_tier;
                events.push(StallEvent {
                    req_id: state.req_id.clone(),
                    agent: state.agent,
                    route: state.route.clone(),
                    stage: state.stage,
                    streaming: state.streaming,
                    tier: target_tier,
                    provider_id: state.provider_id.clone(),
                    model: state.model.clone(),
                    protocol: state.protocol,
                    attempts: state.attempts,
                    chunks: state.chunks,
                    elapsed_ms,
                    idle_ms,
                });
            }
        }
        events
    }

    pub fn scan_stalled(&self, now: Instant) {
        for event in self.scan_stalled_at(now) {
            if event.streaming {
                emit_log(
                    log::Level::Warn,
                    format!(
                        "[AgentDiag] STREAM_STALLED req_id={} agent={} tier={} route={} provider={} model={} proto={} chunks={} elapsed_ms={} idle_ms={}",
                        event.req_id,
                        event.agent,
                        event.tier,
                        event.route,
                        event.provider_id.as_deref().unwrap_or("none"),
                        event.model.as_deref().unwrap_or("none"),
                        event.protocol.unwrap_or("unknown"),
                        event.chunks,
                        event.elapsed_ms,
                        event.idle_ms,
                    ),
                );
            } else {
                emit_log(
                    log::Level::Warn,
                    format!(
                        "[AgentDiag] STALLED req_id={} agent={} tier={} route={} stage={} provider={} model={} proto={} attempts={} elapsed_ms={} stage_elapsed_ms={}",
                        event.req_id,
                        event.agent,
                        event.tier,
                        event.route,
                        event.stage,
                        event.provider_id.as_deref().unwrap_or("none"),
                        event.model.as_deref().unwrap_or("none"),
                        event.protocol.unwrap_or("unknown"),
                        event.attempts,
                        event.elapsed_ms,
                        event.idle_ms,
                    ),
                );
            }
        }
    }

    pub fn snapshot_active_requests(
        &self,
        now: Instant,
        min_age: Duration,
    ) -> Vec<ActiveRequestSnapshot> {
        let entries: Vec<Arc<Mutex<RequestDiagState>>> = match self.inner.active.lock() {
            Ok(map) => map.values().cloned().collect(),
            Err(_) => return Vec::new(),
        };
        let mut snapshots = Vec::new();
        for entry in entries {
            let Ok(state) = entry.lock() else {
                continue;
            };
            let elapsed = now.saturating_duration_since(state.started_at);
            if elapsed < min_age {
                continue;
            }
            let stage_elapsed_ms = now
                .saturating_duration_since(state.stage_changed_at)
                .as_millis() as u64;
            snapshots.push(ActiveRequestSnapshot {
                req_id: state.req_id.clone(),
                agent: state.agent,
                route: state.route.clone(),
                stage: state.stage,
                streaming: state.streaming,
                provider_id: state.provider_id.clone(),
                model: state.model.clone(),
                protocol: state.protocol,
                attempts: state.attempts,
                chunks: state.chunks,
                elapsed_ms: elapsed.as_millis() as u64,
                stage_elapsed_ms,
            });
        }
        snapshots.sort_by_key(|snapshot| std::cmp::Reverse(snapshot.elapsed_ms));
        snapshots
    }
}

pub fn collect_active_requests_snapshot() -> Vec<ActiveRequestSnapshot> {
    let live_registries: Vec<RequestDiagnosticsRegistry> = {
        let Ok(mut list) = registries().lock() else {
            return Vec::new();
        };
        list.retain(|entry| entry.strong_count() > 0);
        list.iter()
            .filter_map(|entry| {
                entry
                    .upgrade()
                    .map(|inner| RequestDiagnosticsRegistry { inner })
            })
            .collect()
    };
    let now = Instant::now();
    let mut snapshots = Vec::new();
    for registry in live_registries {
        snapshots.extend(registry.snapshot_active_requests(now, Duration::ZERO));
    }
    snapshots.sort_by_key(|snapshot| std::cmp::Reverse(snapshot.elapsed_ms));
    snapshots
}

pub fn log_active_requests_snapshot() {
    let live_registries: Vec<RequestDiagnosticsRegistry> = {
        let Ok(mut list) = registries().lock() else {
            return;
        };
        list.retain(|entry| entry.strong_count() > 0);
        list.iter()
            .filter_map(|entry| {
                entry
                    .upgrade()
                    .map(|inner| RequestDiagnosticsRegistry { inner })
            })
            .collect()
    };
    let now = Instant::now();
    for registry in live_registries {
        for item in registry.snapshot_active_requests(now, ACTIVE_SNAPSHOT_MIN_AGE) {
            emit_log(
                log::Level::Warn,
                format!(
                    "[Diagnostics] ActiveRequest req_id={} agent={} route={} stage={} streaming={} provider={} model={} proto={} attempts={} chunks={} elapsed_ms={} stage_elapsed_ms={}",
                    item.req_id,
                    item.agent,
                    item.route,
                    item.stage,
                    item.streaming,
                    item.provider_id.as_deref().unwrap_or("none"),
                    item.model.as_deref().unwrap_or("none"),
                    item.protocol.unwrap_or("unknown"),
                    item.attempts,
                    item.chunks,
                    item.elapsed_ms,
                    item.stage_elapsed_ms,
                ),
            );
        }
    }
}

#[derive(Debug, Clone)]
pub struct StallEvent {
    pub req_id: String,
    pub agent: &'static str,
    pub route: String,
    pub stage: &'static str,
    pub streaming: bool,
    pub tier: u8,
    pub provider_id: Option<String>,
    pub model: Option<String>,
    pub protocol: Option<&'static str>,
    pub attempts: u32,
    pub chunks: u64,
    pub elapsed_ms: u64,
    pub idle_ms: u64,
}

#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ActiveRequestSnapshot {
    pub req_id: String,
    pub agent: &'static str,
    pub route: String,
    pub stage: &'static str,
    pub streaming: bool,
    pub provider_id: Option<String>,
    pub model: Option<String>,
    pub protocol: Option<&'static str>,
    pub attempts: u32,
    pub chunks: u64,
    pub elapsed_ms: u64,
    pub stage_elapsed_ms: u64,
}

struct RequestDiagState {
    req_id: String,
    route_trace_id: Option<uuid::Uuid>,
    agent: &'static str,
    method: &'static str,
    route: String,
    started_at: Instant,
    stage: &'static str,
    stage_changed_at: Instant,
    last_chunk_at: Option<Instant>,
    streaming: bool,
    chunks: u64,
    provider_id: Option<String>,
    model: Option<String>,
    protocol: Option<&'static str>,
    attempts: u32,
    upstream_status: Option<u16>,
    error_code: Option<&'static str>,
    error_detail: Option<&'static str>,
    upstream_hints: Vec<&'static str>,
    stall_tier: u8,
    invitation_excluded: bool,
    stream_failed: bool,
}

// Classify only stable protocol codes and observed upstream responses. HTTP
// status alone cannot tell a failed local admission from a provider refusal.
fn failure_origin(stage: &str, code: &str, upstream: Option<u16>) -> &'static str {
    if stage == "connection_auth"
        || matches!(
            code,
            "agent_connection_unavailable" | "routing_session_expired" | "invalid_gateway_key"
        )
    {
        "local_auth"
    } else if code.starts_with("routing_catalog_") || stage == "catalog_check" {
        "catalog"
    } else if code.starts_with("dlp_")
        || stage.starts_with("dlp_")
        || code == "routing_inspection_failed"
    {
        "security"
    } else if matches!(stage, "policy_auth" | "agent_policy" | "gateway_auth")
        || code.starts_with("gateway_")
    {
        "gateway_policy"
    } else if upstream.is_some()
        || stage.starts_with("upstream_")
        || code.starts_with("routing_upstream_")
        || matches!(code, "upstream_error" | "routing_candidates_unavailable")
    {
        "upstream"
    } else {
        "local"
    }
}

impl RequestDiagState {
    fn trace_suffix(&self) -> String {
        self.route_trace_id
            .map_or_else(String::new, |id| format!(" trace_id={id}"))
    }
}

#[derive(Clone)]
pub struct RequestDiagnosticHandle {
    state: Arc<Mutex<RequestDiagState>>,
}

impl RequestDiagnosticHandle {
    pub fn agent(&self) -> &'static str {
        self.state.lock().map(|s| s.agent).unwrap_or("unknown")
    }

    pub fn set_agent(&self, agent: &'static str) {
        if let Ok(mut s) = self.state.lock() {
            s.agent = agent;
        }
    }

    pub(super) fn exclude_from_star_invitation(&self) {
        if let Ok(mut state) = self.state.lock() {
            state.invitation_excluded = true;
        }
    }

    pub(super) fn mark_stream_failed(&self) {
        if let Ok(mut state) = self.state.lock() {
            state.stream_failed = true;
            state.invitation_excluded = true;
        }
    }

    pub(super) fn set_route_trace(&self, id: &str) {
        if let Ok(mut s) = self.state.lock() {
            s.route_trace_id = uuid::Uuid::parse_str(id).ok();
        }
    }

    pub(super) fn record_route_plan(
        &self,
        kind: Option<&str>,
        rule_id: Option<&str>,
        rule_target: Option<(&str, &str)>,
        first_target: Option<(&str, &str)>,
        candidate_count: usize,
        pinned: bool,
    ) {
        let Ok(s) = self.state.lock() else {
            return;
        };
        if s.route_trace_id.is_none() {
            return;
        }
        let (rule_provider, rule_model) = route_target_fields(rule_target);
        let (first_provider, first_model) = route_target_fields(first_target);
        emit_log(log::Level::Info, format!(
            "[AgentDiag] ROUTE_PLAN req_id={} agent={} kind={} rule={} rule_provider={rule_provider} rule_model={rule_model} first_provider={first_provider} first_model={first_model} candidates={candidate_count} pinned={pinned}{}",
            s.req_id, s.agent, kind.unwrap_or("chat"),
            rule_id.and_then(sanitize_identifier).as_deref().unwrap_or("none"),
            s.trace_suffix()
        ));
    }

    pub(super) fn record_route_candidate_skipped(
        &self,
        provider: &str,
        model: &str,
        reason: &'static str,
    ) {
        let Ok(s) = self.state.lock() else {
            return;
        };
        if s.route_trace_id.is_none() {
            return;
        }
        let (provider, model) = route_target_fields(Some((provider, model)));
        emit_log(log::Level::Info, format!(
            "[AgentDiag] ROUTE_SKIP req_id={} agent={} provider={provider} model={model} reason={reason}{}",
            s.req_id, s.agent, s.trace_suffix()
        ));
    }

    pub fn set_stage(&self, stage: &'static str) {
        if let Ok(mut s) = self.state.lock() {
            if s.stage != stage {
                s.stage = stage;
                s.stage_changed_at = Instant::now();
            }
        }
    }

    pub fn set_route_target(
        &self,
        provider_id: Option<&str>,
        model: Option<&str>,
        protocol: Option<&'static str>,
    ) {
        if let Ok(mut s) = self.state.lock() {
            if let Some(provider_id) = provider_id {
                s.provider_id = sanitize_identifier(provider_id);
            }
            if let Some(model) = model {
                s.model = sanitize_identifier(model);
            }
            if let Some(protocol) = protocol {
                s.protocol = Some(protocol);
            }
        }
    }

    pub fn record_attempt(&self) {
        if let Ok(mut s) = self.state.lock() {
            s.attempts = s.attempts.saturating_add(1);
            if s.route_trace_id.is_some() {
                emit_log(log::Level::Info, format!(
                    "[AgentDiag] ROUTE_ATTEMPT req_id={} agent={} attempt={} provider={} model={} proto={}{}",
                    s.req_id, s.agent, s.attempts,
                    s.provider_id.as_deref().unwrap_or("none"), s.model.as_deref().unwrap_or("none"),
                    s.protocol.unwrap_or("unknown"), s.trace_suffix()
                ));
            }
        }
    }

    pub fn record_error(
        &self,
        stage: &'static str,
        code: &'static str,
        detail: Option<&'static str>,
        upstream_status: Option<u16>,
        hints: Vec<&'static str>,
    ) {
        if let Ok(mut s) = self.state.lock() {
            if s.stage != stage {
                s.stage = stage;
                s.stage_changed_at = Instant::now();
            }
            s.error_code = Some(code);
            if let Some(detail) = detail {
                s.error_detail = Some(detail);
            }
            if let Some(upstream_status) = upstream_status {
                s.upstream_status = Some(upstream_status);
            }
            if !hints.is_empty() {
                for hint in hints {
                    if s.upstream_hints.len() >= MAX_HINTS {
                        break;
                    }
                    if !s.upstream_hints.contains(&hint) {
                        s.upstream_hints.push(hint);
                    }
                }
            }
        }
    }

    pub fn record_error_if_unset(&self, stage: &'static str, code: &'static str) {
        if let Ok(mut s) = self.state.lock() {
            if s.error_code.is_none() {
                if s.stage != stage {
                    s.stage = stage;
                    s.stage_changed_at = Instant::now();
                }
                s.error_code = Some(code);
            }
        }
    }

    pub fn record_proxy_error(&self, stage: &'static str, err: &ProxyError) {
        let (code, detail, upstream_status, hints) = match err {
            ProxyError::UpstreamError { status, body } => (
                "upstream_error",
                None,
                Some(*status),
                body.as_deref()
                    .map(|b| super::protocol_bridge::grok::rejection_hints(b.as_bytes()))
                    .unwrap_or_default(),
            ),
            ProxyError::SafeUpstream(safe) => (
                "upstream_error",
                Some(safe.reason()),
                Some(safe.status().as_u16()),
                safe.hints(),
            ),
            ProxyError::DlpForward(dlp) => {
                (dlp.code(), Some(dlp.failure_class()), None, Vec::new())
            }
            _ => {
                let (code, detail) = classify_proxy_error_detail(err);
                (code, Some(detail), None, Vec::new())
            }
        };
        self.record_error(stage, code, detail, upstream_status, hints);
    }

    pub fn record_retry(
        &self,
        reason: &'static str,
        upstream_status: Option<u16>,
        hints: &[&'static str],
    ) {
        let Ok(mut s) = self.state.lock() else {
            return;
        };
        if let Some(status) = upstream_status {
            s.upstream_status = Some(status);
        }
        for hint in hints {
            if s.upstream_hints.len() >= MAX_HINTS {
                break;
            }
            if !s.upstream_hints.contains(hint) {
                s.upstream_hints.push(hint);
            }
        }
        let elapsed_ms = s.started_at.elapsed().as_millis();
        let joined_hints = format_hints(hints);
        emit_log(
            log::Level::Warn,
            format!(
                "[AgentDiag] RETRY req_id={} agent={} attempt={} provider={} model={} proto={} reason={} upstream_status={} elapsed_ms={} hints=[{}]{}",
                s.req_id,
                s.agent,
                s.attempts,
                s.provider_id.as_deref().unwrap_or("none"),
                s.model.as_deref().unwrap_or("none"),
                s.protocol.unwrap_or("unknown"),
                reason,
                upstream_status.map_or_else(|| "none".to_string(), |v| v.to_string()),
                elapsed_ms,
                joined_hints,
                s.trace_suffix(),
            ),
        );
    }
}

pub fn from_extensions(extensions: &http::Extensions) -> Option<RequestDiagnosticHandle> {
    extensions.get::<RequestDiagnosticHandle>().cloned()
}

pub fn from_request(request: &Request) -> Option<RequestDiagnosticHandle> {
    from_extensions(request.extensions())
}

fn route_target_fields(target: Option<(&str, &str)>) -> (String, String) {
    let (provider, model) = target.unwrap_or(("none", "none"));
    (
        sanitize_identifier(provider).unwrap_or_else(|| "none".to_owned()),
        sanitize_identifier(model).unwrap_or_else(|| "none".to_owned()),
    )
}

pub fn sanitize_identifier(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    if trimmed.contains("sk-")
        || trimmed.contains("Bearer ")
        || trimmed.contains("AIza")
        || trimmed.contains("github_pat_")
        || trimmed.contains("eyJ")
    {
        return None;
    }
    let cleaned: String = trimmed
        .chars()
        .filter(|c| c.is_ascii_graphic())
        .take(MAX_IDENTIFIER_LEN)
        .collect();
    if cleaned.is_empty() {
        None
    } else {
        Some(cleaned)
    }
}

pub fn canonical_agent_id(raw: &str) -> Option<&'static str> {
    match raw {
        "claude" => Some("claude"),
        "claude-desktop" => Some("claude-desktop"),
        "codex" => Some("codex"),
        "gemini" => Some("gemini"),
        "grokbuild" => Some("grokbuild"),
        "opencode" => Some("opencode"),
        "openclaw" => Some("openclaw"),
        "hermes" => Some("hermes"),
        "pi" => Some("pi"),
        "workbuddy" => Some("workbuddy"),
        "workbuddy-ai" => Some("workbuddy-ai"),
        "qoder" => Some("qoder"),
        "doubaowork" => Some("doubaowork"),
        "trae" => Some("trae"),
        "trae-intl" => Some("trae-intl"),
        "kimi" => Some("kimi"),
        "qwen" => Some("qwen"),
        "zcode" => Some("zcode"),
        "deepseek-harness" => Some("deepseek-harness"),
        "glm" => Some("glm"),
        "t3code" => Some("t3code"),
        "bosagent" => Some("bosagent"),
        _ => None,
    }
}

pub fn infer_agent_from_path(path: &str) -> &'static str {
    let path = path.split('?').next().unwrap_or(path);
    if let Some(rest) = path.strip_prefix("/connections/") {
        if let Some(app) = rest.split('/').next() {
            return canonical_agent_id(app).unwrap_or("unknown");
        }
    }
    if let Some(rest) = path
        .strip_prefix("/agents/")
        .or_else(|| path.strip_prefix("/upstream/"))
    {
        if let Some(app) = rest.split('/').next() {
            return canonical_agent_id(app).unwrap_or("unknown");
        }
    }
    if let Some(app) = path.strip_prefix("/private/tool-risk/") {
        return canonical_agent_id(app).unwrap_or("unknown");
    }
    if path.starts_with("/private/trae/") {
        return "trae";
    }
    if path.starts_with("/intent/")
        || path.starts_with("/backend-api/codex/")
        || path.starts_with("/codex/")
        || matches!(
            path,
            "/responses"
                | "/v1/responses"
                | "/v1/v1/responses"
                | "/responses/compact"
                | "/v1/responses/compact"
                | "/v1/v1/responses/compact"
                | "/alpha/search"
                | "/v1/alpha/search"
                | "/v1/v1/alpha/search"
                | "/images/generations"
                | "/v1/images/generations"
                | "/v1/v1/images/generations"
                | "/images/edits"
                | "/v1/images/edits"
                | "/v1/v1/images/edits"
                | "/models"
                | "/v1/models"
                | "/chat/completions"
                | "/v1/chat/completions"
                | "/v1/v1/chat/completions"
        )
    {
        return "codex";
    }
    if path.starts_with("/claude-desktop/") {
        return "claude-desktop";
    }
    if path.starts_with("/claude/") || path == "/v1/messages" {
        return "claude";
    }
    if path.starts_with("/grokbuild/") {
        return "grokbuild";
    }
    if path.starts_with("/gemini/") || path.starts_with("/v1beta/") {
        return "gemini";
    }
    if path.starts_with("/pi/") {
        return "pi";
    }
    if path.starts_with("/workbuddy/") {
        return "workbuddy";
    }
    if path.starts_with("/qoder/") || path == QODER_OFFICIAL_MODEL_PATH {
        return "qoder";
    }
    if path.starts_with("/gateway/") {
        return "gateway";
    }
    if path == "/health" || path == "/status" {
        return "system";
    }
    "unknown"
}

pub fn sanitize_route_path(path: &str) -> String {
    let path = path.split('?').next().unwrap_or(path);
    if let Some(prefix) = ["/agents/", "/upstream/"]
        .into_iter()
        .find(|p| path.starts_with(p))
    {
        let rest = &path[prefix.len()..];
        let mut parts = rest.splitn(4, '/');
        if let (Some(app), Some("providers"), Some(_id), Some(tail)) =
            (parts.next(), parts.next(), parts.next(), parts.next())
        {
            let safe_app = canonical_agent_id(app).unwrap_or("unknown");
            return format!("{prefix}{safe_app}/providers/:id/{tail}");
        }
    }
    if let Some(rest) = path.strip_prefix("/qoder/providers/") {
        if let Some((_, tail)) = rest.split_once('/') {
            return format!("/qoder/providers/:id/{tail}");
        }
        return "/qoder/providers/:id".to_string();
    }
    if let Some(rest) = path.strip_prefix("/workbuddy/providers/") {
        if let Some((_, tail)) = rest.split_once('/') {
            return format!("/workbuddy/providers/:id/{tail}");
        }
        return "/workbuddy/providers/:id".to_string();
    }
    if let Some(rest) = path.strip_prefix("/pi/p/") {
        if let Some((_, tail)) = rest.split_once('/') {
            return format!("/pi/p/:scope/{}", sanitize_gemini_tail(tail));
        }
        return "/pi/p/:scope".to_string();
    }
    sanitize_gemini_tail(path)
}

fn sanitize_gemini_tail(path: &str) -> String {
    if let Some(pos) = path.find("/v1beta/models/") {
        let prefix = &path[..pos];
        let after = &path[pos + "/v1beta/models/".len()..];
        if let Some((_, op)) = after.rsplit_once(':') {
            let safe_op = match op {
                "generateContent" | "streamGenerateContent" | "countTokens" => op,
                _ => "other",
            };
            return format!("{prefix}/v1beta/models/:model:{safe_op}");
        }
        if !after.is_empty() {
            return format!("{prefix}/v1beta/models/:model");
        }
    }
    path.chars().take(160).collect()
}

pub fn classify_proxy_error_detail(err: &ProxyError) -> (&'static str, &'static str) {
    match err {
        ProxyError::ResponseBodyTooLarge(_) => {
            ("response_body_too_large", "response_body_too_large")
        }
        ProxyError::AlreadyRunning => ("already_running", "already_running"),
        ProxyError::NotRunning => ("not_running", "not_running"),
        ProxyError::BindFailed(_) => ("bind_failed", "bind_failed"),
        ProxyError::StopTimeout => ("stop_timeout", "stop_timeout"),
        ProxyError::StopFailed(_) => ("stop_failed", "stop_failed"),
        ProxyError::ForwardFailed(msg) => {
            let lower = msg.to_ascii_lowercase();
            let detail = if lower == "connect_failed" || lower.contains("connection failed") {
                "connect_failed"
            } else if lower.contains("tcp_refused") || lower.contains("connection refused") {
                "tcp_refused"
            } else if lower.contains("dns") {
                "dns"
            } else if lower.contains("tls") || lower.contains("ssl") || lower.contains("cert") {
                "tls"
            } else if lower.contains("reset") || lower.contains("broken pipe") {
                "reset"
            } else if lower.contains("redirect") {
                "unsafe_redirect"
            } else if lower.contains("timeout") {
                "upstream_timeout"
            } else {
                "forward_failed"
            };
            ("forward_failed", detail)
        }
        ProxyError::NoAvailableProvider => ("no_available_provider", "no_available_provider"),
        ProxyError::AllProvidersCircuitOpen => {
            ("all_providers_circuit_open", "all_providers_circuit_open")
        }
        ProxyError::NoProvidersConfigured => ("no_providers_configured", "no_providers_configured"),
        ProxyError::ProviderUnhealthy(_) => ("provider_unhealthy", "provider_unhealthy"),
        ProxyError::UpstreamError { .. } => ("upstream_error", "upstream_error"),
        ProxyError::SafeUpstream(safe) => ("upstream_error", safe.reason()),
        ProxyError::MaxRetriesExceeded => ("max_retries_exceeded", "max_retries_exceeded"),
        ProxyError::DatabaseError(_) => ("database_error", "database_error"),
        ProxyError::ConfigError(_) => ("config_error", "config_error"),
        ProxyError::TransformError(_) => ("transform_error", "transform_error"),
        ProxyError::InvalidRequest(_) => ("invalid_request", "invalid_request"),
        ProxyError::Timeout(_) => ("upstream_timeout", "header_timeout"),
        ProxyError::StreamIdleTimeout(_) => ("stream_idle_timeout", "stream_idle_timeout"),
        ProxyError::AuthError(_) => ("auth_error", "auth_error"),
        ProxyError::Internal(_) => ("internal_error", "internal_error"),
        ProxyError::DlpForward(dlp) => (dlp.code(), dlp.failure_class()),
    }
}

fn format_hints(hints: &[&'static str]) -> String {
    hints.join(",")
}

struct ActiveGuard {
    registry: RequestDiagnosticsRegistry,
    id: u64,
    state: Arc<Mutex<RequestDiagState>>,
    resolved: bool,
}

impl ActiveGuard {
    fn mark_resolved(&mut self) {
        self.resolved = true;
    }
}

impl Drop for ActiveGuard {
    fn drop(&mut self) {
        self.registry.remove(self.id);
        if !self.resolved {
            if let Ok(state) = self.state.lock() {
                if state.stall_tier > 0 {
                    let elapsed_ms = state.started_at.elapsed().as_millis();
                    emit_log(
                        log::Level::Warn,
                        format!(
                            "[AgentDiag] STALL_RESOLVED req_id={} agent={} route={} stage={} chunks={} elapsed_ms={} outcome=cancelled",
                            state.req_id,
                            state.agent,
                            state.route,
                            state.stage,
                            state.chunks,
                            elapsed_ms,
                        ),
                    );
                }
            }
        }
    }
}

const QODER_OFFICIAL_MODEL_PATH: &str = "/algo/api/v2/service/pro/sse/agent_chat_generation";

fn is_invitation_model_path(path: &str) -> bool {
    path.ends_with("/chat/completions")
        || path.ends_with("/responses")
        || path.ends_with("/messages")
        || path.ends_with(":generateContent")
        || path.ends_with(":streamGenerateContent")
        || path == QODER_OFFICIAL_MODEL_PATH
}

fn tracks_model_activity(method: &str, path: &str) -> bool {
    method == "POST"
        && !path.starts_with("/private/")
        && !matches!(
            infer_agent_from_path(path),
            "unknown" | "glm" | "doubaowork"
        )
        && (is_invitation_model_path(path)
            || path.ends_with("/responses/compact")
            || path.ends_with("/images/generations")
            || path.ends_with("/images/edits")
            || path.ends_with("/alpha/search"))
}

fn qualifies_for_invitation(state: &RequestDiagState, status: u16) -> bool {
    !state.invitation_excluded
        && (200..300).contains(&status)
        && state.attempts > 0
        && state.chunks > 0
        && state.error_code.is_none()
        && canonical_agent_id(state.agent).is_some_and(|id| id != "glm")
}

struct DiagBody {
    body: Body,
    activity: Option<crate::pixel_cat::Request>,
    state: Arc<Mutex<RequestDiagState>>,
    guard: Option<ActiveGuard>,
    status: u16,
    finished: bool,
    invitation_recorded: bool,
}

impl DiagBody {
    fn record_completion(&mut self) {
        if let Some(mut activity) = self.activity.take() {
            activity.success = (200..300).contains(&self.status)
                && self
                    .state
                    .try_lock()
                    .is_ok_and(|s| s.chunks > 0 && s.error_code.is_none() && !s.stream_failed);
        }
        if !self.invitation_recorded
            && self
                .state
                .try_lock()
                .is_ok_and(|state| qualifies_for_invitation(&state, self.status))
        {
            self.invitation_recorded = true;
            crate::star_invitation::record_completed_model_request();
        }
    }
}

impl http_body::Body for DiagBody {
    type Data = axum::body::Bytes;
    type Error = axum::Error;

    fn poll_frame(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
    ) -> Poll<Option<Result<http_body::Frame<Self::Data>, Self::Error>>> {
        let frame = Pin::new(&mut self.body).poll_frame(cx);
        match &frame {
            Poll::Ready(Some(Ok(_))) => {
                if let Ok(mut s) = self.state.lock() {
                    s.chunks = s.chunks.saturating_add(1);
                    s.last_chunk_at = Some(Instant::now());
                }
                if self.body.is_end_stream() {
                    self.record_completion();
                }
            }
            Poll::Ready(Some(Err(_))) => {
                self.finished = true;
                self.activity.take();
                if let Some(mut guard) = self.guard.take() {
                    guard.mark_resolved();
                }
                if let Ok(s) = self.state.lock() {
                    let elapsed_ms = s.started_at.elapsed().as_millis();
                    emit_log(
                        log::Level::Warn,
                        format!(
                            "[AgentDiag] STREAM_ERROR req_id={} agent={} route={} provider={} model={} status={} chunks={} elapsed_ms={}{}",
                            s.req_id,
                            s.agent,
                            s.route,
                            s.provider_id.as_deref().unwrap_or("none"),
                            s.model.as_deref().unwrap_or("none"),
                            self.status,
                            s.chunks,
                            elapsed_ms,
                            s.trace_suffix(),
                        ),
                    );
                }
            }
            Poll::Ready(None) => {
                self.finished = true;
                self.record_completion();
                if let Some(mut guard) = self.guard.take() {
                    guard.mark_resolved();
                }
                if let Ok(s) = self.state.lock() {
                    let elapsed_ms = s.started_at.elapsed().as_millis();
                    if s.stall_tier > 0 {
                        emit_log(
                            log::Level::Info,
                            format!(
                                "[AgentDiag] STALL_RESOLVED req_id={} agent={} route={} status={} chunks={} elapsed_ms={} outcome=completed",
                                s.req_id,
                                s.agent,
                                s.route,
                                self.status,
                                s.chunks,
                                elapsed_ms,
                            ),
                        );
                    }
                    if s.stall_tier == 0 || s.route_trace_id.is_some() {
                        emit_log(
                            if s.route_trace_id.is_some() { log::Level::Info } else { log::Level::Debug },
                            format!(
                                "[AgentDiag] HTTP_OK req_id={} agent={} route={} status={} provider={} model={} proto={} attempts={} chunks={} elapsed_ms={}{}",
                                s.req_id,
                                s.agent,
                                s.route,
                                self.status,
                                s.provider_id.as_deref().unwrap_or("none"),
                                s.model.as_deref().unwrap_or("none"),
                                s.protocol.unwrap_or("unknown"),
                                s.attempts,
                                s.chunks,
                                elapsed_ms,
                                s.trace_suffix(),
                            ),
                        );
                    }
                }
            }
            Poll::Pending => {}
        }
        frame
    }

    fn is_end_stream(&self) -> bool {
        self.body.is_end_stream()
    }

    fn size_hint(&self) -> http_body::SizeHint {
        self.body.size_hint()
    }
}

impl Drop for DiagBody {
    fn drop(&mut self) {
        if !self.finished {
            if let Some(mut guard) = self.guard.take() {
                guard.mark_resolved();
            }
            if let Ok(s) = self.state.lock() {
                let elapsed_ms = s.started_at.elapsed().as_millis();
                if s.stall_tier > 0 {
                    emit_log(
                        log::Level::Warn,
                        format!(
                            "[AgentDiag] STALL_RESOLVED req_id={} agent={} route={} status={} chunks={} elapsed_ms={} outcome=client_disconnected",
                            s.req_id,
                            s.agent,
                            s.route,
                            self.status,
                            s.chunks,
                            elapsed_ms,
                        ),
                    );
                }
                if s.stall_tier == 0 || s.route_trace_id.is_some() {
                    emit_log(
                        if s.route_trace_id.is_some() { log::Level::Info } else { log::Level::Debug },
                        format!(
                            "[AgentDiag] STREAM_DROPPED req_id={} agent={} route={} status={} chunks={} elapsed_ms={}{}",
                            s.req_id,
                            s.agent,
                            s.route,
                            self.status,
                            s.chunks,
                            elapsed_ms,
                            s.trace_suffix(),
                        ),
                    );
                }
            }
        }
    }
}

fn static_method(method: &http::Method) -> &'static str {
    match *method {
        http::Method::GET => "GET",
        http::Method::POST => "POST",
        http::Method::PUT => "PUT",
        http::Method::DELETE => "DELETE",
        http::Method::PATCH => "PATCH",
        http::Method::HEAD => "HEAD",
        http::Method::OPTIONS => "OPTIONS",
        _ => "OTHER",
    }
}

pub async fn observe(
    State(registry): State<RequestDiagnosticsRegistry>,
    mut request: Request,
    next: Next,
) -> Response {
    let raw_path = request.uri().path();
    if raw_path == "/health" || raw_path == "/status" {
        return next.run(request).await;
    }

    let agent = infer_agent_from_path(raw_path);
    let method = static_method(request.method());
    let activity = tracks_model_activity(method, raw_path).then(crate::pixel_cat::Request::begin);
    let invitation_excluded = method != "POST"
        || !is_invitation_model_path(raw_path)
        || super::intent::trace::request_kind(request.headers(), false).is_some();
    let route = sanitize_route_path(raw_path);
    let (id, state) = registry.register(agent, method, route);
    let mut guard = ActiveGuard {
        registry,
        id,
        state: state.clone(),
        resolved: false,
    };

    let handle = RequestDiagnosticHandle {
        state: state.clone(),
    };
    if invitation_excluded {
        handle.exclude_from_star_invitation();
    }
    request.extensions_mut().insert(handle);

    let response = next.run(request).await;
    let status = response.status().as_u16();
    if status >= 400 {
        guard.mark_resolved();
        if let Ok(s) = state.lock() {
            let now = Instant::now();
            let elapsed_ms = now.saturating_duration_since(s.started_at).as_millis();
            let stage_elapsed_ms = now
                .saturating_duration_since(s.stage_changed_at)
                .as_millis();
            let upstream_status = s
                .upstream_status
                .map_or_else(|| "none".to_string(), |v| v.to_string());
            let hints = format_hints(&s.upstream_hints);
            let line = format!(
                "[AgentDiag] HTTP_ERROR req_id={} agent={} method={} route={} status={} upstream_status={} stage={} code={} detail={} origin={} provider={} model={} proto={} attempts={} elapsed_ms={} stage_elapsed_ms={} hints=[{}]{}",
                s.req_id,
                s.agent,
                s.method,
                s.route,
                status,
                upstream_status,
                s.stage,
                s.error_code.unwrap_or("none"),
                s.error_detail.unwrap_or("none"),
                failure_origin(s.stage,s.error_code.unwrap_or(""),s.upstream_status),
                s.provider_id.as_deref().unwrap_or("none"),
                s.model.as_deref().unwrap_or("none"),
                s.protocol.unwrap_or("unknown"),
                s.attempts,
                elapsed_ms,
                stage_elapsed_ms,
                hints,
                s.trace_suffix(),
            );
            if status >= 500 {
                emit_log(log::Level::Error, line);
            } else {
                emit_log(log::Level::Warn, line);
            }
            if s.stall_tier > 0 {
                emit_log(
                    log::Level::Info,
                    format!(
                        "[AgentDiag] STALL_RESOLVED req_id={} agent={} route={} status={} chunks={} elapsed_ms={} outcome=error{}",
                        s.req_id,
                        s.agent,
                        s.route,
                        status,
                        s.chunks,
                        elapsed_ms,
                        s.trace_suffix(),
                    ),
                );
            }
        }
        return response;
    }

    if let Ok(mut s) = state.lock() {
        s.streaming = true;
        s.stage = "streaming";
        let now = Instant::now();
        s.stage_changed_at = now;
        s.last_chunk_at = Some(now);
    }
    let (parts, body) = response.into_parts();
    Response::from_parts(
        parts,
        Body::new(DiagBody {
            body,
            activity,
            state,
            guard: Some(guard),
            status,
            finished: false,
            invitation_recorded: false,
        }),
    )
}

#[cfg(test)]
#[path = "request_diagnostics_tests.rs"]
mod tests;

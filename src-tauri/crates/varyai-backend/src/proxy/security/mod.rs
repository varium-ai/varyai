//! Local security inspection and data-loss prevention.
//!
//! Inspect supported request text and tool arguments before forwarding.
//! Policy may audit, redact or block; this is not whole-application traffic coverage.

#![allow(dead_code)]

mod aggregation;
pub use varyai_dlp_core::atomic_update;
pub mod audit_logger;
pub use varyai_dlp_core::builtin_rules;
pub mod chat_enrichment;
pub use varyai_dlp_payload::completion_evidence;
pub use varyai_dlp_payload::completion_json;
#[cfg(all(test, not(feature = "slim-macos-pr-tests")))]
use varyai_dlp_payload::completion_tools;
pub(super) use varyai_dlp_restoration::completed_context;
pub mod doubao_restoration;
pub mod engine;
pub use varyai_dlp_core::extractor;
pub use varyai_dlp_restoration::history_provenance;
pub mod http_restoration;
pub use varyai_dlp_core::identity;
use varyai_dlp_payload::payload_budget;
use varyai_dlp_payload::payload_buffer;
use varyai_dlp_payload::payload_json;
pub(super) use varyai_dlp_restoration::output_text_matching;
#[cfg(all(test, not(feature = "slim-macos-pr-tests")))]
mod payload_json_integration_tests;
pub use varyai_dlp_core::pii;
use varyai_dlp_payload::payload_metadata;
use varyai_dlp_payload::payload_text;
mod protocol_adapters;
pub(super) use varyai_dlp_restoration::request_carriers;
mod request_detection;
pub(super) use varyai_dlp_restoration::request_plan;
mod request_preparation;
pub(super) use varyai_dlp_restoration::request_transaction;
pub mod response;
pub use varyai_dlp_restoration::response_restoration;
mod restoration_audit;
pub(super) use varyai_dlp_restoration::restoration_contract;
pub(super) use varyai_dlp_restoration::restoration_core;
mod restoration_policy;
pub use varyai_dlp_core::restore_diagnostics;
pub mod runtime;
pub use varyai_dlp_core::token_error;
pub use varyai_dlp_core::token_format;
pub use varyai_dlp_core::token_format_diagnostics;
use varyai_dlp_payload::token_store_owners;
pub(super) use varyai_dlp_restoration::tokenization;
pub mod upstream_error;
mod upstream_guard;
#[allow(unused_imports)]
pub use completed_context::ActualAttemptBinding;
#[cfg(test)]
pub use history_provenance::history_allocation_test_support;
#[allow(unused_imports)]
pub use tokenization::{DlpRequestLease, DlpTokenStore};
#[allow(unused_imports)]
pub use upstream_guard::UpstreamPayloadOwner;
pub use varyai_dlp_core::types;

#[allow(unused_imports)]
pub use runtime::{get_security_runtime, reload_security_runtime, SecurityRuntimeConfig};

#[allow(unused_imports)]
pub use audit_logger::{emit_audit_event, init_audit_logger};

#[allow(unused_imports)]
pub use response::build_blocked_response;

#[allow(unused_imports)]
pub use engine::SecurityAuditEngine;
#[allow(unused_imports)]
pub use types::*;
#[cfg(all(test, not(feature = "slim-macos-pr-tests")))]
#[path = "tests/atomic_compat_tests.rs"]
mod atomic_compat_tests;
#[cfg(all(test, not(feature = "slim-macos-pr-tests")))]
#[path = "tests/atomic_update_tests.rs"]
mod atomic_update_tests;
#[cfg(test)]
pub(super) use varyai_dlp_restoration::history_test_process;

#[cfg(all(test, not(feature = "slim-macos-pr-tests")))]
#[path = "tests/aggregation_tests.rs"]
mod aggregation_tests;
#[cfg(all(test, not(feature = "slim-macos-pr-tests")))]
#[path = "tests/c3_lifecycle_tests.rs"]
mod c3_lifecycle_tests;
#[cfg(all(test, not(feature = "slim-macos-pr-tests")))]
#[path = "tests/c3_responses_integration_tests.rs"]
mod c3_responses_integration_tests;
#[cfg(all(test, not(feature = "slim-macos-pr-tests")))]
#[path = "tests/c5_native_evidence_tests.rs"]
mod c5_native_evidence_tests;
#[cfg(test)]
#[path = "tests"]
mod finalization_tests {
    #[allow(unused_imports)]
    use super::{
        completed_context::ActualAttemptBinding,
        payload_budget::PayloadBudget,
        response_restoration::{finalization::*, RestoreError},
        restoration_contract::{Framing, Operation, ProtocolPair, UpstreamProtocol},
        restoration_core::{AttemptProvenance, ResponseLifecycle},
        tokenization::{DlpRequestLease, TokenError},
    };
    #[allow(unused_imports)]
    use bytes::Bytes;
    #[allow(unused_imports)]
    use serde_json::{json, Value};
    #[allow(unused_imports)]
    use std::sync::Arc;

    #[path = "c5_native_finalization_tests.rs"]
    mod c5_native_finalization_tests;

    #[path = "c5_native_sse_finalization_tests.rs"]
    mod c5_native_sse_finalization_tests;
}
#[cfg(all(test, not(feature = "slim-macos-pr-tests")))]
#[path = "tests"]
mod converted_sse_owner_external_tests {
    #[allow(unused_imports)]
    use super::{
        completed_context::ActualAttemptBinding,
        payload_budget::PayloadBudget,
        response_restoration::*,
        restoration_contract::{
            ClientProtocol, Framing, Operation, ProtocolPair, UpstreamProtocol,
        },
        restoration_core::{AttemptProvenance, ResponseLifecycle},
        tokenization::{DlpRequestLease, TokenError},
    };
    #[allow(unused_imports)]
    use bytes::Bytes;
    #[allow(unused_imports)]
    use serde_json::{json, Value};
    #[allow(unused_imports)]
    use std::sync::Arc;

    #[path = "c3_converted_sse_owner_tests.rs"]
    mod converted_sse_owner_tests;
}
#[cfg(all(test, not(feature = "slim-macos-pr-tests")))]
#[path = "tests/c5_native_import_tests.rs"]
mod c5_native_import_tests;
#[cfg(all(test, not(feature = "slim-macos-pr-tests")))]
#[path = "tests/c5_native_sse_tests.rs"]
mod c5_native_sse_tests;
#[cfg(all(test, not(feature = "slim-macos-pr-tests")))]
#[path = "tests/history_provenance_tests.rs"]
mod history_provenance_tests;
#[cfg(all(test, not(feature = "slim-macos-pr-tests")))]
#[path = "tests/native_anthropic_http_tests.rs"]
mod native_anthropic_http_tests;
#[cfg(all(test, not(feature = "slim-macos-pr-tests")))]
#[path = "tests/native_chat_http_tests.rs"]
mod native_chat_http_tests;
#[cfg(all(test, not(feature = "slim-macos-pr-tests")))]
#[path = "tests/native_gemini_http_tests.rs"]
mod native_gemini_http_tests;
#[cfg(all(test, not(feature = "slim-macos-pr-tests")))]
#[path = "tests/native_route_scope_tests.rs"]
mod native_route_scope_tests;
#[cfg(all(test, not(feature = "slim-macos-pr-tests")))]
#[path = "tests/request_literal_tests.rs"]
mod request_literal_tests;
#[cfg(all(test, not(feature = "slim-macos-pr-tests")))]
#[path = "tests/response_literal_tests.rs"]
mod response_literal_tests;
#[cfg(all(test, not(feature = "slim-macos-pr-tests")))]
#[path = "tests/restoration_audit_tests.rs"]
mod restoration_audit_tests;
#[cfg(all(test, not(feature = "slim-macos-pr-tests")))]
#[path = "tests/reversible_buffer_tests.rs"]
mod reversible_buffer_tests;
#[cfg(all(test, not(feature = "slim-macos-pr-tests")))]
#[path = "tests/reversible_carrier_tests.rs"]
mod reversible_carrier_tests;
#[cfg(all(test, not(feature = "slim-macos-pr-tests")))]
#[path = "tests/reversible_completion_tests.rs"]
mod reversible_completion_tests;
#[cfg(all(test, not(feature = "slim-macos-pr-tests")))]
#[path = "tests/reversible_context_tests.rs"]
mod reversible_context_tests;
#[cfg(all(test, not(feature = "slim-macos-pr-tests")))]
#[path = "tests/reversible_detection_tests.rs"]
mod reversible_detection_tests;
#[cfg(all(test, not(feature = "slim-macos-pr-tests")))]
#[path = "tests/reversible_json_tests.rs"]
mod reversible_json_tests;
#[cfg(all(test, not(feature = "slim-macos-pr-tests")))]
#[path = "tests/reversible_metadata_tests.rs"]
mod reversible_metadata_tests;
#[cfg(all(test, not(feature = "slim-macos-pr-tests")))]
#[path = "tests/reversible_payload_tests.rs"]
mod reversible_payload_tests;
#[cfg(all(test, not(feature = "slim-macos-pr-tests")))]
#[path = "tests/reversible_plan_tests.rs"]
mod reversible_plan_tests;
#[cfg(all(test, not(feature = "slim-macos-pr-tests")))]
#[path = "tests/reversible_policy_tests.rs"]
mod reversible_policy_tests;
#[cfg(all(test, not(feature = "slim-macos-pr-tests")))]
#[path = "tests/reversible_preparation_tests.rs"]
mod reversible_preparation_tests;
#[cfg(all(test, not(feature = "slim-macos-pr-tests")))]
#[path = "tests/reversible_response_tests.rs"]
mod reversible_response_tests;
#[cfg(all(test, not(feature = "slim-macos-pr-tests")))]
#[path = "tests/reversible_runtime_tests.rs"]
mod reversible_runtime_tests;
#[cfg(all(test, not(feature = "slim-macos-pr-tests")))]
#[path = "tests/reversible_store_owner_tests.rs"]
mod reversible_store_owner_tests;
#[cfg(all(test, not(feature = "slim-macos-pr-tests")))]
#[path = "tests/reversible_tests.rs"]
mod reversible_tests;
#[cfg(all(test, not(feature = "slim-macos-pr-tests")))]
#[path = "tests/reversible_text_tests.rs"]
mod reversible_text_tests;
#[cfg(all(test, not(feature = "slim-macos-pr-tests")))]
#[path = "tests/reversible_transaction_tests.rs"]
mod reversible_transaction_tests;
#[cfg(all(test, not(feature = "slim-macos-pr-tests")))]
mod tests;
#[cfg(all(test, not(feature = "slim-macos-pr-tests")))]
#[path = "tests/unified_core_tests.rs"]
mod unified_core_tests;
#[cfg(all(test, not(feature = "slim-macos-pr-tests")))]
#[path = "tests/unified_test_support.rs"]
mod unified_test_support;

use axum::{http::HeaderMap, response::Response};
use serde_json::Value;

use crate::app_config::AppType;
use crate::proxy::error::ProxyError;

/// Inspect and safely rewrite the body; block unsafe redaction without a partial commit.
pub fn inspect_and_intercept_mut(
    app_type: &AppType,
    body: &mut Value,
) -> Result<Option<Response>, ProxyError> {
    inspect_and_intercept_mut_with_headers(app_type, body, &HeaderMap::new())
}

/// HTTP entry point: capture client session metadata before redaction or blocking.
pub fn inspect_and_intercept_mut_with_headers(
    app_type: &AppType,
    body: &mut Value,
    headers: &HeaderMap,
) -> Result<Option<Response>, ProxyError> {
    inspect_with_context(app_type, app_type, "", None, body, headers)
}

/// Keep client attribution independent from the response wire protocol.
pub fn inspect_with_context(
    app_type: &AppType,
    wire: &AppType,
    provider_id: &str,
    request_id: Option<&str>,
    body: &mut Value,
    headers: &HeaderMap,
) -> Result<Option<Response>, ProxyError> {
    let session_id = history_audit_session(app_type, headers, body);
    inspect_as(
        app_type.as_str(),
        wire,
        provider_id,
        request_id,
        session_id,
        body,
    )
}

/// External credentials identify a consumer, not a particular agent application.
pub fn inspect_external(
    wire: &AppType,
    consumer: &str,
    body: &mut Value,
    headers: &HeaderMap,
) -> Result<Option<Response>, ProxyError> {
    let session = external_session_id(wire, consumer, headers, body);
    inspect_as("external", wire, "", None, Ok(session), body)
}

fn external_session_id(
    wire: &AppType,
    consumer: &str,
    headers: &HeaderMap,
    body: &Value,
) -> Option<String> {
    use sha2::{Digest, Sha256};
    let session = audit_session_id(wire, headers, body)?;
    let mut hash = Sha256::new();
    for value in [consumer, session.as_str()] {
        hash.update(value.len().to_be_bytes());
        hash.update(value.as_bytes());
    }
    Some(format!("external_{:x}", hash.finalize()))
}

fn inspect_as(
    actor: &str,
    wire: &AppType,
    provider_id: &str,
    request_id: Option<&str>,
    attribution: Result<Option<String>, ()>,
    body: &mut Value,
) -> Result<Option<Response>, ProxyError> {
    if body.is_null() || !body.is_object() {
        return Ok(None);
    }
    let admission = match runtime::admit_security_runtime() {
        Ok(admission) => admission,
        Err(_) => return response::build_unavailable_response(wire).map(Some),
    };
    let runtime = admission.runtime;
    let detected_at = std::time::Instant::now();
    let now = chrono::Utc::now().timestamp_millis();
    let current_turn = extractor::CurrentTurn::for_agent(body, actor);
    let history_turn = if runtime.enabled
        && actor != "external"
        && attribution.is_ok()
        && should_capture_history_turn(
            actor,
            attribution.as_ref().ok().and_then(|id| id.as_deref()),
        ) {
        crate::session_manager::history::redactions::request_turn_for_agent(
            body,
            &current_turn,
            actor,
        )
    } else {
        None
    };
    let session_id = attribution.ok().flatten();
    let inspection = SecurityAuditEngine::redact_for_turn(body, &runtime, &current_turn);
    for finding in &inspection.findings {
        if finding.action == AuditAction::Allow || current_turn.is_historical(&finding.location) {
            continue;
        }
        emit_audit_event(aggregation::PendingAuditEvent {
            history_turn,
            log: crate::database::AuditLogEvent {
                timestamp: now,
                request_id: request_id.map(str::to_owned),
                session_id: session_id.clone(),
                app_type: actor.to_string(),
                provider_id: provider_id.into(),
                rule_id: finding.rule_id.clone(),
                rule_name: finding.rule_name.clone(),
                rule_category: finding.category.as_str().to_string(),
                risk_level: finding.risk_level.as_str().to_string(),
                action_taken: if inspection.is_blocked() {
                    "block"
                } else {
                    finding.action.as_str()
                }
                .to_string(),
                matched_snippet_masked: finding.matched_snippet_masked.clone(),
                location: Some(finding.location.clone()),
            },
            identity: if runtime.aggregation_enabled {
                finding.identity
            } else {
                None
            },
            detected_at,
            risk_epoch: runtime.risk_epoch(&finding.rule_id),
            config_revision: runtime.config_revision,
        });
    }
    if inspection.is_blocked() {
        return build_blocked_response(
            wire,
            inspection
                .block_reason
                .as_deref()
                .unwrap_or("检测到敏感信息，无法安全隐藏"),
        )
        .map(Some);
    }
    Ok(None)
}

/// Read-only inspection returns a protocol-compatible 400 response when blocked.
pub fn inspect_and_intercept(
    app_type: &AppType,
    body: &Value,
) -> Result<Option<Response>, ProxyError> {
    if body.is_null() || !body.is_object() {
        return Ok(None);
    }

    // A read-only caller cannot redact: conservatively block content requiring redaction.
    let session_id = audit_session_id(app_type, &HeaderMap::new(), body);
    let runtime = get_security_runtime();
    let detected_at = std::time::Instant::now();
    let now = chrono::Utc::now().timestamp_millis();
    let inspection = SecurityAuditEngine::inspect_request_with_runtime(body, &runtime);
    if inspection.findings.is_empty() {
        return Ok(None);
    }

    // Allow-policy hits remain internal and produce no audit event or notification.
    if inspection
        .findings
        .iter()
        .all(|finding| finding.action == AuditAction::Allow)
    {
        return Ok(None);
    }

    let blocked = inspection.is_blocked()
        || inspection
            .findings
            .iter()
            .any(|f| matches!(f.action, AuditAction::Redact | AuditAction::RedactRestore));

    // Enqueue audit events asynchronously.
    let current_turn = extractor::CurrentTurn::new(body);
    for finding in &inspection.findings {
        if finding.action == AuditAction::Allow || current_turn.is_historical(&finding.location) {
            continue;
        }
        emit_audit_event(aggregation::PendingAuditEvent {
            history_turn: None,
            log: crate::database::AuditLogEvent {
                timestamp: now,
                request_id: None,
                session_id: session_id.clone(),
                app_type: app_type.as_str().to_string(),
                provider_id: String::new(),
                rule_id: finding.rule_id.clone(),
                rule_name: finding.rule_name.clone(),
                rule_category: finding.category.as_str().to_string(),
                risk_level: finding.risk_level.as_str().to_string(),
                action_taken: if blocked {
                    "block"
                } else {
                    finding.action.as_str()
                }
                .to_string(),
                matched_snippet_masked: finding.matched_snippet_masked.clone(),
                location: Some(finding.location.clone()),
            },
            identity: if runtime.aggregation_enabled {
                finding.identity
            } else {
                None
            },
            detected_at,
            risk_epoch: runtime.risk_epoch(&finding.rule_id),
            config_revision: runtime.config_revision,
        });
    }

    if blocked {
        let reason = inspection
            .block_reason
            .as_deref()
            .unwrap_or("检测到敏感信息；当前请求无法安全隐藏，已拦截");

        log::warn!(
            "[SecurityAudit] [{}] 请求已被安全审计拦截: {}",
            app_type.as_str(),
            reason
        );

        let resp = build_blocked_response(app_type, reason)?;
        return Ok(Some(resp));
    }

    log::info!(
        "[SecurityAudit] [{}] 已记录安全事件: 检测到 {} 项敏感信息（请求已继续发送）",
        app_type.as_str(),
        inspection.findings.len()
    );

    Ok(None)
}

pub(super) fn should_capture_history_turn(actor: &str, session_id: Option<&str>) -> bool {
    session_id.is_none()
        || actor == "pi"
        || (actor == "hermes" && session_id.is_some_and(|id| id.starts_with("hermes_gwk_")))
}

/// Audit attribution never grants a client routing or reversible-redaction authority.
pub(super) fn history_audit_session(
    app: &AppType,
    headers: &HeaderMap,
    body: &Value,
) -> Result<Option<String>, ()> {
    let actor = app.as_str();
    if let Some(id) = crate::proxy::intent::trace::history_client_id(actor, headers, body)? {
        if let Some(agent) = crate::session_manager::access::Agent::ALL
            .into_iter()
            .find(|a| a.gateway_id() == actor)
        {
            return crate::session_manager::history::redactions::session_id(agent, id)
                .map(Some)
                .ok_or(());
        }
    }
    Ok(audit_session_id(app, headers, body))
}

/// Only client-provided identities can correlate requests. Generated UUIDs are request-scoped.
pub fn audit_session_id(app_type: &AppType, headers: &HeaderMap, body: &Value) -> Option<String> {
    let format = if matches!(app_type, AppType::ClaudeDesktop) {
        "claude"
    } else {
        app_type.as_str()
    };
    let session = crate::proxy::session::extract_client_session_id(headers, body, format)?;
    let id = session.session_id.trim();
    // Reject invalid/oversized IDs instead of truncating and merging distinct sessions.
    if session.client_provided
        && !id.is_empty()
        && id.len() <= 256
        && !id.chars().any(char::is_whitespace)
        && !id.chars().any(char::is_control)
    {
        if let Some(edition) =
            crate::services::trae_bridge::shared::Edition::parse(app_type.as_str())
        {
            return edition.session_id(id);
        }
        let audit = crate::agent_plugin::security_audit_for(app_type.agent_id());
        let id = match audit.audit_session_prefix {
            Some(prefix) if !id.starts_with(prefix) => format!("{prefix}{id}"),
            _ => id.to_string(),
        };
        (id.len() <= 256).then_some(id)
    } else {
        None
    }
}

#[cfg(all(test, not(feature = "slim-macos-pr-tests")))]
#[path = "tests/reversible_integration_tests.rs"]
mod reversible_integration_tests;

#[cfg(all(test, not(feature = "slim-macos-pr-tests")))]
#[path = "tests/upstream_error_tests.rs"]
mod upstream_error_tests;

#[cfg(all(test, not(feature = "slim-macos-pr-tests")))]
#[path = "tests/c5_request_contract_tests.rs"]
mod c5_request_contract_tests;

#[cfg(all(test, not(feature = "slim-macos-pr-tests")))]
#[path = "tests/c5_native_response_tests.rs"]
mod c5_native_response_tests;

#[cfg(all(test, not(feature = "slim-macos-pr-tests")))]
#[path = "tests/native_execution_tests.rs"]
mod native_execution_tests;

#[cfg(all(test, not(feature = "slim-macos-pr-tests")))]
#[path = "tests/native_test_support.rs"]
mod native_test_support;

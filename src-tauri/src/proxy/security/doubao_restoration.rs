//! Request-local authority for official Doubao text. Never publishes protocol completion proof.
use serde_json::Value;

use super::{
    output_text_matching::restore_text,
    payload_budget::PayloadBudget,
    payload_metadata::PayloadVec,
    request_detection::detect_spans,
    request_plan::{PlanField, SpanMatch},
    request_transaction::prepare_fields_with_budget,
    restoration_audit::{PendingRequestAudit, RequestAuditState},
    runtime::{admit_security_runtime, SecurityRuntimeConfig},
    tokenization::{DlpRequestLease, DlpTokenStore},
};

pub(crate) struct DoubaoTurn {
    lease: DlpRequestLease,
    request_id: String,
    local_session: Option<String>,
    budget: PayloadBudget,
    pub(crate) reversible: bool,
    pub(crate) needs_session_bind: bool,
    bound: std::sync::atomic::AtomicBool,
}

impl DoubaoTurn {
    pub(crate) fn prepare(envelope: &mut Value) -> Result<Self, ()> {
        let admission = admit_security_runtime().map_err(|_| ())?;
        Self::prepare_with_policy(
            envelope,
            &admission.runtime,
            admission.restoration_policy_revision,
        )
    }

    fn prepare_with_policy(
        envelope: &mut Value,
        runtime: &SecurityRuntimeConfig,
        revision: u64,
    ) -> Result<Self, ()> {
        let request_id = format!("doubao-{}", uuid::Uuid::new_v4());
        let local_session = envelope
            .pointer("/metadata/session_id")
            .and_then(Value::as_str)
            .map(str::to_owned);
        let has_server_session = local_session
            .as_deref()
            .and_then(|s| s.strip_prefix("doubaowork_"))
            .is_some_and(|id| {
                !id.is_empty() && id.len() <= 128 && id.bytes().all(|b| b.is_ascii_digit())
            });
        let store = DlpTokenStore::new();
        // Anonymous admission gives every official request an independent namespace.
        let mut lease = store
            .admit_published_policy("doubaowork", None, revision)
            .map_err(|_| ())?;
        let budget = PayloadBudget::default();
        let audit = RequestAuditState::new(
            &crate::app_config::AppType::DoubaoWork,
            local_session.as_deref(),
            budget.clone(),
        )
        .ok()
        .map(|mut state| {
            if local_session.is_none() {
                state.history_turn =
                    crate::session_manager::history::redactions::request_turn_for_agent(
                        envelope,
                        &super::extractor::CurrentTurn::for_agent(envelope, "doubaowork"),
                        "doubaowork",
                    );
            }
            state
        });
        let pending = capture_audit(envelope, runtime, &lease, budget.clone()).ok();
        let result: Result<(bool, bool), ()> = (|| {
            let messages = envelope["messages"].as_array().ok_or(())?;
            let mut spans = Vec::new();
            for message in messages {
                let text = message["content"].as_str().ok_or(())?;
                let found = detect_spans(text, false, runtime).map_err(|_| ())?;
                spans.push(
                    found
                        .as_slice()
                        .iter()
                        .map(|span| SpanMatch {
                            range: span.range.clone(),
                            action: span.action,
                            category: span.category,
                        })
                        .collect::<Vec<_>>(),
                );
            }
            let fields = messages
                .iter()
                .zip(&spans)
                .map(|(message, spans)| PlanField {
                    text: message["content"].as_str().unwrap_or_default(),
                    writable: true,
                    matches: spans,
                })
                .collect::<Vec<_>>();
            let prepared = prepare_fields_with_budget(
                &mut lease,
                &fields,
                &[],
                budget.clone(),
                |texts, proof| {
                    let mut candidate = envelope.clone();
                    for (index, text) in texts.iter().enumerate() {
                        candidate["messages"][index]["content"] = text.as_str().into();
                    }
                    // Inspect only supported text and exclude exact transaction-authorized references.
                    for text in texts {
                        let found = detect_spans(text.as_str(), false, runtime)?;
                        for span in found.as_slice() {
                            if !matches!(
                                span.action,
                                super::request_plan::EffectiveAction::Redact
                                    | super::request_plan::EffectiveAction::Restore
                                    | super::request_plan::EffectiveAction::Block
                            ) {
                                continue;
                            }
                            let covered = proof.iter().any(|token| {
                                text.as_str().match_indices(token).any(|(offset, token)| {
                                    offset <= span.range.start
                                        && span.range.end <= offset + token.len()
                                })
                            });
                            if !covered {
                                return Err(super::tokenization::TokenError::RedactionFailed);
                            }
                        }
                    }
                    Ok(candidate)
                },
            )
            .map_err(|_| ())?;
            *envelope = prepared.validated;
            let reversible = prepared.reversible_occurrences > 0;
            let has_redaction = reversible || prepared.irreversible_occurrences > 0;
            Ok((reversible, has_redaction))
        })();
        if let (Some(audit), Some(pending)) = (audit, pending) {
            if result.is_ok() {
                audit.record_permitted_attempt(&pending, "doubao-official", Some(&request_id));
            } else {
                audit.record_refusal(&pending, "doubao-official", Some(&request_id));
            }
        }
        let (reversible, has_redaction) = result?;
        Ok(Self {
            request_id,
            local_session,
            lease,
            budget,
            reversible,
            needs_session_bind: has_redaction && !has_server_session,
            bound: std::sync::atomic::AtomicBool::new(false),
        })
    }

    #[cfg(test)]
    pub(crate) fn prepare_fixture(
        envelope: &mut Value,
        runtime: &SecurityRuntimeConfig,
    ) -> Result<Self, ()> {
        Self::prepare_with_policy(envelope, runtime, 1)
    }

    pub(crate) fn durable_mappings(&self) -> Result<Vec<(String, String)>, ()> {
        let mut mappings = Vec::new();
        self.lease
            .visit_authorized_tokens(|token| {
                mappings.push((token.to_owned(), self.lease.resolve(token)?.to_owned()));
                Ok(())
            })
            .map_err(|_| ())?;
        Ok(mappings)
    }

    pub(crate) fn matches_ack_local(&self, ack_local: Option<&str>) -> bool {
        let Some(local) = self.local_session.as_deref() else {
            return true;
        };
        let Some(raw) = local.strip_prefix("doubaowork_") else {
            return false;
        };
        if !raw.is_empty() && raw.len() <= 128 && raw.bytes().all(|b| b.is_ascii_digit()) {
            return true;
        }
        ack_local == Some(raw)
    }

    pub(crate) fn bind_session(&self, server: &str) {
        if self
            .local_session
            .as_deref()
            .and_then(|local| local.strip_prefix("doubaowork_"))
            .filter(|local| !local.is_empty() && local.bytes().all(|byte| byte.is_ascii_digit()))
            .is_some_and(|local| local != server)
        {
            return;
        }
        if server.len() <= 128
            && !server.is_empty()
            && server.bytes().all(|b| b.is_ascii_digit())
            && !self.bound.swap(true, std::sync::atomic::Ordering::AcqRel)
        {
            super::audit_logger::link_doubao_session(
                self.request_id.clone(),
                self.local_session.clone(),
                format!("doubaowork_{server}"),
            );
        }
    }

    pub(crate) fn restore(&self, text: &str) -> Result<String, ()> {
        let mut tokens = PayloadVec::new(self.budget.clone()).map_err(|_| ())?;
        let mut occurrences = 0;
        let restored = restore_text(
            text,
            &self.lease,
            &self.budget,
            &mut tokens,
            &mut occurrences,
        )
        .map_err(|_| ())?;
        log::debug!(
            "[DoubaoDlp] stage=text occurrences={occurrences} bytes={}",
            text.len()
        );
        Ok(restored.as_str().to_owned())
    }
}

fn capture_audit(
    envelope: &Value,
    runtime: &SecurityRuntimeConfig,
    lease: &DlpRequestLease,
    budget: PayloadBudget,
) -> Result<PendingRequestAudit, super::request_plan::PlanError> {
    // Audit carriers inspect input; this projection grants no protocol completion authority.
    let projection = serde_json::json!({"input": envelope["messages"]});
    PendingRequestAudit::capture_with_history(
        &projection,
        runtime,
        &[],
        lease,
        budget.clone(),
        None,
        "doubaowork",
    )
    .or_else(|_| {
        PendingRequestAudit::capture_refusal_with_history(
            &projection,
            runtime,
            budget,
            None,
            "doubaowork",
        )
        .map_err(super::request_plan::PlanError::from)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::proxy::security::types::AuditAction;
    use serde_json::json;

    #[test]
    fn known_server_session_rejects_foreign_ack_without_consuming_binding() {
        let runtime = SecurityRuntimeConfig::default();
        let mut body = serde_json::json!({
            "messages": [{"role": "user", "content": "Synthetic ordinary fixture"}],
            "metadata": {"session_id": "doubaowork_123456"}
        });
        let turn = DoubaoTurn::prepare_with_policy(&mut body, &runtime, 1).unwrap();
        turn.bind_session("not-a-server-id");
        turn.bind_session("654321");
        assert!(!turn.bound.load(std::sync::atomic::Ordering::Acquire));
        turn.bind_session("123456");
        assert!(turn.bound.load(std::sync::atomic::Ordering::Acquire));
    }

    #[test]
    fn temporary_session_ack_requires_matching_local_identity() {
        let runtime = SecurityRuntimeConfig::default();
        let mut body = serde_json::json!({
            "messages": [{"role": "user", "content": "Synthetic ordinary fixture"}],
            "metadata": {"session_id": "doubaowork_local-fixture"}
        });
        let turn = DoubaoTurn::prepare_with_policy(&mut body, &runtime, 1).unwrap();
        assert!(!turn.matches_ack_local(None));
        assert!(!turn.matches_ack_local(Some("foreign-fixture")));
        assert!(turn.matches_ack_local(Some("local-fixture")));
    }

    #[test]
    fn official_chat_projection_produces_a_restoration_audit_summary() {
        let mut runtime = SecurityRuntimeConfig::default();
        runtime
            .builtin_action_overrides
            .insert("chinese_phone_number".into(), AuditAction::RedactRestore);
        let envelope = json!({"messages":[{"role":"user","content":"13800138000"}]});
        let request_id = format!("doubao-{}", uuid::Uuid::new_v4());
        let store = DlpTokenStore::new();
        let lease = store.admit_published_policy("doubaowork", None, 1).unwrap();
        let pending = capture_audit(&envelope, &runtime, &lease, PayloadBudget::default()).unwrap();
        let audit = RequestAuditState::new(
            &crate::app_config::AppType::DoubaoWork,
            Some("doubaowork_synthetic"),
            PayloadBudget::default(),
        )
        .unwrap();
        audit.record_permitted_attempt(&pending, "doubao-official", Some(&request_id));
        let events = audit.recorded_for_test();
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].log.action_taken, "redact_restore");
    }

    #[test]
    fn official_request_is_reversible_only_under_its_own_authority() {
        let mut runtime = SecurityRuntimeConfig::default();
        runtime
            .builtin_action_overrides
            .insert("chinese_phone_number".into(), AuditAction::RedactRestore);
        let mut body = json!({"messages":[{"role":"user","content":"phone 13800138000"}],"metadata":{"session_id":"doubaowork_synthetic"}});
        let original = body.clone();
        let turn = DoubaoTurn::prepare_with_policy(&mut body, &runtime, 1).unwrap();
        let masked = body["messages"][0]["content"].as_str().unwrap();
        assert!(!masked.contains("13800138000"));
        assert_eq!(
            turn.restore(masked).unwrap(),
            original["messages"][0]["content"]
        );
        let mut foreign_body = original.clone();
        let foreign = DoubaoTurn::prepare_with_policy(&mut foreign_body, &runtime, 1).unwrap();
        assert_eq!(foreign.restore(masked).unwrap(), masked);
        assert_eq!(body["metadata"], original["metadata"]);
    }

    #[test]
    fn official_request_preserves_disabled_audit_allow_and_block_policies() {
        for action in [
            AuditAction::Audit,
            AuditAction::Allow,
            AuditAction::Block,
            AuditAction::Redact,
            AuditAction::RedactRestore,
        ] {
            for enabled in [false, true] {
                let mut runtime = SecurityRuntimeConfig {
                    enabled,
                    ..Default::default()
                };
                runtime
                    .builtin_action_overrides
                    .insert("chinese_phone_number".into(), action);
                let mut body = json!({"messages":[{"content":"13800138000"}]});
                let before = body.clone();
                let result = DoubaoTurn::prepare_with_policy(&mut body, &runtime, 1);
                if enabled && action == AuditAction::Block {
                    assert!(result.is_err());
                    assert_eq!(body, before);
                    continue;
                }
                let turn = result.unwrap();
                if !enabled || matches!(action, AuditAction::Audit | AuditAction::Allow) {
                    assert_eq!(body, before);
                } else {
                    assert!(!body.to_string().contains("13800138000"));
                }
                if action == AuditAction::RedactRestore && enabled {
                    assert_eq!(
                        turn.restore(body["messages"][0]["content"].as_str().unwrap())
                            .unwrap(),
                        "13800138000"
                    );
                }
            }
        }
    }
}

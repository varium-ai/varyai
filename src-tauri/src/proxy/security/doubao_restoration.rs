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
    budget: PayloadBudget,
    pub(crate) reversible: bool,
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
        let store = DlpTokenStore::new();
        // Anonymous admission gives every official request an independent namespace.
        let mut lease = store
            .admit_published_policy("doubaowork", None, revision)
            .map_err(|_| ())?;
        let budget = PayloadBudget::default();
        let audit = RequestAuditState::new(
            &crate::app_config::AppType::DoubaoWork,
            envelope
                .pointer("/metadata/session_id")
                .and_then(Value::as_str),
            budget.clone(),
        )
        .ok();
        let pending = PendingRequestAudit::capture_with_history(
            envelope,
            runtime,
            &[],
            &lease,
            budget.clone(),
            None,
            "doubaowork",
        )
        .or_else(|_| {
            PendingRequestAudit::capture_refusal_with_history(
                envelope,
                runtime,
                budget.clone(),
                None,
                "doubaowork",
            )
            .map_err(super::request_plan::PlanError::from)
        })
        .ok();
        let result: Result<bool, ()> = (|| {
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
            Ok(prepared.reversible_occurrences > 0)
        })();
        if let (Some(audit), Some(pending)) = (audit, pending) {
            if result.is_ok() {
                audit.record_permitted_attempt(&pending, "doubao-official", None);
            } else {
                audit.record_refusal(&pending, "doubao-official", None);
            }
        }
        let reversible = result?;
        Ok(Self {
            lease,
            budget,
            reversible,
        })
    }

    #[cfg(test)]
    pub(crate) fn prepare_fixture(
        envelope: &mut Value,
        runtime: &SecurityRuntimeConfig,
    ) -> Result<Self, ()> {
        Self::prepare_with_policy(envelope, runtime, 1)
    }

    pub(crate) fn restore(&self, text: &str) -> Result<String, ()> {
        let mut tokens = PayloadVec::new(self.budget.clone()).map_err(|_| ())?;
        let restored =
            restore_text(text, &self.lease, &self.budget, &mut tokens, &mut 0).map_err(|_| ())?;
        Ok(restored.as_str().to_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::proxy::security::types::AuditAction;
    use serde_json::json;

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

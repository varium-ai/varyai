//! Irreversible projection on the exact request protocol, without granting token authority.
use super::*;
use crate::proxy::protocol_bridge::Protocol;
use crate::proxy::security::{
    protocol_adapters::{anthropic, chat, gemini},
    request_plan::{plan_request_with_budget, PlanField, SpanMatch},
    restoration_contract::{EditConstraint, RequestObservation},
};

enum Sites<'a> {
    Responses(CodexRequestCarriers),
    Native(RequestObservation<'a>),
}

impl<'a> Sites<'a> {
    fn observe(
        protocol: Protocol,
        body: &'a Value,
        budget: PayloadBudget,
    ) -> Result<Self, DlpForwardError> {
        let observation = match protocol {
            Protocol::Responses => {
                return CodexRequestCarriers::from_body_with_budget(body, budget)
                    .map(Self::Responses)
                    .map_err(DlpForwardError::from_token_error)
            }
            Protocol::Chat => {
                chat::history::observe_request(body, budget).map_err(native_chat::contract_error)?
            }
            Protocol::Anthropic => anthropic::history::observe_request(body, budget)
                .map_err(native_chat::contract_error)?,
            Protocol::Gemini => gemini::history::observe_admitted_request(body, budget)
                .map_err(DlpForwardError::from_plan_error_native)?,
        };
        Ok(Self::Native(observation))
    }

    fn visit<'s>(
        &'s self,
        mut callback: impl FnMut(&'s str, bool, bool) -> Result<(), TokenError>,
    ) -> Result<(), TokenError> {
        match self {
            Self::Responses(carriers) => {
                carriers.visit(|leaf| callback(leaf.text, leaf.is_password_field, leaf.writable))
            }
            Self::Native(observation) => {
                let sites = observation.sites();
                for index in 0..sites.len() {
                    let site = sites.site(index).ok_or(TokenError::RedactionFailed)?;
                    callback(
                        site.text(),
                        false,
                        site.constraint() == EditConstraint::Editable,
                    )?;
                }
                Ok(())
            }
        }
    }

    fn rewrite(&self, body: &Value, texts: &[PayloadText]) -> Result<PayloadJson, TokenError> {
        let replacement = |index: usize, old: &str| {
            let text = texts
                .get(index)
                .ok_or(TokenError::RedactionFailed)?
                .as_str();
            Ok((text != old).then_some(text))
        };
        match self {
            Self::Responses(carriers) => {
                carriers.rewrite_candidate(body, |leaf| replacement(leaf.id, leaf.text))
            }
            Self::Native(observation) => {
                let sites = observation.sites();
                let budget = observation.budget();
                let mut edits = PayloadVec::new(budget.clone())?;
                for index in 0..sites.len() {
                    let site = sites.site(index).ok_or(TokenError::RedactionFailed)?;
                    if let Some(text) = replacement(index, site.text())? {
                        if site.constraint() != EditConstraint::Editable {
                            return Err(TokenError::RedactionFailed);
                        }
                        edits.push(JsonStringReplacement {
                            target: site.native(),
                            text,
                        })?;
                    }
                }
                PayloadJson::try_with_replacements(
                    body,
                    edits.as_slice(),
                    budget.clone(),
                    budget.limit(),
                )
            }
        }
    }
}

impl DlpHttpRequest {
    pub(super) fn one_way_projection(
        &self,
        protocol: Protocol,
        body: &Value,
    ) -> Result<(Value, DlpSourceBodyOwner), DlpForwardError> {
        let result = (|| -> Result<(Value, DlpSourceBodyOwner), DlpForwardError> {
            let budget = self.authority.budget();
            let carriers = Sites::observe(protocol, body, budget.clone())?;
            let mut logical = PayloadVec::new(budget.clone())?;
            let mut protective_block = false;
            carriers.visit(|text, password, writable| {
                let mut matches = PayloadVec::new(budget.clone())?;
                for found in
                    detect_spans_with_budget(text, password, &self.runtime, budget.clone())?
                        .as_slice()
                {
                    if found.range.is_empty() {
                        protective_block |= found.action == EffectiveAction::Block;
                        continue;
                    }
                    matches.push(SpanMatch {
                        range: found.range.clone(),
                        category: found.category,
                        action: if found.action == EffectiveAction::Restore {
                            EffectiveAction::Redact
                        } else {
                            found.action
                        },
                    })?;
                }
                logical.push((text, writable, matches))
            })?;
            if protective_block {
                return Err(DlpForwardError::Blocked);
            }
            let mut fields = PayloadVec::new(budget.clone())?;
            for &(text, writable, ref matches) in logical.as_slice() {
                fields.push(PlanField {
                    text,
                    writable,
                    matches: matches.as_slice(),
                })?;
            }
            let plan = plan_request_with_budget(fields.as_slice(), &[], budget.clone()).map_err(
                |error| {
                    if protocol == Protocol::Responses {
                        DlpForwardError::from_plan_error(error)
                    } else {
                        DlpForwardError::from_plan_error_native(error)
                    }
                },
            )?;
            let texts = crate::proxy::security::request_transaction::build_candidate(
                fields.as_slice(),
                plan.as_slice(),
                &[],
                &budget,
            )?;
            let candidate = carriers.rewrite(body, texts.as_slice())?;
            let remaining = Sites::observe(protocol, candidate.as_value(), budget.clone())?;
            remaining.visit(|text, password, _| {
                if detect_spans_with_budget(text, password, &self.runtime, budget.clone())?
                    .as_slice()
                    .iter()
                    .any(|found| {
                        matches!(
                            found.action,
                            EffectiveAction::Redact
                                | EffectiveAction::Restore
                                | EffectiveAction::Block
                        )
                    })
                {
                    return Err(TokenError::RedactionFailed);
                }
                Ok(())
            })?;
            let (value, reservation) = candidate.into_parts();
            Ok((
                value,
                DlpSourceBodyOwner {
                    #[cfg(test)]
                    _probe: source_copy_test_support::OwnerProbe::new(reservation.bytes()),
                    _reservation: reservation,
                },
            ))
        })();
        if result.is_err() {
            self.audit_state
                .record_refusal(&self.initial_audit, "", None);
        }
        result
    }

    fn transport_projection(
        &self,
        protocol: Protocol,
        body: &Value,
    ) -> Result<(Value, DlpSourceBodyOwner), DlpForwardError> {
        if body_contains_any_token_reference(body, &self.authority.budget())
            .map_err(DlpForwardError::from_token_error)?
        {
            self.audit_state
                .record_refusal(&self.initial_audit, "", None);
            return Err(DlpForwardError::ContextUnavailable);
        }
        self.one_way_projection(protocol, body)
    }
}

/// A target-local policy snapshot. It grants no response or history authority.
#[derive(Clone, Copy)]
pub(crate) struct TransportMask<'a> {
    pub(crate) request: &'a DlpHttpRequest,
    pub(crate) provider: &'a str,
}

impl TransportMask<'_> {
    pub(crate) fn project(
        self,
        protocol: Protocol,
        body: &Value,
    ) -> Result<(Value, DlpSourceBodyOwner), DlpForwardError> {
        self.request.transport_projection(protocol, body)
    }

    pub(crate) fn prepare_send(
        self,
        protocol: Protocol,
        body: &mut Value,
    ) -> Result<DlpSourceBodyOwner, DlpForwardError> {
        let (masked, owner) = self.project(protocol, body)?;
        *body = masked;
        self.request
            .audit_state
            .record_one_way(&self.request.initial_audit, self.provider);
        Ok(owner)
    }

    pub(crate) fn prepare_wire(
        self,
        protocol: Protocol,
        bytes: &[u8],
    ) -> Result<Vec<u8>, DlpForwardError> {
        let original =
            crate::proxy::pi::json::parse(bytes).map_err(|_| DlpForwardError::RedactionFailed)?;
        let (masked, _owner) = self.project(protocol, &original)?;
        let bytes = crate::proxy::pi::json::encode_redacted(bytes, &original, &masked)
            .map_err(|_| DlpForwardError::RedactionFailed)?;
        self.request
            .audit_state
            .record_one_way(&self.request.initial_audit, self.provider);
        Ok(bytes)
    }
}
